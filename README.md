# EvoShift TCU

[![CI](https://github.com/apoS1ken/evoshift-tcu/actions/workflows/ci.yml/badge.svg)](https://github.com/apoS1ken/evoshift-tcu/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/apoS1ken/evoshift-tcu?label=release)](https://github.com/apoS1ken/evoshift-tcu/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform: Windows x64](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4.svg)](#)

**EvoShift TCU** is a free, open-source, single-executable (~4.7 MB) smart automatic transmission (Transmission Control Unit) companion app written in Rust for **Assetto Corsa EVO**.

It reads Assetto Corsa EVO's live shared memory telemetry (`Local\acevo_pmf_*`) in strictly **read-only** mode, runs an adaptive **ZF 8HP / Porsche PDK / BMW Drivelogic-inspired** shift controller at ~200 Hz, and sends focus-guarded hardware scan-code key presses (`SendInput`) — working universally with **steering wheels, gamepads, and keyboards** with zero DLL injection, zero vJoy, and zero modified game files.

**Latest version:** `v1.0.0` · **Download:** [GitHub Releases](https://github.com/apoS1ken/evoshift-tcu/releases/latest) · [Overtake.gg](https://www.overtake.gg/downloads/evoshift-tcu-%E2%80%94-smart-automatic-transmission-zf-pdk-style.90363/) · **Demo:** [YouTube](https://youtu.be/7_yw_ye66ZQ) · **License:** [MIT](LICENSE) · **Docs:** [English Guide](docs/USER_GUIDE.md) · [Türkçe Kılavuz](docs/TR_KULLANIM.md)

---

## Demo Video

[![EvoShift TCU Demo Video](https://img.youtube.com/vi/7_yw_ye66ZQ/maxresdefault.jpg)](https://youtu.be/7_yw_ye66ZQ)

*Click the preview above to watch **EvoShift TCU** in action on [YouTube](https://youtu.be/7_yw_ye66ZQ).*

---

## Stock AC EVO Auto vs. EvoShift TCU

| Behavior | Built-in AC EVO Auto | EvoShift TCU (`v1.0.0`) |
| :--- | :--- | :--- |
| **Driving Modes** | Single fixed logic | **6 Modes:** `ECO`, `COMFORT`, `SPORT`, `TRACK`, `AUTO-SYNC`, `MANUAL` |
| **Throttle & Load Response** | Basic RPM trigger | Non-linear 2D load curves + **ZF ASIS aggression** (gentle lift-off vs. fast-off) |
| **Kickdown** | Sluggish / inconsistent | **2-Stage Kickdown** (Soft passing vs. Full WOT) with headroom anti-bounce & `lon_g` lead |
| **Cornering & Braking** | Shifts mid-corner | **Corner Hold** (steering-unwind exit release), `dBrake/dt` panic anticipation, decel-G downshifts |
| **Manual Paddle Use** | Fights your shifts | **Smart Manual Override** (`Smart Temporary` / `Hold Until Return` / `Off` + 1-tap instant exit) |
| **Per-Car Adaptation** | None | Toggleable **Fail-Safe Adaptive Learning** (ratios, torque crossover, idle floor, latency, grip) |
| **Controller Support** | — | Steering Wheels & Button Boxes (Raw HID), Gamepads (XInput `L3`), Keyboard |

---

## Key Features (`v1.0.0`)

- **6 Drive Modes (`ECO`, `COMFORT`, `SPORT`, `TRACK`, `AUTO-SYNC`, `MANUAL`):** First-class `MANUAL` mode emits zero automatic shifts (ideal for stick-shift cars) while continuing passive background learning, with per-car mode memory (`remember_mode_per_car`) and toggleable cycle inclusion (`include_manual_in_cycle`).
- **Fail-Safe Self-Calibrating Per-Car Adaptation (`CarLearner` + ON/OFF Toggle):**
  - Toggleable via **`Adaptive Car Learning`** in `Tuning & Profiles` (disabling uses pure static mode curves while keeping `GearRatioLearner` active for over-rev safety).
  - Learns each vehicle's idle RPM floor, 2.5% RPM bucket WOT torque & boost curves, wheel-force crossover upshift points (`T(cur) * r_cur == T(next) * r_next`), turbo spool-up RPM, closed-loop shift latency (`learned_shift_ms_ema`), and peak lateral/braking grip envelopes.
  - Hardened with strict gear-ratio monotonicity + 60-tick self-healing re-seed, load-time curve sanitization, and rev-limiter fuel-cut plunge immunity (`is_rpm_limiter_on`, `rpm_frac > 0.965`).
- **Headroom-Coupled Kickdown & Over-Rev Protection:** Couples kickdown and acceleration downshift landing caps to the target gear's active WOT upshift point (including adaptive turbo crossover) plus a `0.18 s` `lon_g` lead, eliminating short-gear bounce and `2→1` unlearned brake over-rev (`1.72x` conservative fallback).
- **Online Chat-Safe Shift Key Presets & 3s Auto-Bind:** Warns when printable keys (`A–Z`, `0–9`) are bound (which type into AC EVO online chat on shifts), provides one-click **`Preset: PgUp / PgDn`** and **`Preset: F13 / F14`**, and 3-second **`Send Up (3s)` / `Send Down (3s)`** auto-bind helpers.
- **4 Per-Car Transmission Archetypes:** `Modern DCT (PDK / F1)`, `Sport AT (ZF 8HP)`, `Classic AT / SMG`, and `Race Sequential (GT3)` with automatic first-encounter inference and Drivelogic-style sharp overrides in `SPORT` / `TRACK`.
- **7 OEM TCU Driving-Feel & Safety Guards:** Non-linear mode-shaped load & aggression blending (`powf`), gentle lift-off vs. fast-off separation, `dBrake/dt` panic brake anticipation, wheel-lockup downshift prevention (`WheelLockGuard`), steering-unwind corner-exit release, low-speed `< 25 km/h` calm cap, top-gear aero-drag anti-hunting guard, plus airborne/kerb (`BUMP`), wheelspin (`SLIP`), launch, grade, and overdrive lockout guards.
- **Smart Manual Override (`M`):** Three selectable policies — `Smart Temporary` (default `5.0 s`, pauses only in corners/braking/slip and never freezes on WOT), `Hold Until Return` (Sector M), and `Off (1.5 s brief hold)` — plus 1-tap instant exit via your Mode button.
- **Universal Controller & Wheel Support:** Read-only XInput (`L3` default) plus Windows Raw Input HID (`RIDEV_INPUTSINK` + `hid.dll`, 128+ buttons) for Logitech, Thrustmaster, Fanatec, Moza, Simucube, Simagic, and button boxes.
- **Zero-CMD Steam Auto-Launch & Process-Aware `--auto-exit`:** Native `--minimized --auto-exit -- %command%` wrapper starts hidden with zero console windows, checks live `AssettoCorsaEVO.exe` process existence via `EnumProcesses` (stays alive in menus/garages), and closes cleanly 5 seconds after the game exits.
- **Transparent Native Win32 HUD Overlay (Design C):** Borderless, click-through `AC EVO Add-on` compact pill with 3 live aggression bars and optional subtle adaptation dot (plus `Classic Full Card` option), draggable with your mouse when unlocked.
- **Zero-File Synthesized Cockpit Audio:** Subtle in-memory 44.1 kHz PCM tones via `winmm.dll` on a background thread (0 ms TCU loop impact).
- **20 Hz Telemetry Recorder & Closed-Loop Evaluator:** Event-aware JSONL logs + `*_summary.txt` auto-summaries, plus standalone `evoshift_eval` CLI (60 Hz virtual-gearbox replay across real recordings + 6 synthetic stress archetypes).

---

## 60-Second Quick Start

### 1. Assetto Corsa EVO Settings
- **Assists → Automatic Gearbox:** `OFF` *(required so the game does not fight EvoShift TCU)*
- **Assists → Automatic Clutch:** `ON` *(recommended for gamepad/keyboard players)*
- **Video → Display Mode:** `Borderless Windowed` *(required for the HUD overlay to appear on top)*
- **Controls → Keyboard:** Match **Shift Up / Shift Down** to EvoShift TCU. For **online multiplayer**, click **`Preset: PgUp / PgDn`** or **`Preset: F13 / F14`** (with the 3-second auto-bind buttons) inside **Controls & Setup** so shifts never type letters into chat.

### 2. Launch with Steam (Recommended — Zero-CMD Auto-Launch)
Open **Controls & Setup** in EvoShift TCU and click **Copy Steam Launch Options**, or paste into **Steam → Assetto Corsa EVO → Properties → Launch Options**:

```text
"C:\path\to\evoshift-tcu.exe" --minimized --auto-exit -- %command%
```

- Starts **hidden off-screen** with **zero CMD windows**.
- Press **`F10`** (or double-click `evoshift-tcu.exe`) anytime to show or hide the main control window.
- Closes automatically **5 seconds** after AC EVO exits.

### 3. Position the HUD (Optional)
Press **`F10`** → **Controls & Setup** → enable **Unlock HUD Drag** → drag the compact pill next to AC EVO's gauge (or nudge X/Y pixels) → disable **Unlock HUD Drag** to re-enable click-through.

---

## Default Controls

| Action | Default Binding | Notes |
| :--- | :--- | :--- |
| **Cycle Drive Mode / Exit Manual (Gamepad)** | **`L3`** (Left Stick Click) | XInput read-only (`Off`, `R3`, `L3`, `L3+R3`, `Back`, `Back+RB`, `D-Pad Right`) |
| **Cycle Drive Mode / Exit Manual (Wheel / HID)** | **Unbound** *(click `Bind Button`)* | Raw Input HID (128+ buttons) for wheels & button boxes |
| **Cycle Drive Mode / Exit Manual (Keyboard)** | **`Insert`** | Unused by AC EVO; safe across keyboard layouts |
| **Toggle TCU (Auto / Manual)** | **`F8`** | Pauses automatic shifting immediately |
| **Toggle Mini HUD Overlay** | **`F9`** | Shows or hides the in-game overlay |
| **Show / Hide Main Window** | **`F10`** | Reveals or hides the main control window |
| **Shift Up / Shift Down Sent** | **`X` / `Z`** *(switch to `PgUp/PgDn` or `F13/F14` for online)* | Matches AC EVO defaults out of the box |

> **Note:** Mode cycling rotates **`ECO → COMFORT → SPORT → TRACK → MANUAL → ECO`** (skips `MANUAL` if `Include MANUAL in Mode Button cycle` is unchecked). Select **`AUTO-SYNC`** from the top Quick Mode Bar.

---

## Drive Modes Comparison

| Mode | Upshift Curve (0% → 100% Gas) | Downshift Curve (0% → 100% Gas) | Brake DS (Thresh / Target RPM) | ASIS Aggression | Cooldown (Up / Down) | Reversal Lock | Zero-Gas Upshift |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`ECO`** | 28% → 84% | 16% → 36% | ≥ 65% / 24% | 0% – 35% | 420 ms / 340 ms | 2.40 s | Allowed |
| **`COMFORT`** | 34% → 90% | 20% → 46% | ≥ 50% / 38% | 5% – 72% | 310 ms / 240 ms | 1.48 s | Allowed |
| **`SPORT`** | 60% → 96% | 42% → 68% | ≥ 22% / 68% | 55% – 98% | 195 ms / 125 ms | 1.65 s | Blocked |
| **`TRACK`** | 78% → 98% | 56% → 78% | ≥ 14% / 82% | 90% – 100% | 140 ms / 85 ms | 1.60 s | Blocked |
| **`AUTO-SYNC`** | Matches in-car mode | Matches in-car mode | Follows resolved | Follows resolved | Follows resolved | Follows resolved | Follows resolved |
| **`MANUAL`** | Off (zero auto shifts) | Off (zero auto shifts) | Off | Passive learning | — | — | — |

*Cooldowns above are base values before per-car `TransmissionStyle` scaling and `SPORT`/`TRACK` Drivelogic overrides.*

---

## Safety, SmartScreen & SHA-256 Verification

- **100% Read-Only & Online Safe:** Opens AC EVO shared memory exclusively with `OpenFileMappingW(FILE_MAP_READ)` and sends focus-guarded `SendInput` events. Zero memory writes, zero DLL injection, zero game file edits, zero network activity. See [SECURITY.md](SECURITY.md).
- **Windows SmartScreen Notice:** Because **EvoShift TCU** is a free, unsigned indie open-source executable, Windows Defender SmartScreen may display *"Windows protected your PC"* on first run. Click **More info → Run anyway**, verify your download against `SHA256SUMS.txt` on the [Releases page](https://github.com/apoS1ken/evoshift-tcu/releases/latest), or compile it yourself:
  ```powershell
  Get-FileHash -Algorithm SHA256 .\evoshift-tcu.exe
  ```
- **Zero Third-Party DLLs:** Release binaries are compiled with `+crt-static` and automatically audited in GitHub Actions (`dumpbin /dependents`) to import only standard Windows OS DLLs.

---

## AI-Assisted Development Disclosure

**EvoShift TCU** was developed in Rust using **AI-assisted software engineering**, iterated directly against real Assetto Corsa EVO driving telemetry (`BMW M4 CSL`, `Mercedes-AMG GT 63`, `Mercedes-AMG G 63`, `Audi RS 6 Avant`, `Ferrari Daytona SP3`), and validated with:
- **`67/67` automated unit & scenario tests** (`cargo test`)
- **`evoshift_eval` 60 Hz closed-loop virtual-gearbox replay evaluator:** **`44/44` scenarios PASS**, **`11/11` mode separation PASS**, **`Profile Health: OK`** across real recordings and 6 synthetic stress archetypes (~145 simulated minutes in ~1.7 s)
- **`0` warnings** under `cargo clippy --all-targets -- -D warnings`

Full source code is open and MIT-licensed for inspection, feedback, and contributions.

---

## Building from Source (Windows)

```powershell
cargo clippy --all-targets -- -D warnings
cargo test -- --nocapture
cargo run --profile fast-test --bin evoshift_eval -- --synthetic-only
cargo build --release --bin evoshift-tcu
```

The optimized standalone executable is produced at `target/release/evoshift-tcu.exe`. See [Contributing Guide](docs/CONTRIBUTING.md) for toolchain details, DLL auditing, and replay testing.

---

## Documentation

- **[User Guide (English)](docs/USER_GUIDE.md)** — Setup, tuning, HUD alignment, SmartScreen verification & troubleshooting
- **[Türkçe Kullanım Kılavuzu](docs/TR_KULLANIM.md)** — Adım adım Türkçe kurulum, ince ayar ve sorun giderme rehberi
- **[Architecture & Algorithm Reference](docs/ARCHITECTURE.md)** — Shared memory layout, TCU state machine, Win32 overlay fixes & schemas
- **[Contributing Guide](docs/CONTRIBUTING.md)** — Toolchain, test suite, `evoshift_eval`, and DLL audit workflow
- **[Security Policy](SECURITY.md)** — Read-only architecture, SmartScreen & SHA-256 verification
- **[Changelog](CHANGELOG.md)** — Full version history (`v0.1.0` → `v1.0.0`)

## License

Released under the [MIT License](LICENSE).
