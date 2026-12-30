//! Desk native messaging: the browser starts this program and asks for the bridge secret
//! (same protocol and manifests as src/desk-bridge-native-host.js and -install.js, but
//! without Node). Never logs the secret; nothing but the framed reply goes to stdout.

use crate::desk_bridge::{cached_desk_origins, ensure_bridge_secret, DESK_GECKO_ID};
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const HOST_NAME: &str = "com.blackforestautomotive.desk_bridge";
const MAX_MESSAGE: u32 = 1024 * 1024;

/// Answer the browser if it started this program. Then the program must end: call this
/// before anything else in `main`.
pub fn serve_if_asked() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !asked(&args) {
        return false;
    }
    if is_desk(&args, |origin| cached_desk_origins(origin).contains(origin)) {
        let _ = serve(&mut io::stdin().lock(), &mut io::stdout().lock(), ensure_bridge_secret);
    }
    true
}

/// Chrome and Edge pass the address of the extension, Firefox the manifest and the add-on id.
fn asked(args: &[String]) -> bool {
    args.iter().any(|arg| arg.starts_with("chrome-extension://") || arg == DESK_GECKO_ID)
}

/// Only a Desk with a known or listed id gets the secret, also when the manifest that the
/// browser reads allows more (an old one, or one that somebody changed).
fn is_desk(args: &[String], known: impl Fn(&str) -> bool) -> bool {
    match args.iter().find(|arg| arg.starts_with("chrome-extension://")) {
        Some(origin) => known(origin.trim_end_matches('/')),
        None => args.iter().any(|arg| arg == DESK_GECKO_ID),
    }
}

fn serve(input: &mut impl Read, output: &mut impl Write, secret: impl Fn() -> String) -> io::Result<()> {
    let mut length = [0u8; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_ne_bytes(length);
    if length == 0 || length > MAX_MESSAGE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0u8; length as usize];
    input.read_exact(&mut body)?;
    let message: Value = serde_json::from_slice(&body)?;
    let reply = if message.get("type").and_then(Value::as_str) != Some("getBridgeSecret") {
        json!({ "ok": false, "error": "unknown_type" })
    } else {
        match secret() {
            secret if secret.len() >= 32 => json!({ "ok": true, "secret": secret }),
            _ => json!({ "ok": false, "error": "bridge_secret_unavailable" }),
        }
    };
    let reply = reply.to_string();
    output.write_all(&(reply.len() as u32).to_ne_bytes())?;
    output.write_all(reply.as_bytes())?;
    output.flush()
}

/// Tell the browsers of this user where the host is. `origins`: installed Desk extensions.
pub fn install(origins: &std::collections::HashSet<String>) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let var = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let program = host_program(exe, var("APPIMAGE"), var("APPDIR"));
    if cfg!(windows) {
        match crate::session::ensure_session_dir() {
            Ok(dir) => install_windows(&dir, &program, origins, &add_registry_value),
            Err(err) => crate::crash_log::warn(format!("Desk native host not registered: {err}")),
        }
    } else if let (Some(home), Some(config)) = (dirs::home_dir(), dirs::config_dir()) {
        install_linux(&home, &config, &program, origins);
    }
}

/// An AppImage runs from a folder that is gone after it quits; the image itself stays.
/// Started from another AppImage, this program inherits the variables of that one.
fn host_program(exe: PathBuf, image: Option<PathBuf>, dir: Option<PathBuf>) -> PathBuf {
    // The path of the running program has no links in it.
    let dir = dir.filter(|dir| dir.is_absolute()).and_then(|dir| dir.canonicalize().ok());
    match image.filter(|image| image.is_file()) {
        Some(image) if dir.is_some_and(|dir| exe.starts_with(dir)) => image,
        _ => exe,
    }
}

fn manifest(program: &Path, allowed_key: &str, allowed: Vec<String>) -> String {
    let mut manifest = json!({
        "name": HOST_NAME,
        "description": "Black Forest Desk bridge secret",
        "path": program,
        "type": "stdio",
    });
    manifest[allowed_key] = json!(allowed);
    format!("{manifest:#}\n")
}

fn firefox_manifest(program: &Path) -> String {
    manifest(program, "allowed_extensions", vec![DESK_GECKO_ID.into()])
}

fn chromium_manifest(program: &Path, origins: &std::collections::HashSet<String>) -> String {
    let mut allowed: Vec<String> = origins
        .iter()
        .filter(|origin| origin.starts_with("chrome-extension://"))
        .map(|origin| format!("{origin}/"))
        .collect();
    allowed.sort();
    manifest(program, "allowed_origins", allowed)
}

/// False when this one could not be written: the other browsers still get theirs.
fn write(file: &Path, text: &str) -> bool {
    let made = file.parent().map_or(Ok(()), std::fs::create_dir_all);
    let written = made.and_then(|()| std::fs::write(file, text));
    if let Err(err) = &written {
        crate::crash_log::warn(format!("Desk native host: {} not written: {err}", file.display()));
    }
    written.is_ok()
}

fn install_linux(
    home: &Path,
    config: &Path,
    program: &Path,
    origins: &std::collections::HashSet<String>,
) {
    let file = format!("{HOST_NAME}.json");
    for dir in [".mozilla", "snap/firefox/common/.mozilla", ".var/app/org.mozilla.firefox/.mozilla"] {
        let path = home.join(dir).join("native-messaging-hosts").join(&file);
        write(&path, &firefox_manifest(program));
    }
    for dir in ["google-chrome", "chromium", "microsoft-edge"] {
        let path = config.join(dir).join("NativeMessagingHosts").join(&file);
        write(&path, &chromium_manifest(program, origins));
    }
}

fn install_windows(
    dir: &Path,
    program: &Path,
    origins: &std::collections::HashSet<String>,
    register: &dyn Fn(&str, &Path),
) {
    let firefox = dir.join(format!("{HOST_NAME}.firefox.json"));
    let chromium = dir.join(format!("{HOST_NAME}.chromium.json"));
    let firefox_ready = write(&firefox, &firefox_manifest(program));
    let chromium_ready = write(&chromium, &chromium_manifest(program, origins));
    for (browser, file, ready) in [
        ("Mozilla", &firefox, firefox_ready),
        ("Google\\Chrome", &chromium, chromium_ready),
        ("Microsoft\\Edge", &chromium, chromium_ready),
        ("Chromium", &chromium, chromium_ready),
    ] {
        if ready {
            register(&format!("HKCU\\Software\\{browser}\\NativeMessagingHosts\\{HOST_NAME}"), file);
        }
    }
}

fn add_registry_value(key: &str, file: &Path) {
    let mut command = std::process::Command::new("reg");
    command.args(["add", key, "/ve", "/t", "REG_SZ", "/d"]).arg(file).arg("/f");
    let ran = crate::process_timeout::run(&mut command, std::time::Duration::from_secs(10));
    if ran.code != 0 {
        crate::crash_log::warn(format!("Desk native host: {}", ran.reason("registry not written")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(message: &str, secret: &str) -> Value {
        let mut input = (message.len() as u32).to_ne_bytes().to_vec();
        input.extend(message.as_bytes());
        let mut output = Vec::new();
        serve(&mut input.as_slice(), &mut output, || secret.to_string()).unwrap();
        let length = u32::from_ne_bytes(output[..4].try_into().unwrap()) as usize;
        assert_eq!(output.len(), 4 + length);
        serde_json::from_slice(&output[4..]).unwrap()
    }

    #[test]
    fn the_browser_gets_the_secret_in_one_frame() {
        let secret = "s".repeat(64);
        let request = r#"{"type":"getBridgeSecret"}"#;
        assert_eq!(ask(request, &secret), json!({ "ok": true, "secret": secret }));
        assert_eq!(ask(request, "")["error"], "bridge_secret_unavailable");
        assert_eq!(ask(r#"{"type":"nope"}"#, &secret), json!({ "ok": false, "error": "unknown_type" }));
        let too_long = u32::MAX.to_ne_bytes();
        assert!(serve(&mut too_long.as_slice(), &mut Vec::new(), String::new).is_err());
    }

    #[test]
    fn only_a_browser_starts_the_host() {
        let asked = |args: &[&str]| asked(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert!(asked(&["chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk/", "--parent-window=0"]));
        assert!(asked(&["/home/x/.mozilla/host.json", DESK_GECKO_ID]));
        assert!(!asked(&["--autostart"]));
        assert!(!asked(&["https://shop.blackforestautomotive.com/job?ro=1"]));
    }

    #[test]
    fn only_a_known_desk_gets_the_secret() {
        let is_desk = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            is_desk(&args, |origin| origins().contains(origin))
        };
        let other = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/";
        assert!(is_desk(&["chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk/", "--parent-window=0"]));
        assert!(is_desk(&["/home/x/.mozilla/host.json", DESK_GECKO_ID]));
        assert!(!is_desk(&[other, "--parent-window=0"]));
        assert!(!is_desk(&[other, DESK_GECKO_ID]));
    }

    fn origins() -> std::collections::HashSet<String> {
        [
            "chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk".to_string(),
            "moz-extension://aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string(),
        ]
        .into()
    }

    fn read(file: PathBuf) -> Value {
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }

    #[test]
    fn linux_browsers_find_the_host() {
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join(".config");
        install_linux(home.path(), &config, Path::new("/opt/Tools.AppImage"), &origins());
        let file = format!("{HOST_NAME}.json");
        let firefox = read(home.path().join(".mozilla/native-messaging-hosts").join(&file));
        assert_eq!(firefox["path"], "/opt/Tools.AppImage");
        assert_eq!(firefox["allowed_extensions"], json!([DESK_GECKO_ID]));
        for browser in ["google-chrome", "chromium", "microsoft-edge"] {
            let found = read(config.join(browser).join("NativeMessagingHosts").join(&file));
            assert_eq!(
                found["allowed_origins"],
                json!(["chrome-extension://dghgdpkokecjeffbkghjahhhipdhlnkk/"])
            );
        }
    }

    #[test]
    fn only_its_own_appimage_is_the_host() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let (image, dir) = (root.join("Tools.AppImage"), root.join("mount"));
        std::fs::write(&image, "").unwrap();
        std::fs::create_dir(&dir).unwrap();
        let host = |exe: &Path, dir: Option<&Path>| {
            host_program(exe.into(), Some(image.clone()), dir.map(Path::to_path_buf))
        };
        let inside = dir.join("usr/bin/tools");
        assert_eq!(host(&inside, Some(&dir)), image);
        for exe in [root.join("tools"), root.join("mount2/tools")] {
            assert_eq!(host(&exe, Some(&dir)), exe);
        }
        assert_eq!(host(&inside, None), inside);
        assert_eq!(host(&inside, Some(Path::new(""))), inside);
        assert_eq!(host_program(inside.clone(), Some(root.join("gone")), Some(dir)), inside);
    }

    #[test]
    fn one_unwritable_browser_does_not_stop_the_others() {
        let home = tempfile::tempdir().unwrap();
        let config = home.path().join(".config");
        std::fs::create_dir(&config).unwrap();
        // A file where a folder belongs: also root cannot write below it.
        std::fs::write(home.path().join(".mozilla"), "").unwrap();
        std::fs::write(config.join("google-chrome"), "").unwrap();
        install_linux(home.path(), &config, Path::new("/opt/tools"), &origins());
        let file = format!("{HOST_NAME}.json");
        let snap = home.path().join("snap/firefox/common/.mozilla/native-messaging-hosts");
        assert_eq!(read(snap.join(&file))["path"], "/opt/tools");
        for browser in ["chromium", "microsoft-edge"] {
            let found = read(config.join(browser).join("NativeMessagingHosts").join(&file));
            assert_eq!(found["path"], "/opt/tools");
        }

        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(format!("{HOST_NAME}.firefox.json"))).unwrap();
        let keys = std::cell::RefCell::new(Vec::new());
        let register = |key: &str, _: &Path| keys.borrow_mut().push(key.to_string());
        install_windows(dir.path(), Path::new("tools.exe"), &origins(), &register);
        let keys = keys.into_inner();
        assert!(keys.len() == 3 && !keys.iter().any(|key| key.contains("Mozilla")), "{keys:?}");
    }

    #[test]
    fn windows_browsers_find_the_host() {
        let dir = tempfile::tempdir().unwrap();
        let keys = std::cell::RefCell::new(Vec::new());
        let register = |key: &str, file: &Path| {
            keys.borrow_mut().push((key.to_string(), read(file.to_path_buf())));
        };
        install_windows(dir.path(), Path::new("C:\\Tools\\tools.exe"), &origins(), &register);
        let keys = keys.into_inner();
        assert_eq!(keys.len(), 4);
        for (key, manifest) in keys {
            assert!(key.starts_with("HKCU\\Software\\") && key.ends_with(HOST_NAME));
            assert_eq!(manifest["path"], "C:\\Tools\\tools.exe");
            let firefox = key.contains("Mozilla");
            assert_eq!(manifest.get("allowed_extensions").is_some(), firefox, "{key}");
            assert_eq!(manifest.get("allowed_origins").is_some(), !firefox, "{key}");
        }
    }
}
