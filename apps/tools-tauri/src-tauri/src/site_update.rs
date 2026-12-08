//! Shop site stamp check — Electron `updates.js` parity (entry assets only).

use crate::session::SHOP_BASE;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Electron `UPDATE_EVERY_MS` — background Check for site updates.
pub const UPDATE_EVERY: Duration = Duration::from_secs(3 * 60);
/// Electron `SNOOZE_MS` — Later on site-update prompt.
pub const SNOOZE: Duration = Duration::from_secs(2 * 60 * 60);

static ENTRY_ASSET: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"/assets/(?:index|styles)-[A-Za-z0-9_-]+\.(?:js|css)").expect("entry asset regex")
});

static LAST_STAMP: Lazy<Mutex<String>> = Lazy::new(|| Mutex::new(String::new()));
static SNOOZE_UNTIL: Lazy<Mutex<Option<Instant>>> = Lazy::new(|| Mutex::new(None));
static SNOOZED_STAMP: Lazy<Mutex<String>> = Lazy::new(|| Mutex::new(String::new()));
static PROMPT_OPEN: AtomicBool = AtomicBool::new(false);
static CHECKING: AtomicBool = AtomicBool::new(false);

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

pub fn snooze_stamp(stamp: &str) {
    *SNOOZED_STAMP.lock() = stamp.to_string();
    *SNOOZE_UNTIL.lock() = Some(Instant::now() + SNOOZE);
}

pub fn clear_snooze() {
    *SNOOZED_STAMP.lock() = String::new();
    *SNOOZE_UNTIL.lock() = None;
}

pub fn snoozed_for(stamp: &str) -> bool {
    let until = *SNOOZE_UNTIL.lock();
    match until {
        Some(until) if Instant::now() < until => *SNOOZED_STAMP.lock() == stamp,
        _ => false,
    }
}

pub fn snoozed() -> bool {
    match *SNOOZE_UNTIL.lock() {
        Some(until) if Instant::now() < until => true,
        _ => false,
    }
}

pub fn try_begin_check() -> bool {
    !CHECKING.swap(true, Ordering::SeqCst)
}

pub fn end_check() {
    CHECKING.store(false, Ordering::SeqCst);
}

pub fn try_begin_prompt() -> bool {
    !PROMPT_OPEN.swap(true, Ordering::SeqCst)
}

pub fn end_prompt() {
    PROMPT_OPEN.store(false, Ordering::SeqCst);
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
    if !force && snoozed_for(&stamp) {
        return Ok(SiteCheck {
            changed: false,
            detail: "Site update check snoozed. Use Reload and pick up site updates anytime."
                .into(),
            stamp,
        });
    }
    Ok(SiteCheck {
        changed: true,
        detail: "The shop site has a new version. Reload this window to use it.".into(),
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

    #[test]
    fn snooze_is_stamp_scoped() {
        clear_snooze();
        snooze_stamp("abc");
        assert!(snoozed_for("abc"));
        assert!(!snoozed_for("other"));
        clear_snooze();
        assert!(!snoozed_for("abc"));
    }
}
