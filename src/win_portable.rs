//! Portable desktop integration used by macOS and Linux.
//!
//! The Windows build keeps its native Win32 implementation. This backend uses
//! the native clipboard through `arboard`, event injection through `enigo`,
//! and content-free active-window identity for focus-safety checks.

use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const MAX_REPLACER_OUTPUT: usize = 65_536;
static CLIPBOARD_OWNER: AtomicIsize = AtomicIsize::new(0);
static CLIPBOARD_HASH: AtomicU64 = AtomicU64::new(0);
static INJECTING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default)]
pub struct ClipboardFormats;

pub fn register_clipboard_formats() -> ClipboardFormats {
    ClipboardFormats
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn target_hash() -> isize {
    let Some(target) = crate::active_target::get() else {
        return 0;
    };
    let mut hasher = DefaultHasher::new();
    target.app_name.hash(&mut hasher);
    target.process_path.hash(&mut hasher);
    target.process_id.hash(&mut hasher);
    target.window_id.hash(&mut hasher);
    (hasher.finish() & isize::MAX as u64) as isize
}

pub fn foreground_window() -> isize {
    target_hash()
}

pub fn clipboard_owner() -> isize {
    let current = get_clipboard_text().unwrap_or_default();
    if hash_text(&current) != CLIPBOARD_HASH.load(Ordering::Relaxed) {
        CLIPBOARD_OWNER.store(0, Ordering::Relaxed);
    }
    CLIPBOARD_OWNER.load(Ordering::Relaxed)
}

pub fn clipboard_sequence() -> u32 {
    let current = get_clipboard_text().unwrap_or_default();
    let hash = hash_text(&current);
    (hash ^ (hash >> 32)) as u32
}

pub fn get_clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

pub fn capture_selection(
    owner: isize,
    key_delay: u32,
    formats: ClipboardFormats,
) -> Result<String, String> {
    let previous = get_clipboard_text();
    let marker = format!("flick-selection-{}", std::process::id());
    if !set_clipboard_text(&marker, owner, &[], formats) || !copy_selection() {
        return Err("Flick could not ask the active app to copy the selection.".into());
    }
    thread::sleep(Duration::from_millis(key_delay.max(60) as u64));
    let captured = get_clipboard_text().filter(|text| text != &marker);
    let _ = set_clipboard_text(previous.as_deref().unwrap_or_default(), owner, &[], formats);
    captured.ok_or_else(|| {
        "No selected text was found. Select the message, then open Reply again.".into()
    })
}

pub fn paste_at_cursor(text: &str, owner: isize, formats: ClipboardFormats) -> bool {
    set_clipboard_text(text, owner, &[], formats) && send_paste_only()
}

pub fn set_clipboard_text(
    text: &str,
    owner: isize,
    _extra: &[(u32, Vec<u8>)],
    _formats: ClipboardFormats,
) -> bool {
    let Ok(mut clipboard) = arboard::Clipboard::new() else {
        return false;
    };
    if clipboard.set_text(text.to_string()).is_err() {
        return false;
    }
    CLIPBOARD_HASH.store(hash_text(text), Ordering::Relaxed);
    CLIPBOARD_OWNER.store(owner, Ordering::Relaxed);
    true
}

fn primary_modifier() -> Key {
    if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    }
}

fn chord(key: Key) -> bool {
    let Ok(mut enigo) = Enigo::new(&Settings::default()) else {
        return false;
    };
    let modifier = primary_modifier();
    INJECTING.store(true, Ordering::Release);
    let sent = enigo.key(modifier, Direction::Press).is_ok()
        && enigo.key(key, Direction::Click).is_ok()
        && enigo.key(modifier, Direction::Release).is_ok();
    thread::sleep(Duration::from_millis(20));
    INJECTING.store(false, Ordering::Release);
    sent
}

pub fn is_injecting() -> bool {
    INJECTING.load(Ordering::Acquire)
}

fn select_all() -> bool {
    chord(Key::Unicode('a'))
}

fn copy_selection() -> bool {
    chord(Key::Unicode('c'))
}

pub fn modifiers_down() -> bool {
    false
}

pub fn wait_modifiers_released(_timeout: Duration) -> bool {
    thread::sleep(Duration::from_millis(20));
    true
}

pub fn send_paste_only() -> bool {
    chord(Key::Unicode('v'))
}

pub fn replace_last_chars(text: &str, count: usize, expected_window: isize) -> bool {
    if expected_window != 0 && foreground_window() != expected_window {
        return false;
    }
    let Ok(mut enigo) = Enigo::new(&Settings::default()) else {
        return false;
    };
    INJECTING.store(true, Ordering::Release);
    for _ in 0..count {
        if enigo.key(Key::Backspace, Direction::Click).is_err() {
            INJECTING.store(false, Ordering::Release);
            return false;
        }
    }
    let sent = enigo.text(text).is_ok();
    thread::sleep(Duration::from_millis(20));
    INJECTING.store(false, Ordering::Release);
    sent
}

pub fn grab_field_text(
    engine_id: isize,
    key_delay: u32,
    _formats: ClipboardFormats,
) -> (Option<String>, Option<String>, Vec<(u32, Vec<u8>)>) {
    let previous = get_clipboard_text();
    if !select_all() {
        return (None, previous, Vec::new());
    }
    thread::sleep(Duration::from_millis(key_delay.max(30) as u64));
    if !copy_selection() {
        return (None, previous, Vec::new());
    }
    thread::sleep(Duration::from_millis(key_delay.max(30) as u64));
    let text = get_clipboard_text();
    if let Some(value) = &text {
        CLIPBOARD_HASH.store(hash_text(value), Ordering::Relaxed);
        CLIPBOARD_OWNER.store(engine_id, Ordering::Relaxed);
    }
    (text, previous, Vec::new())
}

pub fn paste_text(text: &str, engine_id: isize, key_delay: u32, formats: ClipboardFormats) -> bool {
    if !set_clipboard_text(text, engine_id, &[], formats) {
        return false;
    }
    if !select_all() {
        return false;
    }
    thread::sleep(Duration::from_millis(key_delay.max(30) as u64));
    send_paste_only()
}

pub fn retry_paste(
    text: &str,
    engine_id: isize,
    key_delay: u32,
    formats: ClipboardFormats,
    abort: &std::sync::atomic::AtomicBool,
) -> bool {
    for _ in 0..3 {
        if abort.load(Ordering::Relaxed) {
            return false;
        }
        if paste_text(text, engine_id, key_delay, formats) {
            return true;
        }
        thread::sleep(Duration::from_millis(80));
    }
    false
}

pub fn notify_tray(
    _engine_id: isize,
    _title: &str,
    _message: &str,
    _kind: crate::shared::ToastKind,
) {
    // The Slint toast remains the canonical notification until the portable
    // tray host is attached to the platform event loop.
}

pub fn round_main_window(_title: &str, _radius: u32) {}

pub fn minimize_main_window(_title: &str) {}

pub fn run_shell_command(command: &str) -> Result<String, String> {
    let mut child = Command::new("/bin/sh")
        .args(["-c", command])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("command timed out after 3s".to_string());
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if output.stdout.len() > MAX_REPLACER_OUTPUT {
        return Err(format!(
            "command output exceeded {MAX_REPLACER_OUTPUT} bytes"
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !text.is_empty() {
        return Ok(text);
    }
    let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if error.is_empty() {
        Err(format!(
            "command produced no output (exit {})",
            output.status.code().unwrap_or(-1)
        ))
    } else {
        Err(error.chars().take(120).collect())
    }
}
