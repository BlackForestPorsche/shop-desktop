//! In-process Labels HTTP (Rust) — CORS + printer + silent print + print-ro dry-run.
//! Prefer this over spawning Node when `BF_LABELS_NATIVE=1` (default for Tauri demo).
//! Never changes the OS default printer.
//! Cap’n Print UI: Electron `/api/printer` shape + Labels editor HTML on `/` (health on `/health`).

use crate::labels_detect;
use crate::labels_native::{cups_queue_name, send_pdf_silent, LPSTAT_TIMEOUT};
use crate::labels_ro;
use bytes::Bytes;
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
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
use std::time::{Duration, Instant};
use tokio::net::TcpListener;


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

#[derive(Clone)]
pub struct LabelsHttpHandle {
    pub port: u16,
    pub url: String,
    listeners: Arc<Vec<tokio::task::JoinHandle<()>>>,
}

impl LabelsHttpHandle {
    /// Free the ports. A label that is printing right now still finishes.
    pub async fn stop(self) {
        for listener in self.listeners.iter() {
            listener.abort();
        }
        while self.listeners.iter().any(|listener| !listener.is_finished()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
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
    crate::desk_bridge::cached_desk_origins(origin).contains(origin.trim())
}

fn is_loopback_origin(origin: &str) -> bool {
    let value = origin.trim();
    let Some(rest) = value.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

/// A page of another program on this computer (`http://localhost:3000`), unless
/// LABELS_CORS_ORIGINS lists it. Browsers set `Host` to the address they connected to.
fn from_other_local_page(origin: &str, host: &str) -> bool {
    let port = |authority: &str| match authority.rsplit_once(':') {
        Some((_, port)) if !port.ends_with(']') => port.parse::<u16>().ok(),
        _ => Some(80),
    };
    is_loopback_origin(origin)
        && port(origin.trim().trim_start_matches("http://")) != port(host.trim())
        && !shop_origins().iter().any(|o| o == origin)
}

fn labels_write_origin_allowed(origin: &str, method: &Method, pathname: &str, dry_run: bool) -> bool {
    let write = (*method == Method::POST || *method == Method::PUT)
        && matches!(
            pathname,
            "/api/print" | "/api/print-ro" | "/api/labels" | "/api/update-desk-extension"
        );
    if !write {
        return true;
    }
    !origin.trim().is_empty() && cors_allowed(origin, method, pathname, dry_run)
}

/// Another website's page gets nothing, not even an answer it cannot read: printer and
/// health checks start programs.
fn from_foreign_page(
    origin: &str,
    fetch_site: &str,
    method: &Method,
    path: &str,
    dry_run: bool,
) -> bool {
    let editor_file = matches!(path, "/" | "/index.html" | "/app.js" | "/app.css");
    if origin.is_empty() {
        // Image and script tags send no Origin. A plain link to the editor still opens it.
        // They cannot read a proof either, and some browsers call Desk's request cross-site.
        return !editor_file && path != "/api/prove" && fetch_site.eq_ignore_ascii_case("cross-site");
    }
    let own_page = is_loopback_origin(origin) && (editor_file || path == "/health");
    !own_page && !cors_allowed(origin, method, path, dry_run)
}

fn cors_allowed(origin: &str, method: &Method, pathname: &str, dry_run: bool) -> bool {
    let read = *method == Method::GET || *method == Method::OPTIONS;
    let write = *method == Method::POST || *method == Method::PUT || *method == Method::OPTIONS;

    if (pathname == "/api/print-ro" && write || pathname == "/api/prove" && read)
        && is_desk_extension_origin(origin) {
        return true;
    }
    // Labels editor on loopback may update Desk — Electron serves these on :8080.
    if is_loopback_origin(origin) {
        if pathname == "/api/desk-extension" {
            return read;
        }
        if pathname == "/api/update-desk-extension" {
            return write;
        }
        if pathname == "/api/printer" || pathname == "/api/qr" {
            return read;
        }
        if pathname == "/api/labels" {
            return read || *method == Method::PUT || *method == Method::OPTIONS;
        }
        if pathname == "/api/print" {
            return write;
        }
        return false;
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
        _ => false,
    }
}

/// This end of the connection, `127.0.0.1:8080`.
#[derive(Clone)]
struct LocalAddress(String);

/// Proof that this Labels runs for the person who has the secret, for callers that found
/// something on the Labels port. The address in it is this connection's own, so nobody can
/// pass the answer on from another port.
fn labels_route_needs_secret(method: &Method, pathname: &str) -> bool {
    if *method == Method::OPTIONS {
        return false;
    }
    if pathname == "/api/labels" {
        return *method == Method::GET || *method == Method::PUT;
    }
    (*method == Method::POST
        && (pathname == "/api/print" || pathname == "/api/print-ro" || pathname == "/api/update-desk-extension"))
        || (*method == Method::GET && pathname == "/api/desk-extension")
}

fn request_has_labels_secret(req: &Request<Incoming>) -> bool {
    let presented = req
        .headers()
        .get("x-blackforest-bridge-secret")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    crate::desk_bridge::is_bridge_secret(presented)
}

fn labels_index_html() -> String {
    let secret = crate::desk_bridge::bridge_secret();
    if secret.is_empty() {
        return LABELS_INDEX_HTML.to_string();
    }
    let tag = format!(
        "<script>window.__BF_LABELS_SECRET__={};</script>",
        serde_json::to_string(&secret).unwrap_or_else(|_| "\"\"".into())
    );
    LABELS_INDEX_HTML.replacen("<head>", &format!("<head>\n    {tag}"), 1)
}

fn prove(req: &Request<Incoming>) -> Option<Value> {
    let nonce = req.uri().query()?.strip_prefix("nonce=")?;
    let LocalAddress(address) = req.extensions().get()?;
    let secret = crate::desk_bridge::bridge_secret();
    if secret.is_empty() || !crate::bridge_proof::is_nonce(nonce) {
        return None;
    }
    let proof = crate::bridge_proof::labels_proof(&secret, address, nonce);
    Some(json!({ "ok": true, "service": "blackforest-labels", "proof": proof }))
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
        // No other site may put the label editor in a frame.
        .header("X-Frame-Options", "DENY")
        .header("Content-Security-Policy", "frame-ancestors 'none'")
        .header("Vary", "Origin");
    if !origin.is_empty() {
        b = b
            .header("Access-Control-Allow-Origin", origin)
            .header("Access-Control-Allow-Private-Network", "true")
            .header(
                "Access-Control-Allow-Methods",
                "GET, POST, PUT, OPTIONS",
            )
            .header(
                "Access-Control-Allow-Headers",
                "Accept, Content-Type, X-Page-Size, X-Width-Pt, X-Height-Pt, X-Copies, X-Blackforest-Bridge-Secret",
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
    body: impl Into<Bytes>,
) -> Response<Full<Bytes>> {
    apply_cors(Response::builder(), origin)
        .status(status)
        .header("Content-Type", content_type)
        .body(Full::new(body.into()))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::from(""))))
}

/// Name, installed, state, device and message of the label printer.
fn printer_queue() -> (String, bool, String, String, String) {
    if cfg!(windows) {
        use crate::labels_windows::{process_env, queue_status, run_program};
        let queue = queue_status(&run_program, &process_env);
        return (queue.name, queue.present, queue.state.into(), queue.port, queue.message);
    }
    match cups_queue_name() {
        Some(name) => {
            let lpstat = |args: &[&str]| {
                crate::process_timeout::output_with_timeout(
                    Command::new("lpstat").args(args),
                    LPSTAT_TIMEOUT,
                )
                .ok()
            };
            let listed = lpstat(&["-p", &name, "-l"]);
            let uri = lpstat(&["-v", &name])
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
                format!("{name} is ready.")
            } else if uri.is_empty() {
                format!("{name} · {state}")
            } else {
                format!("{name} · {uri}")
            };
            (name, true, state.to_string(), uri, message)
        }
        None => (
            "LabelWriter550".to_string(),
            false,
            "missing".to_string(),
            String::new(),
            "No LabelWriter/DYMO CUPS queue is installed on this computer.".to_string(),
        ),
    }
}

/// Electron-parity printer JSON so Labels Print UI (`queue` / `sizes` / `queuePresent`) works.
fn describe_printer() -> Value {
    let (queue_name, present, state, uri, queue_message) = printer_queue();
    let mut body = labels_detect::describe_media_and_roll(
        &queue_name,
        present,
        &state,
        &uri,
        &queue_message,
    );
    if let Some(obj) = body.as_object_mut() {
        obj.insert("present".into(), json!(present));
        obj.insert("name".into(), json!(queue_name));
        obj.insert("engine".into(), json!("rust-native"));
        obj.insert("livePrintEnabled".into(), json!(live_print_enabled()));
        obj.insert("imageMagick".into(), json!(imagemagick_available()));
        obj.insert("pngPrintEngine".into(), json!("printpdf"));
        obj.insert(
            "capabilities".into(),
            json!({
                "shopPrintCors": true,
                "pngPrintInProcess": true,
                "pngPrintNeedsImageMagick": false,
            }),
        );
        obj.insert("mediaKeys".into(), json!(PAGE_KEYS));
    }
    body
}

/// How long one printer check answers later callers.
const PROBE_REUSE: Duration = Duration::from_secs(2);
static PRINTER: tokio::sync::Mutex<Option<(Instant, Value)>> = tokio::sync::Mutex::const_new(None);

/// One printer check at a time, off the server threads, shared by every caller.
async fn printer_status() -> Value {
    let mut last = PRINTER.lock().await;
    if let Some((at, value)) = last.as_ref() {
        if at.elapsed() < PROBE_REUSE {
            return value.clone();
        }
    }
    match tokio::task::spawn_blocking(describe_printer).await {
        Ok(value) => {
            *last = Some((Instant::now(), value.clone()));
            value
        }
        Err(_) => json!({ "error": "The printer check failed." }),
    }
}

fn labels_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("LABELS_DATA_DIR") {
        let t = dir.trim();
        if !t.is_empty() {
            return PathBuf::from(t);
        }
    }
    // Electron Windows: %LOCALAPPDATA%\blackforest-tools\labels
    // Linux/mac: hop-safe shared dir under the same session root (not labels-data).
    crate::session::session_dir().join("labels")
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

/// Optional ImageMagick fallback for PNG→PDF (primary path is in-process printpdf).
/// The answer is kept for 10 seconds: each check starts up to two programs.
pub fn imagemagick_available() -> bool {
    static LAST: parking_lot::Mutex<Option<(Instant, bool)>> = parking_lot::const_mutex(None);
    let mut last = LAST.lock();
    if let Some((at, found)) = *last {
        if at.elapsed() < Duration::from_secs(10) {
            return found;
        }
    }
    let found = find_imagemagick();
    *last = Some((Instant::now(), found));
    found
}

/// On Windows `convert` is a system program that changes disk formats.
const IMAGEMAGICK: &[&str] = if cfg!(windows) { &["magick"] } else { &["magick", "convert"] };

fn find_imagemagick() -> bool {
    for bin in IMAGEMAGICK {
        let mut cmd = Command::new(bin);
        cmd.arg("-version");
        if let Ok(status) =
            crate::process_timeout::status_with_timeout(&mut cmd, std::time::Duration::from_secs(3))
        {
            if status.success() {
                return true;
            }
        }
    }
    false
}

fn pt_to_mm(pt: f64) -> printpdf::Mm {
    printpdf::Mm((pt * 25.4 / 72.0) as f32)
}

fn parse_page_dims_from_key(page_key: &str) -> Option<(f64, f64)> {
    // Electron media keys look like w79h252 or w79h252.1 (suffix is variant, not height).
    let re = regex::Regex::new(r"(?i)^w(\d+)h(\d+)").ok()?;
    let caps = re.captures(page_key)?;
    let w: f64 = caps.get(1)?.as_str().parse().ok()?;
    let h: f64 = caps.get(2)?.as_str().parse().ok()?;
    if (18.0..=800.0).contains(&w) && (18.0..=8000.0).contains(&h) {
        Some((w, h))
    } else {
        None
    }
}

/// Electron `pngToPdf` parity — the picture fills each page, whatever its pixel size.
fn png_to_pdf_printpdf(
    png: &[u8],
    width_pt: f64,
    height_pt: f64,
    copies: u32,
) -> Result<Vec<u8>, String> {
    use printpdf::{ImageCompression, ImageOptimizationOptions, PdfSaveOptions};
    let options = PdfSaveOptions {
        // By default printpdf shrinks pictures above 2 MB and may store them as JPEG.
        // Both blur barcodes and small print.
        image_optimization: Some(ImageOptimizationOptions {
            max_image_size: None,
            format: Some(ImageCompression::Flate),
            ..Default::default()
        }),
        ..Default::default()
    };
    let bytes = label_document(png, width_pt, height_pt, copies)?.save(&options, &mut Vec::new());
    if bytes.len() < 32 || !bytes.starts_with(b"%PDF") {
        return Err("printpdf produced empty PDF".into());
    }
    Ok(bytes)
}

fn label_document(
    png: &[u8],
    width_pt: f64,
    height_pt: f64,
    copies: u32,
) -> Result<printpdf::PdfDocument, String> {
    use printpdf::{Op, PdfDocument, PdfPage, RawImage, XObjectTransform};
    if !(18.0..=800.0).contains(&width_pt) || !(18.0..=8000.0).contains(&height_pt) {
        return Err("That label size is off.".into());
    }
    let count = copies.clamp(1, 20);
    let mut warnings = Vec::new();
    let image = RawImage::decode_from_bytes(png, &mut warnings)
        .map_err(|e| format!("PNG decode failed: {e}"))?;
    if image.width == 0 || image.height == 0 {
        return Err("That label image is empty.".into());
    }
    let scale_x = (width_pt / image.width as f64) as f32;
    let scale_y = (height_pt / image.height as f64) as f32;
    let mut doc = PdfDocument::new("Black Forest Labels");
    let image_id = doc.add_image(&image);
    let page_w = pt_to_mm(width_pt);
    let page_h = pt_to_mm(height_pt);
    let mut pages = Vec::with_capacity(count as usize);
    for _ in 0..count {
        pages.push(PdfPage::new(
            page_w,
            page_h,
            vec![Op::UseXobject {
                id: image_id.clone(),
                transform: XObjectTransform {
                    // At 72 dpi one pixel is one point; the scale makes it fit the label.
                    dpi: Some(72.0),
                    scale_x: Some(scale_x),
                    scale_y: Some(scale_y),
                    ..Default::default()
                },
            }],
        ));
    }
    doc.with_pages(pages);
    Ok(doc)
}

const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/// The editor draws at 300 dpi; the largest label is under 2 million pixels.
const MAX_LABEL_PIXELS: u64 = 20_000_000;

/// ImageMagick picks a decoder from the content unless told. Only PNG gets that far.
/// Reads the declared size too, before decoding: a tiny file can claim a huge image.
fn check_png(png: &[u8]) -> Result<(), &'static str> {
    if png.len() < 24 || png[..8] != PNG_SIGNATURE || &png[12..16] != b"IHDR" {
        return Err("That label is not a PNG image.");
    }
    let side = |at: usize| u64::from(u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]));
    let (width, height) = (side(16), side(20));
    if width == 0 || height == 0 || width * height > MAX_LABEL_PIXELS {
        return Err("That label image is too large.");
    }
    Ok(())
}

/// The image once per copy makes a page per copy, as printpdf does: Windows printing has
/// no copy count.
fn imagemagick_args(png_path: &Path, pdf_path: &Path, copies: u32) -> Vec<std::ffi::OsString> {
    let page = format!("png:{}", png_path.display()).into();
    let mut args = vec![page; copies.clamp(1, 20) as usize];
    args.push(pdf_path.into());
    args
}

fn png_to_pdf_imagemagick(png_path: &Path, pdf_path: &Path, copies: u32) -> Result<(), String> {
    for bin in IMAGEMAGICK {
        let mut cmd = Command::new(bin);
        cmd.args(imagemagick_args(png_path, pdf_path, copies));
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
    Err("ImageMagick (`magick`/`convert`) fallback failed".into())
}

fn png_to_pdf(
    png: &[u8],
    png_path: &Path,
    pdf_path: &Path,
    width_pt: f64,
    height_pt: f64,
    copies: u32,
) -> Result<&'static str, String> {
    match png_to_pdf_printpdf(png, width_pt, height_pt, copies) {
        Ok(bytes) => {
            std::fs::write(pdf_path, bytes).map_err(|e| e.to_string())?;
            Ok("printpdf")
        }
        Err(err) => {
            crate::crash_log::warn(format!("printpdf png→pdf failed ({err}); trying ImageMagick"));
            if !imagemagick_available() {
                return Err(
                    "Could not build the label PDF. Install ImageMagick on this desk (`pacman -S imagemagick` / `apt install imagemagick`), then try Print again.".into(),
                );
            }
            match png_to_pdf_imagemagick(png_path, pdf_path, copies) {
                Ok(()) => Ok("imagemagick"),
                Err(magick_err) => {
                    crate::crash_log::warn(format!("ImageMagick png→pdf failed: {magick_err}"));
                    Err(
                        "Could not build the label PDF. Install or repair ImageMagick on this desk, then try Print again.".into(),
                    )
                }
            }
        }
    }
}

fn print_pdf_error_body(err: String) -> Value {
    let missing = err.contains("Install ImageMagick") && !imagemagick_available();
    json!({
        "error": err,
        "code": if missing { "imagemagick_missing" } else { "png_pdf_failed" },
        "imageMagick": imagemagick_available(),
        "pngPrintEngine": "printpdf",
    })
}

/// Read a request body of at most `limit` bytes, or build the error reply.
async fn read_body(
    req: Request<Incoming>,
    limit: usize,
    origin: &str,
) -> Result<Bytes, Response<Full<Bytes>>> {
    match Limited::new(req.into_body(), limit).collect().await {
        Ok(body) => Ok(body.to_bytes()),
        Err(err) if err.downcast_ref::<LengthLimitError>().is_some() => Err(json_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            origin,
            json!({ "error": "That label is too large." }),
        )),
        Err(_) => Err(json_response(
            StatusCode::BAD_REQUEST,
            origin,
            json!({ "error": "body read failed" }),
        )),
    }
}

/// `send_pdf_silent` off the server threads: a printer can take a minute.
async fn send_pdf(pdf: &Path, page_key: &str) -> Result<String, String> {
    let (pdf, page_key) = (pdf.to_path_buf(), page_key.to_string());
    tokio::task::spawn_blocking(move || send_pdf_silent(&pdf, &page_key))
        .await
        .unwrap_or_else(|_| Err("The label could not be printed.".into()))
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

    // A website can point its own name at 127.0.0.1; only answer for loopback names.
    let host = req
        .headers()
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !crate::desk_bridge::is_loopback_host_header(host) {
        return Ok(json_response(
            StatusCode::FORBIDDEN,
            "",
            json!({
                "error": "host_not_allowed",
                "message": "Labels only answers on 127.0.0.1 or localhost."
            }),
        ));
    }
    if from_other_local_page(&origin, host) {
        return Ok(json_response(
            StatusCode::FORBIDDEN,
            "",
            json!({
                "error": "origin_not_allowed",
                "message": "This Labels service does not allow that web origin."
            }),
        ));
    }
    // Refresh the installed Desk list here, off the server threads, before the checks use it.
    let _ = crate::desk_bridge::desk_origins_for(&origin).await;
    let fetch_site = req
        .headers()
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if from_foreign_page(&origin, fetch_site, &method, &path, dry_run) {
        // No origin here: a refused page gets no Access-Control headers.
        return Ok(json_response(
            StatusCode::FORBIDDEN,
            "",
            json!({
                "error": "origin_not_allowed",
                "message": "This Labels service does not allow that web origin."
            }),
        ));
    }

    if method == Method::GET && path == "/api/prove" {
        let (status, answer) = match prove(&req) {
            Some(answer) => (StatusCode::OK, answer),
            None => (StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "no_proof" })),
        };
        return Ok(json_response(status, &origin, answer));
    }

    // Health stays JSON. `/` serves the Labels editor HTML (Electron parity) so Cap’n Print works.
    if path == "/health" {
        let magick = tokio::task::spawn_blocking(imagemagick_available)
            .await
            .unwrap_or(false);
        return Ok(json_response(
            StatusCode::OK,
            &origin,
            json!({
                "ok": true,
                "service": "blackforest-labels-rust",
                "engine": "rust-native",
                "livePrintEnabled": live_print_enabled(),
                "imageMagick": magick,
                "pngPrintEngine": "printpdf",
            }),
        ));
    }

    if method == Method::GET && (path == "/" || path == "/index.html") {
        return Ok(bytes_response(
            StatusCode::OK,
            &origin,
            "text/html; charset=utf-8",
            labels_index_html(),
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

    if !labels_write_origin_allowed(&origin, &method, &path, dry_run) {
        return Ok(json_response(
            StatusCode::FORBIDDEN,
            &origin,
            json!({
                "error": "origin_not_allowed",
                "message": "This Labels service does not allow that web origin."
            }),
        ));
    }
    if labels_route_needs_secret(&method, &path) && !request_has_labels_secret(&req) {
        return Ok(json_response(
            StatusCode::UNAUTHORIZED,
            &origin,
            json!({ "error": "unauthorized", "message": "Labels needs the local secret." }),
        ));
    }

    if method == Method::OPTIONS {
        return Ok(apply_cors(Response::builder(), &origin)
            .status(StatusCode::NO_CONTENT)
            .body(Full::new(Bytes::new()))
            .unwrap());
    }

    if method == Method::GET && path == "/api/printer" {
        return Ok(json_response(StatusCode::OK, &origin, printer_status().await));
    }

    // Desk extension (localhost Labels UI) — Electron desk-update.mjs parity.
    if method == Method::GET && path == "/api/desk-extension" {
        let app_root = crate::labels::resolve_app_root();
        return Ok(json_response(
            StatusCode::OK,
            &origin,
            crate::desk_ext::desk_extension_status(&app_root),
        ));
    }
    if method == Method::POST && path == "/api/update-desk-extension" {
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
        let bytes = match read_body(req, 2_000_000, &origin).await {
            Ok(bytes) => bytes,
            Err(reply) => return Ok(reply),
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
        let bytes = match read_body(req, 64_000, &origin).await {
            Ok(bytes) => bytes,
            Err(reply) => return Ok(reply),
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
        let result = send_pdf(&pdf_path, labels_ro::page_key()).await;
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
        let width_header = req
            .headers()
            .get("x-width-pt")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<f64>().ok());
        let height_header = req
            .headers()
            .get("x-height-pt")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<f64>().ok());
        let copies = req
            .headers()
            .get("x-copies")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .clamp(1, 20);
        let (width_pt, height_pt) = match (width_header, height_header) {
            (Some(w), Some(h)) if (18.0..=800.0).contains(&w) && (18.0..=8000.0).contains(&h) => {
                (w, h)
            }
            _ => match parse_page_dims_from_key(&page_key) {
                Some(dims) => dims,
                None => {
                    return Ok(json_response(
                        StatusCode::BAD_REQUEST,
                        &origin,
                        json!({ "error": "That label size is off." }),
                    ));
                }
            },
        };
        let png = match read_body(req, 8_000_000, &origin).await {
            Ok(png) => png,
            Err(reply) => return Ok(reply),
        };
        if png.len() < 32 {
            return Ok(json_response(
                StatusCode::BAD_REQUEST,
                &origin,
                json!({ "error": "Nothing to print." }),
            ));
        }
        if let Err(message) = check_png(&png) {
            return Ok(json_response(
                StatusCode::BAD_REQUEST,
                &origin,
                json!({ "error": message }),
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
        let engine = match png_to_pdf(&png, &png_path, &pdf_path, width_pt, height_pt, copies) {
            Ok(engine) => engine,
            Err(err) => {
                let _ = std::fs::remove_file(&png_path);
                return Ok(json_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &origin,
                    print_pdf_error_body(err),
                ));
            }
        };
        crate::hang_watchdog::mark(format!("api/print LIVE begin pngPdf={engine}"));
        let result = send_pdf(&pdf_path, &page_key).await;
        let _ = std::fs::remove_file(&png_path);
        let _ = std::fs::remove_file(&pdf_path);
        return match result {
            Ok(job) => {
                crate::hang_watchdog::mark(format!("api/print LIVE ok job={job} pngPdf={engine}"));
                Ok(json_response(
                    StatusCode::OK,
                    &origin,
                    json!({
                        "ok": true,
                        "job": job,
                        "engine": "rust-native",
                        "pngPdf": engine,
                        "pageKey": page_key
                    }),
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

fn spawn_labels_listener(listener: TcpListener, data_root: PathBuf) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let data_root = data_root.clone();
            let address = stream.local_addr().map(|a| a.to_string()).unwrap_or_default();
            let io = TokioIo::new(stream);
            tokio::spawn(async move {
                let service = service_fn(move |mut req: Request<Incoming>| {
                    req.extensions_mut().insert(LocalAddress(address.clone()));
                    handle(req, data_root.clone())
                });
                let _ = http1::Builder::new().serve_connection(io, service).await;
            });
        }
    })
}

#[cfg(test)]
pub async fn spawn_for_test() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    spawn_labels_listener(listener, std::env::temp_dir());
    port
}

pub async fn start_labels_http(port: u16) -> anyhow::Result<LabelsHttpHandle> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr).await?;
    let data_root = labels_data_dir();
    let _ = std::fs::create_dir_all(&data_root);

    let mut listeners = vec![spawn_labels_listener(listener, data_root.clone())];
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
                listeners.push(spawn_labels_listener(extra, data_root.clone()));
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
            listeners.push(spawn_labels_listener(listener6, data_root));
        }
    }

    Ok(LabelsHttpHandle {
        port,
        url: format!("http://127.0.0.1:{port}/"),
        listeners: Arc::new(listeners),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imagemagick_makes_a_page_for_each_copy() {
        let args = |copies| imagemagick_args(Path::new("a.png"), Path::new("a.pdf"), copies);
        assert_eq!(args(3), ["png:a.png", "png:a.png", "png:a.png", "a.pdf"]);
        assert_eq!(args(0), ["png:a.png", "a.pdf"]);
    }

    #[test]
    fn cors_shop_print_and_desk_print_ro() {
        assert!(cors_allowed(
            "https://shop.blackforestautomotive.com",
            &Method::POST,
            "/api/print",
            false
        ));
        assert!(cors_allowed(
            "chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk",
            &Method::POST,
            "/api/print-ro",
            false
        ));
        assert!(!cors_allowed(
            "chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef",
            &Method::POST,
            "/api/print-ro",
            false
        ));
        assert!(!cors_allowed(
            "moz-extension://11111111-2222-3333-4444-555555555555",
            &Method::POST,
            "/api/print-ro",
            false
        ));
        assert!(cors_allowed(
            "http://127.0.0.1:8080",
            &Method::POST,
            "/api/print",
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
        assert!(!labels_write_origin_allowed("", &Method::POST, "/api/print", false));
        assert!(!labels_write_origin_allowed("", &Method::PUT, "/api/labels", false));
        assert!(!labels_write_origin_allowed("", &Method::POST, "/api/print-ro", true));
        assert!(labels_write_origin_allowed(
            "https://shop.blackforestautomotive.com",
            &Method::POST,
            "/api/print",
            false
        ));
        assert!(labels_write_origin_allowed(
            "http://127.0.0.1:8080",
            &Method::POST,
            "/api/print",
            false
        ));
        for origin in ["", "https://shop.blackforestautomotive.com"] {
            assert!(!labels_write_origin_allowed(
                origin,
                &Method::POST,
                "/api/update-desk-extension",
                false
            ));
        }
        assert!(labels_write_origin_allowed(
            "http://127.0.0.1:8080",
            &Method::POST,
            "/api/update-desk-extension",
            false
        ));
        assert!(!is_loopback_origin("http://127.0.0.1.example:8080"));
        assert!(!labels_write_origin_allowed(
            "chrome-extension://abcdefghijklmnopqrstuvwxyzabcdef",
            &Method::POST,
            "/api/print-ro",
            false
        ));
    }

    #[test]
    fn only_the_labels_page_itself_counts_as_the_local_page() {
        for own in ["http://127.0.0.1:8080", "http://localhost:8080", "http://[::1]:8080"] {
            assert!(!from_other_local_page(own, "127.0.0.1:8080"), "{own}");
        }
        for other in ["http://localhost:3000", "http://127.0.0.1", "http://[::1]", "http://127.0.0.1:x"] {
            assert!(from_other_local_page(other, "127.0.0.1:8080"), "{other}");
        }
        assert!(!from_other_local_page("https://shop.blackforestautomotive.com", "127.0.0.1:8080"));
        assert!(!from_other_local_page("", "127.0.0.1:8080"));
    }

    #[test]
    fn other_websites_cannot_read_anything() {
        let foreign = |origin: &str, site: &str, path: &str| {
            from_foreign_page(origin, site, &Method::GET, path, false)
        };
        for path in ["/", "/app.js", "/health", "/api/printer", "/api/labels", "/api/qr"] {
            assert!(foreign("https://evil.example", "", path), "{path}");
            assert!(!foreign("http://127.0.0.1:8080", "same-origin", path), "{path}");
            assert!(!foreign("", "", path), "{path}");
        }
        assert!(foreign("", "cross-site", "/api/printer"));
        assert!(foreign("", "cross-site", "/health"));
        assert!(!foreign("", "cross-site", "/"));
        assert!(!foreign(
            "https://shop.blackforestautomotive.com",
            "cross-site",
            "/api/labels"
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
        let (media, _) = labels_detect::load_media();
        let sizes: Vec<_> = media.iter().map(|m| m.to_json()).collect();
        assert_eq!(sizes.len(), labels_detect::FALLBACK_MEDIA.len());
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
        assert!(body.get("ppd").is_some());
        assert!(body.get("usb").is_some());
        assert!(body.get("usbError").is_some());
        assert_eq!(body["capabilities"]["shopPrintCors"], true);
        assert_eq!(body["capabilities"]["pngPrintInProcess"], true);
        assert_eq!(body["capabilities"]["pngPrintNeedsImageMagick"], false);
        assert_eq!(body["pngPrintEngine"], "printpdf");
        assert!(body.get("imageMagick").is_some());
    }

    #[test]
    fn parse_dims_from_media_key() {
        assert_eq!(parse_page_dims_from_key("w79h252"), Some((79.0, 252.0)));
        assert_eq!(parse_page_dims_from_key("w79h252.1"), Some((79.0, 252.0)));
        assert!(parse_page_dims_from_key("Letter").is_none());
    }

    #[test]
    fn printpdf_png_round_trip_small() {
        // 1x1 PNG
        let png = [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xd7, 0x63, 0xf8, 0xff, 0xff, 0x3f, 0x00, 0x05, 0xfe, 0x02, 0xfe, 0xdc, 0xcc, 0x59,
            0xe7, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        assert!(check_png(&png).is_ok());
        let mut huge = png;
        huge[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
        assert_eq!(check_png(&huge), Err("That label image is too large."));
        assert!(check_png(b"<svg xmlns='http://www.w3.org/2000/svg'></svg>").is_err());
        let pdf = png_to_pdf_printpdf(&png, 79.0, 252.0, 1).expect("pdf");
        assert!(pdf.starts_with(b"%PDF"));
        assert!(pdf.len() > 64);
    }

    #[tokio::test]
    async fn a_stopped_server_frees_its_port() {
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = free.local_addr().unwrap().port();
        let server = LabelsHttpHandle {
            port,
            url: String::new(),
            listeners: Arc::new(vec![spawn_labels_listener(free, PathBuf::new())]),
        };
        assert!(TcpListener::bind(("127.0.0.1", port)).await.is_err());
        server.stop().await;
        assert!(TcpListener::bind(("127.0.0.1", port)).await.is_ok());
    }

    /// Editor labels have 300 dots per inch, inventory labels 2 dots per point.
    #[test]
    fn a_label_picture_fills_the_label() {
        for (width_px, height_px, width_pt, height_pt) in
            [(329, 1050, 79.0, 252.0), (204, 502, 102.0, 251.0)]
        {
            let picture = printpdf::RawImage {
                pixels: printpdf::RawImageData::U8(vec![0; width_px * height_px * 3]),
                width: width_px,
                height: height_px,
                data_format: printpdf::RawImageFormat::RGB8,
                tag: Vec::new(),
            };
            let (png, _) = picture
                .encode_to_bytes(&[printpdf::OutputImageFormat::Png])
                .unwrap();
            let plain = printpdf::PdfSaveOptions { optimize: false, ..Default::default() };
            let pdf = label_document(&png, width_pt, height_pt, 2)
                .unwrap()
                .save(&plain, &mut Vec::new());
            let text = String::from_utf8_lossy(&pdf);
            let cm = regex::Regex::new(r"([\d.]+) 0\.0 0\.0 ([\d.]+) 0\.0 0\.0 cm").unwrap();
            let placed: Vec<(f64, f64)> = cm
                .captures_iter(&text)
                .map(|c| (c[1].parse().unwrap(), c[2].parse().unwrap()))
                .collect();
            assert_eq!(placed.len(), 2, "one picture per copy");
            for (w, h) in placed {
                assert!((w - width_pt).abs() < 0.1 && (h - height_pt).abs() < 0.1, "{w} x {h}");
            }
        }
    }

    #[test]
    fn labels_data_dir_prefers_env_else_session_labels() {
        let _guard = crate::session::test_env_lock();
        let tmp = tempfile::tempdir().unwrap();
        let custom = tmp.path().join("custom-labels");
        std::env::set_var("LABELS_DATA_DIR", &custom);
        assert_eq!(labels_data_dir(), custom);
        std::env::remove_var("LABELS_DATA_DIR");
        std::env::set_var("BF_TOOLS_SESSION_DIR", tmp.path());
        assert_eq!(labels_data_dir(), tmp.path().join("labels"));
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[test]
    fn embedded_labels_ui_assets_present() {
        assert!(LABELS_INDEX_HTML.contains("<title>Labels</title>"));
        assert!(LABELS_APP_JS.contains("/api/printer"));
        assert!(LABELS_APP_JS.contains("x-page-size"));
        assert!(LABELS_APP_CSS.contains(".print"));
    }

    #[tokio::test]
    async fn labels_data_and_dry_run_print_need_the_local_secret() {
        let _guard = crate::session::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        let port = spawn_for_test().await;
        let secret = crate::desk_bridge::ensure_bridge_secret();
        let shop = "https://shop.blackforestautomotive.com";
        let desk = "chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk";
        let client = reqwest::Client::new();
        let get_labels = |secret: Option<&str>| {
            let mut req = client
                .get(format!("http://127.0.0.1:{port}/api/labels"))
                .header("Origin", shop);
            if let Some(secret) = secret {
                req = req.header("x-blackforest-bridge-secret", secret);
            }
            req.send()
        };
        assert_eq!(get_labels(None).await.unwrap().status(), 401);
        assert_eq!(get_labels(Some(&secret)).await.unwrap().status(), 200);

        let print_ro = |origin: &str, secret: Option<&str>| {
            let mut req = client
                .post(format!("http://127.0.0.1:{port}/api/print-ro?dryRun=1"))
                .header("Origin", origin)
                .header("Content-Type", "application/json")
                .body(r#"{"lastName":"Test","model":"911","dryRun":true}"#);
            if let Some(secret) = secret {
                req = req.header("x-blackforest-bridge-secret", secret);
            }
            req.send()
        };
        assert_eq!(print_ro(desk, None).await.unwrap().status(), 401);
        let dry = print_ro(desk, Some(&secret)).await.unwrap();
        assert_eq!(dry.status(), 200);
        let body: serde_json::Value = dry.json().await.unwrap();
        assert_eq!(body["ok"], true);
        assert_eq!(body["dryRun"], true);
        assert_eq!(body["printed"], false);
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }
}
