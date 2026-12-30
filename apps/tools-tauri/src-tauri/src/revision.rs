//! Version + git tip SHA label (matches Electron `revision.js`).

use std::fs;
use std::path::{Path, PathBuf};

pub fn package_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn resolve_git_dir(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let text = fs::read_to_string(&dot).ok()?;
    let line = text.trim();
    if let Some(rest) = line.strip_prefix("gitdir:") {
        let path = root.join(rest.trim());
        return Some(path);
    }
    None
}

fn read_trim(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn is_sha(s: &str) -> bool {
    s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn read_git_tip(root: &Path) -> Option<String> {
    let git_dir = resolve_git_dir(root)?;
    let head = read_trim(&git_dir.join("HEAD"));
    if is_sha(&head) {
        return Some(head);
    }
    if let Some(ref_name) = head.strip_prefix("ref:") {
        let ref_name = ref_name.trim();
        let loose = read_trim(&git_dir.join(ref_name));
        if is_sha(&loose) {
            return Some(loose);
        }
        let packed = read_trim(&git_dir.join("packed-refs"));
        for line in packed.lines() {
            let mut parts = line.split_whitespace();
            let sha = parts.next().unwrap_or("");
            let name = parts.next().unwrap_or("");
            if name == ref_name && is_sha(sha) {
                return Some(sha.to_string());
            }
        }
    }
    None
}

pub fn revision_label(app_root: &Path) -> String {
    let version = package_version();
    match read_git_tip(app_root) {
        Some(tip) => format!("Version {version} ({})", &tip[..7]),
        None => format!("Version {version}"),
    }
}

/// Demo update check: compare local tip to `origin/HEAD` via `git rev-parse` when available.
pub fn check_git_update(app_root: &Path) -> String {
    let local = read_git_tip(app_root).unwrap_or_else(|| "(no git tip)".into());
    let mut git = std::process::Command::new("git");
    git.args(["rev-parse", "origin/main"]).current_dir(app_root);
    let output = crate::process_timeout::hide_window(&mut git).output();
    match output {
        Ok(out) if out.status.success() => {
            let remote = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !remote.is_empty() && remote != local {
                format!(
                    "Update available.\n\nLocal:  {}\nOrigin: {}\n\nRun Settings → Check for updates (or git pull on the shop-desktop checkout), then restart Tools.\nInstaller / tauri-demo Setup is the Windows path — Portable is retired.",
                    &local[..7.min(local.len())],
                    &remote[..7.min(remote.len())]
                )
            } else {
                format!(
                    "Up to date.\n\n{}\n\nElectron stays the shipping default until Cap’n opts into Prefer-Tauri. Use installer / tauri-demo Setup on Windows (Portable is retired).",
                    revision_label(app_root)
                )
            }
        }
        _ => format!(
            "Could not reach origin/main.\n\n{}\n\nCheck network / git remote, then try again.",
            revision_label(app_root)
        ),
    }
}
