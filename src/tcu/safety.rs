//! Safety interlock evaluation for Assetto Corsa EVO telemetry.

use serde::{Deserialize, Serialize};

use crate::telemetry::{EngineType, Gear, SimStatus, TelemetryFrame};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SafetyHoldReason {
    NotLive(SimStatus),
    InGameAutoShiftOn,
    ElectricVehicle,
    EngineOff,
    AiControlled,
    InPitBox,
    ControlLocked,
    InReverse,
}

impl SafetyHoldReason {
    pub fn short_label(self) -> &'static str {
        match self {
            SafetyHoldReason::NotLive(SimStatus::Off) => "GAME OFF",
            SafetyHoldReason::NotLive(SimStatus::Pause) => "PAUSED",
            SafetyHoldReason::NotLive(SimStatus::Replay) => "REPLAY",
            SafetyHoldReason::NotLive(_) => "MENU",
            SafetyHoldReason::InGameAutoShiftOn => "AUTO-SHIFT ON",
            SafetyHoldReason::ElectricVehicle => "EV STANDBY",
            SafetyHoldReason::EngineOff => "ENGINE OFF",
            SafetyHoldReason::AiControlled => "AI ACTIVE",
            SafetyHoldReason::InPitBox => "PIT BOX",
            SafetyHoldReason::ControlLocked => "LOCKED",
            SafetyHoldReason::InReverse => "REVERSE",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            SafetyHoldReason::NotLive(SimStatus::Pause) => "Session paused — TCU on standby",
            SafetyHoldReason::NotLive(SimStatus::Replay) => "Replay active — TCU on standby",
            SafetyHoldReason::NotLive(SimStatus::Off) => "Simulator idle — waiting for live session",
            SafetyHoldReason::NotLive(_) => "Not in live driving session — TCU on standby",
            SafetyHoldReason::InGameAutoShiftOn => {
                "Disable In-Game Auto-Shift in AC EVO Assists to avoid conflicting shifts!"
            }
            SafetyHoldReason::ElectricVehicle => {
                "Electric Vehicle (EV) detected — gearbox shifting paused"
            }
            SafetyHoldReason::EngineOff => "Engine is not running — TCU on standby",
            SafetyHoldReason::AiControlled => "AI is driving the car — TCU on standby",
            SafetyHoldReason::InPitBox => "Car is in the pit box — TCU on standby",
            SafetyHoldReason::ControlLocked => "Controls locked by simulator — TCU on standby",
            SafetyHoldReason::InReverse => "Reverse gear engaged — TCU on standby",
        }
    }
}

/// Evaluate hard safety interlocks. Returning `Some(reason)` suppresses all automatic shifts.
pub fn evaluate_safety(frame: &TelemetryFrame) -> Option<SafetyHoldReason> {
    if frame.status != SimStatus::Live {
        return Some(SafetyHoldReason::NotLive(frame.status));
    }
    if frame.auto_shifter_on || frame.assists_auto_gear {
        return Some(SafetyHoldReason::InGameAutoShiftOn);
    }
    if frame.engine_type == EngineType::ElectricMotor {
        return Some(SafetyHoldReason::ElectricVehicle);
    }
    if !frame.is_engine_running || !frame.ignition_on || frame.starter_engine_on {
        return Some(SafetyHoldReason::EngineOff);
    }
    if frame.is_ai_controlled {
        return Some(SafetyHoldReason::AiControlled);
    }
    if frame.is_in_pit_box {
        return Some(SafetyHoldReason::InPitBox);
    }
    if frame.control_lock_time > 0.01 {
        return Some(SafetyHoldReason::ControlLocked);
    }
    if frame.gear == Gear::Reverse {
        return Some(SafetyHoldReason::InReverse);
    }
    None
}

/// Advisory (non-blocking) check warning players when in-game Auto-Clutch is off.
pub fn is_auto_clutch_disabled(frame: &TelemetryFrame) -> bool {
    frame.status == SimStatus::Live
        && frame.engine_type == EngineType::InternalCombustion
        && !frame.assists_auto_clutch
}
