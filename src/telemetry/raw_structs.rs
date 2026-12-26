//! Exact `#[repr(C, packed(4))]` bindings for Assetto Corsa EVO shared memory.
//!
//! Transcribed verbatim from `wrapper.hpp` (`dSyncro/acevo-shared-memory`, MIT).
//! Every C++ `bool` field is represented as `u8` to prevent Undefined Behavior
//! when reading raw shared memory bytes.

#![allow(non_snake_case, dead_code)]

pub const PHYSICS_MAP_NAME: &str = "Local\\acevo_pmf_physics";
pub const GRAPHICS_MAP_NAME: &str = "Local\\acevo_pmf_graphics";
pub const STATIC_MAP_NAME: &str = "Local\\acevo_pmf_static";

// ACEVO_STATUS
pub const AC_OFF: i32 = 0;
pub const AC_REPLAY: i32 = 1;
pub const AC_LIVE: i32 = 2;
pub const AC_PAUSE: i32 = 3;

// ACEVO_SESSION_TYPE
pub const AC_UNKNOWN: i32 = -1;
pub const AC_TIME_ATTACK: i32 = 0;
pub const AC_RACE: i32 = 1;
pub const AC_HOT_STINT: i32 = 2;
pub const AC_CRUISE: i32 = 3;

// ACEVO_CAR_LOCATION
pub const ACEVO_UNASSIGNED: i32 = 0;
pub const ACEVO_PITLANE: i32 = 1;
pub const ACEVO_PITENTRY: i32 = 2;
pub const ACEVO_PITEXIT: i32 = 3;
pub const ACEVO_TRACK: i32 = 4;

// ACEVO_ENGINE_TYPE
pub const ACEVO_INTERNAL_COMBUSTION: i32 = 0;
pub const ACEVO_ELECTRIC_MOTOR: i32 = 1;

// ACEVO_STARTING_GRIP
pub const ACEVO_GREEN: i32 = 0;
pub const ACEVO_FAST: i32 = 1;
pub const ACEVO_OPTIMUM: i32 = 2;

/// Convert a null-terminated C byte buffer into a trimmed UTF-8 `String`.
pub fn c_str_from_bytes(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SPageFilePhysics {
    pub packetId: i32,
    pub gas: f32,
    pub brake: f32,
    pub fuel: f32,
    pub gear: i32, // 0 = reverse, 1 = neutral, 2+ = forward gears
    pub rpms: i32,
    pub steerAngle: f32,
    pub speedKmh: f32,
    pub velocity: [f32; 3],
    pub accG: [f32; 3],
    pub wheelSlip: [f32; 4],
    pub wheelLoad: [f32; 4],
    pub wheelsPressure: [f32; 4],
    pub wheelAngularSpeed: [f32; 4],
    pub tyreWear: [f32; 4],
    pub tyreDirtyLevel: [f32; 4],
    pub tyreCoreTemperature: [f32; 4],
    pub camberRAD: [f32; 4],
    pub suspensionTravel: [f32; 4],
    pub drs: f32,
    pub tc: f32,
    pub heading: f32,
    pub pitch: f32,
    pub roll: f32,
    pub cgHeight: f32,
    pub carDamage: [f32; 5],
    pub numberOfTyresOut: i32,
    pub pitLimiterOn: i32,
    pub abs: f32,
    pub kersCharge: f32,
    pub kersInput: f32,
    pub autoShifterOn: i32,
    pub rideHeight: [f32; 2],
    pub turboBoost: f32,
    pub ballast: f32,
    pub airDensity: f32,
    pub airTemp: f32,
    pub roadTemp: f32,
    pub localAngularVel: [f32; 3],
    pub finalFF: f32,
    pub performanceMeter: f32,

    pub engineBrake: i32,
    pub ersRecoveryLevel: i32,
    pub ersPowerLevel: i32,
    pub ersHeatCharging: i32,
    pub ersIsCharging: i32,
    pub kersCurrentKJ: f32,

    pub drsAvailable: i32,
    pub drsEnabled: i32,

    pub brakeTemp: [f32; 4],
    pub clutch: f32,

    pub tyreTempI: [f32; 4],
    pub tyreTempM: [f32; 4],
    pub tyreTempO: [f32; 4],

    pub isAIControlled: i32,

    pub tyreContactPoint: [[f32; 3]; 4],
    pub tyreContactNormal: [[f32; 3]; 4],
    pub tyreContactHeading: [[f32; 3]; 4],

    pub brakeBias: f32,

    pub localVelocity: [f32; 3],

    pub P2PActivations: i32,
    pub P2PStatus: i32,

    pub currentMaxRpm: i32,

    pub mz: [f32; 4],
    pub fx: [f32; 4],
    pub fy: [f32; 4],
    pub slipRatio: [f32; 4],
    pub slipAngle: [f32; 4],

    pub tcinAction: i32,
    pub absInAction: i32,
    pub suspensionDamage: [f32; 4],
    pub tyreTemp: [f32; 4],
    pub waterTemp: f32,
    pub brakeTorque: [f32; 4],

    pub frontBrakeCompound: i32,
    pub rearBrakeCompound: i32,
    pub padLife: [f32; 4],
    pub discLife: [f32; 4],
    pub ignitionOn: i32,
    pub starterEngineOn: i32,
    pub isEngineRunning: i32,

    pub kerbVibration: f32,
    pub slipVibrations: f32,
    pub roadVibrations: f32,
    pub absVibrations: f32,
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SMEvoTyreState {
    pub slip: f32,
    pub lock: u8,
    pub tyre_pression: f32,
    pub tyre_temperature_c: f32,
    pub brake_temperature_c: f32,
    pub brake_pressure: f32,
    pub tyre_temperature_left: f32,
    pub tyre_temperature_center: f32,
    pub tyre_temperature_right: f32,
    pub tyre_compound_front: [u8; 33],
    pub tyre_compound_rear: [u8; 33],

    pub tyre_normalized_pressure: f32,
    pub tyre_normalized_temperature_left: f32,
    pub tyre_normalized_temperature_center: f32,
    pub tyre_normalized_temperature_right: f32,
    pub brake_normalized_temperature: f32,
    pub tyre_normalized_temperature_core: f32,

    pub place_holder: [u8; 128],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SMEvoDamageState {
    pub damage_front: f32,
    pub damage_rear: f32,
    pub damage_left: f32,
    pub damage_right: f32,
    pub damage_center: f32,
    pub damage_suspension_lf: f32,
    pub damage_suspension_rf: f32,
    pub damage_suspension_lr: f32,
    pub damage_suspension_rr: f32,
    pub place_holder: [u8; 92],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SMEvoPitInfo {
    pub damage: i8,
    pub fuel: i8,
    pub tyres_lf: i8,
    pub tyres_rf: i8,
    pub tyres_lr: i8,
    pub tyres_rr: i8,
    pub place_holder: [u8; 58],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SMEvoElectronics {
    pub tc_level: i8,
    pub tc_cut_level: i8,
    pub abs_level: i8,
    pub esc_level: i8,
    pub ebb_level: i8,
    pub brake_bias: f32,
    pub engine_map_level: i8,
    pub turbo_level: f32,
    pub ers_deployment_map: i8,
    pub ers_recharge_map: f32,
    pub is_ers_heat_charging_on: u8,
    pub is_ers_overtake_mode_on: u8,
    pub is_drs_open: u8,
    pub diff_power_level: i8,
    pub diff_coast_level: i8,
    pub front_bump_damper_level: i8,
    pub front_rebound_damper_level: i8,
    pub rear_bump_damper_level: i8,
    pub rear_rebound_damper_level: i8,
    pub is_ignition_on: u8,
    pub is_pitlimiter_on: u8,
    pub active_performance_mode: i8,
    pub place_holder: [u8; 88],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SMEvoInstrumentation {
    pub main_light_stage: i8,
    pub special_light_stage: i8,
    pub cockpit_light_stage: i8,
    pub wiper_level: i8,
    pub rain_lights: u8,
    pub direction_light_left: u8,
    pub direction_light_right: u8,
    pub flashing_lights: u8,
    pub warning_lights: u8,
    pub selected_display_index: i8,
    pub display_current_page_index: [i8; 16],
    pub are_headlights_visible: u8,
    pub place_holder: [u8; 101],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SMEvoSessionState {
    pub phase_name: [u8; 33],
    pub time_left: [u8; 15],
    pub time_left_ms: i32,
    pub wait_time: [u8; 15],
    pub total_lap: i32,
    pub current_lap: i32,
    pub lights_on: i32,
    pub lights_mode: i32,
    pub lap_length_km: f32,
    pub end_session_flag: i32,
    pub time_to_next_session: [u8; 15],
    pub disconnected_from_server: u8,
    pub restart_season_enabled: u8,
    pub ui_enable_drive: u8,
    pub ui_enable_setup: u8,
    pub is_ready_to_next_blinking: u8,
    pub show_waiting_for_players: u8,
    pub place_holder: [u8; 140],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SMEvoTimingState {
    pub current_laptime: [u8; 15],
    pub delta_current: [u8; 15],
    pub delta_current_p: i32,
    pub last_laptime: [u8; 15],
    pub delta_last: [u8; 15],
    pub delta_last_p: i32,
    pub best_laptime: [u8; 15],
    pub ideal_laptime: [u8; 15],
    pub total_time: [u8; 15],
    pub is_invalid: u8,
    pub place_holder: [u8; 137],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SMEvoAssistsState {
    pub auto_gear: u8,
    pub auto_blip: u8,
    pub auto_clutch: u8,
    pub auto_clutch_on_start: u8,
    pub manual_ignition_e_start: u8,
    pub auto_pit_limiter: u8,
    pub standing_start_assist: u8,
    pub auto_steer: f32,
    pub arcade_stability_control: f32,
    pub place_holder: [u8; 48],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SPageFileGraphicEvo {
    pub packetId: i32,
    pub status: i32,

    pub focused_car_id_a: u64,
    pub focused_car_id_b: u64,

    pub player_car_id_a: u64,
    pub player_car_id_b: u64,

    pub rpm: u16,

    pub is_rpm_limiter_on: u8,
    pub is_change_up_rpm: u8,
    pub is_change_down_rpm: u8,
    pub tc_active: u8,
    pub abs_active: u8,
    pub esc_active: u8,
    pub launch_active: u8,
    pub is_ignition_on: u8,
    pub is_engine_running: u8,
    pub kers_is_charging: u8,
    pub is_wrong_way: u8,
    pub is_drs_available: u8,
    pub battery_is_charging: u8,
    pub is_max_kj_per_lap_reached: u8,
    pub is_max_charge_kj_per_lap_reached: u8,

    pub display_speed_kmh: i16,
    pub display_speed_mph: i16,
    pub display_speed_ms: i16,

    pub pitspeeding_delta: f32,
    pub gear_int: i16,

    pub rpm_percent: f32,
    pub gas_percent: f32,
    pub brake_percent: f32,
    pub handbrake_percent: f32,
    pub clutch_percent: f32,
    pub steering_percent: f32,

    pub ffb_strength: f32,
    pub car_ffb_mupliplier: f32,

    pub water_temperature_percent: f32,

    pub water_pressure_bar: f32,
    pub fuel_pressure_bar: f32,

    pub water_temperature_c: i8,
    pub air_temperature_c: i8,
    pub oil_temperature_c: f32,
    pub oil_pressure_bar: f32,
    pub exhaust_temperature_c: f32,

    pub g_forces_x: f32,
    pub g_forces_y: f32,
    pub g_forces_z: f32,

    pub turbo_boost: f32,
    pub turbo_boost_level: f32,
    pub turbo_boost_perc: f32,

    pub steer_degrees: i32,
    pub current_km: f32,
    pub total_km: u32,
    pub total_driving_time_s: u32,

    pub time_of_day_hours: i32,
    pub time_of_day_minutes: i32,
    pub time_of_day_seconds: i32,

    pub delta_time_ms: i32,
    pub current_lap_time_ms: i32,
    pub predicted_lap_time_ms: i32,

    pub fuel_liter_current_quantity: f32,
    pub fuel_liter_current_quantity_percent: f32,
    pub fuel_liter_per_km: f32,
    pub km_per_fuel_liter: f32,

    pub current_torque: f32,
    pub current_bhp: i32,

    pub tyre_lf: SMEvoTyreState,
    pub tyre_rf: SMEvoTyreState,
    pub tyre_lr: SMEvoTyreState,
    pub tyre_rr: SMEvoTyreState,

    pub npos: f32,

    pub kers_charge_perc: f32,
    pub kers_current_perc: f32,

    pub control_lock_time: f32,

    pub car_damage: SMEvoDamageState,

    pub car_location: i32,

    pub pit_info: SMEvoPitInfo,

    pub fuel_liter_used: f32,
    pub fuel_liter_per_lap: f32,
    pub laps_possible_with_fuel: f32,

    pub battery_temperature: f32,
    pub battery_voltage: f32,

    pub instantaneous_fuel_liter_per_km: f32,
    pub instantaneous_km_per_fuel_liter: f32,

    pub gear_rpm_window: f32,

    pub instrumentation: SMEvoInstrumentation,
    pub instrumentation_min_limit: SMEvoInstrumentation,
    pub instrumentation_max_limit: SMEvoInstrumentation,

    pub electronics: SMEvoElectronics,
    pub electronics_min_limit: SMEvoElectronics,
    pub electronics_max_limit: SMEvoElectronics,
    pub electronics_is_modifiable: SMEvoElectronics,

    pub total_lap_count: i32,
    pub current_pos: u32,
    pub total_drivers: u32,

    pub last_laptime_ms: i32,
    pub best_laptime_ms: i32,

    pub flag: i32,
    pub global_flag: i32,

    pub max_gears: u32,
    pub engine_type: i32,
    pub has_kers: u8,
    pub is_last_lap: u8,

    pub performance_mode_name: [u8; 33],
    pub diff_coast_raw_value: f32,
    pub diff_power_raw_value: f32,

    pub race_cut_gained_time_ms: i32,
    pub distance_to_deadline: i32,
    pub race_cut_current_delta: f32,

    pub session_state: SMEvoSessionState,
    pub timing_state: SMEvoTimingState,

    pub player_ping: i32,
    pub player_latency: i32,
    pub player_cpu_usage: i32,
    pub player_cpu_usage_avg: i32,
    pub player_qos: i32,
    pub player_qos_avg: i32,
    pub player_fps: i32,
    pub player_fps_avg: i32,

    pub driver_name: [u8; 33],
    pub driver_surname: [u8; 33],
    pub car_model: [u8; 33],

    pub is_in_pit_box: u8,
    pub is_in_pit_lane: u8,
    pub is_valid_lap: u8,

    pub car_coordinates: [[f32; 3]; 60],

    pub gap_ahead: f32,
    pub gap_behind: f32,

    pub active_cars: u8,
    pub fuel_per_lap: f32,
    pub fuel_estimated_laps: f32,

    pub assists_state: SMEvoAssistsState,

    pub max_fuel: f32,
    pub max_turbo_boost: f32,
    pub use_single_compound: u8,

    pub car_ids: [[u64; 2]; 60],
}

#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct SPageFileStaticEvo {
    pub sm_version: [u8; 15],
    pub ac_evo_version: [u8; 15],

    pub session: i32,

    pub session_name: [u8; 33],
    pub event_id: u8,
    pub session_id: u8,

    pub starting_grip: i32,
    pub starting_ambient_temperature_c: f32,
    pub starting_ground_temperature_c: f32,

    pub is_static_weather: u8,
    pub is_timed_race: u8,
    pub is_online: u8,
    pub number_of_sessions: i32,

    pub nation: [u8; 33],
    pub longitude: f32,
    pub latitude: f32,

    pub track: [u8; 33],
    pub track_configuration: [u8; 33],
    pub track_length_m: f32,
}

// Compile-time size assertions matching wrapper.hpp static_assert checks.
const _: () = assert!(std::mem::size_of::<SMEvoTyreState>() == 256);
const _: () = assert!(std::mem::size_of::<SMEvoDamageState>() == 128);
const _: () = assert!(std::mem::size_of::<SMEvoPitInfo>() == 64);
const _: () = assert!(std::mem::size_of::<SMEvoElectronics>() == 128);
const _: () = assert!(std::mem::size_of::<SMEvoInstrumentation>() == 128);
const _: () = assert!(std::mem::size_of::<SMEvoSessionState>() == 256);
const _: () = assert!(std::mem::size_of::<SMEvoTimingState>() == 256);
const _: () = assert!(std::mem::size_of::<SMEvoAssistsState>() == 64);
