//! Shop widget session HTTP: from-gate, exchange, refresh, revoke, handoff.
//! Tokens are never logged.

use crate::lock_latch::{self, LockMark};
use crate::session::{clear_session, read_session, session_id, WidgetSession, SHOP_BASE};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ShopApiError {
    #[error("{0}")]
    Message(&'static str),
    #[error("HTTP {0}: {1}")]
    Http(u16, String),
    #[error(transparent)]
    Network(#[from] reqwest::Error),
}

fn client() -> Result<reqwest::Client, ShopApiError> {
    Ok(reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()?)
}

/// `before` is the lock state from when the caller read the cookie.
pub async fn mint_from_gate(
    gate_cookie: &str,
    before: &LockMark,
) -> Result<WidgetSession, ShopApiError> {
    if gate_cookie.is_empty() || gate_cookie.contains(['\r', '\n', ';']) {
        return Err(ShopApiError::Message("invalid gate cookie"));
    }
    if lock_latch::read_latch().is_some() || lock_latch::locked_since(before) {
        return Err(ShopApiError::Message("desk is locked"));
    }
    let client = client()?;
    let res = client
        .post(format!("{SHOP_BASE}/api/widget/session/from-gate"))
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("Cookie", format!("bf_shop_gate={gate_cookie}"))
        .body("{}")
        .send()
        .await?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if status == 401 || status == 403 {
        return Err(ShopApiError::Http(status, "shop gate rejected".into()));
    }
    if status == 429 {
        return Err(ShopApiError::Http(status, "from-gate rate limited".into()));
    }
    if status != 200 {
        return Err(ShopApiError::Http(status, format!("from-gate failed")));
    }
    let token = body
        .get("token")
        .or_else(|| body.get("accessToken"))
        .or_else(|| body.get("bearer"))
        .or_else(|| body.get("widgetToken"))
        .and_then(|v| v.as_str())
        .ok_or(ShopApiError::Message("from-gate returned no token"))?;
    let expires_at = body
        .get("expiresAt")
        .or_else(|| body.get("widgetExpiresAt"))
        .and_then(|v| v.as_str())
        .ok_or(ShopApiError::Message("from-gate returned no expiresAt"))?;
    let next = WidgetSession {
        token: token.to_string(),
        expires_at: expires_at.to_string(),
        person: body
            .get("person")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase(),
        role: body
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        login_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    adopt(next, before)
}

/// Lock may have been pressed while the shop was answering: then the new session ends.
fn adopt(next: WidgetSession, before: &LockMark) -> Result<WidgetSession, ShopApiError> {
    match lock_latch::adopt_session(&next, before) {
        Ok(true) => Ok(next),
        Ok(false) => {
            revoke_in_background(next.token);
            Err(ShopApiError::Message("desk is locked"))
        }
        Err(_) => Err(ShopApiError::Message("write session failed")),
    }
}

#[derive(Debug, Clone)]
pub struct ExchangeResult {
    pub person: String,
    pub role: String,
    pub expires_at: String,
    pub gate_token: String,
}

pub async fn exchange_widget_session(token: &str) -> Result<ExchangeResult, ShopApiError> {
    if token.is_empty() {
        return Err(ShopApiError::Message("no widget token"));
    }
    let client = client()?;
    let res = client
        .post(format!("{SHOP_BASE}/api/widget/session/exchange"))
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .await?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if status == 401 || status == 403 {
        return Err(ShopApiError::Http(status, "widget token rejected".into()));
    }
    if status == 429 {
        return Err(ShopApiError::Http(status, "exchange rate limited".into()));
    }
    if status != 200 || body.get("ok") != Some(&Value::Bool(true)) {
        return Err(ShopApiError::Http(status, "exchange failed".into()));
    }
    let gate_token = body
        .get("gateToken")
        .or_else(|| body.get("gate"))
        .or_else(|| body.get("cookieValue"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(ExchangeResult {
        person: body
            .get("person")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        role: body
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        expires_at: body
            .get("expiresAt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        gate_token,
    })
}

/// The one lock step for the menu, tray, shortcut, shop page and Desk bridge:
/// set the latch, drop the local session, then revoke it at the shop in the
/// background. Returns true when somebody was signed in.
pub fn lock_local_session(source: &str) -> bool {
    let _step = lock_latch::exclusive();
    let existing = read_session().filter(|s| !s.token.is_empty());
    lock_latch::set_latch(source, &existing.as_ref().map(session_id).unwrap_or_default());
    if let Err(err) = clear_session() {
        // The latch still stops the bridge from handing this session out.
        crate::crash_log::warn(format!("lock: could not delete the session file: {err}"));
    }
    let Some(session) = existing else {
        return false;
    };
    revoke_in_background(session.token);
    true
}

/// Another program took the session file away: that is its Lock. The lock is kept over
/// a restart, and a leftover copy of `last` cannot end it.
/// Returns false when the file is back.
pub fn lock_after_vanish(last: &WidgetSession) -> bool {
    let _step = lock_latch::exclusive();
    if read_session().is_some() {
        return false;
    }
    lock_latch::set_latch("session-file-cleared", &session_id(last));
    crate::session::track(None);
    true
}

/// The shop no longer knows this session. Drop it, so that the page's sign-in can make
/// a new one; this is no lock.
pub fn drop_dead_session(token: &str) -> bool {
    let _step = lock_latch::exclusive();
    read_session().is_some_and(|s| s.token == token) && clear_session().is_ok()
}

/// End a session at the shop; nothing on this desk waits for the answer.
pub fn revoke_in_background(token: String) {
    // Unit tests lock with made-up tokens; keep those off the network.
    if !cfg!(test) {
        tauri::async_runtime::spawn(async move {
            if let Err(err) = revoke_widget_session(&token).await {
                crate::crash_log::warn(format!("the shop did not end a session: {err}"));
            }
        });
    }
}

const REVOKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);
/// Waits before another try, so a short network drop does not leave the session usable.
const REVOKE_RETRY_SECS: [u64; 3] = [2, 10, 30];

/// End a session at the shop. The local session file is the caller's business and is
/// already gone by now. 401 means the shop had already ended it.
pub async fn revoke_widget_session(token: &str) -> Result<(), ShopApiError> {
    if token.is_empty() {
        return Ok(());
    }
    let mut waits = REVOKE_RETRY_SECS.iter();
    loop {
        let err = match send_revoke(token).await {
            Ok(200 | 401) => return Ok(()),
            Ok(status) => ShopApiError::Http(status, "session revoke failed".into()),
            Err(err) => err,
        };
        let Some(secs) = waits.next() else {
            return Err(err);
        };
        tokio::time::sleep(std::time::Duration::from_secs(*secs)).await;
    }
}

async fn send_revoke(token: &str) -> Result<u16, ShopApiError> {
    let res = client()?
        .post(format!("{SHOP_BASE}/api/widget/logout"))
        .timeout(REVOKE_TIMEOUT)
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await?;
    Ok(res.status().as_u16())
}

pub async fn request_firefox_handoff(token: &str) -> Result<String, ShopApiError> {
    if token.is_empty() {
        return Err(ShopApiError::Message("no widget token"));
    }
    let client = client()?;
    let res = client
        .post(format!("{SHOP_BASE}/api/widget/session/handoff"))
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .await?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if status != 200 {
        return Err(ShopApiError::Http(status, "handoff failed".into()));
    }
    let url = body
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or(ShopApiError::Message("handoff url missing"))?;
    if !url.starts_with(&format!("{SHOP_BASE}/")) {
        return Err(ShopApiError::Message("handoff url not on shop host"));
    }
    Ok(url.to_string())
}

/// Rotate a live Bearer before it expires (`POST /api/widget/session/refresh`).
/// Keeps original `login_at`. Does not write the session file — caller decides.
pub async fn refresh_widget_session(current: &WidgetSession) -> Result<WidgetSession, ShopApiError> {
    if current.token.is_empty() {
        return Err(ShopApiError::Message("no widget token"));
    }
    let client = client()?;
    let res = client
        .post(format!("{SHOP_BASE}/api/widget/session/refresh"))
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {}", current.token))
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .await?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if status == 401 || status == 403 {
        return Err(ShopApiError::Http(status, "widget token rejected".into()));
    }
    if status == 429 {
        return Err(ShopApiError::Http(status, "refresh rate limited".into()));
    }
    if status != 200 {
        return Err(ShopApiError::Http(status, "refresh failed".into()));
    }
    let token = body
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or(ShopApiError::Message("refresh returned no token"))?;
    let expires_at = body
        .get("expiresAt")
        .and_then(|v| v.as_str())
        .ok_or(ShopApiError::Message("refresh returned no expiresAt"))?;
    Ok(WidgetSession {
        token: token.to_string(),
        expires_at: expires_at.to_string(),
        person: body
            .get("person")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| current.person.clone()),
        role: body
            .get("role")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| current.role.clone()),
        login_at: if current.login_at.is_empty() {
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        } else {
            current.login_at.clone()
        },
    })
}

/// `before` is the lock state from when the PIN was entered.
pub async fn mint_widget_session(
    person: &str,
    pin: &str,
    before: &LockMark,
) -> Result<WidgetSession, ShopApiError> {
    let client = client()?;
    let res = client
        .post(format!("{SHOP_BASE}/api/widget/session"))
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({ "person": person, "pin": pin }))
        .send()
        .await?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if status != 200 {
        return Err(ShopApiError::Http(status, "widget_session_failed".into()));
    }
    let token = body
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or(ShopApiError::Message("no token"))?;
    let expires_at = body
        .get("expiresAt")
        .and_then(|v| v.as_str())
        .ok_or(ShopApiError::Message("no expiresAt"))?;
    let next = WidgetSession {
        token: token.to_string(),
        expires_at: expires_at.to_string(),
        person: body
            .get("person")
            .and_then(|v| v.as_str())
            .unwrap_or(person)
            .to_string(),
        role: body
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        login_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    adopt(next, before)
}
