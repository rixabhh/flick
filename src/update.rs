//! Update manifest checking and a small self-replacing batch helper.
//!
//! Flick deliberately has no baked-in repository URL. Set a feed in Settings:
//! `{ "version": "1.1.0", "url": "https://…/Flick.exe", "notes": "…" }`.

use serde::Deserialize;
#[cfg(windows)]
use std::io::Write;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default, alias = "download_url", alias = "downloadUrl")]
    pub url: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub mandatory: bool,
}

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub notes: String,
    pub mandatory: bool,
}

pub fn check(feed: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    let feed = feed.trim();
    if feed.is_empty() {
        return Err("No update feed configured yet.".to_string());
    }
    if !feed.starts_with("https://") && !feed.starts_with("http://") {
        return Err("The update feed must start with http:// or https://.".to_string());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(format!("Flick/{current}"))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(feed)
        .send()
        .map_err(|e| format!("Could not check for updates: {e}"))?;
    let status = resp.status();
    let body = resp
        .text()
        .map_err(|e| format!("Could not read the update feed: {e}"))?;
    if !status.is_success() {
        return Err(format!("Update feed returned HTTP {}.", status.as_u16()));
    }
    let manifest: Manifest =
        serde_json::from_str(&body).map_err(|e| format!("Invalid update feed: {e}"))?;
    if manifest.version.trim().is_empty() {
        return Err("Update feed has no version.".to_string());
    }
    if !manifest.url.starts_with("https://") && !manifest.url.starts_with("http://") {
        return Err("Update feed has an invalid download URL.".to_string());
    }
    if version_newer(&manifest.version, current) {
        Ok(Some(UpdateInfo {
            version: manifest.version.trim().to_string(),
            url: manifest.url,
            notes: manifest.notes,
            mandatory: manifest.mandatory,
        }))
    } else {
        Ok(None)
    }
}

fn version_parts(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u64>().ok())
        .collect()
}

pub fn version_newer(candidate: &str, current: &str) -> bool {
    let a = version_parts(candidate);
    let b = version_parts(current);
    if a.is_empty() {
        return false;
    }
    let len = a.len().max(b.len());
    for index in 0..len {
        let left = a.get(index).copied().unwrap_or(0);
        let right = b.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    false
}

/// Download the new executable and schedule the swap. The caller must exit
/// immediately afterwards.
#[cfg(windows)]
pub fn download_and_install(info: &UpdateInfo) -> Result<PathBuf, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .user_agent(format!("Flick/{}", crate::config::APP_VERSION))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&info.url)
        .send()
        .map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Download failed with HTTP {}.",
            resp.status().as_u16()
        ));
    }
    let bytes = resp.bytes().map_err(|e| format!("Download failed: {e}"))?;
    if bytes.len() < 64 || &bytes[..2] != b"MZ" {
        return Err("The downloaded file is not a Windows executable.".to_string());
    }
    if bytes.len() > 250 * 1024 * 1024 {
        return Err("The downloaded update is unexpectedly large.".to_string());
    }

    let temp = std::env::temp_dir();
    let new_exe = temp.join(format!("flick-update-{}.exe", info.version));
    std::fs::File::create(&new_exe)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|e| format!("Could not save the update: {e}"))?;

    let current = std::env::current_exe()
        .map_err(|e| format!("Could not find the running executable: {e}"))?;
    let bat = temp.join(format!("flick-update-{}.bat", std::process::id()));
    let script = format!(
        "@echo off\r\n\
         setlocal\r\n\
         timeout /t 2 /nobreak >nul\r\n\
         :waitloop\r\n\
         tasklist /FI \"PID eq {pid}\" 2>NUL | find \"{pid}\" >NUL\r\n\
         if not errorlevel 1 (\r\n\
         \x20 timeout /t 1 /nobreak >nul\r\n\
         \x20 goto waitloop\r\n\
         )\r\n\
         copy /Y \"{new}\" \"{old}\" >nul\r\n\
         start \"\" \"{old}\"\r\n\
         del \"%~f0\"\r\n",
        pid = std::process::id(),
        new = new_exe.display(),
        old = current.display(),
    );
    std::fs::write(&bat, script).map_err(|e| format!("Could not prepare the updater: {e}"))?;

    std::process::Command::new("cmd.exe")
        .args(["/C", "start", "", "/MIN"])
        .arg(&bat)
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| format!("Could not start the updater: {e}"))?;
    Ok(new_exe)
}

#[cfg(not(windows))]
pub fn download_and_install(_info: &UpdateInfo) -> Result<PathBuf, String> {
    Err("In-app installation is not available on this platform yet. Download the signed package from the release page.".to_string())
}
