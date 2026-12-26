//! Transparent, always-on-top, click-through Mini HUD overlay viewport.
//! Supports **Design C** (`AcEvoAddon`: ultra-clean mode pill + 3 aggression underline bars)
//! and the classic **Full Card**.

use eframe::egui;

use evoshift_tcu::config::{DriveMode, HudStyle};
use evoshift_tcu::tcu::TcuState;

use super::{format_gear_text, mode_accent_color, mode_badge_text, UiSnapshot};

/// Render the secondary HUD viewport. Native Win32 dragging & DWM transparency are handled by `WinHudController`.
pub fn render_hud_overlay(
    ctx: &egui::Context,
    snap: &UiSnapshot,
    style: HudStyle,
    scale: f32,
    opacity: f32,
    drag_unlocked: bool,
    show_adaptation: bool,
) {
    match style {
        HudStyle::AcEvoAddon => {
            render_design_c(ctx, snap, scale, opacity, drag_unlocked, show_adaptation)
        }
        HudStyle::FullCard => {
            render_full_card(ctx, snap, scale, opacity, drag_unlocked, show_adaptation)
        }
    }
}

/// Design C — Ultra-clean AC EVO Add-on: single borderless mode pill + 3 thin underline bars.
/// No prefix letters (`T ·`, `S ·`), no `CORNER`/`COAST`/`SLIP` clutter, zero black box.
fn render_design_c(
    ctx: &egui::Context,
    snap: &UiSnapshot,
    scale: f32,
    opacity: f32,
    drag_unlocked: bool,
    show_adaptation: bool,
) {
    let alpha = (opacity.clamp(0.30, 1.0) * 255.0) as u8;
    let accent = mode_accent_color(snap.effective_mode, snap.state);

    let (mode_text, mode_fg) = addon_mode_label(
        snap.selected_mode,
        snap.effective_mode,
        snap.state,
        snap.override_remaining_s,
        snap.override_paused,
    );
    let pip_count = if matches!(snap.state, TcuState::ManualMode | TcuState::Disabled) {
        0
    } else if snap.aggression >= 0.70 {
        3
    } else if snap.aggression >= 0.35 {
        2
    } else if snap.aggression >= 0.05 {
        1
    } else {
        0
    };

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            let max_rect = ui.max_rect();
            let painter = ui.painter();

            if drag_unlocked {
                painter.rect_stroke(
                    max_rect.shrink(1.0),
                    4.0 * scale,
                    egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(88, 196, 220)),
                    egui::StrokeKind::Inside,
                );
            }

            let pill_h = 20.0 * scale;
            let bar_gap_y = 2.5 * scale;
            let bar_h = 3.0 * scale;
            let total_h = pill_h + bar_gap_y + bar_h;
            let top_y = max_rect.center().y - total_h * 0.5;

            let font_main = egui::FontId::proportional(11.0 * scale);
            let galley = painter.layout_no_wrap(mode_text, font_main, mode_fg);
            let pill_w = (galley.size().x + 18.0 * scale)
                .max(56.0 * scale)
                .min(max_rect.width() - 4.0 * scale);
            let pill_x = max_rect.center().x - pill_w * 0.5;

            // Main mode pill (solid motorsport hue, zero outer border unless flashing on mode switch).
            let pill_rect = egui::Rect::from_min_size(
                egui::pos2(pill_x, top_y),
                egui::vec2(pill_w, pill_h),
            );
            let pill_fill =
                egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha);
            painter.rect_filled(pill_rect, 3.0 * scale, pill_fill);
            if snap.mode_change_flash_s > 0.05 {
                painter.rect_stroke(
                    pill_rect,
                    3.0 * scale,
                    egui::Stroke::new(1.5_f32, egui::Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            } else if show_adaptation
                && snap.connected
                && !matches!(snap.state, TcuState::Disconnected | TcuState::Disabled)
                && snap.calibration_flash_s > 0.05
            {
                let fade = (snap.calibration_flash_s / 1.1).clamp(0.0, 1.0);
                let flash_col = egui::Color32::from_rgba_unmultiplied(
                    220,
                    255,
                    236,
                    (fade * alpha as f32) as u8,
                );
                painter.rect_stroke(
                    pill_rect,
                    3.0 * scale,
                    egui::Stroke::new(1.5_f32, flash_col),
                    egui::StrokeKind::Inside,
                );
            }
            // Subtle 4 px breathing dot while learning a new car; disappears cleanly once calibrated.
            if show_adaptation
                && snap.connected
                && !matches!(snap.state, TcuState::Disconnected | TcuState::Disabled)
                && snap.adaptation_confidence < 0.70
            {
                let t = ctx.input(|i| i.time) as f32;
                let pulse = (0.5 + 0.5 * (t * 3.2).sin()) * 0.60 + 0.35;
                let dot_col = egui::Color32::from_rgba_unmultiplied(
                    mode_fg.r(),
                    mode_fg.g(),
                    mode_fg.b(),
                    (pulse * alpha as f32).clamp(0.0, 255.0) as u8,
                );
                painter.circle_filled(
                    egui::pos2(pill_rect.right() - 4.5 * scale, pill_rect.top() + 4.5 * scale),
                    2.0 * scale,
                    dot_col,
                );
            }
            painter.galley(
                egui::pos2(
                    pill_rect.center().x - galley.size().x * 0.5,
                    pill_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                mode_fg,
            );

            // Under-pill bar: smooth countdown bar in Manual Override, else 3 ASIS aggression underline bars.
            let bar_y = pill_rect.bottom() + bar_gap_y;
            if matches!(snap.state, TcuState::ManualOverride { .. }) {
                let track_rect = egui::Rect::from_min_size(
                    egui::pos2(pill_rect.left(), bar_y),
                    egui::vec2(pill_w, bar_h),
                );
                let track_col = egui::Color32::from_rgba_unmultiplied(
                    255,
                    255,
                    255,
                    (alpha as f32 * 0.24) as u8,
                );
                painter.rect_filled(track_rect, 1.5 * scale, track_col);
                let frac = if snap.override_total_s > 0.1 {
                    (snap.override_remaining_s / snap.override_total_s).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if frac > 0.01 {
                    let fill_rect = egui::Rect::from_min_size(
                        egui::pos2(pill_rect.left(), bar_y),
                        egui::vec2(pill_w * frac, bar_h),
                    );
                    painter.rect_filled(fill_rect, 1.5 * scale, pill_fill);
                }
            } else {
                let seg_gap = 2.0 * scale;
                let seg_w = (pill_w - seg_gap * 2.0) / 3.0;
                for i in 0..3 {
                    let sx = pill_rect.left() + (i as f32) * (seg_w + seg_gap);
                    let seg_rect = egui::Rect::from_min_size(
                        egui::pos2(sx, bar_y),
                        egui::vec2(seg_w, bar_h),
                    );
                    let seg_color = if i < pip_count {
                        pill_fill
                    } else {
                        egui::Color32::from_rgba_unmultiplied(
                            255,
                            255,
                            255,
                            (alpha as f32 * 0.24) as u8,
                        )
                    };
                    painter.rect_filled(seg_rect, 1.0 * scale, seg_color);
                }
            }
        });
}

fn addon_mode_label(
    selected: DriveMode,
    effective: DriveMode,
    state: TcuState,
    override_rem_s: f32,
    override_paused: bool,
) -> (String, egui::Color32) {
    match state {
        TcuState::Disconnected => ("WAIT".to_string(), egui::Color32::from_rgb(16, 19, 24)),
        TcuState::Disabled => ("OFF".to_string(), egui::Color32::WHITE),
        TcuState::ManualMode => ("MANUAL".to_string(), egui::Color32::WHITE),
        TcuState::SafetyHold(_) => ("HOLD".to_string(), egui::Color32::from_rgb(16, 19, 24)),
        TcuState::ManualOverride { .. } => {
            if override_paused {
                ("MANUAL HOLD".to_string(), egui::Color32::WHITE)
            } else {
                (
                    format!("MANUAL {:.0}s", override_rem_s.ceil().max(1.0)),
                    egui::Color32::WHITE,
                )
            }
        }
        _ => {
            let m = if selected == DriveMode::AutoSync {
                effective
            } else {
                selected
            };
            match m {
                DriveMode::Eco => ("ECO".to_string(), egui::Color32::from_rgb(11, 17, 22)),
                DriveMode::Comfort => ("COMFORT".to_string(), egui::Color32::WHITE),
                DriveMode::Sport => ("SPORT".to_string(), egui::Color32::from_rgb(11, 17, 22)),
                DriveMode::Track => ("TRACK".to_string(), egui::Color32::WHITE),
                DriveMode::AutoSync => ("AUTO".to_string(), egui::Color32::from_rgb(11, 17, 22)),
                DriveMode::Manual => ("MANUAL".to_string(), egui::Color32::WHITE),
            }
        }
    }
}

/// Classic standalone Full Card HUD (selectable in Tuning & Profiles).
fn render_full_card(
    ctx: &egui::Context,
    snap: &UiSnapshot,
    scale: f32,
    opacity: f32,
    drag_unlocked: bool,
    show_adaptation: bool,
) {
    let alpha = (opacity.clamp(0.25, 1.0) * 255.0) as u8;
    let bg = egui::Color32::from_rgba_unmultiplied(12, 15, 20, alpha);
    let accent = mode_accent_color(snap.effective_mode, snap.state);
    let border_color = if drag_unlocked {
        egui::Color32::from_rgb(88, 196, 220)
    } else {
        accent.linear_multiply(0.75)
    };

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            let rect = ui.max_rect().shrink(2.0);
            let painter = ui.painter();

            painter.rect_filled(rect, 10.0 * scale, bg);
            painter.rect_stroke(
                rect,
                10.0 * scale,
                egui::Stroke::new(if drag_unlocked { 2.0_f32 } else { 1.2_f32 }, border_color),
                egui::StrokeKind::Inside,
            );

            let gear_str = format_gear_text(snap.frame.gear, snap.connected);
            let gear_center = egui::pos2(rect.left() + 38.0 * scale, rect.center().y - 5.0 * scale);
            painter.text(
                gear_center,
                egui::Align2::CENTER_CENTER,
                gear_str,
                egui::FontId::proportional(44.0 * scale),
                egui::Color32::WHITE,
            );

            let mode_text = mode_badge_text(snap.selected_mode, snap.effective_mode, snap.state);
            let pill_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 74.0 * scale, rect.top() + 14.0 * scale),
                egui::vec2(76.0 * scale, 24.0 * scale),
            );
            painter.rect_filled(pill_rect, 5.0 * scale, accent);
            painter.text(
                pill_rect.center(),
                egui::Align2::CENTER_CENTER,
                mode_text,
                egui::FontId::proportional(11.5 * scale),
                egui::Color32::from_rgb(10, 12, 16),
            );

            let speed_text = if snap.connected {
                format!("{:.0} km/h", snap.frame.speed_kmh)
            } else {
                "AC EVO".to_string()
            };
            painter.text(
                egui::pos2(rect.right() - 12.0 * scale, rect.top() + 26.0 * scale),
                egui::Align2::RIGHT_CENTER,
                speed_text,
                egui::FontId::proportional(13.0 * scale),
                egui::Color32::from_rgb(205, 213, 224),
            );

            let owned_override;
            let owned_mode_flash;
            let badge_opt = if drag_unlocked {
                Some("DRAG TO MOVE")
            } else if snap.mode_change_flash_s > 0.05 {
                let flash_label = match snap.state {
                    TcuState::Disabled => "OFF",
                    _ => snap.effective_mode.label(),
                };
                owned_mode_flash = format!("MODE -> {flash_label}");
                Some(owned_mode_flash.as_str())
            } else if snap.override_remaining_s > 0.05 {
                if snap.override_paused {
                    Some("MANUAL HOLD")
                } else {
                    owned_override = format!("MANUAL {:.0}s", snap.override_remaining_s.ceil());
                    Some(owned_override.as_str())
                }
            } else {
                snap.active_flags.primary_badge()
            };
            if let Some(badge) = badge_opt {
                let badge_color = if badge.starts_with("MODE -> ") {
                    egui::Color32::WHITE
                } else if badge.starts_with("MANUAL ") {
                    egui::Color32::from_rgb(142, 92, 246)
                } else {
                    match badge {
                        "OVER-REV" => egui::Color32::from_rgb(228, 22, 22),
                        "CORNER" | "SLIP" => egui::Color32::from_rgb(240, 176, 48),
                        "COAST HOLD" | "OD HOLD" => egui::Color32::from_rgb(98, 160, 210),
                        "0-GAS" => egui::Color32::from_rgb(209, 134, 22),
                        "KICKDOWN" | "DRAG TO MOVE" => egui::Color32::from_rgb(88, 196, 220),
                        _ => egui::Color32::from_rgb(140, 152, 170),
                    }
                };
                painter.text(
                    egui::pos2(rect.left() + 74.0 * scale, rect.top() + 52.0 * scale),
                    egui::Align2::LEFT_CENTER,
                    badge,
                    egui::FontId::proportional(11.5 * scale),
                    badge_color,
                );
            } else {
                let rpm_txt = if snap.connected {
                    format!("{} RPM", snap.frame.rpms)
                } else {
                    "WAITING...".to_string()
                };
                painter.text(
                    egui::pos2(rect.left() + 74.0 * scale, rect.top() + 52.0 * scale),
                    egui::Align2::LEFT_CENTER,
                    rpm_txt,
                    egui::FontId::proportional(11.5 * scale),
                    egui::Color32::from_rgb(155, 165, 180),
                );
            }

            if show_adaptation && snap.connected {
                let (adapt_txt, adapt_col) = if snap.adaptation_confidence < 0.70 {
                    (
                        format!("LEARN {:.0}%", snap.adaptation_confidence * 100.0),
                        egui::Color32::from_rgb(88, 196, 220),
                    )
                } else {
                    ("OPT".to_string(), egui::Color32::from_rgb(46, 184, 114))
                };
                painter.text(
                    egui::pos2(rect.right() - 12.0 * scale, rect.top() + 52.0 * scale),
                    egui::Align2::RIGHT_CENTER,
                    adapt_txt,
                    egui::FontId::proportional(10.0 * scale),
                    adapt_col,
                );
            }

            let bar_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 12.0 * scale, rect.bottom() - 18.0 * scale),
                egui::pos2(rect.right() - 12.0 * scale, rect.bottom() - 9.0 * scale),
            );
            painter.rect_filled(bar_rect, 3.0 * scale, egui::Color32::from_rgb(35, 42, 54));

            let frac = snap.rpm_frac.clamp(0.0, 1.0);
            if frac > 0.005 {
                let fill_rect = egui::Rect::from_min_max(
                    bar_rect.min,
                    egui::pos2(bar_rect.left() + bar_rect.width() * frac, bar_rect.max.y),
                );
                let rpm_color = if frac >= 0.92 {
                    egui::Color32::from_rgb(228, 22, 22)
                } else if frac >= 0.80 {
                    egui::Color32::from_rgb(240, 176, 48)
                } else {
                    accent
                };
                painter.rect_filled(fill_rect, 3.0 * scale, rpm_color);
            }

            let tick_x = bar_rect.left() + bar_rect.width() * snap.upshift_threshold.clamp(0.0, 1.0);
            painter.line_segment(
                [
                    egui::pos2(tick_x, bar_rect.top() - 2.0),
                    egui::pos2(tick_x, bar_rect.bottom() + 2.0),
                ],
                egui::Stroke::new(1.5_f32, egui::Color32::WHITE),
            );
        });
}
