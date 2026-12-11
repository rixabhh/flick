//! Content-free foreground-window identity used to guard capture and insertion.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveTarget {
    pub app_name: String,
    pub title: String,
    pub process_path: String,
    pub process_id: u64,
    pub window_id: String,
}

/// A failed follow-up lookup must never relax an identity captured earlier.
pub fn matches_target(expected: &ActiveTarget, current: &ActiveTarget) -> bool {
    !expected.app_name.is_empty()
        && expected.app_name == current.app_name
        && (expected.process_path.is_empty() || expected.process_path == current.process_path)
        && (expected.process_id == 0 || expected.process_id == current.process_id)
        && (expected.window_id.is_empty() || expected.window_id == current.window_id)
}

#[cfg(target_os = "windows")]
pub fn get() -> Option<ActiveTarget> {
    use std::path::Path;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return None;
    }
    let mut process_id = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut process_id) };
    if process_id == 0 {
        return None;
    }

    let title = window_title(hwnd);
    let process_path = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
        if process.is_null() {
            String::new()
        } else {
            let mut buffer = vec![0u16; 32_768];
            let mut length = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut length) != 0;
            CloseHandle(process);
            if ok {
                String::from_utf16_lossy(&buffer[..length as usize]).to_ascii_lowercase()
            } else {
                String::new()
            }
        }
    };
    let app_name = Path::new(&process_path)
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if app_name.is_empty() {
        return None;
    }

    Some(ActiveTarget {
        app_name,
        title,
        process_path,
        process_id: process_id as u64,
        window_id: (hwnd as isize).to_string(),
    })
}

#[cfg(target_os = "windows")]
fn window_title(hwnd: windows_sys::Win32::Foundation::HWND) -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW};

    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if length <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; length as usize + 1];
    let copied = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..copied.max(0) as usize]).to_ascii_lowercase()
}

#[cfg(not(target_os = "windows"))]
pub fn get() -> Option<ActiveTarget> {
    let active = active_win_pos_rs::get_active_window().ok()?;
    let app_name = active.app_name.trim().to_ascii_lowercase();
    if app_name.is_empty() {
        return None;
    }
    Some(ActiveTarget {
        app_name,
        title: active.title.to_ascii_lowercase(),
        process_path: active.process_path.to_string_lossy().to_ascii_lowercase(),
        process_id: active.process_id,
        window_id: active.window_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(window: &str) -> ActiveTarget {
        ActiveTarget {
            app_name: "editor".into(),
            title: "document".into(),
            process_path: "c:/apps/editor.exe".into(),
            process_id: 42,
            window_id: window.into(),
        }
    }

    #[test]
    fn identity_contains_no_field_content() {
        let target = ActiveTarget::default();
        assert!(target.app_name.is_empty());
        assert!(target.title.is_empty());
        assert!(target.process_path.is_empty());
    }

    #[test]
    fn guard_rejects_a_changed_window() {
        assert!(matches_target(&target("a"), &target("a")));
        assert!(!matches_target(&target("a"), &target("b")));
    }

    #[test]
    fn guard_does_not_relax_missing_follow_up_identity() {
        let expected = target("a");
        let mut current = expected.clone();
        current.process_path.clear();
        assert!(!matches_target(&expected, &current));
        current = expected.clone();
        current.process_id = 0;
        assert!(!matches_target(&expected, &current));
    }
}
