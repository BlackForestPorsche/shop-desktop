//! Best-effort Electron → Tauri pirate localStorage migration.
//!
//! Chromium `Local Storage/leveldb` holds `bf-tools-pirate-v1` (JSON save) and
//! optionally `bf-tools-pirate-sound`. We do **not** depend on a LevelDB crate —
//! scan LOG/LDB/SST files for the key + adjacent JSON (UTF-8 or UTF-16LE).
//! Never logs save contents (doubloons / scores).

use crate::migrate_login::electron_userdata_candidates;
use crate::session::session_dir;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const SAVE_KEY: &str = "bf-tools-pirate-v1";
const SOUND_KEY: &str = "bf-tools-pirate-sound";
const IMPORT_NAME: &str = "pirate-save-import.json";
const MARKER: &str = "tauri-pirate-migrated.json";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PirateImport {
    pub save: Option<Value>,
    pub sound: Option<String>,
    pub source: String,
}

fn import_path() -> PathBuf {
    session_dir().join(IMPORT_NAME)
}

fn marker_path() -> PathBuf {
    session_dir().join(MARKER)
}

fn local_storage_dirs_for_root(root: &Path) -> Vec<PathBuf> {
    vec![
        root.join("Partitions/shop/Local Storage/leveldb"),
        root.join("Local Storage/leveldb"),
    ]
}

fn local_storage_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    // Overnight/dry soak: point at a fixture Electron userdata tree.
    if let Ok(fixture) = std::env::var("BF_PIRATE_FIXTURE_ROOT") {
        let trimmed = fixture.trim();
        if !trimmed.is_empty() {
            out.extend(local_storage_dirs_for_root(Path::new(trimmed)));
            return out;
        }
    }
    for root in electron_userdata_candidates() {
        out.extend(local_storage_dirs_for_root(&root));
    }
    out
}

/// Dry soak / tests: scan one Electron userdata root (no Cap’n, no network).
/// When `write_session_files` is true, writes import + marker under session_dir.
pub fn import_from_userdata_root(root: &Path, write_session_files: bool) -> PirateImport {
    let mut found_save = None;
    let mut found_sound = None;
    let mut source = "not-found".to_string();
    for dir in local_storage_dirs_for_root(root) {
        if !dir.is_dir() {
            continue;
        }
        let (save, sound) = scan_dir(&dir);
        if save.is_some() || sound.is_some() {
            source = dir.display().to_string();
            found_save = save;
            found_sound = sound;
            break;
        }
    }
    let record = PirateImport {
        save: found_save,
        sound: found_sound,
        source,
    };
    if write_session_files {
        let _ = fs::create_dir_all(session_dir());
        if let Ok(text) = serde_json::to_string_pretty(&record) {
            let _ = fs::write(import_path(), text);
        }
        let marker = serde_json::json!({
            "migratedAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "hadSave": record.save.is_some(),
            "hadSound": record.sound.is_some(),
        });
        if let Ok(text) = serde_json::to_string_pretty(&marker) {
            let _ = fs::write(marker_path(), text);
        }
    }
    record
}

fn decode_utf16le_lossy(bytes: &[u8]) -> String {
    let mut chars = Vec::new();
    let mut i = 0;
    while i + 1 < bytes.len() {
        let u = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        if let Some(c) = char::from_u32(u as u32) {
            if c == '\0' {
                break;
            }
            chars.push(c);
        }
        i += 2;
    }
    chars.into_iter().collect()
}

fn extract_json_object(s: &str) -> Option<String> {
    let start = s.find('{')?;
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escape = false;
    for (i, &b) in bytes[start..].iter().enumerate() {
        if in_str {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    let end = start + i + 1;
                    let candidate = &s[start..end];
                    if serde_json::from_str::<Value>(candidate).is_ok() {
                        return Some(candidate.to_string());
                    }
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

fn looks_like_save(v: &Value) -> bool {
    let obj = match v.as_object() {
        Some(o) => o,
        None => return false,
    };
    // idle-combat normalizeSave fields — at least one progression key.
    obj.contains_key("best")
        || obj.contains_key("doubloons")
        || obj.contains_key("hull")
        || obj.contains_key("runs")
        || obj.contains_key("perms")
}

fn utf16le_key_bytes(key: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(key.len() * 2);
    for b in key.bytes() {
        out.push(b);
        out.push(0);
    }
    out
}

fn try_parse_save_near(slice: &[u8]) -> Option<Value> {
    if let Ok(text) = std::str::from_utf8(slice) {
        if let Some(json) = extract_json_object(text) {
            if let Ok(v) = serde_json::from_str::<Value>(&json) {
                if looks_like_save(&v) {
                    return Some(v);
                }
            }
        }
    }
    let u16text = decode_utf16le_lossy(slice);
    if let Some(json) = extract_json_object(&u16text) {
        if let Ok(v) = serde_json::from_str::<Value>(&json) {
            if looks_like_save(&v) {
                return Some(v);
            }
        }
    }
    None
}

/// Scan raw LevelDB file bytes for pirate save JSON near SAVE_KEY.
pub fn scan_bytes_for_pirate_save(bytes: &[u8]) -> Option<Value> {
    let key8 = SAVE_KEY.as_bytes();
    let key16 = utf16le_key_bytes(SAVE_KEY);
    for (key, step) in [(key8, key8.len()), (key16.as_slice(), key16.len())] {
        let mut idx = 0;
        while idx < bytes.len() {
            let Some(rel) = bytes[idx..].windows(key.len()).position(|w| w == key) else {
                break;
            };
            let at = idx + rel;
            let window_end = (at + key.len() + 8_192).min(bytes.len());
            if let Some(v) = try_parse_save_near(&bytes[at..window_end]) {
                return Some(v);
            }
            idx = at + step;
        }
    }
    None
}

fn scan_bytes_for_sound(bytes: &[u8]) -> Option<String> {
    let key = SOUND_KEY.as_bytes();
    let mut idx = 0;
    while let Some(rel) = bytes[idx..]
        .windows(key.len())
        .position(|w| w == key)
    {
        let at = idx + rel;
        let window_end = (at + key.len() + 64).min(bytes.len());
        let slice = &bytes[at..window_end];
        for text in [
            std::str::from_utf8(slice).ok().map(|s| s.to_string()),
            Some(decode_utf16le_lossy(slice)),
        ]
        .into_iter()
        .flatten()
        {
            if text.contains("off") {
                return Some("off".into());
            }
            if text.contains("on") {
                return Some("on".into());
            }
        }
        idx = at + key.len();
        if idx >= bytes.len() {
            break;
        }
    }
    None
}

fn scan_dir(dir: &Path) -> (Option<Value>, Option<String>) {
    let mut save = None;
    let mut sound = None;
    let Ok(entries) = fs::read_dir(dir) else {
        return (None, None);
    };
    for ent in entries.flatten() {
        let path = ent.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        // LevelDB: LOG, *.ldb, *.sst, CURRENT, MANIFEST-* — skip CURRENT/LOCK/MANIFEST size noise
        if !(name == "log"
            || name.ends_with(".ldb")
            || name.ends_with(".sst")
            || name.starts_with("manifest"))
        {
            continue;
        }
        let Ok(meta) = ent.metadata() else { continue };
        if meta.len() > 32 * 1024 * 1024 {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        if save.is_none() {
            save = scan_bytes_for_pirate_save(&bytes);
        }
        if sound.is_none() {
            sound = scan_bytes_for_sound(&bytes);
        }
        if save.is_some() && sound.is_some() {
            break;
        }
    }
    (save, sound)
}

/// Run once per desk (marker). Writes `pirate-save-import.json` when found.
pub fn ensure_pirate_migration() -> PirateImport {
    if let Ok(text) = fs::read_to_string(import_path()) {
        if let Ok(existing) = serde_json::from_str::<PirateImport>(&text) {
            return existing;
        }
    }
    if marker_path().is_file() && !import_path().is_file() {
        return PirateImport {
            save: None,
            sound: None,
            source: "already-migrated-empty".into(),
        };
    }

    let mut found_save = None;
    let mut found_sound = None;
    let mut source = "not-found".to_string();
    for dir in local_storage_dirs() {
        if !dir.is_dir() {
            continue;
        }
        let (save, sound) = scan_dir(&dir);
        if save.is_some() || sound.is_some() {
            source = dir.display().to_string();
            found_save = save;
            found_sound = sound;
            break;
        }
    }

    let record = PirateImport {
        save: found_save,
        sound: found_sound,
        source,
    };
    let _ = fs::create_dir_all(session_dir());
    if let Ok(text) = serde_json::to_string_pretty(&record) {
        let _ = fs::write(import_path(), text);
    }
    let marker = serde_json::json!({
        "migratedAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "hadSave": record.save.is_some(),
        "hadSound": record.sound.is_some(),
        // Never echo save body into marker.
    });
    if let Ok(text) = serde_json::to_string_pretty(&marker) {
        let _ = fs::write(marker_path(), text);
    }
    crate::crash_log::info(format!(
        "pirate migration had_save={} had_sound={} source={}",
        record.save.is_some(),
        record.sound.is_some(),
        if record.save.is_some() || record.sound.is_some() {
            "electron-localstorage"
        } else {
            "none"
        }
    ));
    record
}

pub fn read_pirate_import() -> PirateImport {
    if let Ok(text) = fs::read_to_string(import_path()) {
        if let Ok(existing) = serde_json::from_str::<PirateImport>(&text) {
            return existing;
        }
    }
    ensure_pirate_migration()
}

pub fn pirate_import_payload() -> serde_json::Value {
    let imp = read_pirate_import();
    serde_json::json!({
        "save": imp.save,
        "sound": imp.sound,
        "ok": imp.save.is_some() || imp.sound.is_some(),
        // Omit full filesystem path from WebView — only a coarse tag.
        "source": if imp.save.is_some() || imp.sound.is_some() {
            "electron-localstorage"
        } else {
            "none"
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_utf8_blob_for_save() {
        let mut blob = Vec::new();
        blob.extend_from_slice(b"noise");
        blob.extend_from_slice(SAVE_KEY.as_bytes());
        blob.extend_from_slice(br#"{"best":12,"doubloons":3,"hull":1,"runs":2}"#);
        blob.extend_from_slice(b"tail");
        let v = scan_bytes_for_pirate_save(&blob).expect("save");
        assert_eq!(v["best"], 12);
        assert_eq!(v["doubloons"], 3);
    }

    #[test]
    fn scans_utf16le_blob_for_save() {
        let json = r#"{"best":99,"doubloons":1,"hull":0,"runs":5}"#;
        let mut blob = Vec::new();
        for b in SAVE_KEY.bytes() {
            blob.push(b);
            blob.push(0);
        }
        for b in json.bytes() {
            blob.push(b);
            blob.push(0);
        }
        let v = scan_bytes_for_pirate_save(&blob).expect("utf16 save");
        assert_eq!(v["best"], 99);
    }

    #[test]
    fn rejects_non_save_json() {
        let mut blob = Vec::new();
        blob.extend_from_slice(SAVE_KEY.as_bytes());
        blob.extend_from_slice(br#"{"foo":1}"#);
        assert!(scan_bytes_for_pirate_save(&blob).is_none());
    }

    #[test]
    fn fixture_userdata_root_imports_without_echoing_save() {
        let _guard = crate::session::test_env_lock();
        let electron = tempfile::tempdir().unwrap();
        let session = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", session.path());
        let leveldb = electron
            .path()
            .join("Partitions/shop/Local Storage/leveldb");
        fs::create_dir_all(&leveldb).unwrap();
        let mut blob = Vec::new();
        blob.extend_from_slice(SAVE_KEY.as_bytes());
        blob.extend_from_slice(br#"{"best":7,"doubloons":2,"hull":1,"runs":3}"#);
        blob.extend_from_slice(SOUND_KEY.as_bytes());
        blob.extend_from_slice(b"on");
        fs::write(leveldb.join("LOG"), &blob).unwrap();

        let record = import_from_userdata_root(electron.path(), true);
        assert!(record.save.is_some());
        assert_eq!(record.sound.as_deref(), Some("on"));
        assert!(import_path().is_file());
        assert!(marker_path().is_file());
        let marker_text = fs::read_to_string(marker_path()).unwrap();
        assert!(marker_text.contains("\"hadSave\": true"));
        assert!(!marker_text.contains("doubloons"));
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }
}
