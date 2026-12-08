//! Soft single-instance + deep-link (Electron `requestSingleInstanceLock` parity).
//!
//! Fresh lock + live peer → notify peer with shop URL argv, then exit 0.
//! Stale / unreachable peer → clear lock and continue (Electron fallback stays usable).

use crate::allowlist::{classify_url, UrlKind};
use crate::session;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const STALE_SECS: u64 = 1800;
const HANDSHAKE_MS: u64 = 400;

pub fn lock_path() -> PathBuf {
    session::session_dir().join("tauri-instance.lock")
}

pub fn sock_path() -> PathBuf {
    session::session_dir().join("tauri-instance.sock")
}

/// First shop URL from process argv (Electron `shopUrlFromArgv`).
pub fn shop_url_from_argv<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    for arg in args {
        let raw = arg.as_ref();
        if let (UrlKind::Shop, Some(href)) = classify_url(raw) {
            return Some(href);
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimResult {
    /// This process owns the instance; caller should listen + write lock.
    Primary,
    /// Another live copy was notified; caller should exit 0.
    Secondary,
}

/// Claim the single-instance latch. On Secondary the caller should exit 0.
pub fn claim(shop_url: Option<&str>) -> ClaimResult {
    let _ = fs::create_dir_all(session::session_dir());
    let lock = lock_path();
    if lock.exists() {
        let stale = fs::metadata(&lock)
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().map(|d| d.as_secs() > STALE_SECS).unwrap_or(true))
            .unwrap_or(true);
        if stale {
            let _ = fs::remove_file(&lock);
            let _ = fs::remove_file(sock_path());
        } else if try_notify_primary(shop_url) {
            return ClaimResult::Secondary;
        } else if !pid_alive_from_lock(&lock) {
            let _ = fs::remove_file(&lock);
            let _ = fs::remove_file(sock_path());
        } else {
            // Peer lock fresh but unreachable — fail-soft continue.
            crate::hang_watchdog::mark(
                "tauri-instance.lock present — peer unreachable; continuing fail-soft",
            );
            crate::crash_log::warn(
                "tauri-instance.lock present — peer unreachable; continuing fail-soft",
            );
        }
    }
    let _ = fs::write(&lock, format!("{}\n", std::process::id()));
    ClaimResult::Primary
}

pub fn clear() {
    let _ = fs::remove_file(lock_path());
    let _ = fs::remove_file(sock_path());
}

fn pid_alive_from_lock(lock: &Path) -> bool {
    let text = match fs::read_to_string(lock) {
        Ok(t) => t,
        Err(_) => return false,
    };
    let pid: u32 = match text.trim().lines().next().and_then(|l| l.trim().parse().ok()) {
        Some(p) => p,
        None => return false,
    };
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    pid_alive(pid)
}

#[cfg(target_os = "linux")]
fn pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn pid_alive(_pid: u32) -> bool {
    // Lock mtime is the freshness signal on macOS without a libc kill(2) dep.
    true
}

#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    true
}

fn try_notify_primary(shop_url: Option<&str>) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixStream;
        let sock = sock_path();
        let mut stream = match UnixStream::connect(&sock) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(HANDSHAKE_MS)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(HANDSHAKE_MS)));
        let payload = format!("{}\n", shop_url.unwrap_or(""));
        if stream.write_all(payload.as_bytes()).is_err() {
            return false;
        }
        let mut buf = [0u8; 8];
        match stream.read(&mut buf) {
            Ok(n) if n > 0 && buf[..n.min(2)].starts_with(b"ok") => true,
            _ => true, // wrote successfully — peer likely got it
        }
    }
    #[cfg(not(unix))]
    {
        let _ = shop_url;
        // No named-pipe peer yet — do not hard-exit on Windows.
        false
    }
}

/// Listen for second-instance deep-links. Spawns a background thread.
/// `on_url` receives optional shop URL (empty → focus only).
pub fn spawn_listener<F>(mut on_url: F)
where
    F: FnMut(Option<String>) + Send + 'static,
{
    #[cfg(unix)]
    {
        use std::os::unix::net::UnixListener;
        let sock = sock_path();
        let _ = fs::remove_file(&sock);
        let listener = match UnixListener::bind(&sock) {
            Ok(l) => l,
            Err(err) => {
                crate::crash_log::warn(format!("single-instance sock bind failed: {err}"));
                return;
            }
        };
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&sock, fs::Permissions::from_mode(0o600));
        }
        let _ = std::thread::Builder::new()
            .name("bf-single-instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = match stream {
                        Ok(s) => s,
                        Err(_) => continue,
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
                    let mut buf = String::new();
                    let _ = stream.read_to_string(&mut buf);
                    let line = buf.lines().next().unwrap_or("").trim();
                    let url = if line.is_empty() {
                        None
                    } else if let (UrlKind::Shop, Some(href)) = classify_url(line) {
                        Some(href)
                    } else {
                        None
                    };
                    on_url(url);
                    let _ = stream.write_all(b"ok\n");
                }
            });
    }
    #[cfg(not(unix))]
    {
        let _ = &mut on_url;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shop_url_from_argv_picks_shop() {
        let url = shop_url_from_argv([
            "blackforest-tools-tauri",
            "--flag",
            "https://shop.blackforestautomotive.com/job?ro=911",
            "https://example.com",
        ]);
        assert!(url.unwrap().contains("/job?ro=911"));
    }

    #[test]
    fn shop_url_from_argv_ignores_external() {
        assert!(shop_url_from_argv(["app", "https://example.com"]).is_none());
    }
}
