//! Non-blocking dialogs — `blocking_show` from async/tokio can deadlock GTK/WebKit.
//! Prefer these helpers so the UI stays fail-soft under load.

use tauri::AppHandle;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

pub fn info(app: &AppHandle, title: &str, message: impl Into<String>) {
    let message = message.into();
    crate::hang_watchdog::mark(format!("dialog_info title={title}"));
    app.dialog()
        .message(message)
        .kind(MessageDialogKind::Info)
        .title(title.to_string())
        .show(|_| {});
}

pub fn warn(app: &AppHandle, title: &str, message: impl Into<String>) {
    let message = message.into();
    crate::hang_watchdog::mark(format!("dialog_warn title={title}"));
    app.dialog()
        .message(message)
        .kind(MessageDialogKind::Warning)
        .title(title.to_string())
        .show(|_| {});
}

/// Electron site-update prompt: Reload now / Later. `on_choice(true)` = reload.
pub fn site_update_reload_or_later<F>(app: &AppHandle, detail: impl Into<String>, on_choice: F)
where
    F: FnOnce(bool) + Send + 'static,
{
    let detail = detail.into();
    crate::hang_watchdog::mark("dialog_site_update reload_or_later");
    app.dialog()
        .message(detail)
        .kind(MessageDialogKind::Info)
        .title("Shop site updated")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Reload now".into(),
            "Later".into(),
        ))
        .show(move |reload| on_choice(reload));
}
