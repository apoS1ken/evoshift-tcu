# EvoShift TCU — Architecture & Algorithm Reference (v1.0.0)

Deep technical documentation covering the runtime topology, AC EVO shared memory contract, TCU control algorithms, Win32 transparent overlay engineering, and persistent JSON schemas.

- Back to [README](../README.md) · [User Guide](USER_GUIDE.md) · [Contributing](CONTRIBUTING.md)

---

## 1. System Architecture

EvoShift TCU runs a decoupled two-thread architecture so UI rendering never stalls telemetry polling or shift execution:

```mermaid
flowchart LR
    subgraph AC_EVO["Assetto Corsa EVO Process"]
        SM["Shared Memory\nLocal\\acevo_pmf_physics\nLocal\\acevo_pmf_graphics\nLocal\\acevo_pmf_static"]
        GAME_IN["Keyboard Input Queue"]
    end

    subgraph WORKER["200 Hz Worker Thread (5 ms tick)"]
        READER["SharedMemoryReader\n(FILE_MAP_READ only)"]
        TCU["TcuEngine\n(ASIS + Guards + Learners)"]
        ACTUATOR["WinSendInputActuator\n(Focus Guard + ScanCode)"]
        HOTKEYS["HotkeyPoller\n(GetAsyncKeyState)"]
        PAD["GamepadPoller\n(XInputGetState)"]
        AUDIO["AudioFeedback\n(bg winmm.dll thread)"]
        REC["TelemetryRecorder\n(20 Hz + events JSONL)"]
    end

    subgraph UI["Main Thread (eframe 0.31 + Win32)"]
        MAIN_WIN["Main Window\n(off-screen hide [-32000,-32000])"]
        HUD_VP["Child Viewport: EvoShift HUD\n(Design C / FullCard)"]
        WIN_HUD["WinHudController\n(DWM + LWA_ALPHA + drag)"]
    end

    SHARED["Arc<RwLock<SharedAppState>>\n+ crossbeam_channel<WorkerCommand>"]

    SM -->|"read_unaligned"| READER
    READER --> TCU
    HOTKEYS --> SHARED
    PAD --> SHARED
    TCU --> ACTUATOR
    ACTUATOR -->|"SendInput"| GAME_IN
    TCU --> REC
    TCU --> AUDIO
    TCU --> SHARED
    SHARED --> MAIN_WIN
    SHARED --> HUD_VP
    HUD_VP --> WIN_HUD
```

### Process Lifecycle & Single-Instance Model
- Built with `#![cfg_attr(not(test), windows_subsystem = "windows")]` so launching via Steam produces zero console windows.
- `main()` splits CLI args on `--`: any command after `--` (Steam's `-- %command%`) is spawned directly via `std::process::Command` **before** checking the single-instance mutex so the game always launches.
- `SingleInstanceGuard` acquires `Local\EvoShiftTCU_SingleInstance_Mutex`. If another instance is already running and the user launched manually (without `--minimized` / `--tray`), `WakeEvent::signal_existing()` signals `Local\EvoShiftTCU_ShowWindow_Event` so the existing window surfaces cleanly.
- `--auto-exit` terminates the app **5 s** after AC EVO disconnects, or **180 s** after startup if no connection is ever established.

---

## 2. Module & File Map

| Path | Responsibility |
| :--- | :--- |
| `src/lib.rs` | Library crate root exporting `audio`, `config`, `input`, `recorder`, `tcu`, `telemetry`. |
| `src/main.rs` | Entry point, Steam `-- %command%` launcher, single-instance mutex, wake event, 200 Hz worker loop, auto-exit logic. |
| `src/audio/mod.rs` | Zero-file 44.1 kHz 16-bit mono PCM WAV synthesizer played via `winmm.dll` `PlaySoundW` on a background thread. |
| `src/config/mod.rs` | `DriveMode`, `TransmissionStyle`, `KeySendMode`, `InputStyle`, `GamepadModeBinding`, `HudStyle`, `AppConfig`, `CarProfile`, `infer_transmission_style()`, `format_steam_launch_option()`. |
| `src/config/storage.rs` | Portable-or-`%APPDATA%\EvoShiftTCU` resolution, filename sanitization, atomic `.json.tmp` writes, profile loading with auto-inference. |
| `src/input/mod.rs` | `ShiftDirection`, `ShiftCommand`, `ShiftActuator` trait, `is_printable_chat_vk()`, VK key-name formatting helpers (`F1`–`F24`). |
| `src/input/send_input.rs` | Win32 `SendInput` (`VkAndScanCode` / `ScanCodeOnly`), AC EVO foreground-window focus guard, UIPI warning detection, `Drop` key-up safeguard. |
| `src/input/hotkeys.rs` | Edge-triggered `GetAsyncKeyState` poller for `Insert` / `F8` / `F9` / `F10` and UI key-bind capture. |
| `src/input/gamepad.rs` | Read-only `XInputGetState` poller across controllers `0..=3` with 250 ms debounce (default `L3`). |
| `src/input/raw_hid.rs` | Universal Windows Raw Input HID monitor (`RIDEV_INPUTSINK` + `hid.dll`, 128+ buttons) on a message-only daemon thread for wheels, button boxes & DirectInput pads. |
| `src/recorder/mod.rs` | 20 Hz + immediate event JSONL writer, 200 Hz `SessionSummaryAccumulator` (`*_summary.txt`), and offline `replay_frames()`. |
| `src/telemetry/mod.rs` | Normalized `Gear`, `SimStatus`, `EngineType`, and `TelemetryFrame` types. |
| `src/telemetry/raw_structs.rs` | Exact `#[repr(C, packed(4))]` AC EVO structs (`wrapper.hpp` layout) and 8 compile-time size assertions. |
| `src/telemetry/shared_memory.rs` | Strictly read-only `OpenFileMappingW(FILE_MAP_READ)` reader with 500 ms reconnect interval and 3 s `AC_OFF` disconnect grace. |
| `src/tcu/mod.rs` | `TcuEngine` state machine, closed-loop shift confirmation, predictive upshift, 2-stage kickdown, corner-only ABS/ESC, dynamic KZM manual override. |
| `src/tcu/modes.rs` | `ModeParams` 2D curves, upward-only ASIS blending, `TransmissionStyleParams::for_style_and_mode` Drivelogic overrides, `AutoSync` mode mapping. |
| `src/tcu/aggression.rs` | ZF 8HP ASIS continuous aggression tracker (fast attack `1.60/s`, `2.25 s` hold, slow decay `0.14/s`). |
| `src/tcu/car_learner.rs` | Self-calibrating per-car learner: idle RPM anti-lug floor, 2.5% RPM bucket WOT torque/boost curves, wheel-force crossover upshifts (`T(cur) * r_cur == T(next) * r_next`), turbo spool floor, closed-loop shift latency, and robust lateral/brake grip envelopes. |
| `src/tcu/gear_learner.rs` | Live `rpm / speed_kmh` EMA learner with outlier rejection and downshift RPM prediction. |
| `src/tcu/gear_map.rs` | 1st-gear shaping, learned step-ratio compensation, and tall overdrive gear lockout (7/8+ speeds). |
| `src/tcu/guards.rs` | `ThrottleTracker` (EMA + 2-stage kickdown + N→1 launch), `CornerHoldGuard`, `CoastAndBrakeHoldGuard`, `DecelTracker`, `RpmRateTracker`, turbo helpers, wheelspin & grade logic. |
| `src/tcu/power_learner.rs` | Safe live WOT BHP power-curve learner (5% RPM buckets `10..=19`) and peak turbo boost tracker. |
| `src/tcu/safety.rs` | Hard `SafetyHoldReason` interlocks and advisory `is_auto_clutch_disabled()` check. |
| `src/ui/mod.rs` | `EvoShiftApp`, `SharedAppState`, `UiSnapshot`, `WorkerCommand`, root `eframe` loop, off-screen hide orchestration. |
| `src/ui/main_window.rs` | 4-tab control panel (`Dashboard`, `Controls & Setup`, `Tuning & Profiles`, `Diagnostics & Recorder`), persistent Quick Mode Bar, Steam Auto-Launch copy card. |
| `src/ui/hud_overlay.rs` | Design C `AcEvoAddon` compact transparent pill + 3 aggression bars and `FullCard` HUD rendering. |
| `src/ui/win_hud.rs` | Native Win32 controller for the `EvoShift HUD` child viewport (DWM transparency, `LWA_ALPHA`, `WS_EX_TRANSPARENT`, focus-free drag). |
| `examples/replay_jsonl.rs` | CLI tool to replay recorded `.jsonl` sessions through `GearRatioLearner` and `TcuEngine`. |
| `tests/tcu_scenarios.rs` | 42 unit & scenario tests covering guards, modes, ASIS, power learner, turbo, kickdown, smart manual override, airborne/kerb hold, HID matching, and safety interlocks. |

---

## 3. AC EVO Shared Memory Contract (`src/telemetry/`)

EvoShift TCU maps three named segments with **`OpenFileMappingW(FILE_MAP_READ, 0, name)`** only. `CreateFileMappingW` is **never** called (creating the mapping before AC EVO starts locks out the simulator with `MapViewOfFile failed: access denied`).

- `Local\acevo_pmf_physics` → `SPageFilePhysics`
- `Local\acevo_pmf_graphics` → `SPageFileGraphicEvo`
- `Local\acevo_pmf_static` → `SPageFileStaticEvo`

### ABI Safety Guarantees
- All structs use `#[repr(C, packed(4))]`, matching `wrapper.hpp`.
- All C++ `bool` fields are typed as `u8` to prevent invalid-enum-bitpattern UB.
- Reads use `std::ptr::read_unaligned`.
- 8 compile-time assertions verify exact nested struct sizes:
  - `SMEvoTyreState == 256`, `SMEvoDamageState == 128`, `SMEvoPitInfo == 64`, `SMEvoElectronics == 128`, `SMEvoInstrumentation == 128`, `SMEvoSessionState == 256`, `SMEvoTimingState == 256`, `SMEvoAssistsState == 64`.

### Verified AC EVO Telemetry Quirks
1. **Inverted clutch value:** `clutch == 1.0` means **engaged** (pedal released); `0.0` means **pressed**. Both `GearRatioLearner`, `PowerCurveLearner`, `RpmRateTracker`, and `is_ratio_wheelspin()` check `clutch >= 0.90`.
2. **Intermediate `Neutral` on every shift:** AC EVO reports `Gear::Neutral` for ~70–200 ms between gears. Manual-override detection requires `Neutral` to persist `>= 0.40 s` at `speed_kmh > 10.0` so normal shifts never trigger false overrides.
3. **Longitudinal G axis:** `p.accG[2]` (fallback `g.g_forces_z`) is longitudinal G. `accG[1]` is vertical curb/bump G and is intentionally **not** used.
4. **`car_model` location:** Read from `SPageFileGraphicEvo.car_model` (not static data).
5. **Raw gear encoding:** `0 = Reverse`, `1 = Neutral`, `2+ = Forward(gear - 1)`.

---

## 4. TCU v0.5.0 State Machine & Algorithms

```mermaid
stateDiagram-v2
    [*] --> Disconnected
    Disconnected --> SafetyHold: Shared memory connected & interlock active
    Disconnected --> Active: Connected & Live
    Active --> Disabled: F8 / UI off
    Disabled --> Active: F8 / UI on
    Active --> SafetyHold: Interlock triggered
    SafetyHold --> Active: Interlock cleared
    Active --> Shifting: Automatic ShiftCommand sent
    Shifting --> Active: Gear == target OR 0.35s timeout
    Active --> ManualOverride: External gear change detected
    ManualOverride --> Active: Countdown reaches 0.0s
    ManualOverride --> Shifting: Guard shift (Redline 97.5% / Stall 13%)
    Shifting --> ManualOverride: Guard shift returns remaining >= 3.0s
```

### Mode Parameter Matrix (`src/tcu/modes.rs`)

| Parameter | `ECO` | `COMFORT` / `AUTO-SYNC` | `SPORT` | `TRACK` |
| :--- | :---: | :---: | :---: | :---: |
| Upshift curve `(gas, rpm)` | `(0,0.28) (0.25,0.34) (0.5,0.46) (0.8,0.62) (1,0.84)` | `(0,0.34) (0.25,0.42) (0.5,0.54) (0.8,0.72) (1,0.90)` | `(0,0.60) (0.25,0.68) (0.5,0.80) (0.8,0.91) (1,0.96)` | `(0,0.78) (0.25,0.84) (0.5,0.91) (0.8,0.96) (1,0.98)` |
| Downshift curve `(gas, rpm)` | `(0,0.16) (0.4,0.20) (0.8,0.26) (1,0.36)` | `(0,0.20) (0.4,0.25) (0.8,0.35) (1,0.46)` | `(0,0.42) (0.4,0.48) (0.8,0.58) (1,0.68)` | `(0,0.56) (0.4,0.62) (0.8,0.70) (1,0.78)` |
| `brake_downshift_threshold` | `0.65` | `0.50` | `0.22` | `0.14` |
| `brake_downshift_rpm_frac` | `0.24` | `0.38` | `0.68` | `0.82` |
| `corner_lat_g` / `corner_steer` | `0.72 G` / `0.36` | `0.68 G` / `0.34` | `0.62 G` / `0.32` | `0.58 G` / `0.30` |
| `over_rev_ceiling` | `0.88` | `0.90` | `0.945` | `0.965` |
| `base_cooldown_ms` / `downshift_cooldown_ms` | `420` / `340` | `310` / `240` | `195` / `125` | `140` / `85` |
| `kickdown_rpm_max_frac` | `0.76` | `0.84` | `0.90` | `0.92` |
| `post_brake_hold_s` / `fast_off_hold_s` | `2.0` / `1.6` | `2.2` / `1.8` | `2.8` / `2.3` | `3.8` / `3.0` |
| `aggression_range` | `(0.00, 0.35)` | `(0.05, 0.72)` | `(0.55, 0.98)` | `(0.90, 1.00)` |
| `allow_zero_gas_upshift` | `true` | `true` | `false` | `false` |
| `reversal_lock_s` | `2.4` | `1.48` | `1.65` | `1.60` |
| `throttle_tau_mult` | `1.45` | `1.20` | `0.78` | `0.52` |

### Key Control Subsystems
1. **ZF ASIS Aggression & Upward-Only Blending (`aggression.rs`, `modes.rs`):**
   - `effective_load = clamp(gas + max(agg - gas, 0) * 0.55, 0, 1)`.
   - Never lowers 100% WOT upshift RPM below the mode's WOT target.
   - Attack `1.60/s`, off-throttle hold `2.25 s`, decay `0.14/s` (~11× slower than attack).
2. **Gear Ratio Learner (`gear_learner.rs`):**
   - Observes `rpm / speed_kmh` when `time_since_shift >= 0.40 s`, `speed >= 15 km/h`, `clutch >= 0.90`, `slip <= 0.15`, `rpm >= 1000`.
   - Adaptive EMA: `α = 0.20` (`< 20` samples), `0.05` (`< 100`), `0.01` (`≥ 100`); rejects `> 25%` outliers after 15 samples.
3. **Per-Gear Shaping & Overdrive Lockout (`gear_map.rs`):**
   - Adjusts 1st-gear upshift (`-5%` gentle, `+2%` WOT) and compensates wide (`< 0.72`) or tight (`> 0.82`) learned gear steps.
   - `TRACK` locks 7th/8th overdrive gears below `94%` RPM; `SPORT` gates top/sub-overdrive by speed and RPM (`155 km/h / 86%`, `120 km/h / 78%`); `COMFORT`/`ECO` enforce anti-lug floors (`90 km/h` / `68 km/h`).
4. **Bounded WOT BHP Power-Curve Learner (`power_learner.rs`):**
   - Buckets `rpm_frac` into 5% bins (`10..=19`, covering `50%..100%`) when `gear >= 2`, `gas >= 0.90`, `clutch >= 0.90`, `slip <= 0.15`, `bhp >= 30`.
   - Asymmetric upper-envelope EMA (`0.25` rising / `0.05` falling) avoids transient dips dragging peak BHP down.
   - Active in `SPORT`/`TRACK` at `smooth_gas >= 0.92` only after `>= 40` total samples and `>= 2` populated upper buckets (`>= 16`). Clamped to `[0.86, 0.98]` and `±0.05` around the mode target.
5. **Turbo Boost Awareness (`guards.rs`):**
   - Engages only when `max_boost_seen_bar >= 0.35`.
   - `is_turbo_loaded` (`>= 45%` peak boost) extends `fast_off_hold_s` by `1.20x` in `SPORT`/`TRACK`.
   - `is_turbo_lag_zone` (`< 25%` peak boost, `gas >= 0.70`, `rpm_frac < 0.55`) adds `+0.05` to `kickdown_rpm_max_frac`.
6. **Predictive `dRPM/dt` Upshift Lead (`guards.rs`, `tcu/mod.rs`):**
   - Leads upshifts during engaged WOT (`gas >= 0.70`, `clutch >= 0.90`, `!slip_hold`, `dRPM/dt > 400 rpm/s`), capped at `+0.055` RPM fraction:
   - `TRACK`: `0.095 s` · `SPORT`: `0.080 s` · `COMFORT`/`AUTO-SYNC`: `0.050 s` · `ECO`: `0.000 s`.
7. **2-Stage Kickdown (`guards.rs`, `tcu/mod.rs`):**
   - `Soft`: `gas >= 0.75`, rate `>= 1.8/s` (or rapid jump from `< 0.72` smooth gas). Disabled in `ECO` and under mid-corner shift-lock; lands `<= 76%` RPM and clears after 1 gear drop.
   - `Full`: `gas >= 0.92`, rate `>= 2.2/s`. Bypasses mid-corner shift-lock and style delay; landing cap `<= 0.90` (`TRACK`), `0.88` (`SPORT`), `0.82` (`COMFORT`/`ECO`).
8. **Speed-Derivative `DecelTracker` & Corner-Only ABS/ESC (`guards.rs`, `tcu/mod.rs`):**
   - `raw_decel = clamp(-(v_now - v_prev) / (dt * 35.316), 0, 2.5)` smoothed with `τ = 0.10 s`.
   - `decel_g >= 0.85`: raises brake-downshift RPM target `+0.05` (max `0.88`) and bypasses decision delay.
   - `decel_g < 0.35` (`speed > 25 km/h`): softens target `-0.05` (min `0.20`).
   - Stability softening (`-0.03` RPM target and `-0.03` over-rev ceiling) fires **only** on `esc_active || (abs_in_action && |lat_g| >= 0.45)`, preserving full straight-line ABS braking performance.
9. **Mid-Corner Shift-Lock & Wheelspin Protection:**
   - Normal and Soft kickdown downshifts are suppressed when `|lat_g| >= 0.90`, `brake < 0.30`, and `rpm_frac >= 0.38`.
   - Ratio-based wheelspin (`rpms > max(expected * 1.28, expected + 1200)`) and TC/slip (`max_slip_ratio > 0.26` or `handbrake > 0.10`) block upshifts **even at redline** to avoid `1→2→3` burnout shifts.
10. **Closed-Loop Shift Confirmation, Late-Shift Grace & Failed Upshift Inference:**
    - Waits for `frame.gear == target_gear` or `SHIFT_CONFIRM_TIMEOUT_S = 0.55 s`.
    - Tracks `last_commanded_shift` with `LATE_SHIFT_GRACE_S = 0.60 s` so a delayed game shift never falsely triggers `ManualOverride`.
    - When `max_gears == 0`, 2 consecutive failed upshifts infer `inferred_max_gear` and persist `profile.max_gears`.
11. **Airborne / Kerb Guard (`AirborneKerbGuard` in `guards.rs`):**
    - Uses `wheelLoad` (`airborne_wheels >= 2` below `50 N` after seeing `> 200 N` load, `speed > 35 km/h`) and `kerbVibration >= 0.35` with a `0.18 s` hold window (`BUMP` badge).
    - Airborne blocks upshifts even at redline, `Full` kickdown, and braking downshifts; kerb hold blocks non-emergency upshifts, `Soft` kickdown, and normal downshifts.
12. **Smart Manual Override (`ManualOverridePolicy`):**
    - Policies: `SmartTemporary` (default `5.0 s`, pauses only in corner/brake/slip, never freezes on WOT, auto-returns after `1.5 s` full stop or `3.0 s` calm cruise), `HoldUntilReturn`, and `Off` (`1.5 s` brief hold).
    - 1-tap mode button (`trigger_mode_tap()`) calls `engine.exit_manual_override()` before cycling modes.
13. **Hard Safety Interlocks (`safety.rs`):**
    - `NotLive` (`Off`/`Pause`/`Replay`/other), `InGameAutoShiftOn`, `ElectricVehicle`, `EngineOff`, `AiControlled`, `InPitBox`, `ControlLocked` (`> 0.01 s`), `InReverse`.

---

## 5. Windows Overlay & Hidden-Window Engineering

### Upstream `eframe 0.31` / `glutin` / `winit 0.30` Bugs Bypassed in `src/ui/win_hud.rs`
1. **`glutin#1717` / `egui#7543`:** `glutin_winit::finalize_window()` strips `transparent(true)` on Windows child viewports, skipping `DwmEnableBlurBehindWindow` and yielding an opaque black rectangle. **Fix:** Replicate DWM per-pixel alpha directly on our own `"EvoShift HUD"` HWND (verified via `GetWindowThreadProcessId` == `GetCurrentProcessId()`) using `DwmEnableBlurBehindWindow(hwnd, CreateRectRgn(0, 0, -1, -1))`.
2. **`winit#2618`:** Toggling `WS_EX_LAYERED` without `SetLayeredWindowAttributes` can hide windows. **Fix:** Call `SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA)` immediately after setting `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED`, toggling `WS_EX_TRANSPARENT` cleanly for click-through.
3. **`egui-winit` focus gate + `winit#4765` / `winit#4825`:** `ViewportCommand::StartDrag` drops unfocused drags, passes a dangling stack pointer in `LPARAM`, and latches `dragging`. **Fix:** Implement focus-free dragging directly with `GetCursorPos`, `GetWindowRect`, `GetAsyncKeyState(VK_LBUTTON)`, and `SetWindowPos(..., SWP_NOSIZE | SWP_NOACTIVATE)`.

### Off-Screen Hidden Startup
Calling `ViewportCommand::Visible(false)` on Windows pauses `eframe`'s `RedrawRequested` loop and freezes child HUD updates / `F10` responsiveness. Instead, EvoShift TCU keeps the root viewport alive off-screen at `[-32000, -32000]` with `with_taskbar(false)` until revealed by `F10` or `WakeEvent`.

---

## 6. Persistent JSON Schemas (`src/config/mod.rs`)

### `config.json` (defaults shown)
```json
{
  "enabled": true,
  "drive_mode": "Comfort",
  "auto_sync_fallback": "Comfort",
  "input_style": "Auto",
  "key_send_mode": "VkAndScanCode",
  "default_transmission_style": "ModernDct",
  "shift_up_vk": 88,
  "shift_down_vk": 90,
  "hotkey_cycle_mode_vk": 45,
  "hotkey_toggle_tcu_vk": 119,
  "hotkey_toggle_hud_vk": 120,
  "hotkey_toggle_window_vk": 121,
  "key_pulse_ms": 45,
  "require_acevo_focused": true,
  "override_duration_s": 5.0,
  "override_policy": "SmartTemporary",
  "override_redline_guard": true,
  "override_stall_guard": true,
  "neutral_launch_assist": true,
  "hud_enabled": true,
  "hide_hud_when_disconnected": true,
  "hud_style": "AcEvoAddon",
  "gamepad_mode_binding": "L3",
  "hid_mode_binding": null,
  "audio_feedback_enabled": true,
  "hud_pos": [40.0, 40.0],
  "hud_scale": 1.0,
  "hud_opacity": 0.88
}
```

### `profiles/<car_model>.json`
```json
{
  "car_model": "mercedes-amg_gt_63",
  "transmission_style": "SportAt",
  "learned_ratios": { "1": 131.3, "2": 80.3, "3": 56.6, "4": 40.1 },
  "ratio_samples": { "1": 45, "2": 120, "3": 210, "4": 180 },
  "max_gears": 9,
  "redline_rpm": 7200,
  "rpm_offset_pct": 0.0,
  "corner_sensitivity": 1.0,
  "power_curve_bhp": { "15": 480.2, "16": 545.8, "17": 602.1 },
  "power_curve_samples": { "15": 12, "16": 18, "17": 24 },
  "learned_peak_power_rpm_frac": 0.875,
  "max_boost_seen_bar": 1.35
}
```
*(All example values are illustrative; actual profiles are created automatically during driving.)*
