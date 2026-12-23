//! In-app Rust silent LabelWriter print helpers (Linux CUPS `lp`).
//!
//! Goal: replace the always-on Node `labels/server.mjs` helper with in-process
//! Rust. Today Tools still **embeds** Node Labels for the full HTTP API
//! (`/api/print`, `/api/print-ro`, CORS, RO PDF). These helpers are the first
//! native print path — call from a future in-process Labels HTTP, or tests
//! against a real LabelWriter 550 + page sizes.
//!
//! Never changes the OS default printer (HP9130e stays default).

use crate::labels_windows;
use crate::process_timeout::{output_with_timeout, run, Ran};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const PRINT_TIMEOUT: Duration = Duration::from_secs(25);
/// For `lpstat`: a stuck CUPS must not hold up the printer check.
pub const LPSTAT_TIMEOUT: Duration = Duration::from_secs(5);

pub const QUEUE_HINT: &str = "LabelWriter550";

/// Prefer LABELS_PRINTER, then exact LabelWriter550, then a LabelWriter/DYMO queue on USB.
/// Linux adds network printers by itself, and anyone on the network can offer one with
/// such a name: that needs LABELS_PRINTER.
pub fn cups_queue_name() -> Option<String> {
    if let Ok(forced) = std::env::var("LABELS_PRINTER") {
        let t = forced.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let output = output_with_timeout(Command::new("lpstat").arg("-a"), LPSTAT_TIMEOUT).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let queues: Vec<String> = text
        .lines()
        .filter_map(|line| line.split_whitespace().next().map(|s| s.to_string()))
        .collect();
    pick_queue(&queues, on_usb)
}

fn on_usb(queue: &str) -> bool {
    output_with_timeout(Command::new("lpstat").args(["-v", queue]), LPSTAT_TIMEOUT)
        .is_ok_and(|o| o.status.success() && is_usb_device(&String::from_utf8_lossy(&o.stdout)))
}

/// `device for LabelWriter-550: usb://DYMO/LabelWriter%20550?serial=1`
fn is_usb_device(lpstat: &str) -> bool {
    lpstat.split_whitespace().any(|word| word.starts_with("usb:/"))
}

fn pick_queue(queues: &[String], on_usb: impl Fn(&str) -> bool) -> Option<String> {
    if let Some(exact) = queues.iter().find(|q| q.eq_ignore_ascii_case(QUEUE_HINT)) {
        return Some(exact.clone());
    }
    queues
        .iter()
        .find(|q| {
            let l = q.to_lowercase();
            (l.contains("labelwriter") || l.contains("dymo")) && on_usb(q)
        })
        .cloned()
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn only_a_usb_printer_is_found_by_itself() {
        let queues = ["HP", "DYMO-Front", "LabelWriter-550"].map(String::from);
        let usb = |q: &str| q == "LabelWriter-550";
        assert_eq!(pick_queue(&queues, usb).as_deref(), Some("LabelWriter-550"));
        assert_eq!(pick_queue(&queues[..2], usb), None);
        assert_eq!(pick_queue(&["LabelWriter550".into()], |_| false).as_deref(), Some("LabelWriter550"));
        assert!(is_usb_device("device for LabelWriter-550: usb://DYMO/LabelWriter%20550?serial=1"));
        assert!(!is_usb_device("device for DYMO-Front: ipp://10.0.0.9/printers/usb:/"));
    }
}

/// Silent PDF print via CUPS — does **not** set the OS default printer.
/// The PDF already has one page per copy.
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
    print_with_lp(pdf_path, queue, key, &|args| {
        run(Command::new("lp").args(args), PRINT_TIMEOUT)
    })
}

/// Electron `sendPdfLinux`. Some printers do not know the quality option and refuse the
/// label because of it; only then it is sent once more, without that option.
fn print_with_lp(
    pdf: &Path,
    queue: &str,
    page_key: &str,
    lp: &dyn Fn(&[String]) -> Ran,
) -> Result<String, String> {
    const QUALITY: &str = "PrintQuality=Graphics";
    let args = |quality: bool| {
        let mut args = vec!["-d".into(), queue.into(), "-o".into(), format!("PageSize={page_key}")];
        if quality {
            args.extend(["-o".into(), QUALITY.into()]);
        }
        args.extend(["-n".into(), "1".into(), pdf.to_string_lossy().into_owned()]);
        args
    };
    let mut ran = lp(&args(true));
    if ran.code != 0
        && format!("{}\n{}", ran.stderr, ran.stdout).to_lowercase().contains("printquality")
    {
        ran = lp(&args(false));
    }
    match ran.code {
        0 => Ok(ran.stdout.trim().to_string())
            .map(|job| if job.is_empty() { queue.to_string() } else { job }),
        127 => Err(format!("This computer cannot reach {queue}.")),
        _ => Err(ran.reason("The printer did not take the label.")),
    }
}

/// Platform silent print entry — CUPS on Unix, `labels_windows` on Windows.
pub fn send_pdf_silent(pdf_path: &Path, page_key: &str) -> Result<String, String> {
    if cfg!(windows) {
        labels_windows::send_pdf(
            pdf_path,
            page_key,
            &labels_windows::run_program,
            &labels_windows::process_env,
            &|path| Path::new(path).is_file(),
        )
    } else {
        let queue = cups_queue_name().ok_or_else(|| {
            "No LabelWriter/DYMO CUPS queue is installed on this computer.".to_string()
        })?;
        send_pdf_to_queue(pdf_path, &queue, page_key)
    }
}

pub fn describe_native_status() -> String {
    if cfg!(windows) {
        let queue =
            labels_windows::queue_status(&labels_windows::run_program, &labels_windows::process_env);
        return format!("native_print={} queue={} (in-process Labels HTTP)", queue.state, queue.name);
    }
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

    fn ran(code: i32, stderr: &str) -> Ran {
        Ran { code, stdout: String::new(), stderr: stderr.into() }
    }

    /// Prints with a made-up `lp`; returns the result and the options of each try.
    fn print(answers: &[Ran]) -> (Result<String, String>, Vec<String>) {
        let tries = std::cell::RefCell::new(Vec::new());
        let result = print_with_lp(Path::new("/tmp/a.pdf"), "LabelWriter550", "w79h252", &|args| {
            let mut tries = tries.borrow_mut();
            tries.push(args.join(" "));
            answers[tries.len() - 1].clone()
        });
        (result, tries.into_inner())
    }

    #[test]
    fn a_printer_without_the_quality_option_still_prints() {
        let (result, tries) = print(&[ran(1, "lp: unknown option PrintQuality"), ran(0, "")]);
        assert_eq!(result.unwrap(), "LabelWriter550");
        assert_eq!(
            tries,
            [
                "-d LabelWriter550 -o PageSize=w79h252 -o PrintQuality=Graphics -n 1 /tmp/a.pdf",
                "-d LabelWriter550 -o PageSize=w79h252 -n 1 /tmp/a.pdf",
            ]
        );
    }

    #[test]
    fn a_print_error_says_why_and_is_not_tried_again() {
        let (result, tries) = print(&[ran(1, "\nlp: The printer is not accepting jobs.\nmore")]);
        assert_eq!(result.unwrap_err(), "lp: The printer is not accepting jobs.");
        assert_eq!(tries.len(), 1);
    }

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
            s.contains("in-process"),
            "expected in-process / cups status: {s}"
        );
    }
}
