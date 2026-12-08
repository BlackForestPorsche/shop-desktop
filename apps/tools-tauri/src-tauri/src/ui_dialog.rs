//! Non-blocking dialogs — `blocking_show` from async/tokio can deadlock GTK/WebKit.
//! Prefer these helpers so the UI stays fail-soft under load.
//!
//! Always parent to the main webview when present so Linux GTK/portal dialogs do not
//! leave the shell without a focused owner (dismiss must never quit Tools).

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

pub fn info(app: &AppHandle, title: &str, message: impl Into<String>) {
    let message = message.into();
    crate::hang_watchdog::mark(format!("dialog_info title={title}"));
    let mut builder = app
        .dialog()
        .message(message)
        .kind(MessageDialogKind::Info)
        .title(title.to_string());
    if let Some(win) = app.get_webview_window("main") {
        builder = builder.parent(&win);
    }
    builder.show(|_| {});
}

pub fn warn(app: &AppHandle, title: &str, message: impl Into<String>) {
    let message = message.into();
    crate::hang_watchdog::mark(format!("dialog_warn title={title}"));
    let mut builder = app
        .dialog()
        .message(message)
        .kind(MessageDialogKind::Warning)
        .title(title.to_string());
    if let Some(win) = app.get_webview_window("main") {
        builder = builder.parent(&win);
    }
    builder.show(|_| {});
}

/// Electron site-update prompt: Reload now / Later. `on_choice(true)` = reload.
pub fn site_update_reload_or_later<F>(app: &AppHandle, detail: impl Into<String>, on_choice: F)
where
    F: FnOnce(bool) + Send + 'static,
{
    let detail = detail.into();
    crate::hang_watchdog::mark("dialog_site_update reload_or_later");
    let mut builder = app
        .dialog()
        .message(detail)
        .kind(MessageDialogKind::Info)
        .title("Shop site updated")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Reload now".into(),
            "Later".into(),
        ));
    if let Some(win) = app.get_webview_window("main") {
        builder = builder.parent(&win);
    }
    builder.show(move |reload| on_choice(reload));
}
