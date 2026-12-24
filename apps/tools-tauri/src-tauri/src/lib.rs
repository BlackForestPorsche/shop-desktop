pub mod allowlist;
pub mod crash_log;
pub mod autostart_pref;
pub mod bridge_proof;
pub mod desk_bridge;
pub mod desk_ext;
pub mod download_pref;
pub mod follow_pref;
pub mod gate_watch;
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
pub mod labels_windows;
pub mod lock_latch;
pub mod mem_gate;
pub mod migrate_login;
pub mod migrate_pirate;
pub mod native_host;
pub mod offline;
pub mod pirate_board;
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

use gate_watch::GATE;
use labels::LabelsHandle;

use pirate_pref::{read_pirate_idle_enabled, write_pirate_idle_enabled};
use revision::{package_version, revision_label};
use serde::Deserialize;
use services::{follow_enabled, set_follow_enabled, start_core_services};
use session::{
    read_session, shop_home_from_env, WidgetSession, SHOP_BASE,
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
    pub app_root: std::path::PathBuf,
    pub bridge_state: std::sync::Arc<desk_bridge::BridgeState>,
    /// Holds the bridge open. Empty while the services start, or when they failed.
    pub bridge: parking_lot::Mutex<Option<desk_bridge::BridgeHandle>>,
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

/// Runs once per page: menu, start-up and settings can all ask for it.
fn inject_pirate(win: &WebviewWindow) {
    let script = format!(
        "if(!window.__bfPirateBooted){{window.__bfPirateBooted=true;(function(){{{PIRATE_BUNDLE}\n}})();}}"
    );
    match win.eval(&script) {
        Ok(()) => hang_watchdog::mark("pirate inject ok"),
        Err(err) => crash_log::warn(format!("pirate inject failed: {err}")),
    }
}

/// Call the game in the page. Not with events: the shop page may not listen to any.
/// `call` starts with a method name; it waits up to `tries` x 100 ms for the game.
fn call_pirate(win: &WebviewWindow, call: &str, tries: u32) {
    let _ = win.eval(&pirate_call_script(call, tries));
}

fn pirate_call_script(call: &str, tries: u32) -> String {
    format!(
        "(function go(n){{var c=window.__bfPirateChrome;if(c)c.{call};else if(n>0)setTimeout(function(){{go(n-1)}},100)}})({tries});"
    )
}

fn shop_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
        .filter(|win| allowlist::shop_origin_allowed(&webview_url(win)))
}

/// After every full page load, a moment later: with the first paint it froze a slow desk.
/// Skipped under memory pressure and when the overlay is off.
fn inject_pirate_later(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        let snap = mem_gate::snapshot();
        if mem_gate::should_skip_pirate(&snap) {
            hang_watchdog::mark(format!("pirate inject skipped (mem-gate); {}", snap.summary()));
        } else if !(read_pirate_idle_enabled() || pirate_force_inject()) {
            hang_watchdog::mark("pirate inject skipped (pref off)");
        } else if let Some(win) = shop_window(&app) {
            inject_pirate(&win);
        }
    });
}

fn launch_pirate(app: &AppHandle) {
    if let Some(win) = shop_window(app) {
        inject_pirate(&win); // Not there yet when the idle overlay is off.
        call_pirate(&win, "launchGame()", 50);
    }
}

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

/// The sign-in cookie as the shop itself would set it: not readable by page script, and
/// gone when the sign-in ends.
fn gate_cookie_for(token: &str, expires_at: &str) -> tauri::webview::cookie::Cookie<'static> {
    use tauri::webview::cookie::{time::OffsetDateTime, Cookie, SameSite};
    let mut cookie = Cookie::build(("bf_shop_gate", token.to_string()))
        .domain("shop.blackforestautomotive.com")
        .path("/")
        .secure(true)
        .http_only(true)
        .same_site(SameSite::None)
        .build();
    let ends = chrono::DateTime::parse_from_rfc3339(expires_at)
        .ok()
        .and_then(|at| OffsetDateTime::from_unix_timestamp(at.timestamp()).ok());
    if let Some(ends) = ends {
        cookie.set_expires(ends);
    }
    cookie
}

async fn inject_gate_cookie(app: &AppHandle, gate_token: &str, expires_at: &str) -> Result<(), String> {
    if gate_token.is_empty() {
        return Err("the shop sent no sign-in cookie".into());
    }
    let Some(window) = app.get_webview_window("main") else {
        return Err("no main window".into());
    };
    window
        .set_cookie(gate_cookie_for(gate_token, expires_at))
        .map_err(|e| e.to_string())
}

/// Remove every shop sign-in cookie through the native cookie store. The cookie
/// can be HttpOnly, which page script cannot touch. Looks again until they are gone:
/// after that, a new cookie means that somebody signed in (`gate_watch`).
/// Must not run on the main thread: WebView2 deadlocks on cookie reads there.
fn clear_shop_gate_cookies(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let locks = lock_latch::lock_count();
    let mut left = Vec::new();
    for _ in 0..5 {
        let cookies = match shop_gate_cookies(&win) {
            Ok(cookies) => cookies,
            Err(err) => {
                crash_log::warn(format!("could not read the shop cookies: {err}"));
                return;
            }
        };
        left = cookies.iter().map(|c| c.value().to_string()).collect();
        if left.is_empty() {
            break;
        }
        for cookie in cookies {
            if let Err(err) = win.delete_cookie(cookie) {
                crash_log::warn(format!("could not delete the shop sign-in cookie: {err}"));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if !left.is_empty() {
        crash_log::warn("the old shop sign-in cookie is still there after a lock");
    }
    GATE.lock().cleared(locks, left);
}

fn shop_gate_cookies(
    win: &WebviewWindow,
) -> Result<Vec<tauri::webview::cookie::Cookie<'static>>, String> {
    let url = SHOP_BASE.parse::<tauri::Url>().map_err(|e| e.to_string())?;
    let mut cookies = win.cookies_for_url(url).map_err(|e| e.to_string())?;
    cookies.retain(|c| c.name().starts_with("bf_shop_gate"));
    Ok(cookies)
}

/// Window half of every lock: drop the sign-in cookie, then show /unlock.
/// Returns at once. A stuck cookie store delays /unlock by at most 3 seconds.
fn show_locked_window(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let (done, cleared) = std::sync::mpsc::channel();
        let app_cookies = app.clone();
        std::thread::spawn(move || {
            clear_shop_gate_cookies(&app_cookies);
            let _ = done.send(());
        });
        if cleared
            .recv_timeout(std::time::Duration::from_secs(3))
            .is_err()
        {
            crash_log::warn("lock: clearing the sign-in cookie is slow; showing /unlock first");
        }
        navigate_shop(&app, &format!("{SHOP_BASE}/unlock"));
    });
}

/// The shop sign-in cookie the page has now, if it opens the shop.
/// Must not run on the main thread: WebView2 deadlocks on cookie reads there.
fn read_gate_cookie(app: &AppHandle) -> Result<Option<String>, String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    Ok(opening_cookie(&shop_gate_cookies(&win)?).map(|c| c.value().to_string()))
}

fn opening_cookie<'a>(
    cookies: &'a [tauri::webview::cookie::Cookie<'static>],
) -> Option<&'a tauri::webview::cookie::Cookie<'static>> {
    let now = chrono::Utc::now().timestamp_millis();
    cookies
        .iter()
        .find(|c| c.name() == "bf_shop_gate" && gate_watch::opens_the_shop(c.value(), now))
}

/// `read_gate_cookie` for async callers. A stuck cookie store counts as "no cookie".
async fn gate_cookie(app: &AppHandle) -> Option<String> {
    let app = app.clone();
    let read = tauri::async_runtime::spawn_blocking(move || read_gate_cookie(&app));
    match tokio::time::timeout(std::time::Duration::from_secs(3), read).await {
        Ok(Ok(Ok(cookie))) => cookie,
        _ => None,
    }
}

fn is_unlock_url(url: &str) -> bool {
    url.parse::<tauri::Url>()
        .map(|u| u.path().starts_with("/unlock"))
        .unwrap_or(false)
}

/// The page can only be helped by a new cookie while it asks for a PIN. Anywhere else
/// somebody may be typing, so it is left alone (Electron `reloadSpaAfterGateExchange`).
fn leave_unlock_page(app: &AppHandle) {
    if is_unlock_url(&webview_url_safe(app)) {
        navigate_shop(app, &shop_home_from_env());
    }
}

/// Give the window the shared session's sign-in.
async fn exchange_and_inject(app: AppHandle, token: String) {
    if !is_unlock_url(&webview_url_safe(&app)) && gate_cookie(&app).await.is_some() {
        return; // This window is signed in already.
    }
    if exchange_gate(&app, token).await {
        leave_unlock_page(&app);
    }
}

/// Trade the shared session for a sign-in cookie. The page itself is not touched.
async fn exchange_gate(app: &AppHandle, token: String) -> bool {
    let used = token.clone();
    match exchange_widget_session(&token).await {
        Ok(ex) => {
            // Locked, or somebody else signed in, while the shop answered.
            if lock_latch::read_latch().is_some()
                || read_session().map(|s| s.token) != Some(token)
            {
                crash_log::info("exchange reply dropped: the session changed meanwhile");
                return false;
            }
            GATE.lock().begin_store();
            let injected = inject_gate_cookie(app, &ex.gate_token, &ex.expires_at).await;
            let locked = lock_latch::read_latch().is_some();
            GATE.lock().end_store(locked);
            if locked {
                // Locked while the cookie was being stored: clear it again.
                show_locked_window(app);
                return false;
            }
            if let Err(err) = injected {
                eprintln!("gate cookie inject: {err}");
                return false;
            }
            true
        }
        Err(err) => {
            crash_log::warn(format!("no sign-in cookie for the shared session: {err}"));
            if matches!(err, shop_api::ShopApiError::Http(401, _)) {
                // `gate_watch` makes a new session if the page is still signed in.
                shop_api::drop_dead_session(&used);
            }
            false
        }
    }
}

/// Create the desk's shared session from the page's sign-in, for widgets and Desk.
/// One at a time: a second caller finds the session of the first.
async fn session_from_gate(cookie: &str, before: &lock_latch::LockMark, replace: bool) -> bool {
    static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _busy = BUSY.lock().await;
    if !replace && read_session().is_some() {
        return true;
    }
    match shop_api::mint_from_gate(cookie, before).await {
        Ok(_) => {
            hang_watchdog::mark("shared session created from the shop sign-in");
            true
        }
        Err(err) => {
            crash_log::warn(format!("no shared session from the shop sign-in: {err}"));
            let refused = matches!(err, shop_api::ShopApiError::Http(401 | 403, _));
            GATE.lock().failed(cookie, refused, std::time::Instant::now());
            false
        }
    }
}

/// Desk asked and there is no session (Electron `onSessionMiss`): make one from the
/// page's sign-in, never for a page that shows /unlock or while a lock may be coming.
async fn recover_shared_session(app: AppHandle) {
    let before = lock_latch::lock_mark();
    if !may_recover_session(is_unlock_url(&webview_url_safe(&app))) {
        return;
    }
    if let Some(cookie) = gate_cookie(&app).await {
        session_from_gate(&cookie, &before, false).await;
    }
}

/// Also removes an expired session: its file makes every health check of Desk ask again.
fn may_recover_session(on_unlock: bool) -> bool {
    if lock_latch::read_latch().is_some() || session_watch::lock_may_be_pending() || on_unlock {
        return false;
    }
    session::purge_expired_session();
    true
}

/// Electron watches the cookie store and page moves; neither reports to us, so look
/// once a second. Runs on its own thread, see `read_gate_cookie`.
fn watch_shop_sign_in(app: AppHandle) {
    let _ = std::thread::Builder::new()
        .name("bf-gate-watch".into())
        .spawn(move || loop {
            std::thread::sleep(gate_watch::POLL_EVERY);
            check_shop_sign_in(&app);
        });
}

fn check_shop_sign_in(app: &AppHandle) {
    let before = lock_latch::lock_mark();
    let epoch = GATE.lock().epoch();
    let Some(Ok(cookies)) = app.get_webview_window("main").map(|win| shop_gate_cookies(&win)) else {
        return;
    };
    let cookie = opening_cookie(&cookies);
    let url = webview_url_safe(app);
    let session = read_session();
    let seen = gate_watch::Seen {
        epoch,
        cookie_ends: cookie.and_then(|c| c.expires_datetime()).map(|at| at.unix_timestamp()),
        cookie: cookie.map(|c| c.value().to_string()),
        jar_empty: cookies.is_empty(),
        now_ms: chrono::Utc::now().timestamp_millis(),
        on_shop: allowlist::shop_origin_allowed(&url),
        on_unlock: is_unlock_url(&url),
        locks: lock_latch::lock_count(),
        locked: lock_latch::read_latch().is_some(),
        lock_pending: session_watch::lock_may_be_pending(),
        has_session: session.is_some(),
        session_person: session.as_ref().map(|s| s.person.clone()).unwrap_or_default(),
    };
    let step = GATE.lock().next(&seen, std::time::Instant::now());
    match step {
        gate_watch::Step::None => {}
        gate_watch::Step::ClearCookie => clear_shop_gate_cookies(app),
        gate_watch::Step::PageLocked => {
            // A lock or a sign-in that came in meanwhile is newer than what was seen.
            if !lock_latch::locked_since(&before) {
                do_lock_shop(app, "page cookie removed");
            }
        }
        gate_watch::Step::Renew => {
            if let Some(session) = session {
                tauri::async_runtime::block_on(exchange_gate(app, session.token));
            }
        }
        gate_watch::Step::SignedIn { cookie, unlock } => {
            if unlock {
                if !lock_latch::end_lock(&before) {
                    return;
                }
                hang_watchdog::mark("signed in on the shop page: lock ended");
            }
            tauri::async_runtime::block_on(session_from_gate(&cookie, &before, seen.has_session));
        }
        gate_watch::Step::LeaveUnlock => {
            if let Some(session) = session {
                tauri::async_runtime::block_on(exchange_and_inject(app.clone(), session.token));
            }
        }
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
    Ok(open_by_kind(&app, payload.url.trim()).into())
}

fn open_by_kind(app: &AppHandle, raw: &str) -> &'static str {
    match allowlist::classify_url(raw) {
        (allowlist::UrlKind::Shop, Some(href)) => {
            navigate_shop(app, &href);
            "shop"
        }
        (allowlist::UrlKind::Auth, Some(href)) => {
            open_auth_popup(app, &href);
            "auth"
        }
        (allowlist::UrlKind::External, Some(href)) => {
            crash_log::info(format!("external open (blank/open) {href}"));
            let _ = open::that(&href);
            "external"
        }
        _ => "ignore",
    }
}

/// The page or the engine wants a new window (Ctrl+click, middle click, a form with
/// target=_blank). Never a bare one: the link follows the same rules as any other.
/// Not from inside the handler: WebView2 can hang when a window is made there.
fn new_window_rule(
    app: &AppHandle,
) -> impl Fn(tauri::Url, tauri::webview::NewWindowFeatures) -> tauri::webview::NewWindowResponse<tauri::Wry>
       + Send
       + 'static {
    let app = app.clone();
    move |url, _| {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            open_by_kind(&app, url.as_str());
        });
        tauri::webview::NewWindowResponse::Deny
    }
}

fn prompt_site_update_if_changed(app: AppHandle, interactive: bool) {
    if !interactive && tray_chrome::is_hidden(&app) {
        return; // Checked again when the window is opened.
    }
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
                        hard_reload_shop(&app2);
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
    shop_api::lock_local_session("spa");
    show_locked_window(&app);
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
        let before = lock_latch::lock_mark();
        tauri::async_runtime::spawn(async move {
            match mint_widget_session(&person, &pin, &before).await {
                Ok(session) => exchange_and_inject(app, session.token).await,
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
        match lock_latch::publish_session(&session) {
            Ok(true) => {
                let token = session.token.clone();
                tauri::async_runtime::spawn(async move {
                    exchange_and_inject(app, token).await;
                });
            }
            Ok(false) => {
                crash_log::warn("unlock publish rejected — lock latched");
                eprintln!("unlock publish rejected — lock latched");
            }
            Err(_) => {}
        }
    }
    Ok(())
}

#[tauri::command]
fn check_for_updates(app: AppHandle, win: WebviewWindow) -> Result<(), String> {
    require_shop_origin(&win)?;
    prompt_shell_update(app, true);
    Ok(())
}

fn prompt_shell_update(app: AppHandle, interactive: bool) {
    if !interactive && tray_chrome::is_hidden(&app) {
        return;
    }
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
    .user_agent(&browser_user_agent())
    .inner_size(520.0, 760.0)
    .resizable(true)
    .on_new_window(new_window_rule(app))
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
            // Not in the main window: its navigation handler sends sign-in pages back here.
            crash_log::warn(format!("auth popup failed ({err}); opening the browser"));
            let _ = open::that(href);
        }
    }
}

#[tauri::command]
fn labels_status(win: WebviewWindow, state: State<AppState>) -> Result<String, String> {
    require_shop_origin(&win)?;
    let labels = state.labels.read();
    Ok(format!(
        "ok={} owned={} adopted={}\n{}\n{}",
        labels.ok, labels.owned, labels.adopted, labels.url, labels.reason
    ))
}

#[tauri::command]
fn pirate_idle_pref_get(win: WebviewWindow) -> Result<serde_json::Value, String> {
    require_shop_origin(&win)?;
    Ok(serde_json::json!({ "enabled": read_pirate_idle_enabled() }))
}

#[tauri::command]
fn mem_pressure_get(win: WebviewWindow) -> Result<serde_json::Value, String> {
    require_shop_origin(&win)?;
    Ok(mem_gate::pirate_payload(&mem_gate::snapshot()))
}

#[tauri::command]
fn pirate_save_import_get(win: WebviewWindow) -> Result<serde_json::Value, String> {
    require_shop_origin(&win)?;
    Ok(migrate_pirate::pirate_import_payload())
}

#[tauri::command]
fn pirate_idle_pref_set(app: AppHandle, win: WebviewWindow, enabled: bool) -> Result<(), String> {
    require_shop_origin(&win)?;
    set_pirate_idle(app, enabled);
    Ok(())
}

fn set_pirate_idle(app: AppHandle, enabled: bool) {
    write_pirate_idle_enabled(enabled);
    if let Some(win) = shop_window(&app) {
        if enabled {
            inject_pirate(&win);
        }
        call_pirate(&win, &format!("setIdleEnabled({enabled})"), 50);
    }
}

#[tauri::command]
fn tools_revision(win: WebviewWindow, state: State<AppState>) -> Result<serde_json::Value, String> {
    require_shop_origin(&win)?;
    Ok(serde_json::json!({
        "version": package_version(),
        "label": revision_label(&state.app_root),
    }))
}

#[tauri::command]
fn shop_page_came_up(win: WebviewWindow) -> Result<(), String> {
    require_shop_origin(&win)?;
    offline::page_came_up();
    Ok(())
}

#[derive(Deserialize)]
pub struct ShellErrorPayload {
    #[serde(rename = "where")]
    where_: String,
    text: String,
}

#[tauri::command]
fn shell_renderer_error(win: WebviewWindow, payload: ShellErrorPayload) -> Result<(), String> {
    require_shop_origin(&win)?;
    let line = format!("shell error [{}]: {}", payload.where_, payload.text);
    crash_log::error(&line);
    eprintln!("{line}");
    Ok(())
}

#[derive(Deserialize)]
pub struct PirateStatusPayload {
    event: String,
    #[serde(default)]
    reason: String,
}

#[tauri::command]
fn shell_pirate_status(win: WebviewWindow, payload: PirateStatusPayload) -> Result<(), String> {
    require_shop_origin(&win)?;
    let line = format!("pirate status: {} {}", payload.event, payload.reason);
    crash_log::info(&line);
    eprintln!("{line}");
    Ok(())
}

#[derive(Deserialize)]
pub struct PirateRunPayload {
    run: serde_json::Value,
}

#[tauri::command]
async fn pirate_board_submit(
    win: WebviewWindow,
    payload: PirateRunPayload,
) -> Result<serde_json::Value, String> {
    require_shop_origin(&win)?;
    Ok(pirate_board::board(Some(&payload.run)).await)
}

/// Not through page script: that does not run on the engine's own error page.
fn navigate_shop(app: &AppHandle, href: &str) {
    if let (Some(win), Ok(url)) = (app.get_webview_window("main"), href.parse()) {
        offline::watch_load(app);
        if let Err(err) = win.navigate(url) {
            crash_log::warn(format!("could not open {href}: {err}"));
        }
    }
}

fn reload_shop(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        offline::watch_load(app);
        let _ = win.reload();
    }
}

/// What the shop page may use without asking (Electron shop-session-permissions.js).
/// This window never shows another site.
fn shop_permission(kind: tauri::webview::PermissionKind) -> tauri::webview::PermissionResponse {
    use tauri::webview::{PermissionKind as Kind, PermissionResponse as Answer};
    match kind {
        Kind::Notifications | Kind::ClipboardRead => Answer::Allow,
        Kind::Microphone
        | Kind::Camera
        | Kind::Geolocation
        | Kind::DisplayCapture
        | Kind::Midi
        | Kind::Sensors
        | Kind::LocalFonts
        | Kind::WindowManagement => Answer::Deny,
        // "Other" can be the check before Labels on this computer, so the engine decides.
        _ => Answer::Default,
    }
}

fn download_failed(app: &AppHandle, reason: &str) {
    crash_log::warn(format!("download not saved: {reason}"));
    ui_dialog::warn(
        app,
        "Download",
        format!("The file was not saved\n\nTry the download again.\n\n{reason}"),
    );
}

/// Electron's save dialog. Does not wait for the answer.
fn ask_where_to_save(app: &AppHandle, waiting: std::path::PathBuf, url: String) {
    let name = waiting.file_name().and_then(|n| n.to_str()).unwrap_or("download").to_string();
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Save file")
        .set_directory(download_pref::start_dir())
        .set_file_name(name);
    if let Some(win) = app.get_webview_window("main").filter(|_| !tray_chrome::is_hidden(app)) {
        dialog = dialog.set_parent(&win);
    }
    let app = app.clone();
    dialog.save_file(move |chosen| {
        let Some(chosen) = chosen.and_then(|path| path.into_path().ok()) else {
            download_pref::discard(&waiting);
            return;
        };
        // A big file to another drive takes a while: not on the window's thread.
        std::thread::spawn(move || match download_pref::keep(&waiting, &chosen) {
            Ok(()) => {
                download_pref::remember(&chosen, &url);
                let name = chosen.file_name().and_then(|n| n.to_str()).unwrap_or("download");
                let folder = chosen.parent().map(|dir| dir.display().to_string()).unwrap_or_default();
                tray_chrome::notify_best_effort("Download complete", &format!("{name} → {folder}"));
            }
            Err(err) => {
                download_pref::discard(&waiting);
                download_failed(&app, &err.to_string());
            }
        });
    });
}

fn screen_areas(app: &AppHandle) -> Vec<window_state::Area> {
    let screens = app.available_monitors().unwrap_or_default();
    screens
        .iter()
        .map(|screen| {
            let at = screen.position().to_logical::<f64>(screen.scale_factor());
            let size = screen.size().to_logical::<f64>(screen.scale_factor());
            (at.x, at.y, size.width, size.height)
        })
        .collect()
}

/// Minimized and full-screen windows have a place that is not worth keeping.
fn remember_window(win: &WebviewWindow) {
    if win.is_minimized().unwrap_or(false) || win.is_fullscreen().unwrap_or(false) {
        return;
    }
    let (Ok(at), Ok(size), Ok(scale)) = (win.outer_position(), win.inner_size(), win.scale_factor())
    else {
        return;
    };
    let at = at.to_logical::<f64>(scale);
    let size = size.to_logical::<f64>(scale);
    let now = window_state::WindowBounds {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
        maximized: win.is_maximized().unwrap_or(false),
    };
    window_state::save(&window_state::next(window_state::load(), now));
}

/// Fetch the page anew, past the cache, then reload. The engines' own "clear" would also
/// sign the desk out. The page names its scripts by content, so the rest follows.
fn hard_reload_shop(app: &AppHandle) {
    match shop_window(app) {
        Some(win) => {
            offline::watch_load(app);
            let _ = win.eval(
                "fetch(location.href,{cache:'reload'}).catch(function(){}).then(function(){location.reload()})",
            );
        }
        None => reload_shop(app),
    }
}

/// One menu step, or back to the normal size. A step is half a zoom level as in Electron,
/// and a level is 20 percent.
fn zoom(app: &AppHandle, step: Option<i32>) {
    static STEPS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    let steps = zoom_steps(STEPS.load(std::sync::atomic::Ordering::SeqCst), step);
    STEPS.store(steps, std::sync::atomic::Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(zoom_factor(steps));
    }
}

/// Chromium stops at 25 and 500 percent.
fn zoom_steps(now: i32, step: Option<i32>) -> i32 {
    step.map_or(0, |step| (now + step).clamp(-15, 17))
}

fn zoom_factor(steps: i32) -> f64 {
    1.2f64.powf(f64::from(steps) / 2.0)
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


fn build_menu(app: &AppHandle, state: &AppState) -> tauri::Result<Menu<tauri::Wry>> {
    let rev = revision_label(&state.app_root);
    let follow = follow_enabled(&state.bridge_state);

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
    // The predefined Quit item does nothing on Linux.
    let quit = MenuItem::with_id(app, "quit", "Quit", true, Some("CmdOrCtrl+Q"))?;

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

    let rev_item = MenuItem::with_id(app, "revision", &rev, false, None::<&str>)?;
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

    // The predefined items for these do nothing on Windows and Linux.
    let zoom_reset =
        MenuItem::with_id(app, "zoom_reset", "Actual Size", true, Some("CmdOrCtrl+0"))?;
    let zoom_in = MenuItem::with_id(app, "zoom_in", "Zoom In", true, Some("CmdOrCtrl+="))?;
    let zoom_out = MenuItem::with_id(app, "zoom_out", "Zoom Out", true, Some("CmdOrCtrl+-"))?;
    let fullscreen =
        MenuItem::with_id(app, "fullscreen", "Toggle Full Screen", true, Some("F11"))?;
    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &zoom_reset,
            &zoom_in,
            &zoom_out,
            &PredefinedMenuItem::separator(app)?,
            &fullscreen,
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

/// Electron `openFirefoxSignedIn`.
async fn open_firefox_signed_in(app: AppHandle) {
    const TITLE: &str = "Open in Firefox";
    if read_session().is_none() {
        recover_shared_session(app.clone()).await;
    }
    let Some(session) = read_session() else {
        ui_dialog::info(
            &app,
            TITLE,
            "Unlock the shop first\n\nSign in on the unlock screen in this window, then choose Open in Firefox signed in again.",
        );
        return;
    };
    let reason = match shop_api::request_firefox_handoff(&session.token).await {
        Ok(url) => match open::sign_in_link(&url) {
            Ok(()) => return,
            Err(err) => err.to_string(),
        },
        Err(shop_api::ShopApiError::Http(429, _)) => {
            ui_dialog::warn(
                &app,
                TITLE,
                "Could not open Firefox signed in\n\nFirefox was opened signed in several times in the last minute. Wait a minute and try again.",
            );
            return;
        }
        Err(err) => err.to_string(),
    };
    ui_dialog::warn(
        &app,
        TITLE,
        format!("Could not open Firefox signed in\n\nCheck that Firefox is installed and this computer is online, then try again.\n\n{reason}"),
    );
}

pub(crate) fn do_lock_shop(app: &AppHandle, source: &str) {
    shop_api::lock_local_session(source);
    show_locked_window(app);
    hang_watchdog::mark(format!("lock_shop via {source}"));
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
                            "Tools asks where to save each file. After the first download, Ctrl+S opens its folder.\n\n{}",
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
        "reload" => reload_shop(app),
        "hard_reload" => hard_reload_shop(app),
        "quit" => app.exit(0),
        "zoom_reset" => zoom(app, None),
        "zoom_in" => zoom(app, Some(1)),
        "zoom_out" => zoom(app, Some(-1)),
        "fullscreen" => {
            if let Some(win) = app.get_webview_window("main") {
                let full = win.is_fullscreen().unwrap_or(false);
                let _ = win.set_fullscreen(!full);
            }
        }
        "check_site" => prompt_site_update_if_changed(app.clone(), true),
        "lock_shop" => do_lock_shop(app, "menu"),
        "check_updates" => prompt_shell_update(app.clone(), true),
        "pirate_idle" => {
            let next = !read_pirate_idle_enabled();
            set_pirate_idle(app.clone(), next);
        }
        "pirate_launch" => {
            launch_pirate(app);
        }
        "pirate_board" => {
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                let board = pirate_board::board(None).await;
                let text = format!(
                    "Pirate leaderboard · Tools {}\n\n{}",
                    package_version(),
                    pirate_board::detail(&board)
                );
                if board["ok"] == true || board["error"] == "locked" {
                    ui_dialog::info(&app2, "Pirate leaderboard", text);
                } else {
                    ui_dialog::warn(&app2, "Pirate leaderboard", text);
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
                    "The next start of Black Forest Tools opens this version (Tauri)."
                } else {
                    "The next start of Black Forest Tools opens the Electron version."
                },
            );
        }
        "clear_prefer_tauri" => {
            prefer_tauri::clear();
            ui_dialog::info(
                app,
                "Prefer Tauri shell",
                "The next start of Black Forest Tools opens the Electron version.",
            );
        }
        "labels_status" => {
            let labels = state.labels.read().clone();
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move {
                let (running, labels) = labels::look_again(labels).await;
                let text = labels::status_text(running, &labels);
                if running {
                    ui_dialog::info(&app2, "Labels service", text);
                } else {
                    ui_dialog::warn(&app2, "Labels service", text);
                }
            });
        }
        "labels_restart" => {
            let app_root = state.app_root.clone();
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
                        services::labels_down("Labels restart timed out (35s) — fail-soft.")
                    }
                };
                if let Some(st) = app2.try_state::<AppState>() {
                    *st.labels.write() = handle.clone();
                }
                crash_log::info(format!("labels restart: {}", handle.reason));
                ui_dialog::info(&app2, "Labels service", labels::restart_text(&handle));
            });
        }
        "follow_mode" => {
            let next = !follow_enabled(&state.bridge_state);
            set_follow_enabled(&state.bridge_state, next);
        }
        "open_logs" => open_logs_folder(app),
        "about" => {
            // Electron `aboutDetail`.
            let detail = format!(
                "{} · Tauri\n\nThe Black Forest Automotive shop, in its own window.\nThe book, the lot, notes, parts, and crew are the live shop site: nothing is stored in this app, and the site updates by itself.\n\nSigning in here also signs in the Shop Widgets and Black Forest Desk on this computer. Shop → Lock shop locks them all.\n{}",
                revision_label(&state.app_root),
                if state.labels.read().ok {
                    "Repair order labels print through the Labels service, which is running."
                } else {
                    "Repair order labels print through the Labels service. It is not running: choose Labels → Restart Labels service."
                }
            );
            let app2 = app.clone();
            ui_dialog::about(app, detail, move || prompt_shell_update(app2, true));
        }
        "open_firefox" | "open_firefox_help" => {
            let app2 = app.clone();
            tauri::async_runtime::spawn(open_firefox_signed_in(app2));
        }

        _ => {}
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Single-instance-ish: try binding bridge early; second copy fails loudly.
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ));
    builder
        .setup(|app| {
            // Electron requestSingleInstanceLock + second-instance deep-link. First of all:
            // a second copy must not touch ports, services or the login of the first.
            let handle = app.handle().clone();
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
                        tray_chrome::show_main(&app_si);
                    });
                }
            }
            desk_bridge::decide_ports_once();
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
            let state = AppState {
                app_root: labels::resolve_app_root(),
                bridge_state: services::bridge_state_with_follow_pref(),
                bridge: Default::default(),
                labels: parking_lot::RwLock::new(services::labels_down("Labels is starting.")),
            };
            let menu = build_menu(&handle, &state)?;
            app.set_menu(menu)?;
            app.manage(state);

            if let Err(err) = tray_chrome::install_tray(&handle) {
                crash_log::warn(format!("tray unavailable: {err}"));
            }

            let shop = argv_shop.unwrap_or_else(shop_home_from_env);

            download_pref::clear_waiting();
            let app_download = handle.clone();
            let waiting = parking_lot::Mutex::new(download_pref::Waiting::default());

            // Shop Labels Print hardcodes :8080; only a forced LABELS_PORT changes it.
            let labels_port = labels::page_labels_port();
            // Shop Print stays live: the page fetch wrapper attaches this, and the secret is
            // not logged. The shop page can still read the initialization value.
            let labels_secret = serde_json::to_string(&desk_bridge::ensure_bridge_secret())
                .unwrap_or_else(|_| "\"\"".into());
            let labels_port_js = format!(
                "window.__BF_LABELS_PORT__={labels_port};window.__BF_LABELS_URL__='http://127.0.0.1:{labels_port}/';window.__BF_LABELS_SECRET__={labels_secret};"
            );

            // Electron browserUserAgent — avoid bare WebKit “bot” fingerprints on shop.
            let browser_ua = browser_user_agent();
            let app_auth = handle.clone();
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
            .on_new_window(new_window_rule(&handle))
            // Otherwise the page never gets dropped files on Windows.
            .disable_drag_drop_handler()
            .on_permission_request(|_, kind| shop_permission(kind))
            .on_page_load(|win, page| {
                if page.event() == tauri::webview::PageLoadEvent::Finished {
                    inject_pirate_later(win.app_handle().clone());
                }
            })
            .on_navigation(move |url| {
                let raw = url.as_str();
                match allowlist::classify_url(raw) {
                    (allowlist::UrlKind::Shop, _) => true,
                    (allowlist::UrlKind::Auth, _) => {
                        // Sign-in pages never share a window with the shop. Not from in
                        // here: WebView2 can hang when a window is made in this handler.
                        let app = app_auth.clone();
                        let href = raw.to_string();
                        tauri::async_runtime::spawn(async move {
                            open_auth_popup(&app, &href);
                        });
                        false
                    }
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
            .on_download(move |_webview, event| {
                use tauri::webview::DownloadEvent;
                match event {
                    DownloadEvent::Requested { url, destination } => {
                        let suggested = download_pref::suggested_name(destination, &url);
                        crash_log::info(format!("download requested {url}"));
                        match download_pref::waiting_place(&suggested) {
                            Ok(place) => {
                                waiting.lock().add(url.as_str(), place.clone());
                                *destination = place;
                                true
                            }
                            Err(err) => {
                                download_failed(&app_download, &err.to_string());
                                false
                            }
                        }
                    }
                    DownloadEvent::Finished { url, path, success } => {
                        crash_log::info(format!(
                            "download finished ok={success} url={url} path={path:?}"
                        ));
                        let place = waiting.lock().take(url.as_str(), path.as_deref());
                        if let Some(place) = place {
                            if success {
                                ask_where_to_save(&app_download, place, url.to_string());
                            } else {
                                download_pref::discard(&place);
                                download_failed(&app_download, "The shop did not send the whole file.");
                            }
                        }
                        true
                    }
                    _ => true,
                }
            });

            let screens = screen_areas(&handle);
            if let Some(bounds) = window_state::load().filter(|b| window_state::usable(b, &screens)) {
                builder = builder
                    .inner_size(bounds.width, bounds.height)
                    .position(bounds.x, bounds.y)
                    .maximized(bounds.maximized);
            } else {
                builder = builder.inner_size(
                    window_state::DEFAULT_WIDTH,
                    window_state::DEFAULT_HEIGHT,
                );
            }

            offline::watch_load(&handle);
            let win = builder.build()?;
            hang_watchdog::mark("webview main built");

            // Electron Follow: Desk POST /v1/follow → silent shop /job?ro=… navigate.
            {
                let app_follow = handle.clone();
                if let Some(st) = app.try_state::<AppState>() {
                    *st.bridge_state.on_follow_open.write() =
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
                    *st.bridge_state.on_published.write() =
                        Some(std::sync::Arc::new(move |session: WidgetSession| {
                            let app = app_pub.clone();
                            tauri::async_runtime::spawn(async move {
                                exchange_and_inject(app, session.token).await;
                            });
                        }));
                    *st.bridge_state.on_lock.write() =
                        Some(std::sync::Arc::new(move || {
                            show_locked_window(&app_lock);
                            hang_watchdog::mark("desk bridge on_lock → /unlock");
                        }));
                    *st.bridge_state.on_session_miss.write() =
                        Some(std::sync::Arc::new(move || {
                            Box::pin(recover_shared_session(app_miss.clone()))
                        }));
                }
            }

            // Not before the callbacks above are set, and not before the window: a slow
            // Labels start must not keep the shop closed.
            {
                let app_services = handle.clone();
                tauri::async_runtime::spawn(async move {
                    let state = app_services.state::<AppState>();
                    let started = start_core_services(state.bridge_state.clone()).await;
                    crash_log::info(format!(
                        "services up revision={} bridge={} labels_ok={} labels_url={} labels_reason={}",
                        revision_label(&state.app_root),
                        started
                            .bridge
                            .as_ref()
                            .map(|b| format!(":{}", b.port))
                            .unwrap_or_else(|| "down".into()),
                        started.labels.ok,
                        started.labels.url,
                        started.labels.reason
                    ));
                    *state.bridge.lock() = started.bridge;
                    *state.labels.write() = started.labels;
                });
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
                        show_locked_window(&app_v);
                    },
                );
            }
            watch_shop_sign_in(handle.clone());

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
                                // Only the cookie gets the new end time; the page stays.
                                exchange_gate(&app_refresh, next.token).await;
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
                        if let Some(win) = shop_window(&pulse_app) {
                            let level = serde_json::json!(mem_gate::pirate_level(snap.pressure));
                            call_pirate(&win, &format!("setMemPressure({level})"), 0);
                        }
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

            {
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
            }

            let focus_app = handle.clone();
            let persist_win = win.clone();
            win.on_window_event(move |event| {
                if matches!(event, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)) {
                    remember_window(&persist_win);
                }
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    if tray_chrome::close_to_tray(&focus_app) {
                        api.prevent_close();
                    }
                }
                if let tauri::WindowEvent::Focused(true) = event {
                    if site_update::focus_check_is_due() {
                        prompt_site_update_if_changed(focus_app.clone(), false);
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
                let before = lock_latch::lock_mark();
                if lock_latch::still_locked() {
                    hang_watchdog::mark("boot: desk is locked, waiting for a PIN");
                    show_locked_window(&boot_app);
                } else if let Some(session) = read_session() {
                    exchange_and_inject(boot_app, session.token).await;
                } else if let Some(gate) = imported_gate {
                    match shop_api::mint_from_gate(&gate, &before).await {
                        Ok(session) => {
                            crash_log::info("minted session from imported Electron gate cookie");
                            exchange_and_inject(boot_app, session.token).await;
                        }
                        Err(err) => {
                            crash_log::warn(format!(
                                "imported gate mint failed ({err}); injecting cookie only"
                            ));
                            if !lock_latch::still_locked() {
                                let _ = inject_gate_cookie(&boot_app, &gate, "").await;
                            }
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
            shop_page_came_up,
            shell_pirate_status,
            pirate_board_submit,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Black Forest Tools (Tauri)");
}

#[cfg(test)]
mod page_tests {
    #[test]
    fn page_script_cannot_read_the_sign_in_cookie() {
        let cookie = super::gate_cookie_for("v2.1.logan.desk.aa", "2026-12-22T20:00:00.000Z");
        assert_eq!(cookie.http_only(), Some(true));
        assert_eq!(cookie.secure(), Some(true));
        assert_eq!(cookie.expires_datetime().unwrap().unix_timestamp(), 1_797_969_600);
        assert!(super::gate_cookie_for("x", "").expires_datetime().is_none());
    }

    #[test]
    fn an_expired_session_is_only_recovered_once() {
        use crate::session::{peek_session, write_session, WidgetSession};
        let _guard = crate::session::test_env_lock();
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("BF_TOOLS_SESSION_DIR", dir.path());
        let session = |expires_at: &str| WidgetSession {
            token: "tok".into(),
            expires_at: expires_at.into(),
            person: "logan".into(),
            role: "desk".into(),
            login_at: String::new(),
        };
        write_session(&session("2020-01-01T00:00:00.000Z")).unwrap();
        assert!(!super::may_recover_session(true));
        assert!(peek_session().is_some(), "a page on /unlock changes nothing");
        assert!(super::may_recover_session(false));
        assert!(peek_session().is_none());
        write_session(&session("2099-01-01T00:00:00.000Z")).unwrap();
        assert!(super::may_recover_session(false));
        assert!(peek_session().is_some(), "a good session stays");
        crate::session::clear_session().unwrap();
        std::env::remove_var("BF_TOOLS_SESSION_DIR");
    }

    #[test]
    fn the_shop_may_notify_but_not_listen() {
        use tauri::webview::{PermissionKind as Kind, PermissionResponse as Answer};
        assert_eq!(super::shop_permission(Kind::Notifications), Answer::Allow);
        assert_eq!(super::shop_permission(Kind::ClipboardRead), Answer::Allow);
        assert_eq!(super::shop_permission(Kind::Microphone), Answer::Deny);
        assert_eq!(super::shop_permission(Kind::Other), Answer::Default);
    }

    #[test]
    fn zoom_steps_match_electron() {
        assert_eq!(super::zoom_factor(super::zoom_steps(0, Some(2))), 1.2);
        assert_eq!(super::zoom_steps(5, None), 0);
        assert!(super::zoom_factor(super::zoom_steps(17, Some(1))) < 5.0);
        assert!(super::zoom_factor(super::zoom_steps(-15, Some(-1))) > 0.25);
    }

    #[test]
    fn the_call_waits_for_the_game() {
        assert_eq!(
            super::pirate_call_script("launchGame()", 50),
            "(function go(n){var c=window.__bfPirateChrome;if(c)c.launchGame();else if(n>0)setTimeout(function(){go(n-1)},100)})(50);"
        );
    }
}

mod open {
    use std::io;

    /// Only web, mail and phone addresses may leave the app. Anything else
    /// (file paths, `ms-*:` and other handlers) is refused.
    pub fn is_openable(raw: &str) -> bool {
        if raw.chars().any(|c| c.is_control()) {
            return false;
        }
        match url::Url::parse(raw) {
            Ok(url) => matches!(url.scheme(), "http" | "https" | "mailto" | "tel"),
            Err(_) => false,
        }
    }

    pub fn that(url: impl AsRef<str>) -> io::Result<()> {
        let url = url.as_ref();
        if !is_openable(url) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "only web, mail and phone addresses can be opened",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("xdg-open").arg(url).spawn()?;
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(url).spawn()?;
        }
        #[cfg(target_os = "windows")]
        shell_open(url)?;
        Ok(())
    }

    /// Open the one-time sign-in link. Linux shows a command line to every account, so
    /// the browser gets a page that only this user can read (like src/sign-in-page.js).
    #[cfg(target_os = "linux")]
    pub fn sign_in_link(url: &str) -> io::Result<()> {
        use std::process::Command;
        let page = write_sign_in_page(url)?;
        let opened = Command::new("firefox")
            .arg("--new-tab")
            .arg(&page)
            .spawn()
            .or_else(|_| Command::new("xdg-open").arg(&page).spawn());
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(60));
            let _ = std::fs::remove_file(page);
        });
        opened.map(|_| ())
    }

    /// Firefox if it is installed (Electron `firefoxLaunchPlan`), else the normal browser.
    #[cfg(not(target_os = "linux"))]
    pub fn sign_in_link(url: &str) -> io::Result<()> {
        if !is_openable(url) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad sign-in link"));
        }
        let firefox = windows_firefox(&|key| std::env::var(key).ok())
            .into_iter()
            .find(|path| std::path::Path::new(path).is_file());
        match firefox.map(|path| std::process::Command::new(path).args(["--new-tab", url]).spawn()) {
            Some(Ok(_)) => Ok(()),
            _ => that(url),
        }
    }

    /// Where Firefox can be installed on Windows.
    #[cfg(any(not(target_os = "linux"), test))]
    fn windows_firefox(env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
        let local = env("LOCALAPPDATA");
        [
            env("ProgramFiles"),
            env("ProgramFiles(x86)"),
            env("ProgramW6432"),
            local.clone(),
            local.map(|dir| format!("{dir}\\Programs")),
        ]
        .into_iter()
        .flatten()
        .filter(|dir| !dir.is_empty())
        .map(|dir| format!("{dir}\\Mozilla Firefox\\firefox.exe"))
        .collect()
    }

    #[cfg(target_os = "linux")]
    fn write_sign_in_page(url: &str) -> io::Result<std::path::PathBuf> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        if !is_openable(url) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad sign-in link"));
        }
        let href = url
            .replace('&', "&#38;")
            .replace('"', "&#34;")
            .replace('<', "&#60;")
            .replace('>', "&#62;");
        let html = format!(
            "<!doctype html>\n<meta charset=\"utf-8\">\n\
             <meta name=\"referrer\" content=\"no-referrer\">\n\
             <meta http-equiv=\"refresh\" content=\"0;url={href}\">\n\
             <title>Black Forest Shop</title>\n<p><a href=\"{href}\">Open the shop</a></p>\n"
        );
        let mut id = [0u8; 8];
        getrandom::getrandom(&mut id).map_err(|err| io::Error::new(io::ErrorKind::Other, err.to_string()))?;
        let name = format!("blackforest-sign-in-{}.html", hex::encode(id));
        // Snap and Flatpak browsers can read Downloads, but not hidden folders.
        let mut last = io::Error::new(io::ErrorKind::NotFound, "no home folder");
        for dir in [dirs::download_dir(), dirs::home_dir()].into_iter().flatten() {
            let path = dir.join(&name);
            let written = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .and_then(|mut file| file.write_all(html.as_bytes()));
            match written {
                Ok(()) => return Ok(path),
                Err(err) => last = err,
            }
        }
        Err(last)
    }

    /// Hand the address to the default browser as data. `cmd /C start` reads
    /// `&` and `|` in it as command separators, so no command line is used.
    #[cfg(target_os = "windows")]
    fn shell_open(url: &str) -> io::Result<()> {
        use windows::core::{w, PCWSTR};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let result = unsafe {
            ShellExecuteW(
                HWND::default(),
                w!("open"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW reports success with any value above 32.
        if result.0 as usize > 32 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{is_openable, windows_firefox};

        #[test]
        fn firefox_is_looked_for_where_windows_installs_it() {
            let env = |key: &str| match key {
                "ProgramFiles" => Some("C:\\Program Files".to_string()),
                "LOCALAPPDATA" => Some("C:\\Local".to_string()),
                _ => None,
            };
            assert_eq!(
                windows_firefox(&env),
                [
                    "C:\\Program Files\\Mozilla Firefox\\firefox.exe",
                    "C:\\Local\\Mozilla Firefox\\firefox.exe",
                    "C:\\Local\\Programs\\Mozilla Firefox\\firefox.exe",
                ]
            );
        }

        #[test]
        fn only_web_mail_and_phone_addresses_open() {
            assert!(is_openable("https://example.com/?a=1&b=2"));
            assert!(is_openable("http://example.com/"));
            assert!(is_openable("mailto:parts@example.com"));
            assert!(is_openable("tel:+15035550100"));
            assert!(!is_openable("file:///C:/Windows/System32/calc.exe"));
            assert!(!is_openable("ms-settings:display"));
            assert!(!is_openable("calc.exe"));
            assert!(!is_openable("https://example.com/\n&calc"));
        }
    }
}
