//! 20 Hz event-aware JSONL telemetry recorder, auto-summary generator, and offline replay simulator.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::config::storage::sanitize_filename;
use crate::config::{AppConfig, CarProfile, DriveMode};
use crate::input::ShiftDirection;
use crate::tcu::{TcuEngine, TcuState, TcuStepOutput};
use crate::telemetry::{Gear, TelemetryFrame};

const RECORD_INTERVAL_S: f64 = 0.05; // 20 Hz baseline; important events always write immediately.
const MAX_SUMMARY_EVENTS: usize = 120;

#[derive(Default)]
struct SessionSummaryAccumulator {
    car_model: String,
    track: String,
    max_gears: u8,
    redline_rpm: u32,
    start_ts: Option<f64>,
    end_ts: f64,
    raw_ticks: u64,
    written_frames: u64,
    max_speed_kmh: f32,
    max_rpm: i32,
    max_gear_seen: u8,
    aggression_sum: f64,
    aggression_max: f32,
    modes_used: Vec<DriveMode>,
    upshifts: usize,
    downshifts: usize,
    manual_overrides: usize,
    hunting_events: usize,
    corner_holds: usize,
    slip_holds: usize,
    coast_holds: usize,
    overdrive_holds: usize,
    zero_gas_holds: usize,
    bump_holds: usize,
    lock_holds: usize,
    over_rev_blocks: usize,
    kickdowns: usize,
    prev_corner: bool,
    prev_slip: bool,
    prev_coast: bool,
    prev_od: bool,
    prev_zero_gas: bool,
    prev_bump: bool,
    prev_lock: bool,
    prev_over_rev: bool,
    prev_mode: Option<DriveMode>,
    prev_gear: Option<Gear>,
    prev_is_override: bool,
    last_cmd: Option<(ShiftDirection, f64)>,
    events: Vec<String>,
}

impl SessionSummaryAccumulator {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn push_event(&mut self, line: String) {
        if self.events.len() < MAX_SUMMARY_EVENTS {
            self.events.push(line);
        }
    }

    /// Observe a tick at full worker rate (e.g., 200 Hz).
    /// Returns `true` when this tick contains a significant event that should bypass 20 Hz downsampling.
    fn observe(&mut self, frame: &TelemetryFrame, step: &TcuStepOutput) -> bool {
        let mut is_important = false;
        let t0 = *self.start_ts.get_or_insert(frame.timestamp_s);
        let rel_t = (frame.timestamp_s - t0).max(0.0);
        self.end_ts = frame.timestamp_s;
        self.raw_ticks += 1;

        if self.car_model.is_empty() && !frame.car_model.is_empty() {
            self.car_model = frame.car_model.clone();
        }
        if self.track.is_empty() && !frame.track.is_empty() {
            self.track = frame.track.clone();
        }
        if step.effective_max_gears > self.max_gears {
            self.max_gears = step.effective_max_gears;
        }
        if step.effective_max_rpm > self.redline_rpm as f32 {
            self.redline_rpm = step.effective_max_rpm as u32;
        }

        self.max_speed_kmh = self.max_speed_kmh.max(frame.speed_kmh);
        self.max_rpm = self.max_rpm.max(frame.rpms);
        if let Some(g) = frame.gear.forward_num() {
            self.max_gear_seen = self.max_gear_seen.max(g);
        }

        self.aggression_sum += step.aggression as f64;
        self.aggression_max = self.aggression_max.max(step.aggression);

        if !self.modes_used.contains(&step.effective_mode) {
            self.modes_used.push(step.effective_mode);
        }

        // Mode change detection.
        if let Some(pm) = self.prev_mode {
            if pm != step.effective_mode {
                is_important = true;
                self.push_event(format!(
                    "[{rel_t:5.1}s] MODE {} -> {}",
                    pm.label(),
                    step.effective_mode.label()
                ));
            }
        }
        self.prev_mode = Some(step.effective_mode);

        // Gear change detection.
        if self.prev_gear.is_some_and(|pg| pg != frame.gear) {
            is_important = true;
        }
        self.prev_gear = Some(frame.gear);

        // Edge-count guard activations.
        if step.active_flags.corner_hold && !self.prev_corner {
            self.corner_holds += 1;
        }
        self.prev_corner = step.active_flags.corner_hold;

        if step.active_flags.slip_hold && !self.prev_slip {
            self.slip_holds += 1;
        }
        self.prev_slip = step.active_flags.slip_hold;

        if step.active_flags.coast_hold && !self.prev_coast {
            self.coast_holds += 1;
        }
        self.prev_coast = step.active_flags.coast_hold;

        if step.active_flags.overdrive_hold && !self.prev_od {
            self.overdrive_holds += 1;
        }
        self.prev_od = step.active_flags.overdrive_hold;

        if step.active_flags.zero_gas_hold && !self.prev_zero_gas {
            self.zero_gas_holds += 1;
        }
        self.prev_zero_gas = step.active_flags.zero_gas_hold;

        if step.active_flags.bump_hold && !self.prev_bump {
            self.bump_holds += 1;
        }
        self.prev_bump = step.active_flags.bump_hold;

        if step.active_flags.lock_hold && !self.prev_lock {
            self.lock_holds += 1;
        }
        self.prev_lock = step.active_flags.lock_hold;

        if step.active_flags.over_rev_block && !self.prev_over_rev {
            self.over_rev_blocks += 1;
            is_important = true;
            self.push_event(format!(
                "[{rel_t:5.1}s] [{}] OVER-REV BLOCK in {} ({:.0}%, {:.0} km/h, brk {:.2})",
                step.effective_mode.short_badge(),
                frame.gear,
                step.rpm_frac * 100.0,
                frame.speed_kmh,
                frame.brake
            ));
        }
        self.prev_over_rev = step.active_flags.over_rev_block;

        // Manual override transition.
        let is_override = matches!(step.state, TcuState::ManualOverride { .. });
        if is_override && !self.prev_is_override {
            self.manual_overrides += 1;
            is_important = true;
            self.push_event(format!(
                "[{rel_t:5.1}s] [M] MANUAL OVERRIDE -> {} ({:.0}%, {:.0} km/h)",
                frame.gear,
                step.rpm_frac * 100.0,
                frame.speed_kmh
            ));
        }
        self.prev_is_override = is_override;

        // Shift command event.
        if let Some(cmd) = &step.command {
            is_important = true;
            match cmd.direction {
                ShiftDirection::Up => self.upshifts += 1,
                ShiftDirection::Down => self.downshifts += 1,
            }
            if step.active_flags.kickdown {
                self.kickdowns += 1;
            }
            if let Some((prev_dir, prev_t)) = self.last_cmd {
                if prev_dir != cmd.direction && (frame.timestamp_s - prev_t) < 0.8 {
                    self.hunting_events += 1;
                }
            }
            self.last_cmd = Some((cmd.direction, frame.timestamp_s));
            let dir_sym = match cmd.direction {
                ShiftDirection::Up => "UP",
                ShiftDirection::Down => "DN",
            };
            self.push_event(format!(
                "[{rel_t:5.1}s] [{}] {dir_sym} from {} | {:.0}% rpm, {:.0} km/h, gas {:.2}, brk {:.2}, latG {:.2}, agg {:.0}% — {}",
                step.effective_mode.short_badge(),
                frame.gear,
                step.rpm_frac * 100.0,
                frame.speed_kmh,
                frame.gas,
                frame.brake,
                frame.lat_g,
                step.aggression * 100.0,
                cmd.reason
            ));
        }

        is_important
    }

    fn format_summary(&self, profile: Option<&CarProfile>) -> String {
        let duration_s = self
            .start_ts
            .map(|s| (self.end_ts - s).max(0.0))
            .unwrap_or(0.0);
        let avg_agg = if self.raw_ticks > 0 {
            (self.aggression_sum / self.raw_ticks as f64) * 100.0
        } else {
            0.0
        };
        let modes_str = if self.modes_used.is_empty() {
            "-".to_string()
        } else {
            self.modes_used
                .iter()
                .map(|m| m.label())
                .collect::<Vec<_>>()
                .join(", ")
        };

        let mut out = String::new();
        let _ = writeln!(out, "=== EvoShift TCU v{} Test Summary ===", env!("CARGO_PKG_VERSION"));
        let _ = writeln!(
            out,
            "Car: {} | Track: {} | Duration: {:.1}s | Written: {} (20Hz+events from {} ticks)",
            if self.car_model.is_empty() { "-" } else { &self.car_model },
            if self.track.is_empty() { "-" } else { &self.track },
            duration_s,
            self.written_frames,
            self.raw_ticks
        );
        let _ = writeln!(
            out,
            "Modes: {} | MaxSpeed: {:.1} km/h | MaxRPM: {}/{} | MaxGear: {}/{}",
            modes_str,
            self.max_speed_kmh,
            self.max_rpm,
            self.redline_rpm,
            self.max_gear_seen,
            self.max_gears
        );
        let _ = writeln!(
            out,
            "Shifts: UP {} / DN {} | Hunting(<0.8s): {} | Overrides: {} | Kickdowns: {}",
            self.upshifts, self.downshifts, self.hunting_events, self.manual_overrides, self.kickdowns
        );
        let _ = writeln!(
            out,
            "Guards: Corner {} | Slip {} | Coast {} | OD {} | 0-Gas {} | Bump {} | Lock {} | OverRevBlk {}",
            self.corner_holds,
            self.slip_holds,
            self.coast_holds,
            self.overdrive_holds,
            self.zero_gas_holds,
            self.bump_holds,
            self.lock_holds,
            self.over_rev_blocks
        );
        let _ = writeln!(
            out,
            "ASIS Aggression: Avg {:.0}% / Max {:.0}%",
            avg_agg,
            self.aggression_max * 100.0
        );
        if let Some(p) = profile {
            if !p.learned_ratios.is_empty() {
                let ratios = p
                    .learned_ratios
                    .iter()
                    .map(|(g, r)| format!("G{g}:{r:.1}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let _ = writeln!(out, "Learned Ratios: {ratios}");
            }
            let mut adapt_parts = Vec::new();
            if let Some(idle) = p.learned_idle_rpm {
                adapt_parts.push(format!("Idle {idle:.0}rpm"));
            }
            if let Some(pt) = p.learned_peak_torque_rpm_frac {
                adapt_parts.push(format!("PeakT {:.0}%", pt * 100.0));
            }
            if let Some(pp) = p.learned_peak_power_rpm_frac {
                adapt_parts.push(format!("PeakP {:.0}%", pp * 100.0));
            }
            if let Some(sp) = p.learned_spool_rpm_frac {
                adapt_parts.push(format!(
                    "Spool {:.0}% ({:.2}bar)",
                    sp * 100.0,
                    p.max_boost_seen_bar
                ));
            }
            if let Some(ms) = p.learned_shift_ms_ema {
                adapt_parts.push(format!("Shift {ms:.0}ms"));
            }
            if let Some(lat) = p.learned_peak_lat_g {
                adapt_parts.push(format!("PeakLat {lat:.2}G"));
            }
            if let Some(brk) = p.learned_peak_brake_g {
                adapt_parts.push(format!("PeakBrk {brk:.2}G"));
            }
            if !adapt_parts.is_empty() {
                let _ = writeln!(out, "Adaptation: {}", adapt_parts.join(" | "));
            }
        }
        let _ = writeln!(out, "--- Events ({}) ---", self.events.len());
        for ev in &self.events {
            let _ = writeln!(out, "{ev}");
        }
        out
    }
}

pub struct TelemetryRecorder {
    writer: Option<BufWriter<File>>,
    active_path: Option<PathBuf>,
    last_written_ts: Option<f64>,
    summary: SessionSummaryAccumulator,
    last_summary_text: String,
    last_summary_path: Option<PathBuf>,
}

impl Default for TelemetryRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetryRecorder {
    pub fn new() -> Self {
        Self {
            writer: None,
            active_path: None,
            last_written_ts: None,
            summary: SessionSummaryAccumulator::default(),
            last_summary_text: String::new(),
            last_summary_path: None,
        }
    }

    pub fn is_recording(&self) -> bool {
        self.writer.is_some()
    }

    pub fn active_path(&self) -> Option<&Path> {
        self.active_path.as_deref()
    }

    pub fn frame_count(&self) -> u64 {
        self.summary.written_frames
    }

    pub fn last_summary_text(&self) -> &str {
        &self.last_summary_text
    }

    pub fn last_summary_path(&self) -> Option<&Path> {
        self.last_summary_path.as_deref()
    }

    pub fn start(&mut self, recordings_dir: &Path, car_model: &str) -> std::io::Result<PathBuf> {
        let _ = self.stop(None);
        fs::create_dir_all(recordings_dir)?;
        let ts = Local::now().format("%Y%m%d_%H%M%S");
        let car = sanitize_filename(car_model);
        let path = recordings_dir.join(format!("{ts}_{car}.jsonl"));
        let file = File::create(&path)?;
        self.writer = Some(BufWriter::new(file));
        self.active_path = Some(path.clone());
        self.last_written_ts = None;
        self.summary.reset();
        Ok(path)
    }

    /// Stop recording, flush JSONL, and write a compact `*_summary.txt` alongside it.
    pub fn stop(&mut self, profile: Option<&CarProfile>) -> Option<(PathBuf, String)> {
        if let Some(mut w) = self.writer.take() {
            let _ = w.flush();
        }
        let path = self.active_path.take()?;
        let summary_text = self.summary.format_summary(profile);
        let summary_path = path.with_file_name(format!(
            "{}_summary.txt",
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("session")
        ));
        let _ = fs::write(&summary_path, &summary_text);
        self.last_summary_text = summary_text.clone();
        self.last_summary_path = Some(summary_path);
        Some((path, summary_text))
    }

    /// Record a tick using 20 Hz baseline downsampling + immediate logging for important events.
    /// Always updates the live summary accumulator at full worker rate (200 Hz).
    pub fn record_tick(&mut self, frame: &TelemetryFrame, step: &TcuStepOutput) {
        if self.writer.is_none() {
            return;
        }
        let is_important = self.summary.observe(frame, step);
        let due_by_time = match self.last_written_ts {
            None => true,
            Some(prev) => (frame.timestamp_s - prev) >= RECORD_INTERVAL_S,
        };
        if is_important || due_by_time {
            if let Some(w) = self.writer.as_mut() {
                if let Ok(line) = serde_json::to_string(frame) {
                    if writeln!(w, "{line}").is_ok() {
                        self.last_written_ts = Some(frame.timestamp_s);
                        self.summary.written_frames += 1;
                    }
                }
            }
        }
    }
}

impl Drop for TelemetryRecorder {
    fn drop(&mut self) {
        let _ = self.stop(None);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReplayReport {
    pub total_frames: usize,
    pub duration_s: f64,
    pub upshifts: usize,
    pub downshifts: usize,
    pub over_rev_blocks: usize,
    pub corner_holds: usize,
    pub slip_holds: usize,
    pub kickdowns: usize,
    pub hunting_events: usize,
    pub max_rpm_frac_seen: f32,
    pub max_gear_commanded: u8,
    pub events: Vec<String>,
}

/// Replay a sequence of telemetry frames through `TcuEngine` offline.
pub fn replay_frames(
    frames: &[TelemetryFrame],
    config: &AppConfig,
    profile: &mut CarProfile,
) -> ReplayReport {
    let mut engine = TcuEngine::new();
    let mut report = ReplayReport {
        total_frames: frames.len(),
        ..Default::default()
    };

    if frames.is_empty() {
        return report;
    }

    let mut prev_ts = frames[0].timestamp_s;
    let mut last_shift: Option<(ShiftDirection, f64)> = None;
    let mut simulated_gear_override: Option<Gear> = None;
    let mut prev_over_rev = false;
    let mut prev_corner = false;
    let mut prev_slip = false;

    for raw_frame in frames {
        let mut frame = raw_frame.clone();
        if let Some(g) = simulated_gear_override {
            frame.gear = g;
            if let Some(fg) = g.forward_num() {
                if let Some(&ratio) = profile.learned_ratios.get(&fg) {
                    if ratio.is_finite() && ratio > 1.0 {
                        let max_rpm = frame.effective_max_rpm(profile.redline_rpm);
                        let est_rpm = (frame.speed_kmh * ratio).clamp(900.0, max_rpm);
                        frame.rpms = est_rpm as i32;
                        frame.rpm_percent = est_rpm / max_rpm;
                    }
                }
            }
        }
        let dt = (frame.timestamp_s - prev_ts).clamp(0.001, 0.2);
        prev_ts = frame.timestamp_s;
        report.duration_s += dt;

        let out = engine.step(&frame, dt, config, profile);
        report.max_rpm_frac_seen = report.max_rpm_frac_seen.max(out.rpm_frac);

        if out.active_flags.over_rev_block && !prev_over_rev {
            report.over_rev_blocks += 1;
        }
        prev_over_rev = out.active_flags.over_rev_block;

        if out.active_flags.corner_hold && !prev_corner {
            report.corner_holds += 1;
        }
        prev_corner = out.active_flags.corner_hold;

        if out.active_flags.slip_hold && !prev_slip {
            report.slip_holds += 1;
        }
        prev_slip = out.active_flags.slip_hold;

        if let Some(cmd) = out.command {
            if out.active_flags.kickdown {
                report.kickdowns += 1;
            }
            match cmd.direction {
                ShiftDirection::Up => {
                    report.upshifts += 1;
                    let next = match frame.gear {
                        Gear::Neutral => Gear::Forward(1),
                        Gear::Forward(g) => {
                            let ng = g.saturating_add(1);
                            report.max_gear_commanded = report.max_gear_commanded.max(ng);
                            Gear::Forward(ng)
                        }
                        other => other,
                    };
                    simulated_gear_override = Some(next);
                }
                ShiftDirection::Down => {
                    report.downshifts += 1;
                    if let Gear::Forward(g) = frame.gear {
                        if g > 1 {
                            simulated_gear_override = Some(Gear::Forward(g - 1));
                        }
                    }
                }
            }

            if let Some((prev_dir, prev_t)) = last_shift {
                if prev_dir != cmd.direction && (frame.timestamp_s - prev_t) < 0.8 {
                    report.hunting_events += 1;
                }
            }
            last_shift = Some((cmd.direction, frame.timestamp_s));
            report.events.push(format!(
                "[{:6.2}s] {:?} from {} — {}",
                frame.timestamp_s, cmd.direction, frame.gear, cmd.reason
            ));
        }
    }

    report
}
