//! Native Win32 controller for the `EvoShift HUD` child viewport.
//!
//! Bypasses three verified upstream Windows bugs in `eframe 0.31` / `glutin` / `winit 0.30`:
//! 1. `glutin#1717` / `egui#7543`: `glutin_winit::finalize_window()` strips `transparent(true)` on
//!    child viewports, skipping `DwmEnableBlurBehindWindow` and producing a solid black box.
//! 2. `winit#2618`: toggling `WS_EX_LAYERED` without `SetLayeredWindowAttributes` can hide windows.
//! 3. `egui-winit` focus gate + `winit#4765` / `winit#4825`: `ViewportCommand::StartDrag` silently
//!    drops unfocused drags, passes a dangling stack pointer in `LPARAM`, and latches `dragging`.

use std::ptr;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
};
use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetCursorPos, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
    SetLayeredWindowAttributes, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
    LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

pub struct WinHudController {
    configured_hwnd: isize,
    last_passthrough: Option<bool>,
    dragging: bool,
    prev_lmb: bool,
    grab_offset: (i32, i32),
    last_drag_phys: Option<(i32, i32)>,
}

impl Default for WinHudController {
    fn default() -> Self {
        Self::new()
    }
}

impl WinHudController {
    pub fn new() -> Self {
        Self {
            configured_hwnd: 0,
            last_passthrough: None,
            dragging: false,
            prev_lmb: false,
            grab_offset: (0, 0),
            last_drag_phys: None,
        }
    }

    pub fn reset(&mut self) {
        self.configured_hwnd = 0;
        self.last_passthrough = None;
        self.dragging = false;
        self.prev_lmb = false;
        self.last_drag_phys = None;
    }

    /// Synchronize DWM transparency, click-through style, UI-driven position, and native mouse drag.
    /// Returns `Some([x, y])` (logical pixels) when a mouse drag finishes so config saves once cleanly.
    pub fn sync(
        &mut self,
        passthrough: bool,
        drag_unlocked: bool,
        pixels_per_point: f32,
        ui_position_override: Option<[f32; 2]>,
    ) -> Option<[f32; 2]> {
        let hwnd = find_own_hud_hwnd()?;
        let ppp = pixels_per_point.max(0.5);

        self.ensure_transparent_and_styles(hwnd, passthrough);

        if let Some(pos) = ui_position_override {
            let px = (pos[0] * ppp).round() as i32;
            let py = (pos[1] * ppp).round() as i32;
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    px,
                    py,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }

        self.poll_drag(hwnd, drag_unlocked, ppp)
    }

    fn ensure_transparent_and_styles(&mut self, hwnd: HWND, passthrough: bool) {
        let hwnd_key = hwnd as isize;
        if hwnd_key != self.configured_hwnd {
            // Replicate winit's DWM per-pixel alpha setup that glutin_winit skipped on child viewports.
            unsafe {
                let region = CreateRectRgn(0, 0, -1, -1);
                let bb = DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                    fEnable: 1,
                    hRgnBlur: region,
                    fTransitionOnMaximized: 0,
                };
                DwmEnableBlurBehindWindow(hwnd, &bb);
                DeleteObject(region);

                let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
                let next = ex | (WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED) as i32;
                SetWindowLongW(hwnd, GWL_EXSTYLE, next);
                // Required by Win32 so WS_EX_LAYERED never hides the window (winit#2618).
                SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            self.configured_hwnd = hwnd_key;
            self.last_passthrough = None;
        }

        if self.last_passthrough != Some(passthrough) {
            unsafe {
                let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
                let base = ex | (WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED) as i32;
                let next = if passthrough {
                    base | WS_EX_TRANSPARENT as i32
                } else {
                    base & !(WS_EX_TRANSPARENT as i32)
                };
                SetWindowLongW(hwnd, GWL_EXSTYLE, next);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            self.last_passthrough = Some(passthrough);
        }
    }

    fn poll_drag(&mut self, hwnd: HWND, drag_unlocked: bool, ppp: f32) -> Option<[f32; 2]> {
        if !drag_unlocked {
            self.dragging = false;
            self.prev_lmb = false;
            self.last_drag_phys = None;
            return None;
        }

        let mut pt = POINT { x: 0, y: 0 };
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let got_pt = unsafe { GetCursorPos(&mut pt) } != 0;
        let got_rect = unsafe { GetWindowRect(hwnd, &mut rect) } != 0;
        let lmb_down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };

        let mut final_pos = None;

        if lmb_down && !self.prev_lmb && got_pt && got_rect {
            if pt.x >= rect.left && pt.x <= rect.right && pt.y >= rect.top && pt.y <= rect.bottom {
                self.dragging = true;
                self.grab_offset = (pt.x - rect.left, pt.y - rect.top);
                self.last_drag_phys = Some((rect.left, rect.top));
            }
        } else if self.dragging && lmb_down && got_pt {
            let nx = pt.x - self.grab_offset.0;
            let ny = pt.y - self.grab_offset.1;
            self.last_drag_phys = Some((nx, ny));
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        } else if self.dragging && !lmb_down {
            self.dragging = false;
            if let Some((nx, ny)) = self.last_drag_phys.take() {
                final_pos = Some([nx as f32 / ppp, ny as f32 / ppp]);
            }
        }

        self.prev_lmb = lmb_down;
        final_pos
    }
}

fn find_own_hud_hwnd() -> Option<HWND> {
    let title: Vec<u16> = "EvoShift HUD\0".encode_utf16().collect();
    let hwnd = unsafe { FindWindowW(ptr::null(), title.as_ptr()) };
    if hwnd.is_null() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid != unsafe { GetCurrentProcessId() } {
        return None;
    }
    Some(hwnd)
}
