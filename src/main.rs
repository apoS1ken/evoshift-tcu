#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ui;

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver};
use eframe::egui;
use parking_lot::RwLock;

use evoshift_tcu::audio::{AudioCue, AudioFeedback};
use evoshift_tcu::config::{storage::{resolve_base_dir, Storage}, AppConfig, HidButtonBinding};
use evoshift_tcu::input::gamepad::GamepadPoller;
use evoshift_tcu::input::hotkeys::{HotkeyEvent, HotkeyPoller};
use evoshift_tcu::input::raw_hid::RawHidMonitor;
use evoshift_tcu::input::send_input::{is_acevo_focused, WinSendInputActuator};
use evoshift_tcu::input::{ShiftActuator, ShiftDirection};
use evoshift_tcu::recorder::TelemetryRecorder;
use evoshift_tcu::tcu::safety::is_auto_clutch_disabled;
use evoshift_tcu::tcu::{TcuEngine, TcuState};
use evoshift_tcu::telemetry::shared_memory::SharedMemoryReader;
use evoshift_tcu::telemetry::Gear;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent,
    WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
};

const EVENT_MODIFY_STATE: u32 = 0x0002;
const WAIT_OBJECT_0: u32 = 0;

struct WakeEvent(HANDLE);
unsafe impl Send for WakeEvent {}

impl WakeEvent {
    fn create() -> Option<Self> {
        let name: Vec<u16> = "Local\\EvoShiftTCU_ShowWindow_Event\0"
            .encode_utf16()
            .collect();
        let h = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        if h.is_null() {
            None
        } else {
            Some(Self(h))
        }
    }

    fn signal_existing() {
        let name: Vec<u16> = "Local\\EvoShiftTCU_ShowWindow_Event\0"
            .encode_utf16()
            .collect();
        let h = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if !h.is_null() {
            unsafe {
                SetEvent(h);
                CloseHandle(h);
            }
        }
    }

    fn poll_signaled(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for WakeEvent {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

use ui::{EvoShiftApp, SharedAppState, UiSnapshot, WorkerCommand};

const WORKER_TICK: Duration = Duration::from_millis(5); // ~200 Hz
const PROFILE_SAVE_INTERVAL: Duration = Duration::from_secs(10);
const AUTO_EXIT_AFTER_DISCONNECT: Duration = Duration::from_secs(5);
const AUTO_EXIT_NO_CONNECT_TIMEOUT: Duration = Duration::from_secs(180);
const GAME_PROCESS_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Returns `true` if the spawned game process or any `AssettoCorsaEVO` process is still running.
fn is_acevo_process_running(game_child: &mut Option<std::process::Child>) -> bool {
    if let Some(child) = game_child.as_mut() {
        match child.try_wait() {
            Ok(None) => return true,
            _ => *game_child = None,
        }
    }

    let mut pids = [0u32; 4096];
    let mut bytes_returned = 0u32;
    let ok = unsafe {
        EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * std::mem::size_of::<u32>()) as u32,
            &mut bytes_returned,
        )
    };
    if ok == 0 {
        return false;
    }

    let count = (bytes_returned as usize / std::mem::size_of::<u32>()).min(pids.len());
    let mut name_buf = [0u16; 512];
    for &pid in &pids[..count] {
        if pid == 0 {
            continue;
        }
        let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if proc_handle.is_null() {
            continue;
        }
        let mut len = name_buf.len() as u32;
        let q_ok =
            unsafe { QueryFullProcessImageNameW(proc_handle, 0, name_buf.as_mut_ptr(), &mut len) };
        unsafe {
            CloseHandle(proc_handle);
        }
        if q_ok != 0 && len > 0 {
            let path = String::from_utf16_lossy(&name_buf[..len as usize]).to_ascii_lowercase();
            let exe_name = path.rsplit('\\').next().unwrap_or(&path);
            if !exe_name.contains("evoshift")
                && (exe_name.contains("assettocorsaevo") || exe_name.contains("acevo"))
            {
                return true;
            }
        }
    }
    false
}

struct SingleInstanceGuard(HANDLE);

impl SingleInstanceGuard {
    fn acquire() -> Option<Self> {
        let name: Vec<u16> = "Local\\EvoShiftTCU_SingleInstance_Mutex\0"
            .encode_utf16()
            .collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self(handle))
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn main() -> eframe::Result<()> {
    // Parse arguments split by `--` so Steam's `-- %command%` launches AC EVO with zero CMD windows.
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let (tcu_args, game_cmd) = match raw_args.iter().position(|a| a == "--") {
        Some(idx) => (&raw_args[..idx], &raw_args[idx + 1..]),
        None => (&raw_args[..], &[][..]),
    };

    // Always launch the game first even if another EvoShift instance is already open.
    let game_child = if !game_cmd.is_empty() {
        std::process::Command::new(&game_cmd[0])
            .args(&game_cmd[1..])
            .spawn()
            .ok()
    } else {
        None
    };

    let start_minimized = tcu_args.iter().any(|a| a == "--minimized" || a == "--tray");
    let auto_exit = tcu_args.iter().any(|a| a == "--auto-exit");

    let Some(_instance_guard) = SingleInstanceGuard::acquire() else {
        // Another EvoShift TCU instance is already running — wake its window if user launched manually.
        if !start_minimized {
            WakeEvent::signal_existing();
        }
        return Ok(());
    };

    let wake_event = WakeEvent::create();

    let exe_path_str = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let base_dir = resolve_base_dir();
    let storage = Storage::new(base_dir.clone());
    let initial_config = storage.load_config();
    let initial_profile = storage.load_car_profile(
        "default",
        initial_config.default_transmission_style,
    );

    let shared = Arc::new(RwLock::new(SharedAppState {
        config: initial_config.clone(),
        snapshot: UiSnapshot {
            profile: initial_profile,
            base_dir: base_dir.display().to_string(),
            exe_path: exe_path_str.clone(),
            ..UiSnapshot::default()
        },
        ui_ctx: None,
        window_visible: !start_minimized,
        window_cmd_seq: 0,
    }));

    let (cmd_tx, cmd_rx) = unbounded::<WorkerCommand>();

    let worker_shared = Arc::clone(&shared);
    thread::Builder::new()
        .name("evoshift-tcu-worker".to_string())
        .spawn(move || {
            run_worker(
                worker_shared,
                cmd_rx,
                storage,
                auto_exit,
                exe_path_str,
                wake_event,
                game_child,
            );
        })
        .expect("Failed to spawn TCU worker thread");

    let mut root_viewport = egui::ViewportBuilder::default()
        .with_title(format!(
            "EvoShift TCU v{} — Assetto Corsa EVO",
            env!("CARGO_PKG_VERSION")
        ))
        .with_inner_size([820.0, 560.0])
        .with_min_inner_size([720.0, 480.0])
        .with_transparent(true);
    if start_minimized {
        // Keep WS_VISIBLE=1 off-screen with no taskbar button so Windows never pauses eframe RedrawRequested.
        root_viewport = root_viewport
            .with_position([-32000.0, -32000.0])
            .with_taskbar(false);
    } else {
        root_viewport = root_viewport.with_taskbar(true);
    }

    let native_options = eframe::NativeOptions {
        viewport: root_viewport,
        ..Default::default()
    };

    eframe::run_native(
        "EvoShift TCU",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(EvoShiftApp::new(
                cc,
                shared,
                cmd_tx,
                start_minimized,
                auto_exit,
            )))
        }),
    )
}

fn run_worker(
    shared: Arc<RwLock<SharedAppState>>,
    cmd_rx: Receiver<WorkerCommand>,
    storage: Storage,
    auto_exit: bool,
    exe_path_str: String,
    wake_event: Option<WakeEvent>,
    mut game_child: Option<std::process::Child>,
) {
    let mut config = storage.load_config();
    let mut current_car = String::new();
    let mut profile = storage.load_car_profile("default", config.default_transmission_style);
    let mut profile_dirty = false;
    let mut last_profile_save = Instant::now();

    let mut reader = SharedMemoryReader::new();
    let mut engine = TcuEngine::new();
    let mut actuator = WinSendInputActuator::new();
    let mut hotkeys = HotkeyPoller::new();
    let mut gamepad = GamepadPoller::new();
    let raw_hid = RawHidMonitor::new();
    let audio = AudioFeedback::new();
    let mut recorder = TelemetryRecorder::new();
    let mut prev_is_override = false;
    let mut capturing_hid_mode = false;
    let mut last_controller_mode_trigger: Option<Instant> = None;
    let mut last_recording_path = String::new();
    let mut last_summary_path = String::new();
    let mut last_summary_text = String::new();

    let mut last_tick = Instant::now();
    let launched_at = Instant::now();
    let mut ever_connected = false;
    let mut prev_connected = false;
    let mut game_process_running = is_acevo_process_running(&mut game_child);
    let mut last_game_proc_poll = Instant::now();
    let mut ever_saw_game_process = game_process_running;
    let mut game_exited_since: Option<Instant> = None;
    let mut test_shift_scheduled: Option<(ShiftDirection, Instant)> = None;
    let mut mode_flash_until: Option<Instant> = None;
    const CALIBRATED_THRESHOLD: f32 = 0.70;
    let mut prev_car_calibrated = false;
    let mut calibration_flash_until: Option<Instant> = None;
    let mut last_gear = Gear::Neutral;
    let base_dir_str = storage.base_dir().display().to_string();

    loop {
        let now = Instant::now();
        let dt_s = now.duration_since(last_tick).as_secs_f64().clamp(0.001, 0.2);
        last_tick = now;

        // 1. Release any held scan code non-blockingly.
        actuator.poll_release();

        // 2. Process UI commands.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                WorkerCommand::UpdateConfig(new_cfg) => {
                    config = new_cfg;
                    let _ = storage.save_config(&config);
                }
                WorkerCommand::SetDriveMode(mode) => {
                    let prev_mode = config.drive_mode;
                    let prev_enabled = config.enabled;
                    let exited_override = engine.exit_manual_override(mode);
                    config.drive_mode = mode;
                    config.enabled = true;
                    if !current_car.is_empty() {
                        profile.preferred_mode = Some(mode);
                        profile_dirty = true;
                        let _ = storage.save_car_profile(&profile);
                    }
                    shared.write().config = config.clone();
                    let _ = storage.save_config(&config);
                    if prev_mode != mode || !prev_enabled || exited_override {
                        if !exited_override || prev_mode != mode {
                            engine.push_log(
                                last_gear,
                                mode.label().to_string(),
                                mode,
                                format!("Mode -> {}", mode.label()),
                                false,
                            );
                        }
                        mode_flash_until = Some(Instant::now() + Duration::from_millis(1800));
                        if config.audio_feedback_enabled {
                            audio.play(AudioCue::Mode(mode));
                        }
                    }
                }
                WorkerCommand::SetEnabled(enabled) => {
                    let prev_enabled = config.enabled;
                    config.enabled = enabled;
                    shared.write().config = config.clone();
                    let _ = storage.save_config(&config);
                    if prev_enabled != enabled {
                        let label = if enabled {
                            config.drive_mode.label()
                        } else {
                            "OFF"
                        };
                        engine.push_log(
                            last_gear,
                            label.to_string(),
                            config.drive_mode,
                            format!("TCU -> {label}"),
                            false,
                        );
                        mode_flash_until = Some(Instant::now() + Duration::from_millis(1800));
                        if config.audio_feedback_enabled {
                            audio.play(if enabled {
                                AudioCue::Mode(config.drive_mode)
                            } else {
                                AudioCue::Disabled
                            });
                        }
                    }
                }
                WorkerCommand::SetTransmissionStyle(style) => {
                    profile.transmission_style = style;
                    config.default_transmission_style = style;
                    let _ = storage.save_car_profile(&profile);
                    let _ = storage.save_config(&config);
                }
                WorkerCommand::SetProfileTuning {
                    rpm_offset_pct,
                    corner_sensitivity,
                } => {
                    profile.rpm_offset_pct = rpm_offset_pct.clamp(-0.10, 0.10);
                    profile.corner_sensitivity = corner_sensitivity.clamp(0.5, 1.5);
                    let _ = storage.save_car_profile(&profile);
                }
                WorkerCommand::ResetCarProfile => {
                    profile.reset_learned();
                    prev_car_calibrated = false;
                    calibration_flash_until = None;
                    let _ = storage.save_car_profile(&profile);
                }
                WorkerCommand::ToggleRecording => {
                    if recorder.is_recording() {
                        if let Some((p, summary_txt)) = recorder.stop(Some(&profile)) {
                            last_recording_path = p.display().to_string();
                            last_summary_text = summary_txt;
                            if let Some(sp) = recorder.last_summary_path() {
                                last_summary_path = sp.display().to_string();
                            }
                        }
                    } else {
                        let car = if current_car.is_empty() {
                            "session"
                        } else {
                            &current_car
                        };
                        if let Ok(p) = recorder.start(&storage.recordings_dir(), car) {
                            last_recording_path = p.display().to_string();
                        }
                    }
                }
                WorkerCommand::ScheduleTestShift(dir) => {
                    test_shift_scheduled = Some((dir, Instant::now() + Duration::from_secs(3)));
                }
                WorkerCommand::StartHidCapture => {
                    // Drain stale presses before entering capture mode.
                    let _ = raw_hid.poll_events();
                    capturing_hid_mode = true;
                }
                WorkerCommand::CancelHidCapture => {
                    capturing_hid_mode = false;
                }
                WorkerCommand::ClearHidBinding => {
                    capturing_hid_mode = false;
                    config.hid_mode_binding = None;
                    let _ = storage.save_config(&config);
                    shared.write().config = config.clone();
                }
            }
        }

        // Fire scheduled key test / AC EVO auto-bind (bypasses focus guard for binding or Notepad checks).
        if let Some((dir, target_t)) = test_shift_scheduled {
            if now >= target_t {
                test_shift_scheduled = None;
                actuator.send_shift(
                    dir,
                    config.shift_up_vk,
                    config.shift_down_vk,
                    config.key_pulse_ms,
                    false,
                    config.key_send_mode,
                );
            }
        }
        let test_shift_countdown_s = test_shift_scheduled
            .map(|(_, t)| t.saturating_duration_since(now).as_secs_f32())
            .unwrap_or(0.0);
        let test_shift_dir = test_shift_scheduled.map(|(dir, _)| dir);
        let acevo_focused = is_acevo_focused();

        // 3. Poll global hotkeys.
        let hk_events = hotkeys.poll(&config);
        if !hk_events.is_empty() {
            for ev in hk_events {
                match ev {
                    HotkeyEvent::CycleMode => {
                        trigger_mode_tap(
                            &mut config,
                            &mut engine,
                            &mut profile,
                            &current_car,
                            &mut profile_dirty,
                            &audio,
                            &mut mode_flash_until,
                            last_gear,
                            "hotkey",
                        );
                    }
                    HotkeyEvent::ToggleTcu => {
                        config.enabled = !config.enabled;
                        let label = if config.enabled {
                            config.drive_mode.label()
                        } else {
                            "OFF"
                        };
                        engine.push_log(
                            last_gear,
                            label.to_string(),
                            config.drive_mode,
                            format!("TCU -> {label} (hotkey)"),
                            false,
                        );
                        mode_flash_until = Some(Instant::now() + Duration::from_millis(1800));
                        if config.audio_feedback_enabled {
                            audio.play(if config.enabled {
                                AudioCue::Mode(config.drive_mode)
                            } else {
                                AudioCue::Disabled
                            });
                        }
                    }
                    HotkeyEvent::ToggleHud => {
                        config.hud_enabled = !config.hud_enabled;
                    }
                    HotkeyEvent::ToggleWindow => {
                        let maybe_ctx = {
                            let mut s = shared.write();
                            s.window_visible = !s.window_visible;
                            s.window_cmd_seq = s.window_cmd_seq.wrapping_add(1);
                            s.ui_ctx.clone()
                        };
                        if let Some(ctx) = maybe_ctx {
                            ctx.request_repaint();
                        }
                    }
                }
            }
            let _ = storage.save_config(&config);
            shared.write().config = config.clone();
        }

        // 3a. Show window if user manually double-clicked the exe while a hidden instance runs.
        if wake_event.as_ref().is_some_and(WakeEvent::poll_signaled) {
            let maybe_ctx = {
                let mut s = shared.write();
                s.window_visible = true;
                s.window_cmd_seq = s.window_cmd_seq.wrapping_add(1);
                s.ui_ctx.clone()
            };
            if let Some(ctx) = maybe_ctx {
                ctx.request_repaint();
            }
        }

        // 3b. Poll native XInput gamepad button & Raw Input HID steering wheel/controller buttons.
        const CONTROLLER_DEBOUNCE: Duration = Duration::from_millis(280);
        let pad_pressed = gamepad.poll(config.gamepad_mode_binding);
        let hid_events = raw_hid.poll_events();
        let mut controller_changed = false;

        if capturing_hid_mode {
            if let Some(ev) = hid_events.into_iter().next() {
                config.hid_mode_binding = Some(HidButtonBinding {
                    vendor_id: ev.vendor_id,
                    product_id: ev.product_id,
                    button_usage: ev.button_usage,
                    device_label: ev.device_label,
                });
                capturing_hid_mode = false;
                if config.audio_feedback_enabled {
                    audio.play(AudioCue::Mode(config.drive_mode));
                }
                controller_changed = true;
            }
        } else {
            let hid_matched = config.hid_mode_binding.as_ref().is_some_and(|binding| {
                hid_events
                    .iter()
                    .any(|ev| RawHidMonitor::matches_binding(ev, binding))
            });
            if pad_pressed || hid_matched {
                let debounced = last_controller_mode_trigger
                    .is_none_or(|t| now.duration_since(t) >= CONTROLLER_DEBOUNCE);
                if debounced {
                    last_controller_mode_trigger = Some(now);
                    let src = if hid_matched { "wheel/hid" } else { "gamepad" };
                    trigger_mode_tap(
                        &mut config,
                        &mut engine,
                        &mut profile,
                        &current_car,
                        &mut profile_dirty,
                        &audio,
                        &mut mode_flash_until,
                        last_gear,
                        src,
                    );
                    controller_changed = true;
                }
            }
        }

        if controller_changed {
            let _ = storage.save_config(&config);
            shared.write().config = config.clone();
        }

        let mode_change_flash_s = mode_flash_until
            .map(|t| t.saturating_duration_since(now).as_secs_f32())
            .unwrap_or(0.0);
        if mode_change_flash_s <= 0.0 {
            mode_flash_until = None;
        }
        let mut calibration_flash_s = calibration_flash_until
            .map(|t| t.saturating_duration_since(now).as_secs_f32())
            .unwrap_or(0.0);
        if calibration_flash_s <= 0.0 {
            calibration_flash_until = None;
        }

        // 4. Read AC EVO shared memory and step TCU engine.
        let snapshot = if let Some(frame) = reader.poll() {
            ever_connected = true;
            ever_saw_game_process = true;
            game_exited_since = None;
            last_gear = frame.gear;
            if !frame.car_model.is_empty() && frame.car_model != current_car {
                // Persist previous car profile before loading the next car.
                if !current_car.is_empty() && profile_dirty {
                    let _ = storage.save_car_profile(&profile);
                    profile_dirty = false;
                }
                current_car = frame.car_model.clone();
                profile = storage.load_car_profile_for_frame(
                    &current_car,
                    frame.max_gears,
                    frame.current_max_rpm.max(0) as u32,
                    config.default_transmission_style,
                );
                prev_car_calibrated =
                    evoshift_tcu::tcu::car_learner::CarLearner::compute_adaptation(
                        &profile,
                        config.drive_mode,
                        frame.effective_max_rpm(profile.redline_rpm),
                    )
                    .confidence
                        >= CALIBRATED_THRESHOLD;
                calibration_flash_until = None;
                calibration_flash_s = 0.0;
                if config.remember_mode_per_car {
                    if let Some(pref) = profile.preferred_mode {
                        if pref != config.drive_mode || !config.enabled {
                            config.drive_mode = pref;
                            config.enabled = true;
                            shared.write().config = config.clone();
                            let _ = storage.save_config(&config);
                            engine.push_log(
                                frame.gear,
                                pref.label().to_string(),
                                pref,
                                format!("Car mode restored -> {}", pref.label()),
                                false,
                            );
                            mode_flash_until = Some(Instant::now() + Duration::from_millis(1400));
                            if config.audio_feedback_enabled {
                                audio.play(AudioCue::Mode(pref));
                            }
                        }
                    }
                }
            }

            let step = engine.step(&frame, dt_s, &config, &mut profile);
            let now_calibrated = step.adaptation_confidence >= CALIBRATED_THRESHOLD;
            if now_calibrated && !prev_car_calibrated {
                calibration_flash_until = Some(now + Duration::from_millis(1100));
                calibration_flash_s = 1.1;
            }
            prev_car_calibrated = now_calibrated;
            let is_override = matches!(step.state, TcuState::ManualOverride { .. });
            if is_override && !prev_is_override && config.audio_feedback_enabled {
                audio.play(AudioCue::ManualOverride);
            }
            prev_is_override = is_override;
            if recorder.is_recording() {
                recorder.record_tick(&frame, &step);
            }
            if step.profile_dirty {
                profile_dirty = true;
            }

            if let Some(cmd) = step.command {
                actuator.send_shift(
                    cmd.direction,
                    config.shift_up_vk,
                    config.shift_down_vk,
                    config.key_pulse_ms,
                    config.require_acevo_focused,
                    config.key_send_mode,
                );
            }

            UiSnapshot {
                connected: true,
                ac_evo_version: reader.ac_evo_version().to_string(),
                state: step.state,
                selected_mode: config.drive_mode,
                effective_mode: step.effective_mode,
                mode_change_flash_s,
                active_flags: step.active_flags,
                auto_clutch_warning: is_auto_clutch_disabled(&frame),
                focus_blocked_warning: actuator.was_last_focus_blocked(),
                uipi_blocked_warning: actuator.was_last_uipi_blocked(),
                acevo_focused,
                test_shift_countdown_s,
                test_shift_dir,
                adaptation_confidence: step.adaptation_confidence,
                calibration_flash_s,
                frame,
                smooth_gas: step.smooth_gas,
                raw_d_gas_dt: step.raw_d_gas_dt,
                aggression: step.aggression,
                rpm_frac: step.rpm_frac,
                upshift_threshold: step.upshift_threshold,
                downshift_threshold: step.downshift_threshold,
                effective_max_rpm: step.effective_max_rpm,
                effective_max_gears: step.effective_max_gears,
                override_remaining_s: step.override_remaining_s,
                override_total_s: step.override_total_s,
                override_paused: step.override_paused,
                capturing_hid_mode,
                log: engine.log().iter().cloned().collect(),
                profile: profile.clone(),
                recording_active: recorder.is_recording(),
                recording_frames: recorder.frame_count(),
                last_recording_path: last_recording_path.clone(),
                last_summary_text: last_summary_text.clone(),
                last_summary_path: last_summary_path.clone(),
                base_dir: base_dir_str.clone(),
                exe_path: exe_path_str.clone(),
                should_exit: false,
            }
        } else {
            if auto_exit {
                if last_game_proc_poll.elapsed() >= GAME_PROCESS_POLL_INTERVAL {
                    game_process_running = is_acevo_process_running(&mut game_child);
                    last_game_proc_poll = Instant::now();
                }
                let exit_now = if game_process_running {
                    ever_saw_game_process = true;
                    game_exited_since = None;
                    false
                } else if ever_saw_game_process || ever_connected {
                    let since = *game_exited_since.get_or_insert(now);
                    now.duration_since(since) >= AUTO_EXIT_AFTER_DISCONNECT
                } else {
                    launched_at.elapsed() >= AUTO_EXIT_NO_CONNECT_TIMEOUT
                };
                if exit_now {
                    if !current_car.is_empty() && profile_dirty {
                        let _ = storage.save_car_profile(&profile);
                    }
                    if recorder.is_recording() {
                        let _ = recorder.stop(Some(&profile));
                    }
                    drop(actuator);
                    let maybe_ctx = {
                        let mut s = shared.write();
                        s.snapshot.should_exit = true;
                        s.ui_ctx.clone()
                    };
                    if let Some(ctx) = maybe_ctx {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        ctx.request_repaint();
                    }
                    thread::sleep(Duration::from_millis(400));
                    std::process::exit(0);
                }
            }
            if engine.state() != TcuState::Disconnected {
                if !current_car.is_empty() && profile_dirty {
                    let _ = storage.save_car_profile(&profile);
                    profile_dirty = false;
                }
                engine.reset_for_disconnect();
            }
            UiSnapshot {
                connected: false,
                state: TcuState::Disconnected,
                selected_mode: config.drive_mode,
                effective_mode: config.drive_mode,
                mode_change_flash_s,
                uipi_blocked_warning: actuator.was_last_uipi_blocked(),
                acevo_focused,
                test_shift_countdown_s,
                test_shift_dir,
                capturing_hid_mode,
                log: engine.log().iter().cloned().collect(),
                profile: profile.clone(),
                recording_active: recorder.is_recording(),
                recording_frames: recorder.frame_count(),
                last_recording_path: last_recording_path.clone(),
                last_summary_text: last_summary_text.clone(),
                last_summary_path: last_summary_path.clone(),
                base_dir: base_dir_str.clone(),
                exe_path: exe_path_str.clone(),
                should_exit: false,
                ..UiSnapshot::default()
            }
        };

        let now_connected = snapshot.connected;

        // 5. Periodic background save of learned ratios.
        if profile_dirty
            && !current_car.is_empty()
            && last_profile_save.elapsed() >= PROFILE_SAVE_INTERVAL
        {
            let _ = storage.save_car_profile(&profile);
            profile_dirty = false;
            last_profile_save = Instant::now();
        }

        let maybe_ctx = {
            let mut s = shared.write();
            s.snapshot = snapshot;
            if now_connected != prev_connected {
                s.ui_ctx.clone()
            } else {
                None
            }
        };
        prev_connected = now_connected;
        if let Some(ctx) = maybe_ctx {
            ctx.request_repaint();
        }

        // Sleep remainder of tick budget.
        let elapsed = Instant::now().duration_since(now);
        if elapsed < WORKER_TICK {
            thread::sleep(WORKER_TICK - elapsed);
        }
    }
}

/// 1-tap mode button behavior: exits Manual Override without cycling modes,
/// or cycles Eco -> Comfort -> Sport -> Track [-> Manual] -> Eco when already in Auto.
#[allow(clippy::too_many_arguments)]
fn trigger_mode_tap(
    config: &mut AppConfig,
    engine: &mut TcuEngine,
    profile: &mut evoshift_tcu::config::CarProfile,
    current_car: &str,
    profile_dirty: &mut bool,
    audio: &AudioFeedback,
    mode_flash_until: &mut Option<Instant>,
    last_gear: Gear,
    source: &str,
) {
    if engine.exit_manual_override(config.drive_mode) {
        *mode_flash_until = Some(Instant::now() + Duration::from_millis(1400));
        if config.audio_feedback_enabled {
            audio.play(AudioCue::Mode(config.drive_mode));
        }
        return;
    }
    config.drive_mode = config
        .drive_mode
        .cycle_next_with_manual(config.include_manual_in_cycle);
    config.enabled = true;
    if !current_car.is_empty() {
        profile.preferred_mode = Some(config.drive_mode);
        *profile_dirty = true;
    }
    engine.push_log(
        last_gear,
        config.drive_mode.label().to_string(),
        config.drive_mode,
        format!("Mode -> {} ({source})", config.drive_mode.label()),
        false,
    );
    *mode_flash_until = Some(Instant::now() + Duration::from_millis(1800));
    if config.audio_feedback_enabled {
        audio.play(AudioCue::Mode(config.drive_mode));
    }
}
