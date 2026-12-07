//! Persist main window position/size (Electron `window-state.js` parity).

use crate::session::session_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const FILE_NAME: &str = "tauri-window-state.json";
pub const DEFAULT_WIDTH: f64 = 1280.0;
pub const DEFAULT_HEIGHT: f64 = 840.0;
pub const MIN_WIDTH: f64 = 900.0;
pub const MIN_HEIGHT: f64 = 600.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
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

pub fn load() -> Option<WindowBounds> {
    let text = fs::read_to_string(path()).ok()?;
    let bounds: WindowBounds = serde_json::from_str(&text).ok()?;
    if bounds.width < MIN_WIDTH || bounds.height < MIN_HEIGHT {
        return None;
    }
    if !bounds.x.is_finite() || !bounds.y.is_finite() {
        return None;
    }
    Some(bounds)
}

pub fn save(bounds: &WindowBounds) {
    let _ = fs::create_dir_all(session_dir());
    if let Ok(text) = serde_json::to_string_pretty(bounds) {
        let _ = fs::write(path(), text);
    }
}
