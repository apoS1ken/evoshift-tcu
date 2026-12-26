//! Strictly read-only Win32 shared memory reader for Assetto Corsa EVO.
//!
//! CRITICAL: Only `OpenFileMappingW(FILE_MAP_READ, ...)` is ever called.
//! Calling `CreateFileMappingW` before AC EVO launches would lock out the game
//! with `MapViewOfFile failed: access denied`.

use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::size_of;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
};

use super::raw_structs::{
    c_str_from_bytes, SPageFileGraphicEvo, SPageFilePhysics, SPageFileStaticEvo, AC_OFF,
    GRAPHICS_MAP_NAME, PHYSICS_MAP_NAME, STATIC_MAP_NAME,
};
use super::{EngineType, Gear, SimStatus, TelemetryFrame};

const RECONNECT_INTERVAL: Duration = Duration::from_millis(500);
const OFF_DISCONNECT_GRACE: Duration = Duration::from_secs(3);

struct MappedSegment<T> {
    handle: HANDLE,
    view: *const c_void,
    _marker: PhantomData<T>,
}

// Safety: Read-only mapping of OS shared memory owned by AC EVO.
unsafe impl<T> Send for MappedSegment<T> {}

impl<T: Copy> MappedSegment<T> {
    fn open_read_only(name: &str) -> Option<Self> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: wide is null-terminated UTF-16; requesting read-only access only.
        let handle = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        // SAFETY: handle is valid and open for read; mapping exact size of T.
        let mapped = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, size_of::<T>()) };
        if mapped.Value.is_null() {
            unsafe {
                CloseHandle(handle);
            }
            return None;
        }
        Some(Self {
            handle,
            view: mapped.Value,
            _marker: PhantomData,
        })
    }

    fn read_snapshot(&self) -> T {
        // SAFETY: view is mapped for at least size_of::<T>() bytes; read_unaligned
        // safely handles packed(4) structs without alignment UB.
        unsafe { std::ptr::read_unaligned(self.view as *const T) }
    }
}

impl<T> Drop for MappedSegment<T> {
    fn drop(&mut self) {
        if !self.view.is_null() {
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.view as *mut c_void,
                });
            }
            self.view = std::ptr::null();
        }
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

struct ConnectedHandles {
    physics: MappedSegment<SPageFilePhysics>,
    graphics: MappedSegment<SPageFileGraphicEvo>,
    static_data: MappedSegment<SPageFileStaticEvo>,
}

/// Manages lifecycle and polling of AC EVO's three read-only shared memory maps.
pub struct SharedMemoryReader {
    handles: Option<ConnectedHandles>,
    last_connect_attempt: Option<Instant>,
    last_physics_packet: i32,
    off_since: Option<Instant>,
    started_at: Instant,
    cached_track: String,
    cached_static_ver: String,
    seen_nonzero_wheel_load: bool,
}

impl Default for SharedMemoryReader {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedMemoryReader {
    pub fn new() -> Self {
        Self {
            handles: None,
            last_connect_attempt: None,
            last_physics_packet: -1,
            off_since: None,
            started_at: Instant::now(),
            cached_track: String::new(),
            cached_static_ver: String::new(),
            seen_nonzero_wheel_load: false,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.handles.is_some()
    }

    pub fn disconnect(&mut self) {
        self.handles = None;
        self.off_since = None;
        self.last_physics_packet = -1;
        self.cached_track.clear();
        self.cached_static_ver.clear();
        self.seen_nonzero_wheel_load = false;
    }

    fn try_connect(&mut self) -> bool {
        let now = Instant::now();
        if let Some(last) = self.last_connect_attempt {
            if now.duration_since(last) < RECONNECT_INTERVAL {
                return false;
            }
        }
        self.last_connect_attempt = Some(now);

        let physics = match MappedSegment::<SPageFilePhysics>::open_read_only(PHYSICS_MAP_NAME) {
            Some(s) => s,
            None => return false,
        };
        let graphics = match MappedSegment::<SPageFileGraphicEvo>::open_read_only(GRAPHICS_MAP_NAME)
        {
            Some(s) => s,
            None => return false,
        };
        let static_data = match MappedSegment::<SPageFileStaticEvo>::open_read_only(STATIC_MAP_NAME)
        {
            Some(s) => s,
            None => return false,
        };

        // Read static metadata once on connect.
        let s = static_data.read_snapshot();
        self.cached_track = c_str_from_bytes(&s.track);
        self.cached_static_ver = c_str_from_bytes(&s.ac_evo_version);
        self.off_since = None;
        self.last_physics_packet = -1;

        self.handles = Some(ConnectedHandles {
            physics,
            graphics,
            static_data,
        });
        true
    }

    /// Poll AC EVO shared memory and return a fresh normalized `TelemetryFrame` when available.
    /// Returns `None` when disconnected or waiting for the simulator to launch.
    pub fn poll(&mut self) -> Option<TelemetryFrame> {
        if self.handles.is_none() && !self.try_connect() {
            return None;
        }

        let (p, g, s) = {
            let h = self.handles.as_ref()?;
            (
                h.physics.read_snapshot(),
                h.graphics.read_snapshot(),
                h.static_data.read_snapshot(),
            )
        };

        let status_raw = g.status;
        if status_raw == AC_OFF {
            let now = Instant::now();
            match self.off_since {
                None => self.off_since = Some(now),
                Some(since) if now.duration_since(since) >= OFF_DISCONNECT_GRACE => {
                    // Release handles cleanly so a game restart never hits stale mappings.
                    self.disconnect();
                    return None;
                }
                _ => {}
            }
        } else {
            self.off_since = None;
        }

        // Update cached track string if session changed.
        let track = c_str_from_bytes(&s.track);
        if !track.is_empty() {
            self.cached_track = track;
        }
        let ver = c_str_from_bytes(&s.ac_evo_version);
        if !ver.is_empty() {
            self.cached_static_ver = ver;
        }

        let physics_packet_id = p.packetId;
        self.last_physics_packet = physics_packet_id;

        let max_slip_ratio = p
            .slipRatio
            .iter()
            .copied()
            .map(|v| if v.is_finite() { v.abs() } else { 0.0 })
            .fold(0.0_f32, f32::max);
        let max_wheel_slip = p
            .wheelSlip
            .iter()
            .copied()
            .map(|v| if v.is_finite() { v.abs() } else { 0.0 })
            .fold(0.0_f32, f32::max);

        // Prefer physics accG, fall back to graphics g_forces if physics reports zero.
        let lat_g = if p.accG[0].is_finite() && p.accG[0].abs() > 0.0001 {
            p.accG[0]
        } else {
            g.g_forces_x
        };
        let lon_g = if p.accG[2].is_finite() && p.accG[2].abs() > 0.0001 {
            p.accG[2]
        } else {
            g.g_forces_z
        };

        let max_gears = if g.max_gears > 0 && g.max_gears <= 12 {
            g.max_gears as u8
        } else {
            0
        };

        let speed_kmh = sanitize_finite(p.speedKmh).max(0.0);
        let loads = p.wheelLoad;
        let mut max_load = 0.0_f32;
        let mut min_load = f32::MAX;
        for l in loads {
            if l.is_finite() && l >= 0.0 {
                if l > max_load {
                    max_load = l;
                }
                if l < min_load {
                    min_load = l;
                }
            }
        }
        if max_load > 200.0 {
            self.seen_nonzero_wheel_load = true;
        }
        let airborne_wheels = if self.seen_nonzero_wheel_load && speed_kmh > 30.0 {
            loads
                .iter()
                .filter(|&&l| l.is_finite() && l < 50.0)
                .count() as u8
        } else {
            0
        };
        let min_wheel_load_n = if self.seen_nonzero_wheel_load && min_load < f32::MAX {
            min_load
        } else {
            0.0
        };
        let kerb_vibration = sanitize_finite(p.kerbVibration).abs();
        let wheel_locked = g.tyre_lf.lock != 0
            || g.tyre_rf.lock != 0
            || g.tyre_lr.lock != 0
            || g.tyre_rr.lock != 0;

        Some(TelemetryFrame {
            timestamp_s: self.started_at.elapsed().as_secs_f64(),
            physics_packet_id,
            graphics_packet_id: g.packetId,
            status: SimStatus::from_raw(status_raw),
            car_model: c_str_from_bytes(&g.car_model),
            track: self.cached_track.clone(),
            performance_mode_name: c_str_from_bytes(&g.performance_mode_name),
            engine_type: EngineType::from_raw(g.engine_type),
            gear: Gear::from_acevo_raw(p.gear),
            max_gears,
            rpms: p.rpms.max(0),
            current_max_rpm: p.currentMaxRpm.max(0),
            rpm_percent: sanitize_unit(g.rpm_percent, 0.0, 1.5),
            is_rpm_limiter_on: g.is_rpm_limiter_on != 0,
            speed_kmh,
            gas: sanitize_unit(p.gas, 0.0, 1.0),
            brake: sanitize_unit(p.brake, 0.0, 1.0),
            clutch: sanitize_unit(p.clutch, 0.0, 1.0),
            handbrake: sanitize_unit(g.handbrake_percent, 0.0, 1.0),
            steer_angle: sanitize_unit(p.steerAngle, -1.0, 1.0),
            lat_g: sanitize_finite(lat_g),
            lon_g: sanitize_finite(lon_g),
            pitch_rad: sanitize_finite(p.pitch),
            max_slip_ratio,
            max_wheel_slip,
            tc_in_action: p.tcinAction != 0 || g.tc_active != 0,
            abs_in_action: p.absInAction != 0 || g.abs_active != 0,
            esc_active: g.esc_active != 0,
            launch_active: g.launch_active != 0,
            pit_limiter_on: p.pitLimiterOn != 0 || g.electronics.is_pitlimiter_on != 0,
            auto_shifter_on: p.autoShifterOn != 0,
            assists_auto_gear: g.assists_state.auto_gear != 0,
            assists_auto_clutch: g.assists_state.auto_clutch != 0,
            assists_auto_blip: g.assists_state.auto_blip != 0,
            ignition_on: p.ignitionOn != 0 || g.is_ignition_on != 0,
            starter_engine_on: p.starterEngineOn != 0,
            is_engine_running: p.isEngineRunning != 0 || g.is_engine_running != 0,
            is_ai_controlled: p.isAIControlled != 0,
            is_in_pit_box: g.is_in_pit_box != 0,
            is_in_pit_lane: g.is_in_pit_lane != 0,
            control_lock_time: sanitize_finite(g.control_lock_time).max(0.0),
            current_torque_nm: sanitize_finite(g.current_torque),
            current_bhp: g.current_bhp,
            turbo_boost_bar: sanitize_finite(p.turboBoost),
            airborne_wheels,
            kerb_vibration,
            min_wheel_load_n,
            wheel_locked,
        })
    }

    pub fn ac_evo_version(&self) -> &str {
        &self.cached_static_ver
    }
}

#[inline]
fn sanitize_finite(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[inline]
fn sanitize_unit(v: f32, min: f32, max: f32) -> f32 {
    sanitize_finite(v).clamp(min, max)
}
