//! Tray + small chrome helpers (Electron widget tray / notifications / shortcuts).

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

/// Bring the window back, also from minimized: `show` alone leaves it in the taskbar.
pub fn show_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

static TRAY: AtomicBool = AtomicBool::new(false);

/// The window was asked to close. True: it is only hidden, so labels keep printing and
/// Desk stays connected. False without a tray icon, where nobody could get it back or quit.
pub fn close_to_tray(app: &AppHandle) -> bool {
    static TOLD: AtomicBool = AtomicBool::new(false);
    let Some(win) = app.get_webview_window("main").filter(|_| TRAY.load(SeqCst)) else {
        return false;
    };
    if win.hide().is_err() {
        return false;
    }
    if !TOLD.swap(true, SeqCst) {
        notify_best_effort(
            "Black Forest Tools is still running",
            "Labels keep printing. Use the tray icon, or start Tools again, to open the window. To stop it, choose Quit in the tray menu.",
        );
    }
    true
}

/// Nobody can see the window: background questions wait until it is open again.
pub fn is_hidden(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .is_some_and(|win| matches!(win.is_visible(), Ok(false)))
}

pub fn install_tray(app: &AppHandle) -> Result<(), String> {
    let show = MenuItem::with_id(app, "tray_show", "Show Tools", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let lock = MenuItem::with_id(
        app,
        "tray_lock",
        "Lock shop (widgets + this window)",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let quit = MenuItem::with_id(app, "tray_quit", "Quit Black Forest Tools", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let line = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let menu = Menu::with_items(app, &[&show, &lock, &line, &quit]).map_err(|e| e.to_string())?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Black Forest Tools (Tauri)")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray_show" => show_main(app),
            "tray_lock" => {
                crate::do_lock_shop(app, "tray");
            }
            "tray_quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    // Prefer bundled PNG icon when available.
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app).map_err(|e| e.to_string())?;
    TRAY.store(true, SeqCst);
    crate::crash_log::info("tray icon installed");
    Ok(())
}

/// Constant: the text comes from the environment, because a file name may hold any quote.
#[cfg(any(windows, test))]
const TOAST_SCRIPT: &str = include_str!("../assets/toast.ps1");

#[cfg(any(windows, test))]
fn toast_command(title: &str, body: &str) -> std::process::Command {
    let mut toast = std::process::Command::new("powershell");
    toast
        .args(["-NoProfile", "-NonInteractive", "-Command", TOAST_SCRIPT])
        .env("BF_TOAST_TITLE", title)
        .env("BF_TOAST_BODY", body);
    toast
}

/// Desktop notification when the platform supports it (best-effort; no plugin required).
/// The text may hold a file name from the web: never make it part of a script.
pub fn notify_best_effort(title: &str, body: &str) {
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("notify-send")
            .args(["--", title, body])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("osascript")
            .args(["-e", "on run argv"])
            .args(["-e", "display notification (item 2 of argv) with title (item 1 of argv)"])
            .args(["-e", "end run", "--", title, body])
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = crate::process_timeout::hide_window(&mut toast_command(title, body)).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_never_becomes_part_of_the_notice_script() {
        for quote in ['\'', '"', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}', '\u{201d}', '`'] {
            let name = format!("a{quote}); Start-Process calc; #.pdf");
            let toast = toast_command(&name, &name);
            let args: Vec<_> = toast.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            assert_eq!(args, ["-NoProfile", "-NonInteractive", "-Command", TOAST_SCRIPT]);
            for key in ["BF_TOAST_TITLE", "BF_TOAST_BODY"] {
                assert!(toast.get_envs().any(|(k, v)| k == key && v == Some(name.as_ref())), "{key}");
            }
        }
        assert!(!TOAST_SCRIPT.contains(['"', '\u{2019}']) && !TOAST_SCRIPT.contains("Invoke-Expression"));
    }
}
