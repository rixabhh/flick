//! macOS/Linux global keyboard engine.
//!
//! Windows keeps the native raw-input implementation. Portable builds listen
//! for layout-aware key names through `rdev`, while transformations reuse the
//! same action pipeline and focus-safety checks as Windows.

use crate::actions;
use crate::api::KeyManager;
use crate::config::{self, CommandKind, Config};
use crate::shared::{self, LogLevel, Shared, ToastKind};
use crate::win::{self, ClipboardFormats};
use rdev::{Event, EventType, Key};
use std::collections::VecDeque;
use std::process::Command as ProcessCommand;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub struct Core {
    pub hwnd: isize,
    pub formats: ClipboardFormats,
    pub keys: Arc<Mutex<KeyManager>>,
    pub abort: Arc<AtomicBool>,
    pub processing: AtomicBool,
    pub last_original_text: Option<String>,
    pub internal_clipboard: Option<String>,
    pub last_notify_msg: String,
    pub last_notify_time: Instant,
    pub last_error_msg: String,
    pub last_error_time: Instant,
    buffer: VecDeque<char>,
    last_target: isize,
    last_keystroke: Instant,
    control_down: bool,
    alt_down: bool,
    shift_down: bool,
    meta_down: bool,
    last_shortcut: Instant,
}

impl Core {
    fn new() -> Self {
        let old = Instant::now() - Duration::from_secs(3600);
        Self {
            hwnd: std::process::id() as isize,
            formats: win::register_clipboard_formats(),
            keys: Arc::new(Mutex::new(KeyManager::default())),
            abort: Arc::new(AtomicBool::new(false)),
            processing: AtomicBool::new(false),
            last_original_text: None,
            internal_clipboard: None,
            last_notify_msg: String::new(),
            last_notify_time: old,
            last_error_msg: String::new(),
            last_error_time: old,
            buffer: VecDeque::with_capacity(128),
            last_target: 0,
            last_keystroke: old,
            control_down: false,
            alt_down: false,
            shift_down: false,
            meta_down: false,
            last_shortcut: old,
        }
    }
}

pub struct EngineHandle {
    stop: Arc<AtomicBool>,
    engine_id: isize,
}

impl EngineHandle {
    pub fn quit(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn hwnd(&self) -> isize {
        self.engine_id
    }
}

pub fn start(shared: Arc<Mutex<Shared>>) -> EngineHandle {
    let core = Arc::new(Mutex::new(Core::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let listener_shared = Arc::clone(&shared);
    let listener_core = Arc::clone(&core);
    let listener_stop = Arc::clone(&stop);
    thread::spawn(move || {
        shared::lock(&listener_shared).log(
            LogLevel::Success,
            "Flick keyboard listener started. macOS requires Accessibility permission; Linux global triggers require an X11 session.",
        );
        let callback_shared = Arc::clone(&listener_shared);
        let result = rdev::listen(move |event| {
            if !listener_stop.load(Ordering::Acquire) {
                on_event(&callback_shared, &listener_core, event);
            }
        });
        if let Err(error) = result {
            shared::lock(&listener_shared).notify(
                "Keyboard access unavailable",
                format!("Flick could not listen for global typing: {error:?}"),
                ToastKind::Error,
            );
        }
    });
    start_watcher(Arc::clone(&shared), Arc::clone(&core), Arc::clone(&stop));
    EngineHandle {
        stop,
        engine_id: std::process::id() as isize,
    }
}

fn on_event(shared: &Arc<Mutex<Shared>>, core: &Arc<Mutex<Core>>, event: Event) {
    if win::is_injecting() {
        return;
    }
    let (key, pressed) = match event.event_type {
        EventType::KeyPress(key) => (key, true),
        EventType::KeyRelease(key) => (key, false),
        _ => return,
    };
    let (prefix, commands, paused, processing, composer_shortcut) = {
        let state = shared::lock(shared);
        (
            state.config.prefix.clone(),
            state.commands.clone(),
            state.paused,
            state.processing,
            state.config.composer_shortcut.clone(),
        )
    };
    let now = Instant::now();
    let mut state = core.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match key {
        Key::ControlLeft | Key::ControlRight => state.control_down = pressed,
        Key::Alt | Key::AltGr => state.alt_down = pressed,
        Key::ShiftLeft | Key::ShiftRight => state.shift_down = pressed,
        Key::MetaLeft | Key::MetaRight => state.meta_down = pressed,
        _ => {}
    }
    if !pressed {
        return;
    }
    if !paused
        && !processing
        && now.duration_since(state.last_shortcut) > Duration::from_millis(650)
        && portable_shortcut_matches(&state, key, &composer_shortcut)
    {
        state.buffer.clear();
        state.last_shortcut = now;
        drop(state);
        let shared = Arc::clone(shared);
        let core = Arc::clone(core);
        thread::spawn(move || crate::reply::capture_and_request(&shared, &core));
        return;
    }
    let target = win::foreground_window();
    if target != 0 && state.last_target != target {
        state.buffer.clear();
        state.last_target = target;
    }
    if !state.buffer.is_empty()
        && now.duration_since(state.last_keystroke) > Duration::from_millis(2500)
    {
        state.buffer.clear();
    }
    state.last_keystroke = now;

    if key == Key::Backspace {
        state.buffer.pop_back();
        return;
    }
    if matches!(
        key,
        Key::Return
            | Key::Tab
            | Key::Escape
            | Key::Delete
            | Key::LeftArrow
            | Key::RightArrow
            | Key::UpArrow
            | Key::DownArrow
    ) {
        state.buffer.clear();
        return;
    }
    if processing {
        state.abort.store(true, Ordering::Relaxed);
        return;
    }
    if paused {
        state.buffer.clear();
        return;
    }

    let Some(name) = event.name else {
        return;
    };
    for ch in name.chars().filter(|ch| !ch.is_control()) {
        if state.buffer.len() >= 128 {
            state.buffer.pop_front();
        }
        state.buffer.push_back(ch);
    }
    let text: String = state.buffer.iter().collect();
    let Some(trigger) = detect_trigger(&text, &prefix, &commands) else {
        return;
    };
    state.buffer.clear();
    drop(state);
    dispatch(shared, core, &trigger);
}

fn portable_shortcut_matches(core: &Core, key: Key, shortcut: &str) -> bool {
    let Ok(normalized) = crate::shortcuts::normalize(shortcut) else {
        return false;
    };
    let ctrl = normalized.split('+').any(|part| part == "Ctrl");
    let alt = normalized.split('+').any(|part| part == "Alt");
    let shift = normalized.split('+').any(|part| part == "Shift");
    let meta = normalized.split('+').any(|part| part == "Cmd");
    let expected = normalized.rsplit('+').next().unwrap_or_default();
    core.control_down == ctrl
        && core.alt_down == alt
        && core.shift_down == shift
        && core.meta_down == meta
        && portable_key_name(key) == expected
}

fn portable_key_name(key: Key) -> &'static str {
    match key {
        Key::Space => "Space",
        Key::KeyA => "A",
        Key::KeyB => "B",
        Key::KeyC => "C",
        Key::KeyD => "D",
        Key::KeyE => "E",
        Key::KeyF => "F",
        Key::KeyG => "G",
        Key::KeyH => "H",
        Key::KeyI => "I",
        Key::KeyJ => "J",
        Key::KeyK => "K",
        Key::KeyL => "L",
        Key::KeyM => "M",
        Key::KeyN => "N",
        Key::KeyO => "O",
        Key::KeyP => "P",
        Key::KeyQ => "Q",
        Key::KeyR => "R",
        Key::KeyS => "S",
        Key::KeyT => "T",
        Key::KeyU => "U",
        Key::KeyV => "V",
        Key::KeyW => "W",
        Key::KeyX => "X",
        Key::KeyY => "Y",
        Key::KeyZ => "Z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        _ => "",
    }
}

fn detect_trigger(text: &str, prefix: &str, commands: &[crate::config::Command]) -> Option<String> {
    let mut best: Option<(String, usize)> = None;
    for command in commands {
        let full = format!("{prefix}{}", command.trigger);
        if text.ends_with(&full) {
            let len = full.chars().count();
            if best.as_ref().is_none_or(|(_, current)| len > *current) {
                best = Some((command.trigger.clone(), len));
            }
        }
    }
    for built_in in ["undo", "copy", "cut", "paste", "replace"] {
        let full = format!("{prefix}{built_in}");
        if text.ends_with(&full) {
            let len = full.chars().count();
            if best.as_ref().is_none_or(|(_, current)| len > *current) {
                best = Some((built_in.to_string(), len));
            }
        }
    }
    let translate = format!("{prefix}translate:");
    if let Some(index) = text.rfind(&translate) {
        let language = &text[index + translate.len()..];
        if (2..=5).contains(&language.chars().count())
            && language.chars().all(|ch| ch.is_ascii_alphanumeric())
        {
            best = Some((
                format!("translate:{}", language.to_ascii_lowercase()),
                translate.chars().count() + language.chars().count(),
            ));
        }
    }
    best.map(|(trigger, _)| trigger)
}

pub fn dispatch(shared: &Arc<Mutex<Shared>>, core: &Arc<Mutex<Core>>, trigger: &str) {
    {
        let state = core.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.abort.store(false, Ordering::Relaxed);
        state.processing.store(true, Ordering::Relaxed);
    }
    shared::lock(shared).set_processing(true);
    let (prefix, command) = {
        let state = shared::lock(shared);
        (
            state.config.prefix.clone(),
            state
                .commands
                .iter()
                .find(|item| item.trigger == trigger)
                .cloned(),
        )
    };
    {
        let mut state = shared::lock(shared);
        state.log(LogLevel::Info, format!("Trigger: {prefix}{trigger}"));
        if !matches!(trigger, "undo" | "copy" | "cut" | "paste" | "replace") {
            state.record_command(trigger);
        }
    }

    let shared_worker = Arc::clone(shared);
    let core_worker = Arc::clone(core);
    let trigger = trigger.to_string();
    thread::spawn(move || {
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match trigger.as_str() {
                "undo" => actions::undo(&shared_worker, &core_worker),
                "copy" | "cut" | "paste" | "replace" => {
                    actions::clipboard_command(&shared_worker, &core_worker, &trigger)
                }
                other if other.starts_with("translate:") => {
                    let language = &other["translate:".len()..];
                    actions::transform(
                        &shared_worker,
                        &core_worker,
                        other,
                        &format!(
                            "Translate this text to {language}. Return only the translated text."
                        ),
                    );
                }
                other => match command {
                    Some(command) => match command.command_kind() {
                        CommandKind::Ai => {
                            actions::transform(&shared_worker, &core_worker, other, &command.prompt)
                        }
                        CommandKind::Local | CommandKind::Shell => actions::replacer(
                            &shared_worker,
                            &core_worker,
                            other,
                            command.command_kind(),
                            &command.value,
                        ),
                    },
                    None => actions::notify(
                        &shared_worker,
                        &core_worker,
                        format!("{prefix}{other} is not a known command."),
                        ToastKind::Warning,
                    ),
                },
            }));
        if outcome.is_err() {
            actions::notify(
                &shared_worker,
                &core_worker,
                "The transform stopped unexpectedly. Try again.",
                ToastKind::Error,
            );
        }
        {
            let state = core_worker
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.processing.store(false, Ordering::Relaxed);
            state.abort.store(false, Ordering::Relaxed);
        }
        shared::lock(&shared_worker).set_processing(false);
    });
}

fn modified(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

fn start_watcher(shared: Arc<Mutex<Shared>>, core: Arc<Mutex<Core>>, stop: Arc<AtomicBool>) {
    thread::spawn(move || {
        let paths = config::paths();
        let mut config_modified = modified(&paths.config);
        let mut commands_modified = modified(&paths.commands);
        while !stop.load(Ordering::Acquire) {
            thread::sleep(Duration::from_secs(2));
            let next_config = modified(&paths.config);
            let next_commands = modified(&paths.commands);
            if next_config == config_modified && next_commands == commands_modified {
                continue;
            }
            if shared::lock(&shared).processing {
                continue;
            }
            config_modified = next_config;
            commands_modified = next_commands;
            let (Ok(config), Ok((commands, warnings))) =
                (Config::load(), config::try_load_commands())
            else {
                shared::lock(&shared).log(
                    LogLevel::Warn,
                    "Config changed but could not be read; keeping the previous state.",
                );
                continue;
            };
            {
                let mut state = shared::lock(&shared);
                state.apply_config(config);
                state.apply_commands(commands);
                for warning in warnings {
                    state.log(LogLevel::Warn, warning);
                }
                state.log(LogLevel::Success, "Config reloaded from disk.");
            }
            if let Ok(mut keys) = core
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .keys
                .lock()
            {
                keys.clear_invalid();
                keys.clear_rate_limits();
            }
        }
    });
}

pub fn spawn_process(command: &str) -> std::io::Result<std::process::Child> {
    ProcessCommand::new("/bin/sh").args(["-c", command]).spawn()
}

#[cfg(test)]
mod tests {
    use super::detect_trigger;
    use crate::config::Command;

    #[test]
    fn detects_longest_command_and_built_ins() {
        let commands = vec![
            Command::new_ai("fix", "fix"),
            Command::new_ai("prefix", "x"),
        ];
        assert_eq!(
            detect_trigger("hello !fix", "!", &commands).as_deref(),
            Some("fix")
        );
        assert_eq!(
            detect_trigger("hello !undo", "!", &commands).as_deref(),
            Some("undo")
        );
        assert_eq!(
            detect_trigger("hello !translate:fr", "!", &commands).as_deref(),
            Some("translate:fr")
        );
    }
}
