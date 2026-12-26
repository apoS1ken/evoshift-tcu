//! Live per-gear ratio learning (`rpm / speed_kmh`) and downshift over-rev prediction.

use crate::config::CarProfile;
use crate::telemetry::TelemetryFrame;

const MIN_LEARN_SPEED_KMH: f32 = 20.0;
// AC EVO reports clutch = 1.0 when engaged (pedal released) and 0.0 when pressed.
const MIN_ENGAGED_CLUTCH: f32 = 0.95;
const MAX_LEARN_SLIP: f32 = 0.08;
const MAX_LEARN_BRAKE: f32 = 0.08;
const MAX_LEARN_LAT_G: f32 = 1.25;
const MIN_LEARN_RPM: i32 = 1000;
const OUTLIER_REJECT_REL: f32 = 0.25;
const STABLE_SAMPLES_BEFORE_OUTLIER_FILTER: u32 = 15;
const DISAGREE_RESEED_TICKS: u16 = 60;
const SETTLE_AFTER_SHIFT_S: f64 = 0.45;

pub struct GearRatioLearner;

impl GearRatioLearner {
    /// Update the active car profile's learned ratio for the current forward gear during steady drive.
    /// Returns `true` if the profile was meaningfully updated and should eventually be saved.
    pub fn observe(
        frame: &TelemetryFrame,
        time_since_shift_s: f64,
        profile: &mut CarProfile,
    ) -> bool {
        let mut disagree = [0u16; 12];
        Self::observe_checked(frame, time_since_shift_s, profile, &mut disagree)
    }

    /// Monotonicity-checked, self-healing ratio observer.
    /// Tracks consecutive clean monotonic samples that strongly disagree with an existing ratio
    /// and re-seeds that gear after `DISAGREE_RESEED_TICKS` ticks so a poisoned ratio can self-heal.
    pub fn observe_checked(
        frame: &TelemetryFrame,
        time_since_shift_s: f64,
        profile: &mut CarProfile,
        disagree_counts: &mut [u16; 12],
    ) -> bool {
        let gear = match frame.gear.forward_num() {
            Some(g) if (1..=10).contains(&g) => g,
            _ => return false,
        };
        if time_since_shift_s < SETTLE_AFTER_SHIFT_S {
            return false;
        }
        if frame.speed_kmh < MIN_LEARN_SPEED_KMH
            || frame.clutch < MIN_ENGAGED_CLUTCH
            || frame.brake >= MAX_LEARN_BRAKE
            || frame.max_slip_ratio > MAX_LEARN_SLIP
            || frame.lat_g.abs() > MAX_LEARN_LAT_G
            || frame.wheel_locked
            || frame.is_rpm_limiter_on
            || frame.airborne_wheels > 0
            || frame.rpms < MIN_LEARN_RPM
        {
            return false;
        }

        let sample = frame.rpms as f32 / frame.speed_kmh;
        if !sample.is_finite() || !(5.0..=800.0).contains(&sample) {
            return false;
        }

        // Strict monotonicity check against established neighbors (samples >= 15).
        if !is_sample_monotonic(profile, gear, sample, STABLE_SAMPLES_BEFORE_OUTLIER_FILTER) {
            return false;
        }

        let mut updated = false;

        // Track observed redline if reliable.
        if frame.current_max_rpm > 1000 {
            let max_r = frame.current_max_rpm as u32;
            if profile.redline_rpm != Some(max_r) {
                profile.redline_rpm = Some(max_r);
                updated = true;
            }
        }
        if frame.max_gears > 0 && profile.max_gears != Some(frame.max_gears) {
            profile.max_gears = Some(frame.max_gears);
            updated = true;
        }

        let count = profile.ratio_samples.get(&gear).copied().unwrap_or(0);
        if let Some(&existing) = profile.learned_ratios.get(&gear) {
            // Reject outliers (clutch kicks, airborne wheels, bad telemetry spikes),
            // but self-heal if 60 consecutive clean monotonic ticks disagree.
            if count >= STABLE_SAMPLES_BEFORE_OUTLIER_FILTER {
                let rel_diff = ((sample - existing) / existing.max(1.0)).abs();
                if rel_diff > OUTLIER_REJECT_REL {
                    let slot = &mut disagree_counts[gear as usize];
                    *slot = slot.saturating_add(1);
                    if *slot >= DISAGREE_RESEED_TICKS {
                        profile.learned_ratios.insert(gear, sample);
                        profile.ratio_samples.insert(gear, 1);
                        *slot = 0;
                        return true;
                    }
                    return updated;
                }
            }
            disagree_counts[gear as usize] = 0;
            // Adaptive EMA that converges smoothly then stays rock-steady.
            let alpha = if count < 20 {
                0.20
            } else if count < 100 {
                0.05
            } else {
                0.01
            };
            let next = existing + (sample - existing) * alpha;
            profile.learned_ratios.insert(gear, next);
            profile
                .ratio_samples
                .insert(gear, count.saturating_add(1));
        } else {
            disagree_counts[gear as usize] = 0;
            profile.learned_ratios.insert(gear, sample);
            profile.ratio_samples.insert(gear, 1);
        }

        true
    }

    /// Returns `true` if `gear`'s learned ratio exists, is finite/sane, and is strictly
    /// decreasing relative to adjacent learned gears (`ratio < r_lower * 0.98`, `ratio > r_higher * 1.02`).
    pub fn is_gear_ratio_monotonic(profile: &CarProfile, gear: u8) -> bool {
        let Some(&ratio) = profile.learned_ratios.get(&gear) else {
            return false;
        };
        if !ratio.is_finite() || !(5.0..=800.0).contains(&ratio) {
            return false;
        }
        if let Some((_, &r_lower)) = profile
            .learned_ratios
            .range(..gear)
            .rev()
            .find(|(g, r)| {
                r.is_finite()
                    && (5.0..=800.0).contains(*r)
                    && profile.ratio_samples.get(g).copied().unwrap_or(0) >= 5
            })
        {
            if ratio >= r_lower * 0.98 {
                return false;
            }
        }
        if let Some((_, &r_higher)) = profile
            .learned_ratios
            .range((gear + 1)..)
            .find(|(g, r)| {
                r.is_finite()
                    && (5.0..=800.0).contains(*r)
                    && profile.ratio_samples.get(g).copied().unwrap_or(0) >= 5
            })
        {
            if ratio <= r_higher * 1.02 {
                return false;
            }
        }
        true
    }

    /// Remove invalid or out-of-order learned ratios by keeping the longest strictly
    /// decreasing subsequence (breaking length ties by total sample count).
    /// Returns `true` if any corrupted gear was removed.
    pub fn sanitize_profile_ratios(profile: &mut CarProfile) -> bool {
        let mut removed = false;
        let invalid: Vec<u8> = profile
            .learned_ratios
            .iter()
            .filter(|(_, r)| !r.is_finite() || !(5.0..=800.0).contains(*r))
            .map(|(&g, _)| g)
            .collect();
        for g in invalid {
            profile.learned_ratios.remove(&g);
            profile.ratio_samples.remove(&g);
            removed = true;
        }

        let items: Vec<(u8, f32, u64)> = profile
            .learned_ratios
            .iter()
            .map(|(&g, &r)| (g, r, profile.ratio_samples.get(&g).copied().unwrap_or(0) as u64))
            .collect();
        let n = items.len();
        if n <= 1 {
            return removed;
        }

        // Longest strictly decreasing subsequence (with 2% separation margin).
        let mut dp_len = vec![1usize; n];
        let mut dp_samples: Vec<u64> = items.iter().map(|(_, _, s)| *s).collect();
        let mut prev: Vec<Option<usize>> = vec![None; n];

        for i in 0..n {
            for j in 0..i {
                if items[j].1 > items[i].1 * 1.02 {
                    let cand_len = dp_len[j] + 1;
                    let cand_samples = dp_samples[j] + items[i].2;
                    if cand_len > dp_len[i]
                        || (cand_len == dp_len[i] && cand_samples > dp_samples[i])
                    {
                        dp_len[i] = cand_len;
                        dp_samples[i] = cand_samples;
                        prev[i] = Some(j);
                    }
                }
            }
        }

        let best_end = (0..n)
            .max_by_key(|&i| (dp_len[i], dp_samples[i]))
            .unwrap_or(0);
        let mut keep = vec![false; n];
        let mut cur = Some(best_end);
        while let Some(idx) = cur {
            keep[idx] = true;
            cur = prev[idx];
        }

        for (i, (g, _, _)) in items.iter().enumerate() {
            if !keep[i] {
                profile.learned_ratios.remove(g);
                profile.ratio_samples.remove(g);
                removed = true;
            }
        }

        removed
    }

    /// Predict engine RPM after downshifting from `current_gear` to `current_gear - 1`.
    pub fn predict_downshift_rpm(
        profile: &CarProfile,
        current_gear: u8,
        speed_kmh: f32,
        current_rpm: f32,
    ) -> f32 {
        if current_gear <= 1 {
            return current_rpm;
        }
        let target = current_gear - 1;
        if let Some(&target_ratio) = profile.learned_ratios.get(&target) {
            if target_ratio.is_finite() && target_ratio > 1.0 && speed_kmh > 0.5 {
                return speed_kmh * target_ratio;
            }
        }
        // Conservative fallback multipliers before the target gear has been learned.
        if current_gear == 2 {
            current_rpm * 1.72
        } else {
            current_rpm * 1.42
        }
    }
}

fn is_sample_monotonic(
    profile: &CarProfile,
    gear: u8,
    sample: f32,
    min_neighbor_samples: u32,
) -> bool {
    if let Some((_, &r_lo)) = profile
        .learned_ratios
        .range(..gear)
        .rev()
        .find(|(g, r)| {
            r.is_finite()
                && (5.0..=800.0).contains(*r)
                && profile.ratio_samples.get(g).copied().unwrap_or(0) >= min_neighbor_samples
        })
    {
        if sample >= r_lo * 0.96 {
            return false;
        }
    }
    if let Some((_, &r_hi)) = profile
        .learned_ratios
        .range((gear + 1)..)
        .find(|(g, r)| {
            r.is_finite()
                && (5.0..=800.0).contains(*r)
                && profile.ratio_samples.get(g).copied().unwrap_or(0) >= min_neighbor_samples
        })
    {
        if sample <= r_hi * 1.04 {
            return false;
        }
    }
    true
}
