//! Standalone closed-loop replay & invariant evaluator CLI for EvoShift TCU.

mod invariants;
mod simulator;
mod synthetic;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use evoshift_tcu::config::DriveMode;
use evoshift_tcu::telemetry::TelemetryFrame;

use invariants::{check_mode_separation, EvalSummary, ModeSeparationCheck, ScenarioMetrics};
use simulator::{extract_ground_truth, load_jsonl_frames, run_closed_loop, VehicleTruth};
use synthetic::build_all_synthetic;

struct CliArgs {
    recordings_dir: PathBuf,
    real_only: bool,
    synthetic_only: bool,
    car_filter: Option<String>,
    verbose: bool,
    save_baseline: Option<PathBuf>,
    compare_baseline: Option<PathBuf>,
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            recordings_dir: PathBuf::from("dist/recordings"),
            real_only: false,
            synthetic_only: false,
            car_filter: None,
            verbose: false,
            save_baseline: None,
            compare_baseline: None,
        }
    }
}

fn parse_args() -> Result<CliArgs, String> {
    let mut cfg = CliArgs::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--recordings" => {
                i += 1;
                let v = args.get(i).ok_or("--recordings requires a directory path")?;
                cfg.recordings_dir = PathBuf::from(v);
            }
            "--real-only" => cfg.real_only = true,
            "--synthetic-only" => cfg.synthetic_only = true,
            "--car" => {
                i += 1;
                let v = args.get(i).ok_or("--car requires a substring filter")?;
                cfg.car_filter = Some(v.to_ascii_lowercase());
            }
            "--verbose" | "-v" => cfg.verbose = true,
            "--save-baseline" => {
                i += 1;
                let v = args.get(i).ok_or("--save-baseline requires a file path")?;
                cfg.save_baseline = Some(PathBuf::from(v));
            }
            "--compare-baseline" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or("--compare-baseline requires a file path")?;
                cfg.compare_baseline = Some(PathBuf::from(v));
            }
            "--help" | "-h" => {
                println!(
                    "Usage: evoshift_eval [--recordings <dir>] [--real-only | --synthetic-only] [--car <substr>] [--verbose] [--save-baseline <path>] [--compare-baseline <path>]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }
    Ok(cfg)
}

fn fmt_opt_pct(v: Option<f32>) -> String {
    match v {
        Some(x) => format!("{:4.1}%", x * 100.0),
        None => "   - ".to_string(),
    }
}

fn short_car_name(name: &str) -> String {
    if name.chars().count() <= 27 {
        name.to_string()
    } else {
        let mut s: String = name.chars().take(24).collect();
        s.push_str("...");
        s
    }
}

fn print_scenario_header() {
    println!(
        "{:<27} {:<8} {:>7} {:>4} {:>5} {:>5} {:>7} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6}",
        "Car",
        "Mode",
        "UP/DN",
        "Hunt",
        "KDBnc",
        "Stomp",
        "OverRev",
        "LimHng",
        "PhSlip",
        "AvgRPM",
        "KDLand",
        "WOTUp",
        "Status"
    );
    println!("{}", "-".repeat(118));
}

fn print_scenario_row(m: &ScenarioMetrics) {
    let status = if m.passed() { "PASS" } else { "FAIL" };
    println!(
        "{:<27} {:<8} {:>3}/{:<3} {:>4} {:>5} {:>5} {:>7} {:>6} {:>6} {:>5.1}% {:>6} {:>6} {:>6}",
        short_car_name(&m.car_name),
        m.mode.label(),
        m.upshifts,
        m.downshifts,
        m.hunting_count,
        m.kickdown_bounce_count,
        m.stomp_upshift_count,
        m.over_rev_count,
        m.limiter_hang_count,
        m.phantom_slip_count,
        m.avg_rpm_frac * 100.0,
        fmt_opt_pct(m.avg_kd_land_rpm_frac),
        fmt_opt_pct(m.avg_wot_up_rpm_frac),
        status
    );
}

fn matches_filter(car_name: &str, filter: &Option<String>) -> bool {
    match filter {
        None => true,
        Some(sub) => car_name.to_ascii_lowercase().contains(sub),
    }
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Error: {e}");
            return ExitCode::from(2);
        }
    };

    let started = Instant::now();
    let eval_modes = [
        DriveMode::Eco,
        DriveMode::Comfort,
        DriveMode::Sport,
        DriveMode::Track,
    ];
    let ab_modes = [DriveMode::Sport, DriveMode::Track];

    let mut datasets: Vec<(&'static str, VehicleTruth, Vec<TelemetryFrame>)> = Vec::new();

    if !args.synthetic_only && args.recordings_dir.exists() {
        let mut jsonl_files: Vec<PathBuf> = match fs::read_dir(&args.recordings_dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jsonl"))
                .collect(),
            Err(e) => {
                eprintln!(
                    "Failed to list {}: {e}",
                    args.recordings_dir.display()
                );
                return ExitCode::from(1);
            }
        };
        jsonl_files.sort();

        for path in jsonl_files {
            let frames = match load_jsonl_frames(&path) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("PARSE ERROR: {e}");
                    return ExitCode::from(1);
                }
            };
            if frames.is_empty() {
                continue;
            }
            let truth = extract_ground_truth(&frames);
            if matches_filter(&truth.car_model, &args.car_filter) {
                datasets.push(("real", truth, frames));
            }
        }
    }

    if !args.real_only {
        for (truth, frames) in build_all_synthetic() {
            if matches_filter(&truth.car_model, &args.car_filter) {
                datasets.push(("synthetic", truth, frames));
            }
        }
    }

    if datasets.is_empty() {
        eprintln!("No matching datasets found.");
        return ExitCode::from(1);
    }

    let mut all_scenarios: Vec<ScenarioMetrics> = Vec::new();
    let mut mode_checks: Vec<ModeSeparationCheck> = Vec::new();
    let mut ab_rows: Vec<(ScenarioMetrics, ScenarioMetrics)> = Vec::new();

    // Layers A & B
    for layer in ["real", "synthetic"] {
        let layer_sets: Vec<_> = datasets.iter().filter(|(s, _, _)| *s == layer).collect();
        if layer_sets.is_empty() {
            continue;
        }
        println!();
        println!(
            "=== {} ===",
            if layer == "real" {
                "Layer A: Real AC EVO Recordings (Closed-Loop Replay)"
            } else {
                "Layer B: Synthetic Stress Course (6 Archetypes, 90s)"
            }
        );
        print_scenario_header();

        for (_, truth, frames) in layer_sets {
            let mut mode_rpms = [0.0_f32; 4];
            for (idx, &mode) in eval_modes.iter().enumerate() {
                let m = run_closed_loop(frames, truth, mode, true, layer);
                mode_rpms[idx] = m.avg_rpm_frac;
                print_scenario_row(&m);
                if args.verbose && !m.violations.is_empty() {
                    for v in &m.violations {
                        println!("    [{:6.2}s] {} — {}", v.timestamp_s, v.rule, v.detail);
                    }
                }
                all_scenarios.push(m);
            }
            let mc = check_mode_separation(
                &truth.car_model,
                mode_rpms[0],
                mode_rpms[1],
                mode_rpms[2],
                mode_rpms[3],
            );
            mode_checks.push(mc);
        }
    }

    // Layer C: Adaptive ON vs OFF A/B (Sport & Track)
    println!();
    println!("=== Layer C: Adaptive ON vs OFF A/B Comparison (Sport / Track) ===");
    println!(
        "{:<27} {:<6} {:>7} {:>7} {:>8} {:>8} {:>8} {:>8} {:>6}",
        "Car", "Mode", "ON_Vio", "OFF_Vio", "ON_WOT%", "OFF_WOT%", "ON_KD%", "OFF_KD%", "Conf%"
    );
    println!("{}", "-".repeat(100));

    for (source, truth, frames) in &datasets {
        for &mode in &ab_modes {
            let on_m = all_scenarios
                .iter()
                .find(|s| {
                    s.car_name == truth.car_model
                        && s.source == *source
                        && s.mode == mode
                        && s.adaptive_enabled
                })
                .cloned()
                .unwrap_or_else(|| run_closed_loop(frames, truth, mode, true, source));
            let off_m = run_closed_loop(frames, truth, mode, false, source);
            println!(
                "{:<27} {:<6} {:>7} {:>7} {:>8} {:>8} {:>8} {:>8} {:>5.1}%",
                short_car_name(&truth.car_model),
                mode.label(),
                on_m.total_violations(),
                off_m.total_violations(),
                fmt_opt_pct(on_m.avg_wot_up_rpm_frac),
                fmt_opt_pct(off_m.avg_wot_up_rpm_frac),
                fmt_opt_pct(on_m.avg_kd_land_rpm_frac),
                fmt_opt_pct(off_m.avg_kd_land_rpm_frac),
                on_m.final_confidence * 100.0
            );
            ab_rows.push((on_m, off_m));
        }
    }

    // Mode separation summary
    println!();
    println!("=== Mode Separation Checks (ECO < COMFORT < SPORT < TRACK) ===");
    for mc in &mode_checks {
        println!(
            "  [{}] {:<27} {}",
            if mc.passed { "PASS" } else { "FAIL" },
            short_car_name(&mc.car_name),
            mc.detail
        );
    }

    let elapsed_s = started.elapsed().as_secs_f64();
    let total_sim_min: f64 = all_scenarios.iter().map(|s| s.duration_s).sum::<f64>() / 60.0
        + ab_rows.iter().map(|(_, off)| off.duration_s).sum::<f64>() / 60.0;
    let passed_scenarios = all_scenarios.iter().filter(|s| s.passed()).count();
    let passed_modes = mode_checks.iter().filter(|m| m.passed).count();
    let profile_ok = all_scenarios.iter().all(|s| s.profile_health_ok);
    let all_ok =
        passed_scenarios == all_scenarios.len() && passed_modes == mode_checks.len();

    let summary = EvalSummary {
        scenarios: all_scenarios.clone(),
        mode_checks: mode_checks.clone(),
        elapsed_s,
    };

    if let Some(ref save_path) = args.save_baseline {
        if let Ok(json) = serde_json::to_string_pretty(&summary) {
            if let Err(e) = fs::write(save_path, json) {
                eprintln!("Failed to save baseline {}: {e}", save_path.display());
            } else {
                println!("Saved baseline to {}", save_path.display());
            }
        }
    }

    if let Some(ref cmp_path) = args.compare_baseline {
        match fs::read_to_string(cmp_path).ok().and_then(|s| serde_json::from_str::<EvalSummary>(&s).ok()) {
            Some(base) => {
                println!();
                println!("=== Baseline Delta vs {} ===", cmp_path.display());
                for cur in &summary.scenarios {
                    if let Some(prev) = base.scenarios.iter().find(|p| {
                        p.car_name == cur.car_name
                            && p.source == cur.source
                            && p.mode == cur.mode
                            && p.adaptive_enabled == cur.adaptive_enabled
                    }) {
                        let d_rpm = (cur.avg_rpm_frac - prev.avg_rpm_frac) * 100.0;
                        let d_vio = cur.total_violations() as isize - prev.total_violations() as isize;
                        let d_up = cur.upshifts as isize - prev.upshifts as isize;
                        let d_dn = cur.downshifts as isize - prev.downshifts as isize;
                        let d_kd = match (cur.avg_kd_land_rpm_frac, prev.avg_kd_land_rpm_frac) {
                            (Some(c), Some(p)) => format!("{:+.1}%", (c - p) * 100.0),
                            _ => "n/a".to_string(),
                        };
                        if d_vio != 0 || d_rpm.abs() >= 0.2 || d_up != 0 || d_dn != 0 {
                            println!(
                                "  {:<27} {:<8} AvgRPM {:+.1}% | KDLand {} | UP {:+} DN {:+} | Vio {:+}",
                                short_car_name(&cur.car_name),
                                cur.mode.label(),
                                d_rpm,
                                d_kd,
                                d_up,
                                d_dn,
                                d_vio
                            );
                        }
                    }
                }
            }
            None => eprintln!("Failed to load baseline from {}", cmp_path.display()),
        }
    }

    println!();
    println!(
        "SUMMARY: {}/{} scenarios PASSED | Mode Separation: {}/{} | Profile Health: {} | Simulated: {:.1} min | Time: {:.2}s",
        passed_scenarios,
        all_scenarios.len(),
        passed_modes,
        mode_checks.len(),
        if profile_ok { "OK" } else { "ISSUES" },
        total_sim_min,
        elapsed_s
    );

    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
