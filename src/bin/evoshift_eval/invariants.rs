//! Invariant checks and scorecard metrics for closed-loop TCU evaluation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use evoshift_tcu::config::{CarProfile, DriveMode};
use evoshift_tcu::input::ShiftDirection;
use evoshift_tcu::tcu::car_learner::CarLearner;
use evoshift_tcu::tcu::TcuStepOutput;
use evoshift_tcu::telemetry::TelemetryFrame;

const MAX_VIOLATIONS_STORED: usize = 30;
const HUNTING_WINDOW_S: f64 = 1.0;
const KD_BOUNCE_WINDOW_S: f64 = 1.5;
const KD_BOUNCE_SHORT_WINDOW_S: f64 = 0.90;
const KD_BOUNCE_MIN_RPM_GAIN: f32 = 0.18;
const LIMITER_HANG_S: f64 = 0.15;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Violation {
    pub timestamp_s: f64,
    pub rule: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioMetrics {
    pub car_name: String,
    pub source: String,
    pub mode: DriveMode,
    pub adaptive_enabled: bool,
    pub duration_s: f64,
    pub ticks: usize,
    pub upshifts: usize,
    pub downshifts: usize,
    pub kickdowns: usize,
    pub hunting_count: usize,
    pub kickdown_bounce_count: usize,
    pub stomp_upshift_count: usize,
    pub over_rev_count: usize,
    pub limiter_hang_count: usize,
    pub phantom_slip_count: usize,
    pub profile_health_ok: bool,
    pub profile_health_issues: Vec<String>,
    pub avg_rpm_frac: f32,
    pub avg_wot_up_rpm_frac: Option<f32>,
    pub avg_kd_land_rpm_frac: Option<f32>,
    pub final_confidence: f32,
    pub violations: Vec<Violation>,
}

impl ScenarioMetrics {
    pub fn total_violations(&self) -> usize {
        self.hunting_count
            + self.kickdown_bounce_count
            + self.stomp_upshift_count
            + self.over_rev_count
            + self.limiter_hang_count
            + self.phantom_slip_count
            + self.profile_health_issues.len()
    }

    pub fn passed(&self) -> bool {
        self.hunting_count == 0
            && self.kickdown_bounce_count == 0
            && self.stomp_upshift_count == 0
            && self.over_rev_count == 0
            && self.limiter_hang_count == 0
            && self.phantom_slip_count == 0
            && self.profile_health_ok
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModeSeparationCheck {
    pub car_name: String,
    pub eco_rpm: f32,
    pub comfort_rpm: f32,
    pub sport_rpm: f32,
    pub track_rpm: f32,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalSummary {
    pub scenarios: Vec<ScenarioMetrics>,
    pub mode_checks: Vec<ModeSeparationCheck>,
    pub elapsed_s: f64,
}

/// Runtime tracker for the 6 per-tick / per-command invariants + aggregate metrics.
pub struct InvariantMonitor {
    metrics: ScenarioMetrics,
    last_shift: Option<(ShiftDirection, f64)>,
    last_kickdown: Option<(f64, f32)>,
    limiter_hang_elapsed_s: f64,
    limiter_hang_reported: bool,
    prev_slip_hold: bool,
    active_rpm_sum: f64,
    active_rpm_ticks: u64,
    wot_up_rpm_sum: f64,
    wot_up_count: u64,
    kd_land_rpm_sum: f64,
    kd_land_count: u64,
}

impl InvariantMonitor {
    pub fn new(car_name: &str, source: &str, mode: DriveMode, adaptive_enabled: bool) -> Self {
        Self {
            metrics: ScenarioMetrics {
                car_name: car_name.to_string(),
                source: source.to_string(),
                mode,
                adaptive_enabled,
                duration_s: 0.0,
                ticks: 0,
                upshifts: 0,
                downshifts: 0,
                kickdowns: 0,
                hunting_count: 0,
                kickdown_bounce_count: 0,
                stomp_upshift_count: 0,
                over_rev_count: 0,
                limiter_hang_count: 0,
                phantom_slip_count: 0,
                profile_health_ok: true,
                profile_health_issues: Vec::new(),
                avg_rpm_frac: 0.0,
                avg_wot_up_rpm_frac: None,
                avg_kd_land_rpm_frac: None,
                final_confidence: 0.0,
                violations: Vec::new(),
            },
            last_shift: None,
            last_kickdown: None,
            limiter_hang_elapsed_s: 0.0,
            limiter_hang_reported: false,
            prev_slip_hold: false,
            active_rpm_sum: 0.0,
            active_rpm_ticks: 0,
            wot_up_rpm_sum: 0.0,
            wot_up_count: 0,
            kd_land_rpm_sum: 0.0,
            kd_land_count: 0,
        }
    }

    fn push_violation(&mut self, t: f64, rule: &str, detail: String) {
        if self.metrics.violations.len() < MAX_VIOLATIONS_STORED {
            self.metrics.violations.push(Violation {
                timestamp_s: t,
                rule: rule.to_string(),
                detail,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn observe_step(
        &mut self,
        sim_t: f64,
        dt: f64,
        frame: &TelemetryFrame,
        out: &TcuStepOutput,
        true_ratios: &BTreeMap<u8, f32>,
        max_gears: u8,
        redline_rpm: u32,
        pending_shift_active: bool,
        in_active_forward_drive: bool,
    ) {
        self.metrics.duration_s += dt;
        self.metrics.ticks += 1;
        self.metrics.final_confidence = out.adaptation_confidence;

        if in_active_forward_drive && frame.gear.forward_num().is_some() && frame.speed_kmh >= 5.0 {
            self.active_rpm_sum += frame.rpm_percent.clamp(0.0, 1.05) as f64;
            self.active_rpm_ticks += 1;
        }

        // Rule 6: Phantom Wheelspin Guard
        if out.active_flags.slip_hold
            && !self.prev_slip_hold
            && frame.speed_kmh >= 100.0
            && frame.max_slip_ratio < 0.08
            && !frame.tc_in_action
            && frame.handbrake < 0.05
        {
            self.metrics.phantom_slip_count += 1;
            self.push_violation(
                sim_t,
                "PHANTOM_SLIP",
                format!(
                    "SlipGuard engaged at {:.1} km/h with slip={:.3}, gear={}",
                    frame.speed_kmh, frame.max_slip_ratio, frame.gear
                ),
            );
        }
        self.prev_slip_hold = out.active_flags.slip_hold;

        // Rule 5: WOT Rev-Limiter Hang
        let cur_fwd = frame.gear.forward_num();
        let hang_cond = in_active_forward_drive
            && cur_fwd.is_some_and(|g| g < max_gears)
            && frame.gas >= 0.90
            && frame.rpm_percent >= 0.99
            && !pending_shift_active
            && !out.active_flags.slip_hold
            && !out.active_flags.corner_hold
            && !out.active_flags.bump_hold
            && !out.active_flags.lock_hold
            && frame.max_slip_ratio < 0.15;

        if hang_cond {
            self.limiter_hang_elapsed_s += dt;
            if self.limiter_hang_elapsed_s >= LIMITER_HANG_S && !self.limiter_hang_reported {
                self.limiter_hang_reported = true;
                self.metrics.limiter_hang_count += 1;
                self.push_violation(
                    sim_t,
                    "LIMITER_HANG",
                    format!(
                        "WOT rpm={:.1}% in gear {} for {:.2}s at {:.1} km/h",
                        frame.rpm_percent * 100.0,
                        frame.gear,
                        self.limiter_hang_elapsed_s,
                        frame.speed_kmh
                    ),
                );
            }
        } else {
            self.limiter_hang_elapsed_s = 0.0;
            self.limiter_hang_reported = false;
        }

        // Shift command invariants (Rules 1-4)
        let Some(cmd) = out.command.as_ref() else {
            return;
        };

        let is_forward = cur_fwd.is_some();
        match cmd.direction {
            ShiftDirection::Up => {
                self.metrics.upshifts += 1;
                if is_forward && frame.gas >= 0.90 {
                    self.wot_up_rpm_sum += out.rpm_frac as f64;
                    self.wot_up_count += 1;
                }

                // Rule 3: Stomp Premature Upshift
                if is_forward
                    && frame.gas >= 0.85
                    && out.raw_d_gas_dt >= 1.0
                    && out.rpm_frac < 0.88
                {
                    self.metrics.stomp_upshift_count += 1;
                    self.push_violation(
                        sim_t,
                        "STOMP_UPSHIFT",
                        format!(
                            "UP from {} at {:.1}% rpm, gas={:.2}, dGas/dt={:.2}/s ({})",
                            frame.gear,
                            out.rpm_frac * 100.0,
                            frame.gas,
                            out.raw_d_gas_dt,
                            cmd.reason
                        ),
                    );
                }

                // Rule 2: Kickdown Bounce
                if is_forward && frame.gas >= 0.65 {
                    if let Some((kd_t, landing_frac)) = self.last_kickdown {
                        let since_kd = sim_t - kd_t;
                        let rpm_gain = out.rpm_frac - landing_frac;
                        if since_kd < KD_BOUNCE_WINDOW_S
                            && (since_kd < KD_BOUNCE_SHORT_WINDOW_S
                                || rpm_gain < KD_BOUNCE_MIN_RPM_GAIN)
                        {
                            self.metrics.kickdown_bounce_count += 1;
                            self.push_violation(
                                sim_t,
                                "KD_BOUNCE",
                                format!(
                                    "UP from {} {:.2}s after kickdown (land={:.1}%, now={:.1}%, gain={:+.1}%, gas={:.2})",
                                    frame.gear,
                                    since_kd,
                                    landing_frac * 100.0,
                                    out.rpm_frac * 100.0,
                                    rpm_gain * 100.0,
                                    frame.gas
                                ),
                            );
                        }
                    }
                }
            }
            ShiftDirection::Down => {
                self.metrics.downshifts += 1;

                let true_landing_frac = cur_fwd
                    .filter(|&g| g >= 2)
                    .and_then(|g| true_ratios.get(&(g - 1)).copied())
                    .map(|r_tgt| (frame.speed_kmh * r_tgt) / (redline_rpm.max(1) as f32));

                // Rule 4: Over-Rev Downshift
                if let Some(g) = cur_fwd {
                    if g >= 2 && frame.speed_kmh >= 15.0 {
                        if let Some(land_frac) = true_landing_frac {
                            if land_frac > 0.985 {
                                self.metrics.over_rev_count += 1;
                                self.push_violation(
                                    sim_t,
                                    "OVER_REV",
                                    format!(
                                        "DN {}->{} at {:.1} km/h lands at {:.1}% rpm ({})",
                                        g,
                                        g - 1,
                                        frame.speed_kmh,
                                        land_frac * 100.0,
                                        cmd.reason
                                    ),
                                );
                            }
                        }
                    }
                }

                let is_kickdown = out.active_flags.kickdown || cmd.reason.contains("Kickdown");
                if is_kickdown {
                    self.metrics.kickdowns += 1;
                    let land_est = true_landing_frac.unwrap_or((out.rpm_frac * 1.35).min(1.0));
                    self.last_kickdown = Some((sim_t, land_est));
                    self.kd_land_rpm_sum += land_est as f64;
                    self.kd_land_count += 1;
                }
            }
        }

        // Rule 1: Hunting (< 1.0s UP <-> DN)
        if is_forward {
            if let Some((prev_dir, prev_t)) = self.last_shift {
                let since_prev = sim_t - prev_t;
                let reversed = prev_dir != cmd.direction && since_prev < HUNTING_WINDOW_S;
                let hard_brake_reversal =
                    prev_dir == ShiftDirection::Up && cmd.direction == ShiftDirection::Down
                        && frame.brake >= 0.15;
                let first_gear_redline_launch = prev_dir == ShiftDirection::Down
                    && cmd.direction == ShiftDirection::Up
                    && cur_fwd == Some(1)
                    && out.rpm_frac >= 0.95
                    && frame.gas >= 0.90
                    && since_prev >= 0.70;
                if reversed && !hard_brake_reversal && !first_gear_redline_launch {
                    self.metrics.hunting_count += 1;
                    self.push_violation(
                        sim_t,
                        "HUNTING",
                        format!(
                            "{:?}->{:?} in {:.2}s at gear {} ({:.1}% rpm, gas={:.2}, brk={:.2})",
                            prev_dir,
                            cmd.direction,
                            since_prev,
                            frame.gear,
                            out.rpm_frac * 100.0,
                            frame.gas,
                            frame.brake
                        ),
                    );
                }
            }
            self.last_shift = Some((cmd.direction, sim_t));
        }
    }

    pub fn finish(mut self, profile: &CarProfile, adaptive_enabled: bool) -> ScenarioMetrics {
        if self.active_rpm_ticks > 0 {
            self.metrics.avg_rpm_frac =
                (self.active_rpm_sum / self.active_rpm_ticks as f64) as f32;
        }
        if self.wot_up_count > 0 {
            self.metrics.avg_wot_up_rpm_frac =
                Some((self.wot_up_rpm_sum / self.wot_up_count as f64) as f32);
        }
        if self.kd_land_count > 0 {
            self.metrics.avg_kd_land_rpm_frac =
                Some((self.kd_land_rpm_sum / self.kd_land_count as f64) as f32);
        }

        // Rule 7: Profile Health
        let issues = check_profile_health(profile, adaptive_enabled);
        self.metrics.profile_health_ok = issues.is_empty();
        for issue in &issues {
            self.push_violation(self.metrics.duration_s, "PROFILE_HEALTH", issue.clone());
        }
        self.metrics.profile_health_issues = issues;
        self.metrics
    }
}

/// Rule 7: Verify learned ratios are finite, sane, strictly decreasing, torque upper buckets
/// are free of fuel-cut plunges, and optimal WOT upshift fractions stay in safe bounds.
pub fn check_profile_health(profile: &CarProfile, adaptive_enabled: bool) -> Vec<String> {
    let mut issues = Vec::new();

    let mut prev: Option<(u8, f32)> = None;
    for (&gear, &ratio) in &profile.learned_ratios {
        if !ratio.is_finite() || !(5.0..=800.0).contains(&ratio) {
            issues.push(format!("Invalid learned ratio G{gear}={ratio}"));
            continue;
        }
        if let Some((pg, pr)) = prev {
            if pr <= ratio * 1.01 {
                issues.push(format!(
                    "Non-monotonic ratios G{pg}={pr:.2} <= G{gear}={ratio:.2}"
                ));
            }
        }
        prev = Some((gear, ratio));
    }

    if adaptive_enabled {
        for b in 37u8..=39u8 {
            let samples = profile.torque_curve_samples.get(&b).copied().unwrap_or(0);
            if samples < 5 {
                continue;
            }
            let Some(&val) = profile.torque_curve_nm.get(&b) else {
                continue;
            };
            if let Some((_, &prev_val)) = profile
                .torque_curve_nm
                .range(..b)
                .rev()
                .find(|(pb, _)| profile.torque_curve_samples.get(pb).copied().unwrap_or(0) >= 5)
            {
                if prev_val > 10.0 && val < prev_val * 0.60 {
                    issues.push(format!(
                        "Torque plunge in bucket {b}: {val:.1} Nm < 60% of prev {prev_val:.1} Nm"
                    ));
                }
            }
        }

        let max_g = profile.max_gears.unwrap_or(6).clamp(1, 10);
        for g in 1..max_g {
            if let Some(opt) = CarLearner::optimal_wot_upshift_frac(profile, g, 0.95) {
                if !(0.85..=0.985).contains(&opt) {
                    issues.push(format!(
                        "Out-of-bounds optimal WOT upshift G{g}: {:.1}%",
                        opt * 100.0
                    ));
                }
            }
        }
    }

    issues
}

/// Rule 8: Mode separation across ECO, COMFORT, SPORT, TRACK for the same vehicle.
pub fn check_mode_separation(
    car_name: &str,
    eco_rpm: f32,
    comfort_rpm: f32,
    sport_rpm: f32,
    track_rpm: f32,
) -> ModeSeparationCheck {
    let mut probs = Vec::new();
    if eco_rpm > comfort_rpm + 0.005 {
        probs.push(format!(
            "ECO {:.1}% > COMFORT {:.1}%",
            eco_rpm * 100.0,
            comfort_rpm * 100.0
        ));
    }
    if comfort_rpm > sport_rpm + 0.005 {
        probs.push(format!(
            "COMFORT {:.1}% > SPORT {:.1}%",
            comfort_rpm * 100.0,
            sport_rpm * 100.0
        ));
    }
    if sport_rpm > track_rpm + 0.005 {
        probs.push(format!(
            "SPORT {:.1}% > TRACK {:.1}%",
            sport_rpm * 100.0,
            track_rpm * 100.0
        ));
    }
    if track_rpm <= eco_rpm + 0.03 {
        probs.push(format!(
            "TRACK-ECO spread {:.1}% <= 3.0%",
            (track_rpm - eco_rpm) * 100.0
        ));
    }

    let passed = probs.is_empty();
    let detail = if passed {
        format!(
            "ECO {:.1}% <= COMF {:.1}% <= SPRT {:.1}% <= TRK {:.1}% (spread +{:.1}%)",
            eco_rpm * 100.0,
            comfort_rpm * 100.0,
            sport_rpm * 100.0,
            track_rpm * 100.0,
            (track_rpm - eco_rpm) * 100.0
        )
    } else {
        probs.join("; ")
    };

    ModeSeparationCheck {
        car_name: car_name.to_string(),
        eco_rpm,
        comfort_rpm,
        sport_rpm,
        track_rpm,
        passed,
        detail,
    }
}
