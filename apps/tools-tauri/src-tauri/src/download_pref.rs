//! Last-download pointer for Shop → Save page / last download… (CmdOrCtrl+S).
//! The person chooses where each file goes, as in Electron. The web engines cannot wait
//! for that answer, so a file is first loaded into a private folder of this app and then
//! moved to the chosen place.

use crate::session::session_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const PREFS_NAME: &str = "last-download.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LastDownload {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub at: String,
}

fn prefs_path() -> PathBuf {
    session_dir().join(PREFS_NAME)
}

pub fn downloads_dir() -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| session_dir().join("downloads"))
}

/// The name the shop gave the file. `engine` is where the web engine wants to save it;
/// the address often ends in a number or "download" only.
pub fn suggested_name(engine: &Path, url: &url::Url) -> String {
    let from_engine = engine.file_name().and_then(|name| name.to_str()).unwrap_or("");
    let from_url = || url.path_segments().and_then(|mut parts| parts.next_back()).unwrap_or("");
    [from_engine, from_url()]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or("download")
        .to_string()
}

fn waiting_dir() -> PathBuf {
    session_dir().join("downloads-waiting")
}

/// Files that nobody chose a place for before the last quit.
pub fn clear_waiting() {
    let _ = fs::remove_dir_all(waiting_dir());
}

/// A place of its own for one download, under the name it will be offered with.
pub fn waiting_place(suggested_name: &str) -> std::io::Result<PathBuf> {
    crate::session::ensure_session_dir()?;
    let mut id = [0u8; 8];
    getrandom::getrandom(&mut id).map_err(|err| std::io::Error::other(err.to_string()))?;
    let dir = waiting_dir().join(hex::encode(id));
    fs::create_dir_all(&dir)?;
    Ok(dir.join(sanitize_filename(suggested_name)))
}

/// Downloads on their way: address and waiting place.
#[derive(Default)]
pub struct Waiting(Vec<(String, PathBuf)>);

impl Waiting {
    pub fn add(&mut self, url: &str, place: PathBuf) {
        self.0.push((url.to_string(), place));
    }

    /// The download that just ended. Linux may report the place as a `file:` address or
    /// not at all, and the same address can be loading twice.
    pub fn take(&mut self, url: &str, reported: Option<&Path>) -> Option<PathBuf> {
        let same = |place: &Path| {
            reported.is_some_and(|path| {
                let as_url = url::Url::parse(&path.to_string_lossy()).ok();
                path == place || as_url.and_then(|u| u.to_file_path().ok()).as_deref() == Some(place)
            })
        };
        let index = self
            .0
            .iter()
            .position(|(_, place)| same(place))
            .or_else(|| self.0.iter().position(|(from, place)| from == url && place.is_file()))
            .or_else(|| self.0.iter().position(|(from, _)| from == url))?;
        Some(self.0.remove(index).1)
    }
}

/// Where the save dialog starts: the folder of the last download.
pub fn start_dir() -> PathBuf {
    last()
        .and_then(|last| Path::new(&last.path).parent().map(Path::to_path_buf))
        .filter(|dir| dir.is_dir())
        .unwrap_or_else(downloads_dir)
}

/// Move a waiting file to the chosen place. The dialog has asked about replacing a file.
pub fn keep(waiting: &Path, chosen: &Path) -> std::io::Result<()> {
    // Another drive cannot be reached by renaming.
    if fs::rename(waiting, chosen).is_err() {
        fs::copy(waiting, chosen)?;
    }
    discard(waiting);
    Ok(())
}

/// Remove the folder made by `waiting_place`.
pub fn discard(waiting: &Path) {
    if let Some(dir) = waiting.parent().filter(|dir| dir.starts_with(waiting_dir())) {
        let _ = fs::remove_dir_all(dir);
    }
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let t = cleaned.trim().trim_start_matches('.');
    if t.is_empty() {
        "download".into()
    } else {
        t.chars().take(180).collect()
    }
}

pub fn remember(path: &Path, url: &str) {
    let _ = fs::create_dir_all(session_dir());
    let body = LastDownload {
        path: path.display().to_string(),
        url: url.chars().take(500).collect(),
        at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    };
    let _ = fs::write(
        prefs_path(),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".into())
        ),
    );
}

pub fn last() -> Option<LastDownload> {
    let raw = fs::read_to_string(prefs_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_keeps_the_name_the_shop_gave_it() {
        let url = url::Url::parse("https://shop.blackforestautomotive.com/api/file/123?x=1").unwrap();
        let engine = Path::new("/home/desk/Downloads/Invoice 4711.pdf");
        assert_eq!(suggested_name(engine, &url), "Invoice 4711.pdf");
        assert_eq!(suggested_name(Path::new(""), &url), "123");
    }

    #[test]
    fn a_download_waits_until_a_place_is_chosen() {
        let _guard = crate::session::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        let first = waiting_place("a.pdf").unwrap();
        let second = waiting_place("a.pdf").unwrap();
        assert_ne!(first, second);
        fs::write(&first, "new").unwrap();
        let chosen = dir.path().join("chosen.pdf");
        fs::write(&chosen, "old").unwrap();
        keep(&first, &chosen).unwrap();
        assert_eq!(fs::read_to_string(&chosen).unwrap(), "new");
        assert!(!first.parent().unwrap().exists());
        discard(&second);
        assert!(!second.parent().unwrap().exists());
        // A chosen file is never thrown away.
        discard(&chosen);
        assert!(chosen.exists());
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[test]
    fn the_same_address_can_load_twice() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("1.pdf"), dir.path().join("2.pdf"));
        let mut waiting = Waiting::default();
        waiting.add("https://a/", one.clone());
        waiting.add("https://a/", two.clone());
        fs::write(&two, "").unwrap();
        let address = url::Url::from_file_path(&two).unwrap();
        assert_eq!(waiting.take("https://a/", Some(Path::new(address.as_str()))), Some(two));
        assert_eq!(waiting.take("https://b/", None), None);
        assert_eq!(waiting.take("https://a/", None), Some(one));
        assert_eq!(waiting.take("https://a/", None), None);
    }

    #[test]
    fn sanitize_strips_path_bits() {
        // Leading dots stripped after path separators become underscores.
        assert_eq!(sanitize_filename("../../evil.pdf"), "_.._evil.pdf");
        assert_eq!(sanitize_filename(r"C:\Temp\x.pdf"), "C__Temp_x.pdf");
        assert_eq!(sanitize_filename(""), "download");
        assert_eq!(sanitize_filename("ok invoice.pdf"), "ok invoice.pdf");
    }
}
