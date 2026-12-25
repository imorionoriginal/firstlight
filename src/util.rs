//! Paths, logging and small helpers.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP: &str = "Firstlight";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

/// `FIRSTLIGHT_LOCALAPPDATA` points tests at a copy instead of the real Roblox files.
pub fn local_app_data() -> PathBuf {
    let test = env_dir("FIRSTLIGHT_LOCALAPPDATA");
    if test.as_os_str().is_empty() { env_dir("LOCALAPPDATA") } else { test }
}

pub fn roaming_app_data() -> PathBuf {
    env_dir("APPDATA")
}

/// Data folder. `FIRSTLIGHT_HOME` overrides it (portable use and tests).
pub fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| match std::env::var_os("FIRSTLIGHT_HOME") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => local_app_data().join(APP),
    })
}

pub fn is_portable() -> bool {
    std::env::var_os("FIRSTLIGHT_HOME").is_some_and(|v| !v.is_empty())
}

pub fn versions_dir() -> PathBuf {
    home().join("versions")
}

pub fn mods_dir() -> PathBuf {
    home().join("mods")
}

pub fn installed_exe() -> PathBuf {
    home().join("Firstlight.exe")
}

pub fn roblox_data() -> PathBuf {
    local_app_data().join("Roblox")
}

pub fn store_data() -> PathBuf {
    local_app_data().join("RobloxPCGDK")
}

/// Write through a temporary file so that a crash never leaves half a file behind.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

static LOG: Mutex<Option<fs::File>> = Mutex::new(None);

pub fn log(line: impl AsRef<str>) {
    let mut guard = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let dir = home().join("logs");
        if fs::create_dir_all(&dir).is_err() {
            return;
        }
        let path = dir.join("firstlight.log");
        if fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
            let _ = fs::rename(&path, dir.join("firstlight.old.log"));
        }
        *guard = fs::OpenOptions::new().create(true).append(true).open(path).ok();
    }
    if let Some(f) = guard.as_mut() {
        let _ = writeln!(f, "{} [{}] {}", now(), std::process::id(), line.as_ref());
    }
}

pub fn fmt_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
    }
}

pub fn fmt_duration(secs: u64) -> String {
    let (h, m) = (secs / 3600, secs % 3600 / 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else if m == 0 {
        format!("{secs} s")
    } else {
        format!("{m} min")
    }
}

pub fn fmt_ago(ts: u64) -> String {
    let d = now().saturating_sub(ts);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86399 => format!("{} h ago", d / 3600),
        86400..=172799 => "yesterday".into(),
        _ => format!("{} days ago", d / 86400),
    }
}

pub fn md5_hex(data: &[u8]) -> String {
    use md5::Digest;
    md5::Md5::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Folder size, following nothing outside of it.
pub fn dir_size(path: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(path) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(ft) if ft.is_dir() => dir_size(&e.path()),
            Ok(ft) if ft.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_sessions_are_not_zero_minutes() {
        assert_eq!(fmt_duration(8), "8 s");
        assert_eq!(fmt_duration(59), "59 s");
        assert_eq!(fmt_duration(60), "1 min");
        assert_eq!(fmt_duration(3725), "1 h 2 min");
    }
}
