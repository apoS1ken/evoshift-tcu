# EvoShift TCU — User Guide (v1.0.0)

Welcome to the complete player manual and tuning guide for **EvoShift TCU**.

- Back to [README](../README.md) · Türkçe sürüm: [Türkçe Kullanım Kılavuzu](TR_KULLANIM.md)

---

## 1. Assetto Corsa EVO Prerequisites

Before launching EvoShift TCU, verify these four settings inside Assetto Corsa EVO:

1. **Assists → `Automatic Gearbox`:** Set to **`OFF`**. If left ON, AC EVO and EvoShift TCU will both attempt to shift and cause double shifts.
2. **Assists → `Automatic Clutch`:** Set to **`ON`** (recommended for gamepad and keyboard players; wheel players with a clutch pedal may leave it OFF if using manual clutch).
3. **Video → Display Mode:** Set to **`Borderless Windowed`**. Exclusive Fullscreen hides external Win32 overlays such as the EvoShift HUD.
4. **Controls → Keyboard:** Confirm **Shift Up** and **Shift Down** match your EvoShift TCU bindings. For **online multiplayer**, prefer non-printing keys (**`PgUp` / `PgDn`** or **`F13` / `F14`**) so shifts never type letters into AC EVO's online chat. Use the one-click presets and **`Send Up (3s)` / `Send Down (3s)`** helpers inside **`Controls & Setup`**.

---

## 2. Launching EvoShift TCU

### Option A: Steam Auto-Launch (Recommended — Zero CMD Windows)
1. Run `evoshift-tcu.exe` once and open **`Controls & Setup`**.
2. Click the copy button in the **Steam Auto-Launch** card to copy:
   ```text
   "C:\full\path\to\evoshift-tcu.exe" --minimized --auto-exit -- %command%
   ```
3. In Steam, right-click **Assetto Corsa EVO → Properties → General → Launch Options** and paste the line.

How the flags work:
- `--minimized` (alias `--tray`): Starts the main window hidden off-screen (`[-32000, -32000]`) with no taskbar button. The in-game HUD still runs normally once AC EVO connects.
- `--auto-exit`: Automatically closes EvoShift TCU **5 seconds** after AC EVO disconnects, or **180 seconds** after launch if AC EVO never connects.
- `-- %command%`: Native Rust launch wrapper — passes Steam's game command directly with **zero CMD console windows**.

### Option B: Standalone Launch
Double-click `evoshift-tcu.exe` directly before or after launching AC EVO. The main window opens visibly so you can adjust settings or monitor live telemetry.

### Waking or Hiding the Main Window
- Press **`F10`** (default `hotkey_toggle_window_vk`) at any time to toggle the main window.
- Use **`Hide (F10)`** in the header bar to tuck the window away while keeping TCU + HUD active, or **`Quit`** to exit cleanly.
- If EvoShift TCU is already running hidden and you double-click `evoshift-tcu.exe` again, the single-instance guard signals the running process (`WakeEvent`) to reveal its window instead of opening a duplicate copy.

---

## 3. Input & Controller Setup

Open **`Controls & Setup`** to tailor input smoothing and bindings:

### Input Style (`throttle_ema_tau_s`)
| Option | Base EMA Smoothing | Best For |
| :--- | :---: | :--- |
| **`Auto`** | `0.13 s` | Balanced default across most devices |
| **`Wheel & Pedals`** | `0.08 s` | Linear pedals — crisper throttle & kickdown response |
| **`Gamepad`** | `0.13 s` | Triggers — smooths thumb twitches while keeping kickdown snappy |
| **`Keyboard`** | `0.22 s` | Digital `0/100%` taps — filters quick feathering taps |

*Each drive mode further multiplies this time constant (`ECO` `1.45x`, `COMFORT` `1.20x`, `SPORT` `0.78x`, `TRACK` `0.52x`).*

### Key Send Mode
- **`VK + ScanCode (Recommended)`**: Works across almost all DirectInput/Windows setups.
- **`ScanCode Only (DirectInput)`**: Fallback if a system ignores virtual-key flags.

### Gamepad Mode Cycle Binding (XInput, Read-Only)
Select any option under **Gamepad Mode Cycle**:
- **`L3 (Left Stick Click)`** *(default)*
- **`R3 (Right Stick Click)`**
- **`L3 + R3 (Both Sticks)`**
- **`Back / View`**
- **`Back + RB`**
- **`D-Pad Right`**
- **`Off`**

### Wheel / HID Mode Button (Raw Input — 128+ Buttons)
For steering wheels (Logitech, Thrustmaster, Fanatec, Moza, Simucube, Simagic), button boxes, and DirectInput controllers:
1. Open **`Controls & Setup`** and click **`Bind Button`** next to **`Wheel / HID Mode Button`**.
2. Press any button on your wheel or controller — EvoShift captures its vendor/product ID and button number automatically.
3. Click **`Clear`** anytime to remove the binding. Both XInput (`L3`) and Raw Input HID share a `280 ms` debounce.

### Global Keyboard Hotkeys
| Hotkey | Default | Action |
| :--- | :--- | :--- |
| Cycle Drive Mode | **`Insert`** | Cycles `ECO → COMFORT → SPORT → TRACK → MANUAL → ECO` (toggleable) |
| Toggle TCU | **`F8`** | Switches between automatic TCU and `OFF (MANUAL)` |
| Toggle HUD | **`F9`** | Shows or hides the HUD overlay |
| Show / Hide Window | **`F10`** | Reveals or hides the main control window |

---

## 4. Drive Modes & Transmission Styles

### Drive Modes
You can change modes anytime via **`L3`**, **`Insert`**, or the persistent **Quick Mode Bar** at the top of the main window:

- **`ECO`**: Early upshifts (`28%–84%` RPM), relaxed braking downshifts (`≥ 65%` brake), soft kickdown disabled, `2.40 s` direction-reversal lock, and extra smoothing/hunting protection. Ideal for highway cruising and fuel saving.
- **`COMFORT`**: Balanced daily driving (`34%–90%` RPM), allows zero-gas coast upshifts once spaced by ≥ 1.45 s, moderate kickdown and ASIS aggression (`5%–72%`).
- **`SPORT`**: Holds gears decisively (`60%–96%` RPM), blocks zero-gas upshifts, enables brisk braking downshifts (`≥ 22%` brake, `68%` RPM target) and rapid `125 ms` consecutive downshifts.
- **`TRACK`**: Race-ready mapping (`78%–98%` RPM), high aggression floor (`90%–100%`), aggressive braking downshifts (`≥ 14%` brake, `82%` RPM target), `85 ms` rapid consecutive downshifts, tall overdrive lockout below `94%` RPM, and adaptive predictive `dRPM/dt` upshift lead.
- **`MANUAL`**: Emits zero automatic shifts (ideal for stick-shift cars) while continuing passive background learning of ratios, torque/boost curves, idle RPM, and grip envelopes. Remembered per car when **`Remember last Drive Mode per car`** is enabled.
- **`AUTO-SYNC`**: Reads AC EVO's active in-car `performance_mode_name` string:
  - `wet`, `rain`, `eco`, `snow`, `all-weather`, `advanced` → **`ECO`**
  - `strada`, `normal`, `comfort`, `tour`, `road`, `street`, `natural`, `dry` → **`COMFORT`**
  - `sport`, `dynamic`, `esc off`, `performance` → **`SPORT`**
  - `corsa`, `track`, `race`, `qual`, `hotlap`, `trophy`, `gt`, `sport+`, `sport plus`, `mdm`, `m track` → **`TRACK`**
  - Otherwise falls back to your chosen `Auto-Sync Fallback` mode (default **`COMFORT`**).

### Per-Car Transmission Styles
On your first drive with a car, EvoShift TCU automatically infers a sensible initial style from its name, gear count, and redline (never overwriting an already-saved profile):

| Style | Character | Auto-Inferred Examples |
| :--- | :--- | :--- |
| **`Modern DCT (PDK / F1)`** | Instant response, crisp shifts, tight hysteresis (`0 ms` delay, `0.80x` cooldown) | Porsche 911/Cayman, Audi R8, Ferrari, McLaren, NSX, GT-R |
| **`Sport AT (ZF 8HP)`** | Balanced daily smoothness with decisive kickdown (`25 ms` delay, `1.00x` cooldown) | BMW M2/M3/M4, Alfa Giulia, AMG GT 63 / C63, Camaro, Supra, 8+ speed cars |
| **`Classic AT / SMG`** | Relaxed pacing and wider hysteresis (`75 ms` delay, `1.55x` cooldown) | Classics (`198x`/`199x`, E30/E36, F40, Countach, Delta) or ≤ 5-speed cars |
| **`Race Sequential (GT3)`** | Track-focused ultra-fast pacing (`0 ms` delay, `0.75x` cooldown, `+1%` over-rev headroom) | GT3, GT4, Cup, Challenge, Corse, LMS, Race cars |

In **`TRACK`** and **`SPORT`**, Drivelogic-style overrides automatically sharpen even `Sport AT` cars (`0 ms` / `≤ 15 ms` delay, tighter hysteresis, faster kickdown confirmation). In **`ECO`**, smoothing and hysteresis automatically increase (`≥ 60 ms` delay, `1.25x` hysteresis, `≥ 130 ms` kickdown confirm).

### Per-Car Fine Tuning (`Tuning & Profiles`)
- **`RPM Offset (-10% to +10%)`**: Globally shifts the active car's upshift curve (and downshift curve at `0.75x`) earlier or later.
- **`Corner Sensitivity (0.5 to 1.5)`**: Higher values engage cornering gear hold earlier under lateral G / steering angle.
- **`Adaptive Car Learning (ON/OFF)`**: Enabled by default (`adaptive_learning_enabled`). Uncheck to run pure static mode curves while keeping `GearRatioLearner` active solely for downshift over-rev protection.
- **`Reset Learned Data for This Car`**: Clears learned gear ratios, redline, gear count, WOT power/torque/boost curves, idle RPM, shift latency, and grip envelopes for the current car while preserving your `preferred_mode` and style choice.
- **`Auto-Learned Vehicle Adaptation`**: Displays live confidence-gated readouts for Idle Floor, Peak Torque/Power, Aspiration/Spool, Shift Latency, Grip Envelope, and Remembered Mode.

---

## 5. HUD Overlay (Design C)

Two HUD styles are available in **`Controls & Setup`**:
- **`AC EVO Add-on (Compact Pills)`** *(default — Design C)*: Clean, transparent, prefix-free mode pill (`ECO`, `COMFORT`, `SPORT`, `TRACK`, `AUTO-SYNC`) paired with 3 live ASIS aggression bars, designed to sit seamlessly next to AC EVO's native gauge.
- **`Classic Full Card`**: Larger telemetry card showing gear, mode, RPM bar, and guard badge.

### Positioning the HUD
1. Press **`F10`** to open the main window.
2. Go to **`Controls & Setup`** and toggle **`Unlock HUD Drag`** ON.
3. Click and drag the HUD anywhere on screen (works even while AC EVO stays focused — native Win32 drag).
4. Use the **`X` / `Y` pixel nudge buttons** for exact alignment next to the tachometer.
5. Toggle **`Unlock HUD Drag`** back OFF so the HUD becomes click-through again. Your position saves automatically to `config.json`.

Additional options: **`HUD Scale`**, **`HUD Opacity`**, **`Show adaptation indicator on HUD`** (default ON — subtle 4 px breathing dot while learning a new car on Design C, fading border pulse when calibrated, zero clutter afterward; `LEARN XX%` / `OPT` tag on Classic Full Card), and **`Hide HUD when disconnected`**.

---

## 6. Manual Override, Launch Assist & Audio Cues

### Smart Manual Override (`M`)
Whenever you press your own shift paddle or key while TCU is active, EvoShift TCU detects the gear change (filtering AC EVO's ~70–200 ms intermediate `Neutral` and late-arriving TCU shifts with a `0.55 s` confirm timeout + `0.60 s` grace window) and enters **`OVERRIDE M`**.
- **1-Tap Instant Exit:** Tap your Mode button (`L3`, `Insert`, or your bound Wheel/HID button) **once** to exit Manual Override back to Auto immediately without changing drive modes.
- **3 Policies** (`Tuning & Profiles` → `Manual Override Policy`):
  - **`Smart Temporary (PDK / ZF)`** *(default, `5.0 s`)*: Pauses **only** during corners, braking (`≥ 25%`), or slip — **never freezes on straight-line WOT**. Auto-returns on timer expiry, full stop (`< 5 km/h` for `1.5 s` in 1st/N), or steady calm cruise (`3.0 s`).
  - **`Hold Until Return (Sector M)`**: Stays in Manual until you tap the Mode button or come to a full stop.
  - **`Off (Brief 1.5s Hold)`**: Protects your shift briefly (`1.5 s`) with no long lock, then resumes Auto.
- Optional **Redline Guard (`97.5%`)** and **Anti-Stall Guard (`13%`)** protect the engine (`Smart Temporary` returns with `1.0–3.0 s` remaining; `Off` resumes Auto cleanly).
- In **Design C HUD**, the 3 aggression underline bars temporarily become a smooth countdown bar while in `OVERRIDE M`.

### Neutral-to-1st Launch Assist
When stopped in `Neutral` (`< 5 km/h`, brake `< 15%`), holding throttle `> 20%` for `0.15 s` automatically shifts into 1st gear.

### Synthesized Cockpit Audio Cues
Toggle under **`Controls & Setup` → Audio Feedback**. Zero audio files are shipped — tones are synthesized in memory at 44.1 kHz via Windows `winmm.dll`:
- **`ECO`**: `520 Hz` single soft tone (35 ms)
- **`COMFORT`**: `660 Hz` single tone (35 ms)
- **`SPORT`**: `820 Hz` crisp tone (35 ms)
- **`TRACK`**: `920 Hz` + `1180 Hz` double chirp (25 + 15 + 30 ms)
- **`AUTO-SYNC`**: `740 Hz` single tone (35 ms)
- **`MANUAL`**: `580 Hz` + `420 Hz` muted descending chime (22 + 12 + 28 ms)
- **`Disabled` / `Manual Override`**: `440 Hz` low cue (30 ms)

---

## 7. Telemetry Recorder & Offline Replay

Open **`Diagnostics & Recorder`**:
- Click **Start Recording** during a driving session to capture a **20 Hz + immediate event** JSONL log (`recordings/<timestamp>_<car>.jsonl`).
- Stopping the recording automatically writes a human-readable **`*_summary.txt`** containing shifts, hunting events, guard counts, kickdowns, ASIS aggression stats, learned gear ratios, and up to 120 key events.
- Click **`Copy Test Summary`** to copy the summary straight to your clipboard for quick analysis or bug reports.
- Developers can replay any JSONL file offline across modes (`eco`, `comfort`, `sport`, `track`):
  ```powershell
  cargo run --release --example replay_jsonl -- dist\recordings\<session>.jsonl track
  ```

---

## 8. Troubleshooting FAQ

| Symptom | Cause & Fix |
| :--- | :--- |
| **App connects, shows RPM/speed, but does not shift** | 1. Ensure AC EVO is the **foreground focused window** (`Require AC EVO focused` guard).<br>2. If AC EVO runs as Administrator, Windows **UIPI** blocks non-admin `SendInput` — either run AC EVO without Admin (recommended) or match elevation.<br>3. Verify AC EVO keyboard **Shift Up / Down** match **`X` / `Z`** (or your custom bindings).<br>4. Try **`ScanCode Only (DirectInput)`** if your setup ignores virtual keys. |
| **Double shifts or fights your gears** | Set **Assists → `Automatic Gearbox`** to **`OFF`** in AC EVO. EvoShift shows a red `AUTO-SHIFT ON` interlock banner when it detects this conflict. |
| **HUD is invisible over AC EVO** | Set AC EVO Video mode to **`Borderless Windowed`** (not Exclusive Fullscreen), and verify **`F9`** (HUD toggle) is ON. |
| **Cannot drag the HUD with the mouse** | Press **`F10`** → **`Controls & Setup`** → enable **`Unlock HUD Drag`**, drag, then disable it again to re-enable click-through. |
| **Mode button does nothing** | Check your selected **`Gamepad Mode Cycle`** binding (default **`L3`**) or keyboard hotkey (default **`Insert`**). Ensure no other app exclusively grabs XInput. |
| **Car shifts oddly after a game update** | Open **`Tuning & Profiles`** and click **`Reset Learned`** for that car so EvoShift TCU re-learns clean gear ratios and BHP curve data. |
| **Car doesn't shift in EV or Pit Box** | Expected safety behavior: EvoShift TCU pauses automatically on `EV STANDBY`, `PIT BOX`, `REPLAY`, `PAUSED`, `MENU`, `AI ACTIVE`, `ENGINE OFF`, `LOCKED`, and `REVERSE`. |
| **Windows SmartScreen warns on first run** | Unsigned indie open-source `.exe`. Click **More info → Run anyway**, verify `SHA256SUMS.txt` with `Get-FileHash -Algorithm SHA256 .\evoshift-tcu.exe`, or see [Security Policy](../SECURITY.md). |
