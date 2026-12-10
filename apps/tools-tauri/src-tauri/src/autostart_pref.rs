//! Autostart policy — Cap’n demo must not steal login by default.
//! Electron Tools does not auto-enable login items; Tauri matches that.
//! User enable via Settings sticks across boots; missing pref → keep disabled.

use crate::session::session_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const PREFS_NAME: &str = "tauri-autostart.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutostartPref {
    /// True only after Settings → Start at login (enable).
    pub user_enabled: bool,
}

fn prefs_path() -> PathBuf {
    session_dir().join(PREFS_NAME)
}

pub fn read_user_enabled() -> bool {
    match fs::read_to_string(prefs_path()) {
        Ok(raw) => serde_json::from_str::<AutostartPref>(&raw)
            .map(|p| p.user_enabled)
            .unwrap_or(false),
        Err(_) => false,
    }
}

pub fn write_user_enabled(enabled: bool) {
    let _ = fs::create_dir_all(session_dir());
    let body = AutostartPref {
        user_enabled: enabled,
    };
    let _ = fs::write(
        prefs_path(),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&body)
                .unwrap_or_else(|_| "{\"userEnabled\":false}".into())
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_shapes() {
        let on: AutostartPref = serde_json::from_str(r#"{"userEnabled":true}"#).unwrap();
        assert!(on.user_enabled);
        let off: AutostartPref = serde_json::from_str(r#"{"userEnabled":false}"#).unwrap();
        assert!(!off.user_enabled);
    }
}
