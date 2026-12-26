//! Driverless Win32 `SendInput` actuator with AC EVO foreground focus guard & UIPI detection.

use std::mem::size_of;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

use crate::config::KeySendMode;

use super::{is_extended_vk, ShiftActuator, ShiftDirection};

pub struct WinSendInputActuator {
    active_key: Option<(u16, KeySendMode, Instant)>,
    last_focus_blocked: bool,
    last_uipi_blocked: bool,
}

impl Default for WinSendInputActuator {
    fn default() -> Self {
        Self::new()
    }
}

impl WinSendInputActuator {
    pub fn new() -> Self {
        Self {
            active_key: None,
            last_focus_blocked: false,
            last_uipi_blocked: false,
        }
    }

    pub fn was_last_focus_blocked(&self) -> bool {
        self.last_focus_blocked
    }

    pub fn was_last_uipi_blocked(&self) -> bool {
        self.last_uipi_blocked
    }

    fn send_key(vk: u16, key_up: bool, mode: KeySendMode) -> bool {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
        let (w_vk, mut flags) = match mode {
            KeySendMode::VkAndScanCode => (vk, 0u32),
            KeySendMode::ScanCodeOnly => (0u16, KEYEVENTF_SCANCODE),
        };
        if is_extended_vk(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if key_up {
            flags |= KEYEVENTF_KEYUP;
        }

        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: w_vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        let inserted = unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
        inserted > 0
    }

    fn release_active_if_any(&mut self) {
        if let Some((vk, mode, _)) = self.active_key.take() {
            Self::send_key(vk, true, mode);
        }
    }
}

impl ShiftActuator for WinSendInputActuator {
    fn send_shift(
        &mut self,
        direction: ShiftDirection,
        shift_up_vk: u16,
        shift_down_vk: u16,
        pulse_ms: u64,
        require_focus: bool,
        mode: KeySendMode,
    ) -> bool {
        if require_focus && !is_acevo_focused() {
            self.last_focus_blocked = true;
            return false;
        }
        self.last_focus_blocked = false;

        // Release any previously held key before starting a new pulse.
        self.release_active_if_any();

        let vk = match direction {
            ShiftDirection::Up => shift_up_vk,
            ShiftDirection::Down => shift_down_vk,
        };
        if vk == 0 {
            return false;
        }

        let ok = Self::send_key(vk, false, mode);
        self.last_uipi_blocked = !ok;
        if ok {
            let release_at = Instant::now() + Duration::from_millis(pulse_ms.clamp(20, 150));
            self.active_key = Some((vk, mode, release_at));
        }
        ok
    }

    fn poll_release(&mut self) {
        if let Some((_, _, release_at)) = self.active_key {
            if Instant::now() >= release_at {
                self.release_active_if_any();
            }
        }
    }
}

impl Drop for WinSendInputActuator {
    fn drop(&mut self) {
        // Guarantee no key is ever left stuck down on exit or panic.
        self.release_active_if_any();
    }
}

/// Check whether the currently focused Windows foreground window belongs to Assetto Corsa EVO.
/// Checks window title first (works across UIPI privilege boundaries), then falls back to exe name.
pub fn is_acevo_focused() -> bool {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return false;
    }

    // 1. Window title check (works even if OpenProcess is denied due to elevation).
    let mut title_buf = [0u16; 256];
    let title_len = unsafe { GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32) };
    if title_len > 0 {
        let title = String::from_utf16_lossy(&title_buf[..title_len as usize]).to_ascii_lowercase();
        if title.contains("assetto corsa evo") {
            return true;
        }
    }

    // 2. Executable filename fallback.
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return false;
    }

    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return false;
    }

    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) };
    unsafe {
        CloseHandle(process);
    }

    if ok == 0 || len == 0 {
        return false;
    }

    let path = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
    let exe_name = path.rsplit('\\').next().unwrap_or(&path);
    exe_name.contains("assettocorsaevo") || exe_name.contains("acevo")
}
