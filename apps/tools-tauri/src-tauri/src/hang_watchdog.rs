//! Hang / crash breadcrumbs for nightly Drive backup (must-pass #10/#11).
//!
//! Writes a heartbeat every few seconds so a force-kill leaves a timestamp of
//! the last live moment. Panics are captured into the same log family.
//! Never logs secrets.

use crate::crash_log;
use crate::session::session_dir;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HANG_NAME: &str = "tools-tauri-hang.log";
const HEARTBEAT_SECS: u64 = 5;

static STARTED: AtomicBool = AtomicBool::new(false);
static BEAT: AtomicU64 = AtomicU64::new(0);

fn hang_dir() -> PathBuf {
    crash_log::log_path()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| session_dir())
}

pub fn hang_log_path() -> PathBuf {
    hang_dir().join(HANG_NAME)
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn append_hang(line: &str) {
    let _ = fs::create_dir_all(hang_dir());
    let path = hang_log_path();
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 512 * 1024 {
            let _ = fs::rename(&path, hang_dir().join(format!("{HANG_NAME}.1")));
        }
    }
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(
            f,
            "{} [hang] pid={} {}",
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            std::process::id(),
            line
        );
    }
}

/// Install panic hook + background heartbeat. Safe to call once from setup.
pub fn start(note: impl AsRef<str>) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let note = note.as_ref().to_string();
    append_hang(&format!("watchdog_start {note}"));
    crash_log::info(format!(
        "hang watchdog → {} (heartbeat {HEARTBEAT_SECS}s)",
        hang_log_path().display()
    ));

    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("PANIC {info}");
        append_hang(&msg);
        crash_log::error(&msg);
        prev(info);
    }));

    let running = Arc::new(AtomicBool::new(true));
    let flag = running.clone();
    thread::Builder::new()
        .name("bf-hang-watchdog".into())
        .spawn(move || {
            let boot = Instant::now();
            while flag.load(Ordering::Relaxed) {
                let n = BEAT.fetch_add(1, Ordering::Relaxed) + 1;
                let mem = crate::mem_gate::snapshot();
                append_hang(&format!(
                    "heartbeat n={n} uptime_s={} unix={} {}",
                    boot.elapsed().as_secs(),
                    now_unix(),
                    mem.summary()
                ));
                // Also touch a session-dir breadcrumb for Drive backups that only sync that folder.
                let crumb = session_dir().join("tauri-heartbeat");
                let _ = fs::write(
                    crumb,
                    format!("{}\n{}\n", now_unix(), hang_log_path().display()),
                );
                // Every ~60s mirror redacted logs into session_dir/logs-backup/.
                if n % 12 == 0 {
                    crash_log::backup_into_session_dir();
                }
                thread::sleep(Duration::from_secs(HEARTBEAT_SECS));
            }
        })
        .ok();

    // Keep Arc alive for process lifetime (thread owns clone).
    std::mem::forget(running);
    crate::crash_log::mirror_session_dir_note();
}

pub fn mark(event: impl AsRef<str>) {
    append_hang(event.as_ref());
}
