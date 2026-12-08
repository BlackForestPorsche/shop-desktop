//! Dry pirate import soak — fixture Electron Local Storage only.
//! Never prints save body (doubloons/scores). No Cap’n. No live paper.

use blackforest_tools_tauri_lib::migrate_pirate;
use serde_json::json;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn write_utf8_fixture(leveldb: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(leveldb)?;
    let mut blob = Vec::new();
    blob.extend_from_slice(b"bf-tools-pirate-v1");
    blob.extend_from_slice(br#"{"best":7,"doubloons":2,"hull":1,"runs":3,"perms":{}}"#);
    blob.extend_from_slice(b"bf-tools-pirate-sound");
    blob.extend_from_slice(b"on");
    fs::write(leveldb.join("LOG"), blob)
}

fn write_utf16_fixture(leveldb: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(leveldb)?;
    let key = "bf-tools-pirate-v1";
    let json = r#"{"best":99,"doubloons":1,"hull":0,"runs":5}"#;
    let mut blob = Vec::new();
    for b in key.bytes() {
        blob.push(b);
        blob.push(0);
    }
    for b in json.bytes() {
        blob.push(b);
        blob.push(0);
    }
    fs::write(leveldb.join("000003.ldb"), blob)
}

fn main() -> ExitCode {
    let out = env::var("BF_PIRATE_SOAK_OUT").unwrap_or_else(|_| {
        format!(
            "/tmp/bf-pirate-import-soak-{}.json",
            chrono_like_stamp()
        )
    });

    let tmp = env::temp_dir().join(format!("bf-pirate-soak-{}", std::process::id()));
    let electron = tmp.join("electron-userdata");
    let session = tmp.join("session");
    let _ = fs::create_dir_all(&session);
    env::set_var("BF_TOOLS_SESSION_DIR", &session);

    let utf8_dir = electron.join("Partitions/shop/Local Storage/leveldb");
    if let Err(err) = write_utf8_fixture(&utf8_dir) {
        eprintln!("pirate soak fixture utf8 failed: {err}");
        return ExitCode::from(2);
    }
    let utf8 = migrate_pirate::import_from_userdata_root(&electron, true);
    let utf8_ok = utf8.save.is_some();

    // Second tree: UTF-16LE blob under Local Storage (not Partitions).
    let electron16 = tmp.join("electron-userdata-utf16");
    let utf16_dir = electron16.join("Local Storage/leveldb");
    if let Err(err) = write_utf16_fixture(&utf16_dir) {
        eprintln!("pirate soak fixture utf16 failed: {err}");
        return ExitCode::from(2);
    }
    // Fresh session so marker/import from utf8 do not short-circuit.
    let session16 = tmp.join("session-utf16");
    let _ = fs::create_dir_all(&session16);
    env::set_var("BF_TOOLS_SESSION_DIR", &session16);
    let utf16 = migrate_pirate::import_from_userdata_root(&electron16, true);
    let utf16_ok = utf16.save.is_some();

    let summary = json!({
        "at": chrono_like_stamp_rfc3339(),
        "host": hostname(),
        "livePrint": false,
        "utf8": {
            "ok": utf8_ok,
            "hadSound": utf8.sound.is_some(),
            "sourceTag": if utf8_ok { "fixture-utf8" } else { "miss" },
        },
        "utf16": {
            "ok": utf16_ok,
            "hadSound": utf16.sound.is_some(),
            "sourceTag": if utf16_ok { "fixture-utf16" } else { "miss" },
        },
        "ok": utf8_ok && utf16_ok,
        "note": "Dry fixture soak only. Save body never printed. No Cap’n paper.",
    });

    if let Some(parent) = PathBuf::from(&out).parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(err) = fs::write(&out, format!("{summary}\n")) {
        eprintln!("pirate soak write failed: {err}");
        return ExitCode::from(2);
    }
    println!("{summary}");
    if utf8_ok && utf16_ok {
        eprintln!("Pirate import soak PASS → {out}");
        ExitCode::SUCCESS
    } else {
        eprintln!("Pirate import soak FAIL → {out}");
        ExitCode::from(1)
    }
}

fn chrono_like_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

fn chrono_like_stamp_rfc3339() -> String {
    // Prefer chrono if linked via lib; fall back to unix secs.
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn hostname() -> String {
    fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".into())
}
