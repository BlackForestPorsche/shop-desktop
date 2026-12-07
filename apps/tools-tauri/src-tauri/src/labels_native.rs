//! In-app Rust silent LabelWriter print helpers (Linux CUPS `lp`).
//!
//! Goal: replace the always-on Node `labels/server.mjs` helper with in-process
//! Rust. Today Tools still **embeds** Node Labels for the full HTTP API
//! (`/api/print`, `/api/print-ro`, CORS, RO PDF). These helpers are the first
//! native print path — call from a future in-process Labels HTTP, or tests
//! against a real LabelWriter 550 + page sizes.
//!
//! Never changes the OS default printer (HP9130e stays default).

use std::path::{Path, PathBuf};
use std::process::Command;

pub const QUEUE_HINT: &str = "LabelWriter550";

/// Prefer LABELS_PRINTER, then exact LabelWriter550, then any LabelWriter/DYMO queue.
pub fn cups_queue_name() -> Option<String> {
    if let Ok(forced) = std::env::var("LABELS_PRINTER") {
        let t = forced.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let output = Command::new("lpstat").arg("-a").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut queues: Vec<String> = text
        .lines()
        .filter_map(|line| line.split_whitespace().next().map(|s| s.to_string()))
        .collect();
    if queues.is_empty() {
        return None;
    }
    if let Some(exact) = queues.iter().find(|q| q.eq_ignore_ascii_case(QUEUE_HINT)) {
        return Some(exact.clone());
    }
    if let Some(hit) = queues.iter().find(|q| {
        let l = q.to_lowercase();
        l.contains("labelwriter") || l.contains("dymo")
    }) {
        return Some(hit.clone());
    }
    let _ = &mut queues;
    None
}

/// Silent PDF print via CUPS — does **not** set the OS default printer.
pub fn send_pdf_to_queue(
    pdf_path: &Path,
    queue: &str,
    page_key: &str,
) -> Result<String, String> {
    if !pdf_path.is_file() {
        return Err(format!("PDF missing: {}", pdf_path.display()));
    }
    let key = page_key.trim();
    if key.is_empty() {
        return Err("That label size is not on the 550.".into());
    }
    let status = Command::new("lp")
        .args([
            "-d",
            queue,
            "-o",
            &format!("PageSize={key}"),
            "-o",
            "PrintQuality=Graphics",
            "-n",
            "1",
        ])
        .arg(pdf_path)
        .status()
        .map_err(|e| format!("lp spawn failed: {e}"))?;
    if status.success() {
        Ok(format!("queued on {queue} page={key}"))
    } else {
        Err(format!("lp exited {:?}", status.code()))
    }
}

pub fn describe_native_status() -> String {
    match cups_queue_name() {
        Some(q) => format!(
            "native_cups=ready queue={q} (HTTP API still Node-embedded until RO/CORS parity)"
        ),
        None => "native_cups=no LabelWriter/DYMO queue (HTTP API still Node-embedded)".into(),
    }
}

pub fn tmp_pdf_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("bf-labels-native-{name}.pdf"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_does_not_panic() {
        let _ = describe_native_status();
    }
}
