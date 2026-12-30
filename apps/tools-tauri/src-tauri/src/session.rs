//! Shared widget session file — same paths Electron Tools / Plasma use.
//! Linux: `$XDG_DATA_HOME/blackforest-tools/widget-session.json`
//! Windows: `%LOCALAPPDATA%\blackforest-tools\widget-session.json`

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const DIR_NAME: &str = "blackforest-tools";
pub const FILE_NAME: &str = "widget-session.json";
pub const SHOP_BASE: &str = "https://shop.blackforestautomotive.com";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WidgetSession {
    pub token: String,
    pub expires_at: String,
    #[serde(default)]
    pub person: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub login_at: String,
}

impl WidgetSession {
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        match DateTime::parse_from_rfc3339(&self.expires_at) {
            Ok(exp) => exp.with_timezone(&Utc) <= now,
            Err(_) => true,
        }
    }
}

pub fn data_home() -> PathBuf {
    if cfg!(windows) {
        dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
    } else {
        dirs::data_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".local")
                .join("share")
        })
    }
}

pub fn session_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("BF_TOOLS_SESSION_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if cfg!(windows) {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
            .join(DIR_NAME)
    } else {
        data_home().join(DIR_NAME)
    }
}

pub fn session_file_path() -> PathBuf {
    session_dir().join(FILE_NAME)
}

pub fn ensure_session_dir() -> io::Result<PathBuf> {
    let dir = session_dir();
    fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

pub fn peek_session_at(path: &Path) -> Option<WidgetSession> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn peek_session() -> Option<WidgetSession> {
    peek_session_at(&session_file_path())
}

pub fn read_session() -> Option<WidgetSession> {
    let session = peek_session()?;
    if session.is_expired(Utc::now()) {
        None
    } else {
        Some(session)
    }
}

/// The session this program last wrote or saw. `session_watch` compares the file with
/// it, so it reacts to other programs only.
static TRACKED: parking_lot::Mutex<Option<WidgetSession>> = parking_lot::const_mutex(None);

pub fn track(session: Option<WidgetSession>) {
    *TRACKED.lock() = session;
}

pub fn tracked() -> Option<WidgetSession> {
    TRACKED.lock().clone()
}

pub fn write_session(session: &WidgetSession) -> io::Result<PathBuf> {
    if session.token.is_empty() || session.expires_at.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "session requires token and expiresAt",
        ));
    }
    ensure_session_dir()?;
    let file = session_file_path();
    let tmp = file.with_extension("json.tmp");
    let payload = serde_json::to_vec(session)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp, payload)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &file)?;
    track(Some(session.clone()));
    Ok(file)
}

pub fn clear_session() -> io::Result<()> {
    track(None);
    let file = session_file_path();
    match fs::remove_file(&file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn purge_expired_session() -> bool {
    match peek_session() {
        Some(s) if s.is_expired(Utc::now()) => {
            let _ = clear_session();
            true
        }
        _ => false,
    }
}

pub fn session_id(session: &WidgetSession) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(session.token.as_bytes());
    hex::encode(&digest[..8])
}

pub fn shop_home_from_env() -> String {
    std::env::var("BF_SHOP_URL")
        .or_else(|_| std::env::var("BLACKFOREST_SHOP_URL"))
        .unwrap_or_else(|_| format!("{SHOP_BASE}/"))
}

/// Serialize tests that mutate `BF_TOOLS_SESSION_DIR` / shared session paths.
#[cfg(test)]
pub fn test_env_lock() -> parking_lot::MutexGuard<'static, ()> {
    use parking_lot::Mutex;
    use std::sync::OnceLock;
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(())).lock()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn round_trip_session_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let session = WidgetSession {
            token: "tok".into(),
            expires_at: (Utc::now() + Duration::from_secs(3600))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            person: "logan".into(),
            role: "desk".into(),
            login_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        };
        fs::write(&path, serde_json::to_vec(&session).unwrap()).unwrap();
        let got = peek_session_at(&path).unwrap();
        assert_eq!(got.token, "tok");
        assert_eq!(got.person, "logan");
        assert!(!got.is_expired(Utc::now()));
    }
}
