//! Closed-loop virtual gearbox simulator and JSONL ground-truth extractor.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use evoshift_tcu::config::{
    infer_transmission_style, AppConfig, CarProfile, DriveMode, TransmissionStyle,
};
use evoshift_tcu::input::ShiftDirection;
use evoshift_tcu::tcu::car_learner::CarLearner;
use evoshift_tcu::tcu::gear_learner::GearRatioLearner;
use evoshift_tcu::tcu::TcuEngine;
use evoshift_tcu::telemetry::{Gear, SimStatus, TelemetryFrame};

use crate::invariants::{InvariantMonitor, ScenarioMetrics};

const TARGET_DT_S: f64 = 1.0 / 60.0;
const MAX_INTERP_GAP_S: f64 = 0.30;

#[derive(Debug, Clone)]
pub struct VehicleTruth {
    pub car_model: String,
    pub max_gears: u8,
    pub redline_rpm: u32,
    pub idle_rpm: f32,
    pub transmission_style: TransmissionStyle,
    pub gear_ratios: BTreeMap<u8, f32>,
    pub torque_curve_nm: BTreeMap<u8, f32>,
}

impl VehicleTruth {
    pub fn torque_at(&self, rpm_frac: f32) -> f32 {
        if self.torque_curve_nm.is_empty() {
            return 420.0;
        }
        let target_b = rpm_frac.clamp(0.0, 1.0) * 40.0 - 0.5;
        let mut lower: Option<(f32, f32)> = None;
        let mut upper: Option<(f32, f32)> = None;
        for (&b, &t) in &self.torque_curve_nm {
            let bf = b as f32;
            if bf <= target_b {
                lower = Some((bf, t));
            }
            if bf >= target_b && upper.is_none() {
                upper = Some((bf, t));
            }
        }
        match (lower, upper) {
            (Some((bl, tl)), Some((bu, tu))) if (bu - bl).abs() > 1e-4 => {
                let frac = ((target_b - bl) / (bu - bl)).clamp(0.0, 1.0);
                tl + (tu - tl) * frac
            }
            (Some((_, tl)), _) => tl,
            (None, Some((_, tu))) => tu,
            (None, None) => 420.0,
        }
    }

    pub fn shift_latency_s(&self) -> f64 {
        match self.transmission_style {
            TransmissionStyle::RaceSequential => 0.065,
            TransmissionStyle::ModernDct => 0.085,
            TransmissionStyle::SportAt => 0.120,
            TransmissionStyle::ClassicAt => 0.165,
        }
    }
}

pub fn load_jsonl_frames(path: &Path) -> Result<Vec<TelemetryFrame>, String> {
    let file =
        File::open(path).map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
    let reader = BufReader::new(file);
    let mut frames = Vec::new();
    for (idx, line_res) in reader.lines().enumerate() {
        let line =
            line_res.map_err(|e| format!("Read error in {} line {}: {e}", path.display(), idx + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let frame: TelemetryFrame = serde_json::from_str(trimmed).map_err(|e| {
            format!(
                "JSON parse error in {} line {}: {e}",
                path.display(),
                idx + 1
            )
        })?;
        frames.push(frame);
    }
    Ok(frames)
}

pub fn extract_ground_truth(frames: &[TelemetryFrame]) -> VehicleTruth {
    let car_model = frames
        .iter()
        .find(|f| !f.car_model.trim().is_empty())
        .map(|f| f.car_model.trim().to_string())
        .unwrap_or_else(|| "Unknown Car".to_string());

    let mut max_gears: u8 = 0;
    let mut redline_rpm: u32 = 0;
    let mut min_idle: Option<i32> = None;

    for f in frames {
        if f.max_gears > max_gears {
            max_gears = f.max_gears;
        }
        if let Some(fg) = f.gear.forward_num() {
            if fg > max_gears {
                max_gears = fg;
            }
        }
        if f.current_max_rpm > 1000 && (f.current_max_rpm as u32) > redline_rpm {
            redline_rpm = f.current_max_rpm as u32;
        }
        if f.is_engine_running
            && f.ignition_on
            && f.speed_kmh < 2.0
            && f.gas < 0.05
            && (500..=1500).contains(&f.rpms)
        {
            min_idle = Some(match min_idle {
                Some(prev) => prev.min(f.rpms),
                None => f.rpms,
            });
        }
    }

    let max_gears = max_gears.clamp(4, 10);
    let redline_rpm = if redline_rpm > 1000 {
        redline_rpm
    } else {
        7500
    };
    let idle_rpm = min_idle.map(|r| r as f32).unwrap_or(850.0).clamp(600.0, 1500.0);
    let transmission_style = infer_transmission_style(
        &car_model,
        max_gears,
        redline_rpm,
        TransmissionStyle::ModernDct,
    );

    // Extract clean monotonic gear ratios using the real GearRatioLearner + sanitizer.
    let mut temp_profile = CarProfile::new(&car_model, transmission_style);
    let mut disagree = [0u16; 12];
    let mut last_gear: Option<Gear> = None;
    let mut last_gear_change_t: f64 = -10.0;
    let mut torque_sums: BTreeMap<u8, (f64, u32)> = BTreeMap::new();

    for f in frames {
        if last_gear != Some(f.gear) {
            last_gear = Some(f.gear);
            last_gear_change_t = f.timestamp_s;
        }
        let settle_s = (f.timestamp_s - last_gear_change_t).max(0.0);
        GearRatioLearner::observe_checked(f, settle_s, &mut temp_profile, &mut disagree);

        let rpm_frac = f.rpm_frac(Some(redline_rpm));
        if f.gas >= 0.90
            && f.clutch >= 0.90
            && !f.is_rpm_limiter_on
            && rpm_frac <= 0.96
            && f.current_torque_nm > 40.0
            && f.current_torque_nm.is_finite()
        {
            let bucket = (rpm_frac * 40.0).floor().clamp(12.0, 39.0) as u8;
            let entry = torque_sums.entry(bucket).or_insert((0.0, 0));
            entry.0 += f.current_torque_nm as f64;
            entry.1 += 1;
        }
    }

    GearRatioLearner::sanitize_profile_ratios(&mut temp_profile);

    for (b, (sum, cnt)) in torque_sums {
        if cnt > 0 {
            temp_profile.torque_curve_nm.insert(b, (sum / cnt as f64) as f32);
            temp_profile.torque_curve_samples.insert(b, cnt);
        }
    }
    CarLearner::sanitize_profile_curves(&mut temp_profile);

    let gear_ratios = complete_gear_ratios(&temp_profile.learned_ratios, max_gears);

    VehicleTruth {
        car_model,
        max_gears,
        redline_rpm,
        idle_rpm,
        transmission_style,
        gear_ratios,
        torque_curve_nm: temp_profile.torque_curve_nm,
    }
}

fn complete_gear_ratios(learned: &BTreeMap<u8, f32>, max_gears: u8) -> BTreeMap<u8, f32> {
    let mut out = BTreeMap::new();
    for (&g, &r) in learned {
        if (1..=max_gears).contains(&g) && r.is_finite() && (5.0..=800.0).contains(&r) {
            out.insert(g, r);
        }
    }

    if out.is_empty() {
        // Fallback realistic geometric progression.
        let mut r = 135.0_f32;
        for g in 1..=max_gears {
            out.insert(g, r);
            r *= 0.74;
        }
        return out;
    }

    // 1. Interior gaps: geometric interpolation between nearest lower and upper learned gears.
    for g in 1..=max_gears {
        if out.contains_key(&g) {
            continue;
        }
        let lo = out.range(..g).next_back().map(|(&k, &v)| (k, v));
        let hi = out.range((g + 1)..).next().map(|(&k, &v)| (k, v));
        if let (Some((gl, rl)), Some((gh, rh))) = (lo, hi) {
            let t = (g - gl) as f32 / (gh - gl) as f32;
            let interp = rl * (rh / rl).powf(t);
            out.insert(g, interp);
        }
    }

    // 2. Upper gaps above highest learned gear.
    while let Some((&hi_g, &hi_r)) = out.iter().next_back() {
        if hi_g >= max_gears {
            break;
        }
        let step = out
            .get(&(hi_g.saturating_sub(1)))
            .map(|&prev_r| (hi_r / prev_r).clamp(0.76, 0.88))
            .unwrap_or(0.82);
        out.insert(hi_g + 1, hi_r * step);
    }

    // 3. Lower gaps below lowest learned gear.
    while let Some((&lo_g, &lo_r)) = out.iter().next() {
        if lo_g <= 1 {
            break;
        }
        let step = out
            .get(&(lo_g + 1))
            .map(|&next_r| (next_r / lo_r).clamp(0.64, 0.78))
            .unwrap_or(0.68);
        out.insert(lo_g - 1, lo_r / step);
    }

    // 4. Enforce strict monotonic decreasing (r[g] <= r[g-1] * 0.95).
    for g in 2..=max_gears {
        if let (Some(&prev_r), Some(&cur_r)) = (out.get(&(g - 1)), out.get(&g)) {
            if cur_r > prev_r * 0.95 {
                out.insert(g, prev_r * 0.95);
            }
        }
    }

    out
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn interp_frame(a: &TelemetryFrame, b: &TelemetryFrame, t: f32) -> TelemetryFrame {
    let mut f = b.clone();
    f.timestamp_s = a.timestamp_s + (b.timestamp_s - a.timestamp_s) * t as f64;
    f.speed_kmh = lerp_f32(a.speed_kmh, b.speed_kmh, t);
    f.gas = lerp_f32(a.gas, b.gas, t);
    f.brake = lerp_f32(a.brake, b.brake, t);
    f.clutch = lerp_f32(a.clutch, b.clutch, t);
    f.handbrake = lerp_f32(a.handbrake, b.handbrake, t);
    f.steer_angle = lerp_f32(a.steer_angle, b.steer_angle, t);
    f.lat_g = lerp_f32(a.lat_g, b.lat_g, t);
    f.lon_g = lerp_f32(a.lon_g, b.lon_g, t);
    f.pitch_rad = lerp_f32(a.pitch_rad, b.pitch_rad, t);
    f.max_slip_ratio = lerp_f32(a.max_slip_ratio, b.max_slip_ratio, t);
    f.max_wheel_slip = lerp_f32(a.max_wheel_slip, b.max_wheel_slip, t);
    f.turbo_boost_bar = lerp_f32(a.turbo_boost_bar, b.turbo_boost_bar, t);
    f.kerb_vibration = lerp_f32(a.kerb_vibration, b.kerb_vibration, t);
    f.min_wheel_load_n = lerp_f32(a.min_wheel_load_n, b.min_wheel_load_n, t);
    f
}

pub fn run_closed_loop(
    frames: &[TelemetryFrame],
    truth: &VehicleTruth,
    mode: DriveMode,
    adaptive_enabled: bool,
    source: &str,
) -> ScenarioMetrics {
    let cfg = AppConfig {
        drive_mode: mode,
        adaptive_learning_enabled: adaptive_enabled,
        enabled: true,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new(&truth.car_model, truth.transmission_style);
    let mut engine = TcuEngine::new();
    let mut monitor = InvariantMonitor::new(&truth.car_model, source, mode, adaptive_enabled);

    if frames.is_empty() {
        return monitor.finish(&profile, adaptive_enabled);
    }

    let mut sim_gear = frames[0].gear;
    let mut pending_shift: Option<(Gear, f64)> = None;
    let mut sim_t = 0.0_f64;

    let mut step_with_frame = |raw: TelemetryFrame, dt: f64| {
        sim_t += dt;
        let mut frame = raw;

        let inactive_drive = frame.status != SimStatus::Live
            || frame.is_in_pit_box
            || frame.is_in_pit_lane
            || !frame.is_engine_running
            || !frame.ignition_on
            || frame.is_ai_controlled
            || frame.gear == Gear::Reverse
            || (frame.gear == Gear::Neutral && frame.speed_kmh < 2.0);

        if inactive_drive {
            sim_gear = frame.gear;
            pending_shift = None;
            let out = engine.step(&frame, dt, &cfg, &mut profile);
            monitor.observe_step(
                sim_t,
                dt,
                &frame,
                &out,
                &truth.gear_ratios,
                truth.max_gears,
                truth.redline_rpm,
                false,
                false,
            );
            return;
        }

        if sim_gear == Gear::Neutral && frame.speed_kmh > 3.0 && frame.gear.forward_num().is_some()
        {
            sim_gear = frame.gear;
        }

        if let Some((target_g, complete_at)) = pending_shift {
            if sim_t >= complete_at {
                sim_gear = target_g;
                pending_shift = None;
            }
        }

        let max_rpm = truth.redline_rpm as f32;
        if let Some(fg) = sim_gear.forward_num() {
            let ratio = truth
                .gear_ratios
                .get(&fg)
                .copied()
                .unwrap_or(50.0);
            let est_rpm = (frame.speed_kmh * ratio).max(truth.idle_rpm);
            let on_limiter = est_rpm >= max_rpm * 0.996;
            let clamped_rpm = est_rpm.min(max_rpm * 1.005);
            frame.gear = sim_gear;
            frame.rpms = clamped_rpm.round() as i32;
            frame.rpm_percent = (clamped_rpm / max_rpm).clamp(0.0, 1.05);
            frame.current_max_rpm = truth.redline_rpm as i32;
            frame.max_gears = truth.max_gears;
            frame.is_rpm_limiter_on = on_limiter;
            frame.clutch = if pending_shift.is_some() {
                0.45
            } else if frame.speed_kmh >= 10.0 {
                1.0
            } else {
                frame.clutch
            };
            let base_torque = truth.torque_at(frame.rpm_percent) * frame.gas.clamp(0.0, 1.0);
            let torque = if on_limiter {
                base_torque * 0.25
            } else {
                base_torque
            };
            frame.current_torque_nm = torque;
            frame.current_bhp = ((torque * frame.rpms as f32) / 7023.5).round() as i32;
        } else {
            frame.gear = sim_gear;
            frame.current_max_rpm = truth.redline_rpm as i32;
            frame.max_gears = truth.max_gears;
        }

        let out = engine.step(&frame, dt, &cfg, &mut profile);
        monitor.observe_step(
            sim_t,
            dt,
            &frame,
            &out,
            &truth.gear_ratios,
            truth.max_gears,
            truth.redline_rpm,
            pending_shift.is_some(),
            true,
        );

        if let Some(cmd) = out.command {
            let target_gear = match cmd.direction {
                ShiftDirection::Up => match sim_gear {
                    Gear::Neutral => Some(Gear::Forward(1)),
                    Gear::Forward(g) if g < truth.max_gears => Some(Gear::Forward(g + 1)),
                    _ => None,
                },
                ShiftDirection::Down => match sim_gear {
                    Gear::Forward(g) if g > 1 => Some(Gear::Forward(g - 1)),
                    _ => None,
                },
            };
            if let Some(tg) = target_gear {
                pending_shift = Some((tg, sim_t + truth.shift_latency_s()));
            }
        }
    };

    step_with_frame(frames[0].clone(), TARGET_DT_S);
    for pair in frames.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        let raw_dt = (b.timestamp_s - a.timestamp_s).max(0.0);
        if raw_dt <= 1e-6 {
            continue;
        }
        if raw_dt > MAX_INTERP_GAP_S {
            step_with_frame(b.clone(), raw_dt.min(0.25));
            continue;
        }
        let steps = (raw_dt / TARGET_DT_S).ceil().max(1.0) as usize;
        let sub_dt = raw_dt / steps as f64;
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let f = if s == steps {
                b.clone()
            } else {
                interp_frame(a, b, t)
            };
            step_with_frame(f, sub_dt);
        }
    }

    monitor.finish(&profile, adaptive_enabled)
}
