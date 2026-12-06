fn main() {
    let commands = tauri_build::AppManifest::new().commands(&[
        "check_android_update",
        "install_android_update",
        "native_player_load",
        "native_player_play",
        "native_player_pause",
        "native_player_seek",
        "native_player_set_speed",
        "native_player_set_subtitle",
        "native_player_set_audio",
        "native_player_stop",
        "native_player_enter_pip",
        "native_player_state",
        "set_background_activity",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands))
        .expect("cannot run tauri build");
}
