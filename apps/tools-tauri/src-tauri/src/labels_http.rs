//! In-process Labels HTTP (Rust) — CORS + printer + silent print + print-ro dry-run.
//! Prefer this over spawning Node when `BF_LABELS_NATIVE=1` (default for Tauri demo).
//! Never changes the OS default printer.

use crate::labels_native::{cups_queue_name, send_pdf_silent};
use crate::labels_ro;
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

const SHOP_ORIGINS: &[&str] = &[
    "https://shop.blackforestautomotive.com",
    "https://www.shop.blackforestautomotive.com",
];

/// Known LabelWriter 550 page keys (subset; matches labels/shared/media.mjs).
const PAGE_KEYS: &[&str] = &[
    "w79h252",
    "w79h252.1",
    "w54h144.1",
    "w102h252",
    "w154h286",
    "w167h288",
    "w57h248",
    "w72h72.1",
    "w162h90.1",
    "w72h154.1",
    "w154h198.1",
    "w167h288.2",
    "w176h292",
    "w71h144",
    "w144h252",
    "w167h539",
    "w102h252.1",
];

#[derive(Clone)]
pub struct LabelsHttpHandle {
    pub port: u16,
    pub url: String,
    stop: Arc<parking_lot::Mutex<Option<oneshot::Sender<()>>>>,
}

impl LabelsHttpHandle {
    pub async fn stop(self) {
        if let Some(tx) = self.stop.lock().take() {
            let _ = tx.send(());
        }
    }
}

pub fn prefer_native() -> bool {
    match std::env::var("BF_LABELS_NATIVE") {
        Ok(v) => {
            let t = v.trim().to_ascii_lowercase();
            !(t == "0" || t == "false" || t == "no" || t == "off" || t == "node")
        }
        Err(_) => true, // Tauri demo default: in-process Rust
    }
}

/// Force dry-run (no paper) for agent soaks / CI. Product default is **live** —
/// Desk Create RO and shop Print must print when told (Electron parity).
/// Cap’n correction: do not default-off live print.
/// Opt out of paper: `BF_LABELS_DRY_RUN=1` (or request `?dryRun=1` / body dryRun).
pub fn force_dry_run() -> bool {
    std::env::var("BF_LABELS_DRY_RUN")
        .map(|v| {
            let t = v.trim().to_ascii_lowercase();
            t == "1" || t == "true" || t == "yes" || t == "on"
        })
        .unwrap_or(false)
}

/// Live paper is allowed unless BF_LABELS_DRY_RUN forces dry-run.
pub fn live_print_enabled() -> bool {
    !force_dry_run()
}

fn shop_origins() -> Vec<String> {
    let mut out: Vec<String> = SHOP_ORIGINS.iter().map(|s| (*s).to_string()).collect();
    if let Ok(raw) = std::env::var("LABELS_CORS_ORIGINS") {
        for piece in raw.split([',', ' ', '\t', '\n']) {
            let t = piece.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
        }
    }
    out
}

fn is_desk_extension_origin(origin: &str) -> bool {
    let o = origin.to_ascii_lowercase();
    o.starts_with("chrome-extension://") || o.starts_with("moz-extension://")
}

fn cors_allowed(origin: &str, method: &Method, pathname: &str, dry_run: bool) -> bool {
    let read = *method == Method::GET || *method == Method::OPTIONS;
    let write = *method == Method::POST || *method == Method::PUT || *method == Method::OPTIONS;

    if is_desk_extension_origin(origin) {
        return pathname == "/api/print-ro" && write;
    }
    if !shop_origins().iter().any(|o| o == origin) {
        return false;
    }
    match pathname {
        "/api/printer" | "/api/qr" => read,
        "/api/labels" => read || *method == Method::PUT || *method == Method::OPTIONS,
        "/api/print" => write,
        "/api/print-ro" => dry_run && (*method == Method::POST || *method == Method::OPTIONS),
        _ => false,
    }
}

fn safe_page_key(raw: &str) -> Option<String> {
    let key = raw.trim();
    PAGE_KEYS
        .iter()
        .find(|k| k.eq_ignore_ascii_case(key))
        .map(|k| (*k).to_string())
}

fn apply_cors(builder: hyper::http::response::Builder, origin: &str) -> hyper::http::response::Builder {
    let mut b = builder
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Private-Network", "true");
    if !origin.is_empty() {
        b = b
            .header("Access-Control-Allow-Origin", origin)
            .header(
                "Access-Control-Allow-Methods",
                "GET, POST, PUT, OPTIONS",
            )
            .header(
                "Access-Control-Allow-Headers",
                "Accept, Content-Type, X-Page-Size, X-Width-Pt, X-Height-Pt, X-Copies",
            );
    }
    b
}

fn json_response(status: StatusCode, origin: &str, body: Value) -> Response<Full<Bytes>> {
    let bytes = Bytes::from(body.to_string());
    apply_cors(Response::builder(), origin)
        .status(status)
        .header("Content-Type", "application/json; charset=utf-8")
        .body(Full::new(bytes))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::from("{}"))))
}

fn describe_printer() -> Value {
    match cups_queue_name() {
        Some(name) => {
            let listed = Command::new("lpstat")
                .args(["-p", &name, "-l"])
                .output()
                .ok();
            let uri = Command::new("lpstat")
                .args(["-v", &name])
                .output()
                .ok()
                .and_then(|o| {
                    let text = String::from_utf8_lossy(&o.stdout);
                    text.split(':')
                        .nth(1)
                        .map(|s| s.trim().to_string())
                })
                .unwrap_or_default();
            let text = listed
                .as_ref()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            let state = if text.to_ascii_lowercase().contains("disabled") {
                "paused"
            } else if text.to_ascii_lowercase().contains("printing")
                || text.to_ascii_lowercase().contains("processing")
            {
                "printing"
            } else {
                "idle"
            };
            json!({
                "present": true,
                "state": state,
                "uri": uri,
                "name": name,
                "message": if uri.is_empty() {
                    format!("{name} is ready.")
                } else {
                    format!("{name} · {uri}")
                },
                "engine": "rust-native",
                "livePrintEnabled": live_print_enabled(),
                "capabilities": { "shopPrintCors": true },
                "mediaKeys": PAGE_KEYS,
            })
        }
        None => json!({
            "present": false,
            "state": "missing",
            "uri": "",
            "name": "LabelWriter550",
            "message": "No LabelWriter/DYMO CUPS queue is installed on this computer.",
            "engine": "rust-native",
            "livePrintEnabled": live_print_enabled(),
            "capabilities": { "shopPrintCors": true },
            "mediaKeys": PAGE_KEYS,
        }),
    }
}

fn labels_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("LABELS_DATA_DIR") {
        return PathBuf::from(dir);
    }
    crate::session::session_dir().join("labels-data")
}

fn read_labels_docs() -> Value {
    let path = labels_data_dir().join("labels.json");
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| json!({ "docs": [], "activeId": "" })),
        Err(_) => json!({ "docs": [], "activeId": "" }),
    }
}

fn write_labels_docs(body: &Value) -> Result<(), String> {
    let dir = labels_data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let docs = body
        .get("docs")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    let docs: Vec<Value> = docs.into_iter().take(40).collect();
    let active = body
        .get("activeId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let out = json!({ "docs": docs, "activeId": active });
    std::fs::write(dir.join("labels.json"), out.to_string()).map_err(|e| e.to_string())
}

fn png_to_pdf(png_path: &Path, pdf_path: &Path) -> Result<(), String> {
    // Prefer ImageMagick / magick; never touch the default printer. Cap wait so print HTTP can't hang.
    for (bin, args_prefix) in [
        ("magick", vec![png_path.to_string_lossy().to_string()]),
        ("convert", vec![png_path.to_string_lossy().to_string()]),
    ] {
        let mut cmd = Command::new(bin);
        for a in &args_prefix {
            cmd.arg(a);
        }
        cmd.arg(pdf_path);
        match crate::process_timeout::status_with_timeout(
            &mut cmd,
            std::time::Duration::from_secs(20),
        ) {
            Ok(status) if status.success() && pdf_path.is_file() => return Ok(()),
            Ok(_) => {}
            Err(err) => {
                crate::crash_log::warn(format!("{bin} png→pdf timeout/fail: {err}"));
            }
        }
    }
    Err("Need ImageMagick (`magick`/`convert`) to raster→PDF for silent CUPS print, or set BF_LABELS_NATIVE=0 to use Node Labels.".into())
}

async fn handle(
    req: Request<Incoming>,
    data_root: PathBuf,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let origin = req
        .headers()
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("").to_string();
    let dry_run = query.contains("dryRun=1") || query.contains("dryRun=true");

    if path == "/health" || path == "/" {
        return Ok(json_response(
            StatusCode::OK,
            &origin,
            json!({
                "ok": true,
                "service": "blackforest-labels-rust",
                "engine": "rust-native",
                "livePrintEnabled": live_print_enabled(),
            }),
        ));
    }

    // CORS preflight / enforce
    if !origin.is_empty() && !cors_allowed(&origin, &method, &path, dry_run) {
        if method == Method::OPTIONS {
            return Ok(apply_cors(Response::builder(), &origin)
                .status(StatusCode::FORBIDDEN)
                .body(Full::new(Bytes::new()))
                .unwrap());
        }
        if method == Method::POST || method == Method::PUT {
            return Ok(json_response(
                StatusCode::FORBIDDEN,
                &origin,
                json!({
                    "error": "origin_not_allowed",
                    "message": "This Labels service does not allow that web origin."
                }),
            ));
        }
    }

    if method == Method::OPTIONS {
        return Ok(apply_cors(Response::builder(), &origin)
            .status(StatusCode::NO_CONTENT)
            .body(Full::new(Bytes::new()))
            .unwrap());
    }

    if method == Method::GET && path == "/api/printer" {
        return Ok(json_response(StatusCode::OK, &origin, describe_printer()));
    }

    if method == Method::GET && path == "/api/labels" {
        return Ok(json_response(StatusCode::OK, &origin, read_labels_docs()));
    }

    if method == Method::PUT && path == "/api/labels" {
        let collected = req.collect().await;
        let bytes = match collected {
            Ok(c) => c.to_bytes(),
            Err(_) => {
                return Ok(json_response(
                    StatusCode::BAD_REQUEST,
                    &origin,
                    json!({ "error": "body read failed" }),
                ))
            }
        };
        let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        return match write_labels_docs(&parsed) {
            Ok(()) => Ok(json_response(StatusCode::OK, &origin, json!({ "ok": true }))),
            Err(err) => Ok(json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &origin,
                json!({ "error": err }),
            )),
        };
    }

    if method == Method::POST && path == "/api/print-ro" {
        let collected = req.collect().await;
        let bytes = match collected {
            Ok(c) => c.to_bytes(),
            Err(_) => Bytes::new(),
        };
        let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(json!({}));
        let fields = match labels_ro::normalize_ro_payload(&parsed) {
            Ok(f) => f,
            Err(err) => {
                return Ok(json_response(
                    StatusCode::BAD_REQUEST,
                    &origin,
                    json!({ "ok": false, "printed": false, "error": err }),
                ));
            }
        };
        let dry = dry_run || fields.dry_run || force_dry_run();
        let lines = labels_ro::ro_label_lines(&fields);
        if dry {
            if force_dry_run() && !dry_run && !fields.dry_run {
                crate::hang_watchdog::mark("print-ro DRY_RUN forced by BF_LABELS_DRY_RUN");
            }
            return Ok(json_response(
                StatusCode::OK,
                &origin,
                json!({
                    "ok": true,
                    "printed": false,
                    "dryRun": true,
                    "engine": "rust-native",
                    "livePrintEnabled": live_print_enabled(),
                    "fields": {
                        "lastName": fields.last_name,
                        "model": fields.model,
                        "roNumber": fields.ro_number,
                    },
                    "lines": lines,
                    "message": "Dry run only — no label was sent to the printer."
                }),
            ));
        }
        // Idempotency by concrete RO id (Node parity) — empty RO# always prints.
        if !fields.ro_number.is_empty() && crate::ro_idempotency::has(&fields.ro_number) {
            crate::hang_watchdog::mark(format!(
                "print-ro SKIP already printed RO {}",
                fields.ro_number
            ));
            return Ok(json_response(
                StatusCode::OK,
                &origin,
                json!({
                    "ok": true,
                    "skipped": true,
                    "printed": false,
                    "dryRun": false,
                    "engine": "rust-native",
                    "message": format!(
                        "Already printed RO {} within 24h.",
                        fields.ro_number
                    ),
                    "fields": {
                        "lastName": fields.last_name,
                        "model": fields.model,
                        "roNumber": fields.ro_number,
                    },
                    "lines": lines,
                }),
            ));
        }
        // Live Create RO (Desk) — same as Electron: print when told.
        crate::hang_watchdog::mark("print-ro LIVE begin");
        let pdf = match labels_ro::render_ro_label_pdf(&fields) {
            Ok(b) => b,
            Err(err) => {
                return Ok(json_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &origin,
                    json!({ "ok": false, "printed": false, "error": err }),
                ));
            }
        };
        let dir = data_root.join("print-tmp");
        let _ = std::fs::create_dir_all(&dir);
        let stamp = chrono::Utc::now().timestamp_millis();
        let pdf_path = dir.join(format!("ro-{stamp}.pdf"));
        if let Err(err) = std::fs::write(&pdf_path, &pdf) {
            return Ok(json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &origin,
                json!({ "ok": false, "printed": false, "error": err.to_string() }),
            ));
        }
        let result = send_pdf_silent(&pdf_path, labels_ro::page_key());
        let _ = std::fs::remove_file(&pdf_path);
        return match result {
            Ok(job) => {
                crate::ro_idempotency::mark(
                    &fields.ro_number,
                    &fields.last_name,
                    &fields.model,
                );
                crate::hang_watchdog::mark(format!("print-ro LIVE ok job={job}"));
                Ok(json_response(
                    StatusCode::OK,
                    &origin,
                    json!({
                        "ok": true,
                        "printed": true,
                        "dryRun": false,
                        "engine": "rust-native",
                        "job": job,
                        "fields": {
                            "lastName": fields.last_name,
                            "model": fields.model,
                            "roNumber": fields.ro_number,
                        },
                        "lines": lines,
                        "message": "Label sent to the LabelWriter."
                    }),
                ))
            }
            Err(err) => Ok(json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &origin,
                json!({ "ok": false, "printed": false, "error": err }),
            )),
        };
    }

    if method == Method::POST && path == "/api/print" {
        let page_header = req
            .headers()
            .get("x-page-size")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let Some(page_key) = safe_page_key(&page_header) else {
            return Ok(json_response(
                StatusCode::BAD_REQUEST,
                &origin,
                json!({ "error": "That label size is not on the 550." }),
            ));
        };
        let collected = req.collect().await;
        let png = match collected {
            Ok(c) => c.to_bytes(),
            Err(_) => Bytes::new(),
        };
        if png.len() < 32 {
            return Ok(json_response(
                StatusCode::BAD_REQUEST,
                &origin,
                json!({ "error": "Nothing to print." }),
            ));
        }
        let dir = data_root.join("print-tmp");
        let _ = std::fs::create_dir_all(&dir);
        let stamp = chrono::Utc::now().timestamp_millis();
        let png_path = dir.join(format!("label-{stamp}.png"));
        let pdf_path = dir.join(format!("label-{stamp}.pdf"));
        if let Err(err) = std::fs::write(&png_path, &png) {
            return Ok(json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &origin,
                json!({ "error": err.to_string() }),
            ));
        }
        if force_dry_run() {
            let _ = std::fs::remove_file(&png_path);
            crate::hang_watchdog::mark("api/print DRY_RUN forced by BF_LABELS_DRY_RUN");
            return Ok(json_response(
                StatusCode::OK,
                &origin,
                json!({
                    "ok": true,
                    "printed": false,
                    "dryRun": true,
                    "engine": "rust-native",
                    "pageKey": page_key,
                    "message": "Dry run only (BF_LABELS_DRY_RUN=1) — no label was sent to the printer."
                }),
            ));
        }
        if let Err(err) = png_to_pdf(&png_path, &pdf_path) {
            let _ = std::fs::remove_file(&png_path);
            return Ok(json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &origin,
                json!({ "error": err }),
            ));
        }
        crate::hang_watchdog::mark("api/print LIVE begin");
        let result = send_pdf_silent(&pdf_path, &page_key);
        let _ = std::fs::remove_file(&png_path);
        let _ = std::fs::remove_file(&pdf_path);
        return match result {
            Ok(job) => {
                crate::hang_watchdog::mark(format!("api/print LIVE ok job={job}"));
                Ok(json_response(
                    StatusCode::OK,
                    &origin,
                    json!({ "ok": true, "job": job, "engine": "rust-native", "pageKey": page_key }),
                ))
            }
            Err(err) => Ok(json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &origin,
                json!({ "error": err }),
            )),
        };
    }

    Ok(json_response(
        StatusCode::NOT_FOUND,
        &origin,
        json!({ "error": "not_found" }),
    ))
}

fn spawn_labels_listener(listener: TcpListener, data_root: PathBuf) {
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let io = TokioIo::new(stream);
            let data_root = data_root.clone();
            tokio::spawn(async move {
                let service = service_fn(move |req| handle(req, data_root.clone()));
                let _ = http1::Builder::new().serve_connection(io, service).await;
            });
        }
    });
}

pub async fn start_labels_http(port: u16) -> anyhow::Result<LabelsHttpHandle> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr).await?;
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    // Process-lifetime server (GUI); keep receiver so stop_tx remains meaningful if used later.
    std::mem::forget(stop_rx);
    let data_root = labels_data_dir();
    let _ = std::fs::create_dir_all(&data_root);

    spawn_labels_listener(listener, data_root.clone());

    // Desk Create RO still posts http://127.0.0.1:8080 — when side-by-side primary is
    // :8081 and Electron Labels is not on :8080, also serve the same handler there.
    let compat = crate::labels::ELECTRON_COMPAT_PORT;
    if port != compat {
        match TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], compat))).await {
            Ok(extra) => {
                crate::crash_log::info(format!(
                    "Labels Desk-compat also listening on :{compat} (same handler as :{port})"
                ));
                crate::hang_watchdog::mark(format!("labels compat bind :{compat}"));
                spawn_labels_listener(extra, data_root.clone());
                // Advertise active Labels port for Desk/helpers that look it up.
                let tip = crate::session::session_dir().join("labels-port.json");
                let _ = std::fs::write(
                    tip,
                    format!(
                        "{{\n  \"port\": {port},\n  \"compatPort\": {compat},\n  \"url\": \"http://127.0.0.1:{port}/\",\n  \"engine\": \"rust-native\"\n}}\n"
                    ),
                );
            }
            Err(err) => {
                crate::crash_log::warn(format!(
                    "Labels compat :{compat} busy ({err}) — Desk Create RO may hit Electron Labels; shop Print rewritten to :{port} in WebView"
                ));
                let tip = crate::session::session_dir().join("labels-port.json");
                let _ = std::fs::write(
                    tip,
                    format!(
                        "{{\n  \"port\": {port},\n  \"compatPort\": null,\n  \"url\": \"http://127.0.0.1:{port}/\",\n  \"engine\": \"rust-native\"\n}}\n"
                    ),
                );
            }
        }
    }

    // Optional ::1 — opt in: BF_LABELS_IPV6=1
    let want_v6 = std::env::var("BF_LABELS_IPV6")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if want_v6 {
        if let Ok(listener6) =
            TcpListener::bind(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port))).await
        {
            spawn_labels_listener(listener6, data_root);
        }
    }

    Ok(LabelsHttpHandle {
        port,
        url: format!("http://127.0.0.1:{port}/"),
        stop: Arc::new(parking_lot::Mutex::new(Some(stop_tx))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cors_shop_print_and_desk_print_ro() {
        assert!(cors_allowed(
            "https://shop.blackforestautomotive.com",
            &Method::POST,
            "/api/print",
            false
        ));
        assert!(cors_allowed(
            "chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef",
            &Method::POST,
            "/api/print-ro",
            false
        ));
        assert!(!cors_allowed(
            "https://shop.blackforestautomotive.com",
            &Method::POST,
            "/api/print-ro",
            false
        ));
        assert!(cors_allowed(
            "https://shop.blackforestautomotive.com",
            &Method::POST,
            "/api/print-ro",
            true
        ));
    }

    #[test]
    fn page_key_whitelist() {
        assert_eq!(safe_page_key("w79h252").as_deref(), Some("w79h252"));
        assert!(safe_page_key("Letter").is_none());
    }

    #[test]
    fn live_print_defaults_on_unless_dry_run_env() {
        std::env::remove_var("BF_LABELS_DRY_RUN");
        std::env::remove_var("BF_LABELS_LIVE_PRINT");
        assert!(live_print_enabled());
        assert!(!force_dry_run());
        std::env::set_var("BF_LABELS_DRY_RUN", "1");
        assert!(force_dry_run());
        assert!(!live_print_enabled());
        std::env::remove_var("BF_LABELS_DRY_RUN");
    }
}
