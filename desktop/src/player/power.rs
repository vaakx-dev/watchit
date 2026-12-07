use std::sync::Mutex;

use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};

struct State {
    paused: bool,
    idle: bool,
    awake: bool,
}

pub struct PowerGuard {
    state: Mutex<State>,
}

impl PowerGuard {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State {
                paused: true,
                idle: true,
                awake: false,
            }),
        }
    }

    pub fn set_paused(&self, paused: bool) {
        let mut state = self.state.lock().unwrap();
        state.paused = paused;
        apply(&mut state);
    }

    pub fn set_idle(&self, idle: bool) {
        let mut state = self.state.lock().unwrap();
        state.idle = idle;
        apply(&mut state);
    }

    pub fn reset(&self) {
        let mut state = self.state.lock().unwrap();
        state.paused = true;
        state.idle = true;
        apply(&mut state);
    }
}

impl Drop for PowerGuard {
    fn drop(&mut self) {
        self.reset();
    }
}

fn apply(state: &mut State) {
    let want_awake = !state.paused && !state.idle;
    if want_awake == state.awake {
        return;
    }
    state.awake = want_awake;
    let flags = if want_awake {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe {
        SetThreadExecutionState(flags);
    }
}
