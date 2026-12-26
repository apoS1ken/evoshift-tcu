//! Comprehensive automated unit & scenario tests for EvoShift TCU.

use std::mem::size_of;

use evoshift_tcu::config::{AppConfig, CarProfile, DriveMode, InputStyle, TransmissionStyle};
use evoshift_tcu::input::ShiftDirection;
use evoshift_tcu::recorder::replay_frames;
use evoshift_tcu::tcu::safety::SafetyHoldReason;
use evoshift_tcu::tcu::{TcuEngine, TcuState};
use evoshift_tcu::telemetry::raw_structs::{
    SMEvoAssistsState, SMEvoDamageState, SMEvoElectronics, SMEvoInstrumentation, SMEvoPitInfo,
    SMEvoSessionState, SMEvoTimingState, SMEvoTyreState,
};
use evoshift_tcu::telemetry::{EngineType, Gear, SimStatus, TelemetryFrame};

fn base_frame(gear: u8, rpms: i32, speed_kmh: f32) -> TelemetryFrame {
    TelemetryFrame {
        status: SimStatus::Live,
        car_model: "porsche_911_gt3".to_string(),
        engine_type: EngineType::InternalCombustion,
        gear: Gear::Forward(gear),
        max_gears: 6,
        rpms,
        current_max_rpm: 8000,
        rpm_percent: rpms as f32 / 8000.0,
        speed_kmh,
        gas: 0.5,
        brake: 0.0,
        clutch: 1.0, // AC EVO: 1.0 = engaged (pedal released)
        ignition_on: true,
        is_engine_running: true,
        assists_auto_clutch: true,
        ..TelemetryFrame::default()
    }
}

fn step_n(
    engine: &mut TcuEngine,
    frame: &TelemetryFrame,
    config: &AppConfig,
    profile: &mut CarProfile,
    n: usize,
    dt: f64,
) -> Vec<ShiftDirection> {
    let mut cmds = Vec::new();
    for _ in 0..n {
        let out = engine.step(frame, dt, config, profile);
        if let Some(cmd) = out.command {
            cmds.push(cmd.direction);
        }
    }
    cmds
}

#[test]
fn test_struct_sizes_and_gear_mapping() {
    assert_eq!(size_of::<SMEvoTyreState>(), 256);
    assert_eq!(size_of::<SMEvoDamageState>(), 128);
    assert_eq!(size_of::<SMEvoPitInfo>(), 64);
    assert_eq!(size_of::<SMEvoElectronics>(), 128);
    assert_eq!(size_of::<SMEvoInstrumentation>(), 128);
    assert_eq!(size_of::<SMEvoSessionState>(), 256);
    assert_eq!(size_of::<SMEvoTimingState>(), 256);
    assert_eq!(size_of::<SMEvoAssistsState>(), 64);

    assert_eq!(Gear::from_acevo_raw(0), Gear::Reverse);
    assert_eq!(Gear::from_acevo_raw(1), Gear::Neutral);
    assert_eq!(Gear::from_acevo_raw(2), Gear::Forward(1));
    assert_eq!(Gear::from_acevo_raw(7), Gear::Forward(6));
}

#[test]
fn test_cornering_hold_and_emergency_bypass() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("gt3", TransmissionStyle::ModernDct);

    let mut frame = base_frame(2, 6800, 95.0);
    frame.gas = 0.7;
    frame.lat_g = 0.75; // hard cornering

    // High lateral G must block upshift at 85% RPM.
    let cmds = step_n(&mut engine, &frame, &cfg, &mut profile, 30, 0.01);
    assert!(cmds.is_empty(), "Expected upshift to be held in corner");
    assert!(engine.active_flags().corner_hold);

    // Emergency redline (99%) must bypass corner hold to avoid bouncing limiter.
    frame.rpms = 7920;
    frame.rpm_percent = 0.99;
    let out = engine.step(&frame, 0.01, &cfg, &mut profile);
    assert_eq!(out.command.map(|c| c.direction), Some(ShiftDirection::Up));

    // Reset and verify release after 0.35s exit timer.
    let mut engine2 = TcuEngine::new();
    let mut f2 = base_frame(2, 7400, 100.0);
    f2.gas = 0.7;
    f2.lat_g = 0.75;
    assert!(step_n(&mut engine2, &f2, &cfg, &mut profile, 20, 0.01).is_empty());

    f2.lat_g = 0.05;
    f2.steer_angle = 0.0;
    // Still inside 0.35s release hold at 0.15s.
    assert!(step_n(&mut engine2, &f2, &cfg, &mut profile, 15, 0.01).is_empty());
    // After >0.35s total exit time, upshift fires.
    let released = step_n(&mut engine2, &f2, &cfg, &mut profile, 30, 0.01);
    assert_eq!(released, vec![ShiftDirection::Up]);
}

#[test]
fn test_over_rev_protection_blocks_dangerous_downshift() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("gt3", TransmissionStyle::ModernDct);
    // Learned ratios: 2nd = 78 RPM/kmh, 3rd = 55 RPM/kmh
    profile.learned_ratios.insert(2, 78.0);
    profile.ratio_samples.insert(2, 50);
    profile.learned_ratios.insert(3, 55.0);
    profile.ratio_samples.insert(3, 50);

    // At 100 km/h in 3rd gear (5500 RPM -> 68.75% RPM), heavy braking asks for 2nd.
    // Predicted RPM in 2nd = 100 * 78 = 7800 (97.5% > Track 95% ceiling) -> BLOCKED!
    let mut frame = base_frame(3, 5500, 100.0);
    frame.gas = 0.0;
    frame.brake = 0.85;
    let out = engine.step(&frame, 0.02, &cfg, &mut profile);
    assert!(out.command.is_none());
    assert!(out.active_flags.over_rev_block);

    // Once car slows to 85 km/h (4675 RPM in 3rd, predicted 2nd = 6630 -> 82.9%) -> ALLOWED!
    frame.speed_kmh = 85.0;
    frame.rpms = 4675;
    frame.rpm_percent = 4675.0 / 8000.0;
    let out2 = engine.step(&frame, 0.02, &cfg, &mut profile);
    assert_eq!(out2.command.map(|c| c.direction), Some(ShiftDirection::Down));
}

#[test]
fn test_kickdown_and_keyboard_tap_filter() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        input_style: InputStyle::Keyboard,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("gt3", TransmissionStyle::SportAt); // 80ms kickdown confirm
    profile.learned_ratios.insert(3, 50.0);
    profile.learned_ratios.insert(4, 38.0);
    profile.ratio_samples.insert(3, 40);
    profile.ratio_samples.insert(4, 40);

    // Warm up steady cruise in 4th at 100 km/h (4200 RPM, gas=0.2 — above Sport's crisp downshift line).
    let mut frame = base_frame(4, 4200, 100.0);
    frame.gas = 0.2;
    assert!(step_n(&mut engine, &frame, &cfg, &mut profile, 20, 0.01).is_empty());

    // Brief 40ms full-throttle tap must NOT falsely trigger kickdown.
    frame.gas = 1.0;
    assert!(step_n(&mut engine, &frame, &cfg, &mut profile, 4, 0.01).is_empty());
    frame.gas = 0.2;
    assert!(step_n(&mut engine, &frame, &cfg, &mut profile, 10, 0.01).is_empty());

    // Sustained full-throttle stomp (> 80ms) MUST trigger kickdown (predicted 3rd = 5000 RPM, safe).
    frame.gas = 1.0;
    let cmds = step_n(&mut engine, &frame, &cfg, &mut profile, 15, 0.01);
    assert_eq!(cmds, vec![ShiftDirection::Down]);
}

#[test]
fn test_slip_hold_blocks_upshift() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("gt3", TransmissionStyle::ModernDct);

    let mut frame = base_frame(2, 7200, 80.0);
    frame.gas = 0.9;
    frame.max_slip_ratio = 0.35; // wheelspin

    let cmds = step_n(&mut engine, &frame, &cfg, &mut profile, 20, 0.01);
    assert!(cmds.is_empty(), "Expected wheelspin to block upshift");
    assert!(engine.active_flags().slip_hold);
}

#[test]
fn test_grade_logic_uphill_and_downhill() {
    let mut flat_engine = TcuEngine::new();
    let mut hill_engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("road_car", TransmissionStyle::ModernDct);

    // At gas=0.5 with upward-only ASIS blending, flat Comfort upshift = 54.0% (4320 RPM).
    // At 4500 RPM (56.25%), flat upshifts while steep uphill (+7.2% -> 61.2%) holds!
    let mut flat = base_frame(3, 4500, 85.0);
    flat.gas = 0.5;
    flat.pitch_rad = 0.0;
    let mut uphill = flat.clone();
    uphill.pitch_rad = 0.10;

    assert_eq!(
        step_n(&mut flat_engine, &flat, &cfg, &mut profile, 10, 0.01),
        vec![ShiftDirection::Up]
    );
    assert!(step_n(&mut hill_engine, &uphill, &cfg, &mut profile, 10, 0.01).is_empty());

    // Downhill coasting sets grade_hold flag.
    let mut down_engine = TcuEngine::new();
    let mut downhill = base_frame(3, 5200, 90.0);
    downhill.gas = 0.0;
    downhill.pitch_rad = -0.08;
    let out = down_engine.step(&downhill, 0.02, &cfg, &mut profile);
    assert!(out.active_flags.grade_hold);
    assert!(out.command.is_none());
}

#[test]
fn test_manual_override_and_redline_guard() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        override_duration_s: 2.0,
        override_redline_guard: true,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("gt3", TransmissionStyle::ModernDct);

    let mut frame = base_frame(3, 3500, 90.0);
    engine.step(&frame, 0.01, &cfg, &mut profile);

    // Player manually shifts down to 2nd unexpectedly.
    frame.gear = Gear::Forward(2);
    frame.rpms = 5500;
    let out = engine.step(&frame, 0.01, &cfg, &mut profile);
    assert!(matches!(out.state, TcuState::ManualOverride { .. }));

    // Normal upshift RPM (85%) should NOT override player's manual selection.
    frame.rpms = 6800;
    assert!(step_n(&mut engine, &frame, &cfg, &mut profile, 20, 0.01).is_empty());

    // Wait past override timeout -> resumes Active and upshifts automatically.
    assert_eq!(
        step_n(&mut engine, &frame, &cfg, &mut profile, 200, 0.01),
        vec![ShiftDirection::Up]
    );
}

#[test]
fn test_safety_interlocks_emit_zero_shifts() {
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("test", TransmissionStyle::ModernDct);

    let cases: Vec<(TelemetryFrame, SafetyHoldReason)> = vec![
        (
            TelemetryFrame {
                auto_shifter_on: true,
                rpms: 7900,
                ..base_frame(2, 7900, 100.0)
            },
            SafetyHoldReason::InGameAutoShiftOn,
        ),
        (
            TelemetryFrame {
                engine_type: EngineType::ElectricMotor,
                rpms: 7900,
                ..base_frame(1, 7900, 100.0)
            },
            SafetyHoldReason::ElectricVehicle,
        ),
        (
            TelemetryFrame {
                status: SimStatus::Pause,
                ..base_frame(2, 7900, 100.0)
            },
            SafetyHoldReason::NotLive(SimStatus::Pause),
        ),
        (
            TelemetryFrame {
                status: SimStatus::Replay,
                ..base_frame(2, 7900, 100.0)
            },
            SafetyHoldReason::NotLive(SimStatus::Replay),
        ),
        (
            TelemetryFrame {
                gear: Gear::Reverse,
                ..base_frame(1, 7900, 20.0)
            },
            SafetyHoldReason::InReverse,
        ),
        (
            TelemetryFrame {
                is_ai_controlled: true,
                ..base_frame(2, 7900, 100.0)
            },
            SafetyHoldReason::AiControlled,
        ),
        (
            TelemetryFrame {
                is_in_pit_box: true,
                ..base_frame(2, 7900, 0.0)
            },
            SafetyHoldReason::InPitBox,
        ),
    ];

    for (frame, expected_reason) in cases {
        let mut engine = TcuEngine::new();
        let out = engine.step(&frame, 0.02, &cfg, &mut profile);
        assert!(out.command.is_none());
        assert_eq!(out.state, TcuState::SafetyHold(expected_reason));
    }

    // Top-gear limit must never shift past max_gears.
    let mut engine = TcuEngine::new();
    let mut top = base_frame(6, 7950, 290.0);
    top.max_gears = 6;
    top.is_rpm_limiter_on = true;
    assert!(step_n(&mut engine, &top, &cfg, &mut profile, 20, 0.01).is_empty());
}

#[test]
fn test_neutral_launch_and_no_shift_to_neutral_at_stop() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig::default();
    let mut profile = CarProfile::new("road_car", TransmissionStyle::SportAt);

    let mut frame = base_frame(1, 900, 0.0);
    frame.gear = Gear::Neutral;
    frame.gas = 0.35;
    frame.brake = 0.0;

    let cmds = step_n(&mut engine, &frame, &cfg, &mut profile, 25, 0.01);
    assert_eq!(cmds, vec![ShiftDirection::Up]);

    // Stopped in 1st gear braking: must NEVER shift down into Neutral.
    let mut stop_engine = TcuEngine::new();
    let mut stopped = base_frame(1, 850, 0.0);
    stopped.gas = 0.0;
    stopped.brake = 1.0;
    assert!(step_n(&mut stop_engine, &stopped, &cfg, &mut profile, 50, 0.01).is_empty());
}

#[test]
fn test_transmission_style_pacing() {
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut dct_profile = CarProfile::new("dct", TransmissionStyle::ModernDct);
    let mut classic_profile = CarProfile::new("classic", TransmissionStyle::ClassicAt);

    let mut dct_engine = TcuEngine::new();
    let mut classic_engine = TcuEngine::new();

    let mut frame = base_frame(2, 6800, 90.0);
    frame.gas = 0.7;

    // On first tick, Modern DCT (0ms delay) fires immediately; Classic AT (75ms delay) hesitates.
    let dct_first = dct_engine.step(&frame, 0.01, &cfg, &mut dct_profile);
    let classic_first = classic_engine.step(&frame, 0.01, &cfg, &mut classic_profile);

    assert_eq!(dct_first.command.map(|c| c.direction), Some(ShiftDirection::Up));
    assert!(classic_first.command.is_none());

    // After 80ms sustained condition, Classic AT fires.
    let classic_after = step_n(&mut classic_engine, &frame, &cfg, &mut classic_profile, 10, 0.01);
    assert_eq!(classic_after, vec![ShiftDirection::Up]);
}

#[test]
fn test_synthetic_60s_lap_offline_replay() {
    let cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("porsche_911_gt3", TransmissionStyle::ModernDct);
    let ratios = [0.0, 120.0, 82.0, 60.0, 46.0, 37.0, 31.0];
    for g in 1..=6u8 {
        profile.learned_ratios.insert(g, ratios[g as usize]);
        profile.ratio_samples.insert(g, 50);
    }

    let mut frames = Vec::new();
    let dt = 0.02; // 50 Hz synthetic stream
    let mut t = 0.0_f64;
    let mut speed = 0.0_f32;
    let mut gear: u8 = 1;

    // Build a 60s lap (3000 frames): launch -> accel -> brake/corner -> apex -> exit -> climb -> brake to stop.
    for i in 0..3000 {
        let mut gas = 0.0_f32;
        let mut brake = 0.0_f32;
        let mut lat_g = 0.0_f32;
        let mut pitch = 0.0_f32;

        if t < 18.0 {
            gas = 0.92;
            speed = (speed + 0.27).min(235.0);
        } else if t < 24.0 {
            brake = 0.85;
            speed = (speed - 0.50).max(85.0);
        } else if t < 30.0 {
            gas = 0.35;
            lat_g = 0.85;
            speed = 88.0;
        } else if t < 44.0 {
            gas = 0.95;
            pitch = 0.06;
            speed = (speed + 0.22).min(210.0);
        } else if t < 50.0 {
            brake = 0.90;
            speed = (speed - 0.55).max(50.0);
        } else {
            brake = 0.70;
            speed = (speed - 0.30).max(0.0);
        }

        // Keep nominal gear roughly aligned only for RPM generation; replay overrides gear after shifts.
        for g in (1..=6u8).rev() {
            if speed * ratios[g as usize] <= 7950.0 {
                gear = g;
            }
        }
        let rpms = (speed * ratios[gear as usize]).clamp(950.0, 7950.0) as i32;

        frames.push(TelemetryFrame {
            timestamp_s: t,
            physics_packet_id: i,
            graphics_packet_id: i,
            status: SimStatus::Live,
            car_model: "porsche_911_gt3".to_string(),
            engine_type: EngineType::InternalCombustion,
            gear: Gear::Forward(gear),
            max_gears: 6,
            rpms,
            current_max_rpm: 8000,
            rpm_percent: rpms as f32 / 8000.0,
            speed_kmh: speed,
            gas,
            brake,
            lat_g,
            pitch_rad: pitch,
            ignition_on: true,
            is_engine_running: true,
            assists_auto_clutch: true,
            ..TelemetryFrame::default()
        });
        t += dt;
    }

    let report = replay_frames(&frames, &cfg, &mut profile);
    println!("Synthetic lap report: {:?}", report);
    assert!(report.upshifts >= 4, "Expected >= 4 upshifts, got {}", report.upshifts);
    assert!(report.downshifts >= 3, "Expected >= 3 downshifts, got {}", report.downshifts);
    assert_eq!(report.hunting_events, 0, "Gear hunting detected!");
    assert!(report.max_gear_commanded <= 6, "Exceeded max gears!");
}

#[test]
fn test_gear_learner_with_acevo_clutch_convention() {
    use evoshift_tcu::tcu::gear_learner::GearRatioLearner;
    let mut profile = CarProfile::new("r8", TransmissionStyle::ModernDct);

    // Engaged clutch (1.0) in 2nd gear: 5000 RPM @ 60 km/h -> learns ratio ~83.3
    let engaged = base_frame(2, 5000, 60.0);
    assert!(GearRatioLearner::observe(&engaged, 1.0, &mut profile));
    let ratio = profile.learned_ratios.get(&2).copied().expect("Expected gear 2 ratio");
    assert!((ratio - (5000.0 / 60.0)).abs() < 0.5);

    // Disengaged/pressed clutch (0.2) must NOT pollute learned ratios
    let mut pressed = base_frame(3, 6000, 60.0);
    pressed.clutch = 0.2;
    assert!(!GearRatioLearner::observe(&pressed, 1.0, &mut profile));
    assert!(!profile.learned_ratios.contains_key(&3));
}

#[test]
fn test_manual_override_through_intermediate_neutral() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        override_duration_s: 3.0,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("r8", TransmissionStyle::ModernDct);

    let mut frame = base_frame(2, 2800, 80.0);
    engine.step(&frame, 0.02, &cfg, &mut profile);

    // AC EVO passes through Neutral for ~100ms during shift 2 -> N -> 3.
    frame.gear = Gear::Neutral;
    let neutral_out = engine.step(&frame, 0.05, &cfg, &mut profile);
    assert_eq!(
        neutral_out.state,
        TcuState::Active,
        "Short intermediate Neutral must not immediately trigger ManualOverride"
    );
    let _ = engine.step(&frame, 0.05, &cfg, &mut profile);

    // Lands in 3rd gear -> MUST trigger ManualOverride cleanly ONCE.
    frame.gear = Gear::Forward(3);
    frame.rpms = 3000;
    let after = engine.step(&frame, 0.02, &cfg, &mut profile);
    assert!(matches!(after.state, TcuState::ManualOverride { .. }));
    assert_eq!(engine.log().len(), 1, "Expected exactly 1 override log entry");
}

#[test]
fn test_post_brake_and_fast_off_hold() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("giulia_gtam", TransmissionStyle::SportAt);

    // 1. Brake briefly at 110 km/h in 5th, then coast at gas=0.0 -> MUST hold gear (coast_hold=true).
    let mut f = base_frame(5, 3600, 110.0);
    f.gas = 0.0;
    f.brake = 0.65;
    step_n(&mut engine, &f, &cfg, &mut profile, 10, 0.02);

    f.brake = 0.0;
    f.gas = 0.0;
    let coast_cmds = step_n(&mut engine, &f, &cfg, &mut profile, 25, 0.02); // 0.5s after brake
    assert!(
        coast_cmds.is_empty(),
        "Expected post-brake hold to prevent premature upshift"
    );
    assert!(engine.active_flags().coast_hold);

    // 2. Fast-Off (lift from 0.95 throttle to 0.0) in 5th at 195 km/h -> MUST hold gear instead of dumping 5->6->7->8.
    let mut e2 = TcuEngine::new();
    let mut f2 = base_frame(5, 5800, 195.0);
    f2.gas = 0.95;
    step_n(&mut e2, &f2, &cfg, &mut profile, 15, 0.02);
    f2.gas = 0.0;
    let lift_cmds = step_n(&mut e2, &f2, &cfg, &mut profile, 40, 0.02); // 0.8s coast
    assert!(
        lift_cmds.is_empty(),
        "Expected Fast-Off lift-off hold to prevent rapid coasting upshifts"
    );
    assert!(e2.active_flags().coast_hold);
}

#[test]
fn test_wheelspin_blocks_even_at_redline() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("giulia_gtam", TransmissionStyle::SportAt);
    profile.learned_ratios.insert(1, 120.0);
    profile.ratio_samples.insert(1, 50);

    // At 20 km/h in 1st, expected RPM = 2400; actual = 7350 (limiter on!) -> pure wheelspin/burnout.
    let mut f = base_frame(1, 7350, 20.0);
    f.current_max_rpm = 7400;
    f.rpm_percent = 0.993;
    f.is_rpm_limiter_on = true;
    f.gas = 1.0;

    let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 30, 0.01);
    assert!(
        cmds.is_empty(),
        "Wheelspin must block upshift even at redline!"
    );
    assert!(engine.active_flags().slip_hold);
}

#[test]
fn test_drive_mode_separation_is_dramatic() {
    use evoshift_tcu::tcu::modes::ModeParams;

    let eco = ModeParams::for_mode(DriveMode::Eco);
    let comfort = ModeParams::for_mode(DriveMode::Comfort);
    let sport = ModeParams::for_mode(DriveMode::Sport);
    let track = ModeParams::for_mode(DriveMode::Track);

    let (e0, _) = eco.evaluate_thresholds(0.0, 0.0, 1.0);
    let (c0, _) = comfort.evaluate_thresholds(0.0, 0.0, 1.0);
    let (s0, _) = sport.evaluate_thresholds(0.0, 0.0, 1.0);
    let (t0, _) = track.evaluate_thresholds(0.0, 0.0, 1.0);
    assert!(e0 < c0 && c0 < s0 && s0 < t0);
    assert!(s0 - c0 >= 0.15, "Expected dramatic Sport vs Comfort lift-off separation");
    assert!(t0 - s0 >= 0.15, "Expected dramatic Track vs Sport lift-off separation");

    let (e1, _) = eco.evaluate_thresholds(1.0, 0.0, 1.0);
    let (c1, _) = comfort.evaluate_thresholds(1.0, 0.0, 1.0);
    let (s1, _) = sport.evaluate_thresholds(1.0, 0.0, 1.0);
    let (t1, _) = track.evaluate_thresholds(1.0, 0.0, 1.0);
    assert!(e1 < c1 && c1 < s1 && s1 < t1);
    let (_, _) = (e0, t0);
    let (_, _) = (e1, t1);
    let (e_mid, _) = eco.evaluate_thresholds(0.5, 0.0, 1.0);
    let (c_mid, _) = comfort.evaluate_thresholds(0.5, 0.0, 1.0);
    let (s_mid, _) = sport.evaluate_thresholds(0.5, 0.0, 1.0);
    let (t_mid, _) = track.evaluate_thresholds(0.5, 0.0, 1.0);
    assert!(e_mid < c_mid && c_mid < s_mid && s_mid < t_mid);
    assert!(s_mid - c_mid >= 0.15, "Expected dramatic Sport vs Comfort 50%-gas separation");
    assert!(s1 - c1 >= 0.04, "Expected clear Sport vs Comfort WOT separation");
}

#[test]
fn test_aggression_fast_attack_hold_and_slow_decay() {
    use evoshift_tcu::tcu::aggression::AggressionTracker;

    let mut tracker = AggressionTracker::new();
    let range = (0.05, 0.85);
    let mut f = base_frame(3, 4000, 90.0);
    f.gas = 0.0;
    f.brake = 0.0;
    f.lat_g = 0.0;

    let mut t = 0.0;
    let init = tracker.update(&f, 0.02, t, 0.0, 0.0, range);
    assert!((init - 0.05).abs() < 0.01);

    // Fast attack under WOT + cornering.
    f.gas = 1.0;
    f.lat_g = 0.85;
    for _ in 0..25 {
        t += 0.02;
        tracker.update(&f, 0.02, t, 1.0, 0.5, range);
    }
    let peak = tracker.value();
    assert!(peak >= 0.75, "Expected rapid attack, got {peak}");

    // Lift off completely: must hold steady during 2.25s hold window.
    f.gas = 0.0;
    f.lat_g = 0.0;
    for _ in 0..100 {
        t += 0.02; // 2.0s < 2.25s hold window
        tracker.update(&f, 0.02, t, 0.0, 0.0, range);
    }
    assert!(
        (tracker.value() - peak).abs() < 0.01,
        "Expected aggression to hold during brief lift-off"
    );

    // After hold expires, decay slowly (~0.14/s).
    for _ in 0..100 {
        t += 0.02; // +2.0s -> ~1.75s decay -> drop ~0.245
        tracker.update(&f, 0.02, t, 0.0, 0.0, range);
    }
    assert!(
        tracker.value() < peak && tracker.value() > 0.35,
        "Expected slow decay after hold window, got {}",
        tracker.value()
    );
}

#[test]
fn test_sport_and_track_block_zero_gas_upshift() {
    for mode in [DriveMode::Sport, DriveMode::Track] {
        let mut engine = TcuEngine::new();
        let cfg = AppConfig {
            drive_mode: mode,
            ..AppConfig::default()
        };
        let mut profile = CarProfile::new("giulia_gtam", TransmissionStyle::SportAt);

        let mut f = base_frame(4, 7600, 140.0);
        f.gas = 0.0; // coasting off-throttle at 95% RPM
        f.brake = 0.0;
        let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 60, 0.02);
        assert!(
            cmds.is_empty(),
            "Expected {:?} to block 0% gas upshift for engine braking",
            mode
        );
        assert!(engine.active_flags().zero_gas_hold);
    }
}

#[test]
fn test_overdrive_lockout_in_sport_and_track() {
    let mut profile = CarProfile::new("giulia_gtam", TransmissionStyle::SportAt);

    // Track mode at 180 km/h, 6th gear, 80% RPM must NOT upshift into 7th overdrive.
    let mut track_engine = TcuEngine::new();
    let track_cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut f = base_frame(6, 6400, 180.0);
    f.max_gears = 8;
    f.gas = 0.9;
    let cmds = step_n(&mut track_engine, &f, &track_cfg, &mut profile, 30, 0.02);
    assert!(cmds.is_empty(), "Expected Track to lock out 7th overdrive");
    assert!(track_engine.active_flags().overdrive_hold);

    // Comfort mode at 55 km/h in 6th must NOT upshift into 7th overdrive (anti-lug floor < 68 km/h).
    let mut comfort_engine = TcuEngine::new();
    let comfort_cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut fc = base_frame(6, 4000, 55.0);
    fc.max_gears = 8;
    fc.gas = 0.2;
    let c_cmds = step_n(&mut comfort_engine, &fc, &comfort_cfg, &mut profile, 30, 0.02);
    assert!(
        c_cmds.is_empty(),
        "Expected Comfort anti-lug to block 7th overdrive at 55 km/h"
    );
    assert!(comfort_engine.active_flags().overdrive_hold);
}

#[test]
fn test_asymmetric_direction_reversal_lock() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("giulia_gtam", TransmissionStyle::ModernDct);

    // 1. Trigger a brake downshift 4 -> 3.
    let mut f = base_frame(4, 2400, 90.0);
    f.gas = 0.0;
    f.brake = 0.7;
    let down = step_n(&mut engine, &f, &cfg, &mut profile, 5, 0.02);
    assert_eq!(down, vec![ShiftDirection::Down]);

    // Confirm shift into 3rd gear.
    f.gear = Gear::Forward(3);
    f.rpms = 3200;
    engine.step(&f, 0.02, &cfg, &mut profile);

    // 2. Immediately apply gentle throttle requesting upshift -> MUST be blocked by reversal lock (1.2s)!
    f.brake = 0.0;
    f.gas = 0.35;
    f.rpms = 5200;
    let blocked = step_n(&mut engine, &f, &cfg, &mut profile, 25, 0.02); // 0.5s < 1.2s
    assert!(
        blocked.is_empty(),
        "Expected reversal lock to prevent down->up hunting within 1.2s"
    );

    // 3. After reversal lock elapses (>1.2s), upshift is allowed.
    let released = step_n(&mut engine, &f, &cfg, &mut profile, 50, 0.02); // +1.0s = 1.5s total
    assert_eq!(released, vec![ShiftDirection::Up]);
}

#[test]
fn test_dynamic_manual_override_pauses_in_corner_and_counts_on_wot() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        override_duration_s: 2.0,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("giulia_gtam", TransmissionStyle::ModernDct);

    let mut f = base_frame(3, 2600, 90.0);
    f.gas = 0.3;
    engine.step(&f, 0.02, &cfg, &mut profile);

    // Player manually shifts down 3 -> 2.
    f.gear = Gear::Forward(2);
    f.rpms = 5000;
    let o1 = engine.step(&f, 0.02, &cfg, &mut profile);
    assert!(matches!(o1.state, TcuState::ManualOverride { .. }));
    let start_rem = o1.override_remaining_s;

    // Cornering (lat_g = 0.70): timer MUST stay paused!
    f.lat_g = 0.70;
    let mut out_corner = o1;
    for _ in 0..100 {
        out_corner = engine.step(&f, 0.02, &cfg, &mut profile); // 2.0s in corner
    }
    assert!(out_corner.override_paused);
    assert!(
        (out_corner.override_remaining_s - start_rem).abs() < 0.05,
        "Expected Manual Override timer to pause in corner"
    );

    // Straight WOT (gas = 1.0): once the 0.35s corner-exit hold clears, SmartTemporary MUST NOT freeze!
    f.lat_g = 0.0;
    f.gas = 1.0;
    let mut out_wot = out_corner;
    for _ in 0..25 {
        out_wot = engine.step(&f, 0.02, &cfg, &mut profile); // 0.50s > 0.35s corner exit release
    }
    assert!(!out_wot.override_paused);

    // Timer expires cleanly back to Active even under straight-line acceleration.
    f.gas = 0.6;
    f.rpms = 4200;
    let mut out_straight = out_wot;
    for _ in 0..150 {
        out_straight = engine.step(&f, 0.02, &cfg, &mut profile); // 3.0s > 2.0s
    }
    assert!(!out_straight.override_paused);
    assert_eq!(out_straight.state, TcuState::Active);
}

#[test]
fn test_recorder_downsampling_and_summary_generation() {
    use evoshift_tcu::recorder::TelemetryRecorder;
    use std::fs;

    let temp_dir = std::env::temp_dir().join("evoshift_tcu_recorder_test");
    let _ = fs::remove_dir_all(&temp_dir);

    let mut recorder = TelemetryRecorder::new();
    let jsonl_path = recorder
        .start(&temp_dir, "Alfa Romeo Giulia GTAm")
        .expect("start recorder");

    let mut engine = TcuEngine::new();
    let mut cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("Alfa Romeo Giulia GTAm", TransmissionStyle::SportAt);

    // Feed 100 ticks at 200 Hz (0.5s total) with a mode change and an upshift.
    for i in 0..100 {
        if i == 50 {
            cfg.drive_mode = DriveMode::Sport;
        }
        let mut f = base_frame(2, 6800, 95.0);
        f.car_model = "Alfa Romeo Giulia GTAm".to_string();
        f.track = "Eifel".to_string();
        f.timestamp_s = i as f64 * 0.005;
        f.gas = 1.0;
        let step = engine.step(&f, 0.005, &cfg, &mut profile);
        recorder.record_tick(&f, &step);
    }

    let (_, summary_text) = recorder.stop(Some(&profile)).expect("stop recorder");
    let summary_path = recorder
        .last_summary_path()
        .expect("summary path")
        .to_path_buf();

    let jsonl_lines = fs::read_to_string(&jsonl_path)
        .expect("read jsonl")
        .lines()
        .count();
    assert!(
        (8..=20).contains(&jsonl_lines),
        "Expected ~10-15 downsampled lines from 100 ticks, got {jsonl_lines}"
    );
    assert!(summary_path.exists());
    assert!(summary_text.contains("Alfa Romeo Giulia GTAm"));
    assert!(summary_text.contains("MODE COMFORT -> SPORT"));
    assert!(summary_text.contains("Shifts: UP"));

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_wot_not_dragged_down_by_aggression_cap() {
    use evoshift_tcu::tcu::modes::ModeParams;

    let comfort = ModeParams::for_mode(DriveMode::Comfort);
    let (c_up, _) = comfort.evaluate_thresholds_with_aggression(1.0, 0.72, 0.0, 1.0);
    assert!(
        c_up >= 0.89,
        "Comfort WOT upshift must not be dragged down by aggression cap, got {c_up}"
    );

    let eco = ModeParams::for_mode(DriveMode::Eco);
    let (e_up, _) = eco.evaluate_thresholds_with_aggression(1.0, 0.35, 0.0, 1.0);
    assert!(
        e_up >= 0.83,
        "Eco WOT upshift must not be dragged down by aggression cap, got {e_up}"
    );
}

#[test]
fn test_wot_upshift_clears_kickdown_and_avoids_over_rev_spam() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("bmw_m4_csl", TransmissionStyle::SportAt);
    profile.learned_ratios.insert(2, 77.0);
    profile.learned_ratios.insert(3, 54.9);
    profile.learned_ratios.insert(4, 42.7);
    profile.learned_ratios.insert(5, 31.9);
    for g in 2..=5u8 {
        profile.ratio_samples.insert(g, 50);
    }

    // Warm up at low throttle in 3rd gear.
    let mut f = base_frame(3, 3000, 55.0);
    f.current_max_rpm = 7250;
    f.rpm_percent = 3000.0 / 7250.0;
    f.gas = 0.2;
    step_n(&mut engine, &f, &cfg, &mut profile, 10, 0.02);

    // Sudden stomp to WOT (latches kickdown), then accelerate through 3rd -> 4th -> 5th.
    f.gas = 1.0;
    for (gear, spd) in [(3u8, 82.0f32), (3, 120.0), (4, 118.0), (4, 155.0), (5, 150.0)] {
        f.gear = Gear::Forward(gear);
        f.speed_kmh = spd;
        let ratio = profile.learned_ratios[&gear];
        f.rpms = (spd * ratio).min(7200.0) as i32;
        f.rpm_percent = f.rpms as f32 / 7250.0;
        let out = engine.step(&f, 0.05, &cfg, &mut profile);
        assert!(
            !out.active_flags.over_rev_block,
            "Unexpected false over_rev_block during WOT acceleration in gear {gear} at {spd} km/h"
        );
    }
}

#[test]
fn test_autosync_maps_sport_plus_to_track() {
    use evoshift_tcu::tcu::modes::resolve_effective_mode;

    assert_eq!(
        resolve_effective_mode(DriveMode::AutoSync, DriveMode::Comfort, "SPORT+"),
        DriveMode::Track
    );
    assert_eq!(
        resolve_effective_mode(DriveMode::AutoSync, DriveMode::Comfort, "MDM"),
        DriveMode::Track
    );
    assert_eq!(
        resolve_effective_mode(DriveMode::AutoSync, DriveMode::Comfort, "SPORT"),
        DriveMode::Sport
    );
}

#[test]
fn test_power_curve_learner_respects_sample_gate_and_bounds() {
    use evoshift_tcu::tcu::power_learner::PowerCurveLearner;

    let mut profile = CarProfile::new("mercedes-amg_gt_63", TransmissionStyle::SportAt);
    profile.learned_ratios.insert(3, 56.6);
    profile.learned_ratios.insert(4, 40.1);

    // Fewer than 40 samples: must stay inactive.
    let mut f = base_frame(3, 6200, 110.0);
    f.current_max_rpm = 7200;
    f.gas = 1.0;
    f.current_bhp = 520;
    for _ in 0..15 {
        PowerCurveLearner::observe(&f, 1.0, 7200.0, &mut profile);
    }
    assert!(PowerCurveLearner::optimal_wot_upshift_frac(&profile, 3, 0.95).is_none());

    // Populate a realistic falling turbo curve: peak at 85% (522 bhp), dropping to 480 bhp at 95%+.
    for (rpm, bhp) in [
        (5400, 495),
        (5800, 512),
        (6150, 522),
        (6550, 510),
        (6950, 480),
    ] {
        f.rpms = rpm;
        f.current_bhp = bhp;
        for _ in 0..10 {
            PowerCurveLearner::observe(&f, 1.0, 7200.0, &mut profile);
        }
    }

    let opt = PowerCurveLearner::optimal_wot_upshift_frac(&profile, 3, 0.95)
        .expect("expected optimal WOT point after >= 40 samples");
    assert!(
        (0.86..=0.98).contains(&opt) && (0.90..=0.98).contains(&opt),
        "Optimal WOT must stay safely bounded around mode target, got {opt}"
    );
}

#[test]
fn test_turbo_loaded_extends_fast_off_and_na_unaffected() {
    use evoshift_tcu::tcu::guards::{is_turbo_lag_zone, is_turbo_loaded};

    let mut turbo_profile = CarProfile::new("amg_gt_63", TransmissionStyle::SportAt);
    turbo_profile.max_boost_seen_bar = 1.3;
    let mut f = base_frame(4, 4800, 120.0);
    f.turbo_boost_bar = 0.9;
    assert!(is_turbo_loaded(&f, &turbo_profile));

    f.turbo_boost_bar = 0.1;
    f.gas = 0.9;
    f.rpms = 2800;
    assert!(is_turbo_lag_zone(&f, &turbo_profile, 0.35));

    // Naturally aspirated car (max_boost < 0.35): always inactive.
    let na_profile = CarProfile::new("r8_v10", TransmissionStyle::ModernDct);
    f.turbo_boost_bar = 0.0;
    assert!(!is_turbo_loaded(&f, &na_profile));
    assert!(!is_turbo_lag_zone(&f, &na_profile, 0.35));
}

#[test]
fn test_infer_transmission_style_archetypes() {
    use evoshift_tcu::config::infer_transmission_style;

    let fb = TransmissionStyle::ModernDct;
    assert_eq!(
        infer_transmission_style("Porsche 911 GT3 Cup", 6, 9000, fb),
        TransmissionStyle::RaceSequential
    );
    assert_eq!(
        infer_transmission_style("Audi R8 V10 Performance", 7, 8700, fb),
        TransmissionStyle::ModernDct
    );
    assert_eq!(
        infer_transmission_style("Porsche 911 Carrera", 8, 7500, fb),
        TransmissionStyle::ModernDct
    );
    assert_eq!(
        infer_transmission_style("BMW M4 CSL", 8, 7250, fb),
        TransmissionStyle::SportAt
    );
    assert_eq!(
        infer_transmission_style("Mercedes-AMG GT 63", 9, 7200, fb),
        TransmissionStyle::SportAt
    );
    assert_eq!(
        infer_transmission_style("Alfa Romeo Giulia GTAm", 8, 7400, fb),
        TransmissionStyle::SportAt
    );
    assert_eq!(
        infer_transmission_style("Classic Sedan", 5, 6500, fb),
        TransmissionStyle::ClassicAt
    );
}

#[test]
fn test_abs_and_esc_soften_downshift_threshold() {
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("bmw_m4_csl", TransmissionStyle::ModernDct);
    profile.learned_ratios.insert(3, 55.0);
    profile.learned_ratios.insert(4, 42.0);
    profile.ratio_samples.insert(3, 40);
    profile.ratio_samples.insert(4, 40);

    // At 125 km/h in 4th (5250 rpm -> 65.6%), predicted 3rd = 6875 rpm (85.9%).
    // Without ABS: Track brake downshift fires; with ABS active: over-rev ceiling drops 0.95 -> 0.89 & target softened.
    let mut normal_engine = TcuEngine::new();
    let mut abs_engine = TcuEngine::new();

    let mut f = base_frame(4, 5250, 125.0);
    f.gas = 0.0;
    f.brake = 0.85;
    let out_normal = normal_engine.step(&f, 0.02, &cfg, &mut profile);
    assert_eq!(
        out_normal.command.map(|c| c.direction),
        Some(ShiftDirection::Down)
    );

    // Straight-line ABS (lat_g = 0.0) must NOT nerf aggressive Track brake downshifts.
    f.abs_in_action = true;
    f.lat_g = 0.0;
    let out_straight_abs = abs_engine.step(&f, 0.02, &cfg, &mut profile);
    assert_eq!(
        out_straight_abs.command.map(|c| c.direction),
        Some(ShiftDirection::Down),
        "Straight-line ABS must keep Track brake downshift aggressive"
    );

    // Mid-corner ABS (lat_g = 0.65) softens aggressive brake downshift to prevent shift-lock.
    let mut corner_abs_engine = TcuEngine::new();
    f.lat_g = 0.65;
    f.rpms = 5900; // predicted 3rd = 7635 rpm -> > 93.5% Track corner-ABS ceiling
    f.speed_kmh = 138.8;
    let out_abs = corner_abs_engine.step(&f, 0.02, &cfg, &mut profile);
    assert!(
        out_abs.command.is_none(),
        "Expected mid-corner ABS intervention to soften aggressive brake downshift"
    );
}

#[test]
fn test_mid_corner_high_lat_g_prevents_shift_lock_downshift() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("bmw_m4_csl", TransmissionStyle::ModernDct);

    // Track 0% gas normal downshift is 52%, so at 48% RPM on straight it downshifts.
    // Under |lat_g| = 1.05G without braking, mid-corner guard must block shift-lock downshift.
    let mut f = base_frame(3, 3840, 75.0); // 48% RPM
    f.gas = 0.0;
    f.brake = 0.0;
    f.lat_g = 1.05;
    let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 20, 0.02);
    assert!(
        cmds.is_empty(),
        "Expected mid-corner high lat-G guard to block lift-off downshift"
    );
}

#[test]
fn test_two_stage_kickdown_soft_vs_full() {
    use evoshift_tcu::tcu::guards::{KickdownLevel, ThrottleTracker};

    let mut tracker = ThrottleTracker::new();
    let mut f = base_frame(4, 3000, 90.0);
    f.gas = 0.2;
    tracker.update(&f, 0.02, InputStyle::Auto, 1.0);

    // Passing stomp to 80% gas -> Soft kickdown.
    f.gas = 0.80;
    for _ in 0..8 {
        tracker.update(&f, 0.02, InputStyle::Auto, 1.0);
    }
    assert_eq!(tracker.kickdown_level(80), KickdownLevel::Soft);

    // Full floor stomp to 100% gas -> Full kickdown.
    f.gas = 1.0;
    for _ in 0..8 {
        tracker.update(&f, 0.02, InputStyle::Auto, 1.0);
    }
    assert_eq!(tracker.kickdown_level(80), KickdownLevel::Full);

    // Clearing soft kickdown drops Soft cleanly without affecting reset logic.
    f.gas = 0.80;
    tracker.update(&f, 0.02, InputStyle::Auto, 1.0);
    tracker.clear_soft_kickdown();
    assert_eq!(tracker.kickdown_level(80), KickdownLevel::None);
}

#[test]
fn test_audio_wav_synthesis_valid_header() {
    use evoshift_tcu::audio::{build_wav_cue, AudioCue};

    for cue in [
        AudioCue::Mode(DriveMode::Eco),
        AudioCue::Mode(DriveMode::Comfort),
        AudioCue::Mode(DriveMode::Sport),
        AudioCue::Mode(DriveMode::Track),
        AudioCue::Mode(DriveMode::Manual),
        AudioCue::Disabled,
    ] {
        let wav = build_wav_cue(cue);
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
    }
    let manual_wav = build_wav_cue(AudioCue::Mode(DriveMode::Manual));
    let track_wav = build_wav_cue(AudioCue::Mode(DriveMode::Track));
    let disabled_wav = build_wav_cue(AudioCue::Disabled);
    assert_ne!(manual_wav, track_wav);
    assert_ne!(manual_wav, disabled_wav);
}

#[test]
fn test_steam_launch_option_and_hide_hud_default() {
    use evoshift_tcu::config::{format_steam_launch_option, GamepadModeBinding, HudStyle};

    let cfg = AppConfig::default();
    assert!(cfg.hide_hud_when_disconnected);
    assert_eq!(cfg.gamepad_mode_binding, GamepadModeBinding::L3);
    assert_eq!(cfg.hotkey_cycle_mode_vk, 0x2D); // Insert
    assert_eq!(cfg.hud_style, HudStyle::AcEvoAddon);

    let legacy: AppConfig = serde_json::from_str(r#"{"enabled": true}"#).expect("legacy config");
    assert!(legacy.hide_hud_when_disconnected);
    assert_eq!(legacy.gamepad_mode_binding, GamepadModeBinding::L3);
    assert_eq!(legacy.hud_style, HudStyle::AcEvoAddon);

    let cmd = format_steam_launch_option(r"C:\Tools\EvoShift\evoshift-tcu.exe");
    assert_eq!(
        cmd,
        r#""C:\Tools\EvoShift\evoshift-tcu.exe" --minimized --auto-exit -- %command%"#
    );
}

#[test]
fn test_predictive_rpm_lead_shifts_before_redline() {
    use evoshift_tcu::tcu::guards::RpmRateTracker;

    let mut tracker = RpmRateTracker::new();
    let mut f = base_frame(1, 6800, 35.0);
    f.gas = 1.0;
    for i in 0..10 {
        f.rpms = 6800 + i * 100; // +5000 RPM/s in 1st gear at 20 ms step
        tracker.update(&f, 0.02);
    }
    let rpm_frac = f.rpms as f32 / 8000.0;
    let lead = tracker.predictive_rpm_frac(&f, 8000.0, rpm_frac, 0.095, false);
    assert!(
        lead > rpm_frac + 0.03,
        "Expected predictive lead during fast 1st-gear pull: raw={rpm_frac}, lead={lead}"
    );
}

#[test]
fn test_track_rapid_downshift_cooldown_faster_than_comfort() {
    use evoshift_tcu::tcu::modes::{ModeParams, TransmissionStyleParams};

    let track = ModeParams::for_mode(DriveMode::Track);
    let comfort = ModeParams::for_mode(DriveMode::Comfort);
    let eco = ModeParams::for_mode(DriveMode::Eco);

    assert!(track.downshift_cooldown_ms <= 85);
    assert!(track.downshift_cooldown_ms < comfort.downshift_cooldown_ms);
    assert!(eco.base_cooldown_ms >= 320);
    assert!(eco.reversal_lock_s >= 2.0);

    // Track overrides SportAt's 25ms decision delay down to 0ms.
    let sport_at_track =
        TransmissionStyleParams::for_style_and_mode(TransmissionStyle::SportAt, DriveMode::Track);
    assert_eq!(sport_at_track.decision_delay_ms, 0);
}

#[test]
fn test_eco_mode_stability_ignores_soft_kickdown() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Eco,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("amg_gt_63", TransmissionStyle::SportAt);
    profile.learned_ratios.insert(3, 56.6);
    profile.learned_ratios.insert(4, 40.1);
    profile.ratio_samples.insert(3, 40);
    profile.ratio_samples.insert(4, 40);

    let mut f = base_frame(4, 3400, 85.0);
    f.gas = 0.2;
    step_n(&mut engine, &f, &cfg, &mut profile, 10, 0.02);

    // Passing stomp to 80% gas (Soft kickdown) must NOT downshift in Eco mode.
    f.gas = 0.80;
    let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 15, 0.02);
    assert!(cmds.is_empty(), "Expected Eco to ignore soft passing kickdown");
}

#[test]
fn test_manual_override_smart_temp_does_not_freeze_on_wot() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        ..AppConfig::default() // default SmartTemporary, 5.0s
    };
    let mut profile = CarProfile::new("amg_gt_63", TransmissionStyle::SportAt);

    let mut f = base_frame(4, 3800, 120.0);
    f.gas = 0.5;
    engine.step(&f, 0.02, &cfg, &mut profile);

    // Manual downshift 4 -> 3 then stomp straight WOT.
    f.gear = Gear::Forward(3);
    f.rpms = 4900;
    f.gas = 1.0;
    let first = engine.step(&f, 0.02, &cfg, &mut profile);
    assert!(matches!(first.state, TcuState::ManualOverride { .. }));
    assert!(!first.override_paused);
    assert!((first.override_total_s - 5.0).abs() < 0.05);

    // Advance 5.2s on straight WOT (below redline): must exit ManualOverride back to Auto
    // (either Active or already executing an Auto shift with return_to_override_s: None).
    let mut out = first;
    for _ in 0..260 {
        out = engine.step(&f, 0.02, &cfg, &mut profile);
    }
    assert!(
        matches!(
            out.state,
            TcuState::Active
                | TcuState::Shifting {
                    return_to_override_s: None,
                    ..
                }
        ),
        "Expected exit back to Auto after 5.2s WOT, got {:?}",
        out.state
    );
}

#[test]
fn test_manual_override_instant_exit_and_full_stop_return() {
    use evoshift_tcu::config::ManualOverridePolicy;

    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        override_policy: ManualOverridePolicy::HoldUntilReturn,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("bmw_m4_csl", TransmissionStyle::SportAt);

    let mut f = base_frame(3, 3000, 80.0);
    engine.step(&f, 0.02, &cfg, &mut profile);

    // Enter HoldUntilReturn via manual shift.
    f.gear = Gear::Forward(2);
    f.rpms = 4200;
    let o1 = engine.step(&f, 0.02, &cfg, &mut profile);
    assert!(matches!(o1.state, TcuState::ManualOverride { .. }));
    assert!(o1.override_paused);
    assert_eq!(o1.override_total_s, 0.0);

    // 1-tap exit returns immediately to Active.
    assert!(engine.exit_manual_override(DriveMode::Comfort));
    assert_eq!(engine.state(), TcuState::Active);

    // Re-enter HoldUntilReturn, then stop completely for 1.6s in 1st gear -> auto-returns.
    f.gear = Gear::Forward(1);
    f.speed_kmh = 2.0;
    f.rpms = 900;
    let o2 = engine.step(&f, 0.02, &cfg, &mut profile);
    assert!(matches!(o2.state, TcuState::ManualOverride { .. }));
    let mut out = o2;
    for _ in 0..85 {
        out = engine.step(&f, 0.02, &cfg, &mut profile); // 1.7s > 1.5s
    }
    assert_eq!(out.state, TcuState::Active);
}

#[test]
fn test_manual_override_late_tcu_shift_no_false_trigger() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("porsche_911", TransmissionStyle::ModernDct);

    // Trigger automatic upshift 2 -> 3 at WOT.
    let mut f = base_frame(2, 7600, 90.0);
    f.gas = 1.0;
    let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 5, 0.02);
    assert_eq!(cmds, vec![ShiftDirection::Up]);

    // Game lags in Neutral past 0.55s confirm timeout.
    f.gear = Gear::Neutral;
    for _ in 0..35 {
        engine.step(&f, 0.02, &cfg, &mut profile); // 0.70s > 0.55s
    }

    // Target gear 3 finally arrives 0.2s after timeout -> MUST NOT enter ManualOverride!
    f.gear = Gear::Forward(3);
    f.rpms = 5600;
    let out = engine.step(&f, 0.02, &cfg, &mut profile);
    assert_eq!(
        out.state,
        TcuState::Active,
        "Late arrival of TCU's own target gear must not trigger Manual Override"
    );
}

#[test]
fn test_manual_override_policy_off_brief_protection() {
    use evoshift_tcu::config::ManualOverridePolicy;

    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        override_policy: ManualOverridePolicy::Off,
        override_duration_s: 12.0, // ignored under Off policy
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("bmw_m4_csl", TransmissionStyle::SportAt);

    let mut f = base_frame(3, 3500, 95.0);
    f.gas = 0.4;
    engine.step(&f, 0.02, &cfg, &mut profile);

    f.gear = Gear::Forward(2);
    f.rpms = 4900;
    let o1 = engine.step(&f, 0.02, &cfg, &mut profile);
    assert!(matches!(o1.state, TcuState::ManualOverride { .. }));
    assert!((o1.override_total_s - 1.5).abs() < 0.05);

    let mut out = o1;
    for _ in 0..85 {
        out = engine.step(&f, 0.02, &cfg, &mut profile); // 1.7s > 1.5s
    }
    assert!(
        matches!(
            out.state,
            TcuState::Active
                | TcuState::Shifting {
                    return_to_override_s: None,
                    ..
                }
        ),
        "Expected Off policy to resume Auto after 1.5s, got {:?}",
        out.state
    );
}

#[test]
fn test_airborne_and_kerb_guard_blocks_midair_shifts() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("porsche_911_gt3_rs", TransmissionStyle::RaceSequential);

    // Airborne over a crest at redline -> must block upshift.
    let mut f = base_frame(3, 7950, 160.0);
    f.gas = 1.0;
    f.airborne_wheels = 3;
    let cmds_air = step_n(&mut engine, &f, &cfg, &mut profile, 10, 0.02);
    assert!(cmds_air.is_empty(), "Airborne wheels must block upshift even at redline");
    assert!(engine.active_flags().bump_hold);

    // Heavy kerb strike at normal downshift RPM -> must block downshift.
    let mut kerb_engine = TcuEngine::new();
    let mut fk = base_frame(4, 3800, 120.0);
    fk.gas = 0.0;
    fk.brake = 0.0;
    fk.kerb_vibration = 0.55;
    let cmds_kerb = step_n(&mut kerb_engine, &fk, &cfg, &mut profile, 8, 0.02);
    assert!(cmds_kerb.is_empty(), "Heavy kerb vibration must hold gear");
    assert!(kerb_engine.active_flags().bump_hold);
}

#[test]
fn test_hid_button_binding_match_and_backward_compat_jsonl() {
    use evoshift_tcu::config::HidButtonBinding;
    use evoshift_tcu::input::raw_hid::{friendly_vendor_name, HidButtonEvent, RawHidMonitor};

    let binding = HidButtonBinding {
        vendor_id: 0x346E,
        product_id: 0x0002,
        button_usage: 14,
        device_label: friendly_vendor_name(0x346E, 0x0002),
    };
    assert_eq!(binding.display_label(), "Moza · Btn 14");

    let match_ev = HidButtonEvent {
        vendor_id: 0x346E,
        product_id: 0x0002,
        button_usage: 14,
        device_label: "Moza".to_string(),
    };
    let other_ev = HidButtonEvent {
        vendor_id: 0x346E,
        product_id: 0x0002,
        button_usage: 15,
        device_label: "Moza".to_string(),
    };
    assert!(RawHidMonitor::matches_binding(&match_ev, &binding));
    assert!(!RawHidMonitor::matches_binding(&other_ev, &binding));

    // Legacy JSONL frame without v0.6.0 airborne/kerb fields must deserialize cleanly.
    let mut val = serde_json::to_value(base_frame(3, 4000, 90.0)).expect("serialize");
    let obj = val.as_object_mut().unwrap();
    obj.remove("airborne_wheels");
    obj.remove("kerb_vibration");
    obj.remove("min_wheel_load_n");
    let parsed: TelemetryFrame = serde_json::from_value(val).expect("legacy frame deserialize");
    assert_eq!(parsed.airborne_wheels, 0);
    assert_eq!(parsed.kerb_vibration, 0.0);
    assert_eq!(parsed.min_wheel_load_n, 0.0);
}

#[test]
fn test_manual_mode_emits_zero_shifts_and_cycles_cleanly() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Manual,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("mazda_mx5_manual", TransmissionStyle::ClassicAt);

    // High RPM redline, low RPM stall, and WOT kickdown must emit ZERO shifts in MANUAL mode.
    for (gear, rpm, speed, gas) in [
        (1, 7950, 55.0, 1.0),
        (5, 950, 32.0, 0.0),
        (4, 2800, 90.0, 1.0),
    ] {
        let mut f = base_frame(gear, rpm, speed);
        f.gas = gas;
        f.current_max_rpm = 8000;
        let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 20, 0.02);
        assert!(
            cmds.is_empty(),
            "Manual mode must never auto-shift (gear={gear}, rpm={rpm})"
        );
        assert_eq!(engine.state(), TcuState::ManualMode);
    }

    // Switching back to Comfort enters Active cleanly without false Manual Override.
    let auto_cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut f = base_frame(3, 3500, 80.0);
    f.current_max_rpm = 8000;
    let out = engine.step(&f, 0.02, &auto_cfg, &mut profile);
    assert_eq!(out.state, TcuState::Active);

    // Cycle order with and without Manual.
    assert_eq!(DriveMode::Track.cycle_next_with_manual(true), DriveMode::Manual);
    assert_eq!(DriveMode::Manual.cycle_next_with_manual(true), DriveMode::Eco);
    assert_eq!(DriveMode::Track.cycle_next_with_manual(false), DriveMode::Eco);
}

#[test]
fn test_car_learner_wheel_force_crossover_per_gear_turbo_vs_na() {
    use evoshift_tcu::tcu::car_learner::CarLearner;

    // Audi RS 6 Avant twin-turbo curve (real recorded curve shape: peaks ~678 Nm @ 4500 RPM, drops @ 6500 RPM).
    let mut turbo = CarProfile::new("audi_rs_6_avant", TransmissionStyle::ModernDct);
    turbo.learned_ratios.insert(1, 110.8);
    turbo.learned_ratios.insert(2, 73.1);
    turbo.learned_ratios.insert(3, 48.2);
    turbo.learned_ratios.insert(4, 38.9);
    turbo.learned_ratios.insert(5, 30.3);
    turbo.learned_ratios.insert(6, 23.6);
    for (rpm, torque, boost) in [
        (3000, 583.0, 0.97),
        (3500, 629.0, 1.08),
        (4000, 658.0, 1.17),
        (4500, 678.0, 1.28),
        (5000, 645.0, 1.24),
        (5500, 611.0, 1.19),
        (6000, 555.0, 1.07),
        (6500, 495.0, 0.97),
        (6850, 450.0, 0.90),
    ] {
        let mut f = base_frame(3, rpm, rpm as f32 / 48.2);
        f.current_max_rpm = 7050;
        f.gas = 1.0;
        f.current_torque_nm = torque;
        f.turbo_boost_bar = boost;
        for _ in 0..16 {
            CarLearner::observe(&f, 1.0, 7050.0, 0.0, false, &mut turbo);
        }
    }

    let opt_turbo = CarLearner::optimal_wot_upshift_frac(&turbo, 3, 0.98)
        .expect("expected turbo optimal WOT shift point");

    // Climbing NA V10 curve (keeps pulling strong all the way to redline).
    let mut na = CarProfile::new("audi_r8_v10", TransmissionStyle::ModernDct);
    na.learned_ratios.insert(3, 55.0);
    na.learned_ratios.insert(4, 42.0);
    for (rpm, torque) in [
        (4500, 460.0),
        (5200, 490.0),
        (6000, 520.0),
        (6800, 540.0),
        (7500, 545.0),
        (8000, 535.0),
        (8350, 525.0),
    ] {
        let mut f = base_frame(3, rpm, rpm as f32 / 55.0);
        f.current_max_rpm = 8700;
        f.gas = 1.0;
        f.current_torque_nm = torque;
        f.turbo_boost_bar = 0.0;
        for _ in 0..16 {
            CarLearner::observe(&f, 1.0, 8700.0, 0.0, false, &mut na);
        }
    }

    let opt_na = CarLearner::optimal_wot_upshift_frac(&na, 3, 0.98)
        .expect("expected NA optimal WOT shift point");

    assert!(
        opt_turbo < opt_na,
        "Falling twin-turbo ({opt_turbo:.3}) should shift earlier than climbing NA V10 ({opt_na:.3})"
    );
    assert!(
        (0.84..=0.96).contains(&opt_turbo),
        "Turbo opt out of expected range: {opt_turbo:.3}"
    );
    assert!(
        opt_na >= 0.95,
        "NA V10 opt should stay near redline, got {opt_na:.3}"
    );
}

#[test]
fn test_car_learner_idle_spool_grip_and_shift_latency_adaptation() {
    use evoshift_tcu::tcu::car_learner::CarLearner;

    let mut profile = CarProfile::new("gt3_turbo", TransmissionStyle::RaceSequential);
    profile.max_boost_seen_bar = 1.2;

    // 1. Idle RPM learning (>= 150 samples for 200 Hz quality gate).
    let mut idle_f = base_frame(1, 1100, 0.0);
    idle_f.speed_kmh = 0.0;
    idle_f.gas = 0.0;
    idle_f.current_max_rpm = 7500;
    for _ in 0..200 {
        CarLearner::observe(&idle_f, 2.0, 7500.0, 0.0, false, &mut profile);
    }
    assert!(profile.learned_idle_rpm.is_some());

    // 2. High-grip lateral & brake envelope learning (airborne frames ignored!).
    let mut corner_f = base_frame(3, 5500, 140.0);
    corner_f.lat_g = 1.90;
    for _ in 0..1000 {
        CarLearner::observe(&corner_f, 1.0, 7500.0, 0.0, false, &mut profile);
    }
    let mut airborne_f = corner_f.clone();
    airborne_f.lat_g = 3.10;
    CarLearner::observe(&airborne_f, 1.0, 7500.0, 0.0, true, &mut profile);
    assert!(profile.learned_peak_lat_g.unwrap() < 2.20);

    let mut brake_f = base_frame(4, 6000, 180.0);
    brake_f.brake = 0.95;
    for _ in 0..400 {
        CarLearner::observe(&brake_f, 1.0, 7500.0, 1.65, false, &mut profile);
    }

    // 3. Shift latency learning (fast 80ms DCT vs slow 240ms classic AT).
    for _ in 0..12 {
        CarLearner::observe_shift_duration(80.0, &mut profile);
    }
    let fast_adapt = CarLearner::compute_adaptation(&profile, DriveMode::Track, 7500.0);
    assert!(fast_adapt.corner_lat_g_scale > 1.30);
    assert!(fast_adapt.hard_brake_decel_threshold > 1.05);
    assert!(fast_adapt.anti_lug_rpm_frac > 0.19);
    assert!(fast_adapt.upshift_lead_s >= 0.055 && fast_adapt.upshift_lead_s <= 0.070);

    let mut slow = CarProfile::new("classic_at", TransmissionStyle::ClassicAt);
    for _ in 0..12 {
        CarLearner::observe_shift_duration(240.0, &mut slow);
    }
    let slow_adapt = CarLearner::compute_adaptation(&slow, DriveMode::Track, 6500.0);
    assert!(slow_adapt.upshift_lead_s > fast_adapt.upshift_lead_s);
    assert!(slow_adapt.confirm_timeout_s > fast_adapt.confirm_timeout_s);
}

#[test]
fn test_printable_chat_vk_and_f13_f24_names() {
    use evoshift_tcu::input::{is_printable_chat_vk, vk_to_name};

    assert!(is_printable_chat_vk(0x58)); // 'X'
    assert!(is_printable_chat_vk(0x5A)); // 'Z'
    assert!(is_printable_chat_vk(0x31)); // '1'
    assert!(is_printable_chat_vk(0x20)); // Space

    assert!(!is_printable_chat_vk(0x21)); // PgUp
    assert!(!is_printable_chat_vk(0x22)); // PgDn
    assert!(!is_printable_chat_vk(0x7C)); // F13
    assert!(!is_printable_chat_vk(0x7D)); // F14
    assert!(!is_printable_chat_vk(0x87)); // F24
    assert!(!is_printable_chat_vk(0x2D)); // Insert

    assert_eq!(vk_to_name(0x7C), "F13");
    assert_eq!(vk_to_name(0x7D), "F14");
    assert_eq!(vk_to_name(0x87), "F24");
}

#[test]
fn test_no_phantom_over_rev_block_after_wot_upshift() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("audi_rs_6_avant", TransmissionStyle::ModernDct);
    profile.learned_ratios.insert(1, 110.8);
    profile.ratio_samples.insert(1, 50);
    profile.learned_ratios.insert(2, 73.1);
    profile.ratio_samples.insert(2, 50);

    // WOT upshift 1 -> 2.
    let mut f1 = base_frame(1, 6950, 62.7);
    f1.current_max_rpm = 7050;
    f1.gas = 1.0;
    let out1 = engine.step(&f1, 0.02, &cfg, &mut profile);
    assert!(
        matches!(out1.command.as_ref().map(|c| c.direction), Some(ShiftDirection::Up)),
        "expected WOT upshift from 1 -> 2"
    );

    // Confirm shift into 2nd right at 65% RPM with NO braking -> must NOT emit phantom over_rev_block.
    let mut f2 = base_frame(2, 4600, 63.0);
    f2.current_max_rpm = 7050;
    f2.gas = 1.0;
    f2.brake = 0.0;
    let out2 = engine.step(&f2, 0.05, &cfg, &mut profile);
    assert_eq!(out2.state, TcuState::Active);

    // Next few ticks in 2nd gear right after upshift must remain clean (no over_rev_block).
    for _ in 0..5 {
        let o = engine.step(&f2, 0.02, &cfg, &mut profile);
        assert!(
            !o.active_flags.over_rev_block,
            "must not emit phantom over-rev block right after WOT upshift"
        );
    }
}

#[test]
fn test_hud_show_adaptation_default_and_confidence_progression() {
    use evoshift_tcu::tcu::car_learner::CarLearner;

    let cfg = AppConfig::default();
    assert!(cfg.hud_show_adaptation);

    let mut engine = TcuEngine::new();
    let mut profile = CarProfile::new("adapt_hud_car", TransmissionStyle::ModernDct);
    let mut f = base_frame(3, 4500, 100.0);
    f.current_max_rpm = 7500;
    let out_cold = engine.step(&f, 0.02, &cfg, &mut profile);
    assert!(out_cold.adaptation_confidence < 0.20);

    // Populate ratios, idle, torque curve (broad mid+upper), shift latency, and grip envelope.
    for g in 1..=6u8 {
        profile.learned_ratios.insert(g, 120.0 / g as f32);
        profile.ratio_samples.insert(g, 120);
    }
    profile.learned_idle_rpm = Some(900.0);
    profile.idle_samples = 220;
    for b in 18..=36u8 {
        profile.torque_curve_nm.insert(b, 500.0);
        profile.torque_curve_samples.insert(b, 25);
    }
    for _ in 0..12 {
        CarLearner::observe_shift_duration(95.0, &mut profile);
    }
    profile.learned_peak_lat_g = Some(1.30);
    profile.lat_g_samples = 900;
    profile.learned_peak_brake_g = Some(1.25);
    profile.brake_g_samples = 350;

    let out_warm = engine.step(&f, 0.02, &cfg, &mut profile);
    assert!(
        out_warm.adaptation_confidence >= 0.70,
        "expected calibrated confidence >= 0.70, got {:.2}",
        out_warm.adaptation_confidence
    );
}

#[test]
fn test_car_learner_flat_torque_plateau_picks_onset() {
    use evoshift_tcu::tcu::car_learner::CarLearner;

    // Alpine A110 S style flat 337.4 Nm torque plateau across buckets 26..=36 (65%..92.5% RPM).
    let mut profile = CarProfile::new("alpine_a110_s", TransmissionStyle::ModernDct);
    for b in 26..=36u8 {
        let rpm_frac = (b as f32 + 0.5) / 40.0;
        let rpm = (rpm_frac * 6900.0) as i32;
        let mut f = base_frame(3, rpm, rpm as f32 / 53.9);
        f.current_max_rpm = 6900;
        f.gas = 1.0;
        f.current_torque_nm = 337.4;
        f.turbo_boost_bar = 1.1;
        for _ in 0..10 {
            CarLearner::observe(&f, 1.0, 6900.0, 0.0, false, &mut profile);
        }
    }

    let onset = profile
        .learned_peak_torque_rpm_frac
        .expect("expected torque plateau onset");
    assert!(
        onset <= 0.68,
        "Flat turbo plateau should report onset (~0.66), NOT end of plateau, got {onset:.4}"
    );
}

#[test]
fn test_car_learner_sustained_gates_and_slow_grip_decay() {
    use evoshift_tcu::tcu::car_learner::CarLearnerState;

    let mut state = CarLearnerState::new();
    let mut profile = CarProfile::new("sustained_test_car", TransmissionStyle::ModernDct);

    // 1. A 0.10 s WOT blip (5 ticks @ 20 ms) must NOT populate torque_curve_nm.
    let mut wot = base_frame(3, 5000, 100.0);
    wot.current_max_rpm = 7500;
    wot.gas = 1.0;
    wot.current_torque_nm = 400.0;
    for _ in 0..5 {
        state.observe_tick(&wot, 0.02, 1.0, 7500.0, 0.0, false, &mut profile);
    }
    assert!(
        profile.torque_curve_nm.is_empty(),
        "0.10s WOT blip must be rejected by 0.25s sustained gate"
    );

    // Continuing past 0.25 s MUST start recording.
    for _ in 0..15 {
        state.observe_tick(&wot, 0.02, 1.0, 7500.0, 0.0, false, &mut profile);
    }
    assert!(!profile.torque_curve_nm.is_empty());

    // 2. A 0.10 s 2.8 G lateral spike must NOT inflate learned_peak_lat_g.
    let mut bump = base_frame(3, 5000, 120.0);
    bump.lat_g = 2.80;
    for _ in 0..5 {
        state.observe_tick(&bump, 0.02, 1.0, 7500.0, 0.0, false, &mut profile);
    }
    assert!(
        profile.learned_peak_lat_g.is_none(),
        "0.10s lateral spike must be ignored by 0.25s sustained gate"
    );

    // 3. Seed peak grip at 1.80 G, then corner mildly at 0.50 G for 3.0 s -> must NOT melt below 1.65 G.
    profile.learned_peak_lat_g = Some(1.80);
    profile.lat_g_samples = 500;
    let mut mild = base_frame(4, 4000, 110.0);
    mild.lat_g = 0.50;
    for _ in 0..150 {
        state.observe_tick(&mild, 0.02, 1.0, 7500.0, 0.0, false, &mut profile);
    }
    assert!(
        profile.learned_peak_lat_g.unwrap() >= 1.65,
        "Mild 3s cornering must not melt peak grip below 1.65G, got {:.3}",
        profile.learned_peak_lat_g.unwrap()
    );
}

#[test]
fn test_car_learner_breadth_confidence_blocks_premature_calibration() {
    use evoshift_tcu::tcu::car_learner::CarLearner;

    let mut profile = CarProfile::new("narrow_sample_car", TransmissionStyle::ModernDct);
    profile.learned_ratios.insert(3, 50.0);
    profile.ratio_samples.insert(3, 1000);
    profile.torque_curve_nm.insert(32, 420.0);
    profile.torque_curve_samples.insert(32, 1000);
    profile.torque_curve_nm.insert(33, 418.0);
    profile.torque_curve_samples.insert(33, 1000);
    profile.idle_samples = 200;
    profile.learned_idle_rpm = Some(900.0);

    let adapt = CarLearner::compute_adaptation(&profile, DriveMode::Sport, 7500.0);
    assert!(
        adapt.confidence < 0.70,
        "High tick count in only 2 RPM buckets + 1 gear must NOT reach 70% calibrated, got {:.2}",
        adapt.confidence
    );
}

#[test]
fn test_full_kickdown_lands_near_redline_in_optimal_gear() {
    // 1. Sport mode: dropping 4 -> 3 at 100 km/h with ratio_3 = 70.0 lands at 87.5% RPM
    //    (clean 8.5% pulling headroom below 96% WOT upshift) -> MUST fire.
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("bmw_m3", TransmissionStyle::ModernDct);
    profile.learned_ratios.insert(3, 70.0);
    profile.ratio_samples.insert(3, 120);
    profile.learned_ratios.insert(4, 48.0);
    profile.ratio_samples.insert(4, 120);

    let mut f = base_frame(4, 4800, 100.0);
    f.current_max_rpm = 8000;
    f.gas = 0.2;
    assert!(step_n(&mut engine, &f, &cfg, &mut profile, 10, 0.02).is_empty());

    f.gas = 1.0;
    let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 10, 0.02);
    assert_eq!(
        cmds,
        vec![ShiftDirection::Down],
        "Full kickdown in Sport should land at 87.5% RPM with clean pull headroom"
    );

    // 2. Sport mode: ratio_3 = 75.2 lands at 94.0% RPM (only 2% below 96% WOT upshift -> bounce)
    //    MUST be blocked by the coupled headroom cap.
    let mut bounce_engine = TcuEngine::new();
    profile.learned_ratios.insert(3, 75.2);
    let mut f_tight = base_frame(4, 4800, 100.0);
    f_tight.current_max_rpm = 8000;
    f_tight.gas = 0.2;
    step_n(&mut bounce_engine, &f_tight, &cfg, &mut profile, 10, 0.02);
    f_tight.gas = 1.0;
    let tight_blocked = step_n(&mut bounce_engine, &f_tight, &cfg, &mut profile, 10, 0.02);
    assert!(
        tight_blocked.is_empty(),
        "Full kickdown landing at 94.0% RPM (< 8% headroom below WOT upshift) must be blocked"
    );

    // 3. Track mode: dropping into 97.5% RPM (> 95.8% safety ceiling) MUST still be blocked!
    let mut track_engine = TcuEngine::new();
    let track_cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    profile.learned_ratios.insert(3, 78.0);
    let mut f_over = base_frame(4, 4800, 100.0);
    f_over.current_max_rpm = 8000;
    f_over.gas = 0.2;
    step_n(&mut track_engine, &f_over, &track_cfg, &mut profile, 10, 0.02);
    f_over.gas = 1.0;
    let blocked = step_n(&mut track_engine, &f_over, &track_cfg, &mut profile, 10, 0.02);
    assert!(
        blocked.is_empty(),
        "Full kickdown landing at 97.5% RPM must still be blocked by over-rev ceiling"
    );
}

#[test]
fn test_normal_downshift_dwell_prevents_brief_jitter_hunting() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("road_car", TransmissionStyle::ModernDct);

    // Brief 40 ms dip (2 ticks @ 20 ms) below Comfort downshift threshold (~21%) must NOT shift.
    let mut f = base_frame(4, 1500, 50.0);
    f.current_max_rpm = 8000;
    f.gas = 0.1;
    let jitter = step_n(&mut engine, &f, &cfg, &mut profile, 2, 0.02);
    assert!(
        jitter.is_empty(),
        "Brief 40ms low-RPM jitter must be filtered by normal downshift dwell"
    );

    // Sustained low RPM (>= 140 ms) MUST downshift cleanly.
    let sustained = step_n(&mut engine, &f, &cfg, &mut profile, 10, 0.02);
    assert_eq!(sustained, vec![ShiftDirection::Down]);
}

#[test]
fn test_nonlinear_load_and_aggression_shaping_by_mode() {
    use evoshift_tcu::tcu::modes::ModeParams;

    let eco = ModeParams::for_mode(DriveMode::Eco);
    let comfort = ModeParams::for_mode(DriveMode::Comfort);
    let sport = ModeParams::for_mode(DriveMode::Sport);
    let track = ModeParams::for_mode(DriveMode::Track);

    // At 40% throttle + 60% aggression, Eco/Comfort stay much calmer than Sport/Track.
    let (eco_up, _) = eco.evaluate_thresholds_with_aggression(0.40, 0.60, 0.0, 1.0);
    let (comf_up, _) = comfort.evaluate_thresholds_with_aggression(0.40, 0.60, 0.0, 1.0);
    let (sport_up, _) = sport.evaluate_thresholds_with_aggression(0.40, 0.60, 0.0, 1.0);
    let (track_up, _) = track.evaluate_thresholds_with_aggression(0.40, 0.60, 0.0, 1.0);
    assert!(eco_up < comf_up && comf_up < sport_up && sport_up < track_up);

    // At 100% WOT, 1.0^exp == 1.0 so WOT upshift RPM is completely preserved.
    let (sport_wot, _) = sport.evaluate_thresholds_with_aggression(1.0, 1.0, 0.0, 1.0);
    let (track_wot, _) = track.evaluate_thresholds_with_aggression(1.0, 1.0, 0.0, 1.0);
    assert!((sport_wot - 0.96).abs() < 0.001);
    assert!((track_wot - 0.98).abs() < 0.001);
}

#[test]
fn test_gentle_liftoff_decays_faster_than_fast_off_in_comfort() {
    use evoshift_tcu::tcu::aggression::AggressionTracker;

    let range = (0.05, 0.72);
    let mut gentle = AggressionTracker::new();
    let mut fast = AggressionTracker::new();
    let mut f = base_frame(4, 4800, 120.0);
    f.gas = 0.85;
    let mut t = 0.0;
    for _ in 0..30 {
        t += 0.02;
        gentle.update_for_mode(&f, 0.02, t, 0.85, 0.0, 0.0, range, DriveMode::Comfort, false);
        fast.update_for_mode(&f, 0.02, t, 0.85, 0.0, 0.0, range, DriveMode::Comfort, false);
    }

    // Release throttle for 1.5 s: gentle lift-off decays noticeably below fast-off.
    f.gas = 0.0;
    for _ in 0..75 {
        t += 0.02;
        gentle.update_for_mode(&f, 0.02, t, 0.0, -0.5, 0.0, range, DriveMode::Comfort, false);
        fast.update_for_mode(&f, 0.02, t, 0.0, -3.0, 0.0, range, DriveMode::Comfort, true);
    }
    assert!(
        gentle.value() < fast.value() - 0.10,
        "Gentle lift-off ({:.2}) should decay faster than Fast-Off ({:.2}) in Comfort",
        gentle.value(),
        fast.value()
    );
}

#[test]
fn test_low_speed_calm_cap_in_eco_and_comfort() {
    use evoshift_tcu::tcu::aggression::AggressionTracker;

    let mut tracker = AggressionTracker::new();
    let mut f = base_frame(1, 2200, 15.0);
    f.gas = 0.45;
    let mut t = 0.0;
    for _ in 0..40 {
        t += 0.02;
        tracker.update_for_mode(&f, 0.02, t, 0.45, 2.5, 0.0, (0.05, 0.72), DriveMode::Comfort, false);
    }
    assert!(
        tracker.value() <= 0.31,
        "Low-speed Comfort crawl must cap aggression <= 0.30, got {:.2}",
        tracker.value()
    );
}

#[test]
fn test_brake_rate_anticipation_triggers_early_downshift() {
    use evoshift_tcu::tcu::guards::BrakeRateTracker;

    let mut brk = BrakeRateTracker::new();
    let mut f = base_frame(5, 5200, 160.0);
    f.brake = 0.0;
    let (_, p0) = brk.update(&f, 0.02, 0.02);
    assert!(!p0);

    // Rapid stab: 0.0 -> 0.45 in 0.05 s (dBrake/dt = 9.0 /s).
    f.brake = 0.45;
    let (rate, panic) = brk.update(&f, 0.05, 0.07);
    assert!(rate >= 3.2);
    assert!(panic, "Rapid threshold brake stab must trigger panic anticipation");
}

#[test]
fn test_wheel_lock_guard_blocks_braking_downshift() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("classic_rwd", TransmissionStyle::ClassicAt);
    profile.learned_ratios.insert(3, 55.0);
    profile.learned_ratios.insert(4, 40.0);
    profile.ratio_samples.insert(3, 100);
    profile.ratio_samples.insert(4, 100);

    let mut f = base_frame(4, 4000, 100.0);
    f.current_max_rpm = 8000;
    f.gas = 0.0;
    f.brake = 0.90;
    f.wheel_locked = true;
    let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 10, 0.02);
    assert!(cmds.is_empty(), "Wheel lockup must block braking downshift");
    assert!(engine.active_flags().lock_hold);
}

#[test]
fn test_steering_unwind_releases_corner_hold_early() {
    use evoshift_tcu::tcu::guards::CornerHoldGuard;

    let mut guard = CornerHoldGuard::new();
    let mut f = base_frame(3, 5500, 120.0);
    f.steer_angle = 0.45;
    f.lat_g = 0.70;
    assert!(guard.update_with_unwind(&f, 0.02, 0.62, 0.32, 1.0, 0.0));

    // Driver unwinds steering rapidly while applying exit throttle -> releases immediately.
    f.steer_angle = 0.30;
    f.lat_g = 0.55;
    f.gas = 0.65;
    assert!(
        !guard.update_with_unwind(&f, 0.02, 0.62, 0.32, 1.0, 1.0),
        "Steering unwind + throttle should immediately release CornerHold"
    );
}

#[test]
fn test_top_gear_drag_guard_stops_highway_hunting() {
    use evoshift_tcu::tcu::guards::TopGearDragGuard;

    let mut guard = TopGearDragGuard::new();
    // Upshift into 8th, then load-downshift back to 7th within 3 s with no braking.
    guard.notify_shift(ShiftDirection::Up, 8, 8, 0.0, 10.0);
    guard.notify_shift(ShiftDirection::Down, 7, 8, 0.0, 13.0);

    let mut f = base_frame(7, 4500, 160.0);
    f.gas = 0.75;
    let (suppressed, _) = guard.update(&f, 0.02, 14.0, 8, 0.56, false);
    assert!(suppressed, "Rapid 8->7 load reversal must suppress 8th temporarily");

    // Stalling WOT acceleration in 8th gear triggers drag downshift request.
    let mut stall_guard = TopGearDragGuard::new();
    let mut fs = base_frame(8, 4200, 210.0);
    fs.gas = 1.0;
    let mut requested = false;
    for i in 0..90 {
        let (_, req) = stall_guard.update(&fs, 0.02, 20.0 + i as f64 * 0.02, 8, 0.55, false);
        if req {
            requested = true;
            break;
        }
    }
    assert!(requested, "Sustained WOT acceleration stall in top gear must request downshift");
}

#[test]
fn test_gear_ratio_monotonicity_sanitizer_and_self_healing() {
    use evoshift_tcu::tcu::gear_learner::GearRatioLearner;
    use evoshift_tcu::tcu::guards::is_ratio_wheelspin;

    // 1. Ferrari Daytona SP3 corrupted profile: G4 (29.23) < G5 (36.71).
    let mut ferrari = CarProfile::new("ferrari_daytona_sp3", TransmissionStyle::ModernDct);
    for (g, r, s) in [
        (1u8, 126.0f32, 80u32),
        (2, 82.0, 80),
        (3, 57.9, 80),
        (4, 29.23, 80),
        (5, 36.71, 80),
        (6, 28.90, 80),
    ] {
        ferrari.learned_ratios.insert(g, r);
        ferrari.ratio_samples.insert(g, s);
    }

    // Before sanitizing: G4 is non-monotonic and MUST NOT trigger phantom high-speed wheelspin!
    assert!(!GearRatioLearner::is_gear_ratio_monotonic(&ferrari, 4));
    let mut f_204 = base_frame(4, 9200, 204.0);
    f_204.current_max_rpm = 9500;
    f_204.max_slip_ratio = 0.01;
    assert!(
        !is_ratio_wheelspin(&f_204, &ferrari),
        "Corrupted non-monotonic G4 must never trigger phantom wheelspin"
    );

    // Sanitizer removes ONLY G4 and preserves G3, G5, G6!
    assert!(GearRatioLearner::sanitize_profile_ratios(&mut ferrari));
    assert!(!ferrari.learned_ratios.contains_key(&4));
    assert!(ferrari.learned_ratios.contains_key(&3));
    assert!(ferrari.learned_ratios.contains_key(&5));
    assert!(ferrari.learned_ratios.contains_key(&6));

    // 2. Self-healing: poisoned G4 (29.23) re-seeds to 45.0 after 60 consecutive clean monotonic ticks.
    ferrari.learned_ratios.insert(4, 29.23);
    ferrari.ratio_samples.insert(4, 50);
    let mut disagree = [0u16; 12];
    let mut clean_g4 = base_frame(4, 6750, 150.0); // ratio = 45.0 (strictly between 57.9 and 36.71)
    clean_g4.current_max_rpm = 9500;
    clean_g4.brake = 0.0;
    clean_g4.clutch = 1.0;
    clean_g4.max_slip_ratio = 0.02;
    clean_g4.lat_g = 0.1;

    for _ in 0..59 {
        GearRatioLearner::observe_checked(&clean_g4, 1.0, &mut ferrari, &mut disagree);
    }
    assert!(
        (ferrari.learned_ratios[&4] - 29.23).abs() < 0.01,
        "Must not re-seed before 60 consecutive disagreeing ticks"
    );
    assert!(GearRatioLearner::observe_checked(
        &clean_g4,
        1.0,
        &mut ferrari,
        &mut disagree
    ));
    assert!(
        (ferrari.learned_ratios[&4] - 45.0).abs() < 0.1,
        "Expected self-healed G4 ratio ~45.0, got {:.2}",
        ferrari.learned_ratios[&4]
    );
    assert_eq!(ferrari.ratio_samples[&4], 1);
}

#[test]
fn test_rev_limiter_fuel_cut_cannot_corrupt_torque_curve() {
    use evoshift_tcu::tcu::car_learner::CarLearner;
    use evoshift_tcu::tcu::power_learner::PowerCurveLearner;

    let mut profile = CarProfile::new("ferrari_daytona_sp3", TransmissionStyle::ModernDct);

    // Populate clean upper bucket 37 (92.5%..95% RPM) with 620 Nm.
    let mut clean = base_frame(3, 8900, 154.0);
    clean.current_max_rpm = 9500;
    clean.gas = 1.0;
    clean.current_torque_nm = 620.0;
    clean.current_bhp = 810;
    for _ in 0..15 {
        CarLearner::observe(&clean, 1.0, 9500.0, 0.0, false, &mut profile);
        PowerCurveLearner::observe(&clean, 1.0, 9500.0, &mut profile);
    }

    // Rev-limiter fuel-cut at 98% RPM or is_rpm_limiter_on must be rejected by both learners.
    let mut cut = clean.clone();
    cut.rpms = 9310;
    cut.is_rpm_limiter_on = true;
    cut.current_torque_nm = 183.9;
    cut.current_bhp = 240;
    assert!(!CarLearner::observe(&cut, 1.0, 9500.0, 0.0, false, &mut profile));
    assert!(!PowerCurveLearner::observe(&cut, 1.0, 9500.0, &mut profile));
    assert!(!profile.torque_curve_nm.contains_key(&39));

    // Plunge below 55% of bucket 37 in bucket 38 at 96% RPM must also be rejected.
    let mut plunge = clean.clone();
    plunge.rpms = 9100; // bucket 38 (95.8% <= 96.5%)
    plunge.is_rpm_limiter_on = false;
    plunge.current_torque_nm = 183.9;
    assert!(!CarLearner::observe(&plunge, 1.0, 9500.0, 0.0, false, &mut profile));
    assert!(!profile.torque_curve_nm.contains_key(&38));

    // Sanitizer also cleans already-saved poisoned buckets (38: 183.9, 39: 341.1).
    profile.torque_curve_nm.insert(38, 183.9);
    profile.torque_curve_samples.insert(38, 20);
    profile.torque_curve_nm.insert(39, 341.1);
    profile.torque_curve_samples.insert(39, 20);
    assert!(CarLearner::sanitize_profile_curves(&mut profile));
    assert!(profile.torque_curve_nm.contains_key(&37));
    assert!(!profile.torque_curve_nm.contains_key(&38));
    assert!(!profile.torque_curve_nm.contains_key(&39));
}

#[test]
fn test_throttle_stomp_never_triggers_premature_upshift() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("ferrari_daytona_sp3", TransmissionStyle::ModernDct);

    // Cruise gently at 12% gas, 66% RPM in 6th gear.
    let mut f = base_frame(6, 5280, 180.0);
    f.current_max_rpm = 8000;
    f.max_gears = 7;
    f.gas = 0.12;
    step_n(&mut engine, &f, &cfg, &mut profile, 15, 0.02);

    // Sudden stomp to 100% gas while EMA smooth_gas still lags -> must NEVER upshift 6 -> 7!
    f.gas = 1.0;
    let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 5, 0.02);
    assert!(
        !cmds.contains(&ShiftDirection::Up),
        "Throttle stomp at 66% RPM must never prematurely upshift while smooth_gas lags: {cmds:?}"
    );
}

#[test]
fn test_kickdown_gear_aware_caps_prevent_short_gear_bounce() {
    let mut profile = CarProfile::new("ferrari_daytona_sp3", TransmissionStyle::ModernDct);
    profile.learned_ratios.insert(1, 108.0);
    profile.learned_ratios.insert(2, 78.0);
    profile.learned_ratios.insert(3, 57.9);
    for g in 1..=3u8 {
        profile.ratio_samples.insert(g, 80);
    }

    // 1. Soft kickdown 2 -> 1 at 60 km/h (would land ~68% RPM in short 1st) must be suppressed.
    let mut e1 = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        ..AppConfig::default()
    };
    let mut f1 = base_frame(2, 4680, 60.0);
    f1.current_max_rpm = 9500;
    f1.gas = 0.2;
    step_n(&mut e1, &f1, &cfg, &mut profile, 10, 0.02);
    f1.gas = 0.80; // Soft kickdown
    let soft_cmds = step_n(&mut e1, &f1, &cfg, &mut profile, 15, 0.02);
    assert!(
        soft_cmds.is_empty(),
        "Soft kickdown into 1st at 60 km/h must be suppressed, got {soft_cmds:?}"
    );

    // 2. Full kickdown 2 -> 1 landing at 80% RPM (> 75% gear-1 cap) must be blocked.
    let mut e2 = TcuEngine::new();
    let mut f2 = base_frame(2, 5460, 70.0); // predicted 1st = 70 * 108 = 7560 / 9500 = 79.6%
    f2.current_max_rpm = 9500;
    f2.gas = 0.2;
    step_n(&mut e2, &f2, &cfg, &mut profile, 10, 0.02);
    f2.gas = 1.0; // Full kickdown
    let full_1_cmds = step_n(&mut e2, &f2, &cfg, &mut profile, 15, 0.02);
    assert!(
        full_1_cmds.is_empty(),
        "Full kickdown into 1st at 79.6% RPM must be blocked by 75% gear-1 cap, got {full_1_cmds:?}"
    );

    // 3. Full kickdown 3 -> 2 landing at 91% RPM (> 87% gear-2 cap) must be blocked.
    let mut e3 = TcuEngine::new();
    let mut f3 = base_frame(3, 6420, 111.0); // predicted 2nd = 111 * 78 = 8658 / 9500 = 91.1%
    f3.current_max_rpm = 9500;
    f3.gas = 0.2;
    step_n(&mut e3, &f3, &cfg, &mut profile, 10, 0.02);
    f3.gas = 1.0;
    let full_2_cmds = step_n(&mut e3, &f3, &cfg, &mut profile, 15, 0.02);
    assert!(
        full_2_cmds.is_empty(),
        "Full kickdown into 2nd at 91.1% RPM must be blocked by 87% gear-2 cap, got {full_2_cmds:?}"
    );
}

#[test]
fn test_adaptive_learning_toggle_off_uses_pure_static_curves() {
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        adaptive_learning_enabled: false,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("static_mode_car", TransmissionStyle::ModernDct);

    let mut f = base_frame(3, 5500, 110.0);
    f.current_max_rpm = 8000;
    f.gas = 1.0;
    f.current_torque_nm = 500.0;
    f.current_bhp = 400;
    f.lat_g = 1.40;
    f.brake = 0.0;

    for _ in 0..30 {
        let out = engine.step(&f, 0.02, &cfg, &mut profile);
        assert_eq!(out.adaptation_confidence, 0.0);
    }

    assert!(profile.torque_curve_nm.is_empty());
    assert!(profile.power_curve_bhp.is_empty());
    assert!(profile.learned_peak_lat_g.is_none());

    // Gear ratio learning MUST remain active even when adaptive learning is off (for over-rev safety).
    let mut steady = base_frame(3, 5500, 110.0);
    steady.lat_g = 0.1;
    for _ in 0..25 {
        engine.step(&steady, 0.02, &cfg, &mut profile);
    }
    assert!(
        profile.learned_ratios.contains_key(&3),
        "GearRatioLearner must stay active for over-rev safety when adaptive learning is toggled off"
    );
}

#[test]
fn test_unlearned_g2_to_g1_fallback_prevents_over_rev() {
    // AMG GT 63 Track braking scenario: gear 2 @ 62% RPM with G1 unlearned must block 2 -> 1.
    let mut engine = TcuEngine::new();
    let cfg = AppConfig {
        drive_mode: DriveMode::Track,
        ..AppConfig::default()
    };
    let mut profile = CarProfile::new("mercedes_amg_gt_63", TransmissionStyle::SportAt);
    profile.learned_ratios.insert(2, 80.3);
    profile.ratio_samples.insert(2, 80);

    let mut f = base_frame(2, 4464, 58.0); // 62% of 7200 RPM
    f.current_max_rpm = 7200;
    f.gas = 0.0;
    f.brake = 1.0;
    let cmds = step_n(&mut engine, &f, &cfg, &mut profile, 12, 0.02);
    assert!(
        cmds.is_empty(),
        "Unlearned G1 fallback (1.72x) must block 2 -> 1 brake downshift at 62% RPM, got {cmds:?}"
    );
    assert!(engine.active_flags().over_rev_block);
}

#[test]
fn test_kickdown_headroom_and_liftoff_reversal_lock() {
    // 1. ECO mode (84% WOT): block kickdown landing at 85% RPM, allow landing at 65% RPM.
    let mut eco_blk = TcuEngine::new();
    let eco_cfg = AppConfig {
        drive_mode: DriveMode::Eco,
        ..AppConfig::default()
    };
    let mut eco_prof = CarProfile::new("eco_car", TransmissionStyle::SportAt);
    eco_prof.learned_ratios.insert(4, 68.0); // at 100 km/h -> 6800/8000 = 85.0%
    eco_prof.ratio_samples.insert(4, 100);
    let mut f_eco = base_frame(5, 3200, 100.0);
    f_eco.current_max_rpm = 8000;
    f_eco.gas = 0.60; // shaped_gas ~ 0.50 -> up_thresh ~ 0.46 > 0.40 rpm_frac
    assert!(step_n(&mut eco_blk, &f_eco, &eco_cfg, &mut eco_prof, 10, 0.02).is_empty());
    f_eco.gas = 1.0;
    assert!(
        step_n(&mut eco_blk, &f_eco, &eco_cfg, &mut eco_prof, 10, 0.02).is_empty(),
        "ECO kickdown landing at 85% RPM must be blocked"
    );

    let mut eco_ok = TcuEngine::new();
    eco_prof.learned_ratios.insert(4, 52.0); // at 100 km/h -> 5200/8000 = 65.0%
    f_eco.gas = 0.60;
    assert!(step_n(&mut eco_ok, &f_eco, &eco_cfg, &mut eco_prof, 10, 0.02).is_empty());
    f_eco.gas = 1.0;
    assert_eq!(
        step_n(&mut eco_ok, &f_eco, &eco_cfg, &mut eco_prof, 10, 0.02),
        vec![ShiftDirection::Down],
        "ECO kickdown landing at 65% RPM must be allowed"
    );

    // 2. Turbo SPORT mode with tapering torque curve (optimal_wot ~ 0.91):
    //    block kickdown landing at 86% RPM (< 8% headroom), allow 78% RPM.
    let mut turbo = CarProfile::new("turbo_5500", TransmissionStyle::SportAt);
    turbo.max_gears = Some(8);
    turbo.learned_ratios.insert(3, 52.0);
    turbo.ratio_samples.insert(3, 120);
    turbo.learned_ratios.insert(4, 39.0);
    turbo.ratio_samples.insert(4, 120);
    for b in 20u8..=38u8 {
        let frac = (b as f32 + 0.5) / 40.0;
        let tq = if frac < 0.72 {
            720.0
        } else {
            720.0 * (1.0 - (frac - 0.72) / 0.28 * 0.42).max(0.55)
        };
        turbo.torque_curve_nm.insert(b, tq);
        turbo.torque_curve_samples.insert(b, 20);
    }
    let sport_cfg = AppConfig {
        drive_mode: DriveMode::Sport,
        ..AppConfig::default()
    };
    let mut t_blk = TcuEngine::new();
    let mut ft = base_frame(4, 3550, 91.0); // 91 * 52 = 4732 / 5500 = 86.0%
    ft.current_max_rpm = 5500;
    ft.max_gears = 8;
    ft.gas = 0.2;
    step_n(&mut t_blk, &ft, &sport_cfg, &mut turbo, 10, 0.02);
    ft.gas = 1.0;
    assert!(
        step_n(&mut t_blk, &ft, &sport_cfg, &mut turbo, 10, 0.02).is_empty(),
        "Turbo SPORT kickdown landing at 86% RPM must be blocked when optimal_wot ~ 0.91"
    );

    let mut t_ok = TcuEngine::new();
    let mut ft_ok = base_frame(4, 3217, 82.5); // 82.5 * 52 = 4290 / 5500 = 78.0%
    ft_ok.current_max_rpm = 5500;
    ft_ok.max_gears = 8;
    ft_ok.gas = 0.2;
    step_n(&mut t_ok, &ft_ok, &sport_cfg, &mut turbo, 10, 0.02);
    ft_ok.gas = 1.0;
    assert_eq!(
        step_n(&mut t_ok, &ft_ok, &sport_cfg, &mut turbo, 10, 0.02),
        vec![ShiftDirection::Down],
        "Turbo SPORT kickdown landing at 78% RPM must be allowed"
    );

    // 3. Throttle lift-off (gas = 0.30 while smooth_gas still high) right after downshift
    //    must NOT bypass reversal_lock_s.
    let mut rev_e = TcuEngine::new();
    let rev_cfg = AppConfig {
        drive_mode: DriveMode::Comfort,
        ..AppConfig::default()
    };
    let mut rev_p = CarProfile::new("rev_lock_car", TransmissionStyle::ModernDct);
    rev_p.learned_ratios.insert(3, 50.0);
    rev_p.ratio_samples.insert(3, 100);
    rev_p.learned_ratios.insert(4, 38.0);
    rev_p.ratio_samples.insert(4, 100);
    let mut fr = base_frame(4, 3800, 100.0);
    fr.current_max_rpm = 8000;
    fr.gas = 0.55; // keep Comfort in 4th gear before kickdown stomp
    assert!(step_n(&mut rev_e, &fr, &rev_cfg, &mut rev_p, 10, 0.02).is_empty());
    fr.gas = 1.0;
    assert_eq!(
        step_n(&mut rev_e, &fr, &rev_cfg, &mut rev_p, 10, 0.02),
        vec![ShiftDirection::Down]
    );
    // Confirm 3rd gear at high RPM while still at WOT so smooth_gas stays near 1.0.
    let mut fr3 = base_frame(3, 7200, 100.0); // 90% RPM
    fr3.current_max_rpm = 8000;
    fr3.gas = 1.0;
    rev_e.step(&fr3, 0.05, &rev_cfg, &mut rev_p);
    // Advance past 0.35s cooldown while lifting off to gas = 0.30 (smooth_gas still high).
    let mut fr_lift = fr3.clone();
    fr_lift.gas = 0.30;
    let out_lift = step_n(&mut rev_e, &fr_lift, &rev_cfg, &mut rev_p, 20, 0.02); // +0.40s
    assert!(
        !out_lift.contains(&ShiftDirection::Up),
        "Lift-off (gas=0.30) right after downshift must not bypass reversal_lock_s: {out_lift:?}"
    );
}
