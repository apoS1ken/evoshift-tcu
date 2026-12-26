//! Application UI orchestration (`eframe`/`egui` root control window + transparent mini HUD).

pub mod hud_overlay;
pub mod main_window;
pub mod win_hud;

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use eframe::egui;
use parking_lot::RwLock;

use evoshift_tcu::config::{AppConfig, CarProfile, DriveMode, HudStyle, TransmissionStyle};
use evoshift_tcu::input::hotkeys::poll_any_pressed_vk;
use evoshift_tcu::input::ShiftDirection;
use evoshift_tcu::tcu::guards::ActiveFlags;
use evoshift_tcu::tcu::{ShiftLogEntry, TcuState};
use evoshift_tcu::telemetry::{Gear, TelemetryFrame};

#[derive(Debug, Clone)]
pub struct UiSnapshot {
    pub connected: bool,
    pub ac_evo_version: String,
    pub state: TcuState,
    pub selected_mode: DriveMode,
    pub effective_mode: DriveMode,
    pub mode_change_flash_s: f32,
    pub active_flags: ActiveFlags,
    pub frame: TelemetryFrame,
    pub smooth_gas: f32,
    pub raw_d_gas_dt: f32,
    pub aggression: f32,
    pub rpm_frac: f32,
    pub upshift_threshold: f32,
    pub downshift_threshold: f32,
    pub effective_max_rpm: f32,
    pub effective_max_gears: u8,
    pub override_remaining_s: f32,
    pub override_total_s: f32,
    pub override_paused: bool,
    pub capturing_hid_mode: bool,
    pub auto_clutch_warning: bool,
    pub focus_blocked_warning: bool,
    pub uipi_blocked_warning: bool,
    pub acevo_focused: bool,
    pub test_shift_countdown_s: f32,
    pub test_shift_dir: Option<ShiftDirection>,
    pub adaptation_confidence: f32,
    pub calibration_flash_s: f32,
    pub log: Vec<ShiftLogEntry>,
    pub profile: CarProfile,
    pub recording_active: bool,
    pub recording_frames: u64,
    pub last_recording_path: String,
    pub last_summary_text: String,
    pub last_summary_path: String,
    pub base_dir: String,
    pub exe_path: String,
    pub should_exit: bool,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            ac_evo_version: String::new(),
            state: TcuState::Disconnected,
            selected_mode: DriveMode::Comfort,
            effective_mode: DriveMode::Comfort,
            mode_change_flash_s: 0.0,
            active_flags: ActiveFlags::default(),
            frame: TelemetryFrame::default(),
            smooth_gas: 0.0,
            raw_d_gas_dt: 0.0,
            aggression: 0.0,
            rpm_frac: 0.0,
            upshift_threshold: 0.60,
            downshift_threshold: 0.28,
            effective_max_rpm: 8000.0,
            effective_max_gears: 6,
            override_remaining_s: 0.0,
            override_total_s: 0.0,
            override_paused: false,
            capturing_hid_mode: false,
            auto_clutch_warning: false,
            focus_blocked_warning: false,
            uipi_blocked_warning: false,
            acevo_focused: false,
            test_shift_countdown_s: 0.0,
            test_shift_dir: None,
            adaptation_confidence: 0.0,
            calibration_flash_s: 0.0,
            log: Vec::new(),
            profile: CarProfile::default(),
            recording_active: false,
            recording_frames: 0,
            last_recording_path: String::new(),
            last_summary_text: String::new(),
            last_summary_path: String::new(),
            base_dir: String::new(),
            exe_path: String::new(),
            should_exit: false,
        }
    }
}

pub enum WorkerCommand {
    UpdateConfig(AppConfig),
    SetDriveMode(DriveMode),
    SetEnabled(bool),
    SetTransmissionStyle(TransmissionStyle),
    SetProfileTuning {
        rpm_offset_pct: f32,
        corner_sensitivity: f32,
    },
    ResetCarProfile,
    ToggleRecording,
    ScheduleTestShift(ShiftDirection),
    StartHidCapture,
    CancelHidCapture,
    ClearHidBinding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTab {
    Dashboard,
    Controls,
    Tuning,
    Diagnostics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureTarget {
    ShiftUp,
    ShiftDown,
    HotkeyMode,
    HotkeyToggle,
    HotkeyHud,
    HotkeyWindow,
}

pub struct SharedAppState {
    pub config: AppConfig,
    pub snapshot: UiSnapshot,
    pub ui_ctx: Option<egui::Context>,
    pub window_visible: bool,
    pub window_cmd_seq: u64,
}

const HIDDEN_WINDOW_POS: [f32; 2] = [-32000.0, -32000.0];
const DEFAULT_VISIBLE_POS: [f32; 2] = [200.0, 120.0];

pub struct EvoShiftApp {
    shared: Arc<RwLock<SharedAppState>>,
    cmd_tx: Sender<WorkerCommand>,
    local_config: AppConfig,
    active_tab: UiTab,
    hud_drag_unlocked: bool,
    last_hud_style: HudStyle,
    win_hud: win_hud::WinHudController,
    pub hud_pos_from_ui_pending: bool,
    capturing_key: Option<CaptureTarget>,
    capture_cooldown_frames: u8,
    window_visible: bool,
    saved_window_pos: [f32; 2],
    last_window_cmd_seq: u64,
    auto_exit: bool,
    pub force_quit: bool,
    pub copied_feedback_until: Option<Instant>,
    pub steam_copied_until: Option<Instant>,
}

impl EvoShiftApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shared: Arc<RwLock<SharedAppState>>,
        cmd_tx: Sender<WorkerCommand>,
        start_minimized: bool,
        auto_exit: bool,
    ) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(16, 19, 24);
        visuals.window_fill = egui::Color32::from_rgb(22, 26, 33);
        visuals.faint_bg_color = egui::Color32::from_rgb(26, 31, 40);
        visuals.extreme_bg_color = egui::Color32::from_rgb(11, 13, 17);
        visuals.selection.bg_fill = egui::Color32::from_rgb(46, 130, 224);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(24, 29, 38);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(31, 37, 48);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(42, 51, 66);
        cc.egui_ctx.set_visuals(visuals);

        let local_config = {
            let mut s = shared.write();
            s.ui_ctx = Some(cc.egui_ctx.clone());
            s.config.clone()
        };
        let last_hud_style = local_config.hud_style;
        Self {
            shared,
            cmd_tx,
            local_config,
            active_tab: UiTab::Dashboard,
            hud_drag_unlocked: false,
            last_hud_style,
            win_hud: win_hud::WinHudController::new(),
            hud_pos_from_ui_pending: false,
            capturing_key: None,
            capture_cooldown_frames: 0,
            window_visible: !start_minimized,
            saved_window_pos: DEFAULT_VISIBLE_POS,
            last_window_cmd_seq: 0,
            auto_exit,
            force_quit: false,
            copied_feedback_until: None,
            steam_copied_until: None,
        }
    }

    pub fn push_config(&self) {
        self.shared.write().config = self.local_config.clone();
        let _ = self
            .cmd_tx
            .send(WorkerCommand::UpdateConfig(self.local_config.clone()));
    }

    pub fn set_drive_mode(&mut self, mode: DriveMode) {
        if self.local_config.enabled && self.local_config.drive_mode == mode {
            return;
        }
        self.local_config.enabled = true;
        self.local_config.drive_mode = mode;
        {
            let mut s = self.shared.write();
            s.config.enabled = true;
            s.config.drive_mode = mode;
        }
        let _ = self.cmd_tx.send(WorkerCommand::SetDriveMode(mode));
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.local_config.enabled == enabled {
            return;
        }
        self.local_config.enabled = enabled;
        self.shared.write().config.enabled = enabled;
        let _ = self.cmd_tx.send(WorkerCommand::SetEnabled(enabled));
    }

    pub fn sync_config_from_worker(&mut self) {
        // Reflect hotkey-triggered changes (mode/enabled/hud_enabled) made on the worker thread.
        let worker_cfg = self.shared.read().config.clone();
        self.local_config.enabled = worker_cfg.enabled;
        self.local_config.drive_mode = worker_cfg.drive_mode;
        self.local_config.hud_enabled = worker_cfg.hud_enabled;
    }

    pub fn hide_main_window(&mut self, ctx: &egui::Context) {
        if self.window_visible {
            if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
                if outer.min.x > -10_000.0 && outer.min.y > -10_000.0 {
                    self.saved_window_pos = [outer.min.x, outer.min.y];
                }
            }
        }
        self.window_visible = false;
        self.shared.write().window_visible = false;
        // Move off-screen instead of Visible(false) so Windows never pauses RedrawRequested / child HUD.
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            HIDDEN_WINDOW_POS[0],
            HIDDEN_WINDOW_POS[1],
        )));
    }

    pub fn show_main_window(&mut self, ctx: &egui::Context) {
        self.window_visible = true;
        self.shared.write().window_visible = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            self.saved_window_pos[0],
            self.saved_window_pos[1],
        )));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    pub fn request_quit(&mut self, ctx: &egui::Context) {
        self.force_quit = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn handle_key_capture(&mut self) {
        if self.capture_cooldown_frames > 0 {
            self.capture_cooldown_frames -= 1;
            return;
        }
        let Some(target) = self.capturing_key else {
            return;
        };
        if let Some(vk) = poll_any_pressed_vk() {
            if vk != 0x1B {
                match target {
                    CaptureTarget::ShiftUp => self.local_config.shift_up_vk = vk,
                    CaptureTarget::ShiftDown => self.local_config.shift_down_vk = vk,
                    CaptureTarget::HotkeyMode => self.local_config.hotkey_cycle_mode_vk = vk,
                    CaptureTarget::HotkeyToggle => self.local_config.hotkey_toggle_tcu_vk = vk,
                    CaptureTarget::HotkeyHud => self.local_config.hotkey_toggle_hud_vk = vk,
                    CaptureTarget::HotkeyWindow => self.local_config.hotkey_toggle_window_vk = vk,
                }
                self.push_config();
            }
            self.capturing_key = None;
            self.capture_cooldown_frames = 8;
        }
    }
}

impl eframe::App for EvoShiftApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Handle F10 hotkey or double-click wake-up event from worker thread.
        let (target_vis, seq) = {
            let s = self.shared.read();
            (s.window_visible, s.window_cmd_seq)
        };
        if seq != self.last_window_cmd_seq {
            self.last_window_cmd_seq = seq;
            if target_vis {
                self.show_main_window(ctx);
            } else {
                self.hide_main_window(ctx);
            }
        }

        self.sync_config_from_worker();
        self.handle_key_capture();

        let snap = self.shared.read().snapshot.clone();
        if snap.should_exit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        // Clicking 'X' while AC EVO is connected (or in Steam auto-exit mode) hides instead of killing TCU.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.force_quit
            && (snap.connected || self.auto_exit)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_main_window(ctx);
        }

        // Guarantee 100% opaque main window even though GL context has alpha for the transparent child HUD.
        if self.window_visible {
            ctx.layer_painter(egui::LayerId::background()).rect_filled(
                ctx.screen_rect(),
                0.0,
                egui::Color32::from_rgb(16, 19, 24),
            );
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(egui::Color32::from_rgb(16, 19, 24))
                        .inner_margin(14.0),
                )
                .show(ctx, |ui| {
                    main_window::render_main_window(self, ui, &snap);
                });
        } else {
            // Minimal off-screen panel keeps the eframe render loop ticking smoothly for the child HUD.
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |_ui| {});
        }

        // Secondary transparent click-through Mini HUD overlay viewport.
        let show_hud = self.local_config.hud_enabled
            && (snap.connected
                || self.hud_drag_unlocked
                || !self.local_config.hide_hud_when_disconnected);
        if show_hud {
            let scale = self.local_config.hud_scale.clamp(0.75, 1.8);
            let hud_style = self.local_config.hud_style;
            let hud_size = match hud_style {
                HudStyle::AcEvoAddon => [118.0 * scale, 34.0 * scale],
                HudStyle::FullCard => [274.0 * scale, 96.0 * scale],
            };
            let passthrough = !self.hud_drag_unlocked;
            let hud_pos = self.local_config.hud_pos;
            let opacity = self.local_config.hud_opacity;
            let drag_unlocked = self.hud_drag_unlocked;
            let show_adaptation = self.local_config.hud_show_adaptation;
            let need_pos_cmd = self.hud_pos_from_ui_pending;
            let need_size_cmd = hud_style != self.last_hud_style;
            self.hud_pos_from_ui_pending = false;

            // Keep winit mouse_passthrough=false so WinHudController owns DWM alpha,
            // WS_EX_LAYERED / WS_EX_TRANSPARENT, and focus-free GetCursorPos/SetWindowPos dragging.
            let builder = egui::ViewportBuilder::default()
                .with_title("EvoShift HUD")
                .with_visible(true)
                .with_transparent(true)
                .with_decorations(false)
                .with_always_on_top()
                .with_resizable(false)
                .with_mouse_passthrough(false)
                .with_position(hud_pos)
                .with_inner_size(hud_size);

            let snap_for_hud = snap.clone();
            let mut hud_ppp = ctx.pixels_per_point().max(0.5);
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("evoshift_mini_hud"),
                builder,
                |hud_ctx, _class| {
                    hud_ppp = hud_ctx.pixels_per_point().max(0.5);
                    if need_size_cmd {
                        hud_ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                            hud_size[0],
                            hud_size[1],
                        )));
                    }
                    hud_overlay::render_hud_overlay(
                        hud_ctx,
                        &snap_for_hud,
                        hud_style,
                        scale,
                        opacity,
                        drag_unlocked,
                        show_adaptation,
                    );
                },
            );

            self.last_hud_style = hud_style;
            let dragged_pos = self.win_hud.sync(
                passthrough,
                drag_unlocked,
                hud_ppp,
                if need_pos_cmd { Some(hud_pos) } else { None },
            );
            if let Some(pos) = dragged_pos {
                if (pos[0] - self.local_config.hud_pos[0]).abs() > 1.0
                    || (pos[1] - self.local_config.hud_pos[1]).abs() > 1.0
                {
                    self.local_config.hud_pos = pos;
                    self.push_config();
                }
            }
        } else {
            self.win_hud.reset();
        }

        // Smooth repaint cadence: 60 FPS while dragging HUD, 30 FPS when connected/capturing.
        let repaint_ms = if self.hud_drag_unlocked {
            16
        } else if snap.connected || self.capturing_key.is_some() {
            33
        } else {
            150
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));
    }
}

pub fn mode_accent_color(mode: DriveMode, state: TcuState) -> egui::Color32 {
    match state {
        TcuState::Disabled => egui::Color32::from_rgb(110, 118, 129),
        TcuState::ManualMode => egui::Color32::from_rgb(122, 134, 152),
        TcuState::SafetyHold(_) | TcuState::Disconnected => egui::Color32::from_rgb(209, 134, 22),
        TcuState::ManualOverride { .. } => egui::Color32::from_rgb(142, 92, 246),
        _ => match mode {
            DriveMode::Eco => egui::Color32::from_rgb(38, 169, 102),
            DriveMode::Comfort => egui::Color32::from_rgb(43, 124, 233),
            DriveMode::Sport => egui::Color32::from_rgb(232, 122, 30),
            DriveMode::Track => egui::Color32::from_rgb(228, 22, 22),
            DriveMode::AutoSync => egui::Color32::from_rgb(88, 196, 220),
            DriveMode::Manual => egui::Color32::from_rgb(122, 134, 152),
        },
    }
}

pub fn mode_badge_text(selected: DriveMode, effective: DriveMode, state: TcuState) -> &'static str {
    match state {
        TcuState::Disconnected => "WAIT",
        TcuState::Disabled => "OFF",
        TcuState::ManualMode => "MANUAL",
        TcuState::SafetyHold(_) => "HOLD",
        TcuState::ManualOverride { .. } => "MANUAL",
        _ => {
            if selected == DriveMode::AutoSync {
                effective.label()
            } else {
                selected.label()
            }
        }
    }
}

pub fn format_gear_text(gear: Gear, connected: bool) -> String {
    if !connected {
        "-".to_string()
    } else {
        gear.to_display_str()
    }
}
