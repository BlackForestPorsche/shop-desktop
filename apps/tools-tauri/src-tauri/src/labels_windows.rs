//! Windows LabelWriter / DYMO printing, ported from labels/shared/winprint.mjs and
//! print.mjs. The scripts in assets/ are copies of the ones there;
//! test/tauri-print-scripts.test.js compares them.
//!
//! First choice: Windows renders the PDF itself and prints the picture. Needs no other
//! program. Then SumatraPDF, then the PrintTo verb of a PDF reader.

use crate::labels_detect::FALLBACK_MEDIA;
use crate::process_timeout::Ran;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

const LIST_SCRIPT: &str = include_str!("../assets/list-printers.ps1");
const NATIVE_SCRIPT: &str = include_str!("../assets/print-native.ps1");
const PRINTTO_SCRIPT: &str = include_str!("../assets/print-to.ps1");
const POWERSHELL_ARGS: [&str; 4] = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass"];
/// Exit code of the native script when Windows cannot render PDFs.
const RENDERER_UNAVAILABLE: i32 = 3;
const QUEUE: &str = crate::labels_detect::QUEUE;

/// Starts one program: name, arguments, extra environment, time limit.
pub type Run<'a> = &'a dyn Fn(&str, &[String], &[(&str, String)], Duration) -> Ran;
/// Reads one environment variable.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

pub fn run_program(program: &str, args: &[String], env: &[(&str, String)], limit: Duration) -> Ran {
    let mut command = std::process::Command::new(program);
    command.args(args);
    command.envs(env.iter().map(|(key, value)| (key, value)));
    crate::process_timeout::run(&mut command, limit)
}

pub fn process_env(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printer {
    pub name: String,
    pub port: String,
    pub status: i64,
    pub offline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Found(String),
    /// LABELS_PRINTER names a printer that is not installed.
    OverrideMissing,
    None,
}

fn printer_override(env: Env) -> String {
    env("LABELS_PRINTER").unwrap_or_default().trim().to_string()
}

/// Exact name (LABELS_PRINTER or LabelWriter550), then the same without regard to case,
/// then the first LabelWriter/DYMO queue. Never the default printer.
pub fn pick_printer(names: &[String], env: Env) -> Pick {
    let forced = printer_override(env);
    let wanted = if forced.is_empty() { QUEUE } else { &forced };
    let exact = names
        .iter()
        .find(|name| *name == wanted)
        .or_else(|| names.iter().find(|name| name.to_lowercase() == wanted.to_lowercase()));
    if let Some(name) = exact {
        return Pick::Found(name.clone());
    }
    if !forced.is_empty() {
        return Pick::OverrideMissing;
    }
    names
        .iter()
        .find(|name| {
            let lower = name.to_lowercase();
            lower.contains("labelwriter") || lower.contains("dymo")
        })
        .map_or(Pick::None, |name| Pick::Found(name.clone()))
}

fn no_printer_message(pick: &Pick) -> &'static str {
    if *pick == Pick::OverrideMissing {
        "LABELS_PRINTER does not match an installed printer. Use the exact queue name from Printers & scanners."
    } else {
        "No LabelWriter/DYMO printer is installed. Install the DYMO driver, or set LABELS_PRINTER to the exact queue name."
    }
}

/// Win32_Printer JSON: an object, an array, or nothing.
fn parse_printer_list(text: &str) -> Vec<Printer> {
    let rows = match serde_json::from_str::<Value>(text.trim()) {
        Ok(Value::Array(rows)) => rows,
        Ok(row @ Value::Object(_)) => vec![row],
        _ => return Vec::new(),
    };
    rows.iter()
        .filter_map(|row| {
            Some(Printer {
                name: row.get("Name")?.as_str().filter(|n| !n.is_empty())?.to_string(),
                port: row.get("PortName").and_then(Value::as_str).unwrap_or("").to_string(),
                status: row.get("PrinterStatus").and_then(Value::as_i64).unwrap_or(0),
                offline: row.get("WorkOffline").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

pub fn list_printers(run: Run) -> Vec<Printer> {
    let mut args: Vec<String> = POWERSHELL_ARGS.map(String::from).to_vec();
    args.extend(["-Command".into(), LIST_SCRIPT.into()]);
    let listed = run("powershell.exe", &args, &[], Duration::from_secs(15));
    if listed.code != 0 {
        return Vec::new();
    }
    parse_printer_list(&listed.stdout)
}

/// The print queue in the words the Labels page knows from CUPS:
/// missing, paused, printing or idle.
pub struct Queue {
    pub name: String,
    pub present: bool,
    pub state: &'static str,
    pub port: String,
    pub message: String,
}

pub fn queue_status(run: Run, env: Env) -> Queue {
    let printers = list_printers(run);
    let names: Vec<String> = printers.iter().map(|p| p.name.clone()).collect();
    let picked = match pick_printer(&names, env) {
        Pick::Found(name) => printers.into_iter().find(|p| p.name == name),
        _ => None,
    };
    let Some(printer) = picked else {
        let forced = printer_override(env);
        let name = if forced.is_empty() { QUEUE.to_string() } else { forced };
        return Queue {
            message: format!("No print queue named {name} on this computer."),
            name,
            present: false,
            state: "missing",
            port: String::new(),
        };
    };
    // Win32_Printer: 4 printing, 6 stopped printing, 7 offline.
    let state = match printer.status {
        _ if printer.offline => "paused",
        6 | 7 => "paused",
        4 => "printing",
        _ => "idle",
    };
    let message = if state == "paused" {
        format!("{} is offline or paused.", printer.name)
    } else if printer.port.is_empty() {
        format!("{} is ready.", printer.name)
    } else {
        format!("{} · {}", printer.name, printer.port)
    };
    Queue { name: printer.name, present: true, state, port: printer.port, message }
}

/// Values travel in the environment, so names and paths never need quoting.
fn script_env(pdf: &Path, printer: &str, page_key: &str, env: Env) -> Vec<(&'static str, String)> {
    let media = FALLBACK_MEDIA.iter().find(|(key, ..)| *key == page_key);
    let dpi = env("LABELS_WIN_DPI")
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|n| (96..=1200).contains(n))
        .unwrap_or(300);
    let rotate = match env("LABELS_WIN_ROTATE").unwrap_or_default().trim().to_lowercase().as_str() {
        "ccw" => "ccw",
        "none" => "none",
        _ => "cw",
    };
    vec![
        ("LABELS_PS_PDF", pdf.to_string_lossy().into_owned()),
        ("LABELS_PS_PRINTER", printer.to_string()),
        ("LABELS_PS_SKU", media.map_or(String::new(), |m| m.1.to_string())),
        ("LABELS_PS_WIDTH_PT", media.map_or(String::new(), |m| m.3.to_string())),
        ("LABELS_PS_HEIGHT_PT", media.map_or(String::new(), |m| m.4.to_string())),
        ("LABELS_PS_DPI", dpi.to_string()),
        ("LABELS_PS_ROTATE", rotate.to_string()),
    ]
}

fn sumatra_candidates(env: Env) -> Vec<String> {
    let set = |key: &str| env(key).filter(|v| !v.trim().is_empty());
    let mut out: Vec<String> = set("LABELS_SUMATRA").into_iter().collect();
    for base in ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"] {
        out.extend(set(base).map(|base| format!("{base}\\SumatraPDF\\SumatraPDF.exe")));
    }
    out
}

fn run_script(
    run: Run,
    pdf: &Path,
    name: &str,
    script: &str,
    env: &[(&str, String)],
    limit: Duration,
) -> Ran {
    // Next to the label, under its own name: two labels may print at the same time.
    let file = pdf.with_extension(name);
    // Windows PowerShell reads a file without this mark in the old code page.
    if let Err(err) = std::fs::write(&file, format!("\u{feff}{script}")) {
        return Ran { code: 1, stdout: String::new(), stderr: err.to_string() };
    }
    let mut args: Vec<String> = POWERSHELL_ARGS.map(String::from).to_vec();
    args.extend(["-File".into(), file.to_string_lossy().into_owned()]);
    let ran = run("powershell.exe", &args, env, limit);
    let _ = std::fs::remove_file(&file);
    ran
}

fn last_line(text: &str, fallback: &str) -> String {
    let line = text.lines().rev().map(str::trim).find(|line| !line.is_empty());
    line.unwrap_or(fallback).to_string()
}

/// Print a PDF to the LabelWriter/DYMO queue. Falls through to the next way only when
/// Windows cannot render PDFs: a real print failure is never tried again, because the
/// label may have come out already.
pub fn send_pdf(
    pdf: &Path,
    page_key: &str,
    run: Run,
    env: Env,
    exists: &dyn Fn(&str) -> bool,
) -> Result<String, String> {
    let names: Vec<String> = list_printers(run).into_iter().map(|p| p.name).collect();
    let printer = match pick_printer(&names, env) {
        Pick::Found(name) => name,
        pick => return Err(no_printer_message(&pick).into()),
    };
    let mode = env("LABELS_WIN_PRINT").unwrap_or_default().trim().to_lowercase();
    let only = |name: &str| mode == name;
    let any = !["native", "sumatra", "printto"].contains(&mode.as_str());
    let values = script_env(pdf, &printer, page_key, env);

    if any || only("native") {
        let ran = run_script(run, pdf, "native.ps1", NATIVE_SCRIPT, &values, Duration::from_secs(90));
        if ran.code == 0 {
            return Ok(last_line(&ran.stdout, &printer));
        }
        if ran.code != RENDERER_UNAVAILABLE || only("native") {
            return Err(ran.reason("Windows print failed."));
        }
    }
    if any || only("sumatra") {
        match sumatra_candidates(env).into_iter().find(|path| exists(path)) {
            Some(sumatra) => {
                let args = ["-print-to", &printer, "-print-settings", "fit", "-silent", "-exit-when-done", &pdf.to_string_lossy()]
                    .map(String::from);
                let ran = run(&sumatra, &args, &[], Duration::from_secs(60));
                if ran.code == 0 {
                    return Ok(printer);
                }
                if only("sumatra") {
                    return Err(ran.reason("SumatraPDF could not print the label."));
                }
            }
            None if only("sumatra") => {
                return Err("SumatraPDF was not found. Set LABELS_SUMATRA to SumatraPDF.exe.".into());
            }
            None => {}
        }
    }
    let ran = run_script(run, pdf, "print-to.ps1", PRINTTO_SCRIPT, &values, Duration::from_secs(60));
    if ran.code != 0 {
        return Err(ran.reason("PrintTo failed. Install a PDF app that supports printing."));
    }
    Ok(last_line(&ran.stdout, &printer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn ran(code: i32, stdout: &str, stderr: &str) -> Ran {
        Ran { code, stdout: stdout.into(), stderr: stderr.into() }
    }

    const TWO: &str = r#"[{"Name":"HP9130e","PortName":"IP"},{"Name":"DYMO LabelWriter 550","PortName":"USB001","PrinterStatus":3,"WorkOffline":false}]"#;

    /// Sends one label with made-up programs; returns the result and what was started.
    fn send(native: Ran, sumatra: bool, env: Env) -> (Result<String, String>, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let started = RefCell::new(Vec::new());
        let run = |program: &str, args: &[String], values: &[(&str, String)], _: Duration| {
            if args.iter().any(|a| a == "-Command") {
                return ran(0, TWO, "");
            }
            let what = args.last().unwrap();
            if program == "powershell.exe" {
                assert!(std::fs::read(what).unwrap().starts_with(b"\xef\xbb\xbf$ErrorAction"));
                assert!(values.contains(&("LABELS_PS_PRINTER", "DYMO LabelWriter 550".into())));
            }
            if what.ends_with("native.ps1") {
                assert!(values.contains(&("LABELS_PS_SKU", "30252".into())));
                assert!(values.contains(&("LABELS_PS_WIDTH_PT", "79".into())));
                started.borrow_mut().push("native".into());
                return native.clone();
            }
            let other = if what.ends_with("print-to.ps1") { "printto" } else { "sumatra" };
            started.borrow_mut().push(other.to_string());
            ran(0, "", "")
        };
        let result = send_pdf(&dir.path().join("label.pdf"), "w79h252", &run, env, &|_| sumatra);
        (result, started.into_inner())
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn windows_prints_without_other_programs() {
        let (result, started) = send(ran(0, "DYMO LabelWriter 550\r\n", ""), true, &no_env);
        assert_eq!(result.unwrap(), "DYMO LabelWriter 550");
        assert_eq!(started, ["native"]);
    }

    #[test]
    fn a_failed_print_is_not_tried_again() {
        let (result, started) = send(ran(1, "", "\r\nPaper jam\r\nat line 1"), true, &no_env);
        assert_eq!(result.unwrap_err(), "Paper jam");
        assert_eq!(started, ["native"]);
    }

    #[test]
    fn other_programs_are_used_when_windows_cannot_render() {
        let folder = |key: &str| (key == "LOCALAPPDATA").then(|| "C:\\Local".to_string());
        let missing = || ran(RENDERER_UNAVAILABLE, "", "no renderer");
        assert_eq!(send(missing(), true, &folder).1, ["native", "sumatra"]);
        assert_eq!(send(missing(), false, &folder).1, ["native", "printto"]);
    }

    #[test]
    fn the_label_printer_is_picked_never_the_office_printer() {
        let found = |name: &str| Pick::Found(name.into());
        assert_eq!(pick_printer(&names(&["HP9130e", "LabelWriter-550"]), &no_env), found("LabelWriter-550"));
        assert_eq!(pick_printer(&names(&["DYMO X", "labelwriter550"]), &no_env), found("labelwriter550"));
        assert_eq!(pick_printer(&names(&["HP9130e"]), &no_env), Pick::None);
        let forced = |key: &str| (key == "LABELS_PRINTER").then(|| "FrontDesk".to_string());
        assert_eq!(pick_printer(&names(&["DYMO X"]), &forced), Pick::OverrideMissing);
        assert_eq!(pick_printer(&names(&["DYMO X", "frontdesk"]), &forced), found("frontdesk"));
    }

    #[test]
    fn the_labels_page_sees_the_windows_queue() {
        let status = |json: &'static str| {
            queue_status(&move |_: &str, _: &[String], _: &[(&str, String)], _: Duration| ran(0, json, ""), &no_env)
        };
        let ready = status(TWO);
        assert!(ready.present);
        assert_eq!((ready.name.as_str(), ready.state), ("DYMO LabelWriter 550", "idle"));
        assert_eq!(ready.message, "DYMO LabelWriter 550 · USB001");
        let away = status(r#"{"Name":"DYMO X","WorkOffline":true,"PrinterStatus":3}"#);
        assert_eq!((away.state, away.message.as_str()), ("paused", "DYMO X is offline or paused."));
        let none = status(r#"[{"Name":"HP9130e"}]"#);
        assert!(!none.present);
        assert_eq!((none.name.as_str(), none.state), ("LabelWriter550", "missing"));
    }

    #[test]
    fn one_printer_is_listed_too() {
        assert_eq!(parse_printer_list(r#"{"Name":"DYMO X","PortName":null}"#).len(), 1);
        assert!(parse_printer_list("").is_empty());
        assert!(parse_printer_list("[]").is_empty());
    }
}
