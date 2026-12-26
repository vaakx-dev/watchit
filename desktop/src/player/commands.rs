use std::fs;
use std::path::PathBuf;

use tauri::State;

use super::Player;
use super::options::screenshot_directory;

#[tauri::command]
pub fn mpv_set_audio_device(player: State<Player>, device: String) -> Result<(), String> {
    player.set_string_property("audio-device", &device)
}

#[tauri::command]
pub fn mpv_set_aspect_ratio(player: State<Player>, ratio: String) -> Result<(), String> {
    player.set_string_property("video-aspect-override", &ratio)
}

#[tauri::command]
pub fn mpv_set_zoom_panscan(player: State<Player>, zoom: f64, panscan: f64) -> Result<(), String> {
    if !zoom.is_finite() || !panscan.is_finite() {
        return Err("zoom and panscan must be finite numbers".into());
    }
    player.set_double_property("video-zoom", zoom.clamp(-2.0, 2.0))?;
    player.set_double_property("panscan", panscan.clamp(0.0, 1.0))
}

#[tauri::command]
pub fn mpv_frame_step(player: State<Player>, backward: bool) -> Result<(), String> {
    let command = if backward { "frame-back-step" } else { "frame-step" };
    player.run_command(command, &[])
}

#[tauri::command]
pub fn mpv_set_loudness_norm(player: State<Player>, enabled: bool) -> Result<(), String> {
    if enabled {
        player.run_command("af", &["add", "@watchit-norm:lavfi=[dynaudnorm=f=75:g=25:p=0.55]"])
    } else {
        player.run_command("af", &["remove", "@watchit-norm"])
    }
}

#[tauri::command]
pub fn mpv_screenshot(player: State<Player>) -> Result<String, String> {
    let dir = screenshot_directory();
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    player.run_command("screenshot", &[])?;
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn mpv_add_subtitle(player: State<Player>, path: String) -> Result<(), String> {
    player.add_subtitle(&PathBuf::from(path))
}
