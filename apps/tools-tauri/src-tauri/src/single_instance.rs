//! Soft single-instance + deep-link (Electron `requestSingleInstanceLock` parity).
//!
//! Fresh lock + live peer → notify peer with shop URL argv, then exit 0.
//! Stale / unreachable peer → clear lock and continue (Electron fallback stays usable).
//!
//! Peer channel: Unix domain socket on Linux/macOS; named pipe on Windows
//! (`\\.\pipe\blackforest-tools-tauri-si`).

use crate::allowlist::{classify_url, UrlKind};
use crate::session;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const STALE_SECS: u64 = 1800;
const HANDSHAKE_MS: u64 = 400;

#[cfg(windows)]
pub const WIN_PIPE_NAME: &str = r"\\.\pipe\blackforest-tools-tauri-si";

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
            clear_peer_endpoint();
        } else if try_notify_primary(shop_url) {
            return ClaimResult::Secondary;
        } else if !pid_alive_from_lock(&lock) {
            let _ = fs::remove_file(&lock);
            clear_peer_endpoint();
        } else {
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
    clear_peer_endpoint();
}

fn clear_peer_endpoint() {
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

#[cfg(not(target_os = "linux"))]
fn pid_alive(_pid: u32) -> bool {
    // Peer handshake (sock/pipe) is the live signal; lock mtime covers staleness.
    true
}

fn parse_peer_line(line: &str) -> Option<String> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    if let (UrlKind::Shop, Some(href)) = classify_url(line) {
        Some(href)
    } else {
        None
    }
}

fn try_notify_primary(shop_url: Option<&str>) -> bool {
    let payload = format!("{}\n", shop_url.unwrap_or(""));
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
        if stream.write_all(payload.as_bytes()).is_err() {
            return false;
        }
        let mut buf = [0u8; 8];
        match stream.read(&mut buf) {
            Ok(n) if n > 0 && buf[..n.min(2)].starts_with(b"ok") => true,
            _ => true,
        }
    }
    #[cfg(windows)]
    {
        win_pipe::try_notify(&payload)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = payload;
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
                    let url = parse_peer_line(buf.lines().next().unwrap_or(""));
                    on_url(url);
                    let _ = stream.write_all(b"ok\n");
                }
            });
    }
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("bf-single-instance".into())
            .spawn(move || win_pipe::serve_loop(on_url));
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = &mut on_url;
    }
}

#[cfg(windows)]
mod win_pipe {
    use super::{parse_peer_line, WIN_PIPE_NAME};
    use std::time::Duration;
    use windows::core::{HRESULT, PCWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_MODE,
        OPEN_EXISTING,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_ACCESS_DUPLEX,
        PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    // GENERIC_READ | GENERIC_WRITE without pulling SystemServices feature.
    const GENERIC_READ_WRITE: u32 = 0x80000000 | 0x40000000;

    fn pipe_name_wide() -> Vec<u16> {
        WIN_PIPE_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn try_notify(payload: &str) -> bool {
        unsafe {
            let name = pipe_name_wide();
            let handle = CreateFileW(
                PCWSTR(name.as_ptr()),
                GENERIC_READ_WRITE,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            );
            let Ok(handle) = handle else {
                return false;
            };
            if handle.is_invalid() || handle == INVALID_HANDLE_VALUE {
                return false;
            }
            let bytes = payload.as_bytes();
            let mut written = 0u32;
            let write_ok = WriteFile(handle, Some(bytes), Some(&mut written), None).is_ok();
            let _ = FlushFileBuffers(handle);
            let mut buf = [0u8; 8];
            let mut read = 0u32;
            let _ = ReadFile(handle, Some(&mut buf), Some(&mut read), None);
            let _ = CloseHandle(handle);
            write_ok
        }
    }

    pub fn serve_loop<F>(mut on_url: F)
    where
        F: FnMut(Option<String>),
    {
        loop {
            let handle = unsafe { create_pipe_instance() };
            let Some(handle) = handle else {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            };
            let connected = unsafe { wait_for_client(handle) };
            if !connected {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                continue;
            }
            let mut buf = [0u8; 2048];
            let mut read = 0u32;
            let ok = unsafe { ReadFile(handle, Some(&mut buf), Some(&mut read), None).is_ok() };
            if ok && read > 0 {
                let text = String::from_utf8_lossy(&buf[..read as usize]);
                let url = parse_peer_line(text.lines().next().unwrap_or(""));
                on_url(url);
            } else {
                on_url(None);
            }
            let reply = b"ok\n";
            let mut written = 0u32;
            unsafe {
                let _ = WriteFile(handle, Some(reply), Some(&mut written), None);
                let _ = FlushFileBuffers(handle);
                let _ = DisconnectNamedPipe(handle);
                let _ = CloseHandle(handle);
            }
        }
    }

    unsafe fn create_pipe_instance() -> Option<HANDLE> {
        let name = pipe_name_wide();
        let handle = CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            PIPE_UNLIMITED_INSTANCES,
            4096,
            4096,
            0,
            None,
        );
        if handle.is_invalid() || handle == INVALID_HANDLE_VALUE {
            crate::crash_log::warn("single-instance named pipe create failed");
            None
        } else {
            Some(handle)
        }
    }

    unsafe fn wait_for_client(handle: HANDLE) -> bool {
        match ConnectNamedPipe(handle, None) {
            Ok(()) => true,
            Err(err) => {
                let code = HRESULT::from(ERROR_PIPE_CONNECTED).0;
                err.code().0 == code || err.code() == ERROR_PIPE_CONNECTED.into()
            }
        }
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

    #[test]
    fn parse_peer_line_shop_only() {
        assert!(parse_peer_line("https://shop.blackforestautomotive.com/job?ro=1").is_some());
        assert!(parse_peer_line("https://example.com").is_none());
        assert!(parse_peer_line("").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn win_pipe_name_is_local() {
        assert!(WIN_PIPE_NAME.starts_with(r"\\.\pipe\"));
        assert!(WIN_PIPE_NAME.contains("blackforest-tools-tauri"));
    }
}
