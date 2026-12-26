use std::mem;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use libmpv2::Mpv;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
    QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HWND};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow};

use crate::logging;

const GET_ADVANCED_COLOR_INFO: i32 = 9;
const GET_ADVANCED_COLOR_INFO_2: i32 = 15;
const ADVANCED_COLOR_ENABLED_BIT: u32 = 1 << 1;
const ADVANCED_COLOR_MODE_HDR: u32 = 2;
const VISIBLE_RECHECK_INTERVAL: Duration = Duration::from_secs(2);

#[repr(C)]
struct AdvancedColorInfo {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    value: u32,
    color_encoding: u32,
    bits_per_color_channel: u32,
}

#[repr(C)]
struct AdvancedColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    value: u32,
    color_encoding: u32,
    bits_per_color_channel: u32,
    active_color_mode: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputMode {
    Hdr,
    Sdr,
    Auto,
}

struct DisplayWake {
    visible: bool,
    active: bool,
    dirty: bool,
    stop: bool,
}

pub struct DisplayMonitor {
    state: Arc<(Mutex<DisplayWake>, Condvar)>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl DisplayMonitor {
    pub fn spawn(mpv: Arc<Mpv>, wid: isize, visible: bool) -> Self {
        Self::spawn_with(
            visible,
            VISIBLE_RECHECK_INTERVAL,
            move || current_mode(HWND(wid as _)),
            move |mode| apply(&mpv, mode),
        )
    }

    fn spawn_with<C, A>(visible: bool, recheck_interval: Duration, mut check: C, mut apply: A) -> Self
    where
        C: FnMut() -> OutputMode + Send + 'static,
        A: FnMut(OutputMode) + Send + 'static,
    {
        let state = Arc::new((
            Mutex::new(DisplayWake {
                visible,
                active: false,
                dirty: visible,
                stop: false,
            }),
            Condvar::new(),
        ));
        let shared = Arc::clone(&state);
        let handle = thread::spawn(move || run_watcher(shared, recheck_interval, &mut check, &mut apply));
        Self {
            state,
            thread: Mutex::new(Some(handle)),
        }
    }

    pub fn set_visible(&self, visible: bool) {
        let (lock, condvar) = &*self.state;
        let mut wake = lock.lock().unwrap();
        wake.visible = visible;
        if visible && wake.active {
            wake.dirty = true;
        }
        condvar.notify_all();
    }

    pub fn set_active(&self, active: bool) {
        let (lock, condvar) = &*self.state;
        let mut wake = lock.lock().unwrap();
        let became_active = !wake.active && active;
        wake.active = active;
        if became_active && wake.visible {
            wake.dirty = true;
        }
        condvar.notify_all();
    }

    pub fn notify_changed(&self) {
        let (lock, condvar) = &*self.state;
        let mut wake = lock.lock().unwrap();
        if wake.visible {
            wake.dirty = true;
            condvar.notify_all();
        }
    }

    pub fn stop(&self) {
        let (lock, condvar) = &*self.state;
        lock.lock().unwrap().stop = true;
        condvar.notify_all();
        if let Some(handle) = self.thread.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

fn run_watcher<C, A>(state: Arc<(Mutex<DisplayWake>, Condvar)>, recheck_interval: Duration, check: &mut C, apply: &mut A)
where
    C: FnMut() -> OutputMode,
    A: FnMut(OutputMode),
{
    let mut last = None;
    let (lock, condvar) = &*state;
    loop {
        let should_check = {
            let mut wake = lock.lock().unwrap();
            while !wake.stop && (!wake.visible || (!wake.active && !wake.dirty)) {
                wake = condvar.wait(wake).unwrap();
            }
            if wake.stop {
                break;
            }
            if wake.dirty {
                wake.dirty = false;
                true
            } else {
                let (mut next, _) = condvar.wait_timeout(wake, recheck_interval).unwrap();
                if next.stop {
                    break;
                }
                if next.dirty {
                    next.dirty = false;
                    next.visible
                } else {
                    next.visible && next.active
                }
            }
        };
        if !should_check {
            continue;
        }
        let mode = check();
        if last != Some(mode) {
            logging::log("display", format!("output mode {mode:?}"));
            apply(mode);
            last = Some(mode);
        }
    }
}

fn apply(mpv: &Mpv, mode: OutputMode) {
    let color = match mode {
        OutputMode::Hdr | OutputMode::Auto => [
            ("d3d11-output-csp", "auto"),
            ("target-colorspace-hint", "auto"),
            ("target-trc", "auto"),
            ("target-prim", "auto"),
        ],
        OutputMode::Sdr => [
            ("d3d11-output-csp", "srgb"),
            ("target-colorspace-hint", "yes"),
            ("target-trc", "auto"),
            ("target-prim", "bt.709"),
        ],
    };
    for (name, value) in color {
        if let Err(error) = mpv.set_property(name, value) {
            logging::log("mpv", format!("cannot set {name}={value}: {error:?}"));
        }
    }
}

fn current_mode(hwnd: HWND) -> OutputMode {
    match monitor_hdr_active(hwnd) {
        Some(true) => OutputMode::Hdr,
        Some(false) => OutputMode::Sdr,
        None => OutputMode::Auto,
    }
}

fn monitor_hdr_active(hwnd: HWND) -> Option<bool> {
    let device = monitor_device_name(hwnd)?;
    active_paths()?
        .iter()
        .find(|path| source_name(path).is_some_and(|name| name.viewGdiDeviceName == device))
        .and_then(hdr_active)
}

fn monitor_device_name(hwnd: HWND) -> Option<[u16; 32]> {
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info: MONITORINFOEXW = unsafe { mem::zeroed() };
    info.monitorInfo.cbSize = mem::size_of::<MONITORINFOEXW>() as u32;
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) };
    ok.as_bool().then_some(info.szDevice)
}

fn active_paths() -> Option<Vec<DISPLAYCONFIG_PATH_INFO>> {
    for _ in 0..3 {
        let (mut path_count, mut mode_count) = (0u32, 0u32);
        let status = unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) };
        if status != ERROR_SUCCESS {
            return None;
        }
        let mut paths = vec![unsafe { mem::zeroed::<DISPLAYCONFIG_PATH_INFO>() }; path_count as usize];
        let mut modes = vec![unsafe { mem::zeroed::<DISPLAYCONFIG_MODE_INFO>() }; mode_count as usize];
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if status == ERROR_SUCCESS {
            paths.truncate(path_count as usize);
            return Some(paths);
        }
        if status != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
    }
    None
}

fn source_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<DISPLAYCONFIG_SOURCE_DEVICE_NAME> {
    let mut name: DISPLAYCONFIG_SOURCE_DEVICE_NAME = unsafe { mem::zeroed() };
    name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
        size: mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
        adapterId: path.sourceInfo.adapterId,
        id: path.sourceInfo.id,
    };
    (unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0).then_some(name)
}

fn hdr_active(path: &DISPLAYCONFIG_PATH_INFO) -> Option<bool> {
    let mut info2: AdvancedColorInfo2 = unsafe { mem::zeroed() };
    info2.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(GET_ADVANCED_COLOR_INFO_2),
        size: mem::size_of::<AdvancedColorInfo2>() as u32,
        adapterId: path.targetInfo.adapterId,
        id: path.targetInfo.id,
    };
    if unsafe { DisplayConfigGetDeviceInfo(&mut info2.header) } == 0 {
        return Some(info2.active_color_mode == ADVANCED_COLOR_MODE_HDR);
    }

    let mut info: AdvancedColorInfo = unsafe { mem::zeroed() };
    info.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(GET_ADVANCED_COLOR_INFO),
        size: mem::size_of::<AdvancedColorInfo>() as u32,
        adapterId: path.targetInfo.adapterId,
        id: path.targetInfo.id,
    };
    let status = unsafe { DisplayConfigGetDeviceInfo(&mut info.header) };
    (status == 0).then_some((info.value & ADVANCED_COLOR_ENABLED_BIT) != 0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{DisplayMonitor, OutputMode};

    fn wait_for_at_least(counter: &AtomicUsize, target: usize, timeout: Duration) -> usize {
        let deadline = Instant::now() + timeout;
        loop {
            let value = counter.load(Ordering::SeqCst);
            if value >= target || Instant::now() >= deadline {
                return value;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn pauses_polling_while_idle_and_polls_while_active() {
        let checks = Arc::new(AtomicUsize::new(0));
        let applied = Arc::new(AtomicUsize::new(0));
        let checks_ref = Arc::clone(&checks);
        let applied_ref = Arc::clone(&applied);
        let interval = Duration::from_millis(25);
        let monitor = DisplayMonitor::spawn_with(
            true,
            interval,
            move || {
                checks_ref.fetch_add(1, Ordering::SeqCst);
                OutputMode::Sdr
            },
            move |_| {
                applied_ref.fetch_add(1, Ordering::SeqCst);
            },
        );

        assert_eq!(wait_for_at_least(&checks, 1, Duration::from_millis(200)), 1);
        assert_eq!(wait_for_at_least(&applied, 1, Duration::from_millis(200)), 1);

        thread::sleep(interval * 4);
        assert_eq!(checks.load(Ordering::SeqCst), 1);

        monitor.notify_changed();
        assert_eq!(wait_for_at_least(&checks, 2, Duration::from_millis(200)), 2);
        thread::sleep(interval * 4);
        assert_eq!(checks.load(Ordering::SeqCst), 2);

        monitor.set_active(true);
        assert!(wait_for_at_least(&checks, 4, Duration::from_millis(400)) >= 4);

        monitor.set_active(false);
        thread::sleep(interval * 2);
        let after_idle = checks.load(Ordering::SeqCst);
        thread::sleep(interval * 4);
        assert_eq!(checks.load(Ordering::SeqCst), after_idle);

        monitor.set_active(true);
        assert!(wait_for_at_least(&checks, after_idle + 2, Duration::from_millis(400)) >= after_idle + 2);
        monitor.set_visible(false);
        thread::sleep(interval * 2);
        let after_hidden = checks.load(Ordering::SeqCst);
        thread::sleep(interval * 4);
        assert_eq!(checks.load(Ordering::SeqCst), after_hidden);

        monitor.stop();
    }
}
