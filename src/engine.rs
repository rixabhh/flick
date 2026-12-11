//! The hidden message window: raw keyboard input, trigger detection, tray,
//! worker dispatch, and hot reload.

use crate::actions;
use crate::api::KeyManager;
use crate::config::{self, CommandKind, Config};
use crate::shared::{self, LogLevel, Shared, ToastKind};
use crate::win::{self, ClipboardFormats};
use std::collections::VecDeque;
use std::process::Command as ProcessCommand;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{LPARAM, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, PostQuitMessage, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_HOTKEY,
    WM_INPUT,
};

pub struct Core {
    pub hwnd: isize,
    pub formats: ClipboardFormats,
    pub keys: Arc<Mutex<KeyManager>>,
    pub abort: Arc<AtomicBool>,
    pub processing: AtomicBool,
    pub last_original_text: Option<String>,
    pub internal_clipboard: Option<String>,
    buffer: VecDeque<char>,
    last_fg: isize,
    last_keystroke: Instant,
    last_typed_vkey: u16,
    last_typed_time: Instant,
    pub last_notify_msg: String,
    pub last_notify_time: Instant,
    pub last_error_msg: String,
    pub last_error_time: Instant,
}

impl Core {
    fn new() -> Self {
        let old = Instant::now() - Duration::from_secs(3600);
        Self {
            hwnd: 0,
            formats: ClipboardFormats::default(),
            keys: Arc::new(Mutex::new(KeyManager::default())),
            abort: Arc::new(AtomicBool::new(false)),
            processing: AtomicBool::new(false),
            last_original_text: None,
            internal_clipboard: None,
            buffer: VecDeque::with_capacity(128),
            last_fg: 0,
            last_keystroke: old,
            last_typed_vkey: 0,
            last_typed_time: old,
            last_notify_msg: String::new(),
            last_notify_time: old,
            last_error_msg: String::new(),
            last_error_time: old,
        }
    }
}

static SHARED: OnceLock<Arc<Mutex<Shared>>> = OnceLock::new();
static CORE: OnceLock<Arc<Mutex<Core>>> = OnceLock::new();

pub struct EngineHandle {
    hwnd: Arc<AtomicIsize>,
    join: Option<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn quit(&self) {
        let hwnd = self.hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd as _, WM_CLOSE, 0, 0,
                );
            }
        }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd.load(Ordering::Relaxed)
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        self.quit();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

pub fn start(shared: Arc<Mutex<Shared>>) -> EngineHandle {
    let core = Arc::new(Mutex::new(Core::new()));
    let _ = SHARED.set(shared.clone());
    let _ = CORE.set(core.clone());
    let hwnd = Arc::new(AtomicIsize::new(0));
    let hwnd_thread = hwnd.clone();
    let join = thread::spawn(move || {
        run_engine(shared, core, hwnd_thread);
    });
    EngineHandle {
        hwnd,
        join: Some(join),
    }
}

fn run_engine(shared: Arc<Mutex<Shared>>, core: Arc<Mutex<Core>>, hwnd_slot: Arc<AtomicIsize>) {
    let formats = win::register_clipboard_formats();
    {
        let mut c = core.lock().unwrap_or_else(|p| p.into_inner());
        c.formats = formats;
    }
    let Some(hwnd) = win::create_engine_window(Some(wnd_proc), "FlickEngineWindow", "Flick Engine")
    else {
        shared::lock(&shared).log(LogLevel::Error, "Could not create the input window.");
        win::show_message_box(
            "Flick",
            "Flick could not start its keyboard listener.",
            true,
        );
        return;
    };
    {
        let mut c = core.lock().unwrap_or_else(|p| p.into_inner());
        c.hwnd = hwnd;
    }
    hwnd_slot.store(hwnd, Ordering::Relaxed);

    if !win::register_raw_input(hwnd) {
        shared::lock(&shared).log(
            LogLevel::Error,
            "Keyboard input registration failed. Another tool may be capturing input.",
        );
        win::show_message_box(
            "Flick",
            "Flick could not register keyboard input.\n\nAnother program may already be capturing keyboard input.",
            true,
        );
    }
    let composer_shortcut = shared::lock(&shared).config.composer_shortcut.clone();
    if !win::register_hotkey(hwnd, win::HOTKEY_REPLY, &composer_shortcut) {
        shared::lock(&shared).notify(
            "Reply shortcut unavailable",
            format!("{composer_shortcut} is already used by another app. Change it in Shortcuts."),
            ToastKind::Warning,
        );
    }
    let tray = win::add_tray(hwnd);
    {
        let mut s = shared::lock(&shared);
        let cfg = s.config.clone();
        s.log(
            LogLevel::Success,
            format!(
                "Flick is running ({} / {}). Type {}fix after any text.",
                cfg.provider, cfg.model, cfg.prefix
            ),
        );
    }
    if !tray {
        shared::lock(&shared).toast(
            "Tray unavailable",
            "Flick is running, but the tray icon could not be added.",
            ToastKind::Warning,
        );
    }

    start_watcher(shared.clone(), core.clone());
    win::run_message_loop();
    win::unregister_hotkey(hwnd, win::HOTKEY_REPLY);
    win::remove_tray(hwnd);
    shared::lock(&shared).log(LogLevel::Info, "Keyboard listener stopped.");
}

unsafe extern "system" fn wnd_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    match msg {
        WM_INPUT => {
            if let Some((vkey, scan)) = win::read_raw_keyboard(lparam) {
                on_keystroke(vkey, scan);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        win::WM_TRAYICON => {
            let event = win::message_tray_event(lparam);
            if matches!(event, 0x0203 | 0x0205 | 0x007B | 0x0204) {
                // double-click, right-up, context-menu, right-down
            }
            match event {
                windows_sys::Win32::UI::WindowsAndMessaging::WM_CONTEXTMENU
                | windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP => {
                    let paused = SHARED
                        .get()
                        .map(|s| shared::lock(s).paused)
                        .unwrap_or(false);
                    win::show_tray_menu(hwnd as isize, paused);
                }
                windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK
                | windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP
                | 0x0400 // NIN_SELECT
                | 0x0401 => {
                    open_ui();
                }
                _ => {}
            }
            0
        }
        WM_COMMAND => {
            match win::tray_menu_command(wparam) {
                win::MENU_OPEN => open_ui(),
                win::MENU_PAUSE => toggle_pause(),
                win::MENU_EXIT => request_exit(),
                _ => {}
            }
            0
        }
        WM_HOTKEY => {
            if wparam as i32 == win::HOTKEY_REPLY {
                open_reply();
            }
            0
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            win::unregister_hotkey(hwnd as isize, win::HOTKEY_REPLY);
            win::remove_tray(hwnd as isize);
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn open_ui() {
    if let Some(shared) = SHARED.get() {
        let mut s = shared::lock(shared);
        s.show_window = true;
        s.request_repaint();
    }
}

fn toggle_pause() {
    let Some(shared) = SHARED.get() else {
        return;
    };
    let paused = {
        let mut s = shared::lock(shared);
        s.paused = !s.paused;
        let paused = s.paused;
        s.log(
            if paused {
                LogLevel::Warn
            } else {
                LogLevel::Success
            },
            if paused {
                "Paused. Triggers are ignored."
            } else {
                "Resumed."
            },
        );
        s.toast(
            if paused { "Paused" } else { "Active" },
            if paused {
                "Flick will ignore triggers until you resume."
            } else {
                "Type a trigger after any text."
            },
            if paused {
                ToastKind::Warning
            } else {
                ToastKind::Success
            },
        );
        paused
    };
    if let Some(core) = CORE.get() {
        let hwnd = core.lock().unwrap_or_else(|p| p.into_inner()).hwnd;
        win::notify_tray(
            hwnd,
            "Flick",
            if paused { "Paused." } else { "Active." },
            if paused {
                ToastKind::Warning
            } else {
                ToastKind::Success
            },
        );
    }
}

fn request_exit() {
    if let Some(shared) = SHARED.get() {
        let mut s = shared::lock(shared);
        s.quit = true;
        s.request_repaint();
    }
}

fn open_reply() {
    let (Some(shared), Some(core)) = (SHARED.get(), CORE.get()) else {
        return;
    };
    if shared::lock(shared).paused {
        return;
    }
    let shared = Arc::clone(shared);
    let core = Arc::clone(core);
    thread::spawn(move || crate::reply::capture_and_request(&shared, &core));
}

fn on_keystroke(vkey: u16, scan: u16) {
    let (Some(shared), Some(core)) = (SHARED.get(), CORE.get()) else {
        return;
    };
    let (prefix, commands, paused, processing_shared) = {
        let s = shared::lock(shared);
        (
            s.config.prefix.clone(),
            s.commands.clone(),
            s.paused,
            s.processing,
        )
    };
    let now = Instant::now();

    let mut c = core.lock().unwrap_or_else(|p| p.into_inner());
    let fg = win::foreground_window();
    if fg != c.last_fg {
        c.buffer.clear();
        c.last_fg = fg;
    }
    if !c.buffer.is_empty() && now.duration_since(c.last_keystroke) > Duration::from_millis(2500) {
        c.buffer.clear();
    }
    c.last_keystroke = now;

    if win::vkey_is_backspace(vkey) {
        c.buffer.pop_back();
        return;
    }

    let processing = c.processing.load(Ordering::Relaxed) || processing_shared;
    if processing
        && vkey == c.last_typed_vkey
        && now.duration_since(c.last_typed_time) < Duration::from_millis(600)
    {
        return;
    }

    if win::vkey_clears_buffer(vkey) {
        c.buffer.clear();
        return;
    }

    let chars = win::vkey_to_chars(vkey, scan);
    if chars.is_empty() {
        return;
    }
    for ch in chars {
        if c.buffer.len() >= 128 {
            c.buffer.pop_front();
        }
        c.buffer.push_back(ch);
    }
    if c.buffer.is_empty() {
        return;
    }

    if processing {
        c.abort.store(true, Ordering::Relaxed);
        return;
    }
    if paused {
        c.buffer.clear();
        return;
    }

    let text: String = c.buffer.iter().collect();
    let last_ch = match c.buffer.back() {
        Some(ch) => *ch,
        None => return,
    };

    let translate_prefix = format!("{prefix}translate:");
    let mut endings: Vec<char> = Vec::with_capacity(commands.len() + 3);
    for cmd in &commands {
        if let Some(ch) = format!("{prefix}{}", cmd.trigger).chars().last() {
            endings.push(ch);
        }
    }
    for name in ["undo", "copy", "cut", "paste", "replace"] {
        if let Some(ch) = format!("{prefix}{name}").chars().last() {
            endings.push(ch);
        }
    }
    if let Some(ch) = translate_prefix.chars().last() {
        endings.push(ch);
    }
    if !endings.iter().any(|ch| *ch == last_ch) {
        return;
    }

    let mut best: Option<(String, usize)> = None;
    for cmd in &commands {
        let full = format!("{prefix}{}", cmd.trigger);
        if text.ends_with(&full) {
            let len = full.chars().count();
            if best.as_ref().is_none_or(|(_, best_len)| len > *best_len) {
                best = Some((cmd.trigger.clone(), len));
            }
        }
    }
    for name in ["undo", "copy", "cut", "paste", "replace"] {
        let full = format!("{prefix}{name}");
        if text.ends_with(&full) {
            let len = full.chars().count();
            if best.as_ref().is_none_or(|(_, best_len)| len > *best_len) {
                best = Some((name.to_string(), len));
            }
        }
    }
    if let Some(index) = text.rfind(&translate_prefix) {
        let after = &text[index + translate_prefix.len()..];
        let count = after.chars().count();
        if (2..=5).contains(&count) && after.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            let full = format!("translate:{}", after.to_lowercase());
            let len = format!("{prefix}{full}").chars().count();
            if best.as_ref().is_none_or(|(_, best_len)| len > *best_len) {
                best = Some((full, len));
            }
        }
    }

    if let Some((trigger, _)) = best {
        c.buffer.clear();
        c.last_typed_vkey = vkey;
        c.last_typed_time = now;
        drop(c);
        dispatch(shared, core, &trigger);
    }
}

pub fn dispatch(shared: &Arc<Mutex<Shared>>, core: &Arc<Mutex<Core>>, trigger: &str) {
    {
        let c = core.lock().unwrap_or_else(|p| p.into_inner());
        c.abort.store(false, Ordering::Relaxed);
        c.processing.store(true, Ordering::Relaxed);
    }
    shared::lock(shared).set_processing(true);

    let (prefix, command) = {
        let s = shared::lock(shared);
        (
            s.config.prefix.clone(),
            s.commands.iter().find(|c| c.trigger == trigger).cloned(),
        )
    };
    {
        let mut s = shared::lock(shared);
        s.log(LogLevel::Info, format!("Trigger: {prefix}{trigger}"));
        if !matches!(trigger, "undo" | "copy" | "cut" | "paste" | "replace") {
            s.record_command(trigger);
        }
    }

    let shared2 = shared.clone();
    let core2 = core.clone();
    let trigger_owned = trigger.to_string();
    let spawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        thread::spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                match trigger_owned.as_str() {
                    "undo" => actions::undo(&shared2, &core2),
                    "copy" | "cut" | "paste" | "replace" => {
                        actions::clipboard_command(&shared2, &core2, &trigger_owned)
                    }
                    other if other.starts_with("translate:") => {
                        let lang = &other["translate:".len()..];
                        let prompt = format!(
                            "Translate this text to {lang}. Return only the translated text."
                        );
                        actions::transform(&shared2, &core2, other, &prompt);
                    }
                    other => {
                        if let Some(cmd) = command {
                            match cmd.command_kind() {
                                CommandKind::Ai => {
                                    actions::transform(&shared2, &core2, other, &cmd.prompt)
                                }
                                CommandKind::Local | CommandKind::Shell => actions::replacer(
                                    &shared2,
                                    &core2,
                                    other,
                                    cmd.command_kind(),
                                    &cmd.value,
                                ),
                            }
                        } else {
                            actions::notify(
                                &shared2,
                                &core2,
                                format!("{prefix}{other} is not a known command."),
                                ToastKind::Warning,
                            );
                        }
                    }
                }
            }));
            if outcome.is_err() {
                actions::notify(
                    &shared2,
                    &core2,
                    "The transform stopped unexpectedly. Try again.",
                    ToastKind::Error,
                );
            }
            {
                let c = core2.lock().unwrap_or_else(|p| p.into_inner());
                c.processing.store(false, Ordering::Relaxed);
                c.abort.store(false, Ordering::Relaxed);
            }
            shared::lock(&shared2).set_processing(false);
        });
    }));
    if spawn.is_err() {
        {
            let c = core.lock().unwrap_or_else(|p| p.into_inner());
            c.processing.store(false, Ordering::Relaxed);
        }
        shared::lock(shared).set_processing(false);
    }
}

fn mtime(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn start_watcher(shared: Arc<Mutex<Shared>>, core: Arc<Mutex<Core>>) {
    thread::spawn(move || {
        let paths = config::paths();
        let mut cfg_mtime = mtime(&paths.config);
        let mut cmd_mtime = mtime(&paths.commands);
        loop {
            thread::sleep(Duration::from_secs(2));
            if shared::lock(&shared).quit {
                return;
            }
            let new_cfg_mtime = mtime(&paths.config);
            let new_cmd_mtime = mtime(&paths.commands);
            if new_cfg_mtime == cfg_mtime && new_cmd_mtime == cmd_mtime {
                continue;
            }
            if shared::lock(&shared).processing {
                continue;
            }
            let old_keys = shared::lock(&shared).config.api_keys.clone();
            let cfg_result = Config::load();
            let cmd_result = config::try_load_commands();
            cfg_mtime = new_cfg_mtime;
            cmd_mtime = new_cmd_mtime;
            let (Ok(cfg), Ok((commands, warnings))) = (cfg_result, cmd_result) else {
                shared::lock(&shared).log(
                    LogLevel::Warn,
                    "Config changed but could not be read; keeping the previous state.",
                );
                continue;
            };
            let same = {
                let s = shared::lock(&shared);
                s.config == cfg && s.commands == commands
            };
            for warning in warnings {
                shared::lock(&shared).log(LogLevel::Warn, warning);
            }
            if same {
                continue;
            }
            let keys_changed = {
                let s = shared::lock(&shared);
                s.config.api_keys != cfg.api_keys
            };
            let (notify, paused) = {
                let mut s = shared::lock(&shared);
                s.apply_config(cfg);
                s.apply_commands(commands);
                s.log(LogLevel::Success, "Config reloaded from disk.");
                s.toast(
                    "Config reloaded",
                    "Your changes are live.",
                    ToastKind::Success,
                );
                (s.config.clone(), s.paused)
            };
            let _ = paused;
            {
                let mut c = core.lock().unwrap_or_else(|p| p.into_inner());
                if let Ok(mut keys) = c.keys.lock() {
                    keys.clear_invalid();
                    if keys_changed || !old_keys.is_empty() {
                        keys.clear_rate_limits();
                    }
                }
            }
            let hwnd = core.lock().unwrap_or_else(|p| p.into_inner()).hwnd;
            win::unregister_hotkey(hwnd, win::HOTKEY_REPLY);
            if !win::register_hotkey(hwnd, win::HOTKEY_REPLY, &notify.composer_shortcut) {
                shared::lock(&shared).notify(
                    "Reply shortcut unavailable",
                    format!(
                        "{} is already used by another app. Change it in Shortcuts.",
                        notify.composer_shortcut
                    ),
                    ToastKind::Warning,
                );
            }
            win::notify_tray(
                hwnd,
                "Flick",
                &format!("Config reloaded ({} / {}).", notify.provider, notify.model),
                ToastKind::Success,
            );
        }
    });
}

/// Kept for the Settings page's "Test trigger" button in a future release.
pub fn spawn_process(command: &str) -> std::io::Result<std::process::Child> {
    ProcessCommand::new("cmd").args(["/C", command]).spawn()
}
