//! Persist main window position/size (Electron `window-state.js` parity).

use crate::session::session_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const FILE_NAME: &str = "tauri-window-state.json";
pub const DEFAULT_WIDTH: f64 = 1280.0;
pub const DEFAULT_HEIGHT: f64 = 860.0;
pub const MIN_WIDTH: f64 = 480.0;
pub const MIN_HEIGHT: f64 = 700.0;

/// All values in logical units, so they mean the same on a scaled screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub maximized: bool,
}

fn path() -> PathBuf {
    session_dir().join(FILE_NAME)
}

/// A screen: x, y, width, height in logical units.
pub type Area = (f64, f64, f64, f64);

pub fn load() -> Option<WindowBounds> {
    let text = fs::read_to_string(path()).ok()?;
    serde_json::from_str(&text).ok()
}

/// Electron `boundsAreUsable`: a sane size, and enough of the window on a screen that is
/// still there to grab it.
pub fn usable(bounds: &WindowBounds, screens: &[Area]) -> bool {
    if ![bounds.x, bounds.y, bounds.width, bounds.height].iter().all(|v| v.is_finite()) {
        return false;
    }
    if !(MIN_WIDTH..=8000.0).contains(&bounds.width) || !(MIN_HEIGHT..=8000.0).contains(&bounds.height) {
        return false;
    }
    screens.iter().any(|&(x, y, width, height)| {
        let across = (bounds.x + bounds.width).min(x + width) - bounds.x.max(x);
        let down = (bounds.y + bounds.height).min(y + height) - bounds.y.max(y);
        across > 80.0 && down > 80.0
    })
}

/// What to keep for the next start. A maximized window keeps the size it goes back to.
pub fn next(before: Option<WindowBounds>, now: WindowBounds) -> WindowBounds {
    match before {
        Some(before) if now.maximized => WindowBounds { maximized: true, ..before },
        _ => now,
    }
}

pub fn save(bounds: &WindowBounds) {
    let _ = fs::create_dir_all(session_dir());
    if let Ok(text) = serde_json::to_string_pretty(bounds) {
        let _ = fs::write(path(), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64, width: f64, height: f64) -> WindowBounds {
        WindowBounds { x, y, width, height, maximized: false }
    }

    #[test]
    fn a_window_on_an_unplugged_screen_is_not_restored() {
        let one = [(0.0, 0.0, 1920.0, 1040.0)];
        assert!(usable(&at(100.0, 50.0, 1280.0, 860.0), &one));
        assert!(!usable(&at(2000.0, 50.0, 1280.0, 860.0), &one));
        assert!(!usable(&at(1880.0, 50.0, 1280.0, 860.0), &one));
        assert!(!usable(&at(-32000.0, -32000.0, 1280.0, 860.0), &one));
        assert!(!usable(&at(0.0, 0.0, 100.0, 860.0), &one));
        assert!(!usable(&at(0.0, 0.0, 1280.0, 860.0), &[]));
        assert!(usable(&at(-1200.0, 0.0, 1100.0, 860.0), &[one[0], (-1280.0, 0.0, 1280.0, 1024.0)]));
    }

    #[test]
    fn a_maximized_window_keeps_its_normal_size() {
        let normal = at(10.0, 20.0, 1280.0, 860.0);
        let full = WindowBounds { maximized: true, ..at(0.0, 0.0, 1920.0, 1040.0) };
        let kept = next(Some(normal.clone()), full);
        assert_eq!(kept, WindowBounds { maximized: true, ..normal.clone() });
        assert_eq!(next(Some(kept), normal.clone()), normal);
    }
}
