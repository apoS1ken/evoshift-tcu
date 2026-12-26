//! Reusable offline JSONL telemetry replay & gear-learning analyzer.
//! Usage: `cargo run --release --example replay_jsonl -- <path-to.jsonl> [Eco|Comfort|Sport|Track]`

use std::fs::File;
use std::io::{BufRead, BufReader};

use evoshift_tcu::config::{AppConfig, CarProfile, DriveMode, TransmissionStyle};
use evoshift_tcu::recorder::replay_frames;
use evoshift_tcu::tcu::gear_learner::GearRatioLearner;
use evoshift_tcu::telemetry::TelemetryFrame;

fn parse_mode(s: Option<&str>) -> DriveMode {
    match s.unwrap_or("Comfort").to_ascii_lowercase().as_str() {
        "eco" => DriveMode::Eco,
        "sport" => DriveMode::Sport,
        "track" => DriveMode::Track,
        _ => DriveMode::Comfort,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: replay_jsonl <recording.jsonl> [Eco|Comfort|Sport|Track]");
        std::process::exit(1);
    }
    let path = &args[1];
    let mode = parse_mode(args.get(2).map(|s| s.as_str()));

    let file = File::open(path).expect("Failed to open recording JSONL");
    let reader = BufReader::new(file);
    let mut frames = Vec::new();
    for line in reader.lines().map_while(Result::ok) {
        if let Ok(f) = serde_json::from_str::<TelemetryFrame>(&line) {
            frames.push(f);
        }
    }
    if frames.is_empty() {
        eprintln!("No valid telemetry frames found.");
        std::process::exit(1);
    }

    let car = frames[0].car_model.clone();
    let cfg = AppConfig {
        drive_mode: mode,
        ..AppConfig::default()
    };

    // Pass 1: Verify live GearRatioLearner learns all ratios from real driving.
    let mut learned_profile = CarProfile::new(&car, TransmissionStyle::SportAt);
    let mut last_gear = frames[0].gear;
    let mut last_shift_t = frames[0].timestamp_s - 2.0;
    for f in &frames {
        if f.gear != last_gear {
            last_gear = f.gear;
            last_shift_t = f.timestamp_s;
        }
        GearRatioLearner::observe(f, f.timestamp_s - last_shift_t, &mut learned_profile);
    }

    println!("=== LEARNED RATIOS ({car}) ===");
    for (g, r) in &learned_profile.learned_ratios {
        let s = learned_profile.ratio_samples.get(g).copied().unwrap_or(0);
        println!("  Gear {g}: {r:6.2} rpm/kmh  (samples={s})");
    }
    println!(
        "  max_gears={:?}, redline_rpm={:?}",
        learned_profile.max_gears, learned_profile.redline_rpm
    );

    // Pass 2: Replay through v0.2.0 TcuEngine with the learned profile.
    let mut replay_profile = learned_profile.clone();
    let report = replay_frames(&frames, &cfg, &mut replay_profile);
    println!("\n=== REPLAY REPORT (mode={}) ===", mode.label());
    println!(
        "Frames: {} | Duration: {:.1}s | UP: {} | DN: {}",
        report.total_frames, report.duration_s, report.upshifts, report.downshifts
    );
    println!(
        "Hunting (<0.8s): {} | CornerHolds: {} | SlipHolds: {} | OverRevBlocks: {} | Kickdowns: {}",
        report.hunting_events,
        report.corner_holds,
        report.slip_holds,
        report.over_rev_blocks,
        report.kickdowns
    );
    println!(
        "MaxRPMFrac: {:.1}% | MaxGearCmd: {}",
        report.max_rpm_frac_seen * 100.0,
        report.max_gear_commanded
    );
    println!("First 15 events:");
    for ev in report.events.iter().take(15) {
        println!("  {ev}");
    }
}
