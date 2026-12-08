//! Create RO label — normalize Desk payload + render a simple 30252 PDF in-process.
//! Matches Electron Labels intent: two lines `{Last} - {Model}` / `Out Mileage _____________`.
//! Never prints VIN/RO# on the label. Never sets the OS default printer.

use serde_json::Value;

const OUT_MILEAGE_LINE: &str = "Out Mileage _____________";
/// 30252 Address — DYMO LW5xx PPD PageSize w79h252 (points).
const PAGE_W: f64 = 79.0;
const PAGE_H: f64 = 252.0;
const PAGE_KEY: &str = "w79h252";

#[derive(Debug, Clone)]
pub struct RoFields {
    pub last_name: String,
    pub model: String,
    pub ro_number: String,
    pub dry_run: bool,
}

fn clean(raw: &str, max: usize) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return String::new();
    }
    t.chars().take(max).collect::<String>().trim().to_string()
}

fn extract_last_name(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    // Prefer last whitespace-separated token; strip trailing punctuation.
    let token = s
        .split_whitespace()
        .last()
        .unwrap_or(s)
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'');
    // Drop single-letter "initials"
    if token.chars().filter(|c| c.is_alphabetic()).count() <= 1 {
        return String::new();
    }
    clean(token, 40)
}

fn clean_model(raw: &str) -> String {
    let mut m = clean(raw, 48);
    // Strip leading year
    if m.len() >= 5 {
        let bytes = m.as_bytes();
        if bytes[0].is_ascii_digit()
            && bytes[1].is_ascii_digit()
            && bytes[2].is_ascii_digit()
            && bytes[3].is_ascii_digit()
            && bytes[4] == b' '
        {
            m = m[5..].trim().to_string();
        }
    }
    m
}

pub fn normalize_ro_payload(raw: &Value) -> Result<RoFields, String> {
    if !raw.is_object() {
        return Err("Send a JSON object with lastName and model.".into());
    }
    let event = raw
        .get("event")
        .and_then(|v| v.as_str())
        .unwrap_or("create-ro");
    let event_l = event.to_ascii_lowercase();
    if event_l.contains("update")
        || event_l.contains("schedule")
        || event_l.contains("assign")
        || event_l.contains("new")
    {
        if !event_l.contains("create") {
            return Err(
                "Only Create R/O may auto-print. Update, Schedule, Assign, and New R/O are blocked."
                    .into(),
            );
        }
    }
    if !event_l.is_empty()
        && !(event_l == "create"
            || event_l == "create-ro"
            || event_l == "create_ro"
            || event_l.starts_with("create"))
    {
        // Unknown non-create events rejected (parity with Node Labels).
        if !event_l.contains("create") {
            return Err("Only Create R/O may auto-print. Unknown event was rejected.".into());
        }
    }

    let mut last = extract_last_name(
        raw.get("lastName")
            .or_else(|| raw.get("last_name"))
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    if last.is_empty() {
        let customer = raw
            .get("customerName")
            .or_else(|| raw.get("customer"))
            .or_else(|| raw.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        last = extract_last_name(customer);
    }
    let model = clean_model(
        raw.get("model")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    if last.is_empty() || model.is_empty() {
        return Err("Need lastName and model.".into());
    }
    let dry_run = raw
        .get("dryRun")
        .map(|v| {
            v.as_bool().unwrap_or(false)
                || v.as_str() == Some("1")
                || v.as_i64() == Some(1)
        })
        .unwrap_or(false);
    let ro_number = clean(
        raw.get("roNumber")
            .or_else(|| raw.get("ro"))
            .or_else(|| raw.get("documentNumber"))
            .and_then(|v| v.as_str())
            .unwrap_or(""),
        32,
    );
    Ok(RoFields {
        last_name: last,
        model,
        ro_number,
        dry_run,
    })
}

pub fn ro_label_lines(fields: &RoFields) -> [String; 2] {
    [
        format!("{} - {}", fields.last_name, fields.model),
        OUT_MILEAGE_LINE.to_string(),
    ]
}

pub fn page_key() -> &'static str {
    PAGE_KEY
}

/// Minimal one-page PDF (Helvetica) sized for 30252. Text is upright on the tall page;
/// CUPS/DYMO PageSize=w79h252 handles media orientation on the LabelWriter.
pub fn render_ro_label_pdf(fields: &RoFields) -> Result<Vec<u8>, String> {
    let lines = ro_label_lines(fields);
    // Escape PDF string literals
    let esc = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)")
    };
    let line1 = esc(&lines[0]);
    let line2 = esc(&lines[1]);
    // Content stream: move to mid-page, draw two centered-ish lines.
    // Simple layout: start near top of tall page, decreasing y.
    let content = format!(
        "BT /F1 14 Tf 6 {y1:.1} Td ({line1}) Tj 0 -22 Td /F1 11 Tf ({line2}) Tj ET",
        y1 = PAGE_H - 36.0,
        line1 = line1,
        line2 = line2,
    );
    let content_bytes = content.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut offsets: Vec<usize> = Vec::new();
    macro_rules! obj {
        ($body:expr) => {{
            offsets.push(out.len());
            out.extend_from_slice($body);
        }};
    }
    out.extend_from_slice(b"%PDF-1.4\n");
    obj!(b"1 0 obj<< /Type /Catalog /Pages 2 0 R >>endobj\n");
    obj!(b"2 0 obj<< /Type /Pages /Kids [3 0 R] /Count 1 >>endobj\n");
    let page_obj = format!(
        "3 0 obj<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>endobj\n"
    );
    obj!(page_obj.as_bytes());
    let stream = format!(
        "4 0 obj<< /Length {} >>stream\n",
        content_bytes.len()
    );
    offsets.push(out.len());
    out.extend_from_slice(stream.as_bytes());
    out.extend_from_slice(content_bytes);
    out.extend_from_slice(b"\nendstream\nendobj\n");
    obj!(b"5 0 obj<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>endobj\n");
    let xref_at = out.len();
    let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for off in &offsets {
        xref.push_str(&format!("{off:010} 00000 n \n"));
    }
    out.extend_from_slice(xref.as_bytes());
    let trailer = format!(
        "trailer<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
        offsets.len() + 1
    );
    out.extend_from_slice(trailer.as_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_requires_last_and_model() {
        assert!(normalize_ro_payload(&json!({"lastName": "Whatcott", "model": "911"})).is_ok());
        assert!(normalize_ro_payload(&json!({"lastName": "Whatcott"})).is_err());
    }

    #[test]
    fn rejects_non_create_events() {
        let err = normalize_ro_payload(&json!({
            "event": "update",
            "lastName": "Whatcott",
            "model": "911"
        }))
        .unwrap_err();
        assert!(err.contains("Create"));
    }

    #[test]
    fn pdf_bytes_look_like_pdf() {
        let fields = RoFields {
            last_name: "Whatcott".into(),
            model: "911".into(),
            ro_number: "".into(),
            dry_run: false,
        };
        let pdf = render_ro_label_pdf(&fields).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        assert!(pdf.len() > 100);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("Whatcott"));
        assert!(text.contains("911"));
        assert!(text.contains("Out Mileage"));
        // Never print RO# / VIN on the label (Electron parity).
        assert!(!text.contains("RO-"));
    }

    #[test]
    fn label_lines_match_electron_shape() {
        let fields = RoFields {
            last_name: "Whatcott".into(),
            model: "911 Carrera".into(),
            ro_number: "RO-123".into(),
            dry_run: true,
        };
        let lines = ro_label_lines(&fields);
        assert_eq!(lines[0], "Whatcott - 911 Carrera");
        assert_eq!(lines[1], "Out Mileage _____________");
    }
}
