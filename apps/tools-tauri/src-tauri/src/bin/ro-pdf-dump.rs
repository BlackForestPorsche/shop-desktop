//! Dump a Create RO 30252 PDF to disk — **never prints**. Cap’n layout check without paper.

use blackforest_tools_tauri_lib::labels_ro::{normalize_ro_payload, render_ro_label_pdf};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let out: PathBuf = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp/bf-ro-dryrun.pdf"));
    let last = env::var("BF_RO_LAST").unwrap_or_else(|_| "Whatcott".into());
    let model = env::var("BF_RO_MODEL").unwrap_or_else(|_| "911 Carrera".into());
    let payload = serde_json::json!({
        "event": "create-ro",
        "lastName": last,
        "model": model,
        "roNumber": "RO-DUMP-DRY",
        "dryRun": true,
    });
    let fields = match normalize_ro_payload(&payload) {
        Ok(f) => f,
        Err(err) => {
            eprintln!("normalize failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let pdf = match render_ro_label_pdf(&fields) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("render failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(parent) = out.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(err) = fs::write(&out, &pdf) {
        eprintln!("write {}: {err}", out.display());
        return ExitCode::FAILURE;
    }
    eprintln!(
        "Wrote {} bytes → {} (dry-run layout dump; no LabelWriter)",
        pdf.len(),
        out.display()
    );
    ExitCode::SUCCESS
}
