use std::sync::mpsc::{Sender, channel};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};

use serde::Deserialize;
use tauri::{State, Window};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{ITaskbarList3, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, TaskbarList};

use crate::logging;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskbarProgressState {
    None,
    Indeterminate,
    Normal,
    Paused,
    Error,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct TaskbarProgressPayload {
    pub state: TaskbarProgressState,
    pub progress: Option<f64>,
}

enum Command {
    Update {
        wid: isize,
        state: TaskbarProgressState,
        progress: Option<f64>,
    },
    Shutdown,
}

pub struct Taskbar {
    tx: Mutex<Option<Sender<Command>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Taskbar {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        let handle = thread::spawn(move || run_taskbar(rx));
        Self {
            tx: Mutex::new(Some(tx)),
            thread: Mutex::new(Some(handle)),
        }
    }

    pub fn update(&self, wid: isize, payload: TaskbarProgressPayload) {
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(Command::Update {
                wid,
                state: payload.state,
                progress: payload.progress,
            });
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
pub fn set_taskbar_progress(window: Window, taskbar: State<Taskbar>, payload: TaskbarProgressPayload) -> Result<(), String> {
    let wid = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
    taskbar.update(wid, payload);
    Ok(())
}

fn run_taskbar(rx: std::sync::mpsc::Receiver<Command>) {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if hr.is_err() {
            logging::log("taskbar", format!("CoInitializeEx failed: {hr:?}"));
            return;
        }
        let result = (|| -> windows::core::Result<()> {
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_ALL)?;
            list.HrInit()?;
            while let Ok(command) = rx.recv() {
                match command {
                    Command::Update { wid, state, progress } => {
                        let hwnd = HWND(wid as _);
                        let flag = match state {
                            TaskbarProgressState::None => TBPF_NOPROGRESS,
                            TaskbarProgressState::Indeterminate => TBPF_INDETERMINATE,
                            TaskbarProgressState::Normal => TBPF_NORMAL,
                            TaskbarProgressState::Paused => TBPF_PAUSED,
                            TaskbarProgressState::Error => TBPF_ERROR,
                        };
                        let _ = list.SetProgressState(hwnd, flag);
                        if matches!(
                            state,
                            TaskbarProgressState::Normal | TaskbarProgressState::Paused | TaskbarProgressState::Error
                        ) && let Some(value) = progress.filter(|v| v.is_finite())
                        {
                            let clamped = (value.clamp(0.0, 1.0) * 1000.0).round() as u64;
                            let _ = list.SetProgressValue(hwnd, clamped, 1000);
                        }
                    }
                    Command::Shutdown => break,
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            logging::log("taskbar", format!("taskbar failed: {error:?}"));
        }
        CoUninitialize();
    }
}
