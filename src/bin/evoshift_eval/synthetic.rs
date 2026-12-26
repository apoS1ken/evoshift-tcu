//! Deterministic 90-second 60 Hz synthetic stress courses for 6 vehicle archetypes.

use std::collections::BTreeMap;

use evoshift_tcu::config::TransmissionStyle;
use evoshift_tcu::telemetry::{EngineType, Gear, SimStatus, TelemetryFrame};

use crate::simulator::VehicleTruth;

const DT_S: f64 = 1.0 / 60.0;
const DURATION_S: f64 = 90.0;
const TOTAL_FRAMES: usize = (DURATION_S / DT_S) as usize;

struct ArchetypeSpec {
    name: &'static str,
    max_gears: u8,
    redline_rpm: u32,
    idle_rpm: f32,
    style: TransmissionStyle,
    ratios: &'static [f32],
    peak_torque_nm: f32,
    turbo_max_bar: f32,
    torque_profile: TorqueProfile,
    disturbance_mult: f32,
    noisy_spikes: bool,
}

#[derive(Clone, Copy)]
enum TorqueProfile {
    ClassicV8,
    ModernGt,
    LowRpmTurbo,
    HighRpmNa,
    TrackSeq,
}

impl TorqueProfile {
    fn factor(self, rpm_frac: f32) -> f32 {
        let x = rpm_frac.clamp(0.10, 1.0);
        match self {
            TorqueProfile::ClassicV8 => {
                // Broad mid-range torque peaking around 55%, gentle taper above 78%.
                if x < 0.55 {
                    0.72 + (x - 0.10) / 0.45 * 0.28
                } else {
                    1.0 - (x - 0.55) / 0.45 * 0.28
                }
            }
            TorqueProfile::ModernGt => {
                if x < 0.45 {
                    0.70 + (x - 0.10) / 0.35 * 0.30
                } else if x < 0.80 {
                    1.0
                } else {
                    1.0 - (x - 0.80) / 0.20 * 0.16
                }
            }
            TorqueProfile::LowRpmTurbo => {
                // Peaks hard at 45%, tapers past 82%.
                if x < 0.45 {
                    0.55 + (x - 0.10) / 0.35 * 0.45
                } else if x < 0.72 {
                    1.0
                } else {
                    (1.0 - (x - 0.72) / 0.28 * 0.42).max(0.55)
                }
            }
            TorqueProfile::HighRpmNa => {
                // Rising torque curve peaking at 88% RPM.
                if x < 0.88 {
                    0.58 + (x - 0.10) / 0.78 * 0.42
                } else {
                    1.0 - (x - 0.88) / 0.12 * 0.08
                }
            }
            TorqueProfile::TrackSeq => {
                if x < 0.65 {
                    0.68 + (x - 0.10) / 0.55 * 0.32
                } else {
                    1.0 - (x - 0.65) / 0.35 * 0.14
                }
            }
        }
    }
}

pub fn build_all_synthetic() -> Vec<(VehicleTruth, Vec<TelemetryFrame>)> {
    let specs = [
        ArchetypeSpec {
            name: "Synth: Classic 5-Speed V8",
            max_gears: 5,
            redline_rpm: 6500,
            idle_rpm: 800.0,
            style: TransmissionStyle::ClassicAt,
            ratios: &[115.0, 68.0, 45.0, 32.0, 24.0],
            peak_torque_nm: 540.0,
            turbo_max_bar: 0.0,
            torque_profile: TorqueProfile::ClassicV8,
            disturbance_mult: 1.0,
            noisy_spikes: false,
        },
        ArchetypeSpec {
            name: "Synth: Modern 10-Speed GT",
            max_gears: 10,
            redline_rpm: 7400,
            idle_rpm: 750.0,
            style: TransmissionStyle::SportAt,
            ratios: &[160.0, 118.0, 88.0, 69.0, 55.0, 44.0, 36.0, 30.0, 25.0, 20.5],
            peak_torque_nm: 650.0,
            turbo_max_bar: 0.0,
            torque_profile: TorqueProfile::ModernGt,
            disturbance_mult: 1.0,
            noisy_spikes: false,
        },
        ArchetypeSpec {
            name: "Synth: 5500 RPM Turbo",
            max_gears: 8,
            redline_rpm: 5500,
            idle_rpm: 780.0,
            style: TransmissionStyle::SportAt,
            ratios: &[120.0, 76.0, 52.0, 39.0, 30.0, 24.0, 19.5, 16.0],
            peak_torque_nm: 720.0,
            turbo_max_bar: 1.8,
            torque_profile: TorqueProfile::LowRpmTurbo,
            disturbance_mult: 1.0,
            noisy_spikes: false,
        },
        ArchetypeSpec {
            name: "Synth: 9500 RPM NA Supercar",
            max_gears: 7,
            redline_rpm: 9500,
            idle_rpm: 950.0,
            style: TransmissionStyle::ModernDct,
            ratios: &[158.0, 102.0, 72.0, 54.0, 42.0, 34.0, 27.0],
            peak_torque_nm: 620.0,
            turbo_max_bar: 0.0,
            torque_profile: TorqueProfile::HighRpmNa,
            disturbance_mult: 1.0,
            noisy_spikes: false,
        },
        ArchetypeSpec {
            name: "Synth: RWD Track/Kerb",
            max_gears: 6,
            redline_rpm: 8400,
            idle_rpm: 900.0,
            style: TransmissionStyle::RaceSequential,
            ratios: &[130.0, 88.0, 64.0, 49.0, 38.0, 30.0],
            peak_torque_nm: 580.0,
            turbo_max_bar: 0.0,
            torque_profile: TorqueProfile::TrackSeq,
            disturbance_mult: 1.35,
            noisy_spikes: false,
        },
        ArchetypeSpec {
            name: "Synth: Noisy Sensor Stress",
            max_gears: 7,
            redline_rpm: 7800,
            idle_rpm: 850.0,
            style: TransmissionStyle::ModernDct,
            ratios: &[135.0, 86.0, 60.0, 45.0, 35.0, 28.0, 22.5],
            peak_torque_nm: 600.0,
            turbo_max_bar: 1.1,
            torque_profile: TorqueProfile::ModernGt,
            disturbance_mult: 1.15,
            noisy_spikes: true,
        },
    ];

    specs.iter().map(build_archetype).collect()
}

fn build_archetype(spec: &ArchetypeSpec) -> (VehicleTruth, Vec<TelemetryFrame>) {
    let mut gear_ratios = BTreeMap::new();
    for (i, &r) in spec.ratios.iter().enumerate() {
        gear_ratios.insert((i + 1) as u8, r);
    }

    let mut torque_curve_nm = BTreeMap::new();
    for b in 12u8..=39u8 {
        let rpm_frac = (b as f32 + 0.5) / 40.0;
        torque_curve_nm.insert(b, spec.peak_torque_nm * spec.torque_profile.factor(rpm_frac));
    }

    let truth = VehicleTruth {
        car_model: spec.name.to_string(),
        max_gears: spec.max_gears,
        redline_rpm: spec.redline_rpm,
        idle_rpm: spec.idle_rpm,
        transmission_style: spec.style,
        gear_ratios,
        torque_curve_nm,
    };

    let mut frames = Vec::with_capacity(TOTAL_FRAMES);
    let mut speed_kmh = 0.0_f32;
    let mut prev_speed_kmh = 0.0_f32;

    for i in 0..TOTAL_FRAMES {
        let t = i as f64 * DT_S;
        let (target_speed, gas, brake, lat_g, steer, pitch_rad, mut airborne, mut kerb, mut slip, mut wheel_locked) =
            course_phase(t, spec.disturbance_mult, spec.noisy_spikes, i);

        // Smooth acceleration/deceleration rate caps so speeds remain physically plausible.
        let max_accel_kmh_s = match t {
            x if x < 15.0 => 14.0,
            x if x < 25.0 => 24.0,
            x if x < 33.0 => 32.0,
            x if x < 45.0 => 18.0,
            x if x < 55.0 => 12.0,
            x if x < 63.0 => 10.0,
            x if x < 72.0 => 16.0,
            x if x < 82.0 => 22.0,
            _ => 26.0,
        };
        let delta = target_speed - speed_kmh;
        let max_step = max_accel_kmh_s * DT_S as f32;
        speed_kmh += delta.clamp(-max_step, max_step);
        speed_kmh = speed_kmh.max(0.0);

        let lon_g = ((speed_kmh - prev_speed_kmh) / 3.6 / DT_S as f32) / 9.81;
        prev_speed_kmh = speed_kmh;

        if spec.noisy_spikes {
            // Periodic single-tick sensor spikes to verify debounce/cleanliness filters.
            if i % 420 == 210 && speed_kmh > 40.0 {
                wheel_locked = true;
            }
            if i % 360 == 180 && speed_kmh > 50.0 {
                kerb = 0.90;
                airborne = 1;
            }
            if i % 500 == 250 {
                slip = 0.22;
            }
        }

        // Initial gear seed for open-loop fallback (closed-loop overrides gear & rpm).
        let gear = if speed_kmh < 1.0 && gas < 0.05 {
            Gear::Neutral
        } else {
            Gear::Forward(1)
        };
        let ratio_1 = spec.ratios[0];
        let est_rpm = (speed_kmh * ratio_1).clamp(spec.idle_rpm, spec.redline_rpm as f32);
        let rpm_frac = est_rpm / spec.redline_rpm as f32;
        let boost = if spec.turbo_max_bar > 0.0 {
            spec.turbo_max_bar * ((rpm_frac - 0.28) / 0.35).clamp(0.0, 1.0) * gas.clamp(0.0, 1.0)
        } else {
            0.0
        };

        frames.push(TelemetryFrame {
            timestamp_s: t,
            physics_packet_id: i as i32,
            graphics_packet_id: (i / 3) as i32,
            status: SimStatus::Live,
            car_model: spec.name.to_string(),
            track: "Synthetic Stress Course".to_string(),
            performance_mode_name: String::new(),
            engine_type: EngineType::InternalCombustion,
            gear,
            max_gears: spec.max_gears,
            rpms: est_rpm.round() as i32,
            current_max_rpm: spec.redline_rpm as i32,
            rpm_percent: rpm_frac,
            is_rpm_limiter_on: false,
            speed_kmh,
            gas,
            brake,
            clutch: 1.0,
            handbrake: 0.0,
            steer_angle: steer,
            lat_g,
            lon_g,
            pitch_rad,
            max_slip_ratio: slip,
            max_wheel_slip: slip * 1.15,
            tc_in_action: slip >= 0.26,
            abs_in_action: brake >= 0.85 && wheel_locked,
            esc_active: false,
            launch_active: false,
            pit_limiter_on: false,
            auto_shifter_on: false,
            assists_auto_gear: false,
            assists_auto_clutch: true,
            assists_auto_blip: true,
            ignition_on: true,
            starter_engine_on: false,
            is_engine_running: true,
            is_ai_controlled: false,
            is_in_pit_box: false,
            is_in_pit_lane: false,
            control_lock_time: 0.0,
            current_torque_nm: spec.peak_torque_nm * spec.torque_profile.factor(rpm_frac) * gas,
            current_bhp: 0,
            turbo_boost_bar: boost,
            airborne_wheels: airborne,
            kerb_vibration: kerb,
            min_wheel_load_n: if airborne > 0 { 0.0 } else { 2800.0 },
            wheel_locked,
        });
    }

    (truth, frames)
}

#[allow(clippy::type_complexity)]
fn course_phase(
    t: f64,
    dist_mult: f32,
    noisy_spikes: bool,
    tick_idx: usize,
) -> (f32, f32, f32, f32, f32, f32, u8, f32, f32, bool) {
    if t < 15.0 {
        // Phase 1: City gentle accel (0->95) + steady cruise (95 km/h)
        if t < 10.0 {
            let p = (t / 10.0) as f32;
            let gas = 0.25 + 0.10 * p;
            (95.0, gas, 0.0, 0.0, 0.0, 0.0, 0, 0.0, 0.01, false)
        } else {
            (95.0, 0.18, 0.0, 0.0, 0.0, 0.0, 0, 0.0, 0.01, false)
        }
    } else if t < 25.0 {
        // Phase 2: Highway kickdown stomp (0.18->1.00 over 0.12s), 95->220 km/h
        let dt_p = (t - 15.0) as f32;
        let gas = if dt_p < 0.12 {
            0.18 + (dt_p / 0.12) * 0.82
        } else {
            1.0
        };
        (220.0, gas, 0.0, 0.0, 0.0, 0.0, 0, 0.0, 0.03 * dist_mult, false)
    } else if t < 33.0 {
        // Phase 3: Hard braking 220->50 km/h
        (50.0, 0.0, 0.95, 0.0, 0.0, 0.0, 0, 0.0, 0.04, false)
    } else if t < 45.0 {
        // Phase 4: Fast cornering (lat_g 1.05, 50->130) + exit unwind
        let dt_p = (t - 33.0) as f32;
        if dt_p < 8.5 {
            let lat = 1.05 * dist_mult;
            (110.0, 0.45, 0.0, lat, 0.35, 0.0, 0, 0.0, 0.06 * dist_mult, false)
        } else {
            let unwind = ((dt_p - 8.5) / 1.5).clamp(0.0, 1.0);
            let lat = 1.05 * dist_mult * (1.0 - unwind);
            let steer = 0.35 * (1.0 - unwind);
            (130.0, 1.0, 0.0, lat, steer, 0.0, 0, 0.0, 0.05 * dist_mult, false)
        }
    } else if t < 55.0 {
        // Phase 5: Steep uphill
        (165.0, 0.60, 0.0, 0.0, 0.0, 0.08, 0, 0.0, 0.02, false)
    } else if t < 63.0 {
        // Phase 6: Lift-off coasting + gentle downhill
        (120.0, 0.0, 0.0, 0.0, 0.0, -0.05, 0, 0.0, 0.01, false)
    } else if t < 72.0 {
        // Phase 7: Kerb bounce & slip disturbance
        let dt_p = (t - 63.0) as f32;
        let bump = (2.0..2.20).contains(&dt_p) || (5.0..5.20).contains(&dt_p);
        let slip_burst = (3.5..3.90).contains(&dt_p);
        let airborne = if bump {
            if dt_p > 5.0 { 2 } else { 1 }
        } else {
            0
        };
        let kerb = if bump { 0.85 * dist_mult } else { 0.0 };
        let slip = if slip_burst { 0.30 * dist_mult } else { 0.03 };
        (145.0, 0.72, 0.0, 0.30 * dist_mult, 0.12, 0.0, airborne, kerb, slip, false)
    } else if t < 82.0 {
        // Phase 8: Throttle pumping + mid-speed kickdown
        let dt_p = (t - 72.0) as f32;
        let period = if noisy_spikes { 1.4 } else { 2.0 };
        let phase = dt_p % period;
        let gas = if dt_p >= 6.5 {
            1.0
        } else if phase < period * 0.25 {
            0.10
        } else if phase < period * 0.55 {
            0.95 + ((tick_idx % 3) as f32 * 0.02)
        } else if phase < period * 0.78 {
            0.05
        } else {
            0.90
        };
        let target_spd = if dt_p >= 6.5 { 195.0 } else { 135.0 };
        (target_spd, gas, 0.0, 0.0, 0.0, 0.0, 0, 0.0, 0.03, false)
    } else {
        // Phase 9: Braking with brief wheel lock down to 0 km/h
        let dt_p = (t - 82.0) as f32;
        let locked = (1.5..1.85).contains(&dt_p);
        (0.0, 0.0, 0.90, 0.0, 0.0, 0.0, 0, 0.0, if locked { 0.20 } else { 0.03 }, locked)
    }
}
