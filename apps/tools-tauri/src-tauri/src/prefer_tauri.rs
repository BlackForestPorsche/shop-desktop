//! `prefer-tauri-shell` marker — same path Electron `tauri-shell-hop.js` uses.
//! Read/write only. No hop download, no site flip, no Grok paste.

use crate::session::session_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const PREFER_NAME: &str = "prefer-tauri-shell";
const TAG: &str = "tauri-demo";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreferMarker {
    pub enabled: bool,
    pub at: String,
    pub tag: String,
}

pub fn prefer_marker_path() -> PathBuf {
    session_dir().join(PREFER_NAME)
}

pub fn is_prefer() -> bool {
    if std::env::var("BF_PREFER_TAURI")
        .map(|v| v.trim() == "1")
        .unwrap_or(false)
    {
        return true;
    }
    prefer_marker_path().is_file()
}

pub fn set_prefer(enabled: bool) -> bool {
    let path = prefer_marker_path();
    let _ = fs::create_dir_all(session_dir());
    if enabled {
        let body = PreferMarker {
            enabled: true,
            at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            tag: TAG.into(),
        };
        let _ = fs::write(
            &path,
            format!(
                "{}\n",
                serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".into())
            ),
        );
    } else {
        let _ = fs::remove_file(&path);
    }
    enabled
}

pub fn clear() {
    let _ = set_prefer(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_marker() {
        let _guard = crate::session::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        std::env::remove_var("BF_PREFER_TAURI");
        assert!(!is_prefer());
        assert!(set_prefer(true));
        assert!(prefer_marker_path().is_file());
        assert!(is_prefer());
        clear();
        assert!(!is_prefer());
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }
}
