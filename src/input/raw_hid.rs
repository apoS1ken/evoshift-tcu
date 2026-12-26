//! Universal Windows Raw Input HID controller button monitor (`RIDEV_INPUTSINK` + `hid.dll`).
//!
//! Captures button presses (128+ buttons) from steering wheels (Logitech, Thrustmaster, Fanatec,
//! Moza, Simucube, Simagic), button boxes, and DirectInput gamepads in the background without
//! grabbing exclusive focus or requiring any third-party runtime DLLs.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::thread;

use crossbeam_channel::{bounded, Receiver, Sender};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidP_GetUsages, HidP_Input, HIDP_STATUS_SUCCESS, HID_USAGE_GENERIC_GAMEPAD,
    HID_USAGE_GENERIC_JOYSTICK, HID_USAGE_GENERIC_MULTI_AXIS_CONTROLLER, HID_USAGE_PAGE_BUTTON,
    HID_USAGE_PAGE_GENERIC, PHIDP_PREPARSED_DATA,
};
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, HRAWINPUT, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIDI_PREPARSEDDATA,
    RID_DEVICE_INFO, RID_INPUT, RIM_TYPEHID,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowLongPtrW,
    RegisterClassW, SetWindowLongPtrW, TranslateMessage, CREATESTRUCTW, GWLP_USERDATA,
    HWND_MESSAGE, MSG, WM_CREATE, WM_INPUT, WNDCLASSW,
};

use crate::config::HidButtonBinding;

const MAX_USAGES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidButtonEvent {
    pub vendor_id: u16,
    pub product_id: u16,
    pub button_usage: u16,
    pub device_label: String,
}

struct DeviceCacheEntry {
    vendor_id: u16,
    product_id: u16,
    device_label: String,
    preparsed: Vec<u8>,
    prev_buttons: Vec<u16>,
}

struct SinkState {
    tx: Sender<HidButtonEvent>,
    devices: HashMap<isize, DeviceCacheEntry>,
    raw_buf: Vec<u8>,
    report_buf: Vec<u8>,
}

pub struct RawHidMonitor {
    rx: Receiver<HidButtonEvent>,
}

impl Default for RawHidMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl RawHidMonitor {
    pub fn new() -> Self {
        let (tx, rx) = bounded(64);
        let _ = thread::Builder::new()
            .name("evoshift-raw-hid".to_string())
            .spawn(move || run_sink_thread(tx));
        Self { rx }
    }

    /// Non-blocking drain of newly pressed HID controller buttons.
    pub fn poll_events(&self) -> Vec<HidButtonEvent> {
        self.rx.try_iter().collect()
    }

    pub fn matches_binding(ev: &HidButtonEvent, binding: &HidButtonBinding) -> bool {
        ev.vendor_id == binding.vendor_id
            && ev.product_id == binding.product_id
            && ev.button_usage == binding.button_usage
    }
}

pub fn friendly_vendor_name(vendor_id: u16, product_id: u16) -> String {
    match vendor_id {
        0x046D => "Logitech".to_string(),
        0x044F => "Thrustmaster".to_string(),
        0x0EB7 => "Fanatec".to_string(),
        0x346E => "Moza".to_string(),
        0x054C => "Sony".to_string(),
        0x045E => "Xbox".to_string(),
        0x16D0 => "Simucube".to_string(),
        0x3670 => "Simagic".to_string(),
        0x1209 => "OpenFFBoard".to_string(),
        _ => format!("HID {vendor_id:04X}:{product_id:04X}"),
    }
}

fn run_sink_thread(tx: Sender<HidButtonEvent>) {
    let class_name: Vec<u16> = "EvoShiftRawHidSink\0".encode_utf16().collect();
    let title: Vec<u16> = "EvoShiftRawHidWindow\0".encode_utf16().collect();
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(raw_hid_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: ptr::null_mut(),
        hCursor: ptr::null_mut(),
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    unsafe { RegisterClassW(&wc) };

    let mut state = Box::new(SinkState {
        tx,
        devices: HashMap::new(),
        raw_buf: Vec::with_capacity(512),
        report_buf: Vec::with_capacity(128),
    });
    let state_ptr = (&mut *state) as *mut SinkState as *mut c_void;

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            hinst,
            state_ptr,
        )
    };
    if hwnd.is_null() {
        return;
    }

    let rids = [
        RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_JOYSTICK,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        },
        RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_GAMEPAD,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        },
        RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_MULTI_AXIS_CONTROLLER,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        },
    ];
    let ok = unsafe {
        RegisterRawInputDevices(
            rids.as_ptr(),
            rids.len() as u32,
            size_of::<RAWINPUTDEVICE>() as u32,
        )
    };
    if ok == 0 {
        return;
    }

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // `state` lives until the thread exits (message loop runs for process lifetime).
    drop(state);
}

unsafe extern "system" fn raw_hid_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 0;
    }
    if msg == WM_INPUT {
        let ptr_val = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if ptr_val != 0 {
            let state = &mut *(ptr_val as *mut SinkState);
            handle_wm_input(state, lparam as HRAWINPUT);
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn handle_wm_input(state: &mut SinkState, hraw: HRAWINPUT) {
    let header_sz = size_of::<RAWINPUTHEADER>() as u32;
    let mut size: u32 = 0;
    let res = unsafe { GetRawInputData(hraw, RID_INPUT, ptr::null_mut(), &mut size, header_sz) };
    if res != 0 || size < header_sz || size > 65_536 {
        return;
    }

    state.raw_buf.resize(size as usize, 0);
    let read = unsafe {
        GetRawInputData(
            hraw,
            RID_INPUT,
            state.raw_buf.as_mut_ptr() as *mut c_void,
            &mut size,
            header_sz,
        )
    };
    if read == u32::MAX || read < header_sz {
        return;
    }

    let raw_ptr = state.raw_buf.as_ptr() as *const RAWINPUT;
    let (dw_type, h_device, dw_size_hid, dw_count, raw_data_offset) = unsafe {
        let hdr = ptr::addr_of!((*raw_ptr).header);
        let dw_type = ptr::read_unaligned(ptr::addr_of!((*hdr).dwType));
        let h_device = ptr::read_unaligned(ptr::addr_of!((*hdr).hDevice));
        if dw_type != RIM_TYPEHID {
            return;
        }
        let hid_ptr = ptr::addr_of!((*raw_ptr).data.hid);
        let dw_size_hid = ptr::read_unaligned(ptr::addr_of!((*hid_ptr).dwSizeHid));
        let dw_count = ptr::read_unaligned(ptr::addr_of!((*hid_ptr).dwCount));
        let data_ptr = ptr::addr_of!((*hid_ptr).bRawData) as *const u8;
        let offset = data_ptr.offset_from(state.raw_buf.as_ptr()) as usize;
        (dw_type, h_device, dw_size_hid, dw_count, offset)
    };
    let _ = dw_type;

    if dw_size_hid == 0 || dw_count == 0 {
        return;
    }
    let Some(total_bytes) = (dw_size_hid as usize).checked_mul(dw_count as usize) else {
        return;
    };
    let Some(end_offset) = raw_data_offset.checked_add(total_bytes) else {
        return;
    };
    if end_offset > read as usize {
        return;
    }

    let dev_key = h_device as isize;
    let entry = state.devices.entry(dev_key).or_insert_with(|| {
        let (vendor_id, product_id) = query_device_vid_pid(h_device);
        let preparsed = query_preparsed_data(h_device);
        DeviceCacheEntry {
            vendor_id,
            product_id,
            device_label: friendly_vendor_name(vendor_id, product_id),
            preparsed,
            prev_buttons: Vec::new(),
        }
    });
    if entry.preparsed.is_empty() {
        return;
    }

    let report_len = dw_size_hid as usize;
    state.report_buf.resize(report_len, 0);
    let mut pressed = Vec::new();
    let mut usages = [0u16; MAX_USAGES];

    for idx in 0..(dw_count as usize) {
        let start = raw_data_offset + idx * report_len;
        state
            .report_buf
            .copy_from_slice(&state.raw_buf[start..start + report_len]);
        let mut usage_len = MAX_USAGES as u32;
        let status = unsafe {
            HidP_GetUsages(
                HidP_Input,
                HID_USAGE_PAGE_BUTTON,
                0,
                usages.as_mut_ptr(),
                &mut usage_len,
                entry.preparsed.as_mut_ptr() as PHIDP_PREPARSED_DATA,
                state.report_buf.as_mut_ptr(),
                dw_size_hid,
            )
        };
        if status == HIDP_STATUS_SUCCESS {
            let count = (usage_len as usize).min(MAX_USAGES);
            for &u in &usages[..count] {
                if u > 0 {
                    pressed.push(u);
                }
            }
        }
    }

    pressed.sort_unstable();
    pressed.dedup();

    for &btn in &pressed {
        if !entry.prev_buttons.contains(&btn) {
            let _ = state.tx.try_send(HidButtonEvent {
                vendor_id: entry.vendor_id,
                product_id: entry.product_id,
                button_usage: btn,
                device_label: entry.device_label.clone(),
            });
        }
    }
    entry.prev_buttons = pressed;
}

fn query_device_vid_pid(h_device: HANDLE) -> (u16, u16) {
    let mut info: RID_DEVICE_INFO = unsafe { std::mem::zeroed() };
    let mut size = size_of::<RID_DEVICE_INFO>() as u32;
    info.cbSize = size;
    let res = unsafe {
        GetRawInputDeviceInfoW(
            h_device,
            RIDI_DEVICEINFO,
            &mut info as *mut RID_DEVICE_INFO as *mut c_void,
            &mut size,
        )
    };
    if res == u32::MAX || res == 0 {
        return (0, 0);
    }
    let hid = unsafe { info.Anonymous.hid };
    (hid.dwVendorId as u16, hid.dwProductId as u16)
}

fn query_preparsed_data(h_device: HANDLE) -> Vec<u8> {
    let mut size: u32 = 0;
    let res = unsafe {
        GetRawInputDeviceInfoW(h_device, RIDI_PREPARSEDDATA, ptr::null_mut(), &mut size)
    };
    if res == u32::MAX || size == 0 || size > 65_536 {
        return Vec::new();
    }
    let mut buf = vec![0u8; size as usize];
    let read = unsafe {
        GetRawInputDeviceInfoW(
            h_device,
            RIDI_PREPARSEDDATA,
            buf.as_mut_ptr() as *mut c_void,
            &mut size,
        )
    };
    if read == u32::MAX {
        return Vec::new();
    }
    buf
}
