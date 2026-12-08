//! Pages that may call native print/file/session IPC from the live shop WebView.
//! Desk browser extensions talk to loopback HTTP (:8788 / Labels) — not these invokes.

use crate::session::SHOP_BASE;
use url::Url;

const EXTRA_ENV: &str = "BF_NATIVE_ORIGIN_ALLOWLIST";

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
        let a = a.trim_end_matches('/');
        origin == a || origin.starts_with(&format!("{a}/")) || page_url.starts_with(a)
    })
}

/// Navigation targets the shell will load in the main WebView (shop + offline + about).
pub fn navigation_allowed(page_url: &str) -> bool {
    if page_url.is_empty() {
        return false;
    }
    if page_url.starts_with("about:") || page_url.starts_with("data:text/html") {
        return true;
    }
    // Bundled offline page (file://…/offline.html or tauri asset).
    if page_url.contains("offline.html")
        && (page_url.starts_with("file:")
            || page_url.starts_with("tauri:")
            || page_url.starts_with("asset:")
            || page_url.starts_with("http://tauri.localhost")
            || page_url.starts_with("https://tauri.localhost"))
    {
        return true;
    }
    shop_origin_allowed(page_url)
        || page_url.starts_with("https://shop.blackforestautomotive.com/")
        || page_url == "https://shop.blackforestautomotive.com"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_shop_and_rejects_random() {
        assert!(shop_origin_allowed(
            "https://shop.blackforestautomotive.com/unlock"
        ));
        assert!(navigation_allowed(
            "https://shop.blackforestautomotive.com/job?ro=1"
        ));
        assert!(!shop_origin_allowed("https://evil.example/phish"));
        assert!(!navigation_allowed("https://evil.example/phish"));
    }
}
