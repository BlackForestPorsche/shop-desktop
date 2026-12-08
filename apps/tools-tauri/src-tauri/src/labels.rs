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
    if crate::desk_bridge::side_by_side_enabled() {
        SIDE_BY_SIDE_PORT
    } else {
        ELECTRON_COMPAT_PORT
    }
}

pub fn labels_url(port: u16) -> String {
    format!("http://{DEFAULT_HOST}:{port}/")
}

/// Repo root that contains `labels/server.mjs`.
pub fn resolve_app_root() -> PathBuf {
    if let Ok(root) = std::env::var("BF_TOOLS_ROOT") {
        return PathBuf::from(root);
    }
    // src-tauri → apps/tools-tauri → repo root
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or(manifest_dir)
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
pub async fn displace_electron_labels_if_cutover() {
    if crate::desk_bridge::side_by_side_enabled() {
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

/// Prefer in-process Rust Labels HTTP; else adopt/spawn Node `labels/server.mjs`.
pub async fn start_labels_server(app_root: &Path) -> LabelsHandle {
    // Prefer-Tauri / cutover: free Electron `:8080` from labels.service before bind.
    displace_electron_labels_if_cutover().await;

    let port = labels_port();
    let url = labels_url(port);
    let root = labels_root(app_root);
    let entry = labels_entry(&root);

    if crate::labels_http::prefer_native() {
        if probe_labels(&url).await {
            // Something still owns the port after cutover displace (or side-by-side).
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
                // Keep handle alive for process lifetime (leak like Node child).
                std::mem::forget(handle);
                if wait_until_ready(&url).await {
                    let live = crate::labels_http::live_print_enabled();
                    let magick = crate::labels_http::imagemagick_available();
                    crate::crash_log::info(format!(
                        "Rust Labels :{port} livePrintEnabled={live} imageMagick={magick} (BF_LABELS_DRY_RUN forces dry-run; PNG Print needs magick/convert)"
                    ));
                    if !magick {
                        crate::crash_log::warn(
                            "ImageMagick (`magick`/`convert`) missing — Labels Create RO PDF still works; product PNG Print (`POST /api/print`) will fail until ImageMagick is installed or BF_LABELS_NATIVE=0",
                        );
                    }
                    return LabelsHandle {
                        ok: true,
                        owned: true,
                        adopted: false,
                        port,
                        url: url.clone(),
                        reason: format!(
                            "In-process Rust Labels on :{port} (live paper {}; ImageMagick {}).",
                            if live { "ON" } else { "forced dry-run" },
                            if magick { "OK" } else { "MISSING — PNG Print needs magick/convert" }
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

    match cmd.spawn() {
        Ok(child) => {
            let pid = child.id();
            // Detach: leak Child so Labels survives Tools exit (Electron parity).
            std::mem::forget(child);
            write_owner(pid, port, &entry);
            if wait_until_ready(&url).await {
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

pub async fn restart_labels_server(app_root: &Path) -> LabelsHandle {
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
                    let _ = Command::new("taskkill")
                        .args(["/PID", &pid.to_string(), "/F"])
                        .status();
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
