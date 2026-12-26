//! Shift actuator abstraction, virtual-key display names, and test mock.

pub mod gamepad;
pub mod hotkeys;
pub mod raw_hid;
pub mod send_input;

use crate::config::KeySendMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftDirection {
    Up,
    Down,
}

#[derive(Debug, Clone)]
pub struct ShiftCommand {
    pub direction: ShiftDirection,
    pub reason: String,
}

pub trait ShiftActuator: Send {
    /// Press the configured key for `direction`. Returns `true` if sent, `false` if blocked (e.g. focus guard).
    fn send_shift(
        &mut self,
        direction: ShiftDirection,
        shift_up_vk: u16,
        shift_down_vk: u16,
        pulse_ms: u64,
        require_focus: bool,
        mode: KeySendMode,
    ) -> bool;

    /// Non-blocking poll to release any currently held key once `pulse_ms` elapses.
    fn poll_release(&mut self);
}

/// Test actuator that records all emitted shifts without sending OS inputs.
#[derive(Default)]
pub struct MockActuator {
    pub events: Vec<(ShiftDirection, f64)>,
}

impl ShiftActuator for MockActuator {
    fn send_shift(
        &mut self,
        direction: ShiftDirection,
        _shift_up_vk: u16,
        _shift_down_vk: u16,
        _pulse_ms: u64,
        _require_focus: bool,
        _mode: KeySendMode,
    ) -> bool {
        self.events.push((direction, 0.0));
        true
    }

    fn poll_release(&mut self) {}
}

/// Convert a Win32 Virtual-Key code (`VK_*`) to a concise English label.
pub fn vk_to_name(vk: u16) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x10 => "Shift".into(),
        0x11 => "Ctrl".into(),
        0x12 => "Alt".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "Num*".into(),
        0x6B => "Num+".into(),
        0x6D => "Num-".into(),
        0x6E => "Num.".into(),
        0x6F => "Num/".into(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0xA0 => "LShift".into(),
        0xA1 => "RShift".into(),
        0xA2 => "LCtrl".into(),
        0xA3 => "RCtrl".into(),
        0xA4 => "LAlt".into(),
        0xA5 => "RAlt".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        other => format!("VK 0x{other:02X}"),
    }
}

/// Returns `true` if `vk` emits printable text (`WM_CHAR`) that can type into AC EVO's online chat.
pub fn is_printable_chat_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x20 // Space
            | 0x30..=0x39 // 0..9
            | 0x41..=0x5A // A..Z
            | 0x60..=0x6F // Numpad 0..9 and arithmetic keys
            | 0xBA..=0xC0 // ; = , - . / `
            | 0xDB..=0xDF // [ \ ] '
    )
}

/// Returns `true` if `vk` is an extended scan-code key requiring `KEYEVENTF_EXTENDEDKEY`.
pub fn is_extended_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x21..=0x28 // PgUp, PgDn, End, Home, Arrows
            | 0x2D // Insert
            | 0x2E // Delete
            | 0x6F // Numpad /
            | 0xA1 // RShift
            | 0xA3 // RCtrl
            | 0xA5 // RAlt
    )
}
