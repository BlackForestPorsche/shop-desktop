//! The shop's pirate score boards (Electron pirate-board.js and pirate-board-sync.js).
//! Person and version come from this app, never from the page.

use crate::revision::package_version;
use crate::session::{read_session, SHOP_BASE};
use serde_json::{json, Value};

const COLUMNS: [(&str, &str); 4] = [
    ("day", "Today"),
    ("week", "This week"),
    ("month", "This month"),
    ("revision", "This revision"),
];
const SIGN_IN: &str = "Sign in on this desk. A score posts only while that person is signed in.";
const NO_ANSWER: &str = "Could not reach the shop board.";

/// Post `run` if it has a score, else only read. Always returns boards the game can show.
pub async fn board(run: Option<&Value>) -> Value {
    let Some(session) = read_session() else {
        return failure("locked", SIGN_IN);
    };
    let version = package_version();
    let url = format!("{SHOP_BASE}/api/widget/pirate-board");
    // A shop without this route answers with a redirect to its unlock page.
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build();
    let Ok(client) = client else {
        return failure("unavailable", NO_ANSWER);
    };
    let run = run.and_then(submit_body);
    let request = match &run {
        Some(run) => {
            let mut run = run.clone();
            run["revision"] = json!(version);
            client.post(&url).json(&run)
        }
        None => client.get(&url).query(&[("revision", &version)]),
    };
    let sent = request
        .bearer_auth(&session.token)
        .header("Accept", "application/json")
        .send()
        .await;
    let Ok(reply) = sent else {
        return match run {
            Some(_) => failure("unavailable", &format!("{NO_ANSWER} This run was not posted.")),
            None => failure("unavailable", NO_ANSWER),
        };
    };
    let status = reply.status().as_u16();
    let body: Value = reply.json().await.unwrap_or_default();
    let mut board = from_reply(status, &body, &version);
    let name = board["name"].as_str().unwrap_or("").to_string();
    if run.is_some() && board["ok"] == true && board["message"] == "" && !name.is_empty() {
        board["message"] = json!(if board["posted"] == true {
            format!("Posted for {name}.")
        } else {
            format!("{name} is signed in. This run did not beat a shop best.")
        });
    }
    board
}

fn whole(value: &Value, most: u64) -> u64 {
    value.as_f64().filter(|n| *n > 0.0).map_or(0, |n| (n as u64).min(most))
}

fn submit_body(run: &Value) -> Option<Value> {
    let score = whole(&run["score"], 2_000_000);
    (score > 0).then(|| {
        json!({
            "score": score,
            "wave": whole(&run["wave"], 5000),
            "sunk": whole(&run["sunk"], 100_000),
        })
    })
}

fn columns(revision: &str, rows_of: impl Fn(&str) -> (Option<String>, Vec<Value>)) -> Value {
    let mut boards = json!({});
    for (id, label) in COLUMNS {
        let (given, rows) = rows_of(id);
        let label = given.unwrap_or_else(|| match id {
            "revision" if !revision.is_empty() => format!("{label} ({revision})"),
            _ => label.to_string(),
        });
        boards[id] = json!({ "id": id, "label": label, "rows": rows });
    }
    boards
}

fn failure(error: &str, message: &str) -> Value {
    json!({
        "ok": false, "error": error, "message": message,
        "you": "", "name": "", "revision": "", "posted": false, "stale": false,
        "boards": columns("", |_| (None, Vec::new())),
    })
}

fn from_reply(status: u16, body: &Value, version: &str) -> Value {
    match status {
        200 if body["ok"] == true && body["boards"].is_object() => normalize(body, version),
        401 => failure("locked", SIGN_IN),
        403 => failure("locked", "The shop board is for a desk sign-in."),
        404 | 300..=399 => {
            failure("unavailable", "The shop has not published the pirate board yet.")
        }
        400 => failure("unavailable", "The shop did not accept that score."),
        429 => failure("unavailable", "The shop board is busy. Try again in a minute."),
        _ => failure("unavailable", NO_ANSWER),
    }
}

fn normalize(body: &Value, version: &str) -> Value {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let revision = Some(text(&body["revision"])).filter(|r| !r.is_empty());
    let revision = revision.unwrap_or_else(|| version.to_string());
    let boards = columns(&revision, |id| {
        let column = &body["boards"][id];
        let mut rows: Vec<Value> = column["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let person = text(&row["person"]);
                let name = Some(text(&row["name"])).filter(|n| !n.is_empty());
                let name = name.unwrap_or_else(|| person.clone());
                (!name.is_empty()).then(|| {
                    json!({
                        "person": person, "name": name,
                        "score": whole(&row["score"], u64::MAX),
                        "wave": whole(&row["wave"], u64::MAX),
                        "sunk": whole(&row["sunk"], u64::MAX),
                    })
                })
            })
            .collect();
        rows.sort_by_key(|row| (std::cmp::Reverse(row["score"].as_u64()), text(&row["name"])));
        (Some(text(&column["label"])).filter(|label| !label.is_empty()), rows)
    });
    json!({
        "ok": true,
        "you": text(&body["you"]), "name": text(&body["name"]), "revision": revision,
        "posted": body["posted"] == true, "stale": body["stale"] == true,
        "message": text(&body["message"]), "boards": boards,
    })
}

/// The boards as text for the menu dialog.
pub fn detail(board: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    if board["ok"] != true {
        return text(&board["message"]);
    }
    let mut lines = Vec::new();
    if board["message"] != "" {
        lines.push(text(&board["message"]));
    }
    let who = [text(&board["name"]), text(&board["you"])].into_iter().find(|n| !n.is_empty());
    lines.extend(who.map(|who| format!("Signed in as {who}.")));
    for (id, _) in COLUMNS {
        let column = &board["boards"][id];
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(text(&column["label"]));
        let rows = column["rows"].as_array().map(Vec::as_slice).unwrap_or_default();
        if rows.is_empty() {
            lines.push("  No scores yet.".into());
        }
        for (index, row) in rows.iter().take(8).enumerate() {
            let you = row["person"] != "" && row["person"] == board["you"];
            lines.push(format!(
                "  {}. {}{} — {}",
                index + 1,
                text(&row["name"]),
                if you { " (you)" } else { "" },
                grouped(row["score"].as_u64().unwrap_or(0)),
            ));
        }
    }
    lines.join("\n")
}

/// 1234567 as 1,234,567.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_the_board_posts_nothing() {
        assert_eq!(submit_body(&json!({})), None);
        assert_eq!(submit_body(&json!({ "score": 0 })), None);
        assert_eq!(
            submit_body(&json!({ "score": 12.7, "wave": 3, "person": "someone" })),
            Some(json!({ "score": 12, "wave": 3, "sunk": 0 }))
        );
    }

    #[test]
    fn the_board_reads_as_plain_text() {
        let body = json!({
            "ok": true, "you": "logan", "name": "Logan",
            "boards": { "day": { "rows": [
                { "person": "cody", "name": "Cody", "score": 900 },
                { "person": "logan", "name": "Logan", "score": 1234567 },
            ] } },
        });
        let text = detail(&from_reply(200, &body, "0.1.0"));
        assert!(text.starts_with("Signed in as Logan.\n\nToday\n  1. Logan (you) — 1,234,567\n  2. Cody — 900\n"));
        assert!(text.ends_with("This revision (0.1.0)\n  No scores yet."));
    }

    #[test]
    fn a_refusal_is_a_sentence() {
        assert_eq!(detail(&from_reply(401, &Value::Null, "")), SIGN_IN);
        assert_eq!(detail(&from_reply(500, &Value::Null, "")), NO_ANSWER);
        let redirect = from_reply(307, &Value::Null, "");
        assert!(detail(&redirect).contains("not published"));
        assert_eq!(redirect["boards"]["week"]["rows"], json!([]));
    }
}
