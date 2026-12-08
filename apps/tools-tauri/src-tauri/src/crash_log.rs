//! File crash/ops log — mirrors Electron `crash-log.js` (redacts tokens/PINs).
//! Nightly backup can copy this file; never upload secrets.

use crate::session::session_dir;
use parking_lot::Mutex;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

const LOG_NAME: &str = "tools-tauri.log";
const MAX_BYTES: u64 = 1024 * 1024;

static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock() -> parking_lot::MutexGuard<'static, ()> {
    LOG_LOCK.get_or_init(|| Mutex::new(())).lock()
}

fn log_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("BF_TOOLS_LOG_DIR") {
        return PathBuf::from(dir);
    }
    if cfg!(windows) {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("blackforest-tools")
    } else {
        dirs::state_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join(".local").join("state")))
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("blackforest-tools")
    }
}

pub fn log_path() -> PathBuf {
    log_dir().join(LOG_NAME)
}

fn redact(text: &str) -> String {
    let mut out = text.to_string();
    if let Some(idx) = out.to_lowercase().find("bearer ") {
        let start = idx + "bearer ".len();
        let end = out[start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .map(|i| start + i)
            .unwrap_or(out.len());
        if start < end && end <= out.len() {
            out.replace_range(start..end, "[redacted]");
        }
    }
    if let Some(idx) = out.find("bf_shop_gate=") {
        let start = idx + "bf_shop_gate=".len();
        let end = out[start..]
            .find(|c: char| c == ';' || c.is_whitespace() || c == '"' || c == '\'')
            .map(|i| start + i)
            .unwrap_or(out.len());
        if start < end && end <= out.len() {
            out.replace_range(start..end, "[redacted]");
        }
    }
    out
}

pub fn write_log(level: &str, message: &str) {
    let _guard = lock();
    let dir = log_dir();
    let _ = fs::create_dir_all(&dir);
    let path = log_path();
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_BYTES {
            let rotated = dir.join(format!("{LOG_NAME}.1"));
            let _ = fs::rename(&path, rotated);
        }
    }
    let line = format!(
        "{} [{}] pid={} {}\n",
        chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        level,
        std::process::id(),
        redact(message)
    );
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn info(message: impl AsRef<str>) {
    write_log("info", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    write_log("warn", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write_log("error", message.as_ref());
}

fn backup_dir() -> PathBuf {
    session_dir().join("logs-backup")
}

/// Copy redacted ops + hang logs into the shared session dir so nightly Drive
/// backups (which already watch blackforest-tools/) pick them up without
/// digging through XDG state.
pub fn backup_into_session_dir() {
    let dest = backup_dir();
    let _ = fs::create_dir_all(&dest);
    let ops = log_path();
    if ops.is_file() {
        let _ = fs::copy(&ops, dest.join(LOG_NAME));
    }
    let hang = log_dir().join("tools-tauri-hang.log");
    if hang.is_file() {
        let _ = fs::copy(&hang, dest.join("tools-tauri-hang.log"));
    }
    // Rotated sibling if present.
    let rotated = log_dir().join(format!("{LOG_NAME}.1"));
    if rotated.is_file() {
        let _ = fs::copy(&rotated, dest.join(format!("{LOG_NAME}.1")));
    }
}

/// Pointer file next to shared session dir so nightly desk backups find the logs.
pub fn mirror_session_dir_note() {
    backup_into_session_dir();
    let hang = log_dir().join("tools-tauri-hang.log");
    let note = session_dir().join("README-logs.txt");
    let _ = fs::write(
        note,
        format!(
            "Tools Tauri logs (redacted) for nightly Drive backup:\n\
             - ops/crash (live): {}\n\
             - hang/heartbeat (live): {}\n\
             - session mirror: {}/\n\
             - heartbeat crumb: {}/tauri-heartbeat\n\n\
             If the window freezes and is force-killed, the hang log's last heartbeat\n\
             is the last known live moment. Prefer Electron until Cap’n cutover.\n\
             Never paste Bearer/PIN into chat.\n",
            log_path().display(),
            hang.display(),
            backup_dir().display(),
            session_dir().display()
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_bearer_and_gate() {
        let s = redact("Authorization: Bearer abc.def.ghi cookie=bf_shop_gate=sekrit; Path=/");
        assert!(s.contains("[redacted]"));
        assert!(!s.contains("abc.def.ghi"));
        assert!(!s.contains("sekrit"));
    }

    #[test]
    fn backup_into_session_dir_creates_mirror() {
        let _guard = crate::session::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let _ = fs::create_dir_all(&state);
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        std::env::set_var("BF_TOOLS_LOG_DIR", &state);
        // Write the live log directly so concurrent env races cannot skip create.
        let live = state.join(LOG_NAME);
        fs::write(&live, "backup probe line\n").unwrap();
        backup_into_session_dir();
        let mirrored = dir.path().join("logs-backup").join(LOG_NAME);
        assert!(mirrored.is_file(), "expected {}", mirrored.display());
        let text = fs::read_to_string(mirrored).unwrap();
        assert!(text.contains("backup probe line"));
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
        std::env::remove_var("BF_TOOLS_LOG_DIR");
    }
}
