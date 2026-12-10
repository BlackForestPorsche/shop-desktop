//! Read-only LabelWriter detect helpers (PPD media + USB roll probe).
//! Never calls `lp` / never prints paper. Mirrors labels/shared/detect.mjs + media.mjs.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const QUEUE: &str = "LabelWriter550";

/// FALLBACK_MEDIA from labels/shared/media.mjs — Print UI needs `sizes[]` with sku/dims.
pub const FALLBACK_MEDIA: &[(&str, &str, &str, f64, f64, [f64; 4])] = &[
    ("w79h252", "30252", "30252 Address", 79.0, 252.0, [4.32, 4.32, 76.08, 235.44]),
    ("w79h252.1", "30320", "30320 Address", 79.0, 252.0, [4.32, 4.32, 76.08, 235.44]),
    ("w54h144.1", "30330", "30330 Return Address", 54.0, 144.0, [4.08, 4.32, 51.12, 127.68]),
    ("w102h252", "30321", "30321 Large Address", 102.0, 251.0, [4.32, 3.84, 98.4, 234.48]),
    ("w154h286", "30323", "30323 Shipping", 154.0, 286.0, [4.32, 4.32, 150.24, 270.48]),
    ("w167h288", "30256", "30256 Large Shipping", 167.0, 288.0, [4.08, 4.32, 163.68, 271.2]),
    ("w57h248", "30327", "30327 File Folder", 57.0, 248.0, [0.0, 4.32, 53.52, 231.6]),
    ("w72h72.1", "30332", "30332 1 in x 1 in", 72.0, 72.0, [4.08, 4.32, 69.12, 64.8]),
    ("w162h90.1", "30334", "30334 2-1/4 in x 1-1/4 in", 162.0, 90.0, [2.88, 4.32, 159.12, 85.68]),
    ("w72h154.1", "30336", "30336 1 in x 2-1/8 in", 72.0, 154.0, [4.08, 4.32, 69.12, 146.64]),
    ("w154h198.1", "30324", "30324 Large", 154.0, 198.0, [2.88, 4.32, 150.24, 182.16]),
    ("w167h288.2", "30857", "30857 Badge Label", 167.0, 288.0, [4.08, 4.32, 163.68, 271.2]),
    ("w176h292", "30856", "30856 Badge Card", 176.0, 292.0, [0.0, 4.32, 161.28, 264.72]),
    ("w71h144", "30373", "30373 Price Tag", 71.0, 144.0, [0.0, 85.44, 67.44, 139.68]),
    ("w144h252", "30374", "30374 Appointment Card", 144.0, 252.0, [8.64, 4.32, 141.12, 225.12]),
    ("w167h539", "99019", "99019 Large Lever Arch", 167.0, 539.0, [4.08, 4.32, 163.68, 522.72]),
    ("w102h252.1", "99012", "99012 Large Address", 102.0, 252.0, [4.32, 4.32, 98.4, 234.96]),
];

#[derive(Debug, Clone, PartialEq)]
pub struct MediaSize {
    pub key: String,
    pub sku: String,
    pub name: String,
    pub width_pt: f64,
    pub height_pt: f64,
    pub imageable: Option<[f64; 4]>,
}

impl MediaSize {
    pub fn to_json(&self) -> Value {
        json!({
            "key": self.key,
            "sku": self.sku,
            "name": self.name,
            "widthPt": self.width_pt,
            "heightPt": self.height_pt,
            "imageable": self.imageable,
        })
    }
}

fn fallback_media() -> Vec<MediaSize> {
    FALLBACK_MEDIA
        .iter()
        .map(|(key, sku, name, w, h, imageable)| MediaSize {
            key: (*key).to_string(),
            sku: (*sku).to_string(),
            name: (*name).to_string(),
            width_pt: *w,
            height_pt: *h,
            imageable: Some(*imageable),
        })
        .collect()
}

fn fallback_imageable(key: &str) -> Option<[f64; 4]> {
    FALLBACK_MEDIA
        .iter()
        .find(|(k, ..)| *k == key)
        .map(|(.., imageable)| *imageable)
}

/// Parse DYMO LW5xx PPD `*PageSize` + `*ImageableArea` lines (labels/shared/media.mjs).
pub fn parse_ppd(text: &str) -> Vec<MediaSize> {
    let mut areas: std::collections::HashMap<String, [f64; 4]> = std::collections::HashMap::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("*ImageableArea ") {
            // *ImageableArea KEY/Label: "llx lly urx ury"
            let (key_part, vals) = match rest.split_once(':') {
                Some(pair) => pair,
                None => continue,
            };
            let key = key_part.split('/').next().unwrap_or("").trim();
            if key.is_empty() {
                continue;
            }
            let nums: Vec<f64> = vals
                .trim()
                .trim_matches('"')
                .split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect();
            if nums.len() == 4 {
                areas.insert(key.to_string(), [nums[0], nums[1], nums[2], nums[3]]);
            }
        }
    }

    let mut media = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines() {
        let t = line.trim();
        // *PageSize KEY/Label: "<</PageSize[w h] ...
        if !t.starts_with("*PageSize ") {
            continue;
        }
        let rest = &t["*PageSize ".len()..];
        let (key_label, rhs) = match rest.split_once(':') {
            Some(pair) => pair,
            None => continue,
        };
        let mut parts = key_label.splitn(2, '/');
        let key = parts.next().unwrap_or("").trim();
        let name = parts.next().unwrap_or("").trim();
        if key.is_empty() || !seen.insert(key.to_string()) {
            continue;
        }
        let page = rhs
            .find("[")
            .and_then(|i| rhs[i + 1..].find(']').map(|j| &rhs[i + 1..i + 1 + j]))
            .unwrap_or("");
        let dims: Vec<f64> = page
            .split_whitespace()
            .filter_map(|n| n.parse().ok())
            .collect();
        if dims.len() < 2 {
            continue;
        }
        let sku = name
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>();
        let sku = if sku.len() >= 4 {
            sku
        } else {
            String::new()
        };
        let imageable = areas.get(key).copied().or_else(|| fallback_imageable(key));
        media.push(MediaSize {
            key: key.to_string(),
            sku,
            name: name.to_string(),
            width_pt: dims[0],
            height_pt: dims[1],
            imageable,
        });
    }
    media
}

fn ppd_candidates(queue: &str) -> Vec<PathBuf> {
    let lower = queue.to_ascii_lowercase();
    vec![
        PathBuf::from(format!("/etc/cups/ppd/{queue}.ppd")),
        PathBuf::from(format!("/etc/cups/ppd/{lower}.ppd")),
        PathBuf::from("/etc/cups/ppd/LabelWriter-550.ppd"),
        PathBuf::from("/etc/cups/ppd/labelwriter-550.ppd"),
        PathBuf::from("/usr/share/cups/model/dymo/lw550.ppd"),
    ]
}

/// Load media from CUPS PPD candidates; fall back to Electron FALLBACK_MEDIA.
pub fn load_media() -> (Vec<MediaSize>, Option<String>) {
    for path in ppd_candidates(QUEUE) {
        if let Ok(text) = fs::read_to_string(&path) {
            let parsed = parse_ppd(&text);
            if !parsed.is_empty() {
                return (parsed, Some(path.display().to_string()));
            }
        }
    }
    (fallback_media(), None)
}

pub fn media_by_sku<'a>(list: &'a [MediaSize], sku: &str) -> Option<&'a MediaSize> {
    let clean = sku.replace('\0', "").trim().to_string();
    if clean.is_empty() {
        return None;
    }
    list.iter()
        .find(|m| !m.sku.is_empty() && (clean == m.sku || clean.contains(&m.sku)))
        .or_else(|| {
            list.iter()
                .find(|m| !m.sku.is_empty() && m.name.starts_with(&clean))
        })
}

fn bay_label(code: u8) -> &'static str {
    match code {
        0 => "Roll not read yet",
        1 => "Cover open",
        2 => "No roll",
        3 => "Roll not seated",
        4 => "Reading the roll",
        5 => "Roll empty",
        6 => "Roll almost out",
        7 => "Roll low",
        8 => "Roll in",
        9 => "Label jam",
        10 => "Not a genuine DYMO roll",
        _ => "Roll status unknown",
    }
}

/// 32-byte LabelWriter 550 status reply (ESC A).
pub fn parse_status(buf: &[u8]) -> Option<Value> {
    if buf.len() < 32 {
        return None;
    }
    let sku = String::from_utf8_lossy(&buf[11..23])
        .replace('\0', "")
        .trim()
        .to_string();
    let bay = buf[10];
    let remaining = u16::from_le_bytes([buf[27], buf[28]]);
    let error_id = u32::from_le_bytes([buf[23], buf[24], buf[25], buf[26]]);
    Some(json!({
        "head": buf[0],
        "sku": sku,
        "bay": bay,
        "bayLabel": bay_label(bay),
        "remaining": remaining,
        "errorId": error_id,
        "density": buf[9],
    }))
}

/// ESC U NFC dump. Length fields are tenths of a millimetre.
pub fn parse_sku_dump(buf: &[u8]) -> Option<Value> {
    if buf.len() < 44 {
        return None;
    }
    let magic = u16::from_le_bytes([buf[0], buf[1]]);
    if magic != 0xcab6 {
        return None;
    }
    let sku = String::from_utf8_lossy(&buf[8..20])
        .replace('\0', "")
        .trim()
        .to_string();
    let length_mm = u16::from_le_bytes([buf[40], buf[41]]) as f64 / 10.0;
    let width_mm = u16::from_le_bytes([buf[42], buf[43]]) as f64 / 10.0;
    if !(width_mm > 0.0 && length_mm > 0.0) {
        return None;
    }
    Some(json!({ "sku": sku, "widthMm": width_mm, "lengthMm": length_mm }))
}

fn lp_nodes() -> Vec<PathBuf> {
    let dir = Path::new("/dev/usb");
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if s.starts_with("lp") && s.chars().skip(2).all(|c| c.is_ascii_digit()) {
            out.push(entry.path());
        }
    }
    out.sort();
    out
}

#[derive(Debug, Clone)]
pub struct RollProbe {
    pub status: Option<Value>,
    pub dump: Option<Value>,
    pub device: String,
    pub error: Option<String>,
    pub manual: bool,
}

/// Read-only USB roll probe. Never queues print jobs. Windows → manual (Electron parity).
pub fn read_roll() -> RollProbe {
    if cfg!(windows) {
        return RollProbe {
            status: None,
            dump: None,
            device: String::new(),
            error: None,
            manual: true,
        };
    }
    let nodes = lp_nodes();
    for path in &nodes {
        match probe_node(path) {
            Ok(found) => {
                if found.status.is_some() {
                    return found;
                }
            }
            Err(code) if code == "EBUSY" || code == "EACCES" || code == "EPERM" => {
                return RollProbe {
                    status: None,
                    dump: None,
                    device: path.display().to_string(),
                    error: Some(code.to_string()),
                    manual: false,
                };
            }
            Err(_) => {}
        }
    }
    RollProbe {
        status: None,
        dump: None,
        device: nodes
            .first()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        error: if nodes.is_empty() {
            Some("nodevice".into())
        } else {
            None
        },
        manual: false,
    }
}

#[cfg(unix)]
fn probe_node(path: &Path) -> Result<RollProbe, String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    // Linux 2048 / macOS 4 — avoid a libc crate dep just for O_NONBLOCK.
    #[cfg(target_os = "linux")]
    const O_NONBLOCK: i32 = 0o4000;
    #[cfg(not(target_os = "linux"))]
    const O_NONBLOCK: i32 = 0x0004;

    let mut fh = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(O_NONBLOCK)
        .open(path)
        .map_err(|e| e.raw_os_error().map(format_errno).unwrap_or_else(|| e.to_string()))?;

    fh.write_all(&[0x1b, 0x41, 0x00])
        .map_err(|e| e.raw_os_error().map(format_errno).unwrap_or_else(|| e.to_string()))?;
    let status_raw = read_reply(&mut fh, 32);
    let status = status_raw.as_deref().and_then(parse_status);
    let mut dump = None;
    if status
        .as_ref()
        .and_then(|s| s.get("sku"))
        .and_then(|v| v.as_str())
        .map(|s| !s.is_empty())
        .unwrap_or(false)
    {
        let _ = fh.write_all(&[0x1b, 0x55]);
        if let Some(raw) = read_reply(&mut fh, 64) {
            dump = parse_sku_dump(&raw);
        }
    }
    Ok(RollProbe {
        status,
        dump,
        device: path.display().to_string(),
        error: None,
        manual: false,
    })
}

#[cfg(not(unix))]
fn probe_node(_path: &Path) -> Result<RollProbe, String> {
    Err("unsupported".into())
}

#[cfg(unix)]
fn read_reply(fh: &mut fs::File, size: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::time::{Duration, Instant};
    let mut buf = vec![0u8; size];
    let started = Instant::now();
    let mut filled = 0usize;
    while filled < size && started.elapsed() < Duration::from_millis(700) {
        match fh.read(&mut buf[filled..]) {
            Ok(0) => std::thread::sleep(Duration::from_millis(40)),
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => break,
        }
    }
    if filled > 0 {
        buf.truncate(filled);
        Some(buf)
    } else {
        None
    }
}

fn format_errno(code: i32) -> String {
    match code {
        11 | 35 => "EAGAIN".into(), // EAGAIN / EWOULDBLOCK vary
        16 => "EBUSY".into(),
        13 => "EACCES".into(),
        1 => "EPERM".into(),
        other => format!("errno_{other}"),
    }
}

/// Electron-parity `/api/printer` body enrichment from PPD + optional USB roll.
pub fn describe_media_and_roll(
    queue_name: &str,
    queue_present: bool,
    state: &str,
    uri: &str,
    queue_message: &str,
) -> Value {
    let (media, ppd) = load_media();
    let roll = read_roll();
    let sku = roll
        .status
        .as_ref()
        .and_then(|s| s.get("sku"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            roll.dump
                .as_ref()
                .and_then(|d| d.get("sku"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("")
        .to_string();
    let matched = media_by_sku(&media, &sku);
    let mut roll_info = Value::Null;
    if let (Some(matched), Some(status)) = (matched, roll.status.as_ref()) {
        let bay = status.get("bay").and_then(|b| b.as_u64()).unwrap_or(0);
        if bay != 2 && bay != 5 {
            roll_info = json!({
                "sku": if matched.sku.is_empty() { sku.clone() } else { matched.sku.clone() },
                "key": matched.key,
                "name": matched.name,
                "widthPt": matched.width_pt,
                "heightPt": matched.height_pt,
                "imageable": matched.imageable,
                "remaining": status.get("remaining"),
                "bay": bay,
                "bayLabel": status.get("bayLabel"),
                "source": "printer",
            });
        }
    }
    let roll_probe = if roll.manual { "manual" } else { "usb" };
    let message = if !roll_info.is_null() {
        let name = roll_info["name"].as_str().unwrap_or("Roll");
        match roll_info.get("remaining").and_then(|r| r.as_u64()) {
            Some(n) if n > 0 => format!("{name} · {n} left"),
            _ => name.to_string(),
        }
    } else if let Some(status) = roll.status.as_ref() {
        status
            .get("bayLabel")
            .and_then(|v| v.as_str())
            .unwrap_or(queue_message)
            .to_string()
    } else if roll.manual && queue_present && state == "idle" {
        format!("{queue_message} · Pick the loaded label size below — Print does not need a roll read.")
    } else {
        queue_message.to_string()
    };

    let sizes: Vec<Value> = media.iter().map(|m| m.to_json()).collect();
    json!({
        "queue": queue_name,
        "ppd": ppd.unwrap_or_default(),
        "queuePresent": queue_present,
        "state": state,
        "uri": uri,
        "message": message,
        "roll": roll_info,
        "rollProbe": roll_probe,
        "usb": roll.device,
        "usbError": roll.error.unwrap_or_default(),
        "sizes": sizes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_PPD: &str = r#"
*PageSize w79h252/30252 Address: "<</PageSize[79 252]/ImagingBBox null>>setpagedevice"
*ImageableArea w79h252/30252 Address: "4.32 4.32 76.08 235.44"
*PageSize w154h286/30323 Shipping: "<</PageSize[154 286]/ImagingBBox null>>setpagedevice"
*ImageableArea w154h286/30323 Shipping: "4.32 4.32 150.24 270.48"
"#;

    #[test]
    fn parse_ppd_reads_pagesize_and_imageable() {
        let media = parse_ppd(FIXTURE_PPD);
        assert_eq!(media.len(), 2);
        assert_eq!(media[0].key, "w79h252");
        assert_eq!(media[0].sku, "30252");
        assert_eq!(media[0].width_pt, 79.0);
        assert_eq!(media[0].imageable, Some([4.32, 4.32, 76.08, 235.44]));
        assert_eq!(media[1].key, "w154h286");
        assert_eq!(media[1].sku, "30323");
    }

    #[test]
    fn media_by_sku_matches_exact_and_prefix() {
        let media = parse_ppd(FIXTURE_PPD);
        assert_eq!(media_by_sku(&media, "30252").unwrap().key, "w79h252");
        assert_eq!(media_by_sku(&media, "30252X").unwrap().key, "w79h252");
        assert!(media_by_sku(&media, "").is_none());
    }

    #[test]
    fn parse_status_32_byte_reply() {
        let mut buf = vec![0u8; 32];
        buf[0] = 0x1b;
        buf[9] = 3;
        buf[10] = 8; // Roll in
        buf[11..16].copy_from_slice(b"30252");
        buf[27] = 42;
        buf[28] = 0;
        let status = parse_status(&buf).unwrap();
        assert_eq!(status["sku"], "30252");
        assert_eq!(status["bay"], 8);
        assert_eq!(status["bayLabel"], "Roll in");
        assert_eq!(status["remaining"], 42);
    }

    #[test]
    fn parse_sku_dump_magic() {
        let mut buf = vec![0u8; 44];
        buf[0] = 0xb6;
        buf[1] = 0xca;
        buf[8..13].copy_from_slice(b"30323");
        buf[40] = 100; // 10.0 mm
        buf[41] = 0;
        buf[42] = 50; // 5.0 mm
        buf[43] = 0;
        let dump = parse_sku_dump(&buf).unwrap();
        assert_eq!(dump["sku"], "30323");
        assert_eq!(dump["lengthMm"], 10.0);
        assert_eq!(dump["widthMm"], 5.0);
    }

    #[test]
    fn fallback_media_nonempty() {
        let (media, ppd) = (fallback_media(), None::<String>);
        assert_eq!(media.len(), FALLBACK_MEDIA.len());
        assert!(ppd.is_none());
        assert_eq!(media[0].key, "w79h252");
    }
}
