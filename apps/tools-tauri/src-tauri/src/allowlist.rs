//! Pages that may call native print/file/session IPC from the live shop WebView.
//! Desk browser extensions talk to loopback HTTP (:8788 / Labels) — not these invokes.
//! Navigation classify matches Electron `policy.js`.

use crate::session::SHOP_BASE;
use url::Url;

const EXTRA_ENV: &str = "BF_NATIVE_ORIGIN_ALLOWLIST";
const SHOP_HOST: &str = "shop.blackforestautomotive.com";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlKind {
    Shop,
    Auth,
    External,
    Ignore,
}

/// Origins allowed to invoke sensitive Tauri commands (lock/unlock/print/file).
pub fn allowed_origins() -> Vec<String> {
    let mut out = vec![
        SHOP_BASE.to_string(),
        "https://shop.blackforestautomotive.com".to_string(),
        "http://127.0.0.1".to_string(),
        "http://localhost".to_string(),
        "tauri://localhost".to_string(),
        "http://tauri.localhost".to_string(),
        "https://tauri.localhost".to_string(),
    ];
    if let Ok(extra) = std::env::var(EXTRA_ENV) {
        for part in extra.split(',') {
            let t = part.trim();
            if !t.is_empty() {
                out.push(t.trim_end_matches('/').to_string());
            }
        }
    }
    out
}

pub fn origin_from_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let scheme = url.scheme();
    if scheme == "tauri" || scheme == "asset" {
        return Some("tauri://localhost".to_string());
    }
    let host = url.host_str()?;
    let origin = match url.port() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    };
    Some(origin)
}

pub fn shop_origin_allowed(page_url: &str) -> bool {
    let Some(origin) = origin_from_url(page_url) else {
        return false;
    };
    let allow = allowed_origins();
    allow.iter().any(|a| {
        // The same host, with or without a port. Not a plain prefix: that would also
        // match a longer host name such as shop.example.com.evil.example.
        match origin.strip_prefix(a.trim_end_matches('/')) {
            Some(rest) => rest.is_empty() || rest.starts_with(':'),
            None => false,
        }
    })
}

/// Only the exact Google sign-in hosts. Other Google domains also serve files that
/// anybody can upload, so they open in the normal browser.
fn is_auth_host(host: &str) -> bool {
    matches!(host, "accounts.google.com" | "accounts.youtube.com")
}

/// Electron `classifyUrl` — shop stays in WebView; auth allowed; external opens OS.
pub fn classify_url(raw: &str) -> (UrlKind, Option<String>) {
    if raw.is_empty() || raw == "about:blank" {
        return (UrlKind::Ignore, None);
    }
    if raw.starts_with("about:") || raw.starts_with("data:text/html") {
        return (UrlKind::Ignore, None);
    }
    if raw.contains("offline.html")
        && (raw.starts_with("file:")
            || raw.starts_with("tauri:")
            || raw.starts_with("asset:")
            || raw.starts_with("http://tauri.localhost")
            || raw.starts_with("https://tauri.localhost"))
    {
        return (UrlKind::Shop, Some(raw.to_string()));
    }
    let Ok(mut url) = Url::parse(raw) else {
        return (UrlKind::Ignore, None);
    };
    let scheme = url.scheme();
    if scheme == "mailto" || scheme == "tel" {
        return (UrlKind::External, Some(url.to_string()));
    }
    if scheme != "http" && scheme != "https" {
        return (UrlKind::Ignore, None);
    }
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    if host == SHOP_HOST {
        if scheme == "http" {
            let _ = url.set_scheme("https");
        }
        return (UrlKind::Shop, Some(url.to_string()));
    }
    if is_auth_host(&host) {
        return (UrlKind::Auth, Some(url.to_string()));
    }
    (UrlKind::External, Some(url.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_shop_and_rejects_random() {
        assert!(shop_origin_allowed(
            "https://shop.blackforestautomotive.com/unlock"
        ));
        assert!(!shop_origin_allowed("https://evil.example/phish"));
        assert!(!shop_origin_allowed(
            "https://shop.blackforestautomotive.com.evil.example/"
        ));
        assert!(!shop_origin_allowed("https://accounts.google.com/"));
        assert!(shop_origin_allowed("http://127.0.0.1:3000/"));
        assert!(classify_url("https://evil.example/phish").0 == UrlKind::External);
    }

    #[test]
    fn classify_matrix() {
        assert_eq!(
            classify_url("https://shop.blackforestautomotive.com/job").0,
            UrlKind::Shop
        );
        assert_eq!(
            classify_url("https://accounts.google.com/o/oauth").0,
            UrlKind::Auth
        );
        assert_eq!(classify_url("mailto:parts@example.com").0, UrlKind::External);
        assert_eq!(classify_url("https://example.com/x").0, UrlKind::External);
        for other in [
            "https://drive.google.com/file/d/x",
            "https://storage.googleapis.com/bucket/page.html",
            "https://x.googleusercontent.com/page.html",
            "https://accounts.google.com.example.com/",
        ] {
            assert_eq!(classify_url(other).0, UrlKind::External, "{other}");
        }
        assert!(classify_url("https://example.com/x").0 == UrlKind::External);
    }
}
