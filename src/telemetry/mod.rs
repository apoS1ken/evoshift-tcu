//! Normalized telemetry data model for Assetto Corsa EVO.

pub mod raw_structs;
pub mod shared_memory;

use std::fmt;

use serde::{Deserialize, Serialize};

use raw_structs::{
    ACEVO_ELECTRIC_MOTOR, ACEVO_INTERNAL_COMBUSTION, AC_LIVE, AC_OFF, AC_PAUSE, AC_REPLAY,
};

/// Normalized gear representation matching AC EVO's indexing (`0 = R, 1 = N, 2+ = 1..`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Gear {
    Reverse,
    Neutral,
    Forward(u8),
}

impl Gear {
    pub fn from_acevo_raw(raw: i32) -> Self {
        match raw {
            0 => Gear::Reverse,
            1 => Gear::Neutral,
            g if g >= 2 => Gear::Forward((g - 1).min(u8::MAX as i32) as u8),
            _ => Gear::Neutral,
        }
    }

    pub fn to_display_str(self) -> String {
        match self {
            Gear::Reverse => "R".to_string(),
            Gear::Neutral => "N".to_string(),
            Gear::Forward(g) => g.to_string(),
        }
    }

    pub fn forward_num(self) -> Option<u8> {
        match self {
            Gear::Forward(g) => Some(g),
            _ => None,
        }
    }
}

impl fmt::Display for Gear {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_display_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimStatus {
    Off,
    Replay,
    Live,
    Pause,
    Unknown(i32),
}

impl SimStatus {
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            AC_OFF => SimStatus::Off,
            AC_REPLAY => SimStatus::Replay,
            AC_LIVE => SimStatus::Live,
            AC_PAUSE => SimStatus::Pause,
            other => SimStatus::Unknown(other),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SimStatus::Off => "OFF",
            SimStatus::Replay => "REPLAY",
            SimStatus::Live => "LIVE",
            SimStatus::Pause => "PAUSED",
            SimStatus::Unknown(_) => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineType {
    InternalCombustion,
    ElectricMotor,
    Unknown(i32),
}

impl EngineType {
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            ACEVO_INTERNAL_COMBUSTION => EngineType::InternalCombustion,
            ACEVO_ELECTRIC_MOTOR => EngineType::ElectricMotor,
            other => EngineType::Unknown(other),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            EngineType::InternalCombustion => "ICE",
            EngineType::ElectricMotor => "ELECTRIC (EV)",
            EngineType::Unknown(_) => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryFrame {
    pub timestamp_s: f64,
    pub physics_packet_id: i32,
    pub graphics_packet_id: i32,
    pub status: SimStatus,
    pub car_model: String,
    pub track: String,
    pub performance_mode_name: String,
    pub engine_type: EngineType,
    pub gear: Gear,
    pub max_gears: u8,
    pub rpms: i32,
    pub current_max_rpm: i32,
    pub rpm_percent: f32,
    pub is_rpm_limiter_on: bool,
    pub speed_kmh: f32,
    pub gas: f32,
    pub brake: f32,
    pub clutch: f32,
    pub handbrake: f32,
    pub steer_angle: f32,
    pub lat_g: f32,
    pub lon_g: f32,
    pub pitch_rad: f32,
    pub max_slip_ratio: f32,
    pub max_wheel_slip: f32,
    pub tc_in_action: bool,
    pub abs_in_action: bool,
    pub esc_active: bool,
    pub launch_active: bool,
    pub pit_limiter_on: bool,
    pub auto_shifter_on: bool,
    pub assists_auto_gear: bool,
    pub assists_auto_clutch: bool,
    pub assists_auto_blip: bool,
    pub ignition_on: bool,
    pub starter_engine_on: bool,
    pub is_engine_running: bool,
    pub is_ai_controlled: bool,
    pub is_in_pit_box: bool,
    pub is_in_pit_lane: bool,
    pub control_lock_time: f32,
    pub current_torque_nm: f32,
    pub current_bhp: i32,
    pub turbo_boost_bar: f32,
    #[serde(default)]
    pub airborne_wheels: u8,
    #[serde(default)]
    pub kerb_vibration: f32,
    #[serde(default)]
    pub min_wheel_load_n: f32,
    #[serde(default)]
    pub wheel_locked: bool,
}

impl Default for TelemetryFrame {
    fn default() -> Self {
        Self {
            timestamp_s: 0.0,
            physics_packet_id: 0,
            graphics_packet_id: 0,
            status: SimStatus::Live,
            car_model: "test_car".to_string(),
            track: "test_track".to_string(),
            performance_mode_name: String::new(),
            engine_type: EngineType::InternalCombustion,
            gear: Gear::Forward(1),
            max_gears: 6,
            rpms: 2000,
            current_max_rpm: 8000,
            rpm_percent: 0.25,
            is_rpm_limiter_on: false,
            speed_kmh: 30.0,
            gas: 0.0,
            brake: 0.0,
            clutch: 1.0, // AC EVO: 1.0 = engaged (pedal released)
            handbrake: 0.0,
            steer_angle: 0.0,
            lat_g: 0.0,
            lon_g: 0.0,
            pitch_rad: 0.0,
            max_slip_ratio: 0.0,
            max_wheel_slip: 0.0,
            tc_in_action: false,
            abs_in_action: false,
            esc_active: false,
            launch_active: false,
            pit_limiter_on: false,
            auto_shifter_on: false,
            assists_auto_gear: false,
            assists_auto_clutch: true,
            assists_auto_blip: false,
            ignition_on: true,
            starter_engine_on: false,
            is_engine_running: true,
            is_ai_controlled: false,
            is_in_pit_box: false,
            is_in_pit_lane: false,
            control_lock_time: 0.0,
            current_torque_nm: 0.0,
            current_bhp: 0,
            turbo_boost_bar: 0.0,
            airborne_wheels: 0,
            kerb_vibration: 0.0,
            min_wheel_load_n: 0.0,
            wheel_locked: false,
        }
    }
}

impl TelemetryFrame {
    /// Resolve the best available redline RPM ceiling.
    pub fn effective_max_rpm(&self, profile_redline: Option<u32>) -> f32 {
        if self.current_max_rpm > 1000 {
            self.current_max_rpm as f32
        } else if self.rpm_percent > 0.15 && self.rpms > 500 {
            (self.rpms as f32 / self.rpm_percent).clamp(3000.0, 20000.0)
        } else if let Some(r) = profile_redline {
            if r > 1000 {
                return r as f32;
            }
            7500.0
        } else {
            7500.0
        }
    }

    pub fn rpm_frac(&self, profile_redline: Option<u32>) -> f32 {
        let max_rpm = self.effective_max_rpm(profile_redline);
        (self.rpms as f32 / max_rpm).clamp(0.0, 1.2)
    }
}
