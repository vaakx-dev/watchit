use std::sync::mpsc::{Sender, channel};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};

use serde::Deserialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State};
use windows::Foundation::{TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{HSTRING, Result as WinResult, factory};

use crate::logging;
use crate::player::Player;
use crate::tray;

#[derive(Debug, Clone, Deserialize)]
pub struct MediaMetadata {
    pub title: String,
    pub subtitle: Option<String>,
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
}

enum Command {
    Metadata(MediaMetadata),
    ClearMetadata,
    Status(PlaybackStatus),
    Shutdown,
}

pub struct MediaControls {
    tx: Mutex<Option<Sender<Command>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl MediaControls {
    pub fn start(app: AppHandle, wid: isize) -> Self {
        let (tx, rx) = channel();
        let handle = thread::spawn(move || run_smtc(app, wid, rx));
        Self {
            tx: Mutex::new(Some(tx)),
            thread: Mutex::new(Some(handle)),
        }
    }

    pub fn set_metadata(&self, metadata: MediaMetadata) {
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(Command::Metadata(metadata));
        }
    }

    pub fn clear_metadata(&self) {
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(Command::ClearMetadata);
        }
    }

    pub fn set_status(&self, status: PlaybackStatus) {
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(Command::Status(status));
        }
    }

    pub fn shutdown(&self) {
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(Command::Shutdown);
        }
        if let Some(handle) = self.thread.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

#[tauri::command]
pub fn set_media_metadata(app: AppHandle, controls: State<MediaControls>, metadata: MediaMetadata) -> Result<(), String> {
    tray::set_now_playing(&app, if metadata.title.is_empty() { None } else { Some(&metadata.title) });
    controls.set_metadata(metadata);
    Ok(())
}

fn run_smtc(app: AppHandle, wid: isize, rx: std::sync::mpsc::Receiver<Command>) {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_err() {
            logging::log("smtc", format!("CoInitializeEx failed: {hr:?}"));
            return;
        }
        let result = (|| -> WinResult<()> {
            let (controls, token) = create_controls(app, HWND(wid as _))?;
            while let Ok(command) = rx.recv() {
                match command {
                    Command::Metadata(metadata) => {
                        if let Err(error) = apply_metadata(&controls, &metadata) {
                            logging::log("smtc", format!("cannot update metadata: {error:?}"));
                        }
                    }
                    Command::ClearMetadata => {
                        if let Err(error) = clear_display(&controls) {
                            logging::log("smtc", format!("cannot clear metadata: {error:?}"));
                        }
                    }
                    Command::Status(status) => {
                        let win_status = match status {
                            PlaybackStatus::Playing => MediaPlaybackStatus::Playing,
                            PlaybackStatus::Paused => MediaPlaybackStatus::Paused,
                            PlaybackStatus::Stopped => MediaPlaybackStatus::Stopped,
                        };
                        let _ = controls.SetPlaybackStatus(win_status);
                    }
                    Command::Shutdown => break,
                }
            }
            let _ = controls.RemoveButtonPressed(token);
            let _ = controls.SetIsEnabled(false);
            Ok(())
        })();
        if let Err(error) = result {
            logging::log("smtc", format!("cannot initialize SMTC: {error:?}"));
        }
        CoUninitialize();
    }
}

fn create_controls(app: AppHandle, hwnd: HWND) -> WinResult<(SystemMediaTransportControls, i64)> {
    let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
    controls.SetIsEnabled(true)?;
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    controls.SetIsNextEnabled(true)?;
    controls.SetIsPreviousEnabled(true)?;
    controls.SetPlaybackStatus(MediaPlaybackStatus::Stopped)?;

    let handler = TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(
        move |_sender, args| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let button = args.Button()?;
            handle_button(&app, button);
            Ok(())
        },
    );
    let token = controls.ButtonPressed(&handler)?;
    Ok((controls, token))
}

fn handle_button(app: &AppHandle, button: SystemMediaTransportControlsButton) {
    let action = match button {
        SystemMediaTransportControlsButton::Play => {
            if let Some(player) = app.try_state::<Player>() {
                player.set_paused(false);
            }
            "play"
        }
        SystemMediaTransportControlsButton::Pause => {
            if let Some(player) = app.try_state::<Player>() {
                player.set_paused(true);
            }
            "pause"
        }
        SystemMediaTransportControlsButton::Next => "next",
        SystemMediaTransportControlsButton::Previous => "previous",
        _ => return,
    };
    if let Some(webview) = app.get_webview("ui") {
        webview.emit("desktop-media-key", json!({ "action": action })).ok();
    }
}

fn apply_metadata(controls: &SystemMediaTransportControls, metadata: &MediaMetadata) -> WinResult<()> {
    let updater = controls.DisplayUpdater()?;
    updater.SetType(MediaPlaybackType::Video)?;
    let props = updater.VideoProperties()?;
    props.SetTitle(&HSTRING::from(&metadata.title))?;
    props.SetSubtitle(&HSTRING::from(metadata.subtitle.as_deref().unwrap_or("")))?;
    if let Some(url) = metadata.artwork_url.as_deref().filter(|value| !value.is_empty())
        && let Ok(uri) = Uri::CreateUri(&HSTRING::from(url))
        && let Ok(thumb) = RandomAccessStreamReference::CreateFromUri(&uri)
    {
        let _ = updater.SetThumbnail(&thumb);
    }
    updater.Update()
}

fn clear_display(controls: &SystemMediaTransportControls) -> WinResult<()> {
    let updater = controls.DisplayUpdater()?;
    updater.ClearAll()?;
    updater.Update()
}
