//! Edge-triggered global hotkey polling and UI key-bind capture.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::config::AppConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    CycleMode,
    ToggleTcu,
    ToggleHud,
    ToggleWindow,
}

pub struct HotkeyPoller {
    prev_mode: bool,
    prev_toggle: bool,
    prev_hud: bool,
    prev_window: bool,
}

impl Default for HotkeyPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeyPoller {
    pub fn new() -> Self {
        Self {
            prev_mode: false,
            prev_toggle: false,
            prev_hud: false,
            prev_window: false,
        }
    }

    pub fn poll(&mut self, config: &AppConfig) -> Vec<HotkeyEvent> {
        let mut events = Vec::new();

        let mode_down = is_vk_down(config.hotkey_cycle_mode_vk);
        if mode_down && !self.prev_mode {
            events.push(HotkeyEvent::CycleMode);
        }
        self.prev_mode = mode_down;

        let toggle_down = is_vk_down(config.hotkey_toggle_tcu_vk);
        if toggle_down && !self.prev_toggle {
            events.push(HotkeyEvent::ToggleTcu);
        }
        self.prev_toggle = toggle_down;

        let hud_down = is_vk_down(config.hotkey_toggle_hud_vk);
        if hud_down && !self.prev_hud {
            events.push(HotkeyEvent::ToggleHud);
        }
        self.prev_hud = hud_down;

        let window_down = is_vk_down(config.hotkey_toggle_window_vk);
        if window_down && !self.prev_window {
            events.push(HotkeyEvent::ToggleWindow);
        }
        self.prev_window = window_down;

        events
    }
}

#[inline]
fn is_vk_down(vk: u16) -> bool {
    if vk == 0 {
        return false;
    }
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// Poll keyboard virtual keys for UI binding capture (ignores mouse buttons).
/// Returns `Some(vk)` for the first pressed key; `0x1B` (Esc) signals cancel.
pub fn poll_any_pressed_vk() -> Option<u16> {
    // Check Esc first for clean cancellation.
    if is_vk_down(0x1B) {
        return Some(0x1B);
    }
    for vk in 0x08u16..=0xDFu16 {
        // Skip generic Shift/Ctrl/Alt duplicates so specific L/R keys don't collide.
        if matches!(vk, 0x10..=0x12) {
            continue;
        }
        if is_vk_down(vk) {
            return Some(vk);
        }
    }
    None
}
