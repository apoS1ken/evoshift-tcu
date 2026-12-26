//! Application configuration and per-car profile data types.

pub mod storage;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DriveMode {
    Eco,
    #[default]
    Comfort,
    Sport,
    Track,
    AutoSync,
    Manual,
}

impl DriveMode {
    pub const ALL: [DriveMode; 6] = [
        DriveMode::Eco,
        DriveMode::Comfort,
        DriveMode::Sport,
        DriveMode::Track,
        DriveMode::AutoSync,
        DriveMode::Manual,
    ];

    pub fn cycle_next(self) -> Self {
        self.cycle_next_with_manual(true)
    }

    pub fn cycle_next_with_manual(self, include_manual: bool) -> Self {
        match self {
            DriveMode::Eco => DriveMode::Comfort,
            DriveMode::Comfort => DriveMode::Sport,
            DriveMode::Sport => DriveMode::Track,
            DriveMode::Track => {
                if include_manual {
                    DriveMode::Manual
                } else {
                    DriveMode::Eco
                }
            }
            DriveMode::Manual => DriveMode::Eco,
            DriveMode::AutoSync => DriveMode::Eco,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DriveMode::Eco => "ECO",
            DriveMode::Comfort => "COMFORT",
            DriveMode::Sport => "SPORT",
            DriveMode::Track => "TRACK",
            DriveMode::AutoSync => "AUTO-SYNC",
            DriveMode::Manual => "MANUAL",
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self {
            DriveMode::Eco => "ECO",
            DriveMode::Comfort => "D",
            DriveMode::Sport => "S",
            DriveMode::Track => "T",
            DriveMode::AutoSync => "A",
            DriveMode::Manual => "M",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TransmissionStyle {
    #[default]
    ModernDct,
    SportAt,
    ClassicAt,
    RaceSequential,
}

impl TransmissionStyle {
    pub const ALL: [TransmissionStyle; 4] = [
        TransmissionStyle::ModernDct,
        TransmissionStyle::SportAt,
        TransmissionStyle::ClassicAt,
        TransmissionStyle::RaceSequential,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TransmissionStyle::ModernDct => "Modern DCT (PDK / F1)",
            TransmissionStyle::SportAt => "Sport AT (ZF 8HP)",
            TransmissionStyle::ClassicAt => "Classic AT / SMG",
            TransmissionStyle::RaceSequential => "Race Sequential (GT3)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            TransmissionStyle::ModernDct => "Instant response, crisp shifts, tight hysteresis",
            TransmissionStyle::SportAt => "Smooth daily pace, decisive kickdown & upshift",
            TransmissionStyle::ClassicAt => "Relaxed decision pacing, wider gear spacing",
            TransmissionStyle::RaceSequential => "Track-focused rapid shifts, high downshift ceiling",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum KeySendMode {
    #[default]
    VkAndScanCode,
    ScanCodeOnly,
}

impl KeySendMode {
    pub const ALL: [KeySendMode; 2] = [KeySendMode::VkAndScanCode, KeySendMode::ScanCodeOnly];

    pub fn label(self) -> &'static str {
        match self {
            KeySendMode::VkAndScanCode => "VK + ScanCode (Recommended)",
            KeySendMode::ScanCodeOnly => "ScanCode Only (DirectInput)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum InputStyle {
    #[default]
    Auto,
    Wheel,
    Gamepad,
    Keyboard,
}

impl InputStyle {
    pub const ALL: [InputStyle; 4] = [
        InputStyle::Auto,
        InputStyle::Wheel,
        InputStyle::Gamepad,
        InputStyle::Keyboard,
    ];

    pub fn label(self) -> &'static str {
        match self {
            InputStyle::Auto => "Auto",
            InputStyle::Wheel => "Wheel & Pedals",
            InputStyle::Gamepad => "Gamepad",
            InputStyle::Keyboard => "Keyboard",
        }
    }

    pub fn throttle_ema_tau_s(self) -> f32 {
        match self {
            InputStyle::Wheel => 0.08,
            InputStyle::Auto => 0.13,
            InputStyle::Gamepad => 0.13,
            InputStyle::Keyboard => 0.22,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GamepadModeBinding {
    Off,
    R3,
    #[default]
    L3,
    L3AndR3,
    Back,
    BackAndRb,
    DPadRight,
}

impl GamepadModeBinding {
    pub const ALL: [GamepadModeBinding; 7] = [
        GamepadModeBinding::Off,
        GamepadModeBinding::R3,
        GamepadModeBinding::L3,
        GamepadModeBinding::L3AndR3,
        GamepadModeBinding::Back,
        GamepadModeBinding::BackAndRb,
        GamepadModeBinding::DPadRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GamepadModeBinding::Off => "Off",
            GamepadModeBinding::R3 => "R3 (Right Stick Click)",
            GamepadModeBinding::L3 => "L3 (Left Stick Click)",
            GamepadModeBinding::L3AndR3 => "L3 + R3 (Both Sticks)",
            GamepadModeBinding::Back => "Back / View",
            GamepadModeBinding::BackAndRb => "Back + RB",
            GamepadModeBinding::DPadRight => "D-Pad Right",
        }
    }
}

/// Automatically infer a sensible initial `TransmissionStyle` for a car on first encounter.
/// Never overwrites an already-saved user profile on disk.
pub fn infer_transmission_style(
    car_model: &str,
    max_gears: u8,
    redline_rpm: u32,
    fallback: TransmissionStyle,
) -> TransmissionStyle {
    let lower = car_model.trim().to_ascii_lowercase();
    if [
        "gt3",
        "gt4",
        "cup",
        "challenge",
        "corse",
        "race",
        "lms",
        "evo2",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return TransmissionStyle::RaceSequential;
    }
    if [
        "bmw",
        "m2",
        "m3",
        "m4",
        "giulia",
        "alfa",
        "gt 63",
        "c63",
        "camaro",
        "mustang",
        "supra",
        "zl1",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return TransmissionStyle::SportAt;
    }
    if [
        "porsche",
        "911",
        "cayman",
        "audi",
        "r8",
        "ferrari",
        "lamborghini",
        "huracan",
        "mclaren",
        "nsx",
        "gt-r",
        "gtr",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return TransmissionStyle::ModernDct;
    }
    if lower.contains("amg") || lower.contains("mercedes") {
        return if max_gears >= 8 {
            TransmissionStyle::SportAt
        } else {
            TransmissionStyle::ModernDct
        };
    }
    if [
        "198",
        "199",
        "e30",
        "e36",
        "delta",
        "cosworth",
        "countach",
        "f40",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
        || (max_gears > 0 && max_gears <= 5 && redline_rpm > 0 && redline_rpm < 7200)
    {
        return TransmissionStyle::ClassicAt;
    }
    if max_gears >= 8 {
        return TransmissionStyle::SportAt;
    }
    fallback
}

fn default_true() -> bool {
    true
}
fn default_shift_up_vk() -> u16 {
    0x58 // 'X' (AC EVO default keyboard Shift Up)
}
fn default_shift_down_vk() -> u16 {
    0x5A // 'Z' (AC EVO default keyboard Shift Down)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum HudStyle {
    #[default]
    AcEvoAddon,
    FullCard,
}

impl HudStyle {
    pub const ALL: [HudStyle; 2] = [HudStyle::AcEvoAddon, HudStyle::FullCard];

    pub fn label(self) -> &'static str {
        match self {
            HudStyle::AcEvoAddon => "AC EVO Add-on (Compact Pills)",
            HudStyle::FullCard => "Classic Full Card",
        }
    }
}

fn default_hotkey_mode_vk() -> u16 {
    0x2D // Insert (unused by AC EVO, safe across TR/EN keyboards & laptop Fn-lock)
}
fn default_hotkey_toggle_vk() -> u16 {
    0x77 // F8
}
fn default_hotkey_hud_vk() -> u16 {
    0x78 // F9
}
fn default_hotkey_window_vk() -> u16 {
    0x79 // F10
}
fn default_key_pulse_ms() -> u64 {
    45
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ManualOverridePolicy {
    #[default]
    SmartTemporary,
    HoldUntilReturn,
    Off,
}

impl ManualOverridePolicy {
    pub const ALL: [ManualOverridePolicy; 3] = [
        ManualOverridePolicy::SmartTemporary,
        ManualOverridePolicy::HoldUntilReturn,
        ManualOverridePolicy::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ManualOverridePolicy::SmartTemporary => "Smart Temporary (PDK / ZF)",
            ManualOverridePolicy::HoldUntilReturn => "Hold Until Return (Sector M)",
            ManualOverridePolicy::Off => "Off (Brief 1.5s Hold)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ManualOverridePolicy::SmartTemporary => {
                "Auto-returns after timer, full stop, or steady cruise; pauses only in corners, braking, or slip"
            }
            ManualOverridePolicy::HoldUntilReturn => {
                "Stays in Manual until you tap the Mode button or come to a full stop"
            }
            ManualOverridePolicy::Off => {
                "No manual lock; briefly protects your shift (1.5s) then resumes Auto"
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidButtonBinding {
    pub vendor_id: u16,
    pub product_id: u16,
    pub button_usage: u16,
    pub device_label: String,
}

impl HidButtonBinding {
    pub fn display_label(&self) -> String {
        format!("{} · Btn {}", self.device_label, self.button_usage)
    }
}

fn default_override_duration_s() -> f32 {
    5.0
}
fn default_hud_pos() -> [f32; 2] {
    [40.0, 40.0]
}
fn default_hud_scale() -> f32 {
    1.0
}
fn default_hud_opacity() -> f32 {
    0.88
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub drive_mode: DriveMode,
    pub auto_sync_fallback: DriveMode,
    pub input_style: InputStyle,
    pub key_send_mode: KeySendMode,
    pub default_transmission_style: TransmissionStyle,
    #[serde(default = "default_shift_up_vk")]
    pub shift_up_vk: u16,
    #[serde(default = "default_shift_down_vk")]
    pub shift_down_vk: u16,
    #[serde(default = "default_hotkey_mode_vk")]
    pub hotkey_cycle_mode_vk: u16,
    #[serde(default = "default_hotkey_toggle_vk")]
    pub hotkey_toggle_tcu_vk: u16,
    #[serde(default = "default_hotkey_hud_vk")]
    pub hotkey_toggle_hud_vk: u16,
    #[serde(default = "default_hotkey_window_vk")]
    pub hotkey_toggle_window_vk: u16,
    #[serde(default = "default_key_pulse_ms")]
    pub key_pulse_ms: u64,
    #[serde(default = "default_true")]
    pub require_acevo_focused: bool,
    #[serde(default = "default_override_duration_s")]
    pub override_duration_s: f32,
    #[serde(default)]
    pub override_policy: ManualOverridePolicy,
    #[serde(default = "default_true")]
    pub override_redline_guard: bool,
    #[serde(default = "default_true")]
    pub override_stall_guard: bool,
    #[serde(default = "default_true")]
    pub neutral_launch_assist: bool,
    #[serde(default = "default_true")]
    pub hud_enabled: bool,
    #[serde(default = "default_true")]
    pub hide_hud_when_disconnected: bool,
    #[serde(default = "default_true")]
    pub hud_show_adaptation: bool,
    #[serde(default)]
    pub hud_style: HudStyle,
    #[serde(default)]
    pub gamepad_mode_binding: GamepadModeBinding,
    #[serde(default)]
    pub hid_mode_binding: Option<HidButtonBinding>,
    #[serde(default = "default_true")]
    pub audio_feedback_enabled: bool,
    #[serde(default = "default_true")]
    pub include_manual_in_cycle: bool,
    #[serde(default = "default_true")]
    pub remember_mode_per_car: bool,
    #[serde(default = "default_true")]
    pub adaptive_learning_enabled: bool,
    #[serde(default = "default_hud_pos")]
    pub hud_pos: [f32; 2],
    #[serde(default = "default_hud_scale")]
    pub hud_scale: f32,
    #[serde(default = "default_hud_opacity")]
    pub hud_opacity: f32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            drive_mode: DriveMode::Comfort,
            auto_sync_fallback: DriveMode::Comfort,
            input_style: InputStyle::Auto,
            key_send_mode: KeySendMode::VkAndScanCode,
            default_transmission_style: TransmissionStyle::ModernDct,
            shift_up_vk: default_shift_up_vk(),
            shift_down_vk: default_shift_down_vk(),
            hotkey_cycle_mode_vk: default_hotkey_mode_vk(),
            hotkey_toggle_tcu_vk: default_hotkey_toggle_vk(),
            hotkey_toggle_hud_vk: default_hotkey_hud_vk(),
            hotkey_toggle_window_vk: default_hotkey_window_vk(),
            key_pulse_ms: default_key_pulse_ms(),
            require_acevo_focused: true,
            override_duration_s: default_override_duration_s(),
            override_policy: ManualOverridePolicy::SmartTemporary,
            override_redline_guard: true,
            override_stall_guard: true,
            neutral_launch_assist: true,
            hud_enabled: true,
            hide_hud_when_disconnected: true,
            hud_show_adaptation: true,
            hud_style: HudStyle::AcEvoAddon,
            gamepad_mode_binding: GamepadModeBinding::L3,
            hid_mode_binding: None,
            audio_feedback_enabled: true,
            include_manual_in_cycle: true,
            remember_mode_per_car: true,
            adaptive_learning_enabled: true,
            hud_pos: default_hud_pos(),
            hud_scale: default_hud_scale(),
            hud_opacity: default_hud_opacity(),
        }
    }
}

fn default_corner_sensitivity() -> f32 {
    1.0
}

/// Format the exact zero-CMD Steam Launch Options line for auto-launch & auto-exit.
pub fn format_steam_launch_option(exe_path: &str) -> String {
    format!("\"{exe_path}\" --minimized --auto-exit -- %command%")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CarProfile {
    pub car_model: String,
    pub transmission_style: TransmissionStyle,
    /// Learned `rpm / speed_kmh` ratio per forward gear (1..=10).
    pub learned_ratios: BTreeMap<u8, f32>,
    /// Number of steady-state samples aggregated for each forward gear.
    pub ratio_samples: BTreeMap<u8, u32>,
    pub max_gears: Option<u8>,
    pub redline_rpm: Option<u32>,
    /// Global RPM threshold shift (-0.10..=0.10).
    pub rpm_offset_pct: f32,
    /// Multiplier for cornering hold sensitivity (0.5 = looser, 1.5 = tighter).
    #[serde(default = "default_corner_sensitivity")]
    pub corner_sensitivity: f32,
    /// Learned WOT power curve (BHP) keyed by 5% RPM bucket (`10..=19` -> 50%..100%).
    #[serde(default)]
    pub power_curve_bhp: BTreeMap<u8, f32>,
    /// Sample count per RPM bucket in `power_curve_bhp`.
    #[serde(default)]
    pub power_curve_samples: BTreeMap<u8, u32>,
    /// Learned peak power RPM fraction (0.50..=1.00) once >= 40 WOT samples exist.
    #[serde(default)]
    pub learned_peak_power_rpm_frac: Option<f32>,
    /// Maximum turbo boost (bar) observed for this vehicle.
    #[serde(default)]
    pub max_boost_seen_bar: f32,
    /// User's remembered preferred drive mode for this vehicle (preserved on reset_learned).
    #[serde(default)]
    pub preferred_mode: Option<DriveMode>,
    /// Learned WOT torque curve (Nm) keyed by 2.5% RPM bucket (`12..=39` -> 30%..100%).
    #[serde(default)]
    pub torque_curve_nm: BTreeMap<u8, f32>,
    /// Sample count per RPM bucket in `torque_curve_nm`.
    #[serde(default)]
    pub torque_curve_samples: BTreeMap<u8, u32>,
    /// Learned WOT turbo boost curve (bar) keyed by 2.5% RPM bucket (`12..=39`).
    #[serde(default)]
    pub boost_curve_bar: BTreeMap<u8, f32>,
    /// Learned engine idle RPM (when stopped and off-throttle).
    #[serde(default)]
    pub learned_idle_rpm: Option<f32>,
    /// Number of clean idle RPM samples collected.
    #[serde(default)]
    pub idle_samples: u32,
    /// Learned peak torque RPM fraction (0.30..=1.00).
    #[serde(default)]
    pub learned_peak_torque_rpm_frac: Option<f32>,
    /// Learned turbo spool-up RPM fraction (first bucket >= 35% max boost).
    #[serde(default)]
    pub learned_spool_rpm_frac: Option<f32>,
    /// Exponential moving average of closed-loop shift confirmation latency (ms).
    #[serde(default)]
    pub learned_shift_ms_ema: Option<f32>,
    /// Number of confirmed shifts used for `learned_shift_ms_ema`.
    #[serde(default)]
    pub shift_ms_samples: u32,
    /// Learned peak lateral grip envelope (G) for corner-hold scaling.
    #[serde(default)]
    pub learned_peak_lat_g: Option<f32>,
    /// Number of high-speed cornering samples collected.
    #[serde(default)]
    pub lat_g_samples: u32,
    /// Learned peak braking deceleration envelope (G).
    #[serde(default)]
    pub learned_peak_brake_g: Option<f32>,
    /// Number of hard braking samples collected.
    #[serde(default)]
    pub brake_g_samples: u32,
}

impl Default for CarProfile {
    fn default() -> Self {
        Self {
            car_model: "default".to_string(),
            transmission_style: TransmissionStyle::ModernDct,
            learned_ratios: BTreeMap::new(),
            ratio_samples: BTreeMap::new(),
            max_gears: None,
            redline_rpm: None,
            rpm_offset_pct: 0.0,
            corner_sensitivity: 1.0,
            power_curve_bhp: BTreeMap::new(),
            power_curve_samples: BTreeMap::new(),
            learned_peak_power_rpm_frac: None,
            max_boost_seen_bar: 0.0,
            preferred_mode: None,
            torque_curve_nm: BTreeMap::new(),
            torque_curve_samples: BTreeMap::new(),
            boost_curve_bar: BTreeMap::new(),
            learned_idle_rpm: None,
            idle_samples: 0,
            learned_peak_torque_rpm_frac: None,
            learned_spool_rpm_frac: None,
            learned_shift_ms_ema: None,
            shift_ms_samples: 0,
            learned_peak_lat_g: None,
            lat_g_samples: 0,
            learned_peak_brake_g: None,
            brake_g_samples: 0,
        }
    }
}

impl CarProfile {
    pub fn new(car_model: &str, default_style: TransmissionStyle) -> Self {
        Self {
            car_model: car_model.to_string(),
            transmission_style: default_style,
            ..Self::default()
        }
    }

    pub fn reset_learned(&mut self) {
        self.learned_ratios.clear();
        self.ratio_samples.clear();
        self.max_gears = None;
        self.redline_rpm = None;
        self.power_curve_bhp.clear();
        self.power_curve_samples.clear();
        self.learned_peak_power_rpm_frac = None;
        self.max_boost_seen_bar = 0.0;
        self.torque_curve_nm.clear();
        self.torque_curve_samples.clear();
        self.boost_curve_bar.clear();
        self.learned_idle_rpm = None;
        self.idle_samples = 0;
        self.learned_peak_torque_rpm_frac = None;
        self.learned_spool_rpm_frac = None;
        self.learned_shift_ms_ema = None;
        self.shift_ms_samples = 0;
        self.learned_peak_lat_g = None;
        self.lat_g_samples = 0;
        self.learned_peak_brake_g = None;
        self.brake_g_samples = 0;
    }
}
