//! Create RO label — normalize Desk payload + render 30252 PDF in-process.
//! Matches Electron `labels/shared/ro-label.mjs`: two lines `{Last} - {Model}` /
//! `Out Mileage _____________`, turned layout + 90° glyph rotation into PPD
//! ImageableArea. Never prints VIN/RO# on the label. Never sets OS default printer.

use serde_json::{json, Value};

const OUT_MILEAGE_LINE: &str = "Out Mileage _____________";
/// 30252 Address — DYMO LW5xx PPD PageSize w79h252 (points).
const PAGE_W: f64 = 79.0;
const PAGE_H: f64 = 252.0;
const PAGE_KEY: &str = "w79h252";
/// CUPS ImageableArea [llx, lly, urx, ury] for 30252 (PostScript bottom-left).
const IMAGEABLE: [f64; 4] = [4.32, 4.32, 76.08, 235.44];
const RO_LABEL_SAFE_INSET_PT: f64 = 8.0;
const LINE_HEIGHT: f64 = 1.15;

#[derive(Debug, Clone)]
pub struct RoFields {
    pub last_name: String,
    pub model: String,
    pub ro_number: String,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

// The checks below are the ones in labels/shared/ro-label.mjs, regular expressions too.
// Desk already filters what it reads; this is the second look before paper.

const PORSCHE_MODELS: [&str; 14] = [
    "911", "718", "Boxster", "Cayman", "Cayenne", "Macan", "Panamera", "Taycan", "Carrera",
    "Targa", "Turbo", "GT3", "GT4", "GTS",
];

macro_rules! regex {
    ($pattern:expr) => {{
        static RE: once_cell::sync::Lazy<regex::Regex> =
            once_cell::sync::Lazy::new(|| regex::Regex::new($pattern).expect("label pattern"));
        &*RE
    }};
}

fn clean(raw: &str, max: usize) -> String {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    text.chars().take(max).collect()
}

fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect()
}

/// VIN labels and numbers (17 characters, no I, O or Q) are never a name or a model.
fn is_vin_noise(text: &str) -> bool {
    let text = text.trim();
    regex!(r"(?i)^vin(:?$|\s*:)").is_match(text)
        || regex!(r"(?i)^[A-HJ-NPR-Z0-9]{17}$").is_match(&compact(text))
}

/// License plates and account numbers.
fn is_plate_or_account_noise(text: &str) -> bool {
    let text = text.trim();
    if regex!(r"(?i)^(license\s*plate|account\s*#?|acct\.?\s*#?)(\b|\s*:?\s*$)").is_match(text) {
        return true;
    }
    if PORSCHE_MODELS.iter().any(|model| model.eq_ignore_ascii_case(text)) {
        return false;
    }
    let compact = compact(text);
    regex!(r"(?i)^[A-Z]?\d{4,}$").is_match(&compact)
        || (regex!(r"(?i)^[A-Z0-9]{5,8}$").is_match(&compact)
            && compact.contains(|c: char| c.is_ascii_digit()))
}

/// The last name only, never a first name or initial: "LAST, FIRST", "J. LAST",
/// "FIRST LAST", "LAST J" and glued codes such as "LWhatcott".
fn extract_last_name(raw: &str) -> String {
    let full = clean(raw, 48);
    if is_vin_noise(&full) || is_plate_or_account_noise(&full) {
        return String::new();
    }
    let name = full.split(',').next().unwrap_or("").trim();
    let name = regex!(r"^[A-Za-z]\.?\s+").replace(name, "");
    let name = regex!(r"^[A-Za-z]\.([A-Za-z])").replace(&name, "$1");
    let glued = regex!(r"^[A-Z][A-Z][a-z]").is_match(&name) && !name.contains(' ');
    let name = if glued { &name[1..] } else { &name[..] };
    let mut parts: Vec<&str> = name.split(' ').filter(|part| !part.is_empty()).collect();
    if parts.len() > 1 && regex!(r"^[A-Za-z]\.?$").is_match(parts[parts.len() - 1]) {
        parts.pop();
    }
    let last = parts.last().copied().unwrap_or("");
    if last.contains(|c: char| c.is_ascii_digit()) || is_vin_noise(last) {
        return String::new();
    }
    clean(last, 40)
}

/// A known Porsche model if there is one in the text, else the text without numbers in it.
fn clean_model(raw: &str) -> String {
    let model = clean(raw, 32);
    let model = regex!(r"(?i)^vin\s*:\s*").replace(&model, "").trim().to_string();
    if is_vin_noise(raw) || is_vin_noise(&model) || is_plate_or_account_noise(&model) {
        return String::new();
    }
    let words = regex!(r"\w+");
    for known in PORSCHE_MODELS {
        if words.find_iter(&model).any(|word| word.as_str().eq_ignore_ascii_case(known)) {
            return known.to_string();
        }
    }
    if model.contains(|c: char| c.is_ascii_digit()) {
        return String::new();
    }
    model
}

pub fn normalize_ro_payload(raw: &Value) -> Result<RoFields, String> {
    if !raw.is_object() {
        return Err("Send a JSON object with lastName and model.".into());
    }
    let event = raw
        .get("event")
        .and_then(|v| v.as_str())
        .unwrap_or("create-ro");
    if regex!(r"(?i)update|schedule|assign|new[\s_-]*r/?o").is_match(event) {
        return Err(
            "Only Create R/O may auto-print. Update, Schedule, Assign, and New R/O are blocked."
                .into(),
        );
    }
    if !regex!(r"(?i)^(create(-?r/?o)?)?$").is_match(event.trim()) {
        return Err("Only Create R/O may auto-print. Unknown event was rejected.".into());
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
    let model = clean_model(raw.get("model").and_then(|v| v.as_str()).unwrap_or(""));
    if last.is_empty() || model.is_empty() {
        return Err("Need lastName and model.".into());
    }
    let dry_run = raw
        .get("dryRun")
        .map(|v| {
            v.as_bool().unwrap_or(false) || v.as_str() == Some("1") || v.as_i64() == Some(1)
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

/// Electron `buildRoLabelDoc` parity — editor-shaped preview JSON for print-ro.
pub fn build_ro_label_doc(fields: &RoFields) -> Value {
    let safe = view_safe_rect();
    let view_w = PAGE_H; // turned: widthPt ↔ heightPt swap
    let view_h = PAGE_W;
    let box_r = if safe.w > 8.0 && safe.h > 6.0 {
        safe
    } else {
        Rect {
            x: 0.0,
            y: 0.0,
            w: view_w,
            h: view_h,
        }
    };
    let pad = RO_LABEL_SAFE_INSET_PT.max(box_r.w.min(box_r.h) * 0.1);
    let x0 = box_r.x + pad;
    let y0 = box_r.y + pad;
    let inner_w = (box_r.w - pad * 2.0).max(8.0);
    let inner_h = (box_r.h - pad * 2.0).max(6.0);
    let lines = ro_label_lines(fields);
    let row_h = inner_h / lines.len() as f64;
    let blocks: Vec<Value> = lines
        .iter()
        .enumerate()
        .map(|(index, text)| {
            json!({
                "id": format!("line{index}"),
                "kind": "text",
                "x": x0,
                "y": y0 + row_h * index as f64,
                "w": inner_w,
                "h": (row_h * 0.92).max(10.0),
                "text": text,
                "size": if index == 0 { 16 } else { 12 },
                "bold": index == 0,
                "align": "center",
                "fit": true,
                "src": "",
            })
        })
        .collect();
    let id = if fields.ro_number.is_empty() {
        "ro-draft".to_string()
    } else {
        format!("ro-{}", fields.ro_number)
    };
    let name = if fields.ro_number.is_empty() {
        "RO label".to_string()
    } else {
        format!("RO {}", fields.ro_number)
    };
    json!({
        "id": id,
        "name": name,
        "mediaKey": PAGE_KEY,
        "turned": true,
        "copies": 1,
        "blocks": blocks,
    })
}

fn page_safe_rect() -> Rect {
    let [llx, lly, urx, ury] = IMAGEABLE;
    let x = llx.max(0.0);
    let y = (PAGE_H - ury).max(0.0);
    let w = (urx - llx).max(1.0).min(PAGE_W - x);
    let h = (ury - lly).max(1.0).min(PAGE_H - y);
    Rect { x, y, w, h }
}

/// Turned editor safe rect — same CW map as Electron `viewSafeRect(media, true)`.
fn view_safe_rect() -> Rect {
    let page = page_safe_rect();
    let corners = [
        [page.x, page.y],
        [page.x + page.w, page.y],
        [page.x, page.y + page.h],
        [page.x + page.w, page.y + page.h],
    ]
    .map(|[px, py]| [py, PAGE_W - px]);
    let mut x = f64::INFINITY;
    let mut y = f64::INFINITY;
    let mut xmax = f64::NEG_INFINITY;
    let mut ymax = f64::NEG_INFINITY;
    for [cx, cy] in corners {
        x = x.min(cx);
        y = y.min(cy);
        xmax = xmax.max(cx);
        ymax = ymax.max(cy);
    }
    Rect {
        x,
        y,
        w: (xmax - x).max(1.0),
        h: (ymax - y).max(1.0),
    }
}

fn approx_text_width(text: &str, size: f64) -> f64 {
    let mut units = 0.0;
    for ch in text.chars() {
        units += match ch {
            ' ' => 0.33,
            'i' | 'I' | 'l' | 'j' | 't' | 'f' | '1' | '|' | '\'' => 0.35,
            'm' | 'w' | 'M' | 'W' | '@' => 0.9,
            _ => 0.55,
        };
    }
    units * size
}

fn box_padding(width: f64, height: f64) -> f64 {
    1.0_f64.max(width.min(height) * 0.04)
}

fn wrap_lines(text: &str, max_w: f64, size: f64) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        if para.is_empty() {
            lines.push(String::new());
            continue;
        }
        let words: Vec<&str> = para.split_whitespace().filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in words {
            let trial = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if current.is_empty() || approx_text_width(&trial, size) <= max_w {
                current = trial;
            } else {
                lines.push(current);
                current = word.to_string();
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn fit_font_size(text: &str, width: f64, height: f64, min: i32, max: i32) -> f64 {
    let pad = box_padding(width, height);
    let max_w = (width - pad * 2.0).max(1.0);
    let max_h = (height - pad * 2.0).max(1.0);
    let mut lo = min;
    let mut hi = max;
    let mut best = min;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let size = f64::from(mid);
        let lines = wrap_lines(text, max_w, size);
        let height_used = lines.len() as f64 * size * LINE_HEIGHT;
        let width_ok = lines
            .iter()
            .all(|line| approx_text_width(line, size) <= max_w + 0.01);
        if height_used <= max_h + 0.01 && width_ok {
            best = mid;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    f64::from(best)
}

struct FitLayout {
    size: f64,
    lines: Vec<String>,
    line_height: f64,
    start_y: f64,
}

fn fit_text_layout(text: &str, width: f64, height: f64, min: i32, max: i32) -> FitLayout {
    let pad = box_padding(width, height);
    let max_w = (width - pad * 2.0).max(1.0);
    let max_h = (height - pad * 2.0).max(1.0);
    let size = fit_font_size(text, width, height, min, max);
    let lines = wrap_lines(text, max_w, size);
    let line_h = size * LINE_HEIGHT;
    let block_h = lines.len() as f64 * line_h;
    let start_y = pad + (max_h - block_h).max(0.0) / 2.0;
    FitLayout {
        size,
        lines,
        line_height: line_h,
        start_y,
    }
}

fn pdf_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)")
}

/// Electron-parity 30252 PDF: layout in turned view, draw with 90° rotation on page.
pub fn render_ro_label_pdf(fields: &RoFields) -> Result<Vec<u8>, String> {
    let lines = ro_label_lines(fields);
    let view_safe = view_safe_rect();
    let page_safe = page_safe_rect();
    let outer = if view_safe.w > 8.0 && view_safe.h > 6.0 {
        view_safe
    } else {
        Rect {
            x: 0.0,
            y: 0.0,
            w: PAGE_H,
            h: PAGE_W,
        }
    };
    let pad = RO_LABEL_SAFE_INSET_PT.max(outer.w.min(outer.h) * 0.1);
    let box_r = Rect {
        x: outer.x + pad,
        y: outer.y + pad,
        w: (outer.w - pad * 2.0).max(8.0),
        h: (outer.h - pad * 2.0).max(6.0),
    };
    let row_h = box_r.h / lines.len() as f64;

    let mut content = String::from("BT\n");
    for (i, text) in lines.iter().enumerate() {
        let font = if i == 0 { "/F2" } else { "/F1" };
        let max_size = if i == 0 { 22 } else { 14 };
        let row = Rect {
            x: box_r.x,
            y: box_r.y + row_h * i as f64,
            w: box_r.w,
            h: row_h,
        };
        let layout = fit_text_layout(text, row.w, row.h, 7, max_size);
        for (line_index, line) in layout.lines.iter().enumerate() {
            let text_w = approx_text_width(line, layout.size);
            let vx = row.x + (row.w - text_w) / 2.0;
            let vy_top = row.y + layout.start_y + line_index as f64 * layout.line_height;
            let view_baseline_y = vy_top + layout.size * 0.8;
            // Inverse of editor CW turn: page(x,y) = (pageW - viewY, viewX)
            let mut page_x = PAGE_W - view_baseline_y;
            let mut page_y = vx;
            page_x = page_x.clamp(page_safe.x, page_safe.x + page_safe.w);
            page_y = page_y.clamp(page_safe.y, page_safe.y + page_safe.h - 1.0);
            // 90° CCW glyph rotation (pdf-lib degrees(90)): Tm a b c d e f
            content.push_str(&format!(
                "{font} {size:.2} Tf 0 1 -1 0 {page_x:.3} {page_y:.3} Tm ({text}) Tj\n",
                font = font,
                size = layout.size,
                page_x = page_x,
                page_y = page_y,
                text = pdf_escape(line),
            ));
        }
    }
    content.push_str("ET");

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
        "3 0 obj<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>endobj\n"
    );
    obj!(page_obj.as_bytes());
    let stream = format!("4 0 obj<< /Length {} >>stream\n", content_bytes.len());
    offsets.push(out.len());
    out.extend_from_slice(stream.as_bytes());
    out.extend_from_slice(content_bytes);
    out.extend_from_slice(b"\nendstream\nendobj\n");
    obj!(b"5 0 obj<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>endobj\n");
    obj!(b"6 0 obj<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>endobj\n");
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
    fn only_the_last_name_reaches_the_label() {
        for (read, printed) in [
            ("Whatcott", "Whatcott"),
            ("WHATCOTT, LOGAN", "WHATCOTT"),
            ("J. Owner", "Owner"),
            ("J.Owner", "Owner"),
            ("Logan Whatcott", "Whatcott"),
            ("Smith J", "Smith"),
            ("LWhatcott", "Whatcott"),
            ("McDonald", "McDonald"),
            ("O'Brien", "O'Brien"),
            ("VIN:", ""),
            ("WP0AA2A99CS123456", ""),
            ("License Plate", ""),
            ("Account # 1234", ""),
            ("ABC1234", ""),
            ("41234", ""),
            ("", ""),
        ] {
            assert_eq!(extract_last_name(read), printed, "{read}");
        }
    }

    #[test]
    fn only_a_model_reaches_the_label() {
        for (read, printed) in [
            ("911", "911"),
            ("2012 Porsche Boxster S", "Boxster"),
            ("cayenne", "Cayenne"),
            ("Golf", "Golf"),
            ("VIN: WP0AA2A99CS123456", ""),
            ("WP0AA2A99CS123456", ""),
            ("ABC1234", ""),
            ("2012 Golf", ""),
        ] {
            assert_eq!(clean_model(read), printed, "{read}");
        }
    }

    #[test]
    fn rejects_non_create_events() {
        for event in ["create-update", "New R/O", "created", "print"] {
            let payload = json!({"event": event, "lastName": "Whatcott", "model": "911"});
            assert!(normalize_ro_payload(&payload).is_err(), "{event}");
        }
        for event in ["create", "Create-RO", "createro", ""] {
            let payload = json!({"event": event, "lastName": "Whatcott", "model": "911"});
            assert!(normalize_ro_payload(&payload).is_ok(), "{event}");
        }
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
        assert!(text.contains("0 1 -1 0")); // 90° rotation Tm
        assert!(text.contains("Helvetica-Bold"));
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

    #[test]
    fn doc_matches_electron_shape() {
        let fields = RoFields {
            last_name: "Whatcott".into(),
            model: "911 Carrera".into(),
            ro_number: "RO-123".into(),
            dry_run: true,
        };
        let doc = build_ro_label_doc(&fields);
        assert_eq!(doc["id"], "ro-RO-123");
        assert_eq!(doc["mediaKey"], PAGE_KEY);
        assert_eq!(doc["turned"], true);
        assert_eq!(doc["copies"], 1);
        let blocks = doc["blocks"].as_array().unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["text"], "Whatcott - 911 Carrera");
        assert_eq!(blocks[0]["bold"], true);
        assert_eq!(blocks[1]["text"], OUT_MILEAGE_LINE);
        assert_eq!(blocks[1]["bold"], false);
    }

    #[test]
    fn view_safe_matches_turned_30252() {
        let v = view_safe_rect();
        // Turned imageable should be wide×short-ish (along tape).
        assert!(v.w > v.h);
        assert!(v.w > 200.0);
        assert!(v.h > 50.0);
    }
}
