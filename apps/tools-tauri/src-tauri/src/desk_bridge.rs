//! Loopback Desk session bridge — API compatible with Electron `desk-session-bridge.js`.
//! Binds 127.0.0.1 (+ ::1). Never logs the Bearer token.

use crate::lock_latch::{self, accepts_publish};
use crate::session::{
    clear_session, peek_session, purge_expired_session, read_session, session_id, write_session,
    WidgetSession,
};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use crate::follow_pref::{self, FollowRuntime};
use parking_lot::{Mutex, RwLock};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

pub const DEFAULT_HOST: &str = "127.0.0.1";
/// Electron / cutover Desk port.
pub const ELECTRON_COMPAT_PORT: u16 = 8788;
/// Side-by-side demo port so Tauri can run next to Electron without clashing.
pub const SIDE_BY_SIDE_PORT: u16 = 8789;
/// Solo Tauri matches Electron (:8788).
pub const DEFAULT_PORT: u16 = ELECTRON_COMPAT_PORT;
pub const PATH_HEALTH: &str = "/health";
pub const PATH_SESSION: &str = "/v1/widget-session";
pub const PATH_LOCK: &str = "/v1/lock";
pub const PATH_FOLLOW: &str = "/v1/follow";

#[derive(Clone, Default)]
pub struct BridgeState {
    pub follow_enabled: Arc<RwLock<bool>>,
    /// Debounce / last RO+tab — Electron `createFollowState` memory.
    pub follow_runtime: Arc<Mutex<FollowRuntime>>,
    /// GUI opens shop job href (silent navigate). Headless tools-services leaves this None.
    pub on_follow_open: Arc<RwLock<Option<Arc<dyn Fn(String) + Send + Sync>>>>,
    pub on_lock: Arc<RwLock<Option<Arc<dyn Fn() + Send + Sync>>>>,
    pub on_published: Arc<RwLock<Option<Arc<dyn Fn(WidgetSession) + Send + Sync>>>>,
    pub on_session_miss: Arc<RwLock<Option<Arc<dyn Fn(bool) + Send + Sync>>>>,
}

/// Cap’n: “just like Electron.” Solo Tauri uses Electron ports `:8788` / Labels `:8080`
/// so Desk Check again / Print work without a second app.
/// Side-by-side (`:8789`/`:8081`) only while dual-running with Electron, or when forced.
///
/// Order:
/// 1. `BLACKFOREST_TAURI_CUTOVER=1` → cutover
/// 2. Explicit `BF_SIDE_BY_SIDE` on/off
/// 3. Prefer-Tauri marker / `BF_PREFER_TAURI=1` → cutover (Desk/shop hardcode `:8080`/`:8788`)
/// 4. Else auto: if `:8788` or `:8080` already has a listener → side-by-side, else cutover
pub fn side_by_side_enabled() -> bool {
    if env_truthy("BLACKFOREST_TAURI_CUTOVER") {
        return false;
    }
    if let Ok(raw) = std::env::var("BF_SIDE_BY_SIDE") {
        let t = raw.trim().to_ascii_lowercase();
        if t == "0" || t == "false" || t == "no" || t == "off" {
            return false;
        }
        if t == "1" || t == "true" || t == "yes" || t == "on" {
            return true;
        }
    }
    // Prefer-Tauri means Tools cutover — never sit forever on :8081/:8789 while
    // labels.service still owns Electron :8080 (Cap’n Desk Check / Print miss).
    if crate::prefer_tauri::is_prefer() {
        return false;
    }
    electron_ports_busy()
}

/// True when something (usually Electron Tools / labels.service) already owns Electron ports.
fn electron_ports_busy() -> bool {
    port_has_listener(ELECTRON_COMPAT_PORT) || port_has_listener(8080)
}

fn port_has_listener(port: u16) -> bool {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

fn env_truthy(key: &str) -> bool {
    std::env::var(key)
        .map(|v| {
            let t = v.trim().to_ascii_lowercase();
            t == "1" || t == "true" || t == "yes" || t == "on"
        })
        .unwrap_or(false)
}

pub fn bridge_port() -> u16 {
    let raw = std::env::var("BLACKFOREST_DESK_BRIDGE_PORT")
        .or_else(|_| std::env::var("BF_DESK_BRIDGE_PORT"))
        .ok();
    if let Some(port) = raw.and_then(|s| s.parse().ok()).filter(|n: &u16| *n > 0) {
        return port;
    }
    if side_by_side_enabled() {
        SIDE_BY_SIDE_PORT
    } else {
        ELECTRON_COMPAT_PORT
    }
}

pub fn bridge_host() -> String {
    let host = std::env::var("BLACKFOREST_DESK_BRIDGE_HOST")
        .unwrap_or_else(|_| DEFAULT_HOST.to_string())
        .trim()
        .to_string();
    if host != "127.0.0.1" && host != "localhost" && host != "::1" {
        return DEFAULT_HOST.to_string();
    }
    if host == "localhost" {
        DEFAULT_HOST.to_string()
    } else {
        host
    }
}

fn cors_headers(builder: hyper::http::response::Builder) -> hyper::http::response::Builder {
    builder
        .header("Access-Control-Allow-Origin", "*")
        .header(
            "Access-Control-Allow-Methods",
            "GET, POST, DELETE, OPTIONS",
        )
        .header(
            "Access-Control-Allow-Headers",
            "Accept, Content-Type",
        )
        .header("Access-Control-Allow-Private-Network", "true")
        .header("Cache-Control", "no-store")
}

fn json_response(status: StatusCode, body: Value) -> Response<Full<Bytes>> {
    let payload = body.to_string();
    cors_headers(Response::builder())
        .status(status)
        .header("Content-Type", "application/json; charset=utf-8")
        .body(Full::new(Bytes::from(payload)))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::from("{}"))))
}

fn session_payload(session: &WidgetSession) -> Value {
    json!({
        "ok": true,
        "token": session.token,
        "expiresAt": session.expires_at,
        "person": session.person,
        "role": session.role,
        "source": "blackforest-tools",
    })
}

fn miss_meta() -> (bool, String, String, String) {
    let stale = peek_session();
    let expired = stale
        .as_ref()
        .map(|s| s.is_expired(chrono::Utc::now()))
        .unwrap_or(false);
    let person = stale
        .as_ref()
        .map(|s| s.person.clone())
        .unwrap_or_default();
    let hint = if expired {
        "bridge_up_session_expired"
    } else {
        "bridge_up_no_session"
    };
    let message = if expired {
        "Tools session expired — unlock Tools again (or Use shop session / desk PIN in Desk)."
    } else {
        "Tools is running, but has no shared Bearer yet. Re-unlock Tools with your desk PIN, or unlock the shop site in this Firefox profile."
    };
    (expired, person, hint.to_string(), message.to_string())
}

fn parse_publish_body_fixed(text: &str) -> Option<WidgetSession> {
    let data: Value = serde_json::from_str(if text.is_empty() { "{}" } else { text }).ok()?;
    let obj = data.as_object()?;
    let token = obj
        .get("token")
        .or_else(|| obj.get("widgetToken"))
        .or_else(|| obj.get("accessToken"))
        .or_else(|| obj.get("bearer"))
        .and_then(|v| v.as_str())?;
    let expires_at = obj
        .get("expiresAt")
        .or_else(|| obj.get("widgetExpiresAt"))
        .and_then(|v| v.as_str())?;
    Some(WidgetSession {
        token: token.to_string(),
        expires_at: expires_at.to_string(),
        person: obj
            .get("person")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase(),
        role: obj
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        login_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    })
}

async fn read_body(req: Request<Incoming>) -> Result<String, String> {
    let collected = req
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    if collected.len() > 32_768 {
        return Err("body_too_large".into());
    }
    Ok(String::from_utf8_lossy(&collected).into_owned())
}

fn apply_lock(state: &BridgeState, source: &str) -> Value {
    let existing = read_session();
    let had = existing.as_ref().map(|s| !s.token.is_empty()).unwrap_or(false);
    let revoked = existing.as_ref().map(session_id).unwrap_or_default();
    lock_latch::set_latch(source, &revoked);
    if let Some(cb) = state.on_lock.read().as_ref() {
        cb();
    } else {
        let _ = clear_session();
    }
    json!({
        "ok": true,
        "locked": true,
        "hadSession": had,
        "source": source,
    })
}

async fn handle(
    state: Arc<BridgeState>,
    req: Request<Incoming>,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let method = req.method().clone();
    let path = req.uri().path().to_string();

    if method == Method::OPTIONS {
        return Ok(json_response(StatusCode::NO_CONTENT, json!({})));
    }

    if path == PATH_HEALTH || path == "/" {
        if method != Method::GET {
            return Ok(json_response(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({"ok": false, "error": "method_not_allowed"}),
            ));
        }
        let session = read_session();
        if session.is_none() {
            let (expired, _, _, _) = miss_meta();
            if expired {
                if let Some(cb) = state.on_session_miss.read().as_ref() {
                    cb(true);
                }
            }
        }
        let session = read_session();
        let (has_session, session_expired, person, hint, sid) = if let Some(ref s) = session {
            (
                true,
                false,
                s.person.clone(),
                "session_ready".to_string(),
                session_id(s),
            )
        } else {
            let (expired, p, h, _) = miss_meta();
            (false, expired, p, h, String::new())
        };
        let mut body = json!({
            "ok": true,
            "service": "blackforest-tools-desk-bridge",
            "hasSession": has_session,
            "sessionExpired": session_expired,
            "person": person,
            "hint": hint,
            "sessionId": sid,
        });
        if let Value::Object(ref mut map) = body {
            if let Value::Object(lock) = lock_latch::lock_info() {
                for (k, v) in lock {
                    map.insert(k, v);
                }
            }
        }
        return Ok(json_response(StatusCode::OK, body));
    }

    if path == PATH_LOCK {
        if method != Method::POST && method != Method::DELETE {
            return Ok(json_response(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({"ok": false, "error": "method_not_allowed"}),
            ));
        }
        return Ok(json_response(StatusCode::OK, apply_lock(&state, "v1-lock")));
    }

    if path == PATH_FOLLOW {
        if method != Method::POST {
            return Ok(json_response(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({"ok": false, "error": "method_not_allowed"}),
            ));
        }
        let text = match read_body(req).await {
            Ok(t) => t,
            Err(e) if e == "body_too_large" => {
                return Ok(json_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    json!({"ok": false, "error": "body_too_large", "followed": false}),
                ));
            }
            Err(_) => {
                return Ok(json_response(
                    StatusCode::OK,
                    json!({"ok": true, "followed": false, "reason": "follow_error"}),
                ));
            }
        };
        let enabled = *state.follow_enabled.read();
        let result = follow_pref::handle_follow_post(&text, enabled, &state.follow_runtime);
        if result.get("followed").and_then(|v| v.as_bool()) == Some(true) {
            if let Some(href) = result.get("href").and_then(|v| v.as_str()) {
                if let Some(open) = state.on_follow_open.read().as_ref() {
                    open(href.to_string());
                }
            }
        }
        let status = if result.get("error").and_then(|e| e.as_str()) == Some("missing_ro")
            || result.get("error").and_then(|e| e.as_str()) == Some("bad_json")
            || result.get("error").and_then(|e| e.as_str()) == Some("bad_request")
        {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::OK
        };
        return Ok(json_response(status, result));
    }

    if path == PATH_SESSION {
        match method {
            Method::GET => {
                if let Some(session) = read_session() {
                    return Ok(json_response(StatusCode::OK, session_payload(&session)));
                }
                let (expired, _, hint, message) = miss_meta();
                if let Some(cb) = state.on_session_miss.read().as_ref() {
                    cb(expired);
                }
                if let Some(session) = read_session() {
                    return Ok(json_response(StatusCode::OK, session_payload(&session)));
                }
                if expired {
                    let _ = purge_expired_session();
                }
                return Ok(json_response(
                    StatusCode::NOT_FOUND,
                    json!({
                        "ok": false,
                        "error": "no_session",
                        "hint": hint,
                        "sessionExpired": expired,
                        "message": message,
                    }),
                ));
            }
            Method::POST => {
                let text = match read_body(req).await {
                    Ok(t) => t,
                    Err(_) => {
                        return Ok(json_response(
                            StatusCode::BAD_REQUEST,
                            json!({"ok": false, "error": "bad_request"}),
                        ));
                    }
                };
                let Some(next) = parse_publish_body_fixed(&text) else {
                    return Ok(json_response(
                        StatusCode::BAD_REQUEST,
                        json!({
                            "ok": false,
                            "error": "bad_request",
                            "message": "Body needs token + expiresAt (or widgetToken + widgetExpiresAt).",
                        }),
                    ));
                };
                if !accepts_publish(&next) {
                    return Ok(json_response(
                        StatusCode::CONFLICT,
                        json!({
                            "ok": false,
                            "error": "locked",
                            "message": "Tools is locked. Unlock with the PIN first.",
                        }),
                    ));
                }
                match write_session(&next) {
                    Ok(_) => {
                        lock_latch::clear_latch();
                        if let Some(cb) = state.on_published.read().as_ref() {
                            cb(next.clone());
                        }
                        Ok(json_response(
                            StatusCode::OK,
                            json!({
                                "ok": true,
                                "person": next.person,
                                "role": next.role,
                                "expiresAt": next.expires_at,
                            }),
                        ))
                    }
                    Err(_) => Ok(json_response(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({"ok": false, "error": "write_failed"}),
                    )),
                }
            }
            Method::DELETE => Ok(json_response(
                StatusCode::OK,
                apply_lock(&state, "delete-session"),
            )),
            _ => Ok(json_response(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({"ok": false, "error": "method_not_allowed"}),
            )),
        }
    } else {
        Ok(json_response(
            StatusCode::NOT_FOUND,
            json!({"ok": false, "error": "not_found"}),
        ))
    }
}

pub struct BridgeHandle {
    pub host: String,
    pub port: u16,
    pub state: Arc<BridgeState>,
    shutdown: Option<oneshot::Sender<()>>,
}

impl BridgeHandle {
    pub async fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

async fn serve_listener(
    listener: TcpListener,
    state: Arc<BridgeState>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    break;
                }
            }
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue };
                let io = TokioIo::new(stream);
                let state = state.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |req| handle(state.clone(), req));
                    let _ = http1::Builder::new().serve_connection(io, service).await;
                });
            }
        }
    }
}

/// Start the Desk bridge on IPv4 and best-effort IPv6 (::1).
pub async fn start_desk_session_bridge(state: Arc<BridgeState>) -> anyhow::Result<BridgeHandle> {
    let host = bridge_host();
    let port = bridge_port();
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = TcpListener::bind(addr).await?;
    let bound = listener.local_addr()?;
    let (tx, rx) = tokio::sync::watch::channel(false);

    let state_v4 = state.clone();
    let shutdown_v4 = rx.clone();
    tokio::spawn(async move {
        serve_listener(listener, state_v4, shutdown_v4).await;
    });

    if host == "127.0.0.1" {
        let v6_addr: SocketAddr = format!("[::1]:{}", bound.port()).parse()?;
        if let Ok(v6) = TcpListener::bind(v6_addr).await {
            let state_v6 = state.clone();
            let shutdown_v6 = rx.clone();
            tokio::spawn(async move {
                serve_listener(v6, state_v6, shutdown_v6).await;
            });
        }
    }

    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let _ = stop_rx.await;
        let _ = tx.send(true);
    });

    eprintln!(
        "Desk session bridge on http://{}:{}/v1/widget-session",
        host,
        bound.port()
    );

    Ok(BridgeHandle {
        host,
        port: bound.port(),
        state,
        shutdown: Some(stop_tx),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{ensure_session_dir, test_env_lock, write_session};

    /// Serialize bridge HTTP tests — they share on-disk session/latch via env override.
    fn test_lock() -> parking_lot::MutexGuard<'static, ()> {
        test_env_lock()
    }

    async fn boot_test_bridge() -> BridgeHandle {
        let dir = tempfile::tempdir().expect("temp session dir");
        // Keep the TempDir alive for the process by leaking; tests are short-lived.
        let path = dir.path().to_path_buf();
        std::mem::forget(dir);
        std::env::set_var("BF_TOOLS_SESSION_DIR", &path);
        let _ = ensure_session_dir();
        let _ = clear_session();
        lock_latch::clear_latch();
        let state = Arc::new(BridgeState::default());
        // Bind ephemeral (port 0).
        start_on_port(state, 0).await.expect("bind")
    }

    async fn start_on_port(state: Arc<BridgeState>, port: u16) -> anyhow::Result<BridgeHandle> {
        let addr: SocketAddr = format!("127.0.0.1:{port}").parse()?;
        let listener = TcpListener::bind(addr).await?;
        let bound = listener.local_addr()?;
        let (tx, rx) = tokio::sync::watch::channel(false);
        let state_clone = state.clone();
        tokio::spawn(async move {
            serve_listener(listener, state_clone, rx).await;
        });
        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = stop_rx.await;
            let _ = tx.send(true);
        });
        Ok(BridgeHandle {
            host: "127.0.0.1".into(),
            port: bound.port(),
            state,
            shutdown: Some(stop_tx),
        })
    }

    #[tokio::test]
    async fn health_and_session_round_trip() {
        let _guard = test_lock();
        let bridge = boot_test_bridge().await;
        let base = format!("http://127.0.0.1:{}", bridge.port);

        let health: Value = reqwest::get(format!("{base}/health"))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["ok"], true);
        assert_eq!(health["service"], "blackforest-tools-desk-bridge");
        assert_eq!(
            reqwest::Client::new()
                .request(reqwest::Method::OPTIONS, format!("{base}/v1/widget-session"))
                .header("Access-Control-Request-Private-Network", "true")
                .send()
                .await
                .unwrap()
                .headers()
                .get("access-control-allow-private-network")
                .unwrap()
                .to_str()
                .unwrap(),
            "true"
        );

        let miss = reqwest::get(format!("{base}/v1/widget-session"))
            .await
            .unwrap();
        assert_eq!(miss.status(), 404);

        let session = WidgetSession {
            token: "desk-tok".into(),
            expires_at: "2099-01-01T00:00:00.000Z".into(),
            person: "logan".into(),
            role: "desk".into(),
            login_at: "2099-01-01T00:00:00.000Z".into(),
        };
        write_session(&session).unwrap();

        let got: Value = reqwest::get(format!("{base}/v1/widget-session"))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(got["token"], "desk-tok");
        assert_eq!(got["source"], "blackforest-tools");

        let _ = clear_session();
        bridge.stop().await;
    }

    #[tokio::test]
    async fn publish_and_lock() {
        let _guard = test_lock();
        let bridge = boot_test_bridge().await;
        let base = format!("http://127.0.0.1:{}", bridge.port);
        let client = reqwest::Client::new();

        let res = client
            .post(format!("{base}/v1/widget-session"))
            .json(&json!({
                "token": "pub-tok",
                "expiresAt": "2099-06-01T00:00:00.000Z",
                "person": "logan",
                "role": "desk"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);

        let lock = client
            .post(format!("{base}/v1/lock"))
            .send()
            .await
            .unwrap();
        assert_eq!(lock.status(), 200);
        let body: Value = lock.json().await.unwrap();
        assert_eq!(body["locked"], true);

        let _ = clear_session();
        lock_latch::clear_latch();
        bridge.stop().await;
    }

    #[tokio::test]
    async fn follow_debounce_and_nav_events() {
        let _guard = test_lock();
        let bridge = boot_test_bridge().await;
        let base = format!("http://127.0.0.1:{}", bridge.port);
        let client = reqwest::Client::new();
        *bridge.state.follow_enabled.write() = true;

        let off = client
            .post(format!("{base}/v1/follow"))
            .json(&json!({"ro": "RO-1", "event": "open"}))
            .send()
            .await
            .unwrap();
        // enabled true above — first open should follow
        let body: Value = off.json().await.unwrap();
        assert_eq!(body["followed"], true);
        assert_eq!(body["reason"], "open_job");
        assert!(body["href"].as_str().unwrap().contains("RO-1"));

        let again = client
            .post(format!("{base}/v1/follow"))
            .json(&json!({"ro": "RO-1", "event": "open"}))
            .send()
            .await
            .unwrap();
        let body2: Value = again.json().await.unwrap();
        assert_eq!(body2["followed"], false);
        assert_eq!(body2["reason"], "debounced");

        let ignored = client
            .post(format!("{base}/v1/follow"))
            .json(&json!({"ro": "RO-9", "event": "estimate"}))
            .send()
            .await
            .unwrap();
        let body3: Value = ignored.json().await.unwrap();
        assert_eq!(body3["followed"], false);
        assert_eq!(body3["reason"], "event_ignored");

        *bridge.state.follow_enabled.write() = false;
        let disabled = client
            .post(format!("{base}/v1/follow"))
            .json(&json!({"ro": "RO-2", "event": "open"}))
            .send()
            .await
            .unwrap();
        let body4: Value = disabled.json().await.unwrap();
        assert_eq!(body4["followed"], false);
        assert_eq!(body4["reason"], "follow_off");

        bridge.stop().await;
    }

    #[test]
    fn bridge_host_refuses_non_loopback() {
        std::env::set_var("BLACKFOREST_DESK_BRIDGE_HOST", "0.0.0.0");
        assert_eq!(bridge_host(), "127.0.0.1");
        std::env::remove_var("BLACKFOREST_DESK_BRIDGE_HOST");
    }

    #[test]
    fn side_by_side_forced_uses_8789_cutover_uses_8788() {
        let _guard = crate::session::test_env_lock();
        std::env::remove_var("BLACKFOREST_DESK_BRIDGE_PORT");
        std::env::remove_var("BF_DESK_BRIDGE_PORT");
        std::env::remove_var("BLACKFOREST_TAURI_CUTOVER");
        std::env::remove_var("BF_PREFER_TAURI");
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        crate::prefer_tauri::clear();

        std::env::set_var("BF_SIDE_BY_SIDE", "1");
        assert_eq!(bridge_port(), SIDE_BY_SIDE_PORT);
        std::env::set_var("BLACKFOREST_TAURI_CUTOVER", "1");
        assert_eq!(bridge_port(), ELECTRON_COMPAT_PORT);
        std::env::remove_var("BLACKFOREST_TAURI_CUTOVER");
        std::env::set_var("BF_SIDE_BY_SIDE", "0");
        assert_eq!(bridge_port(), ELECTRON_COMPAT_PORT);
        std::env::remove_var("BF_SIDE_BY_SIDE");
        std::env::set_var("BF_DESK_BRIDGE_PORT", "8799");
        assert_eq!(bridge_port(), 8799);
        std::env::remove_var("BF_DESK_BRIDGE_PORT");
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[test]
    fn prefer_tauri_forces_cutover_ports() {
        let _guard = crate::session::test_env_lock();
        std::env::remove_var("BLACKFOREST_DESK_BRIDGE_PORT");
        std::env::remove_var("BF_DESK_BRIDGE_PORT");
        std::env::remove_var("BLACKFOREST_TAURI_CUTOVER");
        std::env::remove_var("BF_SIDE_BY_SIDE");
        std::env::remove_var("BF_PREFER_TAURI");
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        crate::prefer_tauri::clear();
        assert!(crate::prefer_tauri::set_prefer(true));
        assert!(!side_by_side_enabled());
        assert_eq!(bridge_port(), ELECTRON_COMPAT_PORT);
        crate::prefer_tauri::clear();
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }
}
