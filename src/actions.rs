//! Transform, undo, clipboard, and replacer actions. Each runs on a worker
//! thread owned by the engine; none of them hold the shared-state lock while
//! injecting keystrokes or waiting on the network.

use crate::api::{self, KeyManager};
use crate::config::{CommandKind, Config};
use crate::engine::Core;
use crate::shared::{self, Shared, ToastKind};
use crate::win::{self, ClipboardFormats};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const MAX_SPINNER_SECONDS: u64 = 45;
const ANIMATED_FRAMES: [&str; 4] = [
    "\u{2022}  ",
    "\u{2022}\u{2022} ",
    "\u{2022}\u{2022}\u{2022}",
    "   ",
];

struct Env {
    cfg: Config,
    engine_hwnd: isize,
    formats: ClipboardFormats,
    key_delay: u32,
    keys: Arc<Mutex<KeyManager>>,
}

fn env(shared: &Arc<Mutex<Shared>>, core: &Arc<Mutex<Core>>) -> Env {
    let cfg = shared::lock(shared).config.clone();
    let key_delay = cfg.key_delay;
    let (engine_hwnd, formats, keys) = {
        let c = core.lock().unwrap_or_else(|p| p.into_inner());
        (c.hwnd, c.formats, c.keys.clone())
    };
    Env {
        cfg,
        engine_hwnd,
        formats,
        key_delay,
        keys,
    }
}

pub fn notify(
    shared: &Arc<Mutex<Shared>>,
    core: &Arc<Mutex<Core>>,
    message: impl Into<String>,
    kind: ToastKind,
) {
    let message = message.into();
    let hwnd = {
        let c = core.lock().unwrap_or_else(|p| p.into_inner());
        c.hwnd
    };
    let now = Instant::now();
    {
        let mut c = core.lock().unwrap_or_else(|p| p.into_inner());
        if message == c.last_notify_msg && now.duration_since(c.last_notify_time).as_secs() < 10 {
            return;
        }
        let is_problem = matches!(kind, ToastKind::Warning | ToastKind::Error);
        if is_problem
            && message == c.last_error_msg
            && now.duration_since(c.last_error_time).as_secs() < 30
        {
            return;
        }
        c.last_notify_msg = message.clone();
        c.last_notify_time = now;
        if is_problem {
            c.last_error_msg = message.clone();
            c.last_error_time = now;
        }
    }
    win::notify_tray(hwnd, "Flick", &message, kind);
    let mut state = shared::lock(shared);
    state.notify("Flick", message, kind);
}

fn restore_clipboard(env: &Env, prev_text: &Option<String>, prev_extra: &[(u32, Vec<u8>)]) {
    if prev_text.is_none() && prev_extra.is_empty() {
        return;
    }
    thread::sleep(Duration::from_millis(200));
    if win::clipboard_owner() == env.engine_hwnd {
        win::set_clipboard_text(
            prev_text.as_deref().unwrap_or(""),
            env.engine_hwnd,
            prev_extra,
            env.formats,
        );
    }
}

fn put_result_on_clipboard(env: &Env, text: &str) -> bool {
    win::set_clipboard_text(text, env.engine_hwnd, &[], env.formats)
}

fn strip_trigger_case_insensitive(full_text: &str, trigger_full: &str) -> String {
    if full_text
        .to_lowercase()
        .ends_with(&trigger_full.to_lowercase())
    {
        let keep = full_text
            .chars()
            .count()
            .saturating_sub(trigger_full.chars().count());
        full_text
            .chars()
            .take(keep)
            .collect::<String>()
            .trim_end()
            .to_string()
    } else {
        full_text.to_string()
    }
}

fn strip_exact_suffix<'a>(full_text: &'a str, suffix: &str) -> Option<&'a str> {
    full_text.strip_suffix(suffix)
}

/// Wait for the API channel without ever blocking the engine message thread.
fn recv_result(
    rx: &Receiver<(Option<String>, Option<String>)>,
    timeout: Duration,
) -> Option<(Option<String>, Option<String>)> {
    rx.recv_timeout(timeout).ok()
}

pub fn transform(
    shared: &Arc<Mutex<Shared>>,
    core: &Arc<Mutex<Core>>,
    trigger_name: &str,
    prompt: &str,
) {
    let env = env(shared, core);
    let hwnd = win::foreground_window();
    let trigger_full = format!("{}{}", env.cfg.prefix, trigger_name);
    let (full_text, prev_clip, prev_extra) =
        win::grab_field_text(env.engine_hwnd, env.key_delay, env.formats);

    let Some(full_text) = full_text.filter(|t| !t.trim().is_empty()) else {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            "Could not read the text in this field.",
            ToastKind::Warning,
        );
        return;
    };

    let input_text = strip_trigger_case_insensitive(&full_text, &trigger_full);
    if input_text.trim().is_empty() {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            "No text to transform \u{2014} type something before the trigger.",
            ToastKind::Info,
        );
        return;
    }

    {
        let mut c = core.lock().unwrap_or_else(|p| p.into_inner());
        c.last_original_text = Some(input_text.clone());
    }
    {
        let mut s = shared::lock(shared);
        s.log(
            crate::shared::LogLevel::Info,
            format!(
                "Transforming {input_text_len} chars with !{trigger_name}",
                input_text_len = input_text.chars().count()
            ),
        );
    }

    thread::sleep(Duration::from_millis(env.key_delay as u64));

    let (tx, rx) = mpsc::channel();
    {
        let cfg = env.cfg.clone();
        let input = input_text.clone();
        let prompt = prompt.to_string();
        let keys = env.keys.clone();
        thread::spawn(move || {
            let mut manager = keys.lock().unwrap_or_else(|p| p.into_inner());
            let outcome = api::call_api(&cfg, &mut manager, &input, &prompt);
            let _ = tx.send(outcome);
        });
    }

    let spinner_mode = env.cfg.spinner.clone();
    let spinner_interval = Duration::from_millis(env.key_delay.max(80) as u64);
    let started = Instant::now();
    let mut last_frame = Instant::now();
    let mut frame = 0usize;
    let mut spinner_active = false;
    let mut aborted = false;
    let mut timed_out = false;
    let mut window_changed = false;
    let mut api_result: Option<(Option<String>, Option<String>)> = None;

    // Frame 0: the field is still selected from the grab, so a bare Ctrl+V
    // replaces it without racing Chromium's Ctrl+A handling.
    if spinner_mode != "off"
        && win::foreground_window() == hwnd
        && win::wait_modifiers_released(Duration::from_millis(500))
    {
        let spinner_text = if spinner_mode == "static" {
            format!("{input_text} [Processing...]")
        } else {
            format!("{input_text} {}", ANIMATED_FRAMES[0])
        };
        if win::set_clipboard_text(&spinner_text, env.engine_hwnd, &[], env.formats) {
            let seq = win::clipboard_sequence();
            thread::sleep(Duration::from_millis(10));
            if win::clipboard_sequence() == seq
                && win::foreground_window() == hwnd
                && !win::modifiers_down()
                && win::send_paste_only()
            {
                spinner_active = true;
                frame = 1;
                last_frame = Instant::now();
                thread::sleep(Duration::from_millis(20));
            }
        }
    }

    loop {
        if started.elapsed() > Duration::from_secs(MAX_SPINNER_SECONDS) {
            timed_out = true;
            break;
        }
        if core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .abort
            .load(Ordering::Relaxed)
        {
            aborted = true;
            break;
        }
        if win::foreground_window() != hwnd {
            window_changed = true;
            break;
        }
        if spinner_active && spinner_mode == "animated" && last_frame.elapsed() >= spinner_interval
        {
            if !win::modifiers_down() {
                let glyph = ANIMATED_FRAMES[frame % ANIMATED_FRAMES.len()];
                if win::replace_last_chars(glyph, 3, hwnd) {
                    frame += 1;
                    last_frame = Instant::now();
                } else {
                    // Freeze rather than risk corrupting the field.
                    break;
                }
            }
        }
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(outcome) => {
                api_result = Some(outcome);
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if api_result.is_none() {
        if timed_out {
            notify(
                shared,
                core,
                "Transform is still finishing; new transforms are paused.",
                ToastKind::Warning,
            );
            api_result = recv_result(&rx, Duration::from_secs(50));
        } else if window_changed {
            api_result = recv_result(&rx, Duration::from_secs(MAX_SPINNER_SECONDS));
        } else if aborted || spinner_active {
            api_result = recv_result(&rx, Duration::from_secs(MAX_SPINNER_SECONDS));
        } else {
            api_result = recv_result(&rx, Duration::from_secs(MAX_SPINNER_SECONDS));
        }
    }

    let (result, error_reason) =
        api_result.unwrap_or((None, Some("Transform timed out.".to_string())));
    let mut leave_on_clipboard = false;

    if timed_out {
        if core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .abort
            .load(Ordering::Relaxed)
        {
            if let Some(result) = &result {
                if put_result_on_clipboard(&env, result) {
                    notify(
                        shared,
                        core,
                        "You kept typing \u{2014} result copied to clipboard instead.",
                        ToastKind::Info,
                    );
                } else {
                    notify(
                        shared,
                        core,
                        "You kept typing, and the result could not be saved to the clipboard.",
                        ToastKind::Error,
                    );
                }
            } else {
                notify(
                    shared,
                    core,
                    error_reason.unwrap_or_else(|| "Transform failed.".to_string()),
                    ToastKind::Error,
                );
            }
            leave_on_clipboard = true;
        } else if let Some(result) = &result {
            if win::foreground_window() == hwnd {
                thread::sleep(Duration::from_millis(50));
                let abort = core.lock().unwrap_or_else(|p| p.into_inner()).abort.clone();
                if !win::retry_paste(&result, env.engine_hwnd, env.key_delay, env.formats, &abort) {
                    if put_result_on_clipboard(&env, result) {
                        notify(
                            shared,
                            core,
                            "Paste failed. Result copied to clipboard.",
                            ToastKind::Warning,
                        );
                    } else {
                        notify(
                            shared,
                            core,
                            "Could not insert the result. Try again.",
                            ToastKind::Error,
                        );
                    }
                    leave_on_clipboard = true;
                }
            } else if put_result_on_clipboard(&env, result) {
                notify(
                    shared,
                    core,
                    "Window lost focus \u{2014} result copied to clipboard.",
                    ToastKind::Info,
                );
                leave_on_clipboard = true;
            } else {
                notify(
                    shared,
                    core,
                    "Window lost focus and the result could not be saved to the clipboard.",
                    ToastKind::Error,
                );
                leave_on_clipboard = true;
            }
        } else {
            let _ = win::paste_text(&input_text, env.engine_hwnd, env.key_delay, env.formats);
            notify(
                shared,
                core,
                error_reason.unwrap_or_else(|| "Transform failed.".to_string()),
                ToastKind::Error,
            );
        }
    } else if aborted {
        if let Some(result) = &result {
            if put_result_on_clipboard(&env, result) {
                notify(
                    shared,
                    core,
                    "You kept typing \u{2014} result copied to clipboard instead.",
                    ToastKind::Info,
                );
            } else {
                notify(
                    shared,
                    core,
                    "You kept typing, and the result could not be saved to the clipboard.",
                    ToastKind::Error,
                );
            }
            leave_on_clipboard = true;
        } else {
            notify(
                shared,
                core,
                error_reason.unwrap_or_else(|| "Transform failed.".to_string()),
                ToastKind::Error,
            );
        }
    } else if win::foreground_window() == hwnd {
        thread::sleep(Duration::from_millis(50));
        if let Some(result) = &result {
            let abort = core.lock().unwrap_or_else(|p| p.into_inner()).abort.clone();
            if !win::retry_paste(result, env.engine_hwnd, env.key_delay, env.formats, &abort) {
                if put_result_on_clipboard(&env, result) {
                    notify(
                        shared,
                        core,
                        "Paste failed. Result copied to clipboard.",
                        ToastKind::Warning,
                    );
                } else {
                    notify(
                        shared,
                        core,
                        "Could not insert the result. Try again.",
                        ToastKind::Error,
                    );
                }
                leave_on_clipboard = true;
            }
        } else {
            let _ = win::paste_text(&input_text, env.engine_hwnd, env.key_delay, env.formats);
            notify(
                shared,
                core,
                error_reason.unwrap_or_else(|| "Transform failed.".to_string()),
                ToastKind::Error,
            );
        }
    } else if let Some(result) = &result {
        if put_result_on_clipboard(&env, result) {
            notify(
                shared,
                core,
                "Window lost focus \u{2014} result copied to clipboard.",
                ToastKind::Info,
            );
        } else {
            notify(
                shared,
                core,
                "Window lost focus and the result could not be saved to the clipboard.",
                ToastKind::Error,
            );
        }
        leave_on_clipboard = true;
    } else {
        let _ = win::paste_text(&input_text, env.engine_hwnd, env.key_delay, env.formats);
        notify(
            shared,
            core,
            error_reason.unwrap_or_else(|| "Transform failed.".to_string()),
            ToastKind::Error,
        );
    }

    if !leave_on_clipboard {
        restore_clipboard(&env, &prev_clip, &prev_extra);
    }
}

pub fn undo(shared: &Arc<Mutex<Shared>>, core: &Arc<Mutex<Core>>) {
    let env = env(shared, core);
    let original = {
        let c = core.lock().unwrap_or_else(|p| p.into_inner());
        c.last_original_text.clone()
    };
    let Some(original) = original else {
        notify(shared, core, "Nothing to undo.", ToastKind::Info);
        return;
    };
    let (_, prev_clip, prev_extra) =
        win::grab_field_text(env.engine_hwnd, env.key_delay, env.formats);
    let aborted = core
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .abort
        .load(Ordering::Relaxed);
    if aborted {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            "Cancelled \u{2014} you were typing.",
            ToastKind::Info,
        );
        return;
    }
    if win::paste_text(&original, env.engine_hwnd, env.key_delay, env.formats) {
        core.lock()
            .unwrap_or_else(|p| p.into_inner())
            .last_original_text = None;
        let mut s = shared::lock(shared);
        s.log(crate::shared::LogLevel::Success, "Undo complete.");
        s.toast("Undone", "Your original text is back.", ToastKind::Success);
    } else {
        notify(shared, core, "Could not undo.", ToastKind::Error);
    }
    restore_clipboard(&env, &prev_clip, &prev_extra);
}

pub fn clipboard_command(shared: &Arc<Mutex<Shared>>, core: &Arc<Mutex<Core>>, command: &str) {
    let env = env(shared, core);
    let trigger_full = format!("{}{}", env.cfg.prefix, command);
    let (full_text, prev_clip, prev_extra) =
        win::grab_field_text(env.engine_hwnd, env.key_delay, env.formats);
    let Some(full_text) = full_text else {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            "Could not read the text in this field.",
            ToastKind::Warning,
        );
        return;
    };
    let Some(before_raw) = strip_exact_suffix(&full_text, &trigger_full) else {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            format!(
                "{}{command} only works at the end of the text.",
                env.cfg.prefix
            ),
            ToastKind::Warning,
        );
        return;
    };
    let text_before = before_raw.trim_end().to_string();
    if core
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .abort
        .load(Ordering::Relaxed)
    {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            "Cancelled \u{2014} you were typing.",
            ToastKind::Info,
        );
        return;
    }
    core.lock()
        .unwrap_or_else(|p| p.into_inner())
        .last_original_text = Some(text_before.clone());

    match command {
        "copy" => {
            if text_before.trim().is_empty() {
                let _ = win::paste_text(&text_before, env.engine_hwnd, env.key_delay, env.formats);
                notify(shared, core, "Nothing to copy.", ToastKind::Info);
            } else if win::paste_text(&text_before, env.engine_hwnd, env.key_delay, env.formats) {
                core.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .internal_clipboard = Some(text_before.clone());
                notify(
                    shared,
                    core,
                    format!("Copied \u{2014} use {}paste to insert it.", env.cfg.prefix),
                    ToastKind::Success,
                );
            } else {
                notify(
                    shared,
                    core,
                    format!("{}copy failed.", env.cfg.prefix),
                    ToastKind::Error,
                );
            }
        }
        "cut" => {
            if text_before.trim().is_empty() {
                let _ = win::paste_text(&text_before, env.engine_hwnd, env.key_delay, env.formats);
                notify(shared, core, "Nothing to cut.", ToastKind::Info);
            } else if win::paste_text("", env.engine_hwnd, env.key_delay, env.formats) {
                core.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .internal_clipboard = Some(text_before.clone());
                notify(
                    shared,
                    core,
                    format!("Cut \u{2014} use {}paste to insert it.", env.cfg.prefix),
                    ToastKind::Success,
                );
            } else {
                notify(
                    shared,
                    core,
                    format!("{}cut failed.", env.cfg.prefix),
                    ToastKind::Error,
                );
            }
        }
        "paste" => {
            let clip_text = {
                let internal = core
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .internal_clipboard
                    .clone();
                internal.or_else(win::get_clipboard_text)
            };
            if let Some(clip_text) = clip_text {
                if !win::paste_text(
                    &format!("{text_before}{clip_text}"),
                    env.engine_hwnd,
                    env.key_delay,
                    env.formats,
                ) {
                    notify(
                        shared,
                        core,
                        format!("{}paste failed.", env.cfg.prefix),
                        ToastKind::Error,
                    );
                }
            } else {
                let _ = win::paste_text(&text_before, env.engine_hwnd, env.key_delay, env.formats);
                notify(shared, core, "Clipboard is empty.", ToastKind::Info);
            }
        }
        "replace" => {
            let clip_text = {
                let internal = core
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .internal_clipboard
                    .clone();
                internal.or_else(win::get_clipboard_text)
            };
            if let Some(clip_text) = clip_text {
                if !win::paste_text(&clip_text, env.engine_hwnd, env.key_delay, env.formats) {
                    notify(
                        shared,
                        core,
                        format!("{}replace failed.", env.cfg.prefix),
                        ToastKind::Error,
                    );
                }
            } else {
                let _ = win::paste_text(&text_before, env.engine_hwnd, env.key_delay, env.formats);
                notify(shared, core, "Clipboard is empty.", ToastKind::Info);
            }
        }
        _ => {}
    }
    restore_clipboard(&env, &prev_clip, &prev_extra);
}

pub fn replacer(
    shared: &Arc<Mutex<Shared>>,
    core: &Arc<Mutex<Core>>,
    trigger_name: &str,
    kind: CommandKind,
    value: &str,
) {
    let env = env(shared, core);
    let trigger_full = format!("{}{}", env.cfg.prefix, trigger_name);
    let (full_text, prev_clip, prev_extra) =
        win::grab_field_text(env.engine_hwnd, env.key_delay, env.formats);
    let Some(full_text) = full_text else {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            "Could not read the text in this field.",
            ToastKind::Warning,
        );
        return;
    };
    let Some(before) = strip_exact_suffix(&full_text, &trigger_full) else {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            format!(
                "{}{trigger_name} only works at the end of the text.",
                env.cfg.prefix
            ),
            ToastKind::Warning,
        );
        return;
    };
    core.lock()
        .unwrap_or_else(|p| p.into_inner())
        .last_original_text = Some(before.trim_end().to_string());

    if core
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .abort
        .load(Ordering::Relaxed)
    {
        restore_clipboard(&env, &prev_clip, &prev_extra);
        notify(
            shared,
            core,
            "Cancelled \u{2014} you were typing.",
            ToastKind::Info,
        );
        return;
    }

    let mut replacement = String::new();
    let mut shell_error: Option<String> = None;
    match kind {
        CommandKind::Local => replacement = value.to_string(),
        CommandKind::Shell => match win::run_shell_command(value) {
            Ok(output) => replacement = output,
            Err(error) => shell_error = Some(error),
        },
        CommandKind::Ai => {}
    }

    if !replacement.is_empty() {
        if core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .abort
            .load(Ordering::Relaxed)
        {
            if put_result_on_clipboard(&env, &replacement) {
                notify(
                    shared,
                    core,
                    "You kept typing \u{2014} replacement copied to clipboard instead.",
                    ToastKind::Info,
                );
            } else {
                notify(
                    shared,
                    core,
                    "You kept typing; replacement could not be saved.",
                    ToastKind::Error,
                );
            }
            return;
        }
        if !win::paste_text(
            &format!("{before}{replacement}"),
            env.engine_hwnd,
            env.key_delay,
            env.formats,
        ) {
            notify(
                shared,
                core,
                format!(
                    "{}{trigger_name} could not update the field.",
                    env.cfg.prefix
                ),
                ToastKind::Error,
            );
        }
    } else {
        let fallback = if before.trim().is_empty() {
            full_text.clone()
        } else {
            before.trim_end().to_string()
        };
        let _ = win::paste_text(&fallback, env.engine_hwnd, env.key_delay, env.formats);
        if let Some(error) = shell_error {
            notify(
                shared,
                core,
                format!("{}{trigger_name} failed: {error}", env.cfg.prefix),
                ToastKind::Error,
            );
        } else {
            notify(
                shared,
                core,
                format!("{}{trigger_name} produced no text.", env.cfg.prefix),
                ToastKind::Warning,
            );
        }
    }

    restore_clipboard(&env, &prev_clip, &prev_extra);
}
