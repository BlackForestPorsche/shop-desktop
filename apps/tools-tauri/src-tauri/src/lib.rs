pub mod allowlist;
pub mod crash_log;
pub mod autostart_pref;
pub mod desk_bridge;
pub mod desk_ext;
pub mod download_pref;
pub mod follow_pref;
pub mod hang_watchdog;
pub mod prefer_tauri;
pub mod session_refresh;
pub mod session_watch;
pub mod single_instance;
pub mod site_update;
pub mod labels;
pub mod labels_detect;
pub mod labels_http;
pub mod labels_native;
pub mod labels_ro;
pub mod lock_latch;
pub mod mem_gate;
pub mod migrate_login;
pub mod migrate_pirate;
pub mod pirate_pref;
pub mod process_timeout;
pub mod revision;
pub mod ro_idempotency;
pub mod services;
pub mod session;
pub mod shop_api;
pub mod tray_chrome;
pub mod ui_dialog;
pub mod updates;
pub mod window_state;

use labels::LabelsHandle;
use lock_latch::accepts_publish;
use pirate_pref::{read_pirate_idle_enabled, write_pirate_idle_enabled};
use revision::{package_version, revision_label};
use serde::Deserialize;
use services::{
    follow_enabled, set_follow_enabled, start_core_services_bounded, RuntimeServices,
};
use session::{
    clear_session, read_session, shop_home_from_env, write_session, WidgetSession, SHOP_BASE,
};
use shop_api::{exchange_widget_session, mint_widget_session};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

fn webview_url_safe(app: &AppHandle) -> String {
    app.get_webview_window("main")
        .map(|w| webview_url(&w))
        .unwrap_or_default()
}

fn webview_url(win: &WebviewWindow) -> String {
    win.url()
        .map(|u| u.to_string())
        .unwrap_or_default()
}

fn require_shop_origin(win: &WebviewWindow) -> Result<(), String> {
    let url = webview_url(win);
    if allowlist::shop_origin_allowed(&url) {
        Ok(())
    } else {
        crash_log::warn(format!("blocked native invoke from origin url={url}"));
        Err("native invoke not allowed from this page".into())
    }
}

pub struct AppState {
    pub services: RuntimeServices,
    pub labels: parking_lot::RwLock<LabelsHandle>,
}

const PIRATE_BUNDLE: &str = include_str!("../assets/pirate-shell.bundle.js");
/// Tiny stub only at WebView init — full pirate loads deferred so first paint can't freeze.
const PIRATE_STUB: &str = r#"
(function(){
  try {
    window.__BF_PIRATE_SHELL__ = window.__BF_PIRATE_SHELL__ || { ready:false, deferred:true };
  } catch (e) {}
})();
"#;
const INJECT_JS: &str = include_str!("inject.js");

fn pirate_force_inject() -> bool {
    std::env::var("BF_PIRATE_INJECT")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn parse_unlock_session(body: &str) -> Option<WidgetSession> {
    let data: serde_json::Value = serde_json::from_str(body).ok()?;
    let obj = data.as_object()?;
    // Nested unlock shapes
    let root = obj
        .get("result")
        .and_then(|v| v.as_object())
        .unwrap_or(obj);
    let token = root
        .get("token")
        .or_else(|| root.get("widgetToken"))
        .or_else(|| root.get("accessToken"))
        .or_else(|| root.get("bearer"))
        .and_then(|v| v.as_str())?;
    let expires_at = root
        .get("expiresAt")
        .or_else(|| root.get("widgetExpiresAt"))
        .and_then(|v| v.as_str())?;
    Some(WidgetSession {
        token: token.to_string(),
        expires_at: expires_at.to_string(),
        person: root
            .get("person")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase(),
        role: root
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        login_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    })
}

fn parse_person_pin(body: &str) -> Option<(String, String)> {
    // form or json
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let person = v
            .get("person")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let pin = v.get("pin").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if !person.is_empty() && !pin.is_empty() {
            return Some((person, pin));
        }
    }
    let mut person = String::new();
    let mut pin = String::new();
    for part in body.split('&') {
        let mut kv = part.splitn(2, '=');
        let k = kv.next().unwrap_or("");
        let v = kv.next().unwrap_or("");
        let decoded = urlencoding_decode(v);
        if k == "person" {
            person = decoded.trim().to_lowercase();
        } else if k == "pin" {
            pin = decoded;
        }
    }
    if !person.is_empty() && !pin.is_empty() {
        Some((person, pin))
    } else {
        None
    }
}

fn urlencoding_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = &s[i + 1..i + 3];
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn inject_gate_cookie(app: &AppHandle, gate_token: &str) -> Result<(), String> {
    if gate_token.is_empty() {
        return Ok(());
    }
    let Some(window) = app.get_webview_window("main") else {
        return Err("no main window".into());
    };
    // Prefer WebView cookie jar (SameSite=None / Secure) — desk from-gate/exchange path.
    let cookie = tauri::webview::cookie::Cookie::build(("bf_shop_gate", gate_token.to_string()))
        .domain("shop.blackforestautomotive.com")
        .path("/")
        .secure(true)
        .http_only(false)
        .same_site(tauri::webview::cookie::SameSite::None)
        .build();
    if let Err(err) = window.set_cookie(cookie) {
        eprintln!("set_cookie failed ({err}); falling back to document.cookie");
        let script = format!(
            r#"(function(){{try{{document.cookie="bf_shop_gate={}; path=/; Secure; SameSite=None";}}catch(e){{}}}})();"#,
            gate_token.replace('\\', "\\\\").replace('"', "\\\"")
        );
        window.eval(&script).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn clear_shop_gate_cookies(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.eval(
            r#"(function(){try{document.cookie="bf_shop_gate=; path=/; Max-Age=0; Secure; SameSite=None";}catch(e){}})();"#,
        );
    }
}

async fn exchange_and_inject(app: AppHandle, token: String) {
    match exchange_widget_session(&token).await {
        Ok(ex) => {
            if let Err(err) = inject_gate_cookie(&app, &ex.gate_token).await {
                eprintln!("gate cookie inject: {err}");
            } else if let Some(win) = app.get_webview_window("main") {
                let _ = win.eval("location.reload()");
            }
        }
        Err(err) => eprintln!("exchange failed: {err}"),
    }
}

#[derive(Deserialize)]
pub struct BodyPayload {
    body: String,
}

#[derive(Deserialize)]
pub struct UrlPayload {
    url: String,
}

/// Electron `setWindowOpenHandler` / target=_blank classify — shop navigates, auth stays,
/// external/mailto opens OS.
#[tauri::command]
fn open_classified_url(app: AppHandle, win: WebviewWindow, payload: UrlPayload) -> Result<String, String> {
    require_shop_origin(&win)?;
    let raw = payload.url.trim();
    match allowlist::classify_url(raw) {
        (allowlist::UrlKind::Shop, Some(href)) => {
            navigate_shop(&app, &href);
            Ok("shop".into())
        }
        (allowlist::UrlKind::Auth, Some(href)) => {
            open_auth_popup(&app, &href);
            Ok("auth".into())
        }
        (allowlist::UrlKind::External, Some(href)) => {
            crash_log::info(format!("external open (blank/open) {href}"));
            let _ = open::that(&href);
            Ok("external".into())
        }
        (allowlist::UrlKind::Ignore, _) => Ok("ignore".into()),
        (allowlist::UrlKind::External, None) | (allowlist::UrlKind::Shop, None) | (allowlist::UrlKind::Auth, None) => {
            Ok("ignore".into())
        }
    }
}

fn prompt_site_update_if_changed(app: AppHandle, interactive: bool) {
    if !site_update::try_begin_check() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let result = site_update::check_for_site_update(interactive).await;
        site_update::end_check();
        match result {
            Ok(check) if check.changed => {
                if !site_update::try_begin_prompt() {
                    return;
                }
                let stamp = check.stamp.clone();
                let detail = check.detail.clone();
                let app2 = app.clone();
                ui_dialog::site_update_reload_or_later(&app, detail, move |reload| {
                    site_update::end_prompt();
                    if reload {
                        site_update::clear_snooze();
                        site_update::remember_stamp(&stamp);
                        if let Some(win) = app2.get_webview_window("main") {
                            let _ = win.eval("location.reload(true)");
                        }
                    } else {
                        site_update::snooze_stamp(&stamp);
                        hang_watchdog::mark("site update snoozed (Later)");
                    }
                });
            }
            Ok(check) if interactive => {
                ui_dialog::info(&app, "Check for site updates", check.detail);
            }
            Ok(_) => {}
            Err(err) if interactive => {
                ui_dialog::warn(&app, "Check for site updates", err);
            }
            Err(err) => {
                crash_log::warn(format!("background site update check failed: {err}"));
            }
        }
    });
}

#[tauri::command]
fn shop_lock(app: AppHandle, win: WebviewWindow, state: State<AppState>) -> Result<(), String> {
    require_shop_origin(&win)?;
    if let Some(session) = read_session() {
        lock_latch::set_latch("spa", &session::session_id(&session));
        let token = session.token.clone();
        let _ = clear_session();
        tauri::async_runtime::spawn(async move {
            shop_api::revoke_widget_session(&token).await;
        });
    } else {
        lock_latch::set_latch("spa", "");
        let _ = clear_session();
    }
    navigate_shop(&app, &format!("{SHOP_BASE}/unlock"));
    let _ = app.emit("tools://locked", ());
    let _ = state;
    Ok(())
}

#[tauri::command]
fn shop_unlock_creds(
    app: AppHandle,
    win: WebviewWindow,
    payload: BodyPayload,
) -> Result<(), String> {
    require_shop_origin(&win)?;
    if let Some((person, pin)) = parse_person_pin(&payload.body) {
        tauri::async_runtime::spawn(async move {
            match mint_widget_session(&person, &pin).await {
                Ok(session) => {
                    lock_latch::clear_latch();
                    exchange_and_inject(app, session.token).await;
                }
                Err(err) => {
                    crash_log::warn(format!("mint from PIN failed: {err}"));
                    eprintln!("mint from PIN failed: {err}");
                }
            }
        });
    }
    Ok(())
}

#[tauri::command]
fn shop_unlock_json(
    app: AppHandle,
    win: WebviewWindow,
    payload: BodyPayload,
) -> Result<(), String> {
    require_shop_origin(&win)?;
    if let Some(session) = parse_unlock_session(&payload.body) {
        if !accepts_publish(&session) {
            crash_log::warn("unlock publish rejected — lock latched");
            eprintln!("unlock publish rejected — lock latched");
            return Ok(());
        }
        if write_session(&session).is_ok() {
            lock_latch::clear_latch();
            let token = session.token.clone();
            tauri::async_runtime::spawn(async move {
                exchange_and_inject(app, token).await;
            });
        }
    }
    Ok(())
}

#[tauri::command]
fn check_for_updates(app: AppHandle, _state: State<AppState>) {
    prompt_shell_update(app, true);
}

fn prompt_shell_update(app: AppHandle, interactive: bool) {
    if !updates::try_begin_shell_check() {
        return;
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        hang_watchdog::mark(if interactive {
            "check_for_updates"
        } else {
            "check_for_updates_background"
        });
        let info = updates::check_shell_update().await;
        updates::end_shell_check();
        if !info.available {
            if interactive {
                // Hop download stays on Electron — never offer Switch-to-Tauri from this shell.
                ui_dialog::info(
                    &app2,
                    "Check for updates",
                    updates::up_to_date_dialog_detail(&info),
                );
            }
            return;
        }
        let key = updates::shell_update_key(&info);
        if !interactive && updates::shell_snoozed_for(&key) {
            return;
        }
        if !updates::try_begin_shell_prompt() {
            return;
        }
        if info.mode == "git" {
            let detail = info.detail.clone();
            let root = info.root.clone();
            let app3 = app2.clone();
            let key2 = key.clone();
            // Never blocking_show from async — GTK/WebKit deadlock risk (logan-a8 freeze).
            let mut builder = app2
                .dialog()
                .message(detail)
                .kind(MessageDialogKind::Info)
                .title("Check for updates")
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Update and restart".into(),
                    "Later".into(),
                ));
            if let Some(win) = app2.get_webview_window("main") {
                builder = builder.parent(&win);
            }
            builder.show(move |apply| {
                updates::end_shell_prompt();
                if !apply {
                    // Later / dismiss — session quiet for this tip; never quit or restart.
                    updates::snooze_shell_key(&key2);
                    hang_watchdog::mark("shell update dismissed (Later) — quiet until newer tip/restart");
                    return;
                }
                updates::clear_shell_snooze();
                if let Some(root) = root {
                    match updates::apply_git_update(&root) {
                        Ok(msg) => {
                            ui_dialog::info(&app3, "Update applied", msg);
                            app3.restart();
                        }
                        Err(err) => {
                            ui_dialog::warn(&app3, "Update failed", err);
                        }
                    }
                }
            });
        } else {
            // tauri-demo (and other non-git): informational only — never download/hop/restart/quit.
            // Under Hard mem, skip the modal on background checks (A8 soak: dialog + Hard → process gone).
            if !interactive {
                let snap = mem_gate::snapshot();
                if matches!(snap.pressure, mem_gate::Pressure::Hard) {
                    updates::end_shell_prompt();
                    // Dismiss this tip for the session so Hard-mem defer does not re-pop every tick.
                    updates::snooze_shell_key(&key);
                    hang_watchdog::mark(format!(
                        "shell update available mode={} — deferred (mem-gate HARD); {}",
                        info.mode,
                        snap.summary()
                    ));
                    return;
                }
            }
            hang_watchdog::mark(format!("shell update available mode={}", info.mode));
            let detail = if interactive {
                format!(
                    "{}\n\nHop policy: reinstall from the public tauri-demo release if needed. This shell does not download hop assets or flip the shop site.",
                    info.detail
                )
            } else {
                info.detail.clone()
            };
            let key2 = key.clone();
            let mut builder = app2
                .dialog()
                .message(detail)
                .kind(MessageDialogKind::Info)
                .title("Check for updates")
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "OK".into(),
                    "Later".into(),
                ));
            if let Some(win) = app2.get_webview_window("main") {
                builder = builder.parent(&win);
            }
            builder.show(move |accepted| {
                updates::end_shell_prompt();
                // OK / Later / dismiss — session quiet for this tip; never quit.
                updates::snooze_shell_key(&key2);
                hang_watchdog::mark(if accepted {
                    "shell update acknowledged (OK); dismissed for session"
                } else {
                    "shell update dismissed (Later) — quiet until newer tip/restart"
                });
            });
        }
    });
}

/// Electron `browserUserAgent` — Chrome-like so shop does not treat the shell as a bot.
fn browser_user_agent() -> String {
    if let Ok(forced) = std::env::var("BF_TOOLS_USER_AGENT") {
        let t = forced.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    #[cfg(target_os = "macos")]
    {
        return "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15".into();
    }
    #[cfg(target_os = "windows")]
    {
        return "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36".into();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36".into()
    }
}

fn open_auth_popup(app: &AppHandle, href: &str) {
    const AUTH_LABEL: &str = "auth";
    if let Some(existing) = app.get_webview_window(AUTH_LABEL) {
        let _ = existing.eval(&format!("location.href = {}", serde_json::json!(href)));
        let _ = existing.unminimize();
        let _ = existing.set_focus();
        return;
    }
    let app_nav = app.clone();
    let built = WebviewWindowBuilder::new(
        app,
        AUTH_LABEL,
        WebviewUrl::External(href.parse().expect("auth url")),
    )
    .title("Sign in")
    .inner_size(520.0, 760.0)
    .resizable(true)
    .on_navigation(move |url| {
        let raw = url.as_str();
        match allowlist::classify_url(raw) {
            (allowlist::UrlKind::Auth, _) => true,
            (allowlist::UrlKind::Shop, Some(shop_href)) => {
                navigate_shop(&app_nav, &shop_href);
                if let Some(auth) = app_nav.get_webview_window(AUTH_LABEL) {
                    let _ = auth.close();
                }
                false
            }
            (allowlist::UrlKind::External, Some(ext)) => {
                let _ = open::that(&ext);
                false
            }
            _ => false,
        }
    })
    .build();
    match built {
        Ok(_) => hang_watchdog::mark("auth popup opened"),
        Err(err) => {
            crash_log::warn(format!("auth popup failed ({err}); navigating main WebView"));
            navigate_shop(app, href);
        }
    }
}

#[tauri::command]
fn labels_status(state: State<AppState>) -> String {
    let labels = state.labels.read();
    format!(
        "ok={} owned={} adopted={}\n{}\n{}",
        labels.ok, labels.owned, labels.adopted, labels.url, labels.reason
    )
}

#[tauri::command]
fn pirate_idle_pref_get() -> serde_json::Value {
    serde_json::json!({ "enabled": read_pirate_idle_enabled() })
}

#[tauri::command]
fn mem_pressure_get() -> serde_json::Value {
    mem_gate::pirate_payload(&mem_gate::snapshot())
}

#[tauri::command]
fn pirate_save_import_get() -> serde_json::Value {
    migrate_pirate::pirate_import_payload()
}

#[tauri::command]
fn pirate_idle_pref_set(app: AppHandle, enabled: bool) {
    write_pirate_idle_enabled(enabled);
    let _ = app.emit("shell://pirate-idle-pref", serde_json::json!({ "enabled": enabled }));
    if enabled {
        if let Some(win) = app.get_webview_window("main") {
            hang_watchdog::mark("pirate inject on pref enable");
            if let Err(err) = win.eval(PIRATE_BUNDLE) {
                crash_log::warn(format!("pirate inject on enable failed: {err}"));
            }
        }
    }
}

#[tauri::command]
fn tools_revision(state: State<AppState>) -> serde_json::Value {
    serde_json::json!({
        "version": package_version(),
        "label": revision_label(&state.services.app_root),
    })
}

#[derive(Deserialize)]
pub struct ShellErrorPayload {
    #[serde(rename = "where")]
    where_: String,
    text: String,
}

#[tauri::command]
fn shell_renderer_error(app: AppHandle, payload: ShellErrorPayload) {
    let line = format!("shell error [{}]: {}", payload.where_, payload.text);
    crash_log::error(&line);
    eprintln!("{line}");
    let lower = payload.text.to_ascii_lowercase();
    if lower.contains("net::")
        || lower.contains("failed to load")
        || lower.contains("err_internet")
        || lower.contains("err_name_not_resolved")
        || lower.contains("err_connection")
    {
        show_offline_page(&app);
    }
}

#[derive(Deserialize)]
pub struct PirateStatusPayload {
    event: String,
    #[serde(default)]
    reason: String,
}

#[tauri::command]
fn shell_pirate_status(payload: PirateStatusPayload) {
    let line = format!("pirate status: {} {}", payload.event, payload.reason);
    crash_log::info(&line);
    eprintln!("{line}");
}

#[derive(Deserialize)]
pub struct PirateRunPayload {
    run: serde_json::Value,
}

#[tauri::command]
async fn pirate_board_submit(payload: PirateRunPayload) -> Result<serde_json::Value, String> {
    let token = read_session().map(|s| s.token).unwrap_or_default();
    if token.is_empty() {
        return Ok(serde_json::json!({
            "ok": false,
            "message": "Sign in on this desk. A score posts only while that person is signed in."
        }));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let res = client
        .post(format!("{SHOP_BASE}/api/widget/pirate-board"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .json(&payload.run)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    let body: serde_json::Value = res.json().await.unwrap_or(serde_json::json!({}));
    Ok(serde_json::json!({ "ok": status == 200, "status": status, "body": body }))
}

fn navigate_shop(app: &AppHandle, href: &str) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.eval(&format!("location.href = {}", serde_json::json!(href)));
    }
}

/// Electron Help → Open logs folder (crash reports).
fn open_logs_folder(app: &AppHandle) {
    let path = crash_log::log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        let opened = open_path_best_effort(dir);
        if !opened {
            ui_dialog::info(
                app,
                "Logs folder",
                format!("Could not open the folder.\n\n{}", dir.display()),
            );
        }
    }
}

fn open_path_best_effort(path: &std::path::Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(path).spawn().is_ok()
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .is_ok()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = path;
        false
    }
}

fn ensure_offline_page() -> std::path::PathBuf {
    let dest = session::session_dir().join("offline.html");
    if !dest.is_file() {
        let _ = std::fs::create_dir_all(session::session_dir());
        let html = include_str!("../../public/offline.html");
        let _ = std::fs::write(&dest, html);
    }
    dest
}

fn show_offline_page(app: &AppHandle) {
    let path = ensure_offline_page();
    let url = format!("file://{}", path.display());
    crash_log::warn(format!("showing offline page at {url}"));
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.eval(&format!("location.href = {}", serde_json::json!(url)));
    }
}

fn build_menu(app: &AppHandle, state: &AppState) -> tauri::Result<Menu<tauri::Wry>> {
    let rev = revision_label(&state.services.app_root);
    let follow = follow_enabled(&state.services.bridge_state);

    let shop_home = MenuItem::with_id(app, "shop_home", "Shop home", true, Some("Alt+Home"))?;
    let back = MenuItem::with_id(app, "back", "Back", true, Some("Alt+Left"))?;
    let forward = MenuItem::with_id(app, "forward", "Forward", true, Some("Alt+Right"))?;
    let reload = MenuItem::with_id(app, "reload", "Reload", true, Some("CmdOrCtrl+R"))?;
    let hard_reload = MenuItem::with_id(
        app,
        "hard_reload",
        "Reload and pick up site updates",
        true,
        Some("CmdOrCtrl+Shift+R"),
    )?;
    let check_site = MenuItem::with_id(app, "check_site", "Check for site updates", true, None::<&str>)?;
    let open_firefox = MenuItem::with_id(
        app,
        "open_firefox",
        "Open in Firefox signed in",
        true,
        Some("CmdOrCtrl+Shift+F"),
    )?;
    let lock_shop = MenuItem::with_id(
        app,
        "lock_shop",
        "Lock shop (widgets + this window)",
        true,
        Some("CmdOrCtrl+Shift+L"),
    )?;
    let save_page = MenuItem::with_id(
        app,
        "save_download",
        "Save page / last download…",
        true,
        Some("CmdOrCtrl+S"),
    )?;
    let quit = PredefinedMenuItem::quit(app, Some("Quit"))?;

    let shop = Submenu::with_items(
        app,
        "Shop",
        true,
        &[
            &shop_home,
            &back,
            &forward,
            &PredefinedMenuItem::separator(app)?,
            &open_firefox,
            &PredefinedMenuItem::separator(app)?,
            &reload,
            &hard_reload,
            &PredefinedMenuItem::separator(app)?,
            &check_site,
            &PredefinedMenuItem::separator(app)?,
            &save_page,
            &lock_shop,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let labels_status = MenuItem::with_id(
        app,
        "labels_status",
        "Labels service status…",
        true,
        None::<&str>,
    )?;
    let labels_restart =
        MenuItem::with_id(app, "labels_restart", "Restart Labels service", true, None::<&str>)?;
    let labels_menu = Submenu::with_items(app, "Labels", true, &[&labels_status, &labels_restart])?;

    let rev_item = MenuItem::with_id(app, "revision", &rev, true, None::<&str>)?;
    let check_updates =
        MenuItem::with_id(app, "check_updates", "Check for updates", true, None::<&str>)?;
    let follow_item = CheckMenuItem::with_id(
        app,
        "follow_mode",
        "Follow AllData R/O",
        true,
        follow,
        None::<&str>,
    )?;
    let pirate_idle = CheckMenuItem::with_id(
        app,
        "pirate_idle",
        "Pirate idle overlay",
        true,
        read_pirate_idle_enabled(),
        None::<&str>,
    )?;
    let pirate_launch =
        MenuItem::with_id(app, "pirate_launch", "Launch pirate game", true, None::<&str>)?;
    let pirate_board =
        MenuItem::with_id(app, "pirate_board", "Pirate leaderboard", true, None::<&str>)?;
    let enable_autostart =
        MenuItem::with_id(app, "enable_autostart", "Start at login (enable)", true, None::<&str>)?;
    let disable_autostart =
        MenuItem::with_id(app, "disable_autostart", "Start at login (disable)", true, None::<&str>)?;
    let prefer_tauri_item = CheckMenuItem::with_id(
        app,
        "prefer_tauri",
        "Prefer Tauri shell (next launch)",
        true,
        prefer_tauri::is_prefer(),
        None::<&str>,
    )?;
    let clear_prefer = MenuItem::with_id(
        app,
        "clear_prefer_tauri",
        "Clear prefer → Electron default",
        true,
        None::<&str>,
    )?;
    let settings = Submenu::with_items(
        app,
        "Settings",
        true,
        &[
            &rev_item,
            &check_updates,
            &PredefinedMenuItem::separator(app)?,
            &follow_item,
            &pirate_idle,
            &pirate_launch,
            &pirate_board,
            &PredefinedMenuItem::separator(app)?,
            &prefer_tauri_item,
            &clear_prefer,
            &PredefinedMenuItem::separator(app)?,
            &enable_autostart,
            &disable_autostart,
            &PredefinedMenuItem::separator(app)?,
            &labels_status,
            &labels_restart,
            &PredefinedMenuItem::separator(app)?,
            // Electron Settings also exposes Firefox handoff (Shop + Settings).
            &open_firefox,
            &lock_shop,
        ],
    )?;

    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;

    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &PredefinedMenuItem::actual_size(app, None)?,
            &PredefinedMenuItem::zoom_in(app, None)?,
            &PredefinedMenuItem::zoom_out(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;

    let about = MenuItem::with_id(app, "about", "About Black Forest Tools", true, None::<&str>)?;
    let open_logs = MenuItem::with_id(
        app,
        "open_logs",
        "Open logs folder (crash reports)",
        true,
        None::<&str>,
    )?;
    let open_firefox_help = MenuItem::with_id(
        app,
        "open_firefox_help",
        "Open this page in Firefox signed in",
        true,
        None::<&str>,
    )?;
    let help = Submenu::with_items(app, "Help", true, &[&open_firefox_help, &open_logs, &about])?;

    Menu::with_items(app, &[&shop, &labels_menu, &settings, &edit, &view, &help])
}

pub(crate) fn do_lock_shop(app: &AppHandle, source: &str) {
    if let Some(session) = read_session() {
        lock_latch::set_latch(source, &session::session_id(&session));
        let token = session.token.clone();
        tauri::async_runtime::spawn(async move {
            shop_api::revoke_widget_session(&token).await;
        });
    } else {
        lock_latch::set_latch(source, "");
        let _ = clear_session();
    }
    navigate_shop(app, &format!("{SHOP_BASE}/unlock"));
    hang_watchdog::mark(format!("lock_shop via {source}"));
}

fn want_global_shortcut() -> bool {
    if std::env::var("BF_SKIP_GLOBAL_SHORTCUT")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        return std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some();
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

fn handle_menu(app: &AppHandle, id: &str, state: &AppState) {
    match id {
        "shop_home" => navigate_shop(app, &shop_home_from_env()),
        "save_download" => {
            if let Some(last) = download_pref::last() {
                let path = std::path::PathBuf::from(&last.path);
                let folder = path.parent().map(|p| p.to_path_buf()).unwrap_or_else(download_pref::downloads_dir);
                if path.is_file() {
                    let _ = open_path_best_effort(&folder);
                    tray_chrome::notify_best_effort(
                        "Downloads",
                        &format!("Last file: {}", path.file_name().and_then(|s| s.to_str()).unwrap_or("download")),
                    );
                } else if open_path_best_effort(&folder) {
                    tray_chrome::notify_best_effort("Downloads", &folder.display().to_string());
                } else {
                    ui_dialog::info(
                        app,
                        "Downloads",
                        format!(
                            "Last download was recorded but the file is gone.\n\nFolder:\n{}",
                            folder.display()
                        ),
                    );
                }
            } else {
                let folder = download_pref::downloads_dir();
                let _ = std::fs::create_dir_all(&folder);
                if !open_path_best_effort(&folder) {
                    ui_dialog::info(
                        app,
                        "Downloads",
                        format!(
                            "Shop file downloads save to:\n\n{}\n\nCmd/Ctrl+S opens this folder after the first download.",
                            folder.display()
                        ),
                    );
                }
            }
        }
        "back" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.eval("history.back()");
            }
        }
        "forward" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.eval("history.forward()");
            }
        }
        "reload" | "hard_reload" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.eval("location.reload(true)");
            }
        }
        "check_site" => prompt_site_update_if_changed(app.clone(), true),
        "lock_shop" => do_lock_shop(app, "menu"),
        "check_updates" => check_for_updates(app.clone(), app.state::<AppState>()),
        "pirate_idle" => {
            let next = !read_pirate_idle_enabled();
            pirate_idle_pref_set(app.clone(), next);
        }
        "pirate_launch" => {
            let _ = app.emit("shell://launch-pirate", ());
        }
        "pirate_board" => {
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                match pirate_board_submit(PirateRunPayload {
                    run: serde_json::json!({}),
                })
                .await
                {
                    Ok(body) => ui_dialog::info(&app2, "Pirate leaderboard", body.to_string()),
                    Err(err) => ui_dialog::warn(&app2, "Pirate leaderboard", err),
                }
            });
        }
        "enable_autostart" => {
            use tauri_plugin_autostart::ManagerExt;
            match app.autolaunch().enable() {
                Ok(()) => {
                    autostart_pref::write_user_enabled(true);
                    ui_dialog::info(
                        app,
                        "Autostart",
                        "Start at login enabled for Black Forest Tools (Tauri).",
                    );
                }
                Err(err) => ui_dialog::warn(
                    app,
                    "Autostart",
                    format!("Could not enable autostart: {err}"),
                ),
            };
        }
        "disable_autostart" => {
            use tauri_plugin_autostart::ManagerExt;
            match app.autolaunch().disable() {
                Ok(()) => {
                    autostart_pref::write_user_enabled(false);
                    ui_dialog::info(
                        app,
                        "Autostart",
                        "Start at login disabled for Black Forest Tools (Tauri).",
                    );
                }
                Err(err) => ui_dialog::warn(
                    app,
                    "Autostart",
                    format!("Could not disable autostart: {err}"),
                ),
            };
        }
        "prefer_tauri" => {
            let next = !prefer_tauri::is_prefer();
            prefer_tauri::set_prefer(next);
            ui_dialog::info(
                app,
                "Prefer Tauri shell",
                if next {
                    "Marker set. Next Tools launch (via shop-desktop launcher) prefers Tauri when Cap’n cutover is ready. Electron remains default until then."
                } else {
                    "Prefer marker cleared — launcher stays on Electron."
                },
            );
        }
        "clear_prefer_tauri" => {
            prefer_tauri::clear();
            ui_dialog::info(
                app,
                "Prefer Tauri shell",
                "Prefer marker cleared — Electron remains the shipping default.",
            );
        }
        "labels_status" => {
            let detail = {
                let labels = state.labels.read();
                format!(
                    "ok={} owned={} adopted={}\n{}\n{}\n{}\nbridge=:{}",
                    labels.ok,
                    labels.owned,
                    labels.adopted,
                    labels.url,
                    labels.reason,
                    labels_native::describe_native_status(),
                    desk_bridge::bridge_port()
                )
            };
            ui_dialog::info(app, "Labels service", detail);
        }
        "labels_restart" => {
            let app_root = state.services.app_root.clone();
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                hang_watchdog::mark("labels_restart");
                let handle = match tokio::time::timeout(
                    std::time::Duration::from_secs(35),
                    labels::restart_labels_server(&app_root),
                )
                .await
                {
                    Ok(h) => h,
                    Err(_) => {
                        hang_watchdog::mark("labels_restart TIMEOUT");
                        LabelsHandle {
                            ok: false,
                            owned: false,
                            adopted: false,
                            port: labels::labels_port(),
                            url: labels::labels_url(labels::labels_port()),
                            reason: "Labels restart timed out (35s) — fail-soft.".into(),
                            pid: None,
                        }
                    }
                };
                if let Some(st) = app2.try_state::<AppState>() {
                    *st.labels.write() = handle.clone();
                }
                ui_dialog::info(&app2, "Labels service", handle.reason);
            });
        }
        "follow_mode" => {
            let next = !follow_enabled(&state.services.bridge_state);
            set_follow_enabled(&state.services.bridge_state, next);
        }
        "open_logs" => open_logs_folder(app),
        "about" => {
            let detail = format!(
                "Black Forest Tools (Tauri)\n{}\n\nElectron remains the shipping default until Cap’n enables the prefer-tauri-shell hop.\nPrefer marker: {}\nDesk bridge :{} (side-by-side {}) · Labels :{} · pirate deferred.\nCrash log: {}\nHang log: {}",
                revision_label(&state.services.app_root),
                if prefer_tauri::is_prefer() { "ON" } else { "off" },
                desk_bridge::bridge_port(),
                if desk_bridge::side_by_side_enabled() {
                    "on"
                } else {
                    "off / cutover"
                },
                labels::labels_port(),
                crash_log::log_path().display(),
                hang_watchdog::hang_log_path().display()
            );
            ui_dialog::info(app, "About Black Forest Tools", detail);
        }
        "open_firefox" | "open_firefox_help" => {
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(session) = read_session() {
                    match shop_api::request_firefox_handoff(&session.token).await {
                        Ok(url) => {
                            let _ = open::that(url);
                        }
                        Err(err) => {
                            ui_dialog::warn(
                                &app2,
                                "Firefox",
                                format!("Firefox handoff failed: {err}"),
                            );
                        }
                    }
                } else {
                    let _ = open::that(SHOP_BASE);
                }
            });
        }
        "revision" => {
            // Alpha revision history click — open commit history for this shell.
            let url = "https://github.com/BlackForestPorsche/shop-desktop/commits/cursor/tools-tauri-demo-672d";
            let _ = open::that(url);
            tray_chrome::notify_best_effort(
                "Black Forest Tools",
                &format!("Revision history · {}", revision_label(&state.services.app_root)),
            );
        }
        _ => {}
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Single-instance-ish: try binding bridge early; second copy fails loudly.
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ));
    if want_global_shortcut() {
        // Fail-soft later if register fails; skip entirely without a display (CI).
        builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }
    builder
        .setup(|app| {
            let mem = mem_gate::snapshot();
            hang_watchdog::start(format!(
                "boot bridge=:{} labels=:{} side_by_side={} {}",
                desk_bridge::bridge_port(),
                labels::labels_port(),
                desk_bridge::side_by_side_enabled(),
                mem.summary()
            ));
            crash_log::mirror_session_dir_note();
            crash_log::info(format!(
                "boot bridge=:{} labels=:{} side_by_side={} {}",
                desk_bridge::bridge_port(),
                labels::labels_port(),
                desk_bridge::side_by_side_enabled(),
                mem.summary()
            ));
            if matches!(mem.pressure, mem_gate::Pressure::Hard | mem_gate::Pressure::Warn) {
                crash_log::warn(format!(
                    "memory gate {}: Electron remains safer under swap pressure",
                    mem.summary()
                ));
            }
            updates::clear_legacy_snooze_file();
            let (migration, imported_gate) = migrate_login::ensure_login_migration();
            crash_log::info(format!(
                "login migration had_shared_session={} imported_gate={}",
                migration.had_shared_session, migration.imported_gate_cookie
            ));
            let pirate_mig = migrate_pirate::ensure_pirate_migration();
            crash_log::info(format!(
                "pirate migration had_save={} had_sound={}",
                pirate_mig.save.is_some(),
                pirate_mig.sound.is_some()
            ));

            if want_global_shortcut() {
                use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
                // Electron parity: lock even when Tools is unfocused (second monitor).
                match app.global_shortcut().on_shortcut(
                    "CmdOrCtrl+Shift+L",
                    |app, _shortcut, event| {
                        if event.state == ShortcutState::Pressed {
                            do_lock_shop(app, "global-shortcut");
                        }
                    },
                ) {
                    Ok(()) => hang_watchdog::mark("global shortcut CmdOrCtrl+Shift+L registered"),
                    Err(err) => {
                        crash_log::warn(format!(
                            "global shortcut register failed (menu accelerator still works): {err}"
                        ));
                    }
                }
            }

            let handle = app.handle().clone();
            // Cap’n: demo/cutover must not steal login. Keep OS autostart off unless
            // Settings → enable wrote userEnabled (or BF_TAURI_KEEP_AUTOSTART=1).
            {
                use tauri_plugin_autostart::ManagerExt;
                let keep = std::env::var("BF_TAURI_KEEP_AUTOSTART")
                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    .unwrap_or(false);
                if keep || autostart_pref::read_user_enabled() {
                    hang_watchdog::mark("autostart policy: leave enabled (user/env)");
                } else if let Err(err) = app.autolaunch().disable() {
                    crash_log::warn(format!("autostart disable on boot failed (fail-soft): {err}"));
                } else {
                    hang_watchdog::mark("autostart policy: disabled (Electron default posture)");
                }
            }
            hang_watchdog::mark("setup block_on start_core_services_bounded");
            let services = tauri::async_runtime::block_on(start_core_services_bounded())?;
            hang_watchdog::mark("setup services returned");
            crash_log::info(format!(
                "services up revision={} bridge={} labels_ok={} labels_url={} labels_reason={}",
                revision_label(&services.app_root),
                services
                    .bridge
                    .as_ref()
                    .map(|b| format!(":{}", b.port))
                    .unwrap_or_else(|| "down".into()),
                services.labels.ok,
                services.labels.url,
                services.labels.reason
            ));
            let labels = parking_lot::RwLock::new(services.labels.clone());
            let state = AppState { services, labels };
            let menu = build_menu(&handle, &state)?;
            app.set_menu(menu)?;
            app.manage(state);

            if let Err(err) = tray_chrome::install_tray(&handle) {
                crash_log::warn(format!("tray unavailable: {err}"));
            }

            // Electron requestSingleInstanceLock + second-instance deep-link.
            let argv_shop = single_instance::shop_url_from_argv(std::env::args());
            match single_instance::claim(argv_shop.as_deref()) {
                single_instance::ClaimResult::Secondary => {
                    crash_log::info(
                        "another Tools Tauri copy owns the window — exiting (Electron second-instance parity)",
                    );
                    std::process::exit(0);
                }
                single_instance::ClaimResult::Primary => {
                    let app_si = handle.clone();
                    single_instance::spawn_listener(move |url| {
                        if let Some(href) = &url {
                            navigate_shop(&app_si, href);
                        }
                        if let Some(win) = app_si.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.set_focus();
                        }
                    });
                }
            }
            let shop = argv_shop.unwrap_or_else(shop_home_from_env);

            let _ = ensure_offline_page();
            let downloads_dir = session::session_dir().join("downloads");
            let _ = std::fs::create_dir_all(&downloads_dir);

            // Shop Labels Print hardcodes :8080 — point WebView at Tauri Labels port.
            let labels_port = labels::labels_port();
            let labels_port_js = format!(
                "window.__BF_LABELS_PORT__={labels_port};window.__BF_LABELS_URL__='http://127.0.0.1:{labels_port}/';"
            );

            // Electron browserUserAgent — avoid bare WebKit “bot” fingerprints on shop.
            let browser_ua = browser_user_agent();
            let mut builder = WebviewWindowBuilder::new(
                app,
                "main",
                WebviewUrl::External(shop.parse().expect("shop url")),
            )
            .title("Black Forest Tools")
            .min_inner_size(window_state::MIN_WIDTH, window_state::MIN_HEIGHT)
            .user_agent(&browser_ua)
            .initialization_script(PIRATE_STUB)
            .initialization_script(&labels_port_js)
            .initialization_script(INJECT_JS)
            .on_navigation(|url| {
                let raw = url.as_str();
                match allowlist::classify_url(raw) {
                    (allowlist::UrlKind::Shop, _) | (allowlist::UrlKind::Auth, _) => true,
                    (allowlist::UrlKind::Ignore, _) => true,
                    (allowlist::UrlKind::External, Some(href)) => {
                        crash_log::info(format!("external open {href}"));
                        let _ = open::that(&href);
                        false
                    }
                    (allowlist::UrlKind::External, None) => {
                        crash_log::warn(format!("blocked navigation to {raw}"));
                        false
                    }
                }
            })
            .on_download(|_webview, event| {
                use tauri::webview::DownloadEvent;
                match event {
                    DownloadEvent::Requested { url, destination } => {
                        let suggested = url
                            .path_segments()
                            .and_then(|s| s.last())
                            .unwrap_or("download")
                            .to_string();
                        let dest = download_pref::unique_destination(&suggested);
                        crash_log::info(format!(
                            "download requested {} → {}",
                            url,
                            dest.display()
                        ));
                        *destination = dest;
                        true
                    }
                    DownloadEvent::Finished { url, path, success } => {
                        crash_log::info(format!(
                            "download finished ok={success} url={url} path={path:?}"
                        ));
                        if success {
                            if let Some(p) = path {
                                download_pref::remember(&p, &url.to_string());
                                let name = p
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("download");
                                tray_chrome::notify_best_effort(
                                    "Download complete",
                                    &format!("{name} → {}", download_pref::downloads_dir().display()),
                                );
                            }
                        }
                        true
                    }
                    _ => true,
                }
            });

            if let Some(bounds) = window_state::load() {
                builder = builder
                    .inner_size(bounds.width, bounds.height)
                    .position(bounds.x, bounds.y);
            } else {
                builder = builder.inner_size(
                    window_state::DEFAULT_WIDTH,
                    window_state::DEFAULT_HEIGHT,
                );
            }

            let win = builder.build()?;
            hang_watchdog::mark("webview main built");
            let _ = ensure_offline_page();

            // Electron Follow: Desk POST /v1/follow → silent shop /job?ro=… navigate.
            {
                let app_follow = handle.clone();
                if let Some(st) = app.try_state::<AppState>() {
                    *st.services.bridge_state.on_follow_open.write() =
                        Some(std::sync::Arc::new(move |href: String| {
                            navigate_shop(&app_follow, &href);
                            crash_log::info(format!("follow: open {href}"));
                        }));
                }
            }

            // Desk publish / lock / session-miss → WebView (Electron desk bridge parity).
            {
                let app_pub = handle.clone();
                let app_lock = handle.clone();
                let app_miss = handle.clone();
                if let Some(st) = app.try_state::<AppState>() {
                    *st.services.bridge_state.on_published.write() =
                        Some(std::sync::Arc::new(move |session: WidgetSession| {
                            lock_latch::clear_latch();
                            let app = app_pub.clone();
                            tauri::async_runtime::spawn(async move {
                                exchange_and_inject(app, session.token).await;
                            });
                        }));
                    *st.services.bridge_state.on_lock.write() =
                        Some(std::sync::Arc::new(move || {
                            clear_shop_gate_cookies(&app_lock);
                            navigate_shop(&app_lock, &format!("{SHOP_BASE}/unlock"));
                            hang_watchdog::mark("desk bridge on_lock → /unlock");
                        }));
                    *st.services.bridge_state.on_session_miss.write() =
                        Some(std::sync::Arc::new(move |_expired: bool| {
                            let url = webview_url_safe(&app_miss);
                            if url.contains("/unlock") {
                                return;
                            }
                            let app = app_miss.clone();
                            tauri::async_runtime::spawn(async move {
                                if let Some(session) = read_session() {
                                    exchange_and_inject(app, session.token).await;
                                } else if let Some(gate) = migrate_login::try_read_electron_gate_cookie()
                                {
                                    let _ = inject_gate_cookie(&app, &gate).await;
                                }
                            });
                        }));
                }
            }

            // Shared widget-session.json watcher (Plasma / other writers).
            {
                let app_w = handle.clone();
                let app_v = handle.clone();
                session_watch::start(
                    move |session| {
                        hang_watchdog::mark("session_watch publish");
                        let app = app_w.clone();
                        tauri::async_runtime::spawn(async move {
                            exchange_and_inject(app, session.token).await;
                        });
                    },
                    move || {
                        hang_watchdog::mark("session_watch vanish");
                        clear_shop_gate_cookies(&app_v);
                        navigate_shop(&app_v, &format!("{SHOP_BASE}/unlock"));
                    },
                );
            }

            // Capture shop stamp after first paint; background Check every 3m (Electron).
            {
                let app_stamp = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                    if let Ok(stamp) = site_update::fetch_shop_stamp().await {
                        site_update::remember_stamp(&stamp);
                        hang_watchdog::mark("site stamp captured");
                    }
                    loop {
                        tokio::time::sleep(site_update::UPDATE_EVERY).await;
                        prompt_site_update_if_changed(app_stamp.clone(), false);
                    }
                });
            }

            // Electron shell update timer (6h) + first background check ~20s.
            {
                let app_shell = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                    prompt_shell_update(app_shell.clone(), false);
                    loop {
                        tokio::time::sleep(updates::SHELL_UPDATE_EVERY).await;
                        prompt_shell_update(app_shell.clone(), false);
                    }
                });
            }

            // Electron SESSION_REFRESH_EVERY_MS — renew Bearer before expiry + re-exchange.
            {
                let app_refresh = handle.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(session_refresh::REFRESH_EVERY).await;
                        match session_refresh::renew_shared_session_if_due().await {
                            Ok(Some(next)) => {
                                hang_watchdog::mark("session refresh rotated Bearer");
                                exchange_and_inject(app_refresh.clone(), next.token).await;
                            }
                            Ok(None) => {}
                            Err(err) => {
                                crash_log::warn(format!("session refresh tick: {err}"));
                            }
                        }
                    }
                });
            }

            // Soft throttle pulse — Cap’n Soft/Hard → pirate FPS/fleet caps (even before inject).
            {
                let pulse_app = handle.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        let snap = mem_gate::snapshot();
                        let _ = pulse_app.emit("shell://mem-pressure", mem_gate::pirate_payload(&snap));
                        if matches!(snap.pressure, mem_gate::Pressure::Hard | mem_gate::Pressure::Warn)
                        {
                            hang_watchdog::mark(format!(
                                "mem-pressure pulse level={} {}",
                                mem_gate::pirate_level(snap.pressure),
                                snap.summary()
                            ));
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                    }
                });
            }

            // Defer pirate bundle until after first paint — always-on init script froze logan-a8.
            // Skip under hard memory/swap pressure (prefer Electron).
            {
                let win_pirate = win.clone();
                let app_mem = handle.clone();
                let boot_mem = mem_gate::snapshot();
                if matches!(boot_mem.pressure, mem_gate::Pressure::Hard) {
                    hang_watchdog::mark(format!(
                        "mem-gate HARD at boot — pirate skipped; {}",
                        boot_mem.summary()
                    ));
                    ui_dialog::warn(
                        &app_mem,
                        "Low memory",
                        format!(
                            "This desk is under heavy swap/RAM pressure ({}). Pirate overlay stays off; Electron remains the safer default. Override: BF_TAURI_IGNORE_MEM_GATE=1",
                            boot_mem.summary()
                        ),
                    );
                }
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                    let snap = mem_gate::snapshot();
                    if mem_gate::should_skip_pirate(&snap) {
                        hang_watchdog::mark(format!(
                            "pirate inject skipped (mem-gate); {}",
                            snap.summary()
                        ));
                        return;
                    }
                    let enabled = read_pirate_idle_enabled() || pirate_force_inject();
                    if !enabled {
                        hang_watchdog::mark("pirate inject skipped (pref off)");
                        return;
                    }
                    hang_watchdog::mark("pirate deferred inject begin");
                    match win_pirate.eval(PIRATE_BUNDLE) {
                        Ok(()) => hang_watchdog::mark("pirate deferred inject ok"),
                        Err(err) => {
                            hang_watchdog::mark(format!("pirate deferred inject FAIL-SOFT: {err}"));
                            crash_log::warn(format!("pirate inject failed: {err}"));
                        }
                    }
                });
            }

            let persist_win = win.clone();
            win.on_window_event(move |event| {
                if let tauri::WindowEvent::Moved(pos) = event {
                    if let Ok(size) = persist_win.inner_size() {
                        let scale = persist_win.scale_factor().unwrap_or(1.0);
                        window_state::save(&window_state::WindowBounds {
                            x: f64::from(pos.x),
                            y: f64::from(pos.y),
                            width: f64::from(size.width) / scale,
                            height: f64::from(size.height) / scale,
                            maximized: persist_win.is_maximized().unwrap_or(false),
                        });
                    }
                }
                if let tauri::WindowEvent::Resized(size) = event {
                    if let Ok(pos) = persist_win.outer_position() {
                        let scale = persist_win.scale_factor().unwrap_or(1.0);
                        window_state::save(&window_state::WindowBounds {
                            x: f64::from(pos.x),
                            y: f64::from(pos.y),
                            width: f64::from(size.width) / scale,
                            height: f64::from(size.height) / scale,
                            maximized: persist_win.is_maximized().unwrap_or(false),
                        });
                    }
                }
                if let tauri::WindowEvent::Destroyed = event {
                    single_instance::clear();
                    crash_log::info("window destroyed — cleared tauri-instance.lock");
                }
            });

            // Boot: shared Bearer exchange, else imported Electron gate cookie.
            let boot_app = handle.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(session) = read_session() {
                    exchange_and_inject(boot_app, session.token).await;
                } else if let Some(gate) = imported_gate {
                    match shop_api::mint_from_gate(&gate).await {
                        Ok(session) => {
                            crash_log::info("minted session from imported Electron gate cookie");
                            exchange_and_inject(boot_app, session.token).await;
                        }
                        Err(err) => {
                            crash_log::warn(format!(
                                "imported gate mint failed ({err}); injecting cookie only"
                            ));
                            let _ = inject_gate_cookie(&boot_app, &gate).await;
                        }
                    }
                }
            });

            let _ = win;
            Ok(())
        })
        .on_menu_event(|app, event| {
            if let Some(state) = app.try_state::<AppState>() {
                handle_menu(&app, event.id().as_ref(), state.inner());
            }
        })
        .invoke_handler(tauri::generate_handler![
            shop_lock,
            shop_unlock_creds,
            shop_unlock_json,
            open_classified_url,
            check_for_updates,
            labels_status,
            pirate_idle_pref_get,
            pirate_idle_pref_set,
            mem_pressure_get,
            pirate_save_import_get,
            tools_revision,
            shell_renderer_error,
            shell_pirate_status,
            pirate_board_submit,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Black Forest Tools (Tauri)");
}

mod open {
    pub fn that(url: impl AsRef<str>) -> std::io::Result<()> {
        let url = url.as_ref();
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("xdg-open").arg(url).spawn()?;
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(url).spawn()?;
        }
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("cmd")
                .args(["/C", "start", "", url])
                .spawn()?;
        }
        Ok(())
    }
}
