//! In-app Rust silent LabelWriter print helpers (Linux CUPS `lp`).
//!
//! Goal: replace the always-on Node `labels/server.mjs` helper with in-process
//! Rust. Today Tools still **embeds** Node Labels for the full HTTP API
//! (`/api/print`, `/api/print-ro`, CORS, RO PDF). These helpers are the first
//! native print path — call from a future in-process Labels HTTP, or tests
//! against a real LabelWriter 550 + page sizes.
//!
//! Never changes the OS default printer (HP9130e stays default).

use crate::process_timeout::status_with_timeout;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const PRINT_TIMEOUT: Duration = Duration::from_secs(25);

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
/// `copies` is for single-page PDFs (ImageMagick fallback). Multi-page printpdf embeds N pages and should pass 1.
pub fn send_pdf_to_queue(
    pdf_path: &Path,
    queue: &str,
    page_key: &str,
    copies: u32,
) -> Result<String, String> {
    if !pdf_path.is_file() {
        return Err(format!("PDF missing: {}", pdf_path.display()));
    }
    let key = page_key.trim();
    if key.is_empty() {
        return Err("That label size is not on the 550.".into());
    }
    let n = copies.clamp(1, 20).to_string();
    let mut cmd = Command::new("lp");
    cmd.args([
        "-d",
        queue,
        "-o",
        &format!("PageSize={key}"),
        "-o",
        "PrintQuality=Graphics",
        "-n",
        &n,
    ])
    .arg(pdf_path);
    let status = status_with_timeout(&mut cmd, PRINT_TIMEOUT)
        .map_err(|e| format!("lp spawn/timeout: {e}"))?;
    if status.success() {
        Ok(format!("queued on {queue} page={key} copies={n}"))
    } else {
        Err(format!("lp exited {:?}", status.code()))
    }
}

/// Windows: silent PDF → LabelWriter/DYMO via SumatraPDF `-print-to` or shell PrintTo.
/// Never changes the Windows default printer.
pub fn send_pdf_windows(pdf_path: &Path, page_key: &str) -> Result<String, String> {
    if !pdf_path.is_file() {
        return Err(format!("PDF missing: {}", pdf_path.display()));
    }
    let _ = page_key;
    let printer = windows_printer_name().ok_or_else(|| {
        "No LabelWriter/DYMO printer is installed. Install the DYMO driver, or set LABELS_PRINTER."
            .to_string()
    })?;
    // Prefer SumatraPDF when present (same fallback order as Node Labels).
    let sumatra_candidates = [
        std::env::var("LABELS_SUMATRA").unwrap_or_default(),
        r"C:\Program Files\SumatraPDF\SumatraPDF.exe".into(),
        r"C:\Program Files (x86)\SumatraPDF\SumatraPDF.exe".into(),
    ];
    for cand in sumatra_candidates {
        let p = PathBuf::from(cand.trim());
        if p.is_file() {
            let mut cmd = Command::new(&p);
            cmd.args([
                "-print-to",
                &printer,
                "-silent",
                &pdf_path.to_string_lossy(),
            ]);
            match status_with_timeout(&mut cmd, PRINT_TIMEOUT) {
                Ok(status) if status.success() => {
                    return Ok(format!("sumatra printed to {printer}"));
                }
                Ok(_) => {}
                Err(err) => {
                    crate::crash_log::warn(format!("SumatraPDF timeout/fail: {err}"));
                }
            }
        }
    }
    // Shell PrintTo verb — Wait capped so a stuck PDF handler cannot freeze Labels forever.
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-Command",
        &format!(
            "$p = Start-Process -FilePath '{}' -Verb PrintTo -ArgumentList '{}' -WindowStyle Hidden -PassThru; if (-not $p.WaitForExit({})) {{ try {{ $p.Kill() }} catch {{}} ; exit 124 }}",
            pdf_path.display(),
            printer.replace('\'', "''"),
            PRINT_TIMEOUT.as_millis()
        ),
    ]);
    let status = status_with_timeout(&mut cmd, PRINT_TIMEOUT + Duration::from_secs(5))
        .map_err(|e| format!("PrintTo spawn/timeout: {e}"))?;
    if status.success() {
        Ok(format!("printto printed to {printer}"))
    } else {
        Err(format!(
            "Windows silent print failed (exit {:?}). Install SumatraPDF or a PrintTo PDF handler.",
            status.code()
        ))
    }
}

fn windows_printer_name() -> Option<String> {
    if let Ok(forced) = std::env::var("LABELS_PRINTER") {
        let t = forced.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_Printer | Select-Object -ExpandProperty Name",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let names: Vec<String> = text
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    names
        .iter()
        .find(|n| n.eq_ignore_ascii_case(QUEUE_HINT))
        .cloned()
        .or_else(|| {
            names
                .into_iter()
                .find(|n| {
                    let l = n.to_ascii_lowercase();
                    l.contains("labelwriter") || l.contains("dymo")
                })
        })
}

/// Platform silent print entry — CUPS on Unix, Sumatra/PrintTo on Windows.
pub fn send_pdf_silent(pdf_path: &Path, page_key: &str, copies: u32) -> Result<String, String> {
    if cfg!(windows) {
        let _ = copies; // Sumatra/PrintTo: multi-page PDF preferred; single-page repeats not wired.
        send_pdf_windows(pdf_path, page_key)
    } else {
        let queue = cups_queue_name().ok_or_else(|| {
            "No LabelWriter/DYMO CUPS queue is installed on this computer.".to_string()
        })?;
        send_pdf_to_queue(pdf_path, &queue, page_key, copies)
    }
}

pub fn describe_native_status() -> String {
    match cups_queue_name() {
        Some(q) => format!(
            "native_cups=ready queue={q} (in-process Labels HTTP + printpdf PNG Print; ImageMagick optional fallback)"
        ),
        None => {
            "native_cups=no LabelWriter/DYMO queue (in-process Labels HTTP still serves dry-run / Create RO PDF)"
                .into()
        }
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

    #[test]
    fn describe_does_not_claim_node_embedded() {
        let s = describe_native_status();
        assert!(
            !s.contains("Node-embedded"),
            "Cap’n-facing Labels status must not claim Node-embedded HTTP: {s}"
        );
        assert!(
            s.contains("in-process") || s.contains("native_cups"),
            "expected in-process / cups status: {s}"
        );
    }
}
