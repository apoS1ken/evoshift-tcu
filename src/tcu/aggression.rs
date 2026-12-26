//! Continuous adaptive driver aggression index (ZF 8HP ASIS / BeamNG-style).
//!
//! Ramps up rapidly on throttle stabs, hard braking, and cornering G-loads, holds
//! steady across brief lift-offs, and decays ~11× slower when returning to cruising.

use crate::config::DriveMode;
use crate::telemetry::TelemetryFrame;

const ATTACK_RATE_PER_S: f32 = 1.60;
const DECAY_RATE_PER_S: f32 = 0.14;
const HOLD_OFF_THROTTLE_S: f64 = 2.25;

pub struct AggressionTracker {
    value: f32,
    hold_until_s: f64,
    initialized: bool,
}

impl Default for AggressionTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl AggressionTracker {
    pub fn new() -> Self {
        Self {
            value: 0.0,
            hold_until_s: -10.0,
            initialized: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn update(
        &mut self,
        frame: &TelemetryFrame,
        dt_s: f64,
        now_s: f64,
        smooth_gas: f32,
        raw_d_gas_dt: f32,
        range: (f32, f32),
    ) -> f32 {
        self.update_for_mode(
            frame,
            dt_s,
            now_s,
            smooth_gas,
            raw_d_gas_dt,
            0.0,
            range,
            DriveMode::Sport,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_for_mode(
        &mut self,
        frame: &TelemetryFrame,
        dt_s: f64,
        now_s: f64,
        smooth_gas: f32,
        raw_d_gas_dt: f32,
        raw_d_brake_dt: f32,
        range: (f32, f32),
        mode: DriveMode,
        fast_off_active: bool,
    ) -> f32 {
        let (min_a, max_a) = range;
        if !self.initialized {
            self.value = min_a;
            self.initialized = true;
        }
        // Immediately reflect mode switches (e.g., Comfort -> Sport wakes up, Track -> Eco calms down).
        if self.value < min_a {
            self.value = min_a;
        } else if self.value > max_a {
            self.value = max_a;
        }

        let mut throttle_demand = (smooth_gas * 0.90).clamp(0.0, 1.0);
        if raw_d_gas_dt > 1.8 && frame.gas > 0.50 {
            throttle_demand = throttle_demand.max(0.95);
        }
        let mut brake_demand = if frame.brake > 0.30 && frame.speed_kmh > 20.0 {
            ((frame.brake - 0.20) * 1.15).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Panic/threshold brake-rate anticipation (Toyota GR-DAT style).
        if raw_d_brake_dt >= 3.2 && frame.brake >= 0.35 && frame.speed_kmh > 35.0 {
            brake_demand = brake_demand.max(0.95);
        }
        let corner_demand = if frame.speed_kmh > 25.0 && frame.lat_g.abs() > 0.35 {
            ((frame.lat_g.abs() - 0.30) * 1.10).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let mut target = throttle_demand
            .max(brake_demand)
            .max(corner_demand)
            .clamp(min_a, max_a);

        // Low-speed / pit / stop-and-go calm cap in Eco & Comfort.
        if matches!(mode, DriveMode::Eco | DriveMode::Comfort | DriveMode::AutoSync)
            && frame.speed_kmh < 25.0
            && frame.gas < 0.55
            && frame.brake < 0.30
        {
            target = target.min(0.30_f32.max(min_a));
        }

        let is_fast_off = fast_off_active || (raw_d_gas_dt < -2.2 && frame.gas < 0.35);
        let is_gentle_liftoff =
            matches!(mode, DriveMode::Eco | DriveMode::Comfort | DriveMode::AutoSync)
                && !is_fast_off
                && frame.gas < 0.25
                && frame.brake < 0.10
                && frame.lat_g.abs() < 0.30;

        let dt = dt_s.clamp(0.0, 0.25) as f32;
        if target > self.value {
            self.value = (self.value + ATTACK_RATE_PER_S * dt).min(target);
            if target > min_a + 0.15 {
                self.hold_until_s = now_s + HOLD_OFF_THROTTLE_S;
            }
        } else if is_gentle_liftoff {
            let gentle_hold_s = if mode == DriveMode::Eco { 0.45 } else { 0.75 };
            let gentle_decay = if mode == DriveMode::Eco { 0.40 } else { 0.28 };
            self.hold_until_s = self.hold_until_s.min(now_s + gentle_hold_s);
            if now_s >= self.hold_until_s {
                self.value = (self.value - gentle_decay * dt).max(target);
            }
        } else if now_s >= self.hold_until_s {
            self.value = (self.value - DECAY_RATE_PER_S * dt).max(target);
        }

        self.value
    }
}
