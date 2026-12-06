fn main() {
    let commands = tauri_build::AppManifest::new().commands(&[
        "server_url",
        "set_server_url",
        "clear_server_url",
        "check_android_update",
        "install_android_update",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands))
        .expect("cannot run tauri build");
}
