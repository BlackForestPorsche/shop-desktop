//! Soft single-instance + deep-link (Electron `requestSingleInstanceLock` parity).
//!
//! Fresh lock + live peer → notify peer with shop URL argv, then exit 0.
//! Stale / unreachable peer → clear lock and continue (Electron fallback stays usable).
//!
//! Peer channel: Unix domain socket on Linux/macOS; on Windows a named pipe that
//! belongs to the signed-in user (`\\.\pipe\blackforest-tools-tauri-si-<user SID>`).

use crate::allowlist::{classify_url, UrlKind};
use crate::session;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;


const HANDSHAKE_MS: u64 = 400;

#[cfg(windows)]
const WIN_PIPE_PREFIX: &str = r"\\.\pipe\blackforest-tools-tauri-si";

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
/// A copy that answers owns the window, however long it has been running: Tools stays
/// open all day, so the age of the lock file says nothing.
pub fn claim(shop_url: Option<&str>) -> ClaimResult {
    let _ = fs::create_dir_all(session::session_dir());
    if try_notify_primary(shop_url) {
        return ClaimResult::Secondary;
    }
    let lock = lock_path();
    if pid_alive_from_lock(&lock) {
        crate::crash_log::warn(
            "tauri-instance.lock present — peer unreachable; continuing fail-soft",
        );
    }
    clear_peer_endpoint();
    let _ = fs::write(&lock, format!("{}\n", std::process::id()));
    ClaimResult::Primary
}

/// Give the latch up, unless another copy has taken it over.
pub fn clear() {
    if pid_from_lock(&lock_path()) == Some(std::process::id()) {
        let _ = fs::remove_file(lock_path());
        clear_peer_endpoint();
    }
}

fn clear_peer_endpoint() {
    let _ = fs::remove_file(sock_path());
}

fn pid_from_lock(lock: &Path) -> Option<u32> {
    fs::read_to_string(lock).ok()?.trim().parse().ok()
}

fn pid_alive_from_lock(lock: &Path) -> bool {
    pid_from_lock(lock).is_some_and(|pid| pid != 0 && pid != std::process::id() && pid_alive(pid))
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
        // The other copy reads to the end of the message.
        let _ = stream.shutdown(std::net::Shutdown::Write);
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

/// Pipe names are shared by every account on the computer, so the name holds the
/// user's SID, only that user gets access, and a client checks who owns the pipe.
#[cfg(windows)]
mod win_pipe {
    use super::{parse_peer_line, WIN_PIPE_PREFIX};
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
    };
    use windows::Win32::Security::{
        GetTokenInformation, TokenUser, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    const PEER_TIMEOUT: Duration = Duration::from_secs(2);
    const CREATE_RETRY: Duration = Duration::from_secs(5);
    const MAX_LINE: usize = 2048;

    fn runtime() -> io::Result<tokio::runtime::Runtime> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
    }

    pub(super) fn pipe_name(sid: &str) -> String {
        // Tests must not talk to a copy of Tools that is running on this computer.
        let suffix = if cfg!(test) { "-test" } else { "" };
        format!("{WIN_PIPE_PREFIX}-{sid}{suffix}")
    }

    /// `sid` must point to a valid SID.
    unsafe fn sid_text(sid: PSID) -> Option<String> {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let out = text.to_string().ok();
        let _ = LocalFree(HLOCAL(text.0 as _));
        out
    }

    pub(super) fn current_user_sid() -> Option<String> {
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
            // u64 keeps the buffer aligned for TOKEN_USER; a SID has at most 68 bytes.
            let mut buf = [0u64; 32];
            let mut len = 0u32;
            let read = GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr() as _),
                std::mem::size_of_val(&buf) as u32,
                &mut len,
            );
            let _ = CloseHandle(token);
            read.ok()?;
            sid_text((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid)
        }
    }

    /// SID of the account that owns an open pipe. Another account cannot fake it.
    fn owner_sid(pipe: &impl AsRawHandle) -> Option<String> {
        unsafe {
            let mut owner = PSID::default();
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            let status = GetSecurityInfo(
                HANDLE(pipe.as_raw_handle() as _),
                SE_KERNEL_OBJECT,
                OWNER_SECURITY_INFORMATION,
                Some(&mut owner),
                None,
                None,
                None,
                Some(&mut descriptor),
            );
            if status.is_err() {
                return None;
            }
            let sid = if owner.is_invalid() { None } else { sid_text(owner) };
            let _ = LocalFree(HLOCAL(descriptor.0));
            sid
        }
    }

    fn create_pipe(sid: &str, first: bool) -> io::Result<NamedPipeServer> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // Owner and the only account with access: this user.
        let sddl = HSTRING::from(format!("O:{sid}D:P(A;;GA;;;{sid})"));
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &sddl,
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .map_err(|err| io::Error::new(io::ErrorKind::Other, err.to_string()))?;
            let mut attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let server = ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(
                    pipe_name(sid),
                    &mut attributes as *mut SECURITY_ATTRIBUTES as *mut _,
                );
            let _ = LocalFree(HLOCAL(descriptor.0));
            server
        }
    }

    /// True only when a copy of this app under the same account answered "ok".
    pub fn try_notify(payload: &str) -> bool {
        let payload = payload.to_string();
        // Own thread: the caller may already be inside an async runtime.
        std::thread::spawn(move || {
            let Ok(rt) = runtime() else {
                return false;
            };
            rt.block_on(async {
                matches!(
                    tokio::time::timeout(PEER_TIMEOUT, notify(&payload)).await,
                    Ok(Ok(true))
                )
            })
        })
        .join()
        .unwrap_or(false)
    }

    async fn notify(payload: &str) -> io::Result<bool> {
        let Some(sid) = current_user_sid() else {
            return Ok(false);
        };
        // The default options let the server identify this user but not act as them.
        let mut pipe = ClientOptions::new().open(pipe_name(&sid))?;
        if owner_sid(&pipe).as_deref() != Some(sid.as_str()) {
            return Ok(false);
        }
        pipe.write_all(payload.as_bytes()).await?;
        let mut reply = [0u8; 2];
        pipe.read_exact(&mut reply).await?;
        Ok(&reply == b"ok")
    }

    pub fn serve_loop<F>(mut on_url: F)
    where
        F: FnMut(Option<String>),
    {
        let Some(sid) = current_user_sid() else {
            crate::crash_log::warn("single-instance pipe: no user SID");
            return;
        };
        let rt = match runtime() {
            Ok(rt) => rt,
            Err(err) => {
                crate::crash_log::warn(format!("single-instance pipe: {err}"));
                return;
            }
        };
        rt.block_on(async {
            let mut warned = false;
            loop {
                if let Err(err) = serve(&sid, &mut on_url).await {
                    if !warned {
                        warned = true;
                        crate::crash_log::warn(format!("single-instance pipe: {err}"));
                    }
                }
                tokio::time::sleep(CREATE_RETRY).await;
            }
        });
    }

    async fn serve<F>(sid: &str, on_url: &mut F) -> io::Result<()>
    where
        F: FnMut(Option<String>),
    {
        let mut waiting = create_pipe(sid, true)?;
        loop {
            waiting.connect().await?;
            // The next instance exists before this one closes, so the name stays ours.
            let mut client = std::mem::replace(&mut waiting, create_pipe(sid, false)?);
            // A client that connects and stays silent must not block the next one.
            let request = tokio::time::timeout(PEER_TIMEOUT, read_request(&mut client)).await;
            if let Ok(Ok(line)) = request {
                on_url(parse_peer_line(&line));
            }
        }
    }

    /// One line in, "ok" out. Then wait for the client to close, so it got the reply.
    async fn read_request(client: &mut NamedPipeServer) -> io::Result<String> {
        let mut line = Vec::new();
        let mut buf = [0u8; 256];
        while !line.contains(&b'\n') && line.len() < MAX_LINE {
            let n = client.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            line.extend_from_slice(&buf[..n]);
        }
        client.write_all(b"ok\n").await?;
        let _ = client.read(&mut buf).await;
        let text = String::from_utf8_lossy(&line);
        Ok(text.lines().next().unwrap_or("").to_string())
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

    #[cfg(unix)]
    #[test]
    fn a_copy_that_answers_owns_the_window_whatever_the_lock_file_says() {
        let _guard = crate::session::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        let url = "https://shop.blackforestautomotive.com/job?ro=1";
        assert_eq!(claim(None), ClaimResult::Primary);
        let (sent, received) = std::sync::mpsc::channel();
        spawn_listener(move |url| {
            let _ = sent.send(url);
        });
        let _ = fs::remove_file(lock_path());
        assert_eq!(claim(Some(url)), ClaimResult::Secondary);
        let got = received.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(got.as_deref(), Some(url));
        // The lock of another copy is left alone.
        fs::write(lock_path(), "1\n").unwrap();
        clear();
        assert!(sock_path().exists());
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[cfg(windows)]
    #[test]
    fn a_silent_client_does_not_block_the_next_one() {
        let (sent, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            win_pipe::serve_loop(move |url| {
                let _ = sent.send(url);
            })
        });
        std::thread::sleep(Duration::from_millis(300));
        let sid = win_pipe::current_user_sid().expect("user SID");
        let _silent = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(win_pipe::pipe_name(&sid))
            .expect("connect");
        std::thread::sleep(Duration::from_millis(2500));
        assert!(win_pipe::try_notify(
            "https://shop.blackforestautomotive.com/job?ro=1\n"
        ));
        let url = received.recv_timeout(Duration::from_secs(3)).expect("url");
        assert!(url.expect("shop url").contains("ro=1"));
    }

    #[cfg(windows)]
    #[test]
    fn win_pipe_belongs_to_this_user() {
        let sid = win_pipe::current_user_sid().expect("user SID");
        assert!(sid.starts_with("S-1-"));
        let name = win_pipe::pipe_name(&sid);
        assert!(name.starts_with(r"\\.\pipe\blackforest-tools-tauri-si-S-1-"));
    }
}
