//! Shop widget session HTTP: from-gate, exchange, refresh, revoke, handoff.
//! Tokens are never logged.

use crate::session::{
    clear_session, write_session, WidgetSession, SHOP_BASE,
};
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

pub async fn mint_from_gate(gate_cookie: &str) -> Result<WidgetSession, ShopApiError> {
    if gate_cookie.is_empty() || gate_cookie.contains(['\r', '\n', ';']) {
        return Err(ShopApiError::Message("invalid gate cookie"));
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
    write_session(&next).map_err(|_| ShopApiError::Message("write session failed"))?;
    Ok(next)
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

pub async fn revoke_widget_session(token: &str) {
    if !token.is_empty() {
        if let Ok(client) = client() {
            let _ = client
                .post(format!("{SHOP_BASE}/api/widget/logout"))
                .header("Accept", "application/json")
                .header("Authorization", format!("Bearer {token}"))
                .send()
                .await;
        }
    }
    let _ = clear_session();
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

pub async fn mint_widget_session(person: &str, pin: &str) -> Result<WidgetSession, ShopApiError> {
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
    write_session(&next).map_err(|_| ShopApiError::Message("write session failed"))?;
    Ok(next)
}
