//! One-time Electron → Tauri login/storage migration so desks are not signed out.
//!
//! What already works:
//! - Shared `widget-session.json` (same path Electron / Plasma / Tauri).
//! - Boot exchange Bearer → `bf_shop_gate` into the WebView.
//!
//! Cookie import (this module):
//! - Best-effort read of Electron `persist:shop` Chromium Cookies DB via `sqlite3`
//!   when the plaintext `value` column is present (never logs cookie values).
//! - Encrypted `encrypted_value`:
//!   - Linux: libsecret / OSCrypt v10 (AES-128-CBC)
//!   - macOS: Keychain Safe Storage password + OSCrypt v10 (AES-128-CBC)
//!   - Windows: Local State DPAPI key + OSCrypt v10 (AES-256-GCM)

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
        // Electron keeps its data in the roaming folder.
        for dir in [dirs::config_dir(), dirs::data_local_dir()].into_iter().flatten() {
            for name in names {
                out.push(dir.join(name));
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

/// Returns bf_shop_gate if sqlite3 can read plaintext or decrypt Linux OSCrypt.
/// Never logs the cookie value.
/// Never used after an explicit Lock: that needs the PIN again.
pub fn try_read_electron_gate_cookie() -> Option<String> {
    if crate::lock_latch::read_latch().is_some() {
        return None;
    }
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
        if let Some(value) = query_encrypted_gate_cookie(&db) {
            if !value.is_empty() {
                crate::crash_log::info(
                    "imported bf_shop_gate from Electron encrypted_value (libsecret/OSCrypt)",
                );
                return Some(value);
            }
        }
    }
    None
}

fn copy_cookie_db(db: &Path) -> Option<PathBuf> {
    let tmp = session_dir().join("electron-cookies-copy.sqlite");
    let _ = fs::create_dir_all(session_dir());
    fs::copy(db, &tmp).ok()?;
    let _ = fs::copy(
        PathBuf::from(format!("{}-journal", db.display())),
        PathBuf::from(format!("{}-journal", tmp.display())),
    );
    Some(tmp)
}

fn query_gate_cookie(db: &Path) -> Option<String> {
    let tmp = copy_cookie_db(db)?;
    let sql = "SELECT value FROM cookies WHERE name='bf_shop_gate' AND host_key LIKE '%blackforestautomotive.com%' AND length(value)>0 LIMIT 1;";
    let out = crate::process_timeout::hide_window(Command::new("sqlite3")
        .arg(tmp.to_string_lossy().as_ref())
        .arg(sql))
        .output()
        .ok();
    let _ = fs::remove_file(&tmp);
    let out = out?;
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

fn query_encrypted_gate_cookie(db: &Path) -> Option<String> {
    let tmp = copy_cookie_db(db)?;
    let sql = "SELECT hex(encrypted_value) FROM cookies WHERE name='bf_shop_gate' AND host_key LIKE '%blackforestautomotive.com%' AND length(encrypted_value)>3 LIMIT 1;";
    let out = crate::process_timeout::hide_window(Command::new("sqlite3")
        .arg(tmp.to_string_lossy().as_ref())
        .arg(sql))
        .output()
        .ok();
    let _ = fs::remove_file(&tmp);
    let out = out?;
    if !out.status.success() {
        return None;
    }
    let hex = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if hex.len() < 8 {
        return None;
    }
    let bytes = hex::decode(hex).ok()?;
    #[cfg(target_os = "linux")]
    {
        return decrypt_chromium_cookie_cbc(&bytes, &secret_tool_passwords());
    }
    #[cfg(target_os = "macos")]
    {
        return decrypt_chromium_cookie_cbc(&bytes, &keychain_passwords());
    }
    #[cfg(windows)]
    {
        let local_state = find_local_state_near_cookies(db)?;
        return decrypt_chromium_cookie_windows(&bytes, &local_state);
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = bytes;
        None
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn find_local_state_near_cookies(cookie_db: &Path) -> Option<PathBuf> {
    // Partitions/shop/Network/Cookies → climb to userData Local State
    let mut cur = cookie_db.parent()?;
    for _ in 0..6 {
        let candidate = cur.join("Local State");
        if candidate.is_file() {
            return Some(candidate);
        }
        cur = cur.parent()?;
    }
    for root in electron_userdata_candidates() {
        let candidate = root.join("Local State");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn secret_tool_passwords() -> Vec<String> {
    let mut out = Vec::new();
    // Common Chromium / Electron Safe Storage lookups (no values logged).
    let lookups = [
        &["lookup", "application", "chrome"][..],
        &["lookup", "application", "chromium"][..],
        &["lookup", "application", "Black Forest Tools"][..],
        &["lookup", "application", "blackforest-tools"][..],
        &["lookup", "xdg:schema", "chrome_libsecret_os_crypt_password_v2"][..],
    ];
    for args in lookups {
        if let Ok(o) = Command::new("secret-tool").args(args).output() {
            if o.status.success() {
                let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if !p.is_empty() {
                    out.push(p);
                }
            }
        }
    }
    // Legacy Chromium default when keyring empty.
    out.push("peanuts".into());
    out
}

#[cfg(target_os = "macos")]
fn keychain_passwords() -> Vec<String> {
    let mut out = Vec::new();
    // Chromium / Electron Safe Storage (no values logged).
    let lookups = [
        ("Chrome Safe Storage", "Chrome"),
        ("Chromium Safe Storage", "Chromium"),
        ("Electron Safe Storage", "Electron"),
        ("Black Forest Tools Safe Storage", "Black Forest Tools"),
        ("Black Forest Tools Safe Storage", "blackforest-tools"),
        ("Chromium Safe Storage", "Black Forest Tools"),
    ];
    for (service, account) in lookups {
        if let Ok(o) = Command::new("security")
            .args(["find-generic-password", "-w", "-s", service, "-a", account])
            .output()
        {
            if o.status.success() {
                let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if !p.is_empty() {
                    out.push(p);
                }
            }
        }
    }
    out.push("peanuts".into());
    out
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn decrypt_chromium_cookie_cbc(blob: &[u8], passwords: &[String]) -> Option<String> {
    // v10 || ciphertext (AES-128-CBC, key=PBKDF2(password,"saltysalt",1,16), IV=16 spaces)
    if blob.len() < 4 || &blob[0..3] != b"v10" {
        return None;
    }
    let cipher = &blob[3..];
    let tmp_dir = session_dir().join("oscrypt-tmp");
    let _ = fs::create_dir_all(&tmp_dir);
    let cipher_path = tmp_dir.join("gate.bin");
    fs::write(&cipher_path, cipher).ok()?;
    let cipher_str = cipher_path.to_str()?;
    for password in passwords {
        let Some(key_hex) = pbkdf2_key_hex(password) else {
            continue;
        };
        let key_out = Command::new("openssl")
            .args([
                "enc",
                "-aes-128-cbc",
                "-K",
                &key_hex,
                "-iv",
                "20202020202020202020202020202020",
                "-d",
                "-in",
                cipher_str,
            ])
            .output()
            .ok();
        let Some(out) = key_out else { continue };
        if !out.status.success() {
            continue;
        }
        let plain = String::from_utf8_lossy(&out.stdout).trim().to_string();
        // Chromium may prefix a hash; gate tokens are opaque non-empty strings.
        if plain.len() >= 8 && !plain.contains('\0') {
            let _ = fs::remove_file(&cipher_path);
            let _ = fs::remove_dir_all(&tmp_dir);
            return Some(plain);
        }
    }
    let _ = fs::remove_file(&cipher_path);
    let _ = fs::remove_dir_all(&tmp_dir);
    None
}

#[cfg(windows)]
fn read_windows_os_crypt_key(local_state: &Path) -> Option<Vec<u8>> {
    let text = fs::read_to_string(local_state).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let b64 = json
        .pointer("/os_crypt/encrypted_key")
        .and_then(|v| v.as_str())?;
    let raw = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64).ok()?;
    // Prefixed with ASCII "DPAPI"
    if raw.len() < 6 || &raw[0..5] != b"DPAPI" {
        return None;
    }
    let enc = &raw[5..];
    unsafe {
        use windows::Win32::Foundation::LocalFree;
        use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
        let mut in_blob = CRYPT_INTEGER_BLOB {
            cbData: enc.len() as u32,
            pbData: enc.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = CryptUnprotectData(
            &mut in_blob,
            None,
            None,
            None,
            None,
            0,
            &mut out_blob,
        )
        .is_ok();
        if !ok || out_blob.pbData.is_null() || out_blob.cbData == 0 {
            return None;
        }
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let key = slice.to_vec();
        let _ = LocalFree(windows::Win32::Foundation::HLOCAL(out_blob.pbData as _));
        Some(key)
    }
}

#[cfg(windows)]
fn decrypt_chromium_cookie_windows(blob: &[u8], local_state: &Path) -> Option<String> {
    // v10 || nonce(12) || ciphertext || tag(16) — AES-256-GCM with DPAPI-unwrapped key
    if blob.len() < 3 + 12 + 16 + 1 || &blob[0..3] != b"v10" {
        return None;
    }
    let key = read_windows_os_crypt_key(local_state)?;
    if key.len() != 32 {
        return None;
    }
    use aes_gcm::{
        aead::{Aead, KeyInit},
        Aes256Gcm, Nonce,
    };
    let nonce = Nonce::from_slice(&blob[3..15]);
    let cipher_and_tag = &blob[15..];
    let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
    let plain = cipher.decrypt(nonce, cipher_and_tag).ok()?;
    // Chromium may prefix 32-byte SHA256 hash before the cookie value.
    let value = if plain.len() > 32 {
        String::from_utf8_lossy(&plain[32..]).trim().to_string()
    } else {
        String::from_utf8_lossy(&plain).trim().to_string()
    };
    if value.len() >= 8 && !value.contains('\0') {
        Some(value)
    } else {
        None
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn pbkdf2_key_hex(password: &str) -> Option<String> {
    // Prefer openssl kdf; fall back to python (hashlib) when openssl is too old.
    let out = Command::new("openssl")
        .args([
            "kdf",
            "-keylen",
            "16",
            "-kdfopt",
            "digest:SHA1",
            "-kdfopt",
            &format!("pass:{password}"),
            "-kdfopt",
            "salt:saltysalt",
            "-kdfopt",
            "iter:1",
            "PBKDF2",
        ])
        .output()
        .ok();
    if let Some(out) = out {
        if out.status.success() {
            let hex = String::from_utf8_lossy(&out.stdout)
                .chars()
                .filter(|c| c.is_ascii_hexdigit())
                .collect::<String>()
                .to_lowercase();
            if hex.len() == 32 {
                return Some(hex);
            }
        }
    }
    let py = Command::new("python3")
        .args([
            "-c",
            "import hashlib,sys; print(hashlib.pbkdf2_hmac('sha1', sys.argv[1].encode(), b'saltysalt', 1, 16).hex())",
            password,
        ])
        .output()
        .ok()?;
    if !py.status.success() {
        return None;
    }
    let hex = String::from_utf8_lossy(&py.stdout).trim().to_lowercase();
    if hex.len() == 32 {
        Some(hex)
    } else {
        None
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
            // The import is a one-time hop. Later starts use the shared session or the PIN.
            return (existing, None);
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
            "Imported bf_shop_gate from Electron Cookies DB (plaintext / Linux OSCrypt / macOS Keychain / Windows DPAPI).".into()
        } else if db_found {
            format!(
                "Electron cookie DB found but gate import failed (encrypted blob / keyring). Unlock once on {SHOP_BASE}/unlock or keep Electron."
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

    #[test]
    fn local_state_climb_from_partition_cookies() {
        let fake = PathBuf::from(
            "/tmp/blackforest-tools/Partitions/shop/Network/Cookies",
        );
        // No real file — climb helper still returns None without panic.
        assert!(find_local_state_near_cookies(&fake).is_none());
    }
}
