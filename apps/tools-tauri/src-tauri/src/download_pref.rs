//! Last-download pointer for Shop → Save page / last download… (CmdOrCtrl+S).
//! Files themselves land in the OS Downloads folder (Electron default posture).

use crate::session::session_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const PREFS_NAME: &str = "last-download.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LastDownload {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub at: String,
}

fn prefs_path() -> PathBuf {
    session_dir().join(PREFS_NAME)
}

pub fn downloads_dir() -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| session_dir().join("downloads"))
}

/// Pick a non-colliding destination under Downloads (or session fallback).
pub fn unique_destination(suggested_name: &str) -> PathBuf {
    let dir = downloads_dir();
    let _ = fs::create_dir_all(&dir);
    let name = sanitize_filename(suggested_name);
    let mut dest = dir.join(&name);
    if !dest.exists() {
        return dest;
    }
    let stem = Path::new(&name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = Path::new(&name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for i in 1..200 {
        dest = dir.join(format!("{stem} ({i}){ext}"));
        if !dest.exists() {
            return dest;
        }
    }
    dir.join(format!(
        "{stem}-{}.{}",
        chrono::Utc::now().timestamp_millis(),
        ext.trim_start_matches('.')
    ))
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let t = cleaned.trim().trim_start_matches('.');
    if t.is_empty() {
        "download".into()
    } else {
        t.chars().take(180).collect()
    }
}

pub fn remember(path: &Path, url: &str) {
    let _ = fs::create_dir_all(session_dir());
    let body = LastDownload {
        path: path.display().to_string(),
        url: url.chars().take(500).collect(),
        at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    let _ = fs::write(
        prefs_path(),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".into())
        ),
    );
}

pub fn last() -> Option<LastDownload> {
    let raw = fs::read_to_string(prefs_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_path_bits() {
        // Leading dots stripped after path separators become underscores.
        assert_eq!(sanitize_filename("../../evil.pdf"), "_.._evil.pdf");
        assert_eq!(sanitize_filename(r"C:\Temp\x.pdf"), "C__Temp_x.pdf");
        assert_eq!(sanitize_filename(""), "download");
        assert_eq!(sanitize_filename("ok invoice.pdf"), "ok invoice.pdf");
    }
}
