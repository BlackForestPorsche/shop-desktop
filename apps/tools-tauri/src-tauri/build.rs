/// Every command in `generate_handler!` (src/lib.rs). Tauri then denies each one that no
/// file in capabilities/ grants; capabilities/shop.json lists what the shop page may call.
const APP_COMMANDS: &[&str] = &[
    "shop_lock",
    "shop_unlock_creds",
    "shop_unlock_json",
    "open_classified_url",
    "check_for_updates",
    "labels_status",
    "pirate_idle_pref_get",
    "pirate_idle_pref_set",
    "mem_pressure_get",
    "pirate_save_import_get",
    "tools_revision",
    "shell_renderer_error",
    "shop_page_came_up",
    "shell_pirate_status",
    "pirate_board_submit",
];

fn main() {
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(APP_COMMANDS));
    tauri_build::try_build(attributes).expect("tauri build script failed");
}
