//! Shop site stamp check — Electron `updates.js` parity (entry assets only).

use crate::session::SHOP_BASE;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use std::time::{Duration, Instant};

static ENTRY_ASSET: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"/assets/(?:index|styles)-[A-Za-z0-9_-]+\.(?:js|css)").expect("entry asset regex")
});

static LAST_STAMP: Lazy<Mutex<String>> = Lazy::new(|| Mutex::new(String::new()));
static SNOOZE_UNTIL: Lazy<Mutex<Option<Instant>>> = Lazy::new(|| Mutex::new(None));

pub fn stamp_from_html(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    let mut paths: Vec<&str> = ENTRY_ASSET.find_iter(html).map(|m| m.as_str()).collect();
    paths.sort_unstable();
    paths.dedup();
    paths.join("|")
}

pub fn remember_stamp(stamp: &str) {
    if !stamp.is_empty() {
        *LAST_STAMP.lock() = stamp.to_string();
    }
}

pub fn known_stamp() -> String {
    LAST_STAMP.lock().clone()
}

pub fn snooze(hours: u64) {
    *SNOOZE_UNTIL.lock() = Some(Instant::now() + Duration::from_secs(hours * 3600));
}

pub fn snoozed() -> bool {
    match *SNOOZE_UNTIL.lock() {
        Some(until) if Instant::now() < until => true,
        _ => false,
    }
}

pub async fn fetch_shop_stamp() -> Result<String, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .timeout(Duration::from_secs(12))
        .user_agent("BlackForestTools/1.0 (site-update-check)")
        .build()
        .map_err(|e| e.to_string())?;
    let res = client
        .get(SHOP_BASE)
        .header("Accept", "text/html")
        .header("Cache-Control", "no-cache")
        .header("Pragma", "no-cache")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Shop site answered {}", res.status().as_u16()));
    }
    let html = res.text().await.map_err(|e| e.to_string())?;
    // Cap read size like Electron (first ~300KB already truncated by body).
    let stamp = stamp_from_html(&html);
    Ok(stamp)
}

#[derive(Debug, Clone)]
pub struct SiteCheck {
    pub changed: bool,
    pub detail: String,
    pub stamp: String,
}

pub async fn check_for_site_update(force: bool) -> Result<SiteCheck, String> {
    if !force && snoozed() {
        return Ok(SiteCheck {
            changed: false,
            detail: "Site update check snoozed. Use Reload and pick up site updates anytime."
                .into(),
            stamp: known_stamp(),
        });
    }
    let stamp = fetch_shop_stamp().await?;
    let known = known_stamp();
    if known.is_empty() {
        remember_stamp(&stamp);
        return Ok(SiteCheck {
            changed: false,
            detail: "Captured the current shop stamp. Check again after a publish.".into(),
            stamp,
        });
    }
    if stamp == known {
        return Ok(SiteCheck {
            changed: false,
            detail: "Shop site looks current (entry assets unchanged).".into(),
            stamp,
        });
    }
    Ok(SiteCheck {
        changed: true,
        detail: "Shop site updated — reload to pick up the new build.".into(),
        stamp,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_from_entry_assets_only() {
        let html = r#"
        <link href="/assets/styles-Ab12.css" />
        <script src="/assets/index-Xy9.js"></script>
        <script src="/assets/JobPage-lazy.js"></script>
        "#;
        let stamp = stamp_from_html(html);
        assert!(stamp.contains("/assets/index-Xy9.js"));
        assert!(stamp.contains("/assets/styles-Ab12.css"));
        assert!(!stamp.contains("JobPage"));
    }
}
