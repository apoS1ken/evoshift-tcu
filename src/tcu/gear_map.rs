//! Per-gear shift threshold shaping and tall overdrive gear lockout/delay.

use crate::config::{CarProfile, DriveMode};

#[derive(Debug, Clone, Copy)]
pub struct GearAdjustedThresholds {
    pub up: f32,
    pub down: f32,
    pub overdrive_blocked: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn adjust_thresholds_for_gear(
    base_up: f32,
    base_down: f32,
    current_gear: u8,
    max_gears: u8,
    mode: DriveMode,
    smooth_gas: f32,
    aggression: f32,
    speed_kmh: f32,
    rpm_frac: f32,
    effective_max_rpm: f32,
    anti_lug_rpm_frac: f32,
    profile: &CarProfile,
    hysteresis_mult: f32,
) -> GearAdjustedThresholds {
    let mut up = base_up;
    let mut down = base_down;
    let mut overdrive_blocked = false;

    // 1st gear short-gear shaping: smooth early upshift in gentle driving, held longer at WOT.
    if current_gear == 1 {
        if smooth_gas < 0.35 && aggression < 0.40 {
            up -= 0.05;
        } else if smooth_gas > 0.75 {
            up += 0.02;
        }
    }

    // Learned gear-step ratio compensation.
    let s_cur = profile.ratio_samples.get(&current_gear).copied().unwrap_or(0);
    let s_next = profile
        .ratio_samples
        .get(&(current_gear + 1))
        .copied()
        .unwrap_or(0);
    let r_cur_opt = profile.learned_ratios.get(&current_gear).copied();
    let r_next_opt = profile.learned_ratios.get(&(current_gear + 1)).copied();

    if let (Some(r_cur), Some(r_next)) = (r_cur_opt, r_next_opt) {
        if s_cur >= 5 && s_next >= 5 && r_cur > 1.0 && r_next > 1.0 {
            let drop_ratio = r_next / r_cur;
            if drop_ratio < 0.72 {
                // Wide gear gap: rev slightly higher so next gear lands in torque band.
                up += 0.02;
            } else if drop_ratio > 0.82 && current_gear >= 4 {
                // Tight upper gears: slight early upshift for smoothness.
                up -= 0.015;
            }
        }
    }

    // Ratio-aware overdrive protection / lockout (for 7/8-speed boxes and tall 6th gears).
    let target_gear = current_gear.saturating_add(1);
    let (redline_speed_next, next_rpm_frac_at_speed) = match r_next_opt {
        Some(r_next) if s_next >= 5 && r_next > 1.0 => (
            effective_max_rpm / r_next,
            (speed_kmh * r_next) / effective_max_rpm.max(1000.0),
        ),
        _ => (0.0, 0.0),
    };
    let is_tall_6th_od = max_gears == 6 && target_gear == 6 && redline_speed_next >= 310.0;
    let is_top_od = (max_gears >= 7 && target_gear == max_gears) || is_tall_6th_od;
    let is_sub_od = max_gears >= 8 && target_gear == max_gears - 1;

    match mode {
        DriveMode::Track => {
            if (is_top_od || is_sub_od) && rpm_frac < 0.94 {
                overdrive_blocked = true;
            }
        }
        DriveMode::Sport => {
            if (is_top_od && (speed_kmh < 155.0 || rpm_frac < 0.86))
                || (is_sub_od && (speed_kmh < 120.0 || rpm_frac < 0.78))
            {
                overdrive_blocked = true;
            } else if is_top_od || is_sub_od {
                up += 0.08;
            }
        }
        DriveMode::Comfort | DriveMode::Eco | DriveMode::AutoSync => {
            // Anti-lug floor so tall overdrive gears never engage at city speeds or below idle floor.
            let ratio_anti_lug = (is_top_od || is_sub_od)
                && next_rpm_frac_at_speed > 0.01
                && next_rpm_frac_at_speed < anti_lug_rpm_frac;
            if ratio_anti_lug
                || (is_top_od && max_gears >= 8 && speed_kmh < 90.0)
                || ((is_sub_od || (is_top_od && max_gears == 7)) && speed_kmh < 68.0)
            {
                overdrive_blocked = true;
            }
        }
        DriveMode::Manual => {}
    }

    up = up.clamp(0.24, 0.985);
    down = down.clamp(0.14, 0.84);
    let min_gap = 0.15 * hysteresis_mult.max(0.75);
    if up - down < min_gap {
        down = (up - min_gap).max(0.12);
    }

    GearAdjustedThresholds {
        up,
        down,
        overdrive_blocked,
    }
}
