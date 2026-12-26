//! Main English desktop control panel (`Dashboard`, `Controls & Setup`, `Tuning & Profiles`, `Diagnostics`).

use eframe::egui;

use evoshift_tcu::config::{
    format_steam_launch_option, DriveMode, GamepadModeBinding, HudStyle, InputStyle, KeySendMode,
    ManualOverridePolicy, TransmissionStyle,
};
use evoshift_tcu::input::{is_printable_chat_vk, vk_to_name, ShiftDirection};
use evoshift_tcu::tcu::safety::SafetyHoldReason;
use evoshift_tcu::tcu::TcuState;

use super::{
    format_gear_text, mode_accent_color, CaptureTarget, EvoShiftApp, UiSnapshot, UiTab,
    WorkerCommand,
};

pub fn render_main_window(app: &mut EvoShiftApp, ui: &mut egui::Ui, snap: &UiSnapshot) {
    // Header bar.
    ui.horizontal(|ui| {
        ui.heading(
            egui::RichText::new(format!("EVOSHIFT TCU v{}", env!("CARGO_PKG_VERSION")))
                .strong()
                .size(20.0)
                .color(egui::Color32::WHITE),
        );
        ui.label(
            egui::RichText::new("Smart Automatic Transmission for AC EVO")
                .size(12.0)
                .color(egui::Color32::from_rgb(138, 148, 166)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(egui::RichText::new("Quit").size(11.0))
                .clicked()
            {
                app.request_quit(ui.ctx());
            }
            let hide_label = format!("Hide ({})", vk_to_name(app.local_config.hotkey_toggle_window_vk));
            if ui
                .button(egui::RichText::new(hide_label).size(11.0))
                .clicked()
            {
                app.hide_main_window(ui.ctx());
            }
            let (pill_text, pill_color) = if snap.connected {
                ("CONNECTED — AC EVO", egui::Color32::from_rgb(46, 184, 114))
            } else {
                ("WAITING FOR AC EVO", egui::Color32::from_rgb(209, 134, 22))
            };
            egui::Frame::NONE
                .fill(pill_color.linear_multiply(0.18))
                .stroke(egui::Stroke::new(1.0_f32, pill_color))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(pill_text)
                            .strong()
                            .size(11.0)
                            .color(pill_color),
                    );
                });
        });
    });

    ui.add_space(6.0);

    // Tab bar.
    ui.horizontal(|ui| {
        for (tab, label) in [
            (UiTab::Dashboard, "Dashboard"),
            (UiTab::Controls, "Controls & Setup"),
            (UiTab::Tuning, "Tuning & Profiles"),
            (UiTab::Diagnostics, "Diagnostics & Recorder"),
        ] {
            let selected = app.active_tab == tab;
            let btn = egui::Button::new(
                egui::RichText::new(label)
                    .size(13.0)
                    .color(if selected {
                        egui::Color32::WHITE
                    } else {
                        egui::Color32::from_rgb(155, 165, 180)
                    }),
            )
            .fill(if selected {
                egui::Color32::from_rgb(38, 49, 68)
            } else {
                egui::Color32::from_rgb(22, 26, 33)
            })
            .corner_radius(6.0);
            if ui.add(btn).clicked() {
                app.active_tab = tab;
            }
        }
    });

    ui.separator();
    render_quick_mode_bar(app, ui);
    ui.add_space(6.0);

    // Safety / Advisory banners.
    if let TcuState::SafetyHold(SafetyHoldReason::InGameAutoShiftOn) = snap.state {
        render_banner(
            ui,
            SafetyHoldReason::InGameAutoShiftOn.message(),
            egui::Color32::from_rgb(248, 81, 73),
        );
        ui.add_space(6.0);
    } else if snap.auto_clutch_warning {
        render_banner(
            ui,
            "Tip: Enable Auto-Clutch in AC EVO Assists for smooth launches & downshifts (especially on Gamepad / Keyboard).",
            egui::Color32::from_rgb(218, 160, 32),
        );
        ui.add_space(6.0);
    }
    if snap.uipi_blocked_warning {
        render_banner(
            ui,
            "Windows blocked simulated key press (UIPI) — Run EvoShift TCU as Administrator!",
            egui::Color32::from_rgb(248, 81, 73),
        );
        ui.add_space(6.0);
    }
    if snap.focus_blocked_warning && app.local_config.require_acevo_focused {
        render_banner(
            ui,
            "Focus Guard active: AC EVO is not the active window, so key shifts are paused.",
            egui::Color32::from_rgb(88, 196, 220),
        );
        ui.add_space(6.0);
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| match app.active_tab {
            UiTab::Dashboard => render_dashboard(app, ui, snap),
            UiTab::Controls => render_controls(app, ui, snap),
            UiTab::Tuning => render_tuning(app, ui, snap),
            UiTab::Diagnostics => render_diagnostics(app, ui, snap),
        });
}

fn render_banner(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    egui::Frame::NONE
        .fill(color.linear_multiply(0.14))
        .stroke(egui::Stroke::new(1.0_f32, color))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("⚠").color(color).strong());
                ui.label(egui::RichText::new(text).color(egui::Color32::WHITE).size(12.5));
            });
        });
}

fn render_dashboard(app: &mut EvoShiftApp, ui: &mut egui::Ui, snap: &UiSnapshot) {
    let accent = mode_accent_color(snap.effective_mode, snap.state);

    // Big live status card.
    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(40, 48, 62)))
        .corner_radius(10.0)
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Big Gear box (fixed width so it never stretches across the whole dashboard).
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgb(13, 16, 21))
                    .stroke(egui::Stroke::new(2.0_f32, accent))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(72.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("GEAR")
                                    .size(10.0)
                                    .color(egui::Color32::from_rgb(130, 140, 155)),
                            );
                            ui.label(
                                egui::RichText::new(format_gear_text(
                                    snap.frame.gear,
                                    snap.connected,
                                ))
                                .size(50.0)
                                .strong()
                                .color(egui::Color32::WHITE),
                            );
                        });
                    });

                ui.add_space(16.0);

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(snap.state.label())
                                .strong()
                                .size(16.0)
                                .color(accent),
                        );
                        if snap.override_remaining_s > 0.05 {
                            ui.label(
                                egui::RichText::new(format!("({:.1}s)", snap.override_remaining_s))
                                    .size(13.0)
                                    .color(egui::Color32::from_rgb(190, 155, 255)),
                            );
                        }
                        if app.local_config.drive_mode == DriveMode::AutoSync && snap.connected {
                            ui.label(
                                egui::RichText::new(format!(
                                    "→ {}",
                                    snap.effective_mode.label()
                                ))
                                .size(13.0)
                                .color(egui::Color32::from_rgb(160, 175, 195)),
                            );
                        }
                    });

                    let car_label = if snap.connected && !snap.frame.car_model.is_empty() {
                        format!(
                            "{}  |  {}",
                            snap.frame.car_model,
                            snap.profile.transmission_style.label()
                        )
                    } else {
                        "Launch Assetto Corsa EVO to begin live telemetry".to_string()
                    };
                    ui.label(
                        egui::RichText::new(car_label)
                            .size(12.5)
                            .color(egui::Color32::from_rgb(180, 190, 205)),
                    );

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        metric_cell(ui, "SPEED", &format!("{:.0} km/h", snap.frame.speed_kmh));
                        ui.add_space(18.0);
                        metric_cell(
                            ui,
                            "RPM",
                            &format!("{} / {:.0}", snap.frame.rpms, snap.effective_max_rpm),
                        );
                        ui.add_space(18.0);
                        metric_cell(ui, "POWER", &format!("{} BHP", snap.frame.current_bhp));
                        ui.add_space(18.0);
                        metric_cell(
                            ui,
                            "MAX GEARS",
                            &if snap.effective_max_gears > 0 {
                                snap.effective_max_gears.to_string()
                            } else {
                                "AUTO".to_string()
                            },
                        );
                    });

                    ui.add_space(8.0);
                    // Active guard chips.
                    ui.horizontal_wrapped(|ui| {
                        guard_chip(ui, "CORNER HOLD", snap.active_flags.corner_hold, egui::Color32::from_rgb(240, 176, 48));
                        guard_chip(ui, "SLIP HOLD", snap.active_flags.slip_hold, egui::Color32::from_rgb(240, 136, 62));
                        guard_chip(ui, "LOCK HOLD", snap.active_flags.lock_hold, egui::Color32::from_rgb(248, 81, 73));
                        guard_chip(ui, "OVER-REV BLOCK", snap.active_flags.over_rev_block, egui::Color32::from_rgb(248, 81, 73));
                        guard_chip(ui, "KICKDOWN", snap.active_flags.kickdown, egui::Color32::from_rgb(88, 196, 220));
                        guard_chip(ui, "BRAKE DS", snap.active_flags.brake_downshift, egui::Color32::from_rgb(56, 139, 253));
                        guard_chip(ui, "GRADE HOLD", snap.active_flags.grade_hold, egui::Color32::from_rgb(138, 160, 200));
                        guard_chip(ui, "COAST HOLD", snap.active_flags.coast_hold, egui::Color32::from_rgb(98, 160, 210));
                        guard_chip(ui, "OD HOLD", snap.active_flags.overdrive_hold, egui::Color32::from_rgb(120, 145, 210));
                        guard_chip(ui, "0-GAS HOLD", snap.active_flags.zero_gas_hold, egui::Color32::from_rgb(209, 134, 22));
                        guard_chip(ui, "LAUNCH HOLD", snap.active_flags.launch_hold, egui::Color32::from_rgb(163, 113, 247));
                    });
                });
            });

            ui.add_space(12.0);
            render_rpm_bar(ui, snap);
            ui.add_space(6.0);
            render_aggression_bar(ui, snap.aggression);
        });

    ui.add_space(12.0);
    ui.label(
        egui::RichText::new("DRIVE MODE")
            .strong()
            .size(11.5)
            .color(egui::Color32::from_rgb(140, 152, 170)),
    );
    ui.add_space(4.0);

    ui.horizontal_wrapped(|ui| {
        for mode in DriveMode::ALL {
            let active = app.local_config.enabled && app.local_config.drive_mode == mode;
            let color = mode_accent_color(mode, TcuState::Active);
            let btn = egui::Button::new(
                egui::RichText::new(mode.label())
                    .strong()
                    .size(13.0)
                    .color(if active {
                        egui::Color32::from_rgb(12, 15, 20)
                    } else {
                        egui::Color32::WHITE
                    }),
            )
            .min_size(egui::vec2(106.0, 38.0))
            .fill(if active {
                color
            } else {
                egui::Color32::from_rgb(28, 34, 45)
            })
            .stroke(egui::Stroke::new(1.0_f32, if active { color } else { egui::Color32::from_rgb(48, 57, 74) }))
            .corner_radius(7.0);

            let resp = ui.add(btn);
            if mode_btn_triggered(ui, &resp) {
                app.set_drive_mode(mode);
            }
        }

        let off_active = !app.local_config.enabled;
        let off_btn = egui::Button::new(
            egui::RichText::new("OFF (MANUAL)")
                .strong()
                .size(13.0)
                .color(if off_active {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::from_rgb(185, 195, 210)
                }),
        )
        .min_size(egui::vec2(124.0, 38.0))
        .fill(if off_active {
            egui::Color32::from_rgb(110, 118, 129)
        } else {
            egui::Color32::from_rgb(28, 34, 45)
        })
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(72, 82, 96)))
        .corner_radius(7.0);

        let off_resp = ui.add(off_btn);
        if mode_btn_triggered(ui, &off_resp) {
            app.set_enabled(false);
        }
    });

    ui.add_space(12.0);
    // Mini HUD controls card.
    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(40, 48, 62)))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut app.local_config.hud_enabled, "Show Mini HUD Overlay")
                    .changed()
                {
                    if !app.local_config.hud_enabled {
                        app.hud_drag_unlocked = false;
                    }
                    app.push_config();
                }
                ui.add_space(16.0);
                ui.add_enabled(
                    app.local_config.hud_enabled,
                    egui::Checkbox::new(&mut app.hud_drag_unlocked, "Unlock HUD Drag"),
                );
                ui.add_space(16.0);
                if ui
                    .add_enabled(
                        app.local_config.hud_enabled,
                        egui::Checkbox::new(
                            &mut app.local_config.hide_hud_when_disconnected,
                            "Hide HUD when AC EVO is closed",
                        ),
                    )
                    .changed()
                {
                    app.push_config();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Hotkeys: {} Mode | {} Toggle | {} HUD | {} Window",
                            vk_to_name(app.local_config.hotkey_cycle_mode_vk),
                            vk_to_name(app.local_config.hotkey_toggle_tcu_vk),
                            vk_to_name(app.local_config.hotkey_toggle_hud_vk),
                            vk_to_name(app.local_config.hotkey_toggle_window_vk),
                        ))
                        .size(11.5)
                        .color(egui::Color32::from_rgb(138, 148, 166)),
                    );
                });
            });
            ui.label(
                egui::RichText::new(
                    "Note: The transparent click-through Mini HUD requires AC EVO in Borderless Windowed mode.",
                )
                .size(11.0)
                .color(egui::Color32::from_rgb(120, 130, 148)),
            );
        });

    if let TcuState::SafetyHold(reason) = snap.state {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(format!("Standby reason: {}", reason.message()))
                .size(12.0)
                .color(egui::Color32::from_rgb(209, 154, 48)),
        );
    }
}

fn render_controls(app: &mut EvoShiftApp, ui: &mut egui::Ui, snap: &UiSnapshot) {
    let mut changed = false;

    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Key Bindings (Must match AC EVO keyboard controls)").strong());
            ui.add_space(6.0);

            egui::Grid::new("keybind_grid")
                .num_columns(2)
                .spacing([24.0, 8.0])
                .show(ui, |ui| {
                    keybind_row(app, ui, "Shift Up Key", CaptureTarget::ShiftUp, app.local_config.shift_up_vk);
                    keybind_row(app, ui, "Shift Down Key", CaptureTarget::ShiftDown, app.local_config.shift_down_vk);
                    keybind_row(app, ui, "Hotkey: Cycle Mode", CaptureTarget::HotkeyMode, app.local_config.hotkey_cycle_mode_vk);
                    keybind_row(app, ui, "Hotkey: Toggle TCU", CaptureTarget::HotkeyToggle, app.local_config.hotkey_toggle_tcu_vk);
                    keybind_row(app, ui, "Hotkey: Toggle HUD", CaptureTarget::HotkeyHud, app.local_config.hotkey_toggle_hud_vk);
                    keybind_row(app, ui, "Hotkey: Show / Hide Window", CaptureTarget::HotkeyWindow, app.local_config.hotkey_toggle_window_vk);
                });

            if app.capturing_key.is_some() {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Press any keyboard key to bind (Esc to cancel)...")
                        .color(egui::Color32::from_rgb(88, 196, 220))
                        .strong(),
                );
            }

            if is_printable_chat_vk(app.local_config.shift_up_vk)
                || is_printable_chat_vk(app.local_config.shift_down_vk)
            {
                ui.add_space(8.0);
                render_banner(
                    ui,
                    "Online Chat Warning: Printable keys (letters/numbers) type into AC EVO's online chat on shifts. Switch to PgUp / PgDn or F13 / F14.",
                    egui::Color32::from_rgb(218, 160, 32),
                );
            }

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Online-Safe Presets & 3s AC EVO Auto-Bind")
                    .size(11.5)
                    .strong()
                    .color(egui::Color32::from_rgb(160, 175, 195)),
            );
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Preset: PgUp / PgDn").clicked() {
                    app.local_config.shift_up_vk = 0x21; // PgUp
                    app.local_config.shift_down_vk = 0x22; // PgDn
                    changed = true;
                }
                if ui.button("Preset: F13 / F14").clicked() {
                    app.local_config.shift_up_vk = 0x7C; // F13
                    app.local_config.shift_down_vk = 0x7D; // F14
                    changed = true;
                }
                let counting = snap.test_shift_countdown_s > 0.05;
                let up_label = if counting && snap.test_shift_dir == Some(ShiftDirection::Up) {
                    format!(
                        "Sending {} in {:.1}s...",
                        vk_to_name(app.local_config.shift_up_vk),
                        snap.test_shift_countdown_s
                    )
                } else {
                    "Send Up (3s)".to_string()
                };
                let down_label = if counting && snap.test_shift_dir == Some(ShiftDirection::Down) {
                    format!(
                        "Sending {} in {:.1}s...",
                        vk_to_name(app.local_config.shift_down_vk),
                        snap.test_shift_countdown_s
                    )
                } else {
                    "Send Down (3s)".to_string()
                };
                if ui
                    .add_enabled(!counting, egui::Button::new(up_label))
                    .clicked()
                {
                    let _ = app
                        .cmd_tx
                        .send(WorkerCommand::ScheduleTestShift(ShiftDirection::Up));
                }
                if ui
                    .add_enabled(!counting, egui::Button::new(down_label))
                    .clicked()
                {
                    let _ = app
                        .cmd_tx
                        .send(WorkerCommand::ScheduleTestShift(ShiftDirection::Down));
                }
            });
            ui.label(
                egui::RichText::new(
                    "Tip for F13 / F14: Click 'Preset: F13 / F14', click 'Send Up (3s)', then click Shift Up in AC EVO Controls before the countdown finishes.",
                )
                .size(11.0)
                .color(egui::Color32::from_rgb(130, 142, 160)),
            );
        });

    ui.add_space(10.0);

    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Controller & Input Behavior").strong());
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label("Input Style:");
                egui::ComboBox::from_id_salt("input_style_combo")
                    .selected_text(app.local_config.input_style.label())
                    .show_ui(ui, |ui| {
                        for style in InputStyle::ALL {
                            if ui
                                .selectable_value(&mut app.local_config.input_style, style, style.label())
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Key Injection Mode:");
                egui::ComboBox::from_id_salt("key_send_mode_combo")
                    .selected_text(app.local_config.key_send_mode.label())
                    .show_ui(ui, |ui| {
                        for mode in KeySendMode::ALL {
                            if ui
                                .selectable_value(
                                    &mut app.local_config.key_send_mode,
                                    mode,
                                    mode.label(),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });

            ui.add_space(4.0);
            if ui
                .add(
                    egui::Slider::new(&mut app.local_config.key_pulse_ms, 25..=120)
                        .text("Key Pulse Duration (ms)"),
                )
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut app.local_config.require_acevo_focused,
                    "Only send shifts when Assetto Corsa EVO window is focused (recommended)",
                )
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut app.local_config.neutral_launch_assist,
                    "Launch Assist: Shift Neutral -> 1st on throttle when stopped",
                )
                .changed()
            {
                changed = true;
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Gamepad Mode Button:");
                egui::ComboBox::from_id_salt("gamepad_mode_combo")
                    .selected_text(app.local_config.gamepad_mode_binding.label())
                    .show_ui(ui, |ui| {
                        for b in GamepadModeBinding::ALL {
                            if ui
                                .selectable_value(
                                    &mut app.local_config.gamepad_mode_binding,
                                    b,
                                    b.label(),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Wheel / HID Mode Button:");
                let bound_text = app
                    .local_config
                    .hid_mode_binding
                    .as_ref()
                    .map(|b| b.display_label())
                    .unwrap_or_else(|| "Not bound".to_string());
                ui.label(
                    egui::RichText::new(bound_text)
                        .monospace()
                        .color(if app.local_config.hid_mode_binding.is_some() {
                            egui::Color32::from_rgb(88, 196, 220)
                        } else {
                            egui::Color32::from_rgb(138, 148, 166)
                        }),
                );
                if snap.capturing_hid_mode {
                    if ui.button("Listening... (Cancel)").clicked() {
                        let _ = app.cmd_tx.send(WorkerCommand::CancelHidCapture);
                    }
                } else {
                    if ui.button("Bind Button").clicked() {
                        let _ = app.cmd_tx.send(WorkerCommand::StartHidCapture);
                    }
                    if app.local_config.hid_mode_binding.is_some() && ui.button("Clear").clicked() {
                        let _ = app.cmd_tx.send(WorkerCommand::ClearHidBinding);
                    }
                }
            });
            if snap.capturing_hid_mode {
                ui.label(
                    egui::RichText::new(
                        "Press any button on your steering wheel, button box, or controller...",
                    )
                    .size(11.5)
                    .color(egui::Color32::from_rgb(88, 196, 220)),
                );
            }
            if ui
                .checkbox(
                    &mut app.local_config.audio_feedback_enabled,
                    "Play subtle cockpit sound on mode / override change",
                )
                .changed()
            {
                changed = true;
            }

            ui.horizontal(|ui| {
                ui.label("Auto-Sync Fallback Mode:");
                egui::ComboBox::from_id_salt("autosync_fallback_combo")
                    .selected_text(app.local_config.auto_sync_fallback.label())
                    .show_ui(ui, |ui| {
                        for mode in [
                            DriveMode::Eco,
                            DriveMode::Comfort,
                            DriveMode::Sport,
                            DriveMode::Track,
                        ] {
                            if ui
                                .selectable_value(
                                    &mut app.local_config.auto_sync_fallback,
                                    mode,
                                    mode.label(),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
        });

    ui.add_space(10.0);

    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(20, 29, 38))
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(48, 86, 128)))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("Quick AC EVO Setup Guide")
                    .strong()
                    .color(egui::Color32::from_rgb(120, 185, 255)),
            );
            ui.add_space(4.0);
            ui.label("1. In AC EVO Assists: turn Auto-Shift OFF and turn Auto-Clutch ON.");
            ui.label(format!(
                "2. In AC EVO Keyboard Controls: bind Shift Up to '{}' and Shift Down to '{}'.",
                vk_to_name(app.local_config.shift_up_vk),
                vk_to_name(app.local_config.shift_down_vk),
            ));
            ui.label("3. For the Mini HUD Overlay, set AC EVO Video Mode to Borderless Windowed.");
        });

    ui.add_space(10.0);

    let steam_cmd = format_steam_launch_option(&snap.exe_path);
    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(20, 29, 38))
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(48, 86, 128)))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Steam Auto-Launch (Zero Background)")
                        .strong()
                        .color(egui::Color32::from_rgb(120, 185, 255)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let copied = app
                        .steam_copied_until
                        .is_some_and(|t| std::time::Instant::now() < t);
                    let btn_label = if copied {
                        "✓ Copied!"
                    } else {
                        "Copy Steam Launch Option"
                    };
                    if ui
                        .add_enabled(!snap.exe_path.is_empty(), egui::Button::new(btn_label))
                        .clicked()
                    {
                        ui.ctx().copy_text(steam_cmd.clone());
                        app.steam_copied_until =
                            Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Paste into Steam → Assetto Corsa EVO → Properties → General → Launch Options:")
                    .size(11.5)
                    .color(egui::Color32::from_rgb(180, 190, 205)),
            );
            ui.label(
                egui::RichText::new(&steam_cmd)
                    .monospace()
                    .size(11.0)
                    .color(egui::Color32::from_rgb(220, 230, 242)),
            );
        });

    if changed {
        app.push_config();
    }
}

fn render_tuning(app: &mut EvoShiftApp, ui: &mut egui::Ui, snap: &UiSnapshot) {
    let mut cfg_changed = false;

    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(format!("Active Vehicle Profile: {}", snap.profile.car_model))
                    .strong(),
            );
            ui.add_space(6.0);

            let mut style = snap.profile.transmission_style;
            ui.horizontal(|ui| {
                ui.label("Transmission Style:");
                egui::ComboBox::from_id_salt("trans_style_combo")
                    .selected_text(style.label())
                    .show_ui(ui, |ui| {
                        for s in TransmissionStyle::ALL {
                            if ui.selectable_value(&mut style, s, s.label()).changed() {
                                let _ = app.cmd_tx.send(WorkerCommand::SetTransmissionStyle(s));
                            }
                        }
                    });
            });
            ui.label(
                egui::RichText::new(style.description())
                    .size(11.5)
                    .color(egui::Color32::from_rgb(138, 148, 166)),
            );

            ui.add_space(8.0);
            let mut offset_pct = snap.profile.rpm_offset_pct * 100.0;
            let mut corner_sens = snap.profile.corner_sensitivity;
            let mut tuning_changed = false;
            if ui
                .add(egui::Slider::new(&mut offset_pct, -10.0..=10.0).text("Shift RPM Offset (%)"))
                .changed()
            {
                tuning_changed = true;
            }
            if ui
                .add(
                    egui::Slider::new(&mut corner_sens, 0.5..=1.5)
                        .text("Cornering Hold Sensitivity"),
                )
                .changed()
            {
                tuning_changed = true;
            }
            if tuning_changed {
                let _ = app.cmd_tx.send(WorkerCommand::SetProfileTuning {
                    rpm_offset_pct: offset_pct / 100.0,
                    corner_sensitivity: corner_sens,
                });
            }

            ui.add_space(8.0);
            if ui
                .checkbox(
                    &mut app.local_config.adaptive_learning_enabled,
                    "Adaptive Car Learning (WOT power curve, idle floor, shift latency & grip)",
                )
                .changed()
            {
                cfg_changed = true;
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Auto-Learned Vehicle Adaptation:")
                    .strong()
                    .size(12.0),
            );
            let idle_txt = snap
                .profile
                .learned_idle_rpm
                .map(|r| format!("{r:.0} RPM ({})", snap.profile.idle_samples))
                .unwrap_or_else(|| "Learning...".to_string());
            let peak_t_txt = snap
                .profile
                .learned_peak_torque_rpm_frac
                .map(|f| format!("{:.0}%", f * 100.0))
                .unwrap_or_else(|| "Learning...".to_string());
            let peak_p_txt = snap
                .profile
                .learned_peak_power_rpm_frac
                .map(|f| format!("{:.0}%", f * 100.0))
                .unwrap_or_else(|| "Learning...".to_string());
            let asp_txt = if let Some(sp) = snap.profile.learned_spool_rpm_frac {
                format!(
                    "Turbo · Spool {:.0}% ({:.2} bar)",
                    sp * 100.0,
                    snap.profile.max_boost_seen_bar
                )
            } else if snap.profile.max_boost_seen_bar >= 0.30 {
                format!("Turbo ({:.2} bar)", snap.profile.max_boost_seen_bar)
            } else if snap.profile.torque_curve_samples.values().sum::<u32>() >= 30 {
                "Naturally Aspirated".to_string()
            } else {
                "Learning...".to_string()
            };
            let shift_txt = snap
                .profile
                .learned_shift_ms_ema
                .map(|ms| format!("{ms:.0} ms ({})", snap.profile.shift_ms_samples))
                .unwrap_or_else(|| "Learning...".to_string());
            let grip_txt = match (snap.profile.learned_peak_lat_g, snap.profile.learned_peak_brake_g) {
                (Some(lat), Some(brk)) => format!("Lat {lat:.2} G / Brake {brk:.2} G"),
                (Some(lat), None) => format!("Lat {lat:.2} G / Brake ..."),
                (None, Some(brk)) => format!("Lat ... / Brake {brk:.2} G"),
                (None, None) => "Learning...".to_string(),
            };
            let pref_txt = snap
                .profile
                .preferred_mode
                .map(|m| m.label().to_string())
                .unwrap_or_else(|| "None".to_string());

            egui::Grid::new("car_adapt_grid")
                .num_columns(2)
                .spacing([18.0, 3.0])
                .show(ui, |ui| {
                    diag_pair(ui, "Idle Floor", &idle_txt);
                    ui.end_row();
                    diag_pair(ui, "Peak Torque / Power", &format!("{peak_t_txt} / {peak_p_txt}"));
                    ui.end_row();
                    diag_pair(ui, "Aspiration / Spool", &asp_txt);
                    ui.end_row();
                    diag_pair(ui, "Shift Latency", &shift_txt);
                    ui.end_row();
                    diag_pair(ui, "Grip Envelope", &grip_txt);
                    ui.end_row();
                    diag_pair(ui, "Remembered Mode", &pref_txt);
                    ui.end_row();
                });

            ui.add_space(8.0);
            ui.label(egui::RichText::new("Learned Gear Ratios (RPM per km/h):").strong().size(12.0));
            if snap.profile.learned_ratios.is_empty() {
                ui.label(
                    egui::RichText::new("Drive steadily in each gear to auto-learn exact ratios for over-rev protection.")
                        .size(11.5)
                        .color(egui::Color32::from_rgb(138, 148, 166)),
                );
            } else {
                egui::Grid::new("ratio_grid")
                    .num_columns(3)
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("Gear").strong());
                        ui.label(egui::RichText::new("Ratio").strong());
                        ui.label(egui::RichText::new("Samples").strong());
                        ui.end_row();
                        for (g, r) in &snap.profile.learned_ratios {
                            let s = snap.profile.ratio_samples.get(g).copied().unwrap_or(0);
                            ui.label(format!("{g}"));
                            ui.label(format!("{r:.1}"));
                            ui.label(format!("{s}"));
                            ui.end_row();
                        }
                    });
            }

            ui.add_space(6.0);
            if ui.button("Reset Learned Data for This Car").clicked() {
                let _ = app.cmd_tx.send(WorkerCommand::ResetCarProfile);
            }
        });

    ui.add_space(10.0);

    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Manual Override & Global Defaults").strong());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Manual Override Policy:");
                egui::ComboBox::from_id_salt("override_policy_combo")
                    .selected_text(app.local_config.override_policy.label())
                    .show_ui(ui, |ui| {
                        for p in ManualOverridePolicy::ALL {
                            if ui
                                .selectable_value(
                                    &mut app.local_config.override_policy,
                                    p,
                                    p.label(),
                                )
                                .changed()
                            {
                                cfg_changed = true;
                            }
                        }
                    });
            });
            ui.label(
                egui::RichText::new(app.local_config.override_policy.description())
                    .size(11.5)
                    .color(egui::Color32::from_rgb(138, 148, 166)),
            );
            ui.add_space(4.0);
            let dur_enabled =
                app.local_config.override_policy == ManualOverridePolicy::SmartTemporary;
            ui.add_enabled_ui(dur_enabled, |ui| {
                if ui
                    .add(
                        egui::Slider::new(&mut app.local_config.override_duration_s, 1.0..=20.0)
                            .text("Manual Override Duration (s)"),
                    )
                    .changed()
                {
                    cfg_changed = true;
                }
            });
            ui.label(
                egui::RichText::new(
                    "Tip: Tap your Mode button (L3 / Insert / Wheel button) once to exit Manual Override immediately without changing modes.",
                )
                .size(11.0)
                .color(egui::Color32::from_rgb(120, 185, 255)),
            );
            ui.add_space(4.0);
            if ui
                .checkbox(
                    &mut app.local_config.override_redline_guard,
                    "Override Redline Protection (upshift at 97.5% RPM)",
                )
                .changed()
            {
                cfg_changed = true;
            }
            if ui
                .checkbox(
                    &mut app.local_config.override_stall_guard,
                    "Override Anti-Stall Protection (downshift below 13% RPM)",
                )
                .changed()
            {
                cfg_changed = true;
            }
            ui.add_space(4.0);
            if ui
                .checkbox(
                    &mut app.local_config.include_manual_in_cycle,
                    "Include MANUAL in Mode Button cycle (L3 / Insert / Wheel)",
                )
                .changed()
            {
                cfg_changed = true;
            }
            if ui
                .checkbox(
                    &mut app.local_config.remember_mode_per_car,
                    "Remember last Drive Mode per car (auto-restores MANUAL on stick-shift cars)",
                )
                .changed()
            {
                cfg_changed = true;
            }
        });

    ui.add_space(10.0);

    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Mini HUD Appearance & Position").strong());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("HUD Style:");
                egui::ComboBox::from_id_salt("hud_style_combo")
                    .selected_text(app.local_config.hud_style.label())
                    .show_ui(ui, |ui| {
                        for s in HudStyle::ALL {
                            if ui
                                .selectable_value(&mut app.local_config.hud_style, s, s.label())
                                .changed()
                            {
                                cfg_changed = true;
                            }
                        }
                    });
            });
            ui.add_space(4.0);
            if ui
                .add(egui::Slider::new(&mut app.local_config.hud_scale, 0.75..=1.6).text("HUD Scale"))
                .changed()
            {
                cfg_changed = true;
            }
            if ui
                .add(egui::Slider::new(&mut app.local_config.hud_opacity, 0.30..=1.0).text("HUD Opacity"))
                .changed()
            {
                cfg_changed = true;
            }
            if ui
                .checkbox(
                    &mut app.local_config.hud_show_adaptation,
                    "Show adaptation indicator on HUD",
                )
                .changed()
            {
                cfg_changed = true;
            }
            ui.horizontal(|ui| {
                ui.label("Position X:");
                if ui
                    .add(
                        egui::DragValue::new(&mut app.local_config.hud_pos[0])
                            .speed(1.0)
                            .range(0.0..=3840.0)
                            .suffix(" px"),
                    )
                    .changed()
                {
                    app.hud_pos_from_ui_pending = true;
                    cfg_changed = true;
                }
                ui.add_space(12.0);
                ui.label("Y:");
                if ui
                    .add(
                        egui::DragValue::new(&mut app.local_config.hud_pos[1])
                            .speed(1.0)
                            .range(0.0..=2160.0)
                            .suffix(" px"),
                    )
                    .changed()
                {
                    app.hud_pos_from_ui_pending = true;
                    cfg_changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Quick Presets:");
                if ui.button("Top-Left").clicked() {
                    app.local_config.hud_pos = [32.0, 32.0];
                    app.hud_pos_from_ui_pending = true;
                    cfg_changed = true;
                }
                if ui.button("Top-Right").clicked() {
                    app.local_config.hud_pos = [1620.0, 32.0];
                    app.hud_pos_from_ui_pending = true;
                    cfg_changed = true;
                }
                if ui.button("Bottom-Center").clicked() {
                    app.local_config.hud_pos = [830.0, 940.0];
                    app.hud_pos_from_ui_pending = true;
                    cfg_changed = true;
                }
                if ui.button("Bottom-Right").clicked() {
                    app.local_config.hud_pos = [1620.0, 940.0];
                    app.hud_pos_from_ui_pending = true;
                    cfg_changed = true;
                }
                if ui.button("AC EVO HUD").clicked() {
                    app.local_config.hud_pos = [1460.0, 990.0];
                    app.hud_pos_from_ui_pending = true;
                    cfg_changed = true;
                }
            });
        });

    if cfg_changed {
        app.push_config();
    }
}

fn render_diagnostics(app: &mut EvoShiftApp, ui: &mut egui::Ui, snap: &UiSnapshot) {
    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Telemetry Recorder (20 Hz JSONL + Auto Summary)").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let copied = app
                        .copied_feedback_until
                        .is_some_and(|t| std::time::Instant::now() < t);
                    let copy_label = if copied {
                        "✓ Copied!"
                    } else {
                        "Copy Test Summary"
                    };
                    if ui
                        .add_enabled(!snap.last_summary_text.is_empty(), egui::Button::new(copy_label))
                        .clicked()
                    {
                        ui.ctx().copy_text(snap.last_summary_text.clone());
                        app.copied_feedback_until =
                            Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                    }
                    let rec_label = if snap.recording_active {
                        format!("⏹ Stop Recording ({} frames)", snap.recording_frames)
                    } else {
                        "● Start Recording".to_string()
                    };
                    if ui.button(rec_label).clicked() {
                        let _ = app.cmd_tx.send(WorkerCommand::ToggleRecording);
                    }
                });
            });
            if !snap.last_summary_path.is_empty() {
                ui.label(
                    egui::RichText::new(format!("Summary: {}", snap.last_summary_path))
                        .size(11.0)
                        .color(egui::Color32::from_rgb(120, 185, 255)),
                );
            }
            if !snap.last_summary_text.is_empty() {
                ui.add_space(4.0);
                egui::CollapsingHeader::new("Latest Test Summary")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(&snap.last_summary_text)
                                .monospace()
                                .size(11.0)
                                .color(egui::Color32::from_rgb(205, 215, 228)),
                        );
                    });
            }
            if !snap.last_recording_path.is_empty() {
                ui.label(
                    egui::RichText::new(format!("File: {}", snap.last_recording_path))
                        .size(11.0)
                        .color(egui::Color32::from_rgb(138, 148, 166)),
                );
            }
            if !snap.base_dir.is_empty() {
                ui.label(
                    egui::RichText::new(format!("Data folder: {}", snap.base_dir))
                        .size(11.0)
                        .color(egui::Color32::from_rgb(120, 130, 148)),
                );
            }
        });

    ui.add_space(10.0);

    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Live Signals").strong());
            ui.add_space(4.0);
            egui::Grid::new("diag_grid")
                .num_columns(4)
                .spacing([22.0, 5.0])
                .show(ui, |ui| {
                    diag_pair(ui, "Throttle (Raw / Smooth)", &format!("{:.0}% / {:.0}%", snap.frame.gas * 100.0, snap.smooth_gas * 100.0));
                    diag_pair(ui, "Throttle Rate (dG/dt)", &format!("{:.2} /s", snap.raw_d_gas_dt));
                    ui.end_row();
                    diag_pair(
                        ui,
                        "Brake / Clutch",
                        &format!(
                            "{:.0}% / {} ({:.0}%)",
                            snap.frame.brake * 100.0,
                            if snap.frame.clutch >= 0.90 { "Engaged" } else { "Pressed" },
                            snap.frame.clutch * 100.0
                        ),
                    );
                    diag_pair(ui, "Lat G / Steer", &format!("{:.2} G / {:.2}", snap.frame.lat_g, snap.frame.steer_angle));
                    ui.end_row();
                    diag_pair(
                        ui,
                        "AC EVO Focused",
                        if snap.acevo_focused { "YES" } else { "NO" },
                    );
                    diag_pair(
                        ui,
                        "SendInput Status",
                        if snap.uipi_blocked_warning {
                            "BLOCKED (Run as Admin)"
                        } else {
                            "OK"
                        },
                    );
                    ui.end_row();
                    diag_pair(ui, "Max Slip Ratio", &format!("{:.3}", snap.frame.max_slip_ratio));
                    diag_pair(ui, "Driver Aggression", &format!("{:.0}%", snap.aggression * 100.0));
                    ui.end_row();
                    diag_pair(ui, "Pitch (rad)", &format!("{:.3}", snap.frame.pitch_rad));
                    ui.end_row();
                    diag_pair(ui, "Engine Type", snap.frame.engine_type.label());
                    diag_pair(ui, "In-Car Perf Mode", if snap.frame.performance_mode_name.is_empty() { "-" } else { &snap.frame.performance_mode_name });
                    ui.end_row();
                    diag_pair(
                        ui,
                        "Mode (Selected / Active)",
                        &format!(
                            "{} / {}",
                            if app.local_config.enabled {
                                snap.selected_mode.label()
                            } else {
                                "OFF"
                            },
                            snap.effective_mode.label()
                        ),
                    );
                    diag_pair(ui, "AC EVO Version", if snap.ac_evo_version.is_empty() { "-" } else { &snap.ac_evo_version });
                    ui.end_row();
                    diag_pair(ui, "Upshift / Downshift %", &format!("{:.1}% / {:.1}%", snap.upshift_threshold * 100.0, snap.downshift_threshold * 100.0));
                    ui.end_row();
                });
        });

    ui.add_space(10.0);

    egui::Frame::NONE
        .fill(egui::Color32::from_rgb(23, 28, 36))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Recent Shift Decisions").strong());
            ui.add_space(4.0);
            if snap.log.is_empty() {
                ui.label(
                    egui::RichText::new("No shift events recorded yet.")
                        .size(12.0)
                        .color(egui::Color32::from_rgb(138, 148, 166)),
                );
            } else {
                for entry in snap.log.iter().rev() {
                    let color = if entry.is_block {
                        egui::Color32::from_rgb(248, 110, 100)
                    } else {
                        egui::Color32::from_rgb(205, 215, 228)
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "[{:6.1}s] {} -> {}  [{}]  {}",
                            entry.timestamp_s,
                            entry.from_gear,
                            entry.to_label,
                            entry.mode.short_badge(),
                            entry.reason
                        ))
                        .size(11.5)
                        .monospace()
                        .color(color),
                    );
                }
            }
        });
}

fn mode_btn_triggered(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.clicked() || (resp.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()))
}

fn render_quick_mode_bar(app: &mut EvoShiftApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("MODE:")
                .size(10.5)
                .strong()
                .color(egui::Color32::from_rgb(138, 148, 166)),
        );
        for (mode, label) in [
            (DriveMode::Eco, "ECO"),
            (DriveMode::Comfort, "COMFORT"),
            (DriveMode::Sport, "SPORT"),
            (DriveMode::Track, "TRACK"),
            (DriveMode::AutoSync, "AUTO"),
            (DriveMode::Manual, "MANUAL"),
        ] {
            let active = app.local_config.enabled && app.local_config.drive_mode == mode;
            let color = mode_accent_color(mode, TcuState::Active);
            let btn = egui::Button::new(
                egui::RichText::new(label)
                    .size(11.0)
                    .strong()
                    .color(if active {
                        egui::Color32::from_rgb(12, 15, 20)
                    } else {
                        egui::Color32::from_rgb(200, 208, 220)
                    }),
            )
            .min_size(egui::vec2(64.0, 22.0))
            .fill(if active {
                color
            } else {
                egui::Color32::from_rgb(26, 31, 40)
            })
            .stroke(egui::Stroke::new(
                1.0_f32,
                if active {
                    color
                } else {
                    egui::Color32::from_rgb(46, 54, 68)
                },
            ))
            .corner_radius(5.0);
            let resp = ui.add(btn);
            if mode_btn_triggered(ui, &resp) {
                app.set_drive_mode(mode);
            }
        }
        let off_active = !app.local_config.enabled;
        let off_btn = egui::Button::new(
            egui::RichText::new("OFF")
                .size(11.0)
                .strong()
                .color(if off_active {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::from_rgb(175, 185, 200)
                }),
        )
        .min_size(egui::vec2(48.0, 22.0))
        .fill(if off_active {
            egui::Color32::from_rgb(110, 118, 129)
        } else {
            egui::Color32::from_rgb(26, 31, 40)
        })
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(66, 76, 90)))
        .corner_radius(5.0);
        let off_resp = ui.add(off_btn);
        if mode_btn_triggered(ui, &off_resp) {
            app.set_enabled(false);
        }
    });
}

fn keybind_row(
    app: &mut EvoShiftApp,
    ui: &mut egui::Ui,
    label: &str,
    target: CaptureTarget,
    vk: u16,
) {
    ui.label(label);
    let is_capturing = app.capturing_key == Some(target);
    let text = if is_capturing {
        "Press key...".to_string()
    } else {
        vk_to_name(vk)
    };
    let btn = egui::Button::new(text).min_size(egui::vec2(120.0, 26.0));
    if ui.add(btn).clicked() {
        app.capturing_key = Some(target);
        app.capture_cooldown_frames = 10;
    }
    ui.end_row();
}

fn metric_cell(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(
            egui::RichText::new(label)
                .size(10.0)
                .color(egui::Color32::from_rgb(130, 140, 155)),
        );
        ui.label(
            egui::RichText::new(value)
                .size(15.0)
                .strong()
                .color(egui::Color32::WHITE),
        );
    });
}

fn guard_chip(ui: &mut egui::Ui, label: &str, active: bool, color: egui::Color32) {
    let fg = if active {
        egui::Color32::from_rgb(12, 15, 20)
    } else {
        egui::Color32::from_rgb(100, 110, 124)
    };
    let bg = if active {
        color
    } else {
        egui::Color32::from_rgb(30, 35, 44)
    };
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).size(10.0).strong().color(fg));
        });
}

fn diag_pair(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(
        egui::RichText::new(label)
            .size(11.5)
            .color(egui::Color32::from_rgb(138, 148, 166)),
    );
    ui.label(
        egui::RichText::new(value)
            .size(12.0)
            .monospace()
            .color(egui::Color32::WHITE),
    );
}

fn render_rpm_bar(ui: &mut egui::Ui, snap: &UiSnapshot) {
    let desired_size = egui::vec2(ui.available_width().max(200.0), 16.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(13, 16, 21));

    let frac = snap.rpm_frac.clamp(0.0, 1.0);
    if frac > 0.005 {
        let fill = egui::Rect::from_min_max(
            rect.min,
            egui::pos2(rect.left() + rect.width() * frac, rect.max.y),
        );
        let color = if frac >= 0.92 {
            egui::Color32::from_rgb(248, 81, 73)
        } else if frac >= 0.80 {
            egui::Color32::from_rgb(240, 176, 48)
        } else {
            mode_accent_color(snap.effective_mode, snap.state)
        };
        painter.rect_filled(fill, 4.0, color);
    }

    // Downshift and upshift target markers.
    let down_x = rect.left() + rect.width() * snap.downshift_threshold.clamp(0.0, 1.0);
    painter.line_segment(
        [egui::pos2(down_x, rect.top() - 2.0), egui::pos2(down_x, rect.bottom() + 2.0)],
        egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(88, 196, 220)),
    );
    let up_x = rect.left() + rect.width() * snap.upshift_threshold.clamp(0.0, 1.0);
    painter.line_segment(
        [egui::pos2(up_x, rect.top() - 2.0), egui::pos2(up_x, rect.bottom() + 2.0)],
        egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
    );
}

fn render_aggression_bar(ui: &mut egui::Ui, aggression: f32) {
    let agg = aggression.clamp(0.0, 1.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("ASIS DRIVER AGGRESSION")
                .size(10.0)
                .color(egui::Color32::from_rgb(130, 140, 155)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!("{:.0}%", agg * 100.0))
                    .size(10.5)
                    .strong()
                    .color(egui::Color32::from_rgb(210, 218, 230)),
            );
        });
    });
    let desired_size = egui::vec2(ui.available_width().max(200.0), 8.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0_f32, egui::Color32::from_rgb(13, 16, 21));
    if agg > 0.005 {
        let color = if agg >= 0.80 {
            egui::Color32::from_rgb(248, 81, 73)
        } else if agg >= 0.50 {
            egui::Color32::from_rgb(240, 136, 62)
        } else if agg >= 0.25 {
            egui::Color32::from_rgb(56, 139, 253)
        } else {
            egui::Color32::from_rgb(46, 184, 114)
        };
        let fill = egui::Rect::from_min_max(
            rect.min,
            egui::pos2(rect.left() + rect.width() * agg, rect.max.y),
        );
        painter.rect_filled(fill, 3.0_f32, color);
    }
}
