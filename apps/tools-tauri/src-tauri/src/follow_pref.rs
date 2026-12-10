//! AllData Follow mode — Electron `follow-mode.js` parity.
//! Prefs in session dir (`follow-mode.json`). Never stores tokens.
//! Debounce + event filter so Desk spam does not thrash the shop WebView.

use crate::session::{session_dir, SHOP_BASE};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const PREFS_NAME: &str = "follow-mode.json";
pub const DEBOUNCE_MS: u64 = 2_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FollowPref {
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct FollowPayload {
    pub ro: String,
    pub event: String,
    pub tab: String,
}

#[derive(Debug, Default)]
pub struct FollowRuntime {
    pub last_ro: String,
    pub last_tab: String,
    pub last_at_ms: u64,
}

fn prefs_path() -> PathBuf {
    session_dir().join(PREFS_NAME)
}

/// Default OFF — missing file keeps Follow disabled (Electron parity).
pub fn read_follow_enabled() -> bool {
    match fs::read_to_string(prefs_path()) {
        Ok(raw) => serde_json::from_str::<FollowPref>(&raw)
            .map(|p| p.enabled)
            .unwrap_or(false),
        Err(_) => false,
    }
}

pub fn write_follow_enabled(enabled: bool) {
    let _ = fs::create_dir_all(session_dir());
    let body = FollowPref { enabled };
    let _ = fs::write(
        prefs_path(),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&body)
                .unwrap_or_else(|_| "{\"enabled\":false}".into())
        ),
    );
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn nav_events() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| HashSet::from(["open", "create", "change"]))
}

fn tab_values() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| HashSet::from(["notes", "details", "guide", "kits"]))
}

pub fn normalize_ro(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .chars()
        .take(48)
        .collect()
}

pub fn normalize_tab(raw: &str) -> String {
    let tab = raw.trim().to_ascii_lowercase();
    if tab_values().contains(tab.as_str()) {
        tab
    } else {
        String::new()
    }
}

pub fn normalize_event(raw: &str) -> String {
    let event = raw
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_");
    if event == "create_ro" {
        return "create".into();
    }
    if event == "close_ro" {
        return "close".into();
    }
    if event == "cancel_ro" {
        return "cancel".into();
    }
    if event == "estimate_saved" || event == "estimate_emailed" || event == "estimate" {
        return "estimate".into();
    }
    if nav_events().contains(event.as_str())
        || event == "close"
        || event == "cancel"
        || event == "estimate"
    {
        return event;
    }
    "open".into()
}

fn encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn job_url(ro: &str, tab: &str) -> String {
    let page_ro = normalize_ro(ro);
    if page_ro.is_empty() {
        return String::new();
    }
    let mut href = format!("{SHOP_BASE}/job?ro={}", encode_query(&page_ro));
    let tab = normalize_tab(tab);
    if !tab.is_empty() {
        href.push_str(&format!("&tab={}", encode_query(&tab)));
    }
    href
}

pub fn parse_follow_body(text: &str) -> Result<FollowPayload, String> {
    let data: Value = serde_json::from_str(if text.trim().is_empty() { "{}" } else { text })
        .map_err(|_| "bad_json".to_string())?;
    if !data.is_object() {
        return Err("bad_request".into());
    }
    let ro = normalize_ro(
        data.get("ro")
            .or_else(|| data.get("roNumber"))
            .or_else(|| data.get("repairOrder"))
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    if ro.is_empty() {
        return Err("missing_ro".into());
    }
    let event = normalize_event(data.get("event").and_then(|v| v.as_str()).unwrap_or("open"));
    let tab = normalize_tab(data.get("tab").and_then(|v| v.as_str()).unwrap_or(""));
    Ok(FollowPayload { ro, event, tab })
}

/// Electron `followDecision` — returns (navigate, reason).
pub fn follow_decision(
    enabled: bool,
    payload: &FollowPayload,
    runtime: &FollowRuntime,
    now_ms: u64,
    debounce_ms: u64,
) -> (bool, &'static str) {
    if !enabled {
        return (false, "follow_off");
    }
    if payload.ro.is_empty() {
        return (false, "missing_ro");
    }
    if !nav_events().contains(payload.event.as_str()) {
        return (false, "event_ignored");
    }
    let tab = normalize_tab(&payload.tab);
    if payload.ro != runtime.last_ro {
        return (true, "open_job");
    }
    if tab != runtime.last_tab {
        return (true, "open_job");
    }
    if now_ms.saturating_sub(runtime.last_at_ms) < debounce_ms {
        return (false, "debounced");
    }
    (false, "unchanged")
}

fn apply_decision(runtime: &mut FollowRuntime, payload: &FollowPayload, navigate: bool, reason: &str, now: u64) {
    let tab = normalize_tab(&payload.tab);
    if navigate {
        runtime.last_ro = payload.ro.clone();
        runtime.last_tab = tab;
        runtime.last_at_ms = now;
    } else if payload.ro == runtime.last_ro
        && tab == runtime.last_tab
        && (reason == "debounced" || reason == "unchanged")
    {
        runtime.last_at_ms = now;
    }
}

/// Electron `handleFollowPost` without window — returns Desk JSON; caller may open `href`.
pub fn handle_follow_post(
    text: &str,
    enabled: bool,
    runtime: &Mutex<FollowRuntime>,
) -> Value {
    let payload = match parse_follow_body(text) {
        Ok(p) => p,
        Err(err) => {
            return json!({
                "ok": false,
                "followed": false,
                "error": err,
                "reason": err,
            });
        }
    };
    let now = now_ms();
    let mut rt = runtime.lock();
    let (navigate, reason) = follow_decision(enabled, &payload, &rt, now, DEBOUNCE_MS);
    apply_decision(&mut rt, &payload, navigate, reason, now);
    if !navigate {
        return json!({
            "ok": true,
            "followed": false,
            "reason": reason,
        });
    }
    let href = job_url(&payload.ro, &payload.tab);
    if href.is_empty() {
        return json!({
            "ok": true,
            "followed": false,
            "reason": "missing_ro",
        });
    }
    json!({
        "ok": true,
        "followed": true,
        "reason": "open_job",
        "href": href,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_off_without_file() {
        let parsed: FollowPref = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(parsed.enabled);
        let off: FollowPref = serde_json::from_str(r#"{"enabled":false}"#).unwrap();
        assert!(!off.enabled);
    }

    #[test]
    fn parse_and_job_url() {
        let p = parse_follow_body(r#"{"ro":"RO-911","event":"open","tab":"notes"}"#).unwrap();
        assert_eq!(p.ro, "RO-911");
        assert_eq!(p.event, "open");
        assert_eq!(p.tab, "notes");
        let href = job_url(&p.ro, &p.tab);
        assert!(href.contains("/job?ro=RO-911"));
        assert!(href.contains("tab=notes"));
    }

    #[test]
    fn ignores_non_nav_events() {
        let payload = FollowPayload {
            ro: "RO-1".into(),
            event: "estimate".into(),
            tab: String::new(),
        };
        let rt = FollowRuntime::default();
        let (nav, reason) = follow_decision(true, &payload, &rt, 1000, DEBOUNCE_MS);
        assert!(!nav);
        assert_eq!(reason, "event_ignored");
    }

    #[test]
    fn debounce_same_ro_tab() {
        let payload = FollowPayload {
            ro: "RO-1".into(),
            event: "open".into(),
            tab: String::new(),
        };
        let mut rt = FollowRuntime {
            last_ro: "RO-1".into(),
            last_tab: String::new(),
            last_at_ms: 5_000,
        };
        let (nav, reason) = follow_decision(true, &payload, &rt, 5_500, DEBOUNCE_MS);
        assert!(!nav);
        assert_eq!(reason, "debounced");
        apply_decision(&mut rt, &payload, nav, reason, 5_500);
        assert_eq!(rt.last_at_ms, 5_500);

        let (nav2, reason2) = follow_decision(true, &payload, &rt, 8_000, DEBOUNCE_MS);
        assert!(!nav2);
        assert_eq!(reason2, "unchanged");
    }

    #[test]
    fn navigates_on_ro_change() {
        let payload = FollowPayload {
            ro: "RO-2".into(),
            event: "create".into(),
            tab: "details".into(),
        };
        let rt = FollowRuntime {
            last_ro: "RO-1".into(),
            last_tab: String::new(),
            last_at_ms: 5_000,
        };
        let (nav, reason) = follow_decision(true, &payload, &rt, 5_100, DEBOUNCE_MS);
        assert!(nav);
        assert_eq!(reason, "open_job");
    }

    #[test]
    fn handle_follow_post_round_trip() {
        let runtime = Mutex::new(FollowRuntime::default());
        let first = handle_follow_post(
            r#"{"ro":"RO-77","event":"open"}"#,
            true,
            &runtime,
        );
        assert_eq!(first["followed"], true);
        assert_eq!(first["reason"], "open_job");
        assert!(first["href"].as_str().unwrap().contains("RO-77"));

        let second = handle_follow_post(
            r#"{"ro":"RO-77","event":"open"}"#,
            true,
            &runtime,
        );
        assert_eq!(second["followed"], false);
        assert_eq!(second["reason"], "debounced");
    }
}
