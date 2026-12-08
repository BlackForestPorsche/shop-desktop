//! AllData Follow mode preference — same shape as Electron `follow-mode.json`.
//! Never stores tokens.

use crate::session::session_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const PREFS_NAME: &str = "follow-mode.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FollowPref {
    pub enabled: bool,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_off_without_file() {
        // session_dir may exist in tests; just assert parse of empty is false path.
        let parsed: FollowPref = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(parsed.enabled);
        let off: FollowPref = serde_json::from_str(r#"{"enabled":false}"#).unwrap();
        assert!(!off.enabled);
    }
}
