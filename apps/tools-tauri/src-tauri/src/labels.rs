//! Own / adopt the Labels (LabelWriter 550) HTTP server the same way Electron does.
//! Never changes the OS default printer — vendored Node Labels picks DYMO queues only.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// Electron / cutover Labels port.
pub const ELECTRON_COMPAT_PORT: u16 = 8080;
/// Side-by-side demo port next to Electron Labels.
pub const SIDE_BY_SIDE_PORT: u16 = 8081;
/// Solo Tauri matches Electron Labels (:8080) so Desk Check again is green.
pub const DEFAULT_PORT: u16 = ELECTRON_COMPAT_PORT;
pub const DEFAULT_HOST: &str = "127.0.0.1";

#[derive(Debug, Clone)]
pub struct LabelsHandle {
    pub ok: bool,
    pub owned: bool,
    pub adopted: bool,
    pub port: u16,
    pub url: String,
    pub reason: String,
    pub pid: Option<u32>,
}

pub fn labels_port() -> u16 {
    if let Some(port) = std::env::var("LABELS_PORT")
        .or_else(|_| std::env::var("BF_LABELS_PORT"))
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|n: &u16| *n > 0)
    {
        return port;
    }
    if crate::desk_bridge::forced_side_by_side() == Some(true) {
        SIDE_BY_SIDE_PORT
    } else {
        ELECTRON_COMPAT_PORT
    }
}

/// The port the shop page uses. The website allows only `:8080` (its
/// Content-Security-Policy), and next to our own `:8081` either our second listener or
/// Electron's Labels answers there.
pub fn page_labels_port() -> u16 {
    if labels_port() == SIDE_BY_SIDE_PORT {
        ELECTRON_COMPAT_PORT
    } else {
        labels_port()
    }
}

pub fn labels_url(port: u16) -> String {
    format!("http://{DEFAULT_HOST}:{port}/")
}

/// Repo root that contains `labels/server.mjs`.
///
/// An installed app must never look at the folder of the machine that built it:
/// another account could create that folder and have its scripts run here.
/// Without a checkout this is the app's own folder, where the scripts are
/// absent and every caller reports them as missing.
pub fn resolve_app_root() -> PathBuf {
    if let Ok(root) = std::env::var("BF_TOOLS_ROOT") {
        return PathBuf::from(root);
    }
    #[cfg(debug_assertions)]
    {
        // src-tauri → apps/tools-tauri → repo root
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        return manifest_dir
            .ancestors()
            .nth(3)
            .map(|p| p.to_path_buf())
            .unwrap_or(manifest_dir);
    }
    #[cfg(not(debug_assertions))]
    {
        // The session folder is private to this user, so it is a safe dead end.
        let Ok(exe) = std::env::current_exe() else {
            return crate::session::session_dir().join("no-app-root");
        };
        checkout_root_of(&exe).unwrap_or_else(|| {
            exe.parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| crate::session::session_dir().join("no-app-root"))
        })
    }
}

/// Repo root for an executable built inside a checkout
/// (`<root>/apps/tools-tauri/src-tauri/target/<profile>/<exe>`), else None.
#[cfg_attr(debug_assertions, allow(dead_code))]
fn checkout_root_of(exe: &Path) -> Option<PathBuf> {
    let src_tauri = exe.parent()?.parent()?.parent()?;
    if !src_tauri.ends_with("apps/tools-tauri/src-tauri") {
        return None;
    }
    src_tauri.ancestors().nth(3).map(|p| p.to_path_buf())
}

pub fn labels_root(app_root: &Path) -> PathBuf {
    app_root.join("labels")
}

pub fn labels_entry(labels_root: &Path) -> PathBuf {
    labels_root.join("server.mjs")
}

fn resolve_node() -> PathBuf {
    if let Ok(p) = std::env::var("LABELS_NODE") {
        let path = PathBuf::from(&p);
        if path.exists() {
            return path;
        }
    }
    for candidate in ["/usr/bin/node", "/usr/local/bin/node"] {
        let p = PathBuf::from(candidate);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("node")
}

pub async fn probe_labels(url: &str) -> bool {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(1500))
        .build()
        .ok();
    let Some(client) = client else {
        return false;
    };
    // Prefer /health (JSON). `/` is the Labels editor HTML after in-process Rust UI serve.
    let health = {
        let base = url.trim_end_matches('/');
        format!("{base}/health")
    };
    match client.get(&health).send().await {
        Ok(res) if res.status().as_u16() == 200 => return true,
        _ => {}
    }
    match client.get(url).send().await {
        Ok(res) => res.status().as_u16() == 200,
        Err(_) => false,
    }
}

/// True when the Labels at `url` runs for this person. Any program, also one of another
/// account on this computer, can take the port, and everything printed goes through it.
pub async fn is_our_labels(url: &str) -> bool {
    let secret = crate::desk_bridge::ensure_bridge_secret();
    let nonce = crate::bridge_proof::random_nonce();
    let Some(address) = url.strip_prefix("http://").map(|rest| rest.trim_end_matches('/')) else {
        return false;
    };
    let proof = async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(1500))
            .build()
            .ok()?;
        let answer = client.get(format!("http://{address}/api/prove?nonce={nonce}")).send().await.ok()?;
        let answer: serde_json::Value = answer.json().await.ok()?;
        answer["proof"].as_str().map(str::to_string)
    };
    let expected = crate::bridge_proof::labels_proof(&secret, address, &nonce);
    if !secret.is_empty()
        && proof.await.is_some_and(|proof| crate::bridge_proof::same_text(&proof, &expected))
    {
        return true;
    }
    // Also accepts a Labels from before the proof, such as labels.service.
    let port = address.rsplit_once(':').and_then(|(_, port)| port.parse().ok());
    port.is_some_and(port_is_mine) && probe_labels(url).await
}

/// Linux: every program that listens where 127.0.0.1:<port> leads belongs to this user.
fn port_is_mine(port: u16) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let read = |file| fs::read_to_string(file).unwrap_or_default();
        return fs::metadata("/proc/self").is_ok_and(|own| {
            only_listener(port, own.uid(), &read("/proc/net/tcp"), &read("/proc/net/tcp6"))
        });
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = port;
        false
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn only_listener(port: u16, uid: u32, tcp: &str, tcp6: &str) -> bool {
    let suffix = format!(":{port:04X}");
    let owners = |table: &str, v6: bool| -> Vec<Option<u32>> {
        table
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>())
            .filter(|row| row.len() > 7 && row[3] == "0A" && row[1].ends_with(&suffix))
            .filter(|row| !v6 || row[1].trim_end_matches(&suffix).bytes().all(|b| b == b'0'))
            .map(|row| row[7].parse().ok())
            .collect()
    };
    let all = [owners(tcp, false), owners(tcp6, true)].concat();
    !all.is_empty() && all.iter().all(|owner| *owner == Some(uid))
}

#[cfg(test)]
mod port_tests {
    use super::*;

    #[test]
    fn the_port_is_mine_only_when_every_listener_is() {
        let row = |local: &str, state: &str, uid: u32| {
            format!("  sl  local_address\n   0: {local} 00000000:0000 {state} 00000000:00000000 00:00000000 00000000  {uid}  0 12345 1\n")
        };
        let v4 = "0100007F:1F90";
        let any6 = format!("{}:1F90", "0".repeat(32));
        assert!(only_listener(8080, 1000, &row(v4, "0A", 1000), ""));
        assert!(!only_listener(8080, 1000, &row(v4, "0A", 1001), ""));
        assert!(!only_listener(8080, 1000, &row(v4, "06", 1000), ""));
        assert!(!only_listener(8081, 1000, &row(v4, "0A", 1000), ""));
        assert!(!only_listener(8080, 1000, &row(v4, "0A", 1000), &row(&any6, "0A", 1001)));
        assert!(!only_listener(8080, 1000, "", ""));
    }

    #[tokio::test]
    async fn our_labels_proves_itself_for_its_own_port_only() {
        let _guard = crate::session::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        let port = crate::labels_http::spawn_for_test().await;
        let secret = crate::desk_bridge::ensure_bridge_secret();
        let nonce = crate::bridge_proof::random_nonce();
        let ask = |origin: &'static str| {
            reqwest::Client::new()
                .get(format!("http://127.0.0.1:{port}/api/prove?nonce={nonce}"))
                .header("Origin", origin)
                .header("Host", format!("127.0.0.1:{port}"))
                .send()
        };
        assert_eq!(ask("https://evil.example").await.unwrap().status(), 403);
        let desk = ask("chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk").await.unwrap();
        let answer: serde_json::Value = desk.json().await.unwrap();
        let expected = crate::bridge_proof::labels_proof(&secret, &format!("127.0.0.1:{port}"), &nonce);
        assert_eq!(answer["proof"], expected);
        assert!(is_our_labels(&labels_url(port)).await);
        assert!(!taken_by_another(port).await);
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[tokio::test]
    async fn a_program_that_is_not_labels_has_the_port() {
        let _guard = crate::session::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        let other = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = other.local_addr().unwrap().port();
        let hang_up = tokio::spawn(async move { while other.accept().await.is_ok() {} });
        assert!(taken_by_another(port).await);
        assert!(!look_again(LabelsHandle { url: labels_url(port), ..port_taken(port, "") }).await.0);
        hang_up.abort();
        let _ = hang_up.await;
        assert!(!taken_by_another(port).await);
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }
}

fn port_taken(port: u16, url: &str) -> LabelsHandle {
    LabelsHandle {
        ok: false,
        owned: false,
        adopted: false,
        port,
        url: url.to_string(),
        reason: format!(
            "Another program is using port {port} on this computer, so Tools does not print through it. Restart this computer. If another person is still signed in to it, sign them out first."
        ),
        pid: None,
    }
}

/// True when a program that is not our Labels has the port.
async fn taken_by_another(port: u16) -> bool {
    crate::desk_bridge::port_has_listener(port) && !is_our_labels(&labels_url(port)).await
}

/// Whether Labels runs right now, and what to tell about it.
pub async fn look_again(labels: LabelsHandle) -> (bool, LabelsHandle) {
    if is_our_labels(&labels.url).await {
        return (true, labels);
    }
    if probe_labels(&labels.url).await {
        return (false, port_taken(labels.port, &labels.url));
    }
    (false, labels)
}

/// Shop Print CORS preflight must succeed for the embedded editor.
pub async fn probe_labels_shop_print_cors(url: &str) -> bool {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(1500))
        .build()
        .ok();
    let Some(client) = client else {
        return false;
    };
    let print_url = {
        let base = url.trim_end_matches('/');
        format!("{base}/api/print")
    };
    match client
        .request(reqwest::Method::OPTIONS, &print_url)
        .header("Origin", "https://shop.blackforestautomotive.com")
        .header("Access-Control-Request-Method", "POST")
        .header("Access-Control-Request-Headers", "content-type")
        .send()
        .await
    {
        Ok(res) => {
            let status = res.status().as_u16();
            let allow = res
                .headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            (status == 200 || status == 204)
                && (allow == "*" || allow.contains("shop.blackforestautomotive.com"))
        }
        Err(_) => false,
    }
}

async fn wait_until_ready(url: &str) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(12_000);
    while tokio::time::Instant::now() < deadline {
        if probe_labels(url).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    false
}

async fn wait_until_down(url: &str) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(8_000);
    while tokio::time::Instant::now() < deadline {
        if !probe_labels(url).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    !probe_labels(url).await
}

/// Electron `stopUserLabelsService` — Manjaro user unit often owns `:8080`.
/// Best-effort; missing systemctl / inactive unit is fine.
pub fn stop_user_labels_service() -> StopLabelsServiceResult {
    #[cfg(target_os = "linux")]
    {
        let mut cmd = Command::new("systemctl");
        cmd.args(["--user", "stop", "labels.service"]);
        match crate::process_timeout::status_with_timeout(&mut cmd, Duration::from_secs(8)) {
            Ok(status) if status.success() => StopLabelsServiceResult {
                stopped: true,
                reason: "systemctl --user stop labels.service".into(),
            },
            Ok(status) => StopLabelsServiceResult {
                stopped: false,
                reason: format!(
                    "systemctl --user stop labels.service exited {}",
                    status.code().unwrap_or(-1)
                ),
            },
            Err(err) => StopLabelsServiceResult {
                stopped: false,
                reason: format!("systemctl stop failed/timed out: {err}"),
            },
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        StopLabelsServiceResult {
            stopped: false,
            reason: "not-linux".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StopLabelsServiceResult {
    pub stopped: bool,
    pub reason: String,
}

/// When cutover/prefer-tauri needs Electron `:8080`, displace Node `labels.service`
/// so Rust Labels (or a fresh Node embed) can bind the same port Desk/shop hardcode.
/// Without that choice a running Labels service keeps the port and is used as it is.
pub async fn displace_electron_labels_if_cutover() {
    if crate::desk_bridge::forced_side_by_side() != Some(false) {
        return;
    }
    let url = labels_url(ELECTRON_COMPAT_PORT);
    if !probe_labels(&url).await {
        return;
    }
    crate::hang_watchdog::mark(
        "cutover: Labels already on :8080 — stopping user labels.service for Electron-port takeover",
    );
    let stop = stop_user_labels_service();
    crate::crash_log::info(format!(
        "cutover stop labels.service stopped={} ({})",
        stop.stopped, stop.reason
    ));
    if wait_until_down(&url).await {
        crate::hang_watchdog::mark("cutover: :8080 free after labels.service stop");
    } else {
        crate::hang_watchdog::mark(
            "cutover: :8080 still answering after stop — will adopt or fail bind",
        );
        crate::crash_log::warn(
            "Prefer-Tauri cutover could not free :8080 after stopping labels.service; Desk may still see Node Labels or a bind race",
        );
    }
}

fn ensure_labels_deps(labels_root: &Path) -> Result<(), String> {
    let marker = labels_root.join("node_modules");
    if marker.is_dir() {
        return Ok(());
    }
    crate::hang_watchdog::mark("npm install labels (30s cap)");
    let mut cmd = Command::new("npm");
    cmd.arg("install")
        .arg("--omit=dev")
        .current_dir(labels_root);
    let status = crate::process_timeout::status_with_timeout(&mut cmd, Duration::from_secs(30))
        .map_err(|e| format!("npm install failed/timed out: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("npm install exited {}", status.code().unwrap_or(-1)))
    }
}

fn owner_file() -> PathBuf {
    crate::session::session_dir().join("labels-owner.json")
}

fn write_owner(pid: u32, port: u16, entry: &Path) {
    let _ = fs::create_dir_all(crate::session::session_dir());
    let body = serde_json::json!({
        "pid": pid,
        "port": port,
        "entry": entry.to_string_lossy(),
        "startedAt": chrono::Utc::now().to_rfc3339(),
    });
    let _ = fs::write(owner_file(), body.to_string());
}

/// The Labels server in this program, kept so that Restart can stop it.
static IN_PROCESS: parking_lot::Mutex<Option<crate::labels_http::LabelsHttpHandle>> =
    parking_lot::const_mutex(None);

pub async fn start_labels_server(app_root: &Path) -> LabelsHandle {
    let labels = start_on_own_port(app_root).await;
    // Next to Electron the shop page prints through the other port, see `page_labels_port`.
    let page = page_labels_port();
    if labels.ok && page != labels.port && taken_by_another(page).await {
        return port_taken(page, &labels_url(page));
    }
    labels
}

/// Prefer in-process Rust Labels HTTP; else adopt/spawn Node `labels/server.mjs`.
async fn start_on_own_port(app_root: &Path) -> LabelsHandle {
    // Prefer-Tauri / cutover: free Electron `:8080` from labels.service before bind.
    displace_electron_labels_if_cutover().await;

    let port = labels_port();
    let url = labels_url(port);
    let root = labels_root(app_root);
    let entry = labels_entry(&root);

    if crate::labels_http::prefer_native() {
        if probe_labels(&url).await {
            // Something still owns the port after cutover displace (or side-by-side).
            if !is_our_labels(&url).await {
                return port_taken(port, &url);
            }
            let cors_ok = probe_labels_shop_print_cors(&url).await;
            return LabelsHandle {
                ok: true,
                owned: false,
                adopted: true,
                port,
                url: url.clone(),
                reason: if cors_ok {
                    format!(
                        "Adopted existing Labels on :{port} (Rust native skipped — port busy)."
                    )
                } else {
                    format!(
                        "Adopted Labels on :{port} (may be old CORS). Rust native preferred when free."
                    )
                },
                pid: None,
            };
        }
        match crate::labels_http::start_labels_http(port).await {
            Ok(handle) => {
                *IN_PROCESS.lock() = Some(handle);
                if wait_until_ready(&url).await {
                    let live = crate::labels_http::live_print_enabled();
                    let magick = crate::labels_http::imagemagick_available();
                    crate::crash_log::info(format!(
                        "Rust Labels :{port} livePrintEnabled={live} pngPrint=printpdf imageMagickFallback={magick} (BF_LABELS_DRY_RUN forces dry-run)"
                    ));
                    return LabelsHandle {
                        ok: true,
                        owned: true,
                        adopted: false,
                        port,
                        url: url.clone(),
                        reason: format!(
                            "In-process Rust Labels on :{port} (live paper {}; PNG Print via printpdf{}).",
                            if live { "ON" } else { "forced dry-run" },
                            if magick { " + ImageMagick fallback" } else { "" }
                        ),
                        pid: Some(std::process::id()),
                    };
                }
                return LabelsHandle {
                    ok: false,
                    owned: false,
                    adopted: false,
                    port,
                    url: url.clone(),
                    reason: "Rust Labels bound but health probe failed.".into(),
                    pid: None,
                };
            }
            Err(err) => {
                crate::crash_log::warn(format!(
                    "Rust Labels failed on :{port}: {err}; falling back to Node embed"
                ));
            }
        }
    }

    if probe_labels(&url).await {
        if !is_our_labels(&url).await {
            return port_taken(port, &url);
        }
        let cors_ok = probe_labels_shop_print_cors(&url).await;
        if cors_ok {
            return LabelsHandle {
                ok: true,
                owned: false,
                adopted: true,
                port,
                url,
                reason: "Labels already answering on port — adopted existing server.".into(),
                pid: None,
            };
        }
        return LabelsHandle {
            ok: true,
            owned: false,
            adopted: true,
            port,
            url,
            reason: "Labels on this port may be too old for shop Print. Prefer Labels → Restart from the menu once GUI is up.".into(),
            pid: None,
        };
    }

    if !entry.exists() {
        return LabelsHandle {
            ok: false,
            owned: false,
            adopted: false,
            port,
            url,
            reason: format!("Vendored Labels server missing at {}", entry.display()),
            pid: None,
        };
    }

    if let Err(error) = ensure_labels_deps(&root) {
        return LabelsHandle {
            ok: false,
            owned: false,
            adopted: false,
            port,
            url,
            reason: format!("Labels dependencies missing: {error}"),
            pid: None,
        };
    }

    let node = resolve_node();
    let log_dir = crate::session::session_dir();
    let _ = fs::create_dir_all(&log_dir);
    let log_file = log_dir.join("labels-server.log");
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file)
        .ok();

    let mut cmd = Command::new(&node);
    cmd.arg(&entry)
        .current_dir(&root)
        .env("PORT", port.to_string())
        .env("LABELS_PORT", port.to_string())
        .stdin(Stdio::null());
    if let Some(file) = log {
        let err = file.try_clone().ok();
        cmd.stdout(Stdio::from(file));
        if let Some(err) = err {
            cmd.stderr(Stdio::from(err));
        }
    } else {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }

    match crate::process_timeout::hide_window(&mut cmd).spawn() {
        Ok(child) => {
            let pid = child.id();
            // Detach: leak Child so Labels survives Tools exit (Electron parity).
            std::mem::forget(child);
            write_owner(pid, port, &entry);
            let ready = wait_until_ready(&url).await;
            // Something else can take the port first and answer in place of our server.
            if ready && !is_our_labels(&url).await {
                return port_taken(port, &url);
            }
            if ready {
                LabelsHandle {
                    ok: true,
                    owned: true,
                    adopted: false,
                    port,
                    url: url.clone(),
                    reason: format!("Labels started at {url} (pid {pid})"),
                    pid: Some(pid),
                }
            } else {
                LabelsHandle {
                    ok: false,
                    owned: true,
                    adopted: false,
                    port,
                    url,
                    reason: format!(
                        "Labels spawned (pid {pid}) but did not answer on port in time (log: {})",
                        log_file.display()
                    ),
                    pid: Some(pid),
                }
            }
        }
        Err(error) => LabelsHandle {
            ok: false,
            owned: false,
            adopted: false,
            port,
            url,
            reason: format!(
                "Could not start Labels with {}: {error} (log: {})",
                node.display(),
                log_file.display()
            ),
            pid: None,
        },
    }
}

/// Electron `showLabelsStatus`, for the person at the desk.
pub fn status_text(running: bool, labels: &LabelsHandle) -> String {
    if running {
        let who = if labels.owned {
            "Started by Black Forest Tools."
        } else {
            "Started by another program on this computer. Tools is using it as it is."
        };
        return format!(
            "The Labels service is running\n\nRepair order labels from the shop site print through this service.\n\nAddress on this computer: {}\n{who}",
            labels.url
        );
    }
    format!(
        "The Labels service is not running\n\nRepair order labels will not print until it is running.\n\n{}\n\nChoose Labels → Restart Labels service to try again.",
        labels.reason
    )
}

/// Electron `restartLabelsService`.
pub fn restart_text(labels: &LabelsHandle) -> String {
    if !labels.ok {
        return status_text(false, labels);
    }
    if labels.owned {
        "The Labels service restarted\n\nRepair order labels can print again when the LabelWriter is on and connected.".into()
    } else {
        "The Labels service is running\n\nAnother program on this computer runs the Labels service, so Tools left it as it is.\nIf labels still do not print, restart this computer.".into()
    }
}

pub async fn restart_labels_server(app_root: &Path) -> LabelsHandle {
    let running = IN_PROCESS.lock().take();
    if let Some(server) = running {
        server.stop().await;
    }
    // Best-effort: kill previous Tools-owned pid if recorded.
    if let Ok(raw) = fs::read_to_string(owner_file()) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(pid) = v.get("pid").and_then(|p| p.as_u64()) {
                #[cfg(unix)]
                {
                    libc_kill(pid as i32);
                }
                #[cfg(windows)]
                {
                    let mut kill = Command::new("taskkill");
                    kill.args(["/PID", &pid.to_string(), "/F"]);
                    crate::process_timeout::run(&mut kill, Duration::from_secs(10));
                }
                let _ = fs::remove_file(owner_file());
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
        }
    }
    start_labels_server(app_root).await
}

#[cfg(unix)]
fn libc_kill(pid: i32) {
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
}

// Avoid pulling libc crate if missing — use nix-free syscall via libc dependency optional.
// Provide a tiny extern if libc isn't linked:
#[cfg(unix)]
mod libc {
    pub const SIGTERM: i32 = 15;
    extern "C" {
        pub fn kill(pid: i32, sig: i32) -> i32;
    }
}

// Silence unused Child import warning path — kept for clarity.
#[allow(dead_code)]
fn _child_type(_: Child) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_box_is_for_the_person_at_the_desk() {
        let mut labels = crate::services::labels_down("Port 8080 is in use.");
        let down = status_text(false, &labels);
        assert!(down.contains("not running") && down.contains("Port 8080 is in use."));
        labels.ok = true;
        assert!(restart_text(&labels).contains("Another program"));
        labels.owned = true;
        assert!(status_text(true, &labels).contains("Started by Black Forest Tools."));
        assert!(restart_text(&labels).contains("restarted"));
    }

    #[test]
    fn the_shop_page_keeps_the_port_the_website_allows() {
        let _guard = crate::session::test_env_lock();
        std::env::remove_var("LABELS_PORT");
        std::env::remove_var("BF_LABELS_PORT");
        std::env::set_var("BF_SIDE_BY_SIDE", "1");
        assert_eq!(labels_port(), SIDE_BY_SIDE_PORT);
        assert_eq!(page_labels_port(), ELECTRON_COMPAT_PORT);
        std::env::remove_var("BF_SIDE_BY_SIDE");
    }

    #[test]
    fn only_a_checkout_build_has_a_repo_root() {
        let built = Path::new("/home/desk/shop-desktop/apps/tools-tauri/src-tauri/target/release/app");
        assert_eq!(
            checkout_root_of(built),
            Some(PathBuf::from("/home/desk/shop-desktop"))
        );
        assert_eq!(checkout_root_of(Path::new("/usr/bin/app")), None);
        assert_eq!(checkout_root_of(Path::new("/opt/a/b/c/d/app")), None);
    }
}
