//! Self-calibrating per-car adaptive learner using live AC EVO telemetry.
//!
//! Learns engine idle RPM, WOT torque & turbo boost curves (2.5% RPM buckets),
//! turbo spool onset, closed-loop shift latency, and cornering/braking grip envelopes.
//! Uses sustained-signal time gates (`0.25 s`), `dt`-based slow asymmetric grip decay,
//! plateau-onset peak torque detection, and breadth-gated 200 Hz confidence scoring
//! so calibration completes only after genuinely representative mixed driving.

use crate::config::{CarProfile, DriveMode};
use crate::tcu::power_learner::PowerCurveLearner;
use crate::telemetry::TelemetryFrame;

const SETTLE_AFTER_SHIFT_S: f64 = 0.35;
const SUSTAINED_GATE_S: f64 = 0.25;
const GRIP_EMA_TAU_S: f32 = 0.18;
const MAX_LEARN_SLIP: f32 = 0.15;
const MIN_ENGAGED_CLUTCH: f32 = 0.90;
const MIN_TORQUE_NM: f32 = 40.0;
const MIN_TORQUE_SAMPLES_PEAK: u32 = 60;
const MIN_TORQUE_SAMPLES_OPT: u32 = 100;
const MIN_UPPER_BUCKETS: usize = 3;
const MIN_BUCKET_SAMPLES: u32 = 5;
const BREADTH_BUCKET_SAMPLES: u32 = 15;
const IDLE_MIN_SAMPLES: u32 = 150;
const RATIO_MIN_SAMPLES_PER_GEAR: u32 = 80;
const SHIFT_MIN_SAMPLES: u32 = 8;
const LAT_G_MIN_SAMPLES: u32 = 400;
const BRAKE_G_MIN_SAMPLES: u32 = 150;

#[derive(Debug, Clone, Copy)]
pub struct CarAdaptation {
    pub confidence: f32,
    pub anti_lug_rpm_frac: f32,
    pub part_throttle_up_delta: f32,
    pub part_throttle_down_delta: f32,
    pub spool_downshift_floor: Option<f32>,
    pub corner_lat_g_scale: f32,
    pub hard_brake_decel_threshold: f32,
    pub upshift_lead_s: f32,
    pub confirm_timeout_s: f64,
}

impl Default for CarAdaptation {
    fn default() -> Self {
        Self {
            confidence: 0.0,
            anti_lug_rpm_frac: 0.16,
            part_throttle_up_delta: 0.0,
            part_throttle_down_delta: 0.0,
            spool_downshift_floor: None,
            corner_lat_g_scale: 1.0,
            hard_brake_decel_threshold: 0.85,
            upshift_lead_s: 0.0,
            confirm_timeout_s: 0.55,
        }
    }
}

/// Transient per-session signal conditioning state for high-quality 200 Hz adaptation.
#[derive(Debug, Clone, Default)]
pub struct CarLearnerState {
    wot_steady_s: f64,
    filtered_lat_g: f32,
    lat_steady_s: f64,
    filtered_brake_g: f32,
    brake_steady_s: f64,
}

impl CarLearnerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Condition live telemetry with sustained time gates and `dt`-based filtering,
    /// then update `profile`. Returns `true` if `profile` was modified.
    #[allow(clippy::too_many_arguments)]
    pub fn observe_tick(
        &mut self,
        frame: &TelemetryFrame,
        dt_s: f64,
        time_since_shift_s: f64,
        effective_max_rpm: f32,
        decel_g: f32,
        is_airborne: bool,
        profile: &mut CarProfile,
    ) -> bool {
        let dt = dt_s.clamp(0.0, 0.25);
        let dt_f = dt as f32;
        let alpha_ema = (dt_f / (GRIP_EMA_TAU_S + dt_f)).clamp(0.0, 1.0);

        // 1. Sustained WOT gate (avoids turbo spool-in transient on initial stomp).
        let wot_clean = frame.gear.forward_num().is_some_and(|g| g >= 2)
            && time_since_shift_s >= SETTLE_AFTER_SHIFT_S
            && frame.gas >= 0.90
            && frame.clutch >= MIN_ENGAGED_CLUTCH
            && frame.max_slip_ratio <= MAX_LEARN_SLIP
            && !frame.is_rpm_limiter_on;
        if wot_clean {
            self.wot_steady_s += dt;
        } else {
            self.wot_steady_s = 0.0;
        }

        // 2. Sustained lateral grip low-pass gate (blocks kerb/bump spikes).
        let abs_lat = frame.lat_g.abs();
        if !is_airborne && frame.speed_kmh > 45.0 && abs_lat.is_finite() && (0.35..=3.20).contains(&abs_lat) {
            if self.lat_steady_s <= 0.0 {
                self.filtered_lat_g = abs_lat;
            } else {
                self.filtered_lat_g += (abs_lat - self.filtered_lat_g) * alpha_ema;
            }
            self.lat_steady_s += dt;
        } else {
            self.lat_steady_s = 0.0;
            self.filtered_lat_g = 0.0;
        }

        // 3. Sustained hard-braking decel low-pass gate.
        if !is_airborne
            && frame.brake >= 0.70
            && frame.speed_kmh > 45.0
            && decel_g.is_finite()
            && (0.45..=3.00).contains(&decel_g)
        {
            if self.brake_steady_s <= 0.0 {
                self.filtered_brake_g = decel_g;
            } else {
                self.filtered_brake_g += (decel_g - self.filtered_brake_g) * alpha_ema;
            }
            self.brake_steady_s += dt;
        } else {
            self.brake_steady_s = 0.0;
            self.filtered_brake_g = 0.0;
        }

        observe_core(
            frame,
            dt_f,
            time_since_shift_s,
            effective_max_rpm,
            self.filtered_lat_g,
            self.lat_steady_s >= SUSTAINED_GATE_S,
            self.filtered_brake_g,
            self.brake_steady_s >= SUSTAINED_GATE_S,
            self.wot_steady_s >= SUSTAINED_GATE_S,
            is_airborne,
            profile,
        )
    }
}

pub struct CarLearner;

impl CarLearner {
    /// Observe a clean telemetry frame directly (without sustained startup gates).
    /// Prefer `CarLearnerState::observe_tick` for live 200 Hz telemetry.
    /// Returns `true` if `profile` was modified.
    pub fn observe(
        frame: &TelemetryFrame,
        time_since_shift_s: f64,
        effective_max_rpm: f32,
        decel_g: f32,
        is_airborne: bool,
        profile: &mut CarProfile,
    ) -> bool {
        let abs_lat = frame.lat_g.abs();
        let allow_lat = !is_airborne
            && frame.speed_kmh > 45.0
            && abs_lat.is_finite()
            && (0.35..=3.20).contains(&abs_lat);
        let allow_brake = !is_airborne
            && frame.brake >= 0.70
            && frame.speed_kmh > 45.0
            && decel_g.is_finite()
            && (0.45..=3.00).contains(&decel_g);

        observe_core(
            frame,
            0.02,
            time_since_shift_s,
            effective_max_rpm,
            abs_lat,
            allow_lat,
            decel_g,
            allow_brake,
            true,
            is_airborne,
            profile,
        )
    }

    /// Observe confirmed closed-loop shift latency (ms).
    /// Returns `true` if `profile` was updated.
    pub fn observe_shift_duration(duration_ms: f32, profile: &mut CarProfile) -> bool {
        if !duration_ms.is_finite() || !(25.0..=500.0).contains(&duration_ms) {
            return false;
        }
        let next = match profile.learned_shift_ms_ema {
            Some(cur) => cur + (duration_ms - cur) * 0.20,
            None => duration_ms,
        }
        .clamp(30.0, 450.0);
        profile.learned_shift_ms_ema = Some(next);
        profile.shift_ms_samples = profile.shift_ms_samples.saturating_add(1);
        true
    }

    /// Remove upper torque-curve buckets (`37..=39`) poisoned by rev-limiter fuel-cut plunges.
    /// Returns `true` if any corrupted bucket was removed.
    pub fn sanitize_profile_curves(profile: &mut CarProfile) -> bool {
        let mut removed = false;
        let mut last_valid_torque: Option<f32> = profile.torque_curve_nm.get(&36).copied();
        for b in 37..=39u8 {
            if let Some(&t) = profile.torque_curve_nm.get(&b) {
                if let Some(prev_t) = last_valid_torque {
                    if t < prev_t * 0.60 {
                        profile.torque_curve_nm.remove(&b);
                        profile.torque_curve_samples.remove(&b);
                        removed = true;
                        continue;
                    }
                }
                last_valid_torque = Some(t);
            }
        }
        removed
    }

    /// Compute confidence-gated mode-specific adaptation offsets from `profile`.
    pub fn compute_adaptation(
        profile: &CarProfile,
        mode: DriveMode,
        effective_max_rpm: f32,
    ) -> CarAdaptation {
        let anti_lug_rpm_frac = if profile.idle_samples >= IDLE_MIN_SAMPLES {
            if let Some(idle) = profile.learned_idle_rpm {
                ((idle / effective_max_rpm.max(1000.0)) + 0.055).clamp(0.15, 0.24)
            } else {
                0.16
            }
        } else {
            0.16
        };
        let idle_conf = (profile.idle_samples as f32 / 200.0).clamp(0.0, 1.0);

        let well_learned_gears = profile
            .learned_ratios
            .keys()
            .filter(|g| {
                profile.ratio_samples.get(g).copied().unwrap_or(0) >= RATIO_MIN_SAMPLES_PER_GEAR
            })
            .count();
        let target_gears = profile.max_gears.unwrap_or(6).clamp(4, 6) as f32;
        let ratio_conf = (well_learned_gears as f32 / target_gears).clamp(0.0, 1.0);

        // Breadth-gated torque confidence: requires populated buckets across BOTH mid and upper RPM.
        let mid_buckets = (12..=29u8)
            .filter(|b| {
                profile.torque_curve_samples.get(b).copied().unwrap_or(0) >= BREADTH_BUCKET_SAMPLES
            })
            .count();
        let upper_buckets = (30..=39u8)
            .filter(|b| {
                profile.torque_curve_samples.get(b).copied().unwrap_or(0) >= BREADTH_BUCKET_SAMPLES
            })
            .count();
        let total_populated = mid_buckets + upper_buckets;
        let torque_conf = if total_populated >= 4 && upper_buckets >= 2 {
            let spread = ((total_populated as f32 - 3.0) / 5.0).clamp(0.0, 1.0);
            let mid_bonus = (mid_buckets as f32 / 2.0).clamp(0.0, 1.0);
            (0.70 * spread + 0.30 * mid_bonus).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // Fail-safe minimal core: keep static part-throttle maps untouched (zero drift).
        let part_throttle_up_delta = 0.0;
        let part_throttle_down_delta = 0.0;

        let spool_downshift_floor = if profile.max_boost_seen_bar >= 0.30 {
            profile.learned_spool_rpm_frac.and_then(|s| match mode {
                DriveMode::Track => Some((s + 0.02).clamp(0.42, 0.65)),
                DriveMode::Sport => Some((s - 0.03).clamp(0.32, 0.56)),
                DriveMode::Comfort | DriveMode::AutoSync => Some((s * 0.80).clamp(0.20, 0.38)),
                DriveMode::Eco | DriveMode::Manual => None,
            })
        } else {
            None
        };

        let raw_corner_scale = if profile.lat_g_samples >= LAT_G_MIN_SAMPLES {
            if let Some(peak) = profile.learned_peak_lat_g {
                let c = ((profile.lat_g_samples as f32 - LAT_G_MIN_SAMPLES as f32) / 600.0)
                    .clamp(0.0, 1.0);
                let target = (peak / 1.15).clamp(1.00, 1.45);
                1.0 + (target - 1.0) * c
            } else {
                1.0
            }
        } else {
            1.0
        };
        let corner_lat_g_scale = match mode {
            DriveMode::Comfort | DriveMode::AutoSync => 1.0 + (raw_corner_scale - 1.0) * 0.65,
            _ => raw_corner_scale,
        }
        .clamp(1.00, 1.45);

        let hard_brake_decel_threshold = if profile.brake_g_samples >= BRAKE_G_MIN_SAMPLES {
            if let Some(peak) = profile.learned_peak_brake_g {
                let c = ((profile.brake_g_samples as f32 - BRAKE_G_MIN_SAMPLES as f32) / 250.0)
                    .clamp(0.0, 1.0);
                let scale = (peak / 1.15).clamp(1.00, 1.60);
                (0.85 * (1.0 + (scale - 1.0) * c)).clamp(0.85, 1.35)
            } else {
                0.85
            }
        } else {
            0.85
        };

        let (upshift_lead_s, confirm_timeout_s) = if profile.shift_ms_samples >= SHIFT_MIN_SAMPLES {
            if let Some(ms) = profile.learned_shift_ms_ema {
                let lead = match mode {
                    DriveMode::Track => (ms / 1000.0 * 0.72).clamp(0.055, 0.16),
                    DriveMode::Sport => (ms / 1000.0 * 0.65).clamp(0.055, 0.15),
                    DriveMode::Comfort | DriveMode::AutoSync => {
                        (ms / 1000.0 * 0.42).clamp(0.055, 0.095)
                    }
                    DriveMode::Eco | DriveMode::Manual => 0.0,
                };
                let timeout = ((ms * 2.5) / 1000.0).clamp(0.45, 0.85) as f64;
                (lead, timeout)
            } else {
                (default_lead_s(mode), 0.55)
            }
        } else {
            (default_lead_s(mode), 0.55)
        };
        let shift_conf = (profile.shift_ms_samples as f32 / 12.0).clamp(0.0, 1.0);

        let grip_conf = 0.65 * (profile.lat_g_samples as f32 / 800.0).clamp(0.0, 1.0)
            + 0.35 * (profile.brake_g_samples as f32 / 300.0).clamp(0.0, 1.0);

        let confidence = (ratio_conf * 0.25
            + torque_conf * 0.30
            + idle_conf * 0.10
            + shift_conf * 0.15
            + grip_conf * 0.20)
            .clamp(0.0, 1.0);

        CarAdaptation {
            confidence,
            anti_lug_rpm_frac,
            part_throttle_up_delta,
            part_throttle_down_delta,
            spool_downshift_floor,
            corner_lat_g_scale,
            hard_brake_decel_threshold,
            upshift_lead_s,
            confirm_timeout_s,
        }
    }

    /// Compute the optimal WOT upshift RPM fraction for `current_gear` using the wheel-force
    /// crossover (`T(cur) * r_cur == T(next) * r_next`). Falls back to `PowerCurveLearner`
    /// when torque curve data is insufficient.
    pub fn optimal_wot_upshift_frac(
        profile: &CarProfile,
        current_gear: u8,
        mode_wot_target: f32,
    ) -> Option<f32> {
        let total_samples: u32 = profile.torque_curve_samples.values().sum();
        let upper_populated = profile
            .torque_curve_samples
            .iter()
            .filter(|(&b, &c)| b >= 30 && c >= MIN_BUCKET_SAMPLES)
            .count();

        if total_samples < MIN_TORQUE_SAMPLES_OPT || upper_populated < MIN_UPPER_BUCKETS {
            return PowerCurveLearner::optimal_wot_upshift_frac(
                profile,
                current_gear,
                mode_wot_target,
            );
        }

        let (&peak_b, peak_p) = profile
            .torque_curve_nm
            .iter()
            .filter(|(b, _)| {
                profile
                    .torque_curve_samples
                    .get(b)
                    .copied()
                    .unwrap_or(0)
                    >= MIN_BUCKET_SAMPLES
            })
            .map(|(b, &t)| (b, t * ((*b as f32 + 0.5) / 40.0)))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;

        if peak_p <= 1.0 {
            return PowerCurveLearner::optimal_wot_upshift_frac(
                profile,
                current_gear,
                mode_wot_target,
            );
        }

        let drop_ratio = match (
            profile.learned_ratios.get(&current_gear),
            profile.learned_ratios.get(&(current_gear + 1)),
        ) {
            (Some(&r_cur), Some(&r_next)) if r_cur > 1.0 && r_next > 1.0 => {
                (r_next / r_cur).clamp(0.55, 0.92)
            }
            _ => 0.76,
        };

        let start_b = peak_b.max(30);
        let mut raw_opt: Option<f32> = None;

        for b in start_b..=39u8 {
            if profile
                .torque_curve_samples
                .get(&b)
                .copied()
                .unwrap_or(0)
                < MIN_BUCKET_SAMPLES
            {
                continue;
            }
            let Some(&cur_torque) = profile.torque_curve_nm.get(&b) else {
                continue;
            };
            let cur_frac = (b as f32 + 0.5) / 40.0;
            let cur_p = cur_torque * cur_frac;
            let next_frac = (cur_frac * drop_ratio).clamp(0.30, 0.98);
            let next_torque = lookup_torque_interp(profile, next_frac).unwrap_or(cur_torque * 0.90);
            let next_force_rel = next_torque * drop_ratio;

            if next_force_rel >= cur_torque * 0.99 || cur_p <= peak_p * 0.93 {
                raw_opt = Some(cur_frac);
                break;
            }
        }

        let opt = raw_opt.unwrap_or(0.985);
        let lo = (mode_wot_target - 0.10).max(0.88);
        let hi = (mode_wot_target + 0.05).min(0.985);
        Some(opt.clamp(lo, hi))
    }
}

#[allow(clippy::too_many_arguments)]
fn observe_core(
    frame: &TelemetryFrame,
    dt_f: f32,
    time_since_shift_s: f64,
    effective_max_rpm: f32,
    lat_g_sample: f32,
    allow_lat: bool,
    brake_g_sample: f32,
    allow_brake: bool,
    allow_wot: bool,
    is_airborne: bool,
    profile: &mut CarProfile,
) -> bool {
    let mut updated = false;

    // 1. Idle RPM floor (stopped, off-throttle, engine running).
    if frame.speed_kmh < 1.5
        && frame.gas < 0.02
        && frame.is_engine_running
        && (350..=2500).contains(&frame.rpms)
    {
        let rpm_f = (frame.rpms as f32).clamp(500.0, 2200.0);
        let next = match profile.learned_idle_rpm {
            Some(cur) => cur + (rpm_f - cur) * 0.08,
            None => rpm_f,
        }
        .clamp(500.0, 2200.0);
        profile.learned_idle_rpm = Some(next);
        profile.idle_samples = profile.idle_samples.saturating_add(1);
        updated = true;
    }

    // 2. Lateral grip envelope (dt-based asymmetric EMA: 1.5 s rise, 180 s decay).
    if !is_airborne && allow_lat && lat_g_sample.is_finite() && (0.35..=3.20).contains(&lat_g_sample)
    {
        let alpha_up = (dt_f / (1.5 + dt_f)).clamp(0.0, 0.25);
        let alpha_down = (dt_f / (180.0 + dt_f)).clamp(0.0, 0.02);
        let next = match profile.learned_peak_lat_g {
            Some(cur) => {
                let alpha = if lat_g_sample > cur {
                    alpha_up
                } else {
                    alpha_down
                };
                cur + (lat_g_sample - cur) * alpha
            }
            None => lat_g_sample.max(0.95),
        }
        .clamp(0.85, 2.80);
        profile.learned_peak_lat_g = Some(next);
        profile.lat_g_samples = profile.lat_g_samples.saturating_add(1);
        updated = true;
    }

    // 3. Braking deceleration envelope (dt-based asymmetric EMA: 1.2 s rise, 180 s decay).
    if !is_airborne
        && allow_brake
        && brake_g_sample.is_finite()
        && (0.45..=3.00).contains(&brake_g_sample)
    {
        let alpha_up = (dt_f / (1.2 + dt_f)).clamp(0.0, 0.25);
        let alpha_down = (dt_f / (180.0 + dt_f)).clamp(0.0, 0.02);
        let next = match profile.learned_peak_brake_g {
            Some(cur) => {
                let alpha = if brake_g_sample > cur {
                    alpha_up
                } else {
                    alpha_down
                };
                cur + (brake_g_sample - cur) * alpha
            }
            None => brake_g_sample.max(0.90),
        }
        .clamp(0.80, 2.60);
        profile.learned_peak_brake_g = Some(next);
        profile.brake_g_samples = profile.brake_g_samples.saturating_add(1);
        updated = true;
    }

    // 4. WOT torque & boost curves (2.5% RPM buckets: 12..=39 -> 30%..100%).
    let forward_gear_ok = frame.gear.forward_num().is_some_and(|g| g >= 2);
    if allow_wot
        && forward_gear_ok
        && time_since_shift_s >= SETTLE_AFTER_SHIFT_S
        && frame.gas >= 0.90
        && frame.clutch >= MIN_ENGAGED_CLUTCH
        && frame.max_slip_ratio <= MAX_LEARN_SLIP
        && !frame.is_rpm_limiter_on
        && frame.current_torque_nm.is_finite()
        && frame.current_torque_nm >= MIN_TORQUE_NM
        && effective_max_rpm >= 1000.0
    {
        let rpm_frac = frame.rpms as f32 / effective_max_rpm;
        if (0.30..=0.965).contains(&rpm_frac) {
            let bucket = ((rpm_frac * 40.0).floor() as u8).clamp(12, 39);
            let torque = frame.current_torque_nm;

            // Reject rev-limiter fuel-cut plunges near redline relative to the previous bucket.
            let fuel_cut_plunge = bucket >= 36
                && profile
                    .torque_curve_samples
                    .get(&(bucket - 1))
                    .copied()
                    .unwrap_or(0)
                    >= 10
                && profile
                    .torque_curve_nm
                    .get(&(bucket - 1))
                    .is_some_and(|&prev_torque| torque < prev_torque * 0.60);

            let count = profile.torque_curve_samples.get(&bucket).copied().unwrap_or(0);

            let accept_torque = if fuel_cut_plunge {
                false
            } else if let Some(&existing) = profile.torque_curve_nm.get(&bucket) {
                if count >= 10 && (torque > existing * 2.0 || torque < existing * 0.25) {
                    false
                } else {
                    let alpha = if torque > existing { 0.22 } else { 0.05 };
                    profile
                        .torque_curve_nm
                        .insert(bucket, existing + (torque - existing) * alpha);
                    profile
                        .torque_curve_samples
                        .insert(bucket, count.saturating_add(1));
                    true
                }
            } else {
                profile.torque_curve_nm.insert(bucket, torque);
                profile.torque_curve_samples.insert(bucket, 1);
                true
            };

            if accept_torque {
                updated = true;
                if frame.turbo_boost_bar.is_finite()
                    && (0.0..6.0).contains(&frame.turbo_boost_bar)
                {
                    if frame.turbo_boost_bar > profile.max_boost_seen_bar {
                        profile.max_boost_seen_bar = frame.turbo_boost_bar;
                    }
                    let next_boost = match profile.boost_curve_bar.get(&bucket) {
                        Some(&cur) => cur + (frame.turbo_boost_bar - cur) * 0.15,
                        None => frame.turbo_boost_bar,
                    };
                    profile.boost_curve_bar.insert(bucket, next_boost);
                }

                // Torque plateau onset: pick the LOWEST bucket reaching >= 95% of max torque
                // so flat-torque turbos (e.g., Alpine A110 S) are not misclassified as high-rev NA.
                let total_torque_samples: u32 = profile.torque_curve_samples.values().sum();
                if total_torque_samples >= MIN_TORQUE_SAMPLES_PEAK {
                    if let Some(max_torque) = profile
                        .torque_curve_nm
                        .iter()
                        .filter(|(b, _)| {
                            profile
                                .torque_curve_samples
                                .get(b)
                                .copied()
                                .unwrap_or(0)
                                >= MIN_BUCKET_SAMPLES
                        })
                        .map(|(_, &t)| t)
                        .reduce(f32::max)
                    {
                        let plateau_thresh = max_torque * 0.95;
                        if let Some((&onset_b, _)) = profile
                            .torque_curve_nm
                            .iter()
                            .filter(|(b, &t)| {
                                t >= plateau_thresh
                                    && profile
                                        .torque_curve_samples
                                        .get(b)
                                        .copied()
                                        .unwrap_or(0)
                                        >= MIN_BUCKET_SAMPLES
                            })
                            .min_by_key(|(&b, _)| b)
                        {
                            profile.learned_peak_torque_rpm_frac =
                                Some((onset_b as f32 + 0.5) / 40.0);
                        }
                    }
                }

                if profile.max_boost_seen_bar >= 0.30 {
                    let spool_thresh = profile.max_boost_seen_bar * 0.35;
                    let spool_b = profile
                        .boost_curve_bar
                        .iter()
                        .filter(|(&b, &boost)| {
                            b >= 12
                                && boost >= spool_thresh
                                && profile
                                    .torque_curve_samples
                                    .get(&b)
                                    .copied()
                                    .unwrap_or(0)
                                    >= MIN_BUCKET_SAMPLES
                        })
                        .map(|(&b, _)| b)
                        .min();
                    if let Some(b) = spool_b {
                        profile.learned_spool_rpm_frac = Some((b as f32 + 0.5) / 40.0);
                    }
                }
            }
        }
    }

    updated
}

pub fn default_lead_s(mode: DriveMode) -> f32 {
    match mode {
        DriveMode::Track => 0.095,
        DriveMode::Sport => 0.080,
        DriveMode::Comfort | DriveMode::AutoSync => 0.050,
        DriveMode::Eco | DriveMode::Manual => 0.0,
    }
}

fn lookup_torque_interp(profile: &CarProfile, rpm_frac: f32) -> Option<f32> {
    let pos = (rpm_frac * 40.0 - 0.5).clamp(12.0, 39.0);
    let lo_b = pos.floor() as u8;
    let hi_b = pos.ceil() as u8;
    let t = pos - lo_b as f32;

    let lo_val = profile
        .torque_curve_nm
        .get(&lo_b)
        .filter(|_| {
            profile
                .torque_curve_samples
                .get(&lo_b)
                .copied()
                .unwrap_or(0)
                >= 2
        })
        .copied();
    let hi_val = profile
        .torque_curve_nm
        .get(&hi_b)
        .filter(|_| {
            profile
                .torque_curve_samples
                .get(&hi_b)
                .copied()
                .unwrap_or(0)
                >= 2
        })
        .copied();

    match (lo_val, hi_val) {
        (Some(a), Some(b)) => Some(a + (b - a) * t),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => {
            let target_b = pos.round() as i32;
            profile
                .torque_curve_nm
                .iter()
                .filter(|(b, _)| {
                    profile
                        .torque_curve_samples
                        .get(b)
                        .copied()
                        .unwrap_or(0)
                        >= 2
                })
                .min_by_key(|(&b, _)| (b as i32 - target_b).abs())
                .map(|(_, &torque)| torque)
        }
    }
}
