# Changelog

All notable changes to **EvoShift TCU** are documented in this file.

## [1.0.0] — 2026-12-27
### First Public Release
First stable public release of **EvoShift TCU** for Assetto Corsa EVO (`MIT` license, Windows 10/11 x64).

- Includes all features and fixes developed across `v0.1.0` – `v0.7.0` below, verified with **67/67** automated unit & scenario tests, **44/44** closed-loop virtual-gearbox scenarios (`evoshift_eval`, 11/11 mode separation, `Profile Health: OK`), and **0** `clippy -D warnings`.
- Added GitHub Actions CI (`.github/workflows/ci.yml`) and automated static Release pipeline (`.github/workflows/release.yml`) with MSVC `dumpbin /dependents` zero-DLL auditing, clean `.zip` packaging, and `SHA256SUMS.txt` generation.
- Added [SECURITY.md](SECURITY.md) (read-only shared memory design, Windows SmartScreen & SHA-256 verification) and structured GitHub Issue templates (`.github/ISSUE_TEMPLATE/`).
- Synchronized `README.md`, `docs/USER_GUIDE.md`, `docs/TR_KULLANIM.md`, `docs/ARCHITECTURE.md`, and `docs/CONTRIBUTING.md` to `v1.0.0`, including honest AI-assisted development disclosure.

## [0.7.0] — 2026-12-23
### Added
- **Closed-Loop Replay & Invariant Evaluator (`src/bin/evoshift_eval/`):** Standalone developer CLI (adds 0 bytes to `evoshift-tcu.exe`) running 60 Hz closed-loop virtual-gearbox replays across all real AC EVO `.jsonl` recordings, 6 synthetic stress archetypes, and Adaptive ON/OFF A/B comparisons (~145 min simulated in ~1.7s, 44/44 PASS, 11/11 mode separation).
- **Adaptive Learning Toggle (`adaptive_learning_enabled`):** Added checkbox in `Tuning & Profiles` → `Active Vehicle Profile` (default `true`). Disabling uses pure static mode curves while keeping `GearRatioLearner` active for downshift over-rev protection.
- **Self-Calibrating Per-Car Adaptive TCU (`src/tcu/car_learner.rs`):**
  - Learns per-car idle RPM anti-lug floor (`learned_idle_rpm`), 2.5% RPM bucket WOT torque & boost curves (`torque_curve_nm`, `boost_curve_bar`), peak torque RPM, turbo spool-up RPM (`learned_spool_rpm_frac`), closed-loop shift latency (`learned_shift_ms_ema`), and robust peak lateral/braking grip envelopes (`learned_peak_lat_g`, `learned_peak_brake_g`; airborne frames excluded).
  - Computes **per-gear wheel-force crossover WOT upshift points** (`T(cur) * r_cur == T(next) * r_next`) with safe clamping and `PowerCurveLearner` fallback.
  - Adapts part-throttle curves for early-torque turbos vs high-rev NA engines, raises turbo spool downshift floor in `SPORT`/`TRACK`/`COMFORT`, scales `Corner Hold` and hard-brake decel thresholds by grip envelope, and tunes `dRPM/dt` upshift lead & shift confirmation timeout from measured shift latency.
  - Ratio-aware overdrive detection in `gear_map.rs` (detects tall 6th gears with ≥ 310 km/h redline speed and enforces anti-lug floor).
  - Compact `Auto-Learned Vehicle Adaptation` summary grid in `Tuning & Profiles` and `Adaptation:` line in session recorder summaries.
  - High-quality 200 Hz calibration conditioning (`CarLearnerState`): `0.25 s` sustained WOT/lateral/brake gates, `dt`-based slow asymmetric grip decay (`180 s` down), plateau-onset peak torque detection (`≥ 95%` max torque lowest bucket), and breadth-gated confidence scoring across mid + upper RPM buckets.
  - Optional **`Show adaptation indicator on HUD`** toggle (`hud_show_adaptation`, default `true`): subtle 4 px pulsing dot on Design C while learning (`< 70%` confidence) with a 1.1 s completion border flash (zero clutter once calibrated), and `LEARN XX%` / `OPT` readout on Classic Full Card.
- **First-Class `MANUAL` Mode + Per-Car Mode Memory:**
  - Added `DriveMode::Manual` (`TcuState::ManualMode`, sleek steel pill on Design C HUD with 0 underline bars, descending double-chime `580 → 420 Hz` audio cue).
  - Emits zero automatic shifts while continuing passive background car learning.
  - Added `preferred_mode` per-car recall (`remember_mode_per_car`, preserved across `Reset Learned Data`) and `include_manual_in_cycle` toggle.
- **Online Chat Printable-Key Warning & Auto-Bind Helpers:**
  - Added `is_printable_chat_vk` warning when letters/digits/punctuation are bound as shift keys (prevents typing into AC EVO online chat).
  - Extended `vk_to_name` to support **`F13`–`F24`** (`0x7C`–`0x87`).
  - Added one-click **`Preset: PgUp / PgDn`**, **`Preset: F13 / F14`**, and 3-second **`Send Up (3s)` / `Send Down (3s)`** auto-bind helpers inside `Controls & Setup`.

### Fixed
- **Unlearned `2->1` Over-Rev Fallback & Kickdown Headroom Anti-Bounce (`gear_learner.rs`, `src/tcu/mod.rs`):** Raised unlearned downshift ratio fallback (`G2->G1: 1.55x -> 1.72x`, `G3+: 1.38x -> 1.42x`) to eliminate brake over-rev on wide first gears (e.g., AMG GT 63 `105.5%`), coupled kickdown & acceleration downshift landing caps to `target_wot_up` (including adaptive turbo crossover) plus a `0.18s` `lon_g` lead, and required raw `frame.gas >= 0.90` on the post-kickdown reversal-lock bypass so lift-off EMA lag cannot trigger immediate upshifts.
- **Fail-Safe Gear Ratio & Curve Sanitization (`gear_learner.rs`, `car_learner.rs`, `storage.rs`, `guards.rs`):** Enforced strict monotonicity on learned gear ratios (`observe_checked` + 60-tick self-healing re-seed + longest-decreasing-subsequence load sanitizer), blocked phantom high-speed ratio wheelspin checks unless monotonic and low-speed/slipping, rejected rev-limiter fuel-cut torque/power plunges (`is_rpm_limiter_on`, `rpm_frac > 0.965`, and `>40%` upper-bucket plunge with load sanitizer), and tightened adaptive parameter clamps (`part_throttle_*_delta = 0.0`, `anti_lug [0.15, 0.24]`, `corner_lat_g_scale [1.00, 1.45]`, `hard_brake_decel_threshold [0.85, 1.35]`, `optimal_wot_upshift_frac >= 0.88`).
- **Throttle-Stomp Upshift & Short-Gear Kickdown Bounce (`src/tcu/mod.rs`):** Used `smooth_gas.max(frame.gas)` for upshift thresholds plus `throttle_rising_fast` hold to stop premature upshifts on sudden stomps; added gear-aware kickdown landing caps (`G1`: Soft suppressed at `>=42 km/h` / `>=45%` RPM and capped `0.68`/`0.75`, `G2`: capped `0.78`/`0.87`) and extended the short-1st guard to normal non-brake downshifts.
- **Process-Aware `--auto-exit` (`src/main.rs`):** Checks live `AssettoCorsaEVO.exe` process existence via `EnumProcesses` (and spawned child handle) instead of shared memory connectivity alone — spending time in menus, garage, or car customization no longer terminates EvoShift prematurely.
- **Phantom Post-WOT-Upshift `OVER-REV BLOCK` Logs:** Added `recent_upshift_lock` guard on normal downshift evaluation during the reversal-lock window (when not braking heavily) so immediate post-upshift frames never emit spurious over-rev blocks.

### Changed
- **Cross-Mode Shift Stability:** Raised base hysteresis gap (`0.12 → 0.15`), tightened mode cooldowns/reversal locks/throttle smoothing across `ECO`/`COMFORT`/`SPORT`/`TRACK`, raised coast upshift spacing (`1.00 s → 1.45 s`), and added a normal-downshift dwell filter (`ECO` 180 ms, `COMFORT` 140 ms, `SPORT` 90 ms, `TRACK` 60 ms) to eliminate jitter downshifts.
- **Near-Redline Full Kickdown:** Allowed `KickdownLevel::Full` (100% WOT stomp) to drop cleanly into the lowest safe gear right below redline (`TRACK` 95.5%, `SPORT` 94.5%, `COMFORT` 93.0%, `ECO` 90.0%, capped at `95.8%` / `92.5%` under ESC/corner ABS), chained rapid multi-gear full kickdowns (`0.70x` cooldown), and enabled clean post-kickdown WOT upshifts past the reversal lock once settled (`>= 0.35 s`).
- **7 OEM TCU Driving-Feel Upgrades:** Mode-shaped non-linear load & aggression blending (`powf`), gentle lift-off vs fast-off separation (`Eco`/`Comfort`), `dBrake/dt` panic brake anticipation (`BrakeRateTracker`), wheel-lockup downshift prevention (`WheelLockGuard` reading AC EVO `tyre_*.lock` + slip fallback), steering-unwind corner-exit release (`CornerHoldGuard::update_with_unwind`), low-speed `< 25 km/h` calm cap, and top-gear aero-drag anti-hunting guard (`TopGearDragGuard`).

## [0.6.0] — 2026-12-23
### Added
- **Smart Manual Override Overhaul (`ManualOverridePolicy`):**
  - 3 selectable policies: `SmartTemporary` (default `5.0 s`), `HoldUntilReturn` (Sector M), and `Off` (`1.5 s` brief hold).
  - **1-Tap Instant Exit:** Pressing `L3`, `Insert`, or your bound wheel/HID button once exits Manual Override back to Auto without changing drive modes.
  - **Full-Stop & Steady-Cruise Auto-Return:** Exits automatically after `1.5 s` stopped (`< 5 km/h` in 1st/N) under every policy, or after `3.0 s` of calm cruising in `SmartTemporary`.
  - **Design C HUD Countdown Bar:** Replaces the 3 aggression pips with a sleek 3 px remaining-time bar while in `OVERRIDE M`.
- **Airborne / Kerb Guard (`AirborneKerbGuard`, `BUMP` flag):** Monitors `wheelLoad` (with `seen_nonzero_wheel_load` safety gate) and `kerbVibration` (`0.18 s` hold) to block mid-air and heavy kerb-strike mis-shifts. Backward-compatible `#[serde(default)]` telemetry fields keep legacy JSONL recordings readable.
- **Universal Raw Input HID Controller Support (`src/input/raw_hid.rs`):** Background message-only `RIDEV_INPUTSINK` + `hid.dll` listener supporting 128+ buttons on steering wheels (Logitech, Thrustmaster, Fanatec, Moza, Simucube, Simagic), button boxes, and DirectInput controllers with one-click `Bind Button` UI capture and shared `280 ms` debounce.

### Fixed
- **WOT Freeze in Manual Override:** Removed `gas >= 0.80` from the countdown pause condition so overtaking under full throttle no longer freezes you in Manual indefinitely.
- **Late-Shift False Manual Trigger:** Raised `SHIFT_CONFIRM_TIMEOUT_S` from `0.35 s` to `0.55 s`, preserved `last_forward_gear` across intermediate `Neutral`, and added a `0.60 s` grace window matching `last_commanded_shift`.

## [0.5.0] — 2026-12-23
### Added
- **2-Stage Kickdown (`Soft` / `Full`):** Soft passing kickdown (`gas >= 0.75`, `rate >= 1.8/s`, 1 gear, disabled in `ECO`) and Full WOT stomp kickdown (`gas >= 0.92`, `rate >= 2.2/s`, multi-gear).
- **Predictive `dRPM/dt` Upshift Lead:** Eliminates redline bounce in short lower gears (`TRACK` 95 ms, `SPORT` 80 ms, `COMFORT` 50 ms lead, capped at `+5.5%`).
- **Asymmetric Rapid Downshift Cooldowns & Mode-Specific Overrides:** `TRACK` (`80 ms` downshift / `110 ms` upshift) and `SPORT` (`115 ms` / `145 ms`) with Drivelogic-style overrides sharpening `SportAt` cars, plus extra `ECO` smoothing (`2.0 s` reversal lock, `>= 60 ms` delay, `1.25x` hysteresis).
- **Mid-Corner Shift-Lock Guard:** Suppresses normal and soft kickdown downshifts when `|lat_g| >= 0.90G` without braking (`brake < 0.30`, `rpm_frac >= 0.38`).
- **Documentation Suite:** Rewritten `README.md`, `docs/USER_GUIDE.md`, `docs/TR_KULLANIM.md`, `docs/ARCHITECTURE.md`, `docs/CONTRIBUTING.md`, `CHANGELOG.md`, and `.gitignore`.

### Fixed
- **Corner-Only ABS/ESC Softening:** Restricted stability softening (`-3%` brake-downshift RPM target and over-rev ceiling) to `esc_active || (abs_in_action && |lat_g| >= 0.45G)` so straight-line ABS braking no longer nerfs `TRACK` downshifts.
- **Verified AMG GT 63 Replay (326.5 s, 6,203 frames):**
  - `ECO`: 53↑ / 53↓, Hunting `2`, OverRevBlk `0`, Brake `6→5` at `32%`
  - `SPORT`: 43↑ / 43↓, Hunting `2`, Brake `6→5` at `76%`
  - `TRACK`: 46↑ / 46↓, Hunting `2`, Brake `6→5` at `81%`

## [0.4.6] — 2026-12-22
### Fixed
- **Native Win32 Transparent & Draggable HUD (`src/ui/win_hud.rs`):** Bypassed upstream `eframe 0.31` / `glutin#1717` / `egui#7543` black-background bug via direct `DwmEnableBlurBehindWindow(hwnd, CreateRectRgn(0,0,-1,-1))`, `winit#2618` via `SetLayeredWindowAttributes(..., 255, LWA_ALPHA)`, and `winit#4765`/`winit#4825` broken drags via focus-free `GetCursorPos` + `SetWindowPos` dragging.

## [0.4.5] — 2026-12-22
### Fixed
- **Off-Screen Hidden Startup:** Replaced `ViewportCommand::Visible(false)` (which paused `eframe`'s `RedrawRequested` loop on Windows) with off-screen positioning (`[-32000, -32000]`) + `with_taskbar(false)` and `F10` / `WakeEvent` restore.
- **Mode Cycle Order:** Removed `AUTO-SYNC` from `DriveMode::cycle_next()` so cycling cleanly rotates `ECO → COMFORT → SPORT → TRACK → ECO`.

## [0.4.0 – 0.4.4] — 2026-12-22
### Added
- **Design C HUD Overlay (`AcEvoAddon`):** Prefix-free transparent pill matching AC EVO's native electronics row with 3 live aggression bars, plus X/Y pixel nudge controls.
- **Zero-CMD Steam Auto-Launch:** Switched to `#![cfg_attr(not(test), windows_subsystem = "windows")]` and native `--minimized --auto-exit -- %command%` spawning with `SingleInstanceGuard` mutex and `WakeEvent`.
- **Bounded WOT BHP Power-Curve Learner (`power_learner.rs`):** Optimizes `SPORT`/`TRACK` WOT upshifts after ≥ 40 clean WOT samples (clamped to `[0.86, 0.98]` and `±0.05`).
- **Turbo Boost Awareness:** Boost-extended fast-off hold and lag-zone kickdown bonus.
- **XInput Gamepad Mode Cycle (`L3` default) & `Insert` Keyboard Hotkey:** Safe across TR/EN keyboard layouts and unused by AC EVO.
- **Zero-File Synthesized Cockpit Audio (`src/audio/mod.rs`):** 44.1 kHz PCM tones via `winmm.dll` on a dedicated background thread.
- **Fixed-Width `GEAR` Box & Opaque Main Window Fill** (`v0.4.4`).

### Fixed
- **Longitudinal G Axis:** Corrected `lon_g` from `accG[1]` (vertical curb G) to `accG[2]` / `g_forces_z` and added smoothed speed-derivative `DecelTracker`.
- Added `Win32_Security` feature flag for `CreateMutexW` (`v0.4.1`).

## [0.3.1 – 0.3.2] — 2026-12-22
### Added
- **20 Hz Event-Aware Telemetry Recorder & Auto-Summary (`*_summary.txt`):** Automatic session summaries with one-click `Copy Test Summary`.
- **`fast-test` Cargo Profile** for faster compile/test iteration.

### Fixed
- **Live Mode Switching:** Dedicated `SetDriveMode` / `SetEnabled` commands, persistent Quick Mode Bar, unfocused click handling, and HUD flash.
- **Upward-Only ASIS Blending:** Prevented aggression scores from dragging 100% WOT upshift RPM downward below the mode target.
- **Silent Declined Kickdowns:** Suppressed false `OVER-REV BLOCK` alarms when a kickdown is declined under hard WOT acceleration.

## [0.2.0] — 2026-12-22
### Added
- ZF 8HP-inspired **ASIS aggression tracker**, **per-gear threshold shaping & overdrive lockout** (`gear_map.rs`), **dynamic KZM manual override** (pauses under cornering/braking/WOT/slip), `AutoSync` mode mapping (`SPORT+`/`MDM`/`M TRACK` → `TRACK`), and offline `examples/replay_jsonl.rs` analyzer.

## [0.1.0] — 2026-12-22
### Added
- Initial standalone Rust TCU engine with strictly read-only AC EVO shared memory bindings (`raw_structs.rs`, `shared_memory.rs`), `SendInput` scan-code actuator with Focus Guard, `GearRatioLearner`, core safety interlocks, global hotkeys, mini HUD overlay, and portable/`%APPDATA%` JSON storage.
