//! Pirate idle overlay preference — same shape as Electron `pirate-idle-overlay.json`.

use crate::session::session_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const PREFS_NAME: &str = "pirate-idle-overlay.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PirateIdlePref {
    pub enabled: bool,
}

fn prefs_path() -> PathBuf {
    session_dir().join(PREFS_NAME)
}

/** Default ON — missing file keeps ambient idle. */
pub fn read_pirate_idle_enabled() -> bool {
    match fs::read_to_string(prefs_path()) {
        Ok(raw) => serde_json::from_str::<PirateIdlePref>(&raw)
            .map(|p| p.enabled)
            .unwrap_or(true),
        Err(_) => true,
    }
}

pub fn write_pirate_idle_enabled(enabled: bool) {
    let _ = fs::create_dir_all(session_dir());
    let body = PirateIdlePref { enabled };
    let _ = fs::write(
        prefs_path(),
        format!("{}\n", serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{\"enabled\":true}".into())),
    );
}
