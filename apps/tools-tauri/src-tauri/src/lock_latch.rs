//! Sticky intentional lock — same `lock-latch.json` Electron uses.
//! Cleared only by intentional unlock / accepted publish; never by timer.

use crate::session::{session_dir, session_id, WidgetSession};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;

const FILE_NAME: &str = "lock-latch.json";
const MAX_REVOKED: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LockLatch {
    pub locked: bool,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub revoked: Vec<String>,
}

pub fn latch_path() -> PathBuf {
    session_dir().join(FILE_NAME)
}

pub fn read_latch() -> Option<LockLatch> {
    let raw = fs::read_to_string(latch_path()).ok()?;
    let data: LockLatch = serde_json::from_str(&raw).ok()?;
    if data.locked {
        Some(data)
    } else {
        None
    }
}

fn write_latch(latch: &LockLatch) -> io::Result<()> {
    let dir = session_dir();
    fs::create_dir_all(&dir)?;
    let file = latch_path();
    let tmp = file.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec(latch).unwrap_or_default())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(tmp, file)?;
    Ok(())
}

pub fn set_latch(source: &str, revoked_session_id: &str) -> LockLatch {
    let previous = read_latch();
    let mut revoked = previous
        .as_ref()
        .map(|p| p.revoked.clone())
        .unwrap_or_default();
    if !revoked_session_id.is_empty() && !revoked.iter().any(|r| r == revoked_session_id) {
        revoked.push(revoked_session_id.to_string());
    }
    if revoked.len() > MAX_REVOKED {
        revoked = revoked.split_off(revoked.len() - MAX_REVOKED);
    }
    let next = LockLatch {
        locked: true,
        at: previous
            .as_ref()
            .map(|p| p.at)
            .filter(|at| *at > 0)
            .unwrap_or_else(|| chrono::Utc::now().timestamp_millis()),
        source: source.to_string(),
        revoked,
    };
    let _ = write_latch(&next);
    next
}

pub fn clear_latch() {
    let file = latch_path();
    let _ = fs::remove_file(file);
}

/// Accept a published Bearer unless it was revoked while latched.
pub fn accepts_publish(session: &WidgetSession) -> bool {
    match read_latch() {
        None => true,
        Some(latch) if !latch.locked => true,
        Some(latch) => {
            let id = session_id(session);
            !latch.revoked.iter().any(|r| r == &id)
        }
    }
}

pub fn lock_info() -> serde_json::Value {
    match read_latch() {
        Some(l) if l.locked => serde_json::json!({
            "locked": true,
            "lockedAt": l.at,
        }),
        _ => serde_json::json!({
            "locked": false,
            "lockedAt": 0,
        }),
    }
}
