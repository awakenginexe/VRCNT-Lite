fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "update_on_startup",
        "open_bing",
        "read_bing",
        "close_bing",
        "list_microphones",
        "set_typing",
        "load_service_settings",
        "save_service_settings",
        "translate",
        "send_chatbox",
        "osc_status",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("could not configure the desktop app");
}
