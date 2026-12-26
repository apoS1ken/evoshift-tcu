//! Driving dynamics guards: throttle smoothing, kickdown, cornering hold, slip hold, and grade logic.

use serde::{Deserialize, Serialize};

use crate::config::{CarProfile, InputStyle};
use crate::input::ShiftDirection;
use crate::telemetry::TelemetryFrame;

const CORNER_EXIT_RELEASE_S: f64 = 0.35;
const SLIP_HOLD_RATIO_THRESHOLD: f32 = 0.26;
const HANDBRAKE_HOLD_THRESHOLD: f32 = 0.10;
const UPHILL_PITCH_START_RAD: f32 = 0.04;
const DOWNHILL_PITCH_START_RAD: f32 = -0.05;
const KICKDOWN_SOFT_GAS_THRESHOLD: f32 = 0.75;
const KICKDOWN_SOFT_RATE_THRESHOLD: f32 = 1.8;
const KICKDOWN_GAS_THRESHOLD: f32 = 0.92;
const KICKDOWN_RATE_THRESHOLD: f32 = 2.2;
const NEUTRAL_LAUNCH_GAS: f32 = 0.20;
const NEUTRAL_LAUNCH_SPEED_MAX_KMH: f32 = 5.0;
const NEUTRAL_LAUNCH_HOLD_S: f64 = 0.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KickdownLevel {
    None,
    Soft,
    Full,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveFlags {
    pub corner_hold: bool,
    pub slip_hold: bool,
    pub over_rev_block: bool,
    pub kickdown: bool,
    pub brake_downshift: bool,
    pub grade_hold: bool,
    pub coast_hold: bool,
    pub zero_gas_hold: bool,
    pub overdrive_hold: bool,
    pub launch_hold: bool,
    pub top_gear_limit: bool,
    #[serde(default)]
    pub bump_hold: bool,
    #[serde(default)]
    pub lock_hold: bool,
}

impl ActiveFlags {
    pub fn primary_badge(&self) -> Option<&'static str> {
        if self.over_rev_block {
            Some("OVER-REV")
        } else if self.corner_hold {
            Some("CORNER")
        } else if self.slip_hold {
            Some("SLIP")
        } else if self.lock_hold {
            Some("LOCK")
        } else if self.launch_hold {
            Some("LAUNCH")
        } else if self.bump_hold {
            Some("BUMP")
        } else if self.kickdown {
            Some("KICKDOWN")
        } else if self.brake_downshift {
            Some("BRAKE DS")
        } else if self.coast_hold {
            Some("COAST HOLD")
        } else if self.grade_hold {
            Some("GRADE")
        } else if self.overdrive_hold {
            Some("OD HOLD")
        } else if self.zero_gas_hold {
            Some("0-GAS")
        } else {
            None
        }
    }
}

pub struct ThrottleTracker {
    smooth_gas: f32,
    prev_raw_gas: f32,
    raw_d_gas_dt: f32,
    soft_throttle_elapsed_s: f64,
    soft_kickdown_latched: bool,
    high_throttle_elapsed_s: f64,
    kickdown_latched: bool,
    neutral_launch_elapsed_s: f64,
    initialized: bool,
}

impl Default for ThrottleTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ThrottleTracker {
    pub fn new() -> Self {
        Self {
            smooth_gas: 0.0,
            prev_raw_gas: 0.0,
            raw_d_gas_dt: 0.0,
            soft_throttle_elapsed_s: 0.0,
            soft_kickdown_latched: false,
            high_throttle_elapsed_s: 0.0,
            kickdown_latched: false,
            neutral_launch_elapsed_s: 0.0,
            initialized: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn update(
        &mut self,
        frame: &TelemetryFrame,
        dt_s: f64,
        input_style: InputStyle,
        tau_mult: f32,
    ) {
        let dt = dt_s.clamp(0.0005, 0.25) as f32;
        if !self.initialized {
            self.smooth_gas = frame.gas;
            self.prev_raw_gas = frame.gas;
            self.raw_d_gas_dt = 0.0;
            self.initialized = true;
            return;
        }

        let tau = (input_style.throttle_ema_tau_s() * tau_mult).clamp(0.02, 0.40);
        let alpha = (dt / (tau + dt)).clamp(0.0, 1.0);
        self.smooth_gas += (frame.gas - self.smooth_gas) * alpha;
        self.raw_d_gas_dt = (frame.gas - self.prev_raw_gas) / dt;
        self.prev_raw_gas = frame.gas;

        // 2-stage kickdown detection: Soft (passing, 1 gear) vs Full (WOT stomp, multi-gear).
        let dt_clamped = dt_s.clamp(0.0, 0.25);
        if frame.gas >= KICKDOWN_SOFT_GAS_THRESHOLD {
            if self.raw_d_gas_dt >= KICKDOWN_SOFT_RATE_THRESHOLD
                || (self.smooth_gas < 0.72 && frame.gas >= KICKDOWN_SOFT_GAS_THRESHOLD)
            {
                self.soft_kickdown_latched = true;
            }
            self.soft_throttle_elapsed_s += dt_clamped;
        } else if frame.gas < 0.65 {
            self.soft_throttle_elapsed_s = 0.0;
            self.soft_kickdown_latched = false;
        }

        if frame.gas >= KICKDOWN_GAS_THRESHOLD {
            if self.raw_d_gas_dt >= KICKDOWN_RATE_THRESHOLD {
                self.kickdown_latched = true;
            }
            self.high_throttle_elapsed_s += dt_clamped;
        } else if frame.gas < 0.85 {
            self.high_throttle_elapsed_s = 0.0;
            self.kickdown_latched = false;
        }

        // Neutral -> 1st launch assist timer.
        if frame.gear == crate::telemetry::Gear::Neutral
            && frame.speed_kmh < NEUTRAL_LAUNCH_SPEED_MAX_KMH
            && frame.brake < 0.15
            && frame.gas > NEUTRAL_LAUNCH_GAS
        {
            self.neutral_launch_elapsed_s += dt_s.clamp(0.0, 0.25);
        } else {
            self.neutral_launch_elapsed_s = 0.0;
        }
    }

    pub fn smooth_gas(&self) -> f32 {
        self.smooth_gas
    }

    pub fn raw_d_gas_dt(&self) -> f32 {
        self.raw_d_gas_dt
    }

    /// Return the active 2-stage kickdown level confirmed for `confirm_ms`.
    pub fn kickdown_level(&self, confirm_ms: u64) -> KickdownLevel {
        let required_s = (confirm_ms as f64) / 1000.0;
        if self.kickdown_latched && self.high_throttle_elapsed_s >= required_s {
            KickdownLevel::Full
        } else if self.soft_kickdown_latched && self.soft_throttle_elapsed_s >= required_s {
            KickdownLevel::Soft
        } else {
            KickdownLevel::None
        }
    }

    /// True when throttle stomp has been confirmed long enough for the active transmission style.
    pub fn is_kickdown_requested(&self, confirm_ms: u64) -> bool {
        self.kickdown_level(confirm_ms) != KickdownLevel::None
    }

    pub fn clear_soft_kickdown(&mut self) {
        self.soft_kickdown_latched = false;
        self.soft_throttle_elapsed_s = 0.0;
    }

    pub fn clear_kickdown(&mut self) {
        self.kickdown_latched = false;
        self.soft_kickdown_latched = false;
    }

    pub fn is_neutral_launch_ready(&self) -> bool {
        self.neutral_launch_elapsed_s >= NEUTRAL_LAUNCH_HOLD_S
    }

    pub fn reset_neutral_launch(&mut self) {
        self.neutral_launch_elapsed_s = 0.0;
    }
}

pub struct CornerHoldGuard {
    active: bool,
    exit_timer_s: f64,
    prev_abs_steer: f32,
    initialized_steer: bool,
}

impl Default for CornerHoldGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl CornerHoldGuard {
    pub fn new() -> Self {
        Self {
            active: false,
            exit_timer_s: 0.0,
            prev_abs_steer: 0.0,
            initialized_steer: false,
        }
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.exit_timer_s = 0.0;
        self.prev_abs_steer = 0.0;
        self.initialized_steer = false;
    }

    pub fn update(
        &mut self,
        frame: &TelemetryFrame,
        dt_s: f64,
        lat_g_threshold: f32,
        steer_threshold: f32,
        sensitivity: f32,
    ) -> bool {
        self.update_with_unwind(frame, dt_s, lat_g_threshold, steer_threshold, sensitivity, 0.0)
    }

    /// Corner hold with Porsche PDK-style steering-unwind exit release.
    pub fn update_with_unwind(
        &mut self,
        frame: &TelemetryFrame,
        dt_s: f64,
        lat_g_threshold: f32,
        steer_threshold: f32,
        sensitivity: f32,
        raw_d_gas_dt: f32,
    ) -> bool {
        // Higher sensitivity (>1.0) lowers thresholds so corner hold engages earlier.
        let sens = sensitivity.clamp(0.5, 1.5);
        let eff_lat_g = lat_g_threshold / sens;
        let eff_steer = steer_threshold / sens;

        let abs_steer = frame.steer_angle.abs();
        let dt = dt_s.clamp(0.0005, 0.25) as f32;
        let d_abs_steer_dt = if self.initialized_steer {
            (abs_steer - self.prev_abs_steer) / dt
        } else {
            0.0
        };
        self.prev_abs_steer = abs_steer;
        self.initialized_steer = true;

        let unwinding_exit = self.active
            && d_abs_steer_dt < -0.15
            && frame.lat_g.abs() <= eff_lat_g * 1.15
            && frame.gas >= 0.35
            && raw_d_gas_dt >= -0.05;
        if unwinding_exit {
            self.active = false;
            self.exit_timer_s = 0.0;
            return false;
        }

        let in_corner = frame.speed_kmh > 20.0
            && (frame.lat_g.abs() > eff_lat_g || abs_steer > eff_steer);

        if in_corner {
            self.active = true;
            self.exit_timer_s = CORNER_EXIT_RELEASE_S;
        } else if self.active {
            self.exit_timer_s -= dt_s.clamp(0.0, 0.25);
            if self.exit_timer_s <= 0.0 {
                self.active = false;
                self.exit_timer_s = 0.0;
            }
        }
        self.active
    }
}

/// Holds upshifts after braking/downshifting and after sudden throttle lift-off ("Fast-Off")
/// to prevent premature upshifts entering corners or coasting.
pub struct CoastAndBrakeHoldGuard {
    hold_until_s: f64,
    fast_off_until_s: f64,
    recent_high_gas_s: f64,
    was_high_gas_latched: bool,
}

impl Default for CoastAndBrakeHoldGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl CoastAndBrakeHoldGuard {
    pub fn new() -> Self {
        Self {
            hold_until_s: -10.0,
            fast_off_until_s: -10.0,
            recent_high_gas_s: -10.0,
            was_high_gas_latched: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn is_fast_off_active(&self, now_s: f64) -> bool {
        now_s < self.fast_off_until_s
    }

    pub fn notify_downshift(&mut self, now_s: f64, hold_s: f64) {
        self.hold_until_s = self.hold_until_s.max(now_s + hold_s);
    }

    pub fn update(
        &mut self,
        frame: &TelemetryFrame,
        now_s: f64,
        post_brake_hold_s: f64,
        fast_off_hold_s: f64,
    ) -> bool {
        // Post-brake hold: keep gear held right after braking while coasting into the corner.
        if frame.brake >= 0.25 && frame.speed_kmh > 20.0 {
            self.hold_until_s = self.hold_until_s.max(now_s + post_brake_hold_s);
        }

        // Fast-Off (lift-off) hold: distinguishes abrupt lift-off (<= 0.35 s) from gentle coast.
        if frame.gas >= 0.55 {
            self.recent_high_gas_s = now_s;
            self.was_high_gas_latched = true;
        } else if self.was_high_gas_latched && frame.gas < 0.12 {
            self.was_high_gas_latched = false;
            if frame.speed_kmh > 30.0 && (now_s - self.recent_high_gas_s) <= 0.35 {
                self.hold_until_s = self.hold_until_s.max(now_s + fast_off_hold_s);
                self.fast_off_until_s = self.fast_off_until_s.max(now_s + fast_off_hold_s);
            }
        } else if (now_s - self.recent_high_gas_s) > 0.60 {
            self.was_high_gas_latched = false;
        }

        // Deliberate acceleration immediately clears hold so upshifts stay crisp.
        if frame.gas >= 0.35 {
            self.hold_until_s = -10.0;
            self.fast_off_until_s = -10.0;
            return false;
        }

        now_s < self.hold_until_s && frame.gas < 0.20
    }
}

/// Detect wheelspin / burnout by comparing actual RPM against expected RPM from learned gear ratio.
pub fn is_ratio_wheelspin(frame: &TelemetryFrame, profile: &CarProfile) -> bool {
    let gear = match frame.gear.forward_num() {
        Some(g) => g,
        None => return false,
    };
    if frame.clutch < 0.90 {
        return false;
    }
    if !((gear <= 2 && frame.speed_kmh < 100.0) || frame.max_slip_ratio >= 0.12) {
        return false;
    }
    if !crate::tcu::gear_learner::GearRatioLearner::is_gear_ratio_monotonic(profile, gear) {
        return false;
    }
    let samples = profile.ratio_samples.get(&gear).copied().unwrap_or(0);
    if samples < 5 {
        return false;
    }
    let Some(&ratio) = profile.learned_ratios.get(&gear) else {
        return false;
    };
    if !ratio.is_finite() || ratio < 1.0 {
        return false;
    }
    let expected_rpm = frame.speed_kmh.max(5.0) * ratio;
    (frame.rpms as f32) > (expected_rpm * 1.28).max(expected_rpm + 1200.0)
}

/// Evaluate wheel slip, TC intervention, handbrake, and launch control holds.
pub fn is_slip_hold(frame: &TelemetryFrame) -> (bool, bool) {
    let launch_hold = frame.launch_active;
    let slip_hold = frame.max_slip_ratio > SLIP_HOLD_RATIO_THRESHOLD
        || frame.tc_in_action
        || frame.handbrake > HANDBRAKE_HOLD_THRESHOLD;
    (slip_hold, launch_hold)
}

/// Smoothed speed-derivative deceleration tracker (noise-free G estimate across live & replay data).
pub struct DecelTracker {
    prev_speed_kmh: f32,
    decel_g: f32,
    initialized: bool,
}

impl Default for DecelTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl DecelTracker {
    pub fn new() -> Self {
        Self {
            prev_speed_kmh: 0.0,
            decel_g: 0.0,
            initialized: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn decel_g(&self) -> f32 {
        self.decel_g
    }

    pub fn update(&mut self, frame: &TelemetryFrame, dt_s: f64) -> f32 {
        if !self.initialized {
            self.prev_speed_kmh = frame.speed_kmh;
            self.decel_g = 0.0;
            self.initialized = true;
            return 0.0;
        }
        let dt = dt_s.clamp(0.0005, 0.25) as f32;
        let raw_decel = (-(frame.speed_kmh - self.prev_speed_kmh) / (dt * 35.316)).clamp(0.0, 2.5);
        self.prev_speed_kmh = frame.speed_kmh;

        let alpha = (dt / (0.10 + dt)).clamp(0.0, 1.0);
        self.decel_g += (raw_decel - self.decel_g) * alpha;
        self.decel_g
    }
}

/// Smoothed `dRPM/dt` tracker for predictive WOT upshifts in short lower gears.
pub struct RpmRateTracker {
    prev_rpm: f32,
    prev_gear: Option<crate::telemetry::Gear>,
    rpm_rate_per_s: f32,
    initialized: bool,
}

impl Default for RpmRateTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl RpmRateTracker {
    pub fn new() -> Self {
        Self {
            prev_rpm: 0.0,
            prev_gear: None,
            rpm_rate_per_s: 0.0,
            initialized: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn update(&mut self, frame: &TelemetryFrame, dt_s: f64) {
        if !self.initialized || self.prev_gear != Some(frame.gear) {
            self.prev_rpm = frame.rpms as f32;
            self.prev_gear = Some(frame.gear);
            self.rpm_rate_per_s = 0.0;
            self.initialized = true;
            return;
        }
        let dt = dt_s.clamp(0.0005, 0.25) as f32;
        let raw_rate = ((frame.rpms as f32 - self.prev_rpm) / dt).clamp(-12_000.0, 12_000.0);
        self.prev_rpm = frame.rpms as f32;

        let alpha = (dt / (0.04 + dt)).clamp(0.0, 1.0);
        self.rpm_rate_per_s += (raw_rate - self.rpm_rate_per_s) * alpha;
    }

    /// Return predicted RPM fraction `lead_s` ahead during hard engaged WOT acceleration.
    pub fn predictive_rpm_frac(
        &self,
        frame: &TelemetryFrame,
        effective_max_rpm: f32,
        rpm_frac: f32,
        lead_s: f32,
        slip_hold: bool,
    ) -> f32 {
        if lead_s <= 0.0
            || self.rpm_rate_per_s <= 400.0
            || frame.gas < 0.70
            || frame.clutch < 0.90
            || slip_hold
            || effective_max_rpm < 1000.0
        {
            return rpm_frac;
        }
        let lead_frac = ((self.rpm_rate_per_s * lead_s) / effective_max_rpm).clamp(0.0, 0.055);
        (rpm_frac + lead_frac).min(1.2)
    }
}

/// True when a turbocharged car is actively building meaningful boost (inactive on NA cars).
pub fn is_turbo_loaded(frame: &TelemetryFrame, profile: &CarProfile) -> bool {
    profile.max_boost_seen_bar >= 0.35
        && frame.turbo_boost_bar.is_finite()
        && frame.turbo_boost_bar >= profile.max_boost_seen_bar * 0.45
}

/// True when a turbocharged car is in its lag zone under heavy throttle at lower RPM.
pub fn is_turbo_lag_zone(frame: &TelemetryFrame, profile: &CarProfile, rpm_frac: f32) -> bool {
    profile.max_boost_seen_bar >= 0.35
        && frame.turbo_boost_bar.is_finite()
        && frame.turbo_boost_bar < profile.max_boost_seen_bar * 0.25
        && frame.gas >= 0.70
        && rpm_frac < 0.55
}

/// Holds upshifts and non-emergency downshifts briefly when crossing kerbs or going airborne.
pub struct AirborneKerbGuard {
    hold_until_s: f64,
}

impl Default for AirborneKerbGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl AirborneKerbGuard {
    const AIRBORNE_KERB_HOLD_S: f64 = 0.18;
    const KERB_VIBRATION_THRESHOLD: f32 = 0.35;

    pub fn new() -> Self {
        Self { hold_until_s: -10.0 }
    }

    pub fn reset(&mut self) {
        self.hold_until_s = -10.0;
    }

    /// Returns `(bump_hold, is_airborne)`.
    pub fn update(&mut self, frame: &TelemetryFrame, now_s: f64) -> (bool, bool) {
        let is_airborne = frame.speed_kmh > 35.0 && frame.airborne_wheels >= 2;
        let kerb_hit = frame.speed_kmh > 35.0 && frame.kerb_vibration >= Self::KERB_VIBRATION_THRESHOLD;
        if is_airborne || kerb_hit {
            self.hold_until_s = self.hold_until_s.max(now_s + Self::AIRBORNE_KERB_HOLD_S);
        }
        (now_s < self.hold_until_s, is_airborne)
    }
}

/// Evaluate uphill upshift delay and downhill engine-braking hold.
/// Returns `(uphill_rpm_bonus, downhill_grade_hold)`.
pub fn evaluate_grade(frame: &TelemetryFrame) -> (f32, bool) {
    let pitch = frame.pitch_rad;
    let uphill_bonus = if pitch > UPHILL_PITCH_START_RAD {
        ((pitch - UPHILL_PITCH_START_RAD) * 1.2).min(0.10)
    } else {
        0.0
    };
    let downhill_hold = pitch < DOWNHILL_PITCH_START_RAD && frame.gas < 0.05 && frame.speed_kmh > 25.0;
    (uphill_bonus, downhill_hold)
}

/// Tracks brake application rate (`dBrake/dt`) to anticipate threshold/panic braking (GR-DAT style).
pub struct BrakeRateTracker {
    prev_brake: f32,
    raw_d_brake_dt: f32,
    panic_until_s: f64,
    initialized: bool,
}

impl Default for BrakeRateTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl BrakeRateTracker {
    pub fn new() -> Self {
        Self {
            prev_brake: 0.0,
            raw_d_brake_dt: 0.0,
            panic_until_s: -10.0,
            initialized: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Returns `(raw_d_brake_dt, panic_brake_active)`.
    pub fn update(&mut self, frame: &TelemetryFrame, dt_s: f64, now_s: f64) -> (f32, bool) {
        if !self.initialized {
            self.prev_brake = frame.brake;
            self.raw_d_brake_dt = 0.0;
            self.initialized = true;
            return (0.0, false);
        }
        let dt = dt_s.clamp(0.0005, 0.25) as f32;
        self.raw_d_brake_dt = (frame.brake - self.prev_brake) / dt;
        self.prev_brake = frame.brake;

        if self.raw_d_brake_dt >= 3.2 && frame.brake >= 0.35 && frame.speed_kmh > 35.0 {
            self.panic_until_s = self.panic_until_s.max(now_s + 0.35);
        }
        if frame.brake < 0.15 {
            self.panic_until_s = -10.0;
        }
        (
            self.raw_d_brake_dt,
            now_s < self.panic_until_s && frame.brake >= 0.20,
        )
    }
}

/// Blocks downshifts briefly when any wheel locks under braking to prevent rear-axle spin.
pub struct WheelLockGuard {
    hold_until_s: f64,
}

impl Default for WheelLockGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl WheelLockGuard {
    pub fn new() -> Self {
        Self { hold_until_s: -10.0 }
    }

    pub fn reset(&mut self) {
        self.hold_until_s = -10.0;
    }

    pub fn update(&mut self, frame: &TelemetryFrame, now_s: f64) -> bool {
        let locked = frame.speed_kmh > 20.0
            && (frame.wheel_locked
                || (frame.brake >= 0.40 && frame.max_slip_ratio >= 0.32 && frame.speed_kmh > 25.0));
        if locked {
            self.hold_until_s = self.hold_until_s.max(now_s + 0.18);
        }
        now_s < self.hold_until_s && frame.speed_kmh > 15.0
    }
}

/// Prevents top-gear lug-and-hunt on undulating highways or aero-drag-limited straights (ZF 8HP style).
pub struct TopGearDragGuard {
    last_top_upshift_s: f64,
    suppress_until_s: f64,
    stall_s: f64,
    calm_s: f64,
    prev_speed_kmh: f32,
    accel_kmh_s: f32,
    initialized: bool,
}

impl Default for TopGearDragGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl TopGearDragGuard {
    pub fn new() -> Self {
        Self {
            last_top_upshift_s: -100.0,
            suppress_until_s: -100.0,
            stall_s: 0.0,
            calm_s: 0.0,
            prev_speed_kmh: 0.0,
            accel_kmh_s: 0.0,
            initialized: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn notify_shift(
        &mut self,
        dir: ShiftDirection,
        target_gear: u8,
        max_gears: u8,
        brake: f32,
        now_s: f64,
    ) {
        if max_gears < 6 {
            return;
        }
        if dir == ShiftDirection::Up && target_gear == max_gears {
            self.last_top_upshift_s = now_s;
        } else if dir == ShiftDirection::Down
            && target_gear == max_gears - 1
            && brake < 0.15
            && (now_s - self.last_top_upshift_s) <= 7.0
        {
            self.suppress_until_s = self.suppress_until_s.max(now_s + 8.0);
            self.calm_s = 0.0;
        }
    }

    /// Returns `(top_gear_suppressed, request_drag_downshift)`.
    pub fn update(
        &mut self,
        frame: &TelemetryFrame,
        dt_s: f64,
        now_s: f64,
        max_gears: u8,
        rpm_frac: f32,
        slip_hold: bool,
    ) -> (bool, bool) {
        let dt = dt_s.clamp(0.0005, 0.25) as f32;
        if !self.initialized {
            self.prev_speed_kmh = frame.speed_kmh;
            self.accel_kmh_s = 0.0;
            self.initialized = true;
        } else {
            let raw_accel = ((frame.speed_kmh - self.prev_speed_kmh) / dt).clamp(-60.0, 60.0);
            self.prev_speed_kmh = frame.speed_kmh;
            let alpha = (dt / (0.25 + dt)).clamp(0.0, 1.0);
            self.accel_kmh_s += (raw_accel - self.accel_kmh_s) * alpha;
        }

        if now_s < self.suppress_until_s {
            if frame.gas < 0.30 && frame.brake < 0.10 {
                self.calm_s += dt_s.clamp(0.0, 0.25);
                if self.calm_s >= 2.0 {
                    self.suppress_until_s = -100.0;
                    self.calm_s = 0.0;
                }
            } else {
                self.calm_s = 0.0;
            }
        } else {
            self.calm_s = 0.0;
        }

        if max_gears >= 6
            && frame.gear.forward_num() == Some(max_gears)
            && frame.gas >= 0.85
            && frame.speed_kmh > 100.0
            && frame.brake < 0.05
            && !slip_hold
            && rpm_frac < 0.80
            && self.accel_kmh_s <= 0.30
        {
            self.stall_s += dt_s.clamp(0.0, 0.25);
            if self.stall_s >= 1.5 {
                self.suppress_until_s = self.suppress_until_s.max(now_s + 8.0);
                self.stall_s = 0.0;
                self.calm_s = 0.0;
                return (true, true);
            }
        } else {
            self.stall_s = 0.0;
        }

        (now_s < self.suppress_until_s, false)
    }
}
