use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use libmpv2::Mpv;
use serde_json::json;
use tauri::{Emitter, Webview};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDeviceEnumerator, IMMEndpoint, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::core::{Interface, PCWSTR, Result as WinResult, implement};

use crate::logging;

#[implement(IMMNotificationClient)]
struct EndpointListener {
    mpv: Arc<Mpv>,
    webview: Webview,
}

impl EndpointListener {
    fn on_output_lost(&self, reason: &str) {
        let paused = self.mpv.get_property::<bool>("pause").unwrap_or(true);
        let idle = self.mpv.get_property::<bool>("idle-active").unwrap_or(true);
        if !paused && !idle {
            if let Err(error) = self.mpv.set_property("pause", true) {
                logging::log("audio", format!("cannot auto-pause on {reason}: {error:?}"));
            } else {
                logging::log("audio", format!("auto-paused playback on {reason}"));
            }
        }
        self.webview.emit("desktop-audio-device-changed", json!({ "reason": reason })).ok();
    }
}

fn is_render_endpoint(device_id: &PCWSTR) -> bool {
    if device_id.is_null() {
        return false;
    }
    unsafe {
        let Ok(enumerator): WinResult<IMMDeviceEnumerator> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return false;
        };
        let Ok(device) = enumerator.GetDevice(*device_id) else {
            return false;
        };
        let Ok(endpoint) = device.cast::<IMMEndpoint>() else {
            return false;
        };
        endpoint.GetDataFlow().is_ok_and(|flow| flow == eRender)
    }
}

impl IMMNotificationClient_Impl for EndpointListener_Impl {
    fn OnDeviceStateChanged(&self, device_id: &PCWSTR, new_state: DEVICE_STATE) -> WinResult<()> {
        if new_state != DEVICE_STATE_ACTIVE && is_render_endpoint(device_id) {
            self.on_output_lost("device-disconnected");
        }
        Ok(())
    }

    fn OnDeviceAdded(&self, device_id: &PCWSTR) -> WinResult<()> {
        if is_render_endpoint(device_id) {
            self.webview
                .emit("desktop-audio-device-changed", json!({ "reason": "device-added" }))
                .ok();
        }
        Ok(())
    }

    fn OnDeviceRemoved(&self, device_id: &PCWSTR) -> WinResult<()> {
        if is_render_endpoint(device_id) {
            self.on_output_lost("device-removed");
        }
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _device_id: &PCWSTR) -> WinResult<()> {
        if flow == eRender && role == eConsole {
            self.on_output_lost("default-output-changed");
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _device_id: &PCWSTR, _key: &PROPERTYKEY) -> WinResult<()> {
        Ok(())
    }
}

pub struct AudioMonitor {
    stop: Arc<(Mutex<bool>, Condvar)>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl AudioMonitor {
    pub fn spawn(mpv: Arc<Mpv>, webview: Webview, shutdown: Arc<AtomicBool>) -> Self {
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let stop_signal = Arc::clone(&stop);
        let handle = thread::spawn(move || run_monitor(mpv, webview, stop_signal, shutdown));
        Self {
            stop,
            thread: Mutex::new(Some(handle)),
        }
    }

    pub fn stop(&self) {
        let (lock, condvar) = &*self.stop;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
        if let Some(handle) = self.thread.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

fn run_monitor(mpv: Arc<Mpv>, webview: Webview, stop: Arc<(Mutex<bool>, Condvar)>, shutdown: Arc<AtomicBool>) {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_err() {
            logging::log("audio", format!("CoInitializeEx failed: {hr:?}"));
            return;
        }
        let result = (|| -> WinResult<()> {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IMMNotificationClient = EndpointListener { mpv, webview }.into();
            enumerator.RegisterEndpointNotificationCallback(&client)?;
            let (lock, condvar) = &*stop;
            let mut stopped = lock.lock().unwrap();
            while !*stopped && !shutdown.load(Ordering::Relaxed) {
                stopped = condvar.wait(stopped).unwrap();
            }
            let _ = enumerator.UnregisterEndpointNotificationCallback(&client);
            Ok(())
        })();
        if let Err(error) = result {
            logging::log("audio", format!("audio monitor failed: {error:?}"));
        }
        CoUninitialize();
    }
}
