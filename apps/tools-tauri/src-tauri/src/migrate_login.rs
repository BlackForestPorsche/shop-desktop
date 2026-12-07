//! One-time Electron → Tauri login/storage migration so desks are not signed out.
//!
//! What already works without a special hop:
//! - Shared `widget-session.json` (same path Electron / Plasma / Tauri).
//! - Boot exchange Bearer → `bf_shop_gate` into the WebView.
//!
//! Still blocking for full “nobody signed out”:
//! - Import Electron `persist:shop` Chromium cookies when the session file is
//!   missing/expired but the gate cookie still lives in Electron’s partition.
//! - Optional localStorage keys (pirate save) if crew expects continuity.
//!
//! This module records the one-time marker and documents the import seams.
//! Cookie DB import lands next (platform paths differ; never log cookie values).

use crate::session::{read_session, session_dir};
use std::fs;
use std::path::PathBuf;

const MARKER: &str = "tauri-login-migrated.json";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationRecord {
    pub migrated_at: String,
    pub had_shared_session: bool,
    pub notes: String,
}

fn marker_path() -> PathBuf {
    session_dir().join(MARKER)
}

pub fn already_migrated() -> bool {
    marker_path().is_file()
}

/// Run once per desk profile. Safe to call every boot.
pub fn ensure_login_migration() -> MigrationRecord {
    if let Ok(text) = fs::read_to_string(marker_path()) {
        if let Ok(existing) = serde_json::from_str::<MigrationRecord>(&text) {
            return existing;
        }
    }
    let had = read_session().is_some();
    let record = MigrationRecord {
        migrated_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        had_shared_session: had,
        notes: if had {
            "Shared widget-session.json present — boot exchange covers WebView gate. Electron partition cookie import still TODO if session expires first."
                .into()
        } else {
            "No shared session file — Desk/user must unlock once in Tauri (or restore Electron session file). Partition cookie import still TODO."
                .into()
        },
    };
    let _ = fs::create_dir_all(session_dir());
    if let Ok(text) = serde_json::to_string_pretty(&record) {
        let _ = fs::write(marker_path(), text);
    }
    crate::crash_log::info(format!(
        "login migration marker written had_shared_session={}",
        record.had_shared_session
    ));
    record
}

/// Electron userData roots we may later read Cookies from (never log contents).
pub fn electron_userdata_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if cfg!(windows) {
        if let Some(local) = dirs::data_local_dir() {
            out.push(local.join("blackforest-tools"));
            out.push(local.join("BlackForestTools"));
        }
    } else {
        if let Some(config) = dirs::config_dir() {
            out.push(config.join("blackforest-tools"));
        }
        if let Some(data) = dirs::data_dir() {
            out.push(data.join("blackforest-tools"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_non_empty() {
        assert!(!electron_userdata_candidates().is_empty());
    }
}
