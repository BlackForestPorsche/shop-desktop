//! Desk Firefox extension status/update via Labels HTTP — Electron `desk-update.mjs` parity.
//! Localhost-only. Never logs tokens. Fail-soft when label-connect is missing.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const UPDATE_SCRIPT: &str = "scripts/update-desk-extension.sh";
const APPLY_SCRIPT: &str = "scripts/apply-desk-extension-update.sh";

pub fn is_loopback_host_header(host: &str) -> bool {
    let h = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    h == "127.0.0.1" || h == "localhost" || h == "::1" || h == "[::1]"
}

pub fn resolve_label_connect_root(server_root: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(env_root) = std::env::var("LABEL_CONNECT_ROOT") {
        let t = env_root.trim();
        if !t.is_empty() {
            candidates.push(PathBuf::from(t));
        }
    }
    if let Some(root) = server_root {
        candidates.push(root.to_path_buf());
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("label-connect"));
    }
    for root in candidates {
        if root.join(UPDATE_SCRIPT).is_file() || root.join(APPLY_SCRIPT).is_file() {
            return Some(root);
        }
    }
    None
}

pub fn read_desk_version(root: Option<&Path>) -> Option<String> {
    let root = root?;
    let raw = fs::read_to_string(root.join("extension/version.json")).ok()?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    let v = parsed
        .get("version")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim();
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

pub fn desk_extension_status(app_root: &Path) -> Value {
    let labels_root = app_root.join("labels");
    let connect = resolve_label_connect_root(Some(&labels_root))
        .or_else(|| resolve_label_connect_root(Some(app_root)));
    let version = read_desk_version(connect.as_deref());
    json!({
        "ok": true,
        "version": version,
        "root": connect.as_ref().map(|p| p.display().to_string()),
        "updateEndpoint": "/api/update-desk-extension",
    })
}

/// Best-effort Desk update — same fail-soft posture as Electron when checkout missing.
pub fn apply_desk_extension_update(app_root: &Path) -> Value {
    let labels_root = app_root.join("labels");
    let connect = resolve_label_connect_root(Some(&labels_root))
        .or_else(|| resolve_label_connect_root(Some(app_root)));
    let Some(root) = connect else {
        return json!({
            "ok": false,
            "error": "label_connect_missing",
            "message": "Could not find label-connect with scripts/update-desk-extension.sh on this desk.",
        });
    };
    let apply = root.join(APPLY_SCRIPT);
    let update = root.join(UPDATE_SCRIPT);
    let script = if apply.is_file() { apply } else { update };
    if !script.is_file() {
        return json!({
            "ok": false,
            "error": "label_connect_missing",
            "message": "Could not find label-connect with scripts/update-desk-extension.sh on this desk.",
            "root": root.display().to_string(),
        });
    }
    let version = read_desk_version(Some(&root)).unwrap_or_else(|| "?".into());
    let mut cmd = Command::new("bash");
    cmd.arg(&script).arg("--quiet").current_dir(&root);
    match crate::process_timeout::status_with_timeout(&mut cmd, Duration::from_secs(180)) {
        Ok(status) if status.success() => json!({
            "ok": true,
            "error": null,
            "version": version,
            "root": root.display().to_string(),
            "mode": "sideload",
            "applied": true,
            "message": format!("Desk extension update finished (version {version})."),
        }),
        Ok(status) => json!({
            "ok": false,
            "error": "update_failed",
            "message": format!("Desk update exited {}.", status.code().unwrap_or(1)),
            "version": version,
            "root": root.display().to_string(),
            "code": status.code().unwrap_or(1),
        }),
        Err(err) => json!({
            "ok": false,
            "error": "update_failed",
            "message": format!("Desk update timed out or failed to start: {err}"),
            "version": version,
            "root": root.display().to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_hosts() {
        assert!(is_loopback_host_header("127.0.0.1:8080"));
        assert!(is_loopback_host_header("localhost"));
        assert!(!is_loopback_host_header("evil.example"));
    }

    #[test]
    fn missing_connect_is_soft_fail() {
        let tmp = tempfile::tempdir().unwrap();
        let status = desk_extension_status(tmp.path());
        assert_eq!(status["ok"], true);
        assert!(status["version"].is_null());
        let update = apply_desk_extension_update(tmp.path());
        assert_eq!(update["ok"], false);
        assert_eq!(update["error"], "label_connect_missing");
    }
}
