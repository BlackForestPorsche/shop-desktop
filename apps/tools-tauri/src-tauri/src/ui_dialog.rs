//! Non-blocking dialogs — `blocking_show` from async/tokio can deadlock GTK/WebKit.
//! Prefer these helpers so the UI stays fail-soft under load.

use tauri::AppHandle;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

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
