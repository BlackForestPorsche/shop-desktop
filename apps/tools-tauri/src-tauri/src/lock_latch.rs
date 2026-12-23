//! Sticky intentional lock — same `lock-latch.json` Electron uses.
//! Cleared only by intentional unlock / accepted publish; never by timer.

use crate::session::{
    clear_session, read_session, session_dir, session_id, write_session, WidgetSession,
};
use parking_lot::{Mutex, MutexGuard};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const FILE_NAME: &str = "lock-latch.json";
/// When somebody last unlocked Tools. Desk compares it with a Lock on the website.
const UNLOCK_FILE: &str = "last-unlock.json";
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

/// Held while a lock is set, and while a sign-in looks at the lock and then saves
/// its session. Without it a Lock could fall between those two steps and be undone.
static STEP: Mutex<()> = parking_lot::const_mutex(());
/// Locks set by this program since it started.
static LOCKS: AtomicU64 = AtomicU64::new(0);

pub fn exclusive() -> MutexGuard<'static, ()> {
    STEP.lock()
}

/// What locking looked like before a request: the count for this program, the file
/// for a lock set by a widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockMark {
    count: u64,
    latch: String,
}

fn latch_text() -> String {
    fs::read_to_string(latch_path()).unwrap_or_default()
}

pub fn lock_mark() -> LockMark {
    let _step = exclusive();
    LockMark {
        count: LOCKS.load(Ordering::SeqCst),
        latch: latch_text(),
    }
}

/// True when somebody pressed Lock after `before`. A latch that went away is an unlock.
pub fn locked_since(before: &LockMark) -> bool {
    let latch = latch_text();
    LOCKS.load(Ordering::SeqCst) != before.count || (!latch.is_empty() && latch != before.latch)
}

pub fn lock_count() -> u64 {
    LOCKS.load(Ordering::SeqCst)
}

/// 0 when no unlock is known.
fn unlocked_at() -> i64 {
    fs::read_to_string(session_dir().join(UNLOCK_FILE))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|data| data["at"].as_i64())
        .unwrap_or(0)
}

/// Without this file Desk only asks for one more unlock after a website Lock.
fn note_unlock(at: i64) {
    let _ = write_private(UNLOCK_FILE, serde_json::json!({ "at": at }).to_string().as_bytes());
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Unlocked by another program (Plasma widget, Electron), maybe while this one was closed.
fn note_unlock_elsewhere(session: &WidgetSession) {
    if read_latch().is_some() {
        if let Ok(at) = chrono::DateTime::parse_from_rfc3339(&session.login_at) {
            note_unlock(at.timestamp_millis());
        }
    }
}

/// End the lock because somebody signed in on the shop page, unless Lock was pressed
/// after `before`.
pub fn end_lock(before: &LockMark) -> bool {
    let _step = exclusive();
    if locked_since(before) {
        return false;
    }
    note_unlock(now());
    clear_latch();
    true
}

/// Save a session the shop just created and end the lock, unless somebody pressed
/// Lock while it was on its way. Returns false then, and nothing is changed.
pub fn adopt_session(session: &WidgetSession, before: &LockMark) -> io::Result<bool> {
    let _step = exclusive();
    if locked_since(before) {
        return Ok(false);
    }
    write_session(session)?;
    // Without a lock this can be a renewal, which Desk must not take for an unlock.
    if read_latch().is_some() {
        note_unlock(now());
    }
    clear_latch();
    Ok(true)
}

/// Save a session that another program or the shop page handed over and end the lock.
/// Returns false for a session that a lock revoked: the lock stays.
pub fn publish_session(session: &WidgetSession) -> io::Result<bool> {
    let _step = exclusive();
    if !accepts_publish(session) {
        return Ok(false);
    }
    write_session(session)?;
    note_unlock(now());
    clear_latch();
    Ok(true)
}

/// The same for a session that is already on disk.
pub fn accept_shared_session(session: &WidgetSession) -> bool {
    let _step = exclusive();
    if !accepts_publish(session) {
        return false;
    }
    note_unlock_elsewhere(session);
    clear_latch();
    true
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
    write_private(FILE_NAME, &serde_json::to_vec(latch).unwrap_or_default())
}

fn write_private(name: &str, data: &[u8]) -> io::Result<()> {
    let dir = session_dir();
    fs::create_dir_all(&dir)?;
    let file = dir.join(name);
    let tmp = file.with_extension("json.tmp");
    fs::write(&tmp, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(tmp, file)?;
    Ok(())
}

pub fn set_latch(source: &str, revoked_session_id: &str) -> LockLatch {
    LOCKS.fetch_add(1, Ordering::SeqCst);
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

/// True while the desk must stay locked. A live session that no lock revoked is
/// an unlock made elsewhere (Plasma widget, Electron): it ends the lock. A
/// revoked session that is still on disk is dropped.
pub fn still_locked() -> bool {
    if read_latch().is_none() {
        return false;
    }
    match read_session() {
        Some(session) if accepts_publish(&session) => {
            note_unlock_elsewhere(&session);
            clear_latch();
            false
        }
        Some(_) => {
            let _ = clear_session();
            true
        }
        None => true,
    }
}

pub fn lock_info() -> serde_json::Value {
    match read_latch() {
        Some(l) if l.locked => serde_json::json!({
            "locked": true,
            "lockedAt": l.at,
            "unlockedAt": unlocked_at(),
        }),
        _ => serde_json::json!({
            "locked": false,
            "lockedAt": 0,
            "unlockedAt": unlocked_at(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{test_env_lock, write_session};

    fn session(token: &str) -> WidgetSession {
        WidgetSession {
            token: token.into(),
            expires_at: "2099-01-01T00:00:00.000Z".into(),
            person: "logan".into(),
            role: "desk".into(),
            login_at: String::new(),
        }
    }

    #[test]
    fn only_a_session_no_lock_revoked_ends_the_lock() {
        let _guard = test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        assert!(!still_locked());

        let old = session("old");
        set_latch("test", &session_id(&old));
        assert!(still_locked());

        write_session(&old).unwrap();
        assert!(still_locked());
        assert!(read_session().is_none());

        write_session(&session("new")).unwrap();
        assert!(!still_locked());
        assert!(read_latch().is_none());
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[test]
    fn only_an_unlock_moves_the_unlock_time() {
        let _guard = test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        assert_eq!(lock_info()["unlockedAt"], 0);

        assert!(adopt_session(&session("renewed"), &lock_mark()).unwrap());
        assert_eq!(lock_info()["unlockedAt"], 0);

        let start = now();
        crate::shop_api::lock_local_session("test");
        assert!(adopt_session(&session("unlocked"), &lock_mark()).unwrap());
        assert!(unlocked_at() >= start);

        // The widget unlocked it, at a time only its session tells.
        crate::shop_api::lock_local_session("test");
        let mut widget = session("widget");
        widget.login_at = "2026-01-01T00:00:00.000Z".into();
        write_session(&widget).unwrap();
        assert!(!still_locked());
        assert_eq!(unlocked_at(), 1_767_225_600_000);

        assert!(publish_session(&session("site")).unwrap());
        assert!(unlocked_at() >= start);
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[test]
    fn a_lock_during_a_sign_in_is_not_undone() {
        let _guard = test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());

        // Pressed while the shop was answering.
        let before = lock_mark();
        crate::shop_api::lock_local_session("test");
        assert!(!adopt_session(&session("late"), &before).unwrap());
        assert!(read_latch().is_some());
        assert!(read_session().is_none());

        // Pressed again on a desk that was locked already, from the same place.
        let before = lock_mark();
        crate::shop_api::lock_local_session("test");
        assert!(!adopt_session(&session("late"), &before).unwrap());
        assert!(read_latch().is_some());

        // No lock in between: this sign-in ends the older lock.
        let before = lock_mark();
        assert!(adopt_session(&session("new"), &before).unwrap());
        assert!(read_latch().is_none());
        assert_eq!(read_session().unwrap().token, "new");

        // An unlock elsewhere in the meantime is not a lock.
        crate::shop_api::lock_local_session("test");
        let before = lock_mark();
        clear_latch();
        assert!(!locked_since(&before));
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }
}
