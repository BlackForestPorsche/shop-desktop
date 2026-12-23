#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if blackforest_tools_tauri_lib::native_host::serve_if_asked() {
        return;
    }
    blackforest_tools_tauri_lib::run();
}
