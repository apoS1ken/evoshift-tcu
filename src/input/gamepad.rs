//! Read-only XInput gamepad button poller for switching drive modes hands-free.

use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::XboxController::{
    XInputGetState, XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_LEFT_THUMB,
    XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_STATE,
};

use crate::config::GamepadModeBinding;

const DEBOUNCE_DURATION: Duration = Duration::from_millis(250);

pub struct GamepadPoller {
    prev_down: bool,
    last_trigger: Option<Instant>,
}

impl Default for GamepadPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl GamepadPoller {
    pub fn new() -> Self {
        Self {
            prev_down: false,
            last_trigger: None,
        }
    }

    /// Returns `true` once on the rising edge of the configured gamepad binding (with debounce).
    pub fn poll(&mut self, binding: GamepadModeBinding) -> bool {
        if binding == GamepadModeBinding::Off {
            self.prev_down = false;
            return false;
        }

        let is_down = any_controller_matches(binding);
        let mut fired = false;
        if is_down && !self.prev_down {
            let now = Instant::now();
            let debounced = self
                .last_trigger
                .is_none_or(|t| now.duration_since(t) >= DEBOUNCE_DURATION);
            if debounced {
                self.last_trigger = Some(now);
                fired = true;
            }
        }
        self.prev_down = is_down;
        fired
    }
}

fn any_controller_matches(binding: GamepadModeBinding) -> bool {
    for user_index in 0..4u32 {
        let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
        let res = unsafe { XInputGetState(user_index, &mut state) };
        if res != 0 {
            continue;
        }
        let buttons = state.Gamepad.wButtons;
        let matched = match binding {
            GamepadModeBinding::Off => false,
            GamepadModeBinding::R3 => (buttons & XINPUT_GAMEPAD_RIGHT_THUMB) != 0,
            GamepadModeBinding::L3 => (buttons & XINPUT_GAMEPAD_LEFT_THUMB) != 0,
            GamepadModeBinding::L3AndR3 => {
                (buttons & XINPUT_GAMEPAD_LEFT_THUMB) != 0
                    && (buttons & XINPUT_GAMEPAD_RIGHT_THUMB) != 0
            }
            GamepadModeBinding::Back => (buttons & XINPUT_GAMEPAD_BACK) != 0,
            GamepadModeBinding::BackAndRb => {
                (buttons & XINPUT_GAMEPAD_BACK) != 0
                    && (buttons & XINPUT_GAMEPAD_RIGHT_SHOULDER) != 0
            }
            GamepadModeBinding::DPadRight => (buttons & XINPUT_GAMEPAD_DPAD_RIGHT) != 0,
        };
        if matched {
            return true;
        }
    }
    false
}
