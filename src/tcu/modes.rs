//! Drive mode 2D shift curves and transmission style archetypes.

use crate::config::{DriveMode, TransmissionStyle};

#[derive(Debug, Clone, Copy)]
pub struct ModeParams {
    pub upshift_curve: [(f32, f32); 5],
    pub downshift_curve: [(f32, f32); 4],
    pub brake_downshift_threshold: f32,
    pub brake_downshift_rpm_frac: f32,
    pub corner_lat_g: f32,
    pub corner_steer: f32,
    pub over_rev_ceiling: f32,
    pub base_cooldown_ms: u64,
    pub downshift_cooldown_ms: u64,
    pub kickdown_rpm_max_frac: f32,
    pub post_brake_hold_s: f64,
    pub fast_off_hold_s: f64,
    pub aggression_range: (f32, f32),
    pub allow_zero_gas_upshift: bool,
    pub reversal_lock_s: f64,
    pub throttle_tau_mult: f32,
    pub load_exponent: f32,
    pub aggression_exponent: f32,
}

impl ModeParams {
    pub fn for_mode(mode: DriveMode) -> Self {
        match mode {
            DriveMode::Eco => Self {
                upshift_curve: [
                    (0.0, 0.28),
                    (0.25, 0.34),
                    (0.50, 0.46),
                    (0.80, 0.62),
                    (1.0, 0.84),
                ],
                downshift_curve: [(0.0, 0.16), (0.40, 0.20), (0.80, 0.26), (1.0, 0.36)],
                brake_downshift_threshold: 0.65,
                brake_downshift_rpm_frac: 0.24,
                corner_lat_g: 0.72,
                corner_steer: 0.36,
                over_rev_ceiling: 0.88,
                base_cooldown_ms: 420,
                downshift_cooldown_ms: 340,
                kickdown_rpm_max_frac: 0.76,
                post_brake_hold_s: 2.0,
                fast_off_hold_s: 1.6,
                aggression_range: (0.00, 0.35),
                allow_zero_gas_upshift: true,
                reversal_lock_s: 2.4,
                throttle_tau_mult: 1.45,
                load_exponent: 1.35,
                aggression_exponent: 1.80,
            },
            DriveMode::Comfort | DriveMode::AutoSync | DriveMode::Manual => Self {
                upshift_curve: [
                    (0.0, 0.34),
                    (0.25, 0.42),
                    (0.50, 0.54),
                    (0.80, 0.72),
                    (1.0, 0.90),
                ],
                downshift_curve: [(0.0, 0.20), (0.40, 0.25), (0.80, 0.35), (1.0, 0.46)],
                brake_downshift_threshold: 0.50,
                brake_downshift_rpm_frac: 0.38,
                corner_lat_g: 0.68,
                corner_steer: 0.34,
                over_rev_ceiling: 0.90,
                base_cooldown_ms: 310,
                downshift_cooldown_ms: 240,
                kickdown_rpm_max_frac: 0.84,
                post_brake_hold_s: 2.2,
                fast_off_hold_s: 1.8,
                aggression_range: (0.05, 0.72),
                allow_zero_gas_upshift: true,
                reversal_lock_s: 1.48,
                throttle_tau_mult: 1.20,
                load_exponent: 1.10,
                aggression_exponent: 1.50,
            },
            DriveMode::Sport => Self {
                upshift_curve: [
                    (0.0, 0.60),
                    (0.25, 0.68),
                    (0.50, 0.80),
                    (0.80, 0.91),
                    (1.0, 0.96),
                ],
                downshift_curve: [(0.0, 0.42), (0.40, 0.48), (0.80, 0.58), (1.0, 0.68)],
                brake_downshift_threshold: 0.22,
                brake_downshift_rpm_frac: 0.68,
                corner_lat_g: 0.62,
                corner_steer: 0.32,
                over_rev_ceiling: 0.945,
                base_cooldown_ms: 195,
                downshift_cooldown_ms: 125,
                kickdown_rpm_max_frac: 0.90,
                post_brake_hold_s: 2.8,
                fast_off_hold_s: 2.3,
                aggression_range: (0.55, 0.98),
                allow_zero_gas_upshift: false,
                reversal_lock_s: 1.65,
                throttle_tau_mult: 0.78,
                load_exponent: 0.92,
                aggression_exponent: 0.90,
            },
            DriveMode::Track => Self {
                upshift_curve: [
                    (0.0, 0.78),
                    (0.25, 0.84),
                    (0.50, 0.91),
                    (0.80, 0.96),
                    (1.0, 0.98),
                ],
                downshift_curve: [(0.0, 0.56), (0.40, 0.62), (0.80, 0.70), (1.0, 0.78)],
                brake_downshift_threshold: 0.14,
                brake_downshift_rpm_frac: 0.82,
                corner_lat_g: 0.58,
                corner_steer: 0.30,
                over_rev_ceiling: 0.965,
                base_cooldown_ms: 140,
                downshift_cooldown_ms: 85,
                kickdown_rpm_max_frac: 0.92,
                post_brake_hold_s: 3.8,
                fast_off_hold_s: 3.0,
                aggression_range: (0.90, 1.00),
                allow_zero_gas_upshift: false,
                reversal_lock_s: 1.60,
                throttle_tau_mult: 0.52,
                load_exponent: 0.85,
                aggression_exponent: 0.80,
            },
        }
    }

    /// Evaluate the upshift and downshift RPM fractions for a given smoothed throttle value.
    /// Enforces a guaranteed hysteresis band to prevent gear hunting.
    pub fn evaluate_thresholds(
        &self,
        smooth_gas: f32,
        rpm_offset_pct: f32,
        hysteresis_mult: f32,
    ) -> (f32, f32) {
        let g = smooth_gas.clamp(0.0, 1.0);
        let offset = rpm_offset_pct.clamp(-0.10, 0.10);
        let mut up = interp_curve(&self.upshift_curve, g) + offset;
        let mut down = interp_curve(&self.downshift_curve, g) + offset * 0.75;

        up = up.clamp(0.28, 0.98);
        down = down.clamp(0.14, 0.82);

        let min_gap = 0.15 * hysteresis_mult.max(0.75);
        if up - down < min_gap {
            down = (up - min_gap).max(0.12);
        }
        (up, down)
    }

    /// Evaluate upshift/downshift RPM fractions blended with the adaptive ZF ASIS aggression score.
    /// Upward-only blending ensures aggression raises/holds part-throttle & lift-off thresholds
    /// without ever dragging 100% WOT upshifts downward below the mode's WOT target.
    pub fn evaluate_thresholds_with_aggression(
        &self,
        smooth_gas: f32,
        aggression: f32,
        rpm_offset_pct: f32,
        hysteresis_mult: f32,
    ) -> (f32, f32) {
        let gas = smooth_gas.clamp(0.0, 1.0);
        let agg = aggression.clamp(0.0, 1.0);
        let shaped_gas = gas.powf(self.load_exponent);
        let shaped_agg = agg.powf(self.aggression_exponent);
        let effective_load = (shaped_gas + (shaped_agg - shaped_gas).max(0.0) * 0.55).clamp(0.0, 1.0);
        self.evaluate_thresholds(effective_load, rpm_offset_pct, hysteresis_mult)
    }

    /// Scale brake-downshift RPM target upward with driver aggression.
    pub fn effective_brake_downshift_rpm(&self, aggression: f32) -> f32 {
        (self.brake_downshift_rpm_frac + (aggression - self.aggression_range.0).max(0.0) * 0.14)
            .min(0.86)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TransmissionStyleParams {
    pub cooldown_mult: f32,
    pub decision_delay_ms: u64,
    pub hysteresis_mult: f32,
    pub kickdown_confirm_ms: u64,
    pub over_rev_delta: f32,
}

impl TransmissionStyleParams {
    pub fn for_style(style: TransmissionStyle) -> Self {
        match style {
            TransmissionStyle::ModernDct => Self {
                cooldown_mult: 0.80,
                decision_delay_ms: 0,
                hysteresis_mult: 0.95,
                kickdown_confirm_ms: 55,
                over_rev_delta: 0.0,
            },
            TransmissionStyle::SportAt => Self {
                cooldown_mult: 1.00,
                decision_delay_ms: 25,
                hysteresis_mult: 1.05,
                kickdown_confirm_ms: 80,
                over_rev_delta: -0.01,
            },
            TransmissionStyle::ClassicAt => Self {
                cooldown_mult: 1.55,
                decision_delay_ms: 75,
                hysteresis_mult: 1.25,
                kickdown_confirm_ms: 140,
                over_rev_delta: -0.03,
            },
            TransmissionStyle::RaceSequential => Self {
                cooldown_mult: 0.75,
                decision_delay_ms: 0,
                hysteresis_mult: 0.90,
                kickdown_confirm_ms: 40,
                over_rev_delta: 0.01,
            },
        }
    }

    /// Apply mode-specific Drivelogic / race overrides so Track feels razor-sharp even on
    /// `SportAt` vehicles, while Eco adds extra smoothness and hunting protection.
    pub fn for_style_and_mode(style: TransmissionStyle, mode: DriveMode) -> Self {
        let mut p = Self::for_style(style);
        match mode {
            DriveMode::Track => {
                p.decision_delay_ms = 0;
                p.cooldown_mult = p.cooldown_mult.min(0.85);
                p.over_rev_delta = p.over_rev_delta.max(0.0);
                p.hysteresis_mult = p.hysteresis_mult.max(1.00);
                p.kickdown_confirm_ms = p.kickdown_confirm_ms.min(30);
            }
            DriveMode::Sport => {
                p.decision_delay_ms = p.decision_delay_ms.min(15);
                p.over_rev_delta = p.over_rev_delta.max(0.0);
                p.hysteresis_mult = (p.hysteresis_mult * 1.12).clamp(1.05, 1.45);
                p.kickdown_confirm_ms = p.kickdown_confirm_ms.min(45);
            }
            DriveMode::Comfort | DriveMode::AutoSync | DriveMode::Manual => {
                p.hysteresis_mult = (p.hysteresis_mult * 1.22).min(1.55);
            }
            DriveMode::Eco => {
                p.decision_delay_ms = p.decision_delay_ms.max(85);
                p.hysteresis_mult = (p.hysteresis_mult * 1.40).min(1.75);
                p.kickdown_confirm_ms = p.kickdown_confirm_ms.max(140);
            }
        }
        p
    }
}

/// Resolve `DriveMode::AutoSync` against AC EVO's `performance_mode_name` string.
pub fn resolve_effective_mode(
    selected: DriveMode,
    fallback: DriveMode,
    perf_mode_name: &str,
) -> DriveMode {
    if selected != DriveMode::AutoSync {
        return selected;
    }
    let lower = perf_mode_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return sanitize_fallback(fallback);
    }
    if lower.contains("wet")
        || lower.contains("rain")
        || lower.contains("eco")
        || lower.contains("snow")
        || lower.contains("all-weather")
        || lower.contains("advanced")
    {
        DriveMode::Eco
    } else if lower.contains("corsa")
        || lower.contains("track")
        || lower.contains("race")
        || lower.contains("qual")
        || lower.contains("hotlap")
        || lower.contains("trophy")
        || lower.contains("gt")
        || lower.contains("sport+")
        || lower.contains("sport plus")
        || lower.contains("mdm")
        || lower.contains("m track")
    {
        DriveMode::Track
    } else if lower.contains("sport")
        || lower.contains("dynamic")
        || lower.contains("esc off")
        || lower.contains("performance")
    {
        DriveMode::Sport
    } else if lower.contains("strada")
        || lower.contains("normal")
        || lower.contains("comfort")
        || lower.contains("tour")
        || lower.contains("road")
        || lower.contains("street")
        || lower.contains("natural")
        || lower.contains("dry")
    {
        DriveMode::Comfort
    } else {
        sanitize_fallback(fallback)
    }
}

fn sanitize_fallback(fallback: DriveMode) -> DriveMode {
    if fallback == DriveMode::AutoSync {
        DriveMode::Comfort
    } else {
        fallback
    }
}

fn interp_curve(points: &[(f32, f32)], x: f32) -> f32 {
    if points.is_empty() {
        return 0.5;
    }
    if x <= points[0].0 {
        return points[0].1;
    }
    for w in points.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if x <= x1 {
            let span = (x1 - x0).max(1e-5);
            let t = ((x - x0) / span).clamp(0.0, 1.0);
            return y0 + (y1 - y0) * t;
        }
    }
    points[points.len() - 1].1
}
