//! In-process Labels HTTP (Rust) — CORS + printer + silent print + print-ro dry-run.
//! Prefer this over spawning Node when `BF_LABELS_NATIVE=1` (default for Tauri demo).
//! Never changes the OS default printer.
//! Cap’n Print UI: Electron `/api/printer` shape + Labels editor HTML on `/` (health on `/health`).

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

/// Embedded Labels editor (same files as Node `labels/public`) — one binary, no Node UI.
const LABELS_INDEX_HTML: &str = include_str!("../../../../labels/public/index.html");
const LABELS_APP_JS: &str = include_str!("../../../../labels/public/app.js");
const LABELS_APP_CSS: &str = include_str!("../../../../labels/public/app.css");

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

/// FALLBACK_MEDIA from labels/shared/media.mjs — Print UI needs `sizes[]` with sku/dims.
const FALLBACK_MEDIA: &[(&str, &str, &str, f64, f64, [f64; 4])] = &[
    ("w79h252", "30252", "30252 Address", 79.0, 252.0, [4.32, 4.32, 76.08, 235.44]),
    ("w79h252.1", "30320", "30320 Address", 79.0, 252.0, [4.32, 4.32, 76.08, 235.44]),
    ("w54h144.1", "30330", "30330 Return Address", 54.0, 144.0, [4.08, 4.32, 51.12, 127.68]),
    ("w102h252", "30321", "30321 Large Address", 102.0, 251.0, [4.32, 3.84, 98.4, 234.48]),
    ("w154h286", "30323", "30323 Shipping", 154.0, 286.0, [4.32, 4.32, 150.24, 270.48]),
    ("w167h288", "30256", "30256 Large Shipping", 167.0, 288.0, [4.08, 4.32, 163.68, 271.2]),
    ("w57h248", "30327", "30327 File Folder", 57.0, 248.0, [0.0, 4.32, 53.52, 231.6]),
    ("w72h72.1", "30332", "30332 1 in x 1 in", 72.0, 72.0, [4.08, 4.32, 69.12, 64.8]),
    ("w162h90.1", "30334", "30334 2-1/4 in x 1-1/4 in", 162.0, 90.0, [2.88, 4.32, 159.12, 85.68]),
    ("w72h154.1", "30336", "30336 1 in x 2-1/8 in", 72.0, 154.0, [4.08, 4.32, 69.12, 146.64]),
    ("w154h198.1", "30324", "30324 Large", 154.0, 198.0, [2.88, 4.32, 150.24, 182.16]),
    ("w167h288.2", "30857", "30857 Badge Label", 167.0, 288.0, [4.08, 4.32, 163.68, 271.2]),
    ("w176h292", "30856", "30856 Badge Card", 176.0, 292.0, [0.0, 4.32, 161.28, 264.72]),
    ("w71h144", "30373", "30373 Price Tag", 71.0, 144.0, [0.0, 85.44, 67.44, 139.68]),
    ("w144h252", "30374", "30374 Appointment Card", 144.0, 252.0, [8.64, 4.32, 141.12, 225.12]),
    ("w167h539", "99019", "99019 Large Lever Arch", 167.0, 539.0, [4.08, 4.32, 163.68, 522.72]),
    ("w102h252.1", "99012", "99012 Large Address", 102.0, 252.0, [4.32, 4.32, 98.4, 234.96]),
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

fn is_loopback_origin(origin: &str) -> bool {
    let o = origin.to_ascii_lowercase();
    o.starts_with("http://127.0.0.1")
        || o.starts_with("http://localhost")
        || o.starts_with("http://[::1]")
}

fn cors_allowed(origin: &str, method: &Method, pathname: &str, dry_run: bool) -> bool {
    let read = *method == Method::GET || *method == Method::OPTIONS;
    let write = *method == Method::POST || *method == Method::PUT || *method == Method::OPTIONS;

    if is_desk_extension_origin(origin) {
        return pathname == "/api/print-ro" && write;
    }
    // Labels editor on loopback may update Desk — Electron serves these on :8080.
    if is_loopback_origin(origin)
        && (pathname == "/api/desk-extension" || pathname == "/api/update-desk-extension")
    {
        return (pathname == "/api/desk-extension" && read)
            || (pathname == "/api/update-desk-extension" && write);
    }
    if !shop_origins().iter().any(|o| o == origin) {
        return false;
    }
    match pathname {
        "/api/printer" | "/api/qr" => read,
        "/api/labels" => read || *method == Method::PUT || *method == Method::OPTIONS,
        "/api/print" => write,
        "/api/print-ro" => dry_run && (*method == Method::POST || *method == Method::OPTIONS),
        "/api/desk-extension" => read,
        "/api/update-desk-extension" => write,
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

fn bytes_response(
    status: StatusCode,
    origin: &str,
    content_type: &str,
    body: &'static str,
) -> Response<Full<Bytes>> {
    apply_cors(Response::builder(), origin)
        .status(status)
        .header("Content-Type", content_type)
        .body(Full::new(Bytes::from(body)))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::from(""))))
}

fn media_sizes() -> Vec<Value> {
    FALLBACK_MEDIA
        .iter()
        .map(|(key, sku, name, width, height, imageable)| {
            json!({
                "key": key,
                "sku": sku,
                "name": name,
                "widthPt": width,
                "heightPt": height,
                "imageable": imageable,
            })
        })
        .collect()
}

/// Electron-parity printer JSON so Labels Print UI (`queue` / `sizes` / `queuePresent`) works.
fn describe_printer() -> Value {
    let sizes = media_sizes();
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
            let message = if state == "idle" {
                format!("{name} is ready. · Pick the loaded label size below — Print does not need a roll read.")
            } else if uri.is_empty() {
                format!("{name} · {state}")
            } else {
                format!("{name} · {uri}")
            };
            json!({
                // Electron Labels keys (labels/shared/detect.mjs) — Print button depends on these.
                "queue": name,
                "queuePresent": true,
                "ppd": "",
                "state": state,
                "uri": uri,
                "message": message,
                "roll": Value::Null,
                "rollProbe": "manual",
                "usb": "",
                "usbError": "",
                "sizes": sizes,
                // Early rust-native aliases (kept for soak/health scripts).
                "present": true,
                "name": name,
                "engine": "rust-native",
                "livePrintEnabled": live_print_enabled(),
                "capabilities": { "shopPrintCors": true },
                "mediaKeys": PAGE_KEYS,
            })
        }
        None => json!({
            "queue": "LabelWriter550",
            "queuePresent": false,
            "ppd": "",
            "state": "missing",
            "uri": "",
            "message": "No LabelWriter/DYMO CUPS queue is installed on this computer.",
            "roll": Value::Null,
            "rollProbe": "manual",
            "usb": "",
            "usbError": "",
            "sizes": sizes,
            "present": false,
            "name": "LabelWriter550",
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
    let final_path = dir.join("labels.json");
    let tmp = dir.join(format!(
        "labels.{}.tmp",
        std::process::id()
    ));
    std::fs::write(&tmp, format!("{out}\n")).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &final_path).map_err(|e| e.to_string())
}

fn qr_matrix(text: &str) -> Value {
    use qrcode::{Color, EcLevel, QrCode};
    let raw = text.chars().take(80).collect::<String>();
    let payload = if raw.trim().is_empty() {
        " ".to_string()
    } else {
        raw
    };
    match QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M) {
        Ok(code) => {
            let width = code.width();
            let mut cells = Vec::with_capacity(width * width);
            for y in 0..width {
                for x in 0..width {
                    cells.push(if code[(x, y)] == Color::Dark { 1 } else { 0 });
                }
            }
            json!({ "size": width, "cells": cells })
        }
        Err(_) => json!({ "size": 21, "cells": vec![0; 21 * 21], "error": "qr_encode_failed" }),
    }
}

fn urlencoding_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let h = |c: u8| -> Option<u8> {
                    match c {
                        b'0'..=b'9' => Some(c - b'0'),
                        b'a'..=b'f' => Some(c - b'a' + 10),
                        b'A'..=b'F' => Some(c - b'A' + 10),
                        _ => None,
                    }
                };
                if let (Some(a), Some(b)) = (h(bytes[i + 1]), h(bytes[i + 2])) {
                    out.push((a << 4) | b);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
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

    // Health stays JSON. `/` serves the Labels editor HTML (Electron parity) so Cap’n Print works.
    if path == "/health" {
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

    if method == Method::GET && (path == "/" || path == "/index.html") {
        return Ok(bytes_response(
            StatusCode::OK,
            &origin,
            "text/html; charset=utf-8",
            LABELS_INDEX_HTML,
        ));
    }
    if method == Method::GET && path == "/app.js" {
        return Ok(bytes_response(
            StatusCode::OK,
            &origin,
            "application/javascript; charset=utf-8",
            LABELS_APP_JS,
        ));
    }
    if method == Method::GET && path == "/app.css" {
        return Ok(bytes_response(
            StatusCode::OK,
            &origin,
            "text/css; charset=utf-8",
            LABELS_APP_CSS,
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

    // Desk extension (localhost Labels UI) — Electron desk-update.mjs parity.
    if method == Method::GET && path == "/api/desk-extension" {
        let host = req
            .headers()
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !crate::desk_ext::is_loopback_host_header(host) && !host.is_empty() {
            return Ok(json_response(
                StatusCode::FORBIDDEN,
                &origin,
                json!({
                    "error": "localhost_only",
                    "message": "Desk updates are only available from this machine."
                }),
            ));
        }
        let app_root = crate::labels::resolve_app_root();
        return Ok(json_response(
            StatusCode::OK,
            &origin,
            crate::desk_ext::desk_extension_status(&app_root),
        ));
    }
    if method == Method::POST && path == "/api/update-desk-extension" {
        let host = req
            .headers()
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !crate::desk_ext::is_loopback_host_header(host) && !host.is_empty() {
            return Ok(json_response(
                StatusCode::FORBIDDEN,
                &origin,
                json!({
                    "error": "localhost_only",
                    "message": "Desk updates are only available from this machine."
                }),
            ));
        }
        let app_root = crate::labels::resolve_app_root();
        let result = crate::desk_ext::apply_desk_extension_update(&app_root);
        // Electron: ok / hub_upload / signed_staged / hub_signed_kept → 200; else 500.
        let status = if result.get("ok").and_then(|v| v.as_bool()) == Some(true)
            || matches!(
                result.get("mode").and_then(|v| v.as_str()),
                Some("hub_upload") | Some("signed_staged")
            )
            || result.get("error").and_then(|v| v.as_str()) == Some("hub_signed_kept")
        {
            StatusCode::OK
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
        return Ok(json_response(status, &origin, result));
    }

    if method == Method::GET && path == "/api/qr" {
        let text = query
            .split('&')
            .find_map(|pair| {
                let mut it = pair.splitn(2, '=');
                let k = it.next().unwrap_or("");
                let v = it.next().unwrap_or("");
                if k == "text" {
                    Some(urlencoding_decode(v))
                } else {
                    None
                }
            })
            .unwrap_or_else(|| " ".into());
        return Ok(json_response(StatusCode::OK, &origin, qr_matrix(&text)));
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
        let doc = labels_ro::build_ro_label_doc(&fields);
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
                    "skipped": false,
                    "dryRun": true,
                    "engine": "rust-native",
                    "livePrintEnabled": live_print_enabled(),
                    "fields": {
                        "lastName": fields.last_name,
                        "model": fields.model,
                        "roNumber": fields.ro_number,
                    },
                    "lines": lines,
                    "doc": doc,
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
                    "doc": doc,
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
                        "skipped": false,
                        "dryRun": false,
                        "engine": "rust-native",
                        "job": job,
                        "fields": {
                            "lastName": fields.last_name,
                            "model": fields.model,
                            "roNumber": fields.ro_number,
                        },
                        "lines": lines,
                        "doc": doc,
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
        if dry_run || force_dry_run() {
            let _ = std::fs::remove_file(&png_path);
            crate::hang_watchdog::mark(if force_dry_run() {
                "api/print DRY_RUN forced by BF_LABELS_DRY_RUN"
            } else {
                "api/print DRY_RUN via ?dryRun=1"
            });
            return Ok(json_response(
                StatusCode::OK,
                &origin,
                json!({
                    "ok": true,
                    "printed": false,
                    "dryRun": true,
                    "engine": "rust-native",
                    "pageKey": page_key,
                    "message": "Dry run only — no label was sent to the printer."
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

fn write_labels_port_tip(port: u16, compat: Option<u16>) {
    let tip = crate::session::session_dir().join("labels-port.json");
    let compat_json = match compat {
        Some(c) => c.to_string(),
        None => "null".into(),
    };
    let _ = std::fs::create_dir_all(crate::session::session_dir());
    let _ = std::fs::write(
        tip,
        format!(
            "{{\n  \"port\": {port},\n  \"compatPort\": {compat_json},\n  \"url\": \"http://127.0.0.1:{port}/\",\n  \"engine\": \"rust-native\",\n  \"autoBoot\": true\n}}\n"
        ),
    );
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
    write_labels_port_tip(port, None);

    // Dual-run only: primary :8081 plus Desk-compat :8080 when free so Check again
    // still works if something probes Electron's port. Solo cutover already owns :8080.
    let compat = crate::labels::ELECTRON_COMPAT_PORT;
    if port != compat {
        match TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], compat))).await {
            Ok(extra) => {
                crate::crash_log::info(format!(
                    "Labels Desk-compat also listening on :{compat} (same handler as :{port})"
                ));
                crate::hang_watchdog::mark(format!("labels compat bind :{compat}"));
                spawn_labels_listener(extra, data_root.clone());
                write_labels_port_tip(port, Some(compat));
            }
            Err(err) => {
                crate::crash_log::warn(format!(
                    "Labels compat :{compat} busy ({err}) — Desk may use Electron Labels; shop Print rewritten to :{port}"
                ));
                write_labels_port_tip(port, None);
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
    fn qr_matrix_has_dark_modules() {
        let v = qr_matrix("BF");
        assert!(v["size"].as_u64().unwrap() >= 21);
        let cells = v["cells"].as_array().unwrap();
        assert!(cells.iter().any(|c| c.as_u64() == Some(1)));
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

    #[test]
    fn printer_sizes_match_electron_fallback_media() {
        let sizes = media_sizes();
        assert_eq!(sizes.len(), FALLBACK_MEDIA.len());
        assert_eq!(sizes[0]["key"], "w79h252");
        assert_eq!(sizes[0]["sku"], "30252");
        assert!(sizes[0]["widthPt"].as_f64().unwrap() > 0.0);
        assert_eq!(sizes[0]["imageable"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn printer_json_has_electron_keys() {
        let body = describe_printer();
        assert!(body.get("queue").is_some());
        assert!(body.get("queuePresent").is_some());
        assert!(body
            .get("sizes")
            .and_then(|s| s.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false));
        assert!(body.get("rollProbe").is_some());
        assert_eq!(body["capabilities"]["shopPrintCors"], true);
    }

    #[test]
    fn embedded_labels_ui_assets_present() {
        assert!(LABELS_INDEX_HTML.contains("<title>Labels</title>"));
        assert!(LABELS_APP_JS.contains("/api/printer"));
        assert!(LABELS_APP_JS.contains("x-page-size"));
        assert!(LABELS_APP_CSS.contains(".print"));
    }
}
