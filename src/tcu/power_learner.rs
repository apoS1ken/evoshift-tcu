//! Safe live WOT power-curve (BHP) & turbo boost learner with strict bounds.
//!
//! Only activates Sport/Track WOT upshift optimization once enough clean WOT samples
//! are gathered, and clamps any adjustment tightly inside `[0.86, 0.98]` and `±0.05`
//! around the active mode's target so it can never cause erratic or premature shifting.

use crate::config::CarProfile;
use crate::telemetry::TelemetryFrame;

const MIN_TOTAL_SAMPLES: u32 = 40;
const MIN_UPPER_BUCKETS: usize = 2;
const MIN_BUCKET_SAMPLES: u32 = 4;
const SETTLE_AFTER_SHIFT_S: f64 = 0.40;
const MAX_LEARN_SLIP: f32 = 0.15;
const MIN_ENGAGED_CLUTCH: f32 = 0.90;
const MIN_BHP: i32 = 30;
const SAFE_OPT_MIN: f32 = 0.86;
const SAFE_OPT_MAX: f32 = 0.98;
const MAX_MODE_DELTA: f32 = 0.05;

pub struct PowerCurveLearner;

impl PowerCurveLearner {
    /// Observe live BHP and turbo boost during clean WOT acceleration.
    /// Returns `true` if `profile` was updated.
    pub fn observe(
        frame: &TelemetryFrame,
        time_since_shift_s: f64,
        effective_max_rpm: f32,
        profile: &mut CarProfile,
    ) -> bool {
        let mut updated = false;

        if frame.turbo_boost_bar.is_finite()
            && frame.turbo_boost_bar > profile.max_boost_seen_bar
            && frame.turbo_boost_bar < 6.0
        {
            profile.max_boost_seen_bar = frame.turbo_boost_bar;
            updated = true;
        }

        let gear = match frame.gear.forward_num() {
            Some(g) if g >= 2 => g,
            _ => return updated,
        };
        let _ = gear;

        if time_since_shift_s < SETTLE_AFTER_SHIFT_S
            || frame.gas < 0.90
            || frame.clutch < MIN_ENGAGED_CLUTCH
            || frame.max_slip_ratio > MAX_LEARN_SLIP
            || frame.is_rpm_limiter_on
            || frame.current_bhp < MIN_BHP
            || effective_max_rpm < 1000.0
        {
            return updated;
        }

        let rpm_frac = frame.rpms as f32 / effective_max_rpm;
        if !(0.50..=0.965).contains(&rpm_frac) {
            return updated;
        }

        let bucket = ((rpm_frac * 20.0).floor() as u8).clamp(10, 19);
        let bhp = frame.current_bhp as f32;
        let count = profile.power_curve_samples.get(&bucket).copied().unwrap_or(0);

        if let Some(&existing) = profile.power_curve_bhp.get(&bucket) {
            // Reject extreme spikes once bucket is established.
            if count >= 10 && (bhp > existing * 2.0 || bhp < existing * 0.25) {
                return updated;
            }
            // Upper-envelope gentle EMA so momentary lift-offs do not drag down true peak BHP.
            let alpha = if bhp > existing { 0.25 } else { 0.05 };
            let next = existing + (bhp - existing) * alpha;
            profile.power_curve_bhp.insert(bucket, next);
            profile
                .power_curve_samples
                .insert(bucket, count.saturating_add(1));
        } else {
            profile.power_curve_bhp.insert(bucket, bhp);
            profile.power_curve_samples.insert(bucket, 1);
        }

        let total_samples: u32 = profile.power_curve_samples.values().sum();
        if total_samples >= MIN_TOTAL_SAMPLES {
            if let Some((&peak_b, _)) = profile
                .power_curve_bhp
                .iter()
                .filter(|(b, _)| profile.power_curve_samples.get(b).copied().unwrap_or(0) >= MIN_BUCKET_SAMPLES)
                .max_by(|a, b| a.1.total_cmp(b.1))
            {
                profile.learned_peak_power_rpm_frac = Some((peak_b as f32 + 0.5) / 20.0);
            }
        }

        true
    }

    /// Compute a bounded optimal WOT upshift RPM fraction for Sport/Track modes.
    /// Returns `None` until enough clean high-RPM data has been gathered.
    pub fn optimal_wot_upshift_frac(
        profile: &CarProfile,
        current_gear: u8,
        mode_wot_target: f32,
    ) -> Option<f32> {
        let total_samples: u32 = profile.power_curve_samples.values().sum();
        if total_samples < MIN_TOTAL_SAMPLES {
            return None;
        }

        let upper_populated = profile
            .power_curve_samples
            .iter()
            .filter(|(&b, &c)| b >= 16 && c >= MIN_BUCKET_SAMPLES)
            .count();
        if upper_populated < MIN_UPPER_BUCKETS {
            return None;
        }

        let (&peak_b, &peak_bhp) = profile
            .power_curve_bhp
            .iter()
            .filter(|(b, _)| {
                profile.power_curve_samples.get(b).copied().unwrap_or(0) >= MIN_BUCKET_SAMPLES
            })
            .max_by(|a, b| a.1.total_cmp(b.1))?;

        if peak_bhp <= 1.0 {
            return None;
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

        let start_b = peak_b.max(16);
        let mut raw_opt: Option<f32> = None;

        for b in start_b..=19u8 {
            let b_samples = profile.power_curve_samples.get(&b).copied().unwrap_or(0);
            if b_samples < MIN_BUCKET_SAMPLES {
                continue;
            }
            let Some(&b_bhp) = profile.power_curve_bhp.get(&b) else {
                continue;
            };
            let cur_frac = (b as f32 + 0.5) / 20.0;
            let next_frac = (cur_frac * drop_ratio).clamp(0.50, 0.98);
            let next_bhp = lookup_nearest_bhp(profile, next_frac).unwrap_or(b_bhp * 0.90);

            if b_bhp <= peak_bhp * 0.96 || next_bhp >= b_bhp * 0.99 {
                raw_opt = Some(cur_frac);
                break;
            }
        }

        let opt = raw_opt.unwrap_or(0.975);
        let lo = (mode_wot_target - MAX_MODE_DELTA).max(SAFE_OPT_MIN);
        let hi = (mode_wot_target + MAX_MODE_DELTA).min(SAFE_OPT_MAX);
        Some(opt.clamp(lo, hi))
    }
}

fn lookup_nearest_bhp(profile: &CarProfile, rpm_frac: f32) -> Option<f32> {
    let target_b = ((rpm_frac * 20.0).floor() as i32).clamp(10, 19);
    profile
        .power_curve_bhp
        .iter()
        .filter(|(b, _)| profile.power_curve_samples.get(b).copied().unwrap_or(0) >= 2)
        .min_by_key(|(&b, _)| (b as i32 - target_b).abs())
        .map(|(_, &bhp)| bhp)
}
