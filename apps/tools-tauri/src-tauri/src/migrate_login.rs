//! One-time Electron → Tauri login/storage migration so desks are not signed out.
//!
//! What already works:
//! - Shared `widget-session.json` (same path Electron / Plasma / Tauri).
//! - Boot exchange Bearer → `bf_shop_gate` into the WebView.
//!
//! Cookie import (this module):
//! - Best-effort read of Electron `persist:shop` Chromium Cookies DB via `sqlite3`
//!   when the plaintext `value` column is present (never logs cookie values).
//! - Encrypted `encrypted_value` blobs (OS keychain) still **blocking** — require
//!   unlock once or a signed helper; documented in parity.

use crate::session::{read_session, session_dir, SHOP_BASE};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MARKER: &str = "tauri-login-migrated.json";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationRecord {
    pub migrated_at: String,
    pub had_shared_session: bool,
    #[serde(default)]
    pub imported_gate_cookie: bool,
    #[serde(default)]
    pub cookie_db_found: bool,
    pub notes: String,
}

fn marker_path() -> PathBuf {
    session_dir().join(MARKER)
}

pub fn already_migrated() -> bool {
    marker_path().is_file()
}

/// Electron userData roots we may later read Cookies from (never log contents).
pub fn electron_userdata_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let names = [
        "blackforest-tools",
        "Black Forest Tools",
        "BlackForestTools",
    ];
    if cfg!(windows) {
        if let Some(local) = dirs::data_local_dir() {
            for name in names {
                out.push(local.join(name));
            }
        }
    } else {
        if let Some(config) = dirs::config_dir() {
            for name in names {
                out.push(config.join(name));
            }
        }
        if let Some(data) = dirs::data_dir() {
            for name in names {
                out.push(data.join(name));
            }
        }
    }
    out
}

fn cookie_db_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in electron_userdata_candidates() {
        // persist:shop partition paths across Electron/Chromium versions
        out.push(root.join("Partitions/shop/Network/Cookies"));
        out.push(root.join("Partitions/shop/Cookies"));
        out.push(root.join("Network/Cookies"));
        out.push(root.join("Cookies"));
    }
    out
}

/// Returns plaintext bf_shop_gate if sqlite3 can read it. Never logs the value.
pub fn try_read_electron_gate_cookie() -> Option<String> {
    let dbs: Vec<PathBuf> = cookie_db_candidates()
        .into_iter()
        .filter(|p| p.is_file())
        .collect();
    if dbs.is_empty() {
        return None;
    }
    for db in dbs {
        if let Some(value) = query_gate_cookie(&db) {
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn query_gate_cookie(db: &Path) -> Option<String> {
    // Copy aside so Electron can keep the DB locked.
    let tmp = session_dir().join("electron-cookies-copy.sqlite");
    let _ = fs::create_dir_all(session_dir());
    fs::copy(db, &tmp).ok()?;
    let _ = fs::copy(
        PathBuf::from(format!("{}-journal", db.display())),
        PathBuf::from(format!("{}-journal", tmp.display())),
    );
    let sql = "SELECT value FROM cookies WHERE name='bf_shop_gate' AND host_key LIKE '%blackforestautomotive.com%' AND length(value)>0 LIMIT 1;";
    let out = Command::new("sqlite3")
        .arg(tmp.to_string_lossy().as_ref())
        .arg(sql)
        .output()
        .ok()?;
    let _ = fs::remove_file(&tmp);
    if !out.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

pub fn cookie_db_present() -> bool {
    cookie_db_candidates().iter().any(|p| p.is_file())
}

/// Run once per desk profile. Safe to call every boot.
/// Returns optional plaintext gate cookie for WebView inject when session file is empty.
pub fn ensure_login_migration() -> (MigrationRecord, Option<String>) {
    if let Ok(text) = fs::read_to_string(marker_path()) {
        if let Ok(existing) = serde_json::from_str::<MigrationRecord>(&text) {
            // Re-try cookie import only if we never got a gate and still have no session.
            let gate = if !existing.imported_gate_cookie && read_session().is_none() {
                try_read_electron_gate_cookie()
            } else {
                None
            };
            return (existing, gate);
        }
    }
    let had = read_session().is_some();
    let db_found = cookie_db_present();
    let gate = if !had {
        try_read_electron_gate_cookie()
    } else {
        None
    };
    let imported = gate.is_some();
    let record = MigrationRecord {
        migrated_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        had_shared_session: had,
        imported_gate_cookie: imported,
        cookie_db_found: db_found,
        notes: if had {
            "Shared widget-session.json present — boot exchange covers WebView gate.".into()
        } else if imported {
            "Imported plaintext bf_shop_gate from Electron Cookies DB (sqlite3).".into()
        } else if db_found {
            format!(
                "Electron cookie DB found but plaintext gate missing (likely encrypted). Unlock once on {SHOP_BASE}/unlock or keep Electron until keychain import ships."
            )
        } else {
            "No shared session and no Electron cookie DB — unlock once in Tauri.".into()
        },
    };
    let _ = fs::create_dir_all(session_dir());
    if let Ok(text) = serde_json::to_string_pretty(&record) {
        let _ = fs::write(marker_path(), text);
    }
    crate::crash_log::info(format!(
        "login migration had_shared_session={} cookie_db_found={} imported_gate={}",
        record.had_shared_session, record.cookie_db_found, record.imported_gate_cookie
    ));
    (record, gate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_non_empty() {
        assert!(!electron_userdata_candidates().is_empty());
        assert!(!cookie_db_candidates().is_empty());
    }
}
