//! Check for updates — git in-place (desk checkout) + tauri-demo release assets.

use crate::labels::resolve_app_root;
use crate::revision::{package_version, read_git_tip, revision_label};
use crate::session::session_dir;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const REPO: &str = "BlackForestPorsche/shop-desktop";
const TAURI_TAG: &str = "tauri-demo";
const WIN_ASSET: &str = "Black.Forest.Tools-Tauri-Setup.exe";
const LINUX_ASSET: &str = "Black.Forest.Tools-Tauri.AppImage";
/// Legacy sticky snooze path from earlier tips — delete on boot; Cap’n: no timed snooze.
const SNOOZE_FILE: &str = "shell-update-snooze.json";

/// Electron `SHELL_UPDATE_EVERY_MS`.
pub const SHELL_UPDATE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Session-only dismissals (no timed snooze, no sticky file). Quiet until newer tip or restart.
static DISMISSED_KEYS: Lazy<Mutex<HashSet<String>>> = Lazy::new(|| Mutex::new(HashSet::new()));
static SHELL_CHECKING: AtomicBool = AtomicBool::new(false);
static SHELL_PROMPT_OPEN: AtomicBool = AtomicBool::new(false);

fn snooze_path() -> PathBuf {
    session_dir().join(SNOOZE_FILE)
}

/// Drop legacy sticky snooze file if present (A8 / older tips). Cap’n: ignore timed snooze.
pub fn clear_legacy_snooze_file() {
    let _ = std::fs::remove_file(snooze_path());
}

pub fn shell_update_key(info: &UpdateInfo) -> String {
    if info.mode == "git" {
        format!("git:{}", info.upstream)
    } else {
        format!("release:{}", info.upstream)
    }
}

/// Cap’n: no timed snooze — mark this key dismissed for the process lifetime.
pub fn snooze_shell_key(key: &str) {
    clear_legacy_snooze_file();
    if !key.is_empty() {
        DISMISSED_KEYS.lock().insert(key.to_string());
    }
}

pub fn clear_shell_snooze() {
    DISMISSED_KEYS.lock().clear();
    clear_legacy_snooze_file();
}

pub fn shell_snoozed_for(key: &str) -> bool {
    clear_legacy_snooze_file();
    DISMISSED_KEYS.lock().contains(key)
}

pub fn try_begin_shell_check() -> bool {
    !SHELL_CHECKING.swap(true, Ordering::SeqCst)
}

pub fn end_shell_check() {
    SHELL_CHECKING.store(false, Ordering::SeqCst);
}

pub fn try_begin_shell_prompt() -> bool {
    !SHELL_PROMPT_OPEN.swap(true, Ordering::SeqCst)
}

pub fn end_shell_prompt() {
    SHELL_PROMPT_OPEN.store(false, Ordering::SeqCst);
}

pub fn resolve_git_update_root(app_root: &Path) -> Option<PathBuf> {
    let mut candidates = vec![app_root.to_path_buf()];
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("shop-desktop"));
    }
    if let Ok(env_root) = std::env::var("BF_SHOP_DESKTOP_ROOT") {
        candidates.insert(0, PathBuf::from(env_root));
    }
    for candidate in candidates {
        if has_shop_desktop_remote(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn has_shop_desktop_remote(root: &Path) -> bool {
    if !root.join(".git").exists() && !root.join(".git").is_file() {
        // .git may be a file (worktree) — still try git
        if !root.join(".git").exists() {
            return false;
        }
    }
    let mut git = Command::new("git");
    git.args(["-C", &root.to_string_lossy(), "remote", "get-url", "origin"]);
    let out = crate::process_timeout::hide_window(&mut git).output();
    match out {
        Ok(o) if o.status.success() => {
            let url = String::from_utf8_lossy(&o.stdout);
            url.contains("BlackForestPorsche/shop-desktop")
        }
        _ => false,
    }
}

fn run_git(root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args([
        "-c",
        "safe.directory=*",
        "-c",
        "credential.helper=",
        "-c",
        "http.https://github.com/.extraheader=",
    ]);
    cmd.args(args);
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    let out = crate::process_timeout::hide_window(&mut cmd).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub async fn check_git_update_async(root: &Path) -> Result<UpdateInfo, String> {
    run_git(root, &["fetch", "--quiet", "origin", "main"])?;
    let current = run_git(root, &["rev-parse", "HEAD"])?;
    let upstream = run_git(root, &["rev-parse", "origin/main"])?;
    if current == upstream {
        return Ok(UpdateInfo {
            mode: "git".into(),
            available: false,
            detail: format!("Up to date.\n\n{}", revision_label(root)),
            current: current[..7.min(current.len())].to_string(),
            upstream: upstream[..7.min(upstream.len())].to_string(),
            download_url: None,
            root: Some(root.to_path_buf()),
        });
    }
    let summary = run_git(
        root,
        &[
            "log",
            "--oneline",
            "--no-decorate",
            &format!("{current}..{upstream}"),
        ],
    )
    .unwrap_or_default();
    Ok(UpdateInfo {
        mode: "git".into(),
        available: true,
        detail: format!(
            "Update available (git).\n\nLocal:  {}\nOrigin: {}\n\n{}\n\nChoose Update to git pull --ff-only, then restart Tools.",
            &current[..7.min(current.len())],
            &upstream[..7.min(upstream.len())],
            summary.lines().take(12).collect::<Vec<_>>().join("\n")
        ),
        current: current[..7.min(current.len())].to_string(),
        upstream: upstream[..7.min(upstream.len())].to_string(),
        download_url: None,
        root: Some(root.to_path_buf()),
    })
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub mode: String,
    pub available: bool,
    pub detail: String,
    pub current: String,
    pub upstream: String,
    pub download_url: Option<String>,
    pub root: Option<PathBuf>,
}

pub async fn check_tauri_demo_release() -> Result<UpdateInfo, String> {
    let asset = if cfg!(windows) { WIN_ASSET } else { LINUX_ASSET };
    let url = format!("https://github.com/{REPO}/releases/download/{TAURI_TAG}/{asset}");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let res = client
        .head(&url)
        .header("User-Agent", "BlackForestTools-tauri")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let ok = res.status().as_u16() == 200;
    Ok(UpdateInfo {
        mode: "tauri-demo".into(),
        available: ok,
        detail: if ok {
            format!(
                "Tauri package on tag {TAURI_TAG} is published.\n\n{asset}\n\nRunning version {}.\nDownload/reinstall from the public release if you need a fresh binary.",
                package_version()
            )
        } else {
            format!(
                "No public {TAURI_TAG} asset yet ({asset}).\n\n{}",
                revision_label(&resolve_app_root())
            )
        },
        current: package_version(),
        upstream: TAURI_TAG.into(),
        download_url: if ok { Some(url) } else { None },
        root: None,
    })
}

/// Interactive “up to date” copy — Electron hop download stays on Electron.
/// Tauri only reports prefer-marker state; never downloads hop / flips site.
pub fn up_to_date_dialog_detail(info: &UpdateInfo) -> String {
    let prefer = if crate::prefer_tauri::is_prefer() {
        "on (Settings → Prefer Tauri shell)"
    } else {
        "off (Electron launcher fallback available)"
    };
    format!(
        "{}\n\nPrefer-Tauri marker: {prefer}.\n\nHop policy: this Tauri shell never downloads Switch-to-Tauri hop assets and never flips the shop site. Use Electron Check for updates for hop install; clear the prefer marker to fall back to Electron.",
        info.detail
    )
}

pub async fn check_shell_update() -> UpdateInfo {
    let app_root = resolve_app_root();
    if let Some(git_root) = resolve_git_update_root(&app_root) {
        match check_git_update_async(&git_root).await {
            Ok(info) => return info,
            Err(err) => {
                let mut release = check_tauri_demo_release()
                    .await
                    .unwrap_or(UpdateInfo {
                        mode: "error".into(),
                        available: false,
                        detail: err.clone(),
                        current: String::new(),
                        upstream: String::new(),
                        download_url: None,
                        root: None,
                    });
                if release.detail.is_empty() {
                    release.detail = err;
                } else {
                    release.detail = format!("Git check failed: {err}\n\n{}", release.detail);
                }
                return release;
            }
        }
    }
    check_tauri_demo_release().await.unwrap_or(UpdateInfo {
        mode: "none".into(),
        available: false,
        detail: format!(
            "No shop-desktop git checkout found.\n\n{}",
            revision_label(&app_root)
        ),
        current: read_git_tip(&app_root).unwrap_or_default(),
        upstream: String::new(),
        download_url: None,
        root: None,
    })
}

/// Land desk tip on origin/main even when Tools was left on a feature branch
/// (Electron `landGitTip` / Cap’n labels-http-health → main fix).
pub fn apply_git_update(root: &Path) -> Result<String, String> {
    run_git(root, &["fetch", "--quiet", "origin", "main"])?;
    let upstream = run_git(root, &["rev-parse", "origin/main"])?;
    run_git(root, &["checkout", "-B", "main", "origin/main"])?;
    let after = run_git(root, &["rev-parse", "HEAD"])?;
    if after != upstream {
        return Err(format!(
            "Update did not land main tip ({} ≠ {}).",
            &after[..7.min(after.len())],
            &upstream[..7.min(upstream.len())]
        ));
    }
    Ok(format!(
        "Updated checkout at {} to {}.\nRestart Black Forest Tools to load the new shell.",
        root.display(),
        &after[..7.min(after.len())]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_update_key_shapes() {
        let _guard = crate::session::test_env_lock();
        let tmp = tempfile::tempdir().expect("tmpdir");
        std::env::set_var("BF_TOOLS_SESSION_DIR", tmp.path());

        let git = UpdateInfo {
            mode: "git".into(),
            available: true,
            detail: String::new(),
            current: "abc".into(),
            upstream: "def1234".into(),
            download_url: None,
            root: None,
        };
        assert_eq!(shell_update_key(&git), "git:def1234");
        clear_shell_snooze();
        snooze_shell_key("git:def1234");
        assert!(shell_snoozed_for("git:def1234"));
        assert!(!shell_snoozed_for("git:other"));
        // Cap’n: session dismiss only — no sticky file across clear.
        clear_shell_snooze();
        assert!(!shell_snoozed_for("git:def1234"));
        assert!(!snooze_path().is_file());
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[test]
    fn up_to_date_detail_states_no_hop_download() {
        let info = UpdateInfo {
            mode: "git".into(),
            available: false,
            detail: "Up to date.".into(),
            current: "abc".into(),
            upstream: "abc".into(),
            download_url: None,
            root: None,
        };
        let detail = up_to_date_dialog_detail(&info);
        assert!(detail.contains("never downloads"));
        assert!(detail.contains("Prefer-Tauri marker"));
        assert!(!detail.contains("Switch to Tauri Tools"));
    }
}

pub async fn fetch_github_json(path: &str) -> Result<Value, String> {
    let url = format!("https://api.github.com/repos/{REPO}/{path}");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let res = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "BlackForestTools-tauri")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("GitHub {}", res.status()));
    }
    res.json().await.map_err(|e| e.to_string())
}
