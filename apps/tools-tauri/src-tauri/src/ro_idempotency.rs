//! Remember RO numbers that already auto-printed (24h) so Create retries
//! do not burn a second LabelWriter label. Parity with Node `ro-idempotency.mjs`.

use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TTL_SECS: u64 = 24 * 60 * 60;

fn store_path() -> PathBuf {
    crate::session::session_dir().join("labels-data").join("ro-prints.json")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn load() -> Value {
    match fs::read_to_string(store_path()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| json!({ "prints": {} })),
        Err(_) => json!({ "prints": {} }),
    }
}

fn save(doc: &Value) {
    let path = store_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, doc.to_string());
}

fn prune(prints: &mut serde_json::Map<String, Value>) {
    let cutoff = now_ms().saturating_sub(Duration::from_secs(TTL_SECS).as_millis() as u64);
    prints.retain(|_, entry| {
        entry
            .get("atMs")
            .and_then(|v| v.as_u64())
            .map(|at| at >= cutoff)
            .unwrap_or(false)
    });
}

pub fn has(ro_number: &str) -> bool {
    let key = ro_number.trim();
    if key.is_empty() {
        return false;
    }
    let mut doc = load();
    let found = {
        let Some(obj) = doc.get_mut("prints").and_then(|v| v.as_object_mut()) else {
            return false;
        };
        prune(obj);
        obj.contains_key(key)
    };
    save(&doc);
    found
}

pub fn mark(ro_number: &str, last_name: &str, model: &str) {
    let key = ro_number.trim();
    if key.is_empty() {
        return;
    }
    let mut doc = load();
    if doc.get("prints").and_then(|v| v.as_object()).is_none() {
        doc["prints"] = json!({});
    }
    let Some(obj) = doc.get_mut("prints").and_then(|v| v.as_object_mut()) else {
        return;
    };
    prune(obj);
    obj.insert(
        key.to_string(),
        json!({
            "atMs": now_ms(),
            "lastName": last_name.chars().take(40).collect::<String>(),
            "model": model.chars().take(32).collect::<String>(),
        }),
    );
    save(&doc);
}
