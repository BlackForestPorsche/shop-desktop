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
/// Longest message written; the web page can send any text.
const MAX_MESSAGE_CHARS: usize = 2000;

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

/// Hide every secret that follows `marker` (lower case ASCII), up to white space, a
/// quote or one of `stops`.
fn redact_after(text: &str, marker: &str, stops: &[char]) -> String {
    // ASCII lower case keeps every byte position, also around non-ASCII text.
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while let Some(found) = lower[pos..].find(marker) {
        let start = pos + found + marker.len();
        let end = text[start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || stops.contains(&c))
            .map(|i| start + i)
            .unwrap_or(text.len());
        out.push_str(&text[pos..start]);
        if start < end {
            out.push_str("[redacted]");
        }
        pos = end;
    }
    out.push_str(&text[pos..]);
    out
}

fn redact(text: &str) -> String {
    let text = redact_after(text, "bearer ", &[]);
    redact_after(&text, "bf_shop_gate=", &[';'])
}

/// Redact first, so a cut can never leave half a marker behind. Then one line, limited length.
fn log_text(message: &str) -> String {
    let safe = redact(message);
    let mut out = String::new();
    for (count, c) in safe.chars().enumerate() {
        if count >= MAX_MESSAGE_CHARS {
            out.push_str("...[cut]");
            break;
        }
        if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
            out.extend(c.escape_default());
        } else {
            out.push(c);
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
        log_text(message)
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
    fn redacts_every_token_next_to_non_ascii_text() {
        // The Kelvin sign and the dotted I change length in a full lower-casing.
        let s = redact(
            "\u{212A}\u{0130} é Bearer one.é.two, BEARER three bf_shop_gate=four; BF_SHOP_GATE=five é",
        );
        for secret in ["one", "two", "three", "four", "five"] {
            assert!(!s.contains(secret), "{secret} left in {s}");
        }
        assert_eq!(s.matches("[redacted]").count(), 4);
        assert!(s.ends_with(" é"));
        assert_eq!(redact("bearer "), "bearer ");
        assert_eq!(redact("no secrets here"), "no secrets here");
    }

    #[test]
    fn page_text_stays_on_one_short_line() {
        assert_eq!(log_text("a\r\n2030 [info] b"), "a\\r\\n2030 [info] b");
        let long = log_text(&"é".repeat(5000));
        assert_eq!(long.chars().filter(|c| *c == 'é').count(), MAX_MESSAGE_CHARS);
        assert!(long.ends_with("...[cut]"));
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
