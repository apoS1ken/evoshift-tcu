//! Smart TCU state machine with ZF ASIS aggression tracking, per-gear shift shaping,
//! overdrive lockout, 0% gas engine-braking protection, asymmetric direction-reversal lock,
//! closed-loop shift confirmation, and dynamic KZM manual override.

pub mod aggression;
pub mod car_learner;
pub mod gear_learner;
pub mod gear_map;
pub mod guards;
pub mod modes;
pub mod power_learner;
pub mod safety;

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, CarProfile, DriveMode, ManualOverridePolicy};
use crate::input::{ShiftCommand, ShiftDirection};
use crate::telemetry::{Gear, TelemetryFrame};

use aggression::AggressionTracker;
use car_learner::{CarLearner, CarLearnerState};
use gear_learner::GearRatioLearner;
use gear_map::adjust_thresholds_for_gear;
use guards::{
    evaluate_grade, is_ratio_wheelspin, is_slip_hold, is_turbo_lag_zone, is_turbo_loaded,
    ActiveFlags, AirborneKerbGuard, BrakeRateTracker, CoastAndBrakeHoldGuard, CornerHoldGuard,
    DecelTracker, KickdownLevel, RpmRateTracker, ThrottleTracker, TopGearDragGuard,
    WheelLockGuard,
};
use modes::{resolve_effective_mode, ModeParams, TransmissionStyleParams};
use power_learner::PowerCurveLearner;
use safety::{evaluate_safety, SafetyHoldReason};

const LATE_SHIFT_GRACE_S: f64 = 0.60;
const OVERRIDE_STOP_RETURN_S: f64 = 1.50;
const OVERRIDE_STEADY_RETURN_S: f64 = 3.00;
const OVERRIDE_OFF_BRIEF_HOLD_S: f64 = 1.50;
const EMERGENCY_REDLINE_BYPASS: f32 = 0.985;
const OVERRIDE_REDLINE_GUARD: f32 = 0.975;
const OVERRIDE_STALL_GUARD: f32 = 0.13;
const MAX_LOG_ENTRIES: usize = 30;
const FAILED_UPSHIFT_LIMIT: u8 = 2;
const COAST_UPSHIFT_SPACING_S: f64 = 1.45;
const ZERO_GAS_EPS: f32 = 0.03;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TcuState {
    Disconnected,
    Disabled,
    ManualMode,
    SafetyHold(SafetyHoldReason),
    Active,
    Shifting {
        direction: ShiftDirection,
        target_gear: Gear,
        sent_at_s: f64,
        return_to_override_s: Option<f64>,
    },
    ManualOverride {
        remaining_s: f64,
    },
}

impl TcuState {
    pub fn label(&self) -> &'static str {
        match self {
            TcuState::Disconnected => "WAITING",
            TcuState::Disabled => "OFF (MANUAL)",
            TcuState::ManualMode => "MANUAL",
            TcuState::SafetyHold(r) => r.short_label(),
            TcuState::Active => "ACTIVE",
            TcuState::Shifting { .. } => "SHIFTING",
            TcuState::ManualOverride { .. } => "OVERRIDE M",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShiftLogEntry {
    pub timestamp_s: f64,
    pub from_gear: Gear,
    pub to_label: String,
    pub mode: DriveMode,
    pub reason: String,
    pub is_block: bool,
}

#[derive(Debug, Clone)]
pub struct TcuStepOutput {
    pub command: Option<ShiftCommand>,
    pub state: TcuState,
    pub effective_mode: DriveMode,
    pub active_flags: ActiveFlags,
    pub smooth_gas: f32,
    pub raw_d_gas_dt: f32,
    pub aggression: f32,
    pub rpm_frac: f32,
    pub upshift_threshold: f32,
    pub downshift_threshold: f32,
    pub effective_max_rpm: f32,
    pub override_remaining_s: f32,
    pub override_total_s: f32,
    pub override_paused: bool,
    pub effective_max_gears: u8,
    pub adaptation_confidence: f32,
    pub profile_dirty: bool,
}

pub struct TcuEngine {
    state: TcuState,
    throttle: ThrottleTracker,
    decel: DecelTracker,
    rpm_rate: RpmRateTracker,
    aggression: AggressionTracker,
    corner_guard: CornerHoldGuard,
    coast_guard: CoastAndBrakeHoldGuard,
    bump_guard: AirborneKerbGuard,
    brake_rate: BrakeRateTracker,
    wheel_lock_guard: WheelLockGuard,
    top_gear_drag_guard: TopGearDragGuard,
    car_learner: CarLearnerState,
    ratio_disagree_counts: [u16; 12],
    last_known_gear: Option<Gear>,
    last_forward_gear: Option<u8>,
    last_commanded_shift: Option<(Gear, f64)>,
    neutral_entered_s: Option<f64>,
    was_in_safety_or_disabled: bool,
    last_shift_completed_s: f64,
    last_shift_dir: Option<ShiftDirection>,
    last_override_paused: bool,
    override_total_s: f32,
    override_stopped_s: f64,
    override_steady_s: f64,
    pending_decision: Option<(ShiftDirection, f64)>,
    normal_ds_dwell_s: f64,
    failed_upshift_streak: u8,
    inferred_max_gear: Option<u8>,
    last_car_model: String,
    last_adaptation_confidence: f32,
    active_flags: ActiveFlags,
    log: VecDeque<ShiftLogEntry>,
    sim_time_s: f64,
    last_over_rev_log_s: f64,
}

impl Default for TcuEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TcuEngine {
    pub fn new() -> Self {
        Self {
            state: TcuState::Disconnected,
            throttle: ThrottleTracker::new(),
            decel: DecelTracker::new(),
            rpm_rate: RpmRateTracker::new(),
            aggression: AggressionTracker::new(),
            corner_guard: CornerHoldGuard::new(),
            coast_guard: CoastAndBrakeHoldGuard::new(),
            bump_guard: AirborneKerbGuard::new(),
            brake_rate: BrakeRateTracker::new(),
            wheel_lock_guard: WheelLockGuard::new(),
            top_gear_drag_guard: TopGearDragGuard::new(),
            car_learner: CarLearnerState::new(),
            ratio_disagree_counts: [0; 12],
            last_known_gear: None,
            last_forward_gear: None,
            last_commanded_shift: None,
            neutral_entered_s: None,
            was_in_safety_or_disabled: true,
            last_shift_completed_s: -10.0,
            last_shift_dir: None,
            last_override_paused: false,
            override_total_s: 0.0,
            override_stopped_s: 0.0,
            override_steady_s: 0.0,
            pending_decision: None,
            normal_ds_dwell_s: 0.0,
            failed_upshift_streak: 0,
            inferred_max_gear: None,
            last_car_model: String::new(),
            last_adaptation_confidence: 0.0,
            active_flags: ActiveFlags::default(),
            log: VecDeque::with_capacity(MAX_LOG_ENTRIES),
            sim_time_s: 0.0,
            last_over_rev_log_s: -10.0,
        }
    }

    pub fn state(&self) -> TcuState {
        self.state
    }

    pub fn active_flags(&self) -> ActiveFlags {
        self.active_flags
    }

    pub fn aggression(&self) -> f32 {
        self.aggression.value()
    }

    pub fn log(&self) -> &VecDeque<ShiftLogEntry> {
        &self.log
    }

    pub fn reset_for_disconnect(&mut self) {
        self.state = TcuState::Disconnected;
        self.throttle.reset();
        self.decel.reset();
        self.rpm_rate.reset();
        self.aggression.reset();
        self.corner_guard.reset();
        self.coast_guard.reset();
        self.bump_guard.reset();
        self.brake_rate.reset();
        self.wheel_lock_guard.reset();
        self.top_gear_drag_guard.reset();
        self.car_learner.reset();
        self.ratio_disagree_counts = [0; 12];
        self.last_known_gear = None;
        self.last_forward_gear = None;
        self.last_commanded_shift = None;
        self.neutral_entered_s = None;
        self.was_in_safety_or_disabled = true;
        self.last_shift_dir = None;
        self.last_override_paused = false;
        self.override_total_s = 0.0;
        self.override_stopped_s = 0.0;
        self.override_steady_s = 0.0;
        self.pending_decision = None;
        self.normal_ds_dwell_s = 0.0;
        self.failed_upshift_streak = 0;
        self.inferred_max_gear = None;
        self.active_flags = ActiveFlags::default();
    }

    pub fn exit_manual_override(&mut self, mode: DriveMode) -> bool {
        match &mut self.state {
            TcuState::ManualOverride { .. } => {
                self.state = TcuState::Active;
                self.last_override_paused = false;
                self.override_total_s = 0.0;
                self.override_stopped_s = 0.0;
                self.override_steady_s = 0.0;
                self.push_log(
                    self.last_known_gear.unwrap_or(Gear::Neutral),
                    mode.label().to_string(),
                    mode,
                    "Manual override exited -> Auto".to_string(),
                    false,
                );
                true
            }
            TcuState::Shifting {
                return_to_override_s: Some(_),
                ..
            } => {
                if let TcuState::Shifting {
                    return_to_override_s,
                    ..
                } = &mut self.state
                {
                    *return_to_override_s = None;
                }
                self.override_total_s = 0.0;
                self.override_stopped_s = 0.0;
                self.override_steady_s = 0.0;
                true
            }
            _ => false,
        }
    }

    pub fn push_log(
        &mut self,
        from_gear: Gear,
        to_label: String,
        mode: DriveMode,
        reason: String,
        is_block: bool,
    ) {
        if self.log.len() >= MAX_LOG_ENTRIES {
            self.log.pop_front();
        }
        self.log.push_back(ShiftLogEntry {
            timestamp_s: self.sim_time_s,
            from_gear,
            to_label,
            mode,
            reason,
            is_block,
        });
    }

    /// Execute one control step of the TCU state machine.
    pub fn step(
        &mut self,
        frame: &TelemetryFrame,
        dt_s: f64,
        config: &AppConfig,
        profile: &mut CarProfile,
    ) -> TcuStepOutput {
        let dt = dt_s.clamp(0.0, 0.25);
        self.sim_time_s += dt;

        // Reset car-specific transient state when switching cars.
        if !frame.car_model.is_empty() && frame.car_model != self.last_car_model {
            self.last_car_model = frame.car_model.clone();
            self.inferred_max_gear = profile.max_gears;
            self.failed_upshift_streak = 0;
            self.pending_decision = None;
            self.normal_ds_dwell_s = 0.0;
            self.decel.reset();
            self.rpm_rate.reset();
            self.aggression.reset();
            self.corner_guard.reset();
            self.coast_guard.reset();
            self.bump_guard.reset();
            self.brake_rate.reset();
            self.wheel_lock_guard.reset();
            self.top_gear_drag_guard.reset();
            self.car_learner.reset();
            self.ratio_disagree_counts = [0; 12];
            self.last_shift_dir = None;
            self.last_override_paused = false;
            self.override_total_s = 0.0;
            self.override_stopped_s = 0.0;
            self.override_steady_s = 0.0;
            self.last_known_gear = Some(frame.gear);
            self.last_forward_gear = frame.gear.forward_num();
            self.last_commanded_shift = None;
            self.neutral_entered_s = None;
            self.was_in_safety_or_disabled = true;
        }

        let effective_mode = resolve_effective_mode(
            config.drive_mode,
            config.auto_sync_fallback,
            &frame.performance_mode_name,
        );
        let mode_params = ModeParams::for_mode(effective_mode);
        let style_params =
            TransmissionStyleParams::for_style_and_mode(profile.transmission_style, effective_mode);

        self.throttle
            .update(frame, dt, config.input_style, mode_params.throttle_tau_mult);
        let (raw_d_brake_dt, panic_brake) = self.brake_rate.update(frame, dt, self.sim_time_s);
        let decel_g = self.decel.update(frame, dt);
        self.rpm_rate.update(frame, dt);
        let smooth_gas = self.throttle.smooth_gas();
        let aggression_val = self.aggression.update_for_mode(
            frame,
            dt,
            self.sim_time_s,
            smooth_gas,
            self.throttle.raw_d_gas_dt(),
            raw_d_brake_dt,
            mode_params.aggression_range,
            effective_mode,
            self.coast_guard.is_fast_off_active(self.sim_time_s),
        );

        let effective_max_rpm = frame.effective_max_rpm(profile.redline_rpm);
        let rpm_frac = (frame.rpms as f32 / effective_max_rpm).clamp(0.0, 1.2);

        let effective_max_gears = if frame.max_gears > 0 {
            frame.max_gears
        } else {
            self.inferred_max_gear
                .or(profile.max_gears)
                .unwrap_or(0)
        };

        let adaptation = if config.adaptive_learning_enabled {
            CarLearner::compute_adaptation(profile, effective_mode, effective_max_rpm)
        } else {
            car_learner::CarAdaptation {
                upshift_lead_s: car_learner::default_lead_s(effective_mode),
                ..car_learner::CarAdaptation::default()
            }
        };
        self.last_adaptation_confidence = adaptation.confidence;
        let up_gas = smooth_gas.max(frame.gas);
        let (mut up_base, _) = mode_params.evaluate_thresholds_with_aggression(
            up_gas,
            aggression_val,
            profile.rpm_offset_pct,
            style_params.hysteresis_mult,
        );
        let (_, mut down_base) = mode_params.evaluate_thresholds_with_aggression(
            smooth_gas,
            aggression_val,
            profile.rpm_offset_pct,
            style_params.hysteresis_mult,
        );
        let part_throttle_weight = (1.0 - smooth_gas).clamp(0.0, 1.0);
        up_base += adaptation.part_throttle_up_delta * part_throttle_weight;
        down_base += adaptation.part_throttle_down_delta * part_throttle_weight;
        down_base = down_base.max(adaptation.anti_lug_rpm_frac);
        if let Some(spool_floor) = adaptation.spool_downshift_floor {
            down_base = down_base.max(spool_floor);
        }
        let (uphill_bonus, grade_hold) = evaluate_grade(frame);

        let (mut up_thresh, down_thresh, mut overdrive_blocked) = if let Some(g) = frame.gear.forward_num()
        {
            let adj = adjust_thresholds_for_gear(
                up_base,
                down_base,
                g,
                effective_max_gears,
                effective_mode,
                smooth_gas,
                aggression_val,
                frame.speed_kmh,
                rpm_frac,
                effective_max_rpm,
                adaptation.anti_lug_rpm_frac,
                profile,
                style_params.hysteresis_mult,
            );
            (
                (adj.up + uphill_bonus).min(0.985),
                adj.down,
                adj.overdrive_blocked,
            )
        } else {
            ((up_base + uphill_bonus).min(0.985), down_base, false)
        };

        // Per-car bounded WOT optimization (wheel-force crossover with BHP curve fallback).
        if config.adaptive_learning_enabled
            && matches!(effective_mode, DriveMode::Sport | DriveMode::Track)
            && smooth_gas >= 0.92
        {
            if let Some(g) = frame.gear.forward_num() {
                if let Some(opt_up) = CarLearner::optimal_wot_upshift_frac(profile, g, up_thresh) {
                    up_thresh = opt_up;
                }
            }
        }

        let mut flags = ActiveFlags {
            grade_hold,
            overdrive_hold: overdrive_blocked,
            ..Default::default()
        };

        // Update disabled state.
        if !config.enabled {
            self.state = TcuState::Disabled;
            self.was_in_safety_or_disabled = true;
            self.last_override_paused = false;
            self.pending_decision = None;
            self.last_known_gear = Some(frame.gear);
            self.last_forward_gear = frame.gear.forward_num();
            self.neutral_entered_s = None;
            self.active_flags = flags;
            return self.make_output(
                None,
                effective_mode,
                flags,
                aggression_val,
                rpm_frac,
                up_thresh,
                down_thresh,
                effective_max_rpm,
                effective_max_gears,
                false,
            );
        }

        // First-class MANUAL mode: zero automatic shifts ever, passive background car learning.
        if effective_mode == DriveMode::Manual {
            self.state = TcuState::ManualMode;
            self.was_in_safety_or_disabled = true;
            self.last_override_paused = false;
            self.pending_decision = None;
            self.last_known_gear = Some(frame.gear);
            self.last_forward_gear = frame.gear.forward_num();
            self.neutral_entered_s = None;
            let mut passive_dirty = false;
            if frame.is_engine_running && evaluate_safety(frame).is_none() {
                let time_since_shift = self.sim_time_s - self.last_shift_completed_s;
                let (_, is_airborne) = self.bump_guard.update(frame, self.sim_time_s);
                passive_dirty |= GearRatioLearner::observe_checked(
                    frame,
                    time_since_shift,
                    profile,
                    &mut self.ratio_disagree_counts,
                );
                if config.adaptive_learning_enabled {
                    passive_dirty |= PowerCurveLearner::observe(
                        frame,
                        time_since_shift,
                        effective_max_rpm,
                        profile,
                    );
                    passive_dirty |= self.car_learner.observe_tick(
                        frame,
                        dt,
                        time_since_shift,
                        effective_max_rpm,
                        decel_g,
                        is_airborne,
                        profile,
                    );
                }
            }
            self.active_flags = flags;
            return self.make_output(
                None,
                effective_mode,
                flags,
                aggression_val,
                rpm_frac,
                up_thresh,
                down_thresh,
                effective_max_rpm,
                effective_max_gears,
                passive_dirty,
            );
        }

        // Hard safety interlocks.
        if let Some(reason) = evaluate_safety(frame) {
            self.state = TcuState::SafetyHold(reason);
            self.was_in_safety_or_disabled = true;
            self.last_override_paused = false;
            self.pending_decision = None;
            self.last_known_gear = Some(frame.gear);
            self.last_forward_gear = frame.gear.forward_num();
            self.neutral_entered_s = None;
            self.active_flags = flags;
            return self.make_output(
                None,
                effective_mode,
                flags,
                aggression_val,
                rpm_frac,
                up_thresh,
                down_thresh,
                effective_max_rpm,
                effective_max_gears,
                false,
            );
        }

        // If we just came back from disabled/manual/safety hold, reset transition cleanly without false override.
        if matches!(
            self.state,
            TcuState::Disconnected
                | TcuState::Disabled
                | TcuState::ManualMode
                | TcuState::SafetyHold(_)
        ) {
            self.state = TcuState::Active;
            self.last_known_gear = Some(frame.gear);
            self.last_forward_gear = frame.gear.forward_num();
            self.neutral_entered_s = None;
            self.last_override_paused = false;
            self.was_in_safety_or_disabled = false;
        }

        // Update bump guard before learner so airborne spikes are excluded from grip/brake envelopes.
        let (bump_hold, is_airborne) = self.bump_guard.update(frame, self.sim_time_s);

        // Update live gear ratio, WOT power-curve, and self-calibrating car adaptation.
        let time_since_shift = self.sim_time_s - self.last_shift_completed_s;
        let ratio_dirty = GearRatioLearner::observe_checked(
            frame,
            time_since_shift,
            profile,
            &mut self.ratio_disagree_counts,
        );
        let (power_dirty, car_dirty) = if config.adaptive_learning_enabled {
            (
                PowerCurveLearner::observe(frame, time_since_shift, effective_max_rpm, profile),
                self.car_learner.observe_tick(
                    frame,
                    dt,
                    time_since_shift,
                    effective_max_rpm,
                    decel_g,
                    is_airborne,
                    profile,
                ),
            )
        } else {
            (false, false)
        };
        let mut profile_dirty = ratio_dirty || power_dirty || car_dirty;

        // Update cornering (scaled by learned peak lateral G + steering unwind), coast/post-brake, slip & wheel-lock guards.
        let corner_hold = self.corner_guard.update_with_unwind(
            frame,
            dt,
            mode_params.corner_lat_g * adaptation.corner_lat_g_scale,
            mode_params.corner_steer,
            profile.corner_sensitivity,
            self.throttle.raw_d_gas_dt(),
        );
        let fast_off_hold_s =
            if matches!(effective_mode, DriveMode::Sport | DriveMode::Track)
                && is_turbo_loaded(frame, profile)
            {
                mode_params.fast_off_hold_s * 1.20
            } else {
                mode_params.fast_off_hold_s
            };
        let coast_hold = self.coast_guard.update(
            frame,
            self.sim_time_s,
            mode_params.post_brake_hold_s,
            fast_off_hold_s,
        );
        let (base_slip_hold, launch_hold) = is_slip_hold(frame);
        let slip_hold = base_slip_hold || is_ratio_wheelspin(frame, profile);
        let lock_hold = self.wheel_lock_guard.update(frame, self.sim_time_s);
        let (top_gear_suppressed, drag_downshift_req) = self.top_gear_drag_guard.update(
            frame,
            dt,
            self.sim_time_s,
            effective_max_gears,
            rpm_frac,
            slip_hold,
        );
        if top_gear_suppressed
            && effective_max_gears >= 6
            && frame.gear.forward_num() == Some(effective_max_gears - 1)
        {
            overdrive_blocked = true;
            flags.overdrive_hold = true;
        }
        flags.corner_hold = corner_hold;
        flags.coast_hold = coast_hold;
        flags.slip_hold = slip_hold;
        flags.lock_hold = lock_hold;
        flags.launch_hold = launch_hold;
        flags.bump_hold = bump_hold;

        // Closed-loop shift confirmation when currently Shifting.
        if let TcuState::Shifting {
            direction,
            target_gear,
            sent_at_s,
            return_to_override_s,
        } = self.state
        {
            if frame.gear == target_gear {
                let shift_ms = ((self.sim_time_s - sent_at_s) * 1000.0) as f32;
                if config.adaptive_learning_enabled
                    && CarLearner::observe_shift_duration(shift_ms, profile)
                {
                    profile_dirty = true;
                }
                self.state = match return_to_override_s {
                    Some(rem) => TcuState::ManualOverride { remaining_s: rem },
                    None => {
                        self.override_total_s = 0.0;
                        TcuState::Active
                    }
                };
                self.last_shift_completed_s = self.sim_time_s;
                self.last_shift_dir = Some(direction);
                self.last_commanded_shift = None;
                self.last_known_gear = Some(frame.gear);
                self.last_forward_gear = frame.gear.forward_num();
                self.neutral_entered_s = None;
                if direction == ShiftDirection::Up {
                    self.failed_upshift_streak = 0;
                }
            } else if self.sim_time_s - sent_at_s >= adaptation.confirm_timeout_s {
                if direction == ShiftDirection::Up {
                    if let Some(g) = frame.gear.forward_num() {
                        self.failed_upshift_streak = self.failed_upshift_streak.saturating_add(1);
                        if frame.max_gears == 0 && self.failed_upshift_streak >= FAILED_UPSHIFT_LIMIT
                        {
                            self.inferred_max_gear = Some(g);
                            profile.max_gears = Some(g);
                        }
                    }
                }
                self.last_commanded_shift = Some((target_gear, self.sim_time_s));
                self.state = match return_to_override_s {
                    Some(rem) => TcuState::ManualOverride { remaining_s: rem },
                    None => {
                        self.override_total_s = 0.0;
                        TcuState::Active
                    }
                };
                self.last_shift_completed_s = self.sim_time_s;
                self.last_shift_dir = Some(direction);
                self.last_known_gear = Some(frame.gear);
                // Preserve last_forward_gear across intermediate Neutral so late shifts aren't misread.
                if let Some(g) = frame.gear.forward_num() {
                    self.last_forward_gear = Some(g);
                }
                self.neutral_entered_s = None;
            } else {
                self.active_flags = flags;
                return self.make_output(
                    None,
                    effective_mode,
                    flags,
                    aggression_val,
                    rpm_frac,
                    up_thresh,
                    down_thresh,
                    effective_max_rpm,
                    effective_max_gears,
                    profile_dirty,
                );
            }
        }

        // Detect player manual override while accounting for AC EVO's intermediate Neutral
        // (every gear change in AC EVO passes through Neutral for ~70-200 ms).
        if !self.was_in_safety_or_disabled {
            match frame.gear {
                Gear::Neutral => {
                    if self.last_forward_gear.is_some() {
                        let entered = *self.neutral_entered_s.get_or_insert(self.sim_time_s);
                        if self.sim_time_s - entered >= 0.40 && frame.speed_kmh > 10.0 {
                            if let Some(old_g) = self.last_forward_gear.take() {
                                let (rem, total, log_msg) = match config.override_policy {
                                    ManualOverridePolicy::SmartTemporary => {
                                        let r = config.override_duration_s.clamp(1.0, 20.0);
                                        (r as f64, r, format!("Manual override ({r:.1}s)"))
                                    }
                                    ManualOverridePolicy::HoldUntilReturn => {
                                        (f64::INFINITY, 0.0, "Manual override (Hold)".to_string())
                                    }
                                    ManualOverridePolicy::Off => (
                                        OVERRIDE_OFF_BRIEF_HOLD_S,
                                        OVERRIDE_OFF_BRIEF_HOLD_S as f32,
                                        format!("Manual shift hold ({OVERRIDE_OFF_BRIEF_HOLD_S:.1}s)"),
                                    ),
                                };
                                self.state = TcuState::ManualOverride { remaining_s: rem };
                                self.override_total_s = total;
                                self.override_stopped_s = 0.0;
                                self.override_steady_s = 0.0;
                                self.pending_decision = None;
                                self.push_log(
                                    Gear::Forward(old_g),
                                    "N".to_string(),
                                    effective_mode,
                                    log_msg,
                                    false,
                                );
                            }
                        }
                    }
                }
                Gear::Forward(new_g) => {
                    self.neutral_entered_s = None;
                    let matches_late_tcu = self.last_commanded_shift.is_some_and(|(tg, ts)| {
                        tg == Gear::Forward(new_g) && (self.sim_time_s - ts) <= LATE_SHIFT_GRACE_S
                    });
                    if matches_late_tcu {
                        self.last_commanded_shift = None;
                    } else if let Some(old_g) = self.last_forward_gear {
                        if new_g != old_g {
                            let (rem, total, log_msg) = match config.override_policy {
                                ManualOverridePolicy::SmartTemporary => {
                                    let r = config.override_duration_s.clamp(1.0, 20.0);
                                    (r as f64, r, format!("Manual override ({r:.1}s)"))
                                }
                                ManualOverridePolicy::HoldUntilReturn => {
                                    (f64::INFINITY, 0.0, "Manual override (Hold)".to_string())
                                }
                                ManualOverridePolicy::Off => (
                                    OVERRIDE_OFF_BRIEF_HOLD_S,
                                    OVERRIDE_OFF_BRIEF_HOLD_S as f32,
                                    format!("Manual shift hold ({OVERRIDE_OFF_BRIEF_HOLD_S:.1}s)"),
                                ),
                            };
                            self.state = TcuState::ManualOverride { remaining_s: rem };
                            self.override_total_s = total;
                            self.override_stopped_s = 0.0;
                            self.override_steady_s = 0.0;
                            self.pending_decision = None;
                            self.push_log(
                                Gear::Forward(old_g),
                                new_g.to_string(),
                                effective_mode,
                                log_msg,
                                false,
                            );
                        }
                    }
                    self.last_forward_gear = Some(new_g);
                }
                Gear::Reverse => {
                    self.neutral_entered_s = None;
                    self.last_forward_gear = None;
                }
            }
        }
        self.last_known_gear = Some(frame.gear);

        // Smart Manual Override countdown:
        // - Full stop (< 5 km/h for 1.5s in 1st/N) auto-returns under every policy.
        // - SmartTemporary pauses only in corners, braking, or slip (never freezes on WOT!).
        // - SmartTemporary also auto-returns after 3.0s of steady calm cruising.
        if let TcuState::ManualOverride { remaining_s } = &mut self.state {
            let at_stop = frame.speed_kmh < 5.0
                && matches!(frame.gear, Gear::Forward(1) | Gear::Neutral);
            if at_stop {
                self.override_stopped_s += dt;
            } else {
                self.override_stopped_s = 0.0;
            }

            let mut return_reason: Option<&'static str> = None;
            if self.override_stopped_s >= OVERRIDE_STOP_RETURN_S {
                return_reason = Some("Manual override ended (full stop)");
            } else {
                match config.override_policy {
                    ManualOverridePolicy::HoldUntilReturn => {
                        self.last_override_paused = true;
                        self.override_steady_s = 0.0;
                    }
                    ManualOverridePolicy::SmartTemporary | ManualOverridePolicy::Off => {
                        let paused = corner_hold || frame.brake >= 0.25 || slip_hold;
                        self.last_override_paused = paused;

                        if config.override_policy == ManualOverridePolicy::SmartTemporary {
                            let steady = frame.speed_kmh > 30.0
                                && frame.gas < 0.45
                                && frame.brake < 0.05
                                && frame.lat_g.abs() < 0.25
                                && !corner_hold
                                && !slip_hold;
                            if steady {
                                self.override_steady_s += dt;
                            } else {
                                self.override_steady_s = 0.0;
                            }
                            if self.override_steady_s >= OVERRIDE_STEADY_RETURN_S {
                                return_reason = Some("Manual override ended (steady cruise)");
                            }
                        } else {
                            self.override_steady_s = 0.0;
                        }

                        if return_reason.is_none() && !paused {
                            *remaining_s -= dt;
                            if *remaining_s <= 0.0 {
                                return_reason = Some("Manual override ended -> Auto");
                            }
                        }
                    }
                }
            }

            if let Some(reason) = return_reason {
                self.state = TcuState::Active;
                self.last_override_paused = false;
                self.override_total_s = 0.0;
                self.override_stopped_s = 0.0;
                self.override_steady_s = 0.0;
                self.push_log(
                    frame.gear,
                    effective_mode.label().to_string(),
                    effective_mode,
                    reason.to_string(),
                    false,
                );
            }
        } else {
            self.last_override_paused = false;
            self.override_stopped_s = 0.0;
            self.override_steady_s = 0.0;
        }

        // Compute asymmetric cooldowns scaled by TransmissionStyle (rapid consecutive downshifts).
        let up_cooldown_s =
            ((mode_params.base_cooldown_ms as f32 * style_params.cooldown_mult) as f64) / 1000.0;
        let down_cooldown_s =
            ((mode_params.downshift_cooldown_ms as f32 * style_params.cooldown_mult) as f64)
                / 1000.0;
        let elapsed_since_shift_s = self.sim_time_s - self.last_shift_completed_s;
        let cooldown_ready = elapsed_since_shift_s >= up_cooldown_s;

        // Neutral -> 1st launch assist.
        if frame.gear == Gear::Neutral {
            if config.neutral_launch_assist
                && cooldown_ready
                && self.throttle.is_neutral_launch_ready()
            {
                self.throttle.reset_neutral_launch();
                let cmd = ShiftCommand {
                    direction: ShiftDirection::Up,
                    reason: "Launch Assist (N -> 1)".to_string(),
                };
                self.begin_shift(
                    frame.gear,
                    Gear::Forward(1),
                    ShiftDirection::Up,
                    effective_mode,
                    &cmd.reason,
                    None,
                );
                self.active_flags = flags;
                return self.make_output(
                    Some(cmd),
                    effective_mode,
                    flags,
                    aggression_val,
                    rpm_frac,
                    up_thresh,
                    down_thresh,
                    effective_max_rpm,
                    effective_max_gears,
                    profile_dirty,
                );
            }
            self.active_flags = flags;
            return self.make_output(
                None,
                effective_mode,
                flags,
                aggression_val,
                rpm_frac,
                up_thresh,
                down_thresh,
                effective_max_rpm,
                effective_max_gears,
                profile_dirty,
            );
        }

        let current_gear = match frame.gear.forward_num() {
            Some(g) => g,
            None => {
                self.active_flags = flags;
                return self.make_output(
                    None,
                    effective_mode,
                    flags,
                    aggression_val,
                    rpm_frac,
                    up_thresh,
                    down_thresh,
                    effective_max_rpm,
                    effective_max_gears,
                    profile_dirty,
                );
            }
        };

        let at_top_gear = effective_max_gears > 0 && current_gear >= effective_max_gears;
        flags.top_gear_limit = at_top_gear;

        // Handle Manual Override mode: only emergency redline / anti-stall guards fire,
        // and protective shifts return cleanly to Manual Override instead of dropping to Auto.
        if let TcuState::ManualOverride { remaining_s } = self.state {
            if cooldown_ready {
                if config.override_redline_guard
                    && !at_top_gear
                    && (rpm_frac >= OVERRIDE_REDLINE_GUARD || frame.is_rpm_limiter_on)
                    && !slip_hold
                    && !is_airborne
                {
                    let target = Gear::Forward(current_gear + 1);
                    let reason = format!("Override Redline Guard ({:.0}%)", rpm_frac * 100.0);
                    let cmd = ShiftCommand {
                        direction: ShiftDirection::Up,
                        reason: reason.clone(),
                    };
                    let ret_override = match config.override_policy {
                        ManualOverridePolicy::Off => None,
                        ManualOverridePolicy::HoldUntilReturn => Some(f64::INFINITY),
                        ManualOverridePolicy::SmartTemporary => Some(remaining_s.clamp(1.0, 3.0)),
                    };
                    self.begin_shift(
                        frame.gear,
                        target,
                        ShiftDirection::Up,
                        effective_mode,
                        &reason,
                        ret_override,
                    );
                    self.active_flags = flags;
                    return self.make_output(
                        Some(cmd),
                        effective_mode,
                        flags,
                        aggression_val,
                        rpm_frac,
                        up_thresh,
                        down_thresh,
                        effective_max_rpm,
                        effective_max_gears,
                        profile_dirty,
                    );
                }
                if config.override_stall_guard && current_gear > 1 && rpm_frac < OVERRIDE_STALL_GUARD
                {
                    let predicted = GearRatioLearner::predict_downshift_rpm(
                        profile,
                        current_gear,
                        frame.speed_kmh,
                        frame.rpms as f32,
                    );
                    let over_rev_limit =
                        (mode_params.over_rev_ceiling + style_params.over_rev_delta)
                            .clamp(0.84, 0.97);
                    if predicted <= effective_max_rpm * over_rev_limit {
                        let target = Gear::Forward(current_gear - 1);
                        let reason = format!("Override Anti-Stall ({:.0}%)", rpm_frac * 100.0);
                        let cmd = ShiftCommand {
                            direction: ShiftDirection::Down,
                            reason: reason.clone(),
                        };
                        let ret_override = match config.override_policy {
                            ManualOverridePolicy::Off => None,
                            ManualOverridePolicy::HoldUntilReturn => Some(f64::INFINITY),
                            ManualOverridePolicy::SmartTemporary => {
                                Some(remaining_s.clamp(1.0, 3.0))
                            }
                        };
                        self.begin_shift(
                            frame.gear,
                            target,
                            ShiftDirection::Down,
                            effective_mode,
                            &reason,
                            ret_override,
                        );
                        self.active_flags = flags;
                        return self.make_output(
                            Some(cmd),
                            effective_mode,
                            flags,
                            aggression_val,
                            rpm_frac,
                            up_thresh,
                            down_thresh,
                            effective_max_rpm,
                            effective_max_gears,
                            profile_dirty,
                        );
                    }
                }
            }
            self.active_flags = flags;
            return self.make_output(
                None,
                effective_mode,
                flags,
                aggression_val,
                rpm_frac,
                up_thresh,
                down_thresh,
                effective_max_rpm,
                effective_max_gears,
                profile_dirty,
            );
        }

        // Standard Active TCU decision logic.
        let over_rev_ceiling =
            (mode_params.over_rev_ceiling + style_params.over_rev_delta).clamp(0.84, 0.975);

        let mut desired: Option<(ShiftDirection, String, bool)> = None; // (dir, reason, bypass_delay)

        // 1. Check Upshift conditions (with adaptive dRPM/dt lead from learned shift latency).
        let lead_s = adaptation.upshift_lead_s;
        let pred_up_rpm_frac = self.rpm_rate.predictive_rpm_frac(
            frame,
            effective_max_rpm,
            rpm_frac,
            lead_s,
            slip_hold,
        );
        let zero_gas_block = frame.gas < ZERO_GAS_EPS
            && (!mode_params.allow_zero_gas_upshift || aggression_val >= 0.35);
        if !at_top_gear && (pred_up_rpm_frac >= up_thresh || frame.is_rpm_limiter_on) {
            let emergency_redline = rpm_frac >= EMERGENCY_REDLINE_BYPASS || frame.is_rpm_limiter_on;
            let braking_hold = frame.brake >= 0.15;
            let coast_spacing_hold = frame.gas < ZERO_GAS_EPS
                && mode_params.allow_zero_gas_upshift
                && (self.sim_time_s - self.last_shift_completed_s) < COAST_UPSHIFT_SPACING_S;

            flags.zero_gas_hold = zero_gas_block && !emergency_redline;

            // Never bypass wheelspin/launch/airborne hold even at redline.
            let throttle_rising_fast =
                self.throttle.raw_d_gas_dt() >= 1.2 || frame.gas > smooth_gas + 0.15;
            let hard_hold = slip_hold || launch_hold || is_airborne;
            let soft_hold = corner_hold
                || grade_hold
                || braking_hold
                || coast_hold
                || zero_gas_block
                || overdrive_blocked
                || coast_spacing_hold
                || bump_hold
                || throttle_rising_fast;
            let hold_upshift = hard_hold || (!emergency_redline && soft_hold);
            if !hold_upshift {
                let reason = if emergency_redline {
                    format!("Redline Guard ({:.0}%)", rpm_frac * 100.0)
                } else if uphill_bonus > 0.005 {
                    format!("Upshift Uphill ({:.0}%)", rpm_frac * 100.0)
                } else {
                    format!(
                        "Upshift ({:.0}%, gas {:.0}%, agg {:.0}%)",
                        rpm_frac * 100.0,
                        smooth_gas * 100.0,
                        aggression_val * 100.0
                    )
                };
                desired = Some((ShiftDirection::Up, reason, emergency_redline));
            }
        }

        // 2. Check Downshift conditions (only if not upshifting and gear > 1).
        let mut issued_soft_kickdown = false;
        let mut issued_full_kickdown = false;
        if desired.is_none() && current_gear > 1 {
            let kd_level = self
                .throttle
                .kickdown_level(style_params.kickdown_confirm_ms);
            let kd_max_rpm = mode_params.kickdown_rpm_max_frac
                + if is_turbo_lag_zone(frame, profile, rpm_frac) {
                    0.05
                } else {
                    0.0
                };
            // #5 Mid-corner shift-lock guard: suppress normal/soft downshifts under high lateral G without braking.
            let mid_corner_downshift_hold =
                frame.lat_g.abs() >= 0.90 && frame.brake < 0.30 && rpm_frac >= 0.38;

            let target_ds_gear = current_gear.saturating_sub(1);
            let short_first_block =
                target_ds_gear == 1 && (frame.speed_kmh >= 42.0 || rpm_frac >= 0.45);
            let kickdown_allowed = match kd_level {
                KickdownLevel::Full => !is_airborne && rpm_frac < kd_max_rpm,
                KickdownLevel::Soft => {
                    effective_mode != DriveMode::Eco
                        && !mid_corner_downshift_hold
                        && !bump_hold
                        && !short_first_block
                        && rpm_frac < kd_max_rpm
                }
                KickdownLevel::None => false,
            };

            // #4 Decel-G + corner-only ABS/ESC downshift target (never nerf straight-line ABS braking!).
            let mut brake_target_rpm = mode_params.effective_brake_downshift_rpm(aggression_val);
            let mut hard_brake_bypass = false;
            if decel_g >= adaptation.hard_brake_decel_threshold {
                brake_target_rpm = (brake_target_rpm + 0.05).min(0.88);
                hard_brake_bypass = true;
            } else if decel_g < 0.35 && frame.speed_kmh > 25.0 {
                brake_target_rpm = (brake_target_rpm - 0.05).max(0.20);
            }
            if panic_brake && !is_airborne && !lock_hold {
                brake_target_rpm = (brake_target_rpm + 0.04).min(0.88);
                hard_brake_bypass = true;
            }
            let stability_active =
                frame.esc_active || (frame.abs_in_action && frame.lat_g.abs() >= 0.45);
            let downshift_over_rev_ceiling = if stability_active {
                brake_target_rpm = (brake_target_rpm - 0.03).max(0.18);
                (over_rev_ceiling - 0.03).max(0.80)
            } else {
                over_rev_ceiling
            };

            let recent_upshift_lock = self.last_shift_dir == Some(ShiftDirection::Up)
                && elapsed_since_shift_s < mode_params.reversal_lock_s
                && frame.brake < 0.55;
            let brake_ds = !is_airborne
                && !lock_hold
                && frame.brake >= mode_params.brake_downshift_threshold
                && rpm_frac < brake_target_rpm;
            let normal_ds_cond = !mid_corner_downshift_hold
                && !bump_hold
                && !lock_hold
                && !recent_upshift_lock
                && !short_first_block
                && rpm_frac < down_thresh;
            let drag_ds = drag_downshift_req
                && !is_airborne
                && !lock_hold
                && !mid_corner_downshift_hold
                && !bump_hold
                && effective_mode != DriveMode::Eco;

            // Dwell filter for normal non-brake, non-kickdown downshifts to reject brief RPM jitter.
            let required_normal_ds_dwell_s = match effective_mode {
                DriveMode::Eco => 0.18,
                DriveMode::Comfort | DriveMode::AutoSync | DriveMode::Manual => 0.14,
                DriveMode::Sport => 0.09,
                DriveMode::Track => 0.06,
            };
            let normal_ds = if normal_ds_cond && !kickdown_allowed && !brake_ds && !drag_ds {
                self.normal_ds_dwell_s += dt;
                self.normal_ds_dwell_s >= required_normal_ds_dwell_s
            } else {
                self.normal_ds_dwell_s = 0.0;
                false
            };

            if kickdown_allowed || brake_ds || normal_ds || drag_ds {
                let predicted = GearRatioLearner::predict_downshift_rpm(
                    profile,
                    current_gear,
                    frame.speed_kmh,
                    frame.rpms as f32,
                );
                let wot_curve_top =
                    (mode_params.upshift_curve[4].1 + profile.rpm_offset_pct).clamp(0.70, 0.98);
                let wot_gear_up = adjust_thresholds_for_gear(
                    wot_curve_top,
                    0.20,
                    target_ds_gear,
                    effective_max_gears,
                    effective_mode,
                    1.0,
                    aggression_val,
                    frame.speed_kmh,
                    rpm_frac,
                    effective_max_rpm,
                    adaptation.anti_lug_rpm_frac,
                    profile,
                    style_params.hysteresis_mult,
                )
                .up;
                let target_wot_up =
                    if config.adaptive_learning_enabled && effective_mode != DriveMode::Eco {
                        CarLearner::optimal_wot_upshift_frac(profile, target_ds_gear, wot_gear_up)
                            .map(|opt| wot_gear_up.min(opt))
                            .unwrap_or(wot_gear_up)
                    } else {
                        wot_gear_up
                    };
                let speed_gain_kmh = frame.lon_g.max(0.0) * 9.81 * 3.6 * 0.18;
                let target_ratio_est = if frame.speed_kmh > 1.0 {
                    predicted / frame.speed_kmh
                } else {
                    0.0
                };
                let accel_rpm_gain =
                    (speed_gain_kmh * target_ratio_est).clamp(0.0, effective_max_rpm * 0.05);
                let predicted_with_accel = predicted + accel_rpm_gain;

                let full_kd_ceiling = if stability_active { 0.925 } else { 0.958 };
                let check_ceiling = if kickdown_allowed && kd_level == KickdownLevel::Full {
                    downshift_over_rev_ceiling.max(full_kd_ceiling)
                } else {
                    downshift_over_rev_ceiling
                };

                if predicted > effective_max_rpm * check_ceiling {
                    // Only raise the over-rev alarm for brake/normal downshift requests.
                    // A declined kickdown during hard WOT acceleration should stay silent.
                    if brake_ds || normal_ds {
                        flags.over_rev_block = true;
                        if self.sim_time_s - self.last_over_rev_log_s > 1.0 {
                            self.last_over_rev_log_s = self.sim_time_s;
                            self.push_log(
                                frame.gear,
                                format!("BLK {}", current_gear - 1),
                                effective_mode,
                                format!(
                                    "Over-rev blocked (pred {:.0} / max {:.0})",
                                    predicted,
                                    effective_max_rpm * check_ceiling
                                ),
                                true,
                            );
                        }
                    }
                } else if kickdown_allowed {
                    let kickdown_landing_cap = if kd_level == KickdownLevel::Soft {
                        let mode_cap = match effective_mode {
                            DriveMode::Track => 0.82_f32,
                            DriveMode::Sport => 0.80_f32,
                            _ => 0.74_f32,
                        };
                        let headroom_cap = (target_wot_up - 0.16).max(0.55);
                        let gear_cap = match target_ds_gear {
                            1 => 0.68_f32,
                            2 => 0.74_f32,
                            _ => 1.0_f32,
                        };
                        mode_cap
                            .min(headroom_cap)
                            .min(gear_cap)
                            .min(downshift_over_rev_ceiling)
                    } else {
                        let (mode_cap, headroom) = match effective_mode {
                            DriveMode::Track => (0.91_f32, 0.07_f32),
                            DriveMode::Sport => (0.89_f32, 0.07_f32),
                            DriveMode::Comfort | DriveMode::AutoSync | DriveMode::Manual => {
                                (0.74_f32, 0.16_f32)
                            }
                            DriveMode::Eco => (0.70_f32, 0.14_f32),
                        };
                        let headroom_cap = (target_wot_up - headroom).max(0.58);
                        let gear_cap = match target_ds_gear {
                            1 => 0.72_f32,
                            2 => 0.84_f32,
                            _ => 1.0_f32,
                        };
                        mode_cap
                            .min(headroom_cap)
                            .min(gear_cap)
                            .min(check_ceiling)
                    };
                    if predicted_with_accel <= effective_max_rpm * kickdown_landing_cap {
                        flags.kickdown = true;
                        issued_soft_kickdown = kd_level == KickdownLevel::Soft;
                        issued_full_kickdown = kd_level == KickdownLevel::Full;
                        let label = if issued_soft_kickdown {
                            format!("Soft Kickdown ({:.0}%)", rpm_frac * 100.0)
                        } else {
                            format!("Kickdown ({:.0}%)", rpm_frac * 100.0)
                        };
                        desired = Some((ShiftDirection::Down, label, true));
                    }
                } else if brake_ds {
                    flags.brake_downshift = true;
                    desired = Some((
                        ShiftDirection::Down,
                        format!("Brake Downshift ({:.0}%)", rpm_frac * 100.0),
                        hard_brake_bypass,
                    ));
                } else if drag_ds {
                    let normal_ds_cap = (target_wot_up - 0.10).min(downshift_over_rev_ceiling);
                    let eff_pred = if frame.gas >= 0.25 || frame.lon_g > 0.05 {
                        predicted_with_accel
                    } else {
                        predicted
                    };
                    if eff_pred <= effective_max_rpm * normal_ds_cap {
                        desired = Some((
                            ShiftDirection::Down,
                            format!("Drag Downshift ({:.0}%)", rpm_frac * 100.0),
                            true,
                        ));
                    }
                } else {
                    let normal_ds_cap = (target_wot_up - 0.10).min(downshift_over_rev_ceiling);
                    let eff_pred = if frame.gas >= 0.25 || frame.lon_g > 0.05 {
                        predicted_with_accel
                    } else {
                        predicted
                    };
                    if eff_pred <= effective_max_rpm * normal_ds_cap {
                        desired = Some((
                            ShiftDirection::Down,
                            format!("Downshift ({:.0}%)", rpm_frac * 100.0),
                            false,
                        ));
                    }
                }
            }
        } else {
            self.normal_ds_dwell_s = 0.0;
        }

        // Apply asymmetric cooldown, direction-reversal lock, and transmission-style decision delay.
        let mut issued_command: Option<ShiftCommand> = None;
        let is_rapid_downshift = matches!(desired, Some((ShiftDirection::Down, _, _)))
            && self.last_shift_dir == Some(ShiftDirection::Down);
        let active_cooldown_ready = if is_rapid_downshift {
            let eff_down_cd = if issued_full_kickdown {
                (down_cooldown_s * 0.70).max(0.070)
            } else {
                down_cooldown_s
            };
            elapsed_since_shift_s >= eff_down_cd
        } else {
            cooldown_ready
        };
        if active_cooldown_ready {
            if let Some((dir, reason, bypass_delay)) = desired {
                let is_reversal = self.last_shift_dir.is_some_and(|prev| prev != dir);
                let is_emergency_redline =
                    dir == ShiftDirection::Up && (rpm_frac >= EMERGENCY_REDLINE_BYPASS || frame.is_rpm_limiter_on);
                let is_wot_post_kickdown_upshift = dir == ShiftDirection::Up
                    && frame.gas >= 0.90
                    && smooth_gas >= 0.85
                    && rpm_frac >= up_thresh
                    && elapsed_since_shift_s >= 0.35;
                let reversal_bypass = is_emergency_redline
                    || is_wot_post_kickdown_upshift
                    || (dir == ShiftDirection::Down && frame.brake >= 0.55);
                let reversal_locked = is_reversal
                    && !reversal_bypass
                    && (self.sim_time_s - self.last_shift_completed_s) < mode_params.reversal_lock_s;

                if reversal_locked {
                    self.pending_decision = None;
                } else {
                    let required_delay_s = if bypass_delay {
                        0.0
                    } else {
                        (style_params.decision_delay_ms as f64) / 1000.0
                    };
                    let ready = if required_delay_s <= 0.0001 {
                        true
                    } else {
                        match self.pending_decision {
                            Some((pdir, since_s)) if pdir == dir => {
                                (self.sim_time_s - since_s) >= required_delay_s
                            }
                            _ => {
                                self.pending_decision = Some((dir, self.sim_time_s));
                                false
                            }
                        }
                    };

                    if ready {
                        self.pending_decision = None;
                        let target = match dir {
                            ShiftDirection::Up => Gear::Forward(current_gear + 1),
                            ShiftDirection::Down => Gear::Forward(current_gear - 1),
                        };
                        self.begin_shift(frame.gear, target, dir, effective_mode, &reason, None);
                        if let Some(tg) = target.forward_num() {
                            self.top_gear_drag_guard.notify_shift(
                                dir,
                                tg,
                                effective_max_gears,
                                frame.brake,
                                self.sim_time_s,
                            );
                        }
                        if dir == ShiftDirection::Down {
                            if issued_soft_kickdown {
                                self.throttle.clear_soft_kickdown();
                            }
                            self.coast_guard
                                .notify_downshift(self.sim_time_s, mode_params.post_brake_hold_s);
                        }
                        issued_command = Some(ShiftCommand {
                            direction: dir,
                            reason,
                        });
                    }
                }
            } else {
                self.pending_decision = None;
            }
        } else {
            self.pending_decision = None;
        }

        self.active_flags = flags;
        self.make_output(
            issued_command,
            effective_mode,
            flags,
            aggression_val,
            rpm_frac,
            up_thresh,
            down_thresh,
            effective_max_rpm,
            effective_max_gears,
            profile_dirty,
        )
    }

    fn begin_shift(
        &mut self,
        from_gear: Gear,
        target_gear: Gear,
        direction: ShiftDirection,
        mode: DriveMode,
        reason: &str,
        return_to_override_s: Option<f64>,
    ) {
        self.state = TcuState::Shifting {
            direction,
            target_gear,
            sent_at_s: self.sim_time_s,
            return_to_override_s,
        };
        if direction == ShiftDirection::Up {
            self.throttle.clear_kickdown();
        }
        self.normal_ds_dwell_s = 0.0;
        self.push_log(
            from_gear,
            target_gear.to_display_str(),
            mode,
            reason.to_string(),
            false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn make_output(
        &self,
        command: Option<ShiftCommand>,
        effective_mode: DriveMode,
        active_flags: ActiveFlags,
        aggression: f32,
        rpm_frac: f32,
        upshift_threshold: f32,
        downshift_threshold: f32,
        effective_max_rpm: f32,
        effective_max_gears: u8,
        profile_dirty: bool,
    ) -> TcuStepOutput {
        let override_remaining_s = match self.state {
            TcuState::ManualOverride { remaining_s } if remaining_s.is_finite() => {
                remaining_s.max(0.0) as f32
            }
            TcuState::Shifting {
                return_to_override_s: Some(rem),
                ..
            } if rem.is_finite() => rem.max(0.0) as f32,
            _ => 0.0,
        };
        TcuStepOutput {
            command,
            state: self.state,
            effective_mode,
            active_flags,
            smooth_gas: self.throttle.smooth_gas(),
            raw_d_gas_dt: self.throttle.raw_d_gas_dt(),
            aggression,
            rpm_frac,
            upshift_threshold,
            downshift_threshold,
            effective_max_rpm,
            override_remaining_s,
            override_total_s: if matches!(
                self.state,
                TcuState::ManualOverride { .. }
                    | TcuState::Shifting {
                        return_to_override_s: Some(_),
                        ..
                    }
            ) {
                self.override_total_s
            } else {
                0.0
            },
            override_paused: self.last_override_paused,
            effective_max_gears,
            adaptation_confidence: self.last_adaptation_confidence,
            profile_dirty,
        }
    }
}
