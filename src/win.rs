//! Win32 plumbing: clipboard, keystroke injection, raw input, tray, and shells.

use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, POINT, TRUE, WPARAM,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, GetKeyboardState, HKL, INPUT, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, ToUnicodeEx, VIRTUAL_KEY,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK,
    RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_ERROR, NIIF_INFO, NIIF_NOSOUND,
    NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW, DestroyMenu, DispatchMessageW,
    FindWindowW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE, LoadIconW, LoadImageW,
    MB_ICONERROR, MB_ICONWARNING, MF_SEPARATOR, MF_STRING, MSG, MessageBoxW, PostMessageW,
    RegisterClassExW, SW_MINIMIZE, SetForegroundWindow, ShowWindow, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, WM_KEYDOWN, WM_SYSKEYDOWN, WNDCLASSEXW, WNDPROC,
    WS_OVERLAPPEDWINDOW,
};

pub const CF_UNICODETEXT: u32 = 13;
pub const SELF_INPUT_TAG: usize = 0x464C4B; // "FLK"
pub const WM_TRAYICON: u32 = 0x8001;
pub const TRAY_ID: u32 = 1001;
pub const MENU_OPEN: usize = 1001;
pub const MENU_EXIT: usize = 1002;
pub const MENU_PAUSE: usize = 1003;
pub const HOTKEY_REPLY: i32 = 2001;

const VK_BACK: u16 = 0x08;
const VK_TAB: u16 = 0x09;
const VK_RETURN: u16 = 0x0D;
const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;
const VK_CAPITAL: u16 = 0x14;
const VK_ESCAPE: u16 = 0x1B;
const VK_LEFT: u16 = 0x25;
const VK_RIGHT: u16 = 0x27;
const VK_LSHIFT: u16 = 0xA0;
const VK_RSHIFT: u16 = 0xA1;
const VK_LCONTROL: u16 = 0xA2;
const VK_RCONTROL: u16 = 0xA3;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_REPLACER_OUTPUT: usize = 65_536;

#[derive(Clone, Copy, Debug, Default)]
pub struct ClipboardFormats {
    pub exclude: u32,
    pub no_history: u32,
    pub no_cloud: u32,
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn register_clipboard_formats() -> ClipboardFormats {
    unsafe {
        ClipboardFormats {
            exclude: RegisterClipboardFormatW(
                wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr(),
            ),
            no_history: RegisterClipboardFormatW(wide("CanIncludeInClipboardHistory").as_ptr()),
            no_cloud: RegisterClipboardFormatW(wide("CanUploadToCloudClipboard").as_ptr()),
        }
    }
}

pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

pub fn clipboard_owner() -> isize {
    unsafe { GetClipboardOwner() as isize }
}

pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn get_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            thread::sleep(Duration::from_millis(15));
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
        }
        let result = {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                None
            } else {
                let ptr = GlobalLock(handle as HGLOBAL);
                if ptr.is_null() {
                    None
                } else {
                    let size = GlobalSize(handle as HGLOBAL);
                    let text = if size == 0 {
                        None
                    } else {
                        let units = (size / 2).min(8 * 1024 * 1024);
                        let slice = std::slice::from_raw_parts(ptr as *const u16, units);
                        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                        Some(String::from_utf16_lossy(&slice[..end]))
                    };
                    GlobalUnlock(handle as HGLOBAL);
                    text
                }
            }
        };
        CloseClipboard();
        result
    }
}

/// Capture only the explicit current selection, restoring the user's text and
/// non-text clipboard formats after the copy transaction finishes.
pub fn capture_selection(
    owner: isize,
    key_delay_ms: u32,
    formats: ClipboardFormats,
) -> Result<String, String> {
    let previous_text = get_clipboard_text();
    let previous_formats = snapshot_nontext_clipboard(formats);
    let marker = format!("flick-selection-{}", std::process::id());
    if !set_clipboard_text(&marker, owner, &[], formats) {
        return Err("Flick could not prepare the clipboard for selection capture.".into());
    }
    if !wait_modifiers_released(Duration::from_millis(800)) || !send_ctrl(0x43) {
        restore_clipboard(previous_text.as_deref(), &previous_formats, owner, formats);
        return Err("Flick could not ask the active app to copy the selection.".into());
    }
    std::thread::sleep(Duration::from_millis(key_delay_ms.max(60) as u64));
    let captured = get_clipboard_text().filter(|text| text != &marker);
    restore_clipboard(previous_text.as_deref(), &previous_formats, owner, formats);
    captured.ok_or_else(|| {
        "No selected text was found. Select the message, then open Reply again.".into()
    })
}

fn restore_clipboard(
    text: Option<&str>,
    extra: &[(u32, Vec<u8>)],
    owner: isize,
    formats: ClipboardFormats,
) {
    let _ = set_clipboard_text(text.unwrap_or_default(), owner, extra, formats);
}

pub fn paste_at_cursor(text: &str, owner: isize, formats: ClipboardFormats) -> bool {
    set_clipboard_text(text, owner, &[], formats) && send_paste_only()
}

fn shortcut_parts(shortcut: &str) -> Option<(u32, u32)> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    };
    let Ok(normalized) = crate::shortcuts::normalize(shortcut) else {
        return None;
    };
    let mut modifiers = MOD_NOREPEAT;
    let mut key = None;
    for part in normalized.split('+') {
        match part {
            "Ctrl" => modifiers |= MOD_CONTROL,
            "Alt" => modifiers |= MOD_ALT,
            "Shift" => modifiers |= MOD_SHIFT,
            "Cmd" => modifiers |= MOD_WIN,
            "Space" => key = Some(0x20),
            value if value.len() == 1 => key = value.bytes().next().map(u32::from),
            value if value.starts_with('F') => {
                key = value[1..].parse::<u32>().ok().map(|number| 0x6F + number)
            }
            _ => return None,
        }
    }
    Some((modifiers, key?))
}

pub fn register_hotkey(hwnd: isize, id: i32, shortcut: &str) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
    let Some((modifiers, key)) = shortcut_parts(shortcut) else {
        return false;
    };
    unsafe { RegisterHotKey(hwnd as _, id, modifiers, key) != 0 }
}

pub fn unregister_hotkey(hwnd: isize, id: i32) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
    unsafe {
        UnregisterHotKey(hwnd as _, id);
    }
}

fn alloc_clipboard_bytes(bytes: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if hmem.is_null() {
            return None;
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            GlobalFree(hmem);
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        GlobalUnlock(hmem);
        Some(hmem)
    }
}

pub fn set_clipboard_text(
    text: &str,
    owner: isize,
    extras: &[(u32, Vec<u8>)],
    formats: ClipboardFormats,
) -> bool {
    unsafe {
        if OpenClipboard(owner as HWND) == 0 {
            return false;
        }
        let mut ok = false;
        'outer: {
            if EmptyClipboard() == 0 {
                break 'outer;
            }
            let mut utf16: Vec<u8> = Vec::with_capacity((text.len() + 1) * 2);
            for unit in text.encode_utf16() {
                utf16.extend_from_slice(&unit.to_le_bytes());
            }
            utf16.extend_from_slice(&0u16.to_le_bytes());
            let Some(hmem) = alloc_clipboard_bytes(&utf16) else {
                break 'outer;
            };
            if SetClipboardData(CF_UNICODETEXT, hmem as HANDLE).is_null() {
                GlobalFree(hmem);
                break 'outer;
            }
            for (fmt, value) in [
                (formats.exclude, 1u32),
                (formats.no_history, 0u32),
                (formats.no_cloud, 0u32),
            ] {
                if fmt == 0 {
                    continue;
                }
                if let Some(h) = alloc_clipboard_bytes(&value.to_le_bytes()) {
                    if SetClipboardData(fmt, h as HANDLE).is_null() {
                        GlobalFree(h);
                    }
                }
            }
            for (fmt, blob) in extras {
                if *fmt == CF_UNICODETEXT {
                    continue;
                }
                if let Some(h) = alloc_clipboard_bytes(blob) {
                    if SetClipboardData(*fmt, h as HANDLE).is_null() {
                        GlobalFree(h);
                    }
                }
            }
            ok = true;
        }
        CloseClipboard();
        ok
    }
}

pub fn snapshot_nontext_clipboard(formats: ClipboardFormats) -> Vec<(u32, Vec<u8>)> {
    let mut saved = Vec::new();
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return saved;
        }
        let mut fmt = 0u32;
        loop {
            fmt = EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            if matches!(fmt, 1 | 2 | 3 | 7 | 13 | 14 | 0x80) {
                continue;
            }
            if fmt == formats.exclude || fmt == formats.no_history || fmt == formats.no_cloud {
                continue;
            }
            let handle = GetClipboardData(fmt);
            if handle.is_null() {
                continue;
            }
            let size = GlobalSize(handle as HGLOBAL);
            if size == 0 || size > 16 * 1024 * 1024 {
                continue;
            }
            let ptr = GlobalLock(handle as HGLOBAL);
            if ptr.is_null() {
                continue;
            }
            let bytes = std::slice::from_raw_parts(ptr as *const u8, size).to_vec();
            GlobalUnlock(handle as HGLOBAL);
            saved.push((fmt, bytes));
        }
        CloseClipboard();
    }
    saved
}

fn key_input(vk: VIRTUAL_KEY, flags: u32) -> INPUT {
    let mut input: INPUT = unsafe { std::mem::zeroed() };
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous.ki = KEYBDINPUT {
        wVk: vk,
        wScan: 0,
        dwFlags: flags,
        time: 0,
        dwExtraInfo: SELF_INPUT_TAG,
    };
    input
}

fn unicode_input(unit: u16, flags: u32) -> INPUT {
    let mut input: INPUT = unsafe { std::mem::zeroed() };
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous.ki = KEYBDINPUT {
        wVk: 0,
        wScan: unit,
        dwFlags: KEYEVENTF_UNICODE | flags,
        time: 0,
        dwExtraInfo: SELF_INPUT_TAG,
    };
    input
}

fn send_inputs(inputs: &[INPUT]) -> u32 {
    if inputs.is_empty() {
        return 0;
    }
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    }
}

pub fn modifiers_down() -> bool {
    for vk in [VK_SHIFT, VK_CONTROL, VK_MENU, 0x5B, 0x5C] {
        if unsafe { GetAsyncKeyState(vk as i32) } & (0x8000u16 as i16) != 0 {
            return true;
        }
    }
    false
}

pub fn wait_modifiers_released(timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !modifiers_down() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    !modifiers_down()
}

pub fn send_ctrl(vk: u16) -> bool {
    let inputs = [
        key_input(VK_CONTROL, 0),
        key_input(vk, 0),
        key_input(vk, KEYEVENTF_KEYUP),
        key_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    let sent = send_inputs(&inputs);
    thread::sleep(Duration::from_millis(10));
    sent == inputs.len() as u32
}

pub fn send_paste_only() -> bool {
    send_ctrl(0x56)
}

pub fn replace_last_chars(text: &str, count: usize, expected_hwnd: isize) -> bool {
    if foreground_window() != expected_hwnd || modifiers_down() {
        return false;
    }
    let mut inputs = Vec::with_capacity(8 + text.encode_utf16().count() * 2);
    inputs.push(key_input(VK_SHIFT, 0));
    for _ in 0..count {
        inputs.push(key_input(VK_LEFT, 0));
        inputs.push(key_input(VK_LEFT, KEYEVENTF_KEYUP));
    }
    inputs.push(key_input(VK_SHIFT, KEYEVENTF_KEYUP));
    for unit in text.encode_utf16() {
        inputs.push(unicode_input(unit, 0));
        inputs.push(unicode_input(unit, KEYEVENTF_KEYUP));
    }
    send_inputs(&inputs) == inputs.len() as u32
}

fn send_right_deselect() {
    let inputs = [key_input(VK_RIGHT, 0), key_input(VK_RIGHT, KEYEVENTF_KEYUP)];
    send_inputs(&inputs);
}

fn attach_to_foreground() -> (isize, u32, bool) {
    let fg = foreground_window();
    if fg == 0 {
        return (0, 0, false);
    }
    let fg_tid = unsafe { GetWindowThreadProcessId(fg as HWND, std::ptr::null_mut()) };
    let our_tid = unsafe { GetCurrentThreadId() };
    let attached = fg_tid != 0
        && fg_tid != our_tid
        && unsafe { AttachThreadInput(our_tid, fg_tid, TRUE) } != 0;
    (fg, fg_tid, attached)
}

fn detach_from(fg_tid: u32, attached: bool) {
    if attached {
        let our_tid = unsafe { GetCurrentThreadId() };
        unsafe {
            AttachThreadInput(our_tid, fg_tid, 0);
        }
    }
}

/// Select-all + copy, returning the field text and the clipboard that was
/// there before. The non-text snapshot makes an image/file clipboard survive.
pub fn grab_field_text(
    owner: isize,
    key_delay_ms: u32,
    formats: ClipboardFormats,
) -> (Option<String>, Option<String>, Vec<(u32, Vec<u8>)>) {
    let prev = get_clipboard_text();
    let prev_extra = snapshot_nontext_clipboard(formats);
    let (fg, fg_tid, attached) = attach_to_foreground();
    if fg == 0 {
        return (None, prev, prev_extra);
    }
    let mut result = None;
    let mut timed_out = true;

    unsafe {
        if OpenClipboard(owner as HWND) != 0 {
            EmptyClipboard();
            CloseClipboard();
        }
    }
    let seq_after_clear = clipboard_sequence();

    if wait_modifiers_released(Duration::from_secs(1)) && foreground_window() == fg {
        send_ctrl(0x41); // Ctrl+A
        thread::sleep(Duration::from_millis(key_delay_ms as u64));
        if foreground_window() == fg {
            send_ctrl(0x43); // Ctrl+C
            for _ in 0..50 {
                thread::sleep(Duration::from_millis(20));
                if clipboard_sequence() != seq_after_clear {
                    timed_out = false;
                    result = get_clipboard_text();
                    if result.as_deref().is_some_and(str::is_empty) {
                        result = None;
                    }
                    break;
                }
            }
        }
    }

    detach_from(fg_tid, attached);

    if timed_out && foreground_window() == fg {
        send_right_deselect();
    }
    (result, prev, prev_extra)
}

pub fn paste_text(text: &str, owner: isize, key_delay_ms: u32, formats: ClipboardFormats) -> bool {
    let (fg, fg_tid, attached) = attach_to_foreground();
    if fg == 0 {
        return false;
    }
    let mut ok = false;
    if set_clipboard_text(text, owner, &[], formats) {
        thread::sleep(Duration::from_millis(key_delay_ms as u64));
        if wait_modifiers_released(Duration::from_secs(1)) && foreground_window() == fg {
            send_ctrl(0x41); // Ctrl+A
            thread::sleep(Duration::from_millis(key_delay_ms as u64));
            if foreground_window() == fg {
                send_ctrl(0x56); // Ctrl+V
                thread::sleep(Duration::from_millis(20));
                ok = true;
            }
        }
    }
    detach_from(fg_tid, attached);
    ok
}

pub fn retry_paste(
    text: &str,
    owner: isize,
    key_delay_ms: u32,
    formats: ClipboardFormats,
    abort: &std::sync::atomic::AtomicBool,
) -> bool {
    for _ in 0..5 {
        if abort.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        if paste_text(text, owner, key_delay_ms, formats) {
            return true;
        }
        thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Convert a VKey to one or more characters using the foreground layout.
pub fn vkey_to_chars(vkey: u16, scan_code: u16) -> Vec<char> {
    let mut key_state = [0u8; 256];
    unsafe {
        GetKeyboardState(key_state.as_mut_ptr());
    }
    for mod_vk in [
        VK_SHIFT,
        VK_CONTROL,
        VK_MENU,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LCONTROL,
        VK_RCONTROL,
    ] {
        let down = unsafe { GetAsyncKeyState(mod_vk as i32) } & (0x8000u16 as i16) != 0;
        key_state[mod_vk as usize] = if down { 0x80 } else { 0 };
    }
    let caps = unsafe { GetAsyncKeyState(VK_CAPITAL as i32) };
    key_state[VK_CAPITAL as usize] = if caps & 0x0001 != 0 { 0x01 } else { 0 };
    if key_state[VK_CONTROL as usize] & 0x80 != 0 {
        return Vec::new();
    }

    let fg = foreground_window();
    let tid = if fg != 0 {
        unsafe { GetWindowThreadProcessId(fg as HWND, std::ptr::null_mut()) }
    } else {
        0
    };
    let layout: HKL = unsafe { GetKeyboardLayout(tid) };
    let mut buf = [0u16; 8];
    let ret = unsafe {
        ToUnicodeEx(
            vkey as u32,
            scan_code as u32,
            key_state.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as i32,
            0,
            layout,
        )
    };
    if ret <= 0 {
        return Vec::new();
    }
    let count = (ret as usize).min(buf.len());
    String::from_utf16_lossy(&buf[..count])
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

pub fn vkey_is_backspace(vkey: u16) -> bool {
    vkey == VK_BACK
}
pub fn vkey_clears_buffer(vkey: u16) -> bool {
    matches!(
        vkey,
        VK_RETURN | VK_ESCAPE | VK_TAB | 0x25 | 0x26 | 0x27 | 0x28 | 0x21 | 0x22 | 0x23 | 0x24
    )
}

pub fn set_foreground(hwnd: isize) {
    if hwnd != 0 {
        unsafe {
            SetForegroundWindow(hwnd as HWND);
        }
    }
}

/// Clip the frameless window to a rounded region so the panel has true rounded
/// corners instead of an opaque square behind the rounded drawing.
pub fn round_main_window(title: &str, radius: u32) {
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    static LAST: AtomicU64 = AtomicU64::new(0);

    let title = wide(title);
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(hwnd, &mut rect) == 0 {
            return;
        }
        let key = ((rect.right as u64) << 32) | rect.bottom as u64;
        if LAST.swap(key, Ordering::Relaxed) == key {
            return;
        }
        let dpi = GetDpiForWindow(hwnd).max(96);
        let r = ((radius * dpi / 96).max(2)) as i32;
        let region = CreateRoundRectRgn(0, 0, rect.right + 1, rect.bottom + 1, r * 2, r * 2);
        if !region.is_null() {
            SetWindowRgn(hwnd, region, TRUE);
        }
    }
}

/// Minimize the frameless Slint window. Winit registers its window as class
/// "Window Class"; the title is our only stable handle from inside Slint.
pub fn minimize_main_window(title: &str) {
    let title = wide(title);
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_MINIMIZE);
        }
    }
}

pub fn show_message_box(title: &str, message: &str, error: bool) {
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide(title).as_ptr(),
            if error { MB_ICONERROR } else { MB_ICONWARNING },
        );
    }
}

// ---------------------------------------------------------------- shell

fn shell_temp_path(suffix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "flick-shell-{}-{}{}",
        std::process::id(),
        nanos,
        suffix
    ))
}

pub fn run_shell_command(command: &str) -> Result<String, String> {
    let out_path = shell_temp_path(".out");
    let err_path = shell_temp_path(".err");
    let out_file = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let err_file = std::fs::File::create(&err_path).map_err(|e| e.to_string())?;

    let mut child = std::process::Command::new("cmd.exe")
        .args(["/C", command])
        .stdout(out_file)
        .stderr(err_file)
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                return Err(e.to_string());
            }
        }
    }

    if timed_out {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let _ = child.wait();
    }
    let code = child.wait().ok().and_then(|s| s.code());
    let mut output = std::fs::read(&out_path).unwrap_or_default();
    let stderr = std::fs::read(&err_path).unwrap_or_default();
    let _ = std::fs::remove_file(&out_path);
    let _ = std::fs::remove_file(&err_path);

    if timed_out {
        return Err("command timed out after 3s".to_string());
    }
    if output.len() > MAX_REPLACER_OUTPUT {
        return Err(format!(
            "command output exceeded {} bytes",
            MAX_REPLACER_OUTPUT
        ));
    }
    while output.last().is_some_and(|b| *b == b'\r' || *b == b'\n') {
        output.pop();
    }
    let text = String::from_utf8_lossy(&output).trim().to_string();
    if text.is_empty() {
        let err_text = String::from_utf8_lossy(&stderr).trim().to_string();
        if !err_text.is_empty() {
            return Err(err_text.chars().take(120).collect());
        }
        return Err(format!(
            "command produced no output (exit {})",
            code.unwrap_or(-1)
        ));
    }
    Ok(text)
}

// ---------------------------------------------------------------- tray

fn tray_icon_file() -> PathBuf {
    let path = std::env::temp_dir().join("flick-icon.ico");
    let bytes = include_bytes!("../assets/flick.ico");
    let needs_write = std::fs::metadata(&path)
        .map(|m| m.len() != bytes.len() as u64)
        .unwrap_or(true);
    if needs_write {
        let _ = std::fs::write(&path, bytes);
    }
    path
}

fn load_app_icon() -> HANDLE {
    unsafe {
        let path = wide(&tray_icon_file().to_string_lossy());
        let icon = LoadImageW(
            std::ptr::null_mut(),
            path.as_ptr(),
            IMAGE_ICON,
            0,
            0,
            LR_LOADFROMFILE | LR_DEFAULTSIZE,
        );
        if !icon.is_null() {
            return icon;
        }
        LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
    }
}

fn copy_wide<const N: usize>(dst: &mut [u16; N], text: &str) {
    let encoded: Vec<u16> = text.encode_utf16().take(N.saturating_sub(1)).collect();
    for (slot, value) in dst.iter_mut().zip(encoded.into_iter()) {
        *slot = value;
    }
    if N > 0 {
        dst[N - 1] = 0;
    }
}

pub fn add_tray(hwnd: isize) -> bool {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd as HWND;
        nid.uID = TRAY_ID;
        nid.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_MESSAGE;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = load_app_icon();
        copy_wide(&mut nid.szTip, "Flick \u{2014} type, transform, done");
        if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
            return false;
        }
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &nid);
        true
    }
}

pub fn remove_tray(hwnd: isize) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd as HWND;
        nid.uID = TRAY_ID;
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

pub fn notify_tray(hwnd: isize, title: &str, message: &str, kind: crate::shared::ToastKind) {
    if hwnd == 0 {
        return;
    }
    use crate::shared::ToastKind;
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd as HWND;
        nid.uID = TRAY_ID;
        nid.uFlags = NIF_INFO;
        copy_wide(&mut nid.szInfoTitle, title);
        copy_wide(&mut nid.szInfo, message);
        nid.dwInfoFlags = match kind {
            ToastKind::Success | ToastKind::Info => NIIF_INFO,
            ToastKind::Warning => NIIF_WARNING,
            ToastKind::Error => NIIF_ERROR,
        } | NIIF_NOSOUND;
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn show_tray_menu(hwnd: isize, paused: bool) {
    unsafe {
        SetForegroundWindow(hwnd as HWND);
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, MENU_OPEN, wide("Open Flick").as_ptr());
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_PAUSE,
            wide(if paused {
                "Resume Flick"
            } else {
                "Pause Flick"
            })
            .as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, MENU_EXIT, wide("Exit Flick").as_ptr());
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd as HWND,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd as HWND, 0, 0, 0);
    }
}

// ---------------------------------------------------------------- window

pub fn create_engine_window(wndproc: WNDPROC, class_name: &str, title: &str) -> Option<isize> {
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class = wide(class_name);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = wndproc;
        wc.hInstance = hinstance;
        wc.hIcon = load_app_icon();
        wc.lpszClassName = class.as_ptr();
        let atom = RegisterClassExW(&wc);
        if atom == 0 && GetLastError() != 1410 {
            return None;
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide(title).as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            None
        } else {
            Some(hwnd as isize)
        }
    }
}

pub fn register_raw_input(hwnd: isize) -> bool {
    unsafe {
        let rid = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x06,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd as HWND,
        };
        RegisterRawInputDevices(&rid, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) != 0
    }
}

pub fn run_message_loop() {
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Returns `(vkey, make_code)` for a real key-down event, ignoring our own
/// injected keystrokes and key-up repeats.
pub fn read_raw_keyboard(lparam: LPARAM) -> Option<(u16, u16)> {
    unsafe {
        let mut size = 0u32;
        let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
        let ret = GetRawInputData(
            lparam as *mut c_void,
            RID_INPUT,
            std::ptr::null_mut(),
            &mut size,
            header_size,
        );
        if ret == u32::MAX || size == 0 {
            return None;
        }
        let words = (size as usize + 7) / 8;
        let mut buffer = vec![0u64; words];
        let mut read = size;
        let ret = GetRawInputData(
            lparam as *mut c_void,
            RID_INPUT,
            buffer.as_mut_ptr() as *mut c_void,
            &mut read,
            header_size,
        );
        if ret == u32::MAX {
            return None;
        }
        let raw = &*(buffer.as_ptr() as *const RAWINPUT);
        if raw.header.dwType != RIM_TYPEKEYBOARD {
            return None;
        }
        let kb = &raw.data.keyboard;
        if kb.ExtraInformation as usize == SELF_INPUT_TAG {
            return None;
        }
        if kb.Message == WM_KEYDOWN || kb.Message == WM_SYSKEYDOWN {
            Some((kb.VKey, kb.MakeCode))
        } else {
            None
        }
    }
}

pub fn tray_menu_command(wparam: WPARAM) -> usize {
    (wparam & 0xFFFF) as usize
}

pub fn message_tray_event(lparam: LPARAM) -> u32 {
    // NOTIFYICON_VERSION_4 packs the event in LOWORD; older shells put the
    // window message there directly.
    (lparam as u32) & 0xFFFF
}
