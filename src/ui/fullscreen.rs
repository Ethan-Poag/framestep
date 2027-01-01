//! Full-screen video: the video fills the window, everything else is hidden. A small overlay
//! (scrubber, readout, transport) appears on mouse activity and hides ~2 s later.

use crate::app::AppState;
use crate::state_view::ViewSlot;
use egui::{Color32, Vec2};

pub const OVERLAY_HIDE_SECS: f64 = 2.0;

/// Should the overlay be visible at time `now`?
pub fn overlay_visible(now: f64, last_activity: f64, interacting: bool) -> bool {
    interacting || now - last_activity < OVERLAY_HIDE_SECS
}

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    let ctx = ui.ctx().clone();
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);

    // mouse activity keeps the overlay up
    let (moved, down, scrolled) = ctx.input(|i| (i.pointer.delta() != Vec2::ZERO, i.pointer.any_down(), i.smooth_scroll_delta != Vec2::ZERO));
    if moved || down || scrolled {
        st.fs_last_activity = st.now;
    }
    super::focus::video_pane(ui, rect, st, ViewSlot::Fullscreen);

    let capturing = st.capture == crate::state_shots::CaptureState::Armed;
    let visible = overlay_visible(st.now, st.fs_last_activity, down || capturing);
    if visible {
        overlay(&ctx, rect, st);
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    } else {
        ctx.set_cursor_icon(egui::CursorIcon::None);
    }
    super::timeline::flag_editor_window(&ctx, st);
    super::focus::draw_toast(ui, rect, st, if visible { 120.0 } else { 40.0 });
    super::save_button::draw_save_toast(ui, rect, st, if visible { 160.0 } else { 80.0 });
}

fn overlay(ctx: &egui::Context, rect: egui::Rect, st: &mut AppState) {
    use crate::hotkeys::Action as A;
    let width = (rect.width() * 0.9).min(1400.0);
    let tip_prev = st.tip("Previous frame", A::StepBack);
    let tip_next = st.tip("Next frame", A::StepForward);
    let tip_play = st.tip("Play / pause", A::PlayPause);
    let tip_fit = st.tip("Fit the whole frame", A::ResetZoom);
    let tip_cap = st.tip("Screenshot: drag a rectangle", A::Capture);
    let tip_exit = st.tip("Leave full screen", A::ToggleFullscreen);
    let area = egui::Area::new(egui::Id::unique("fs-overlay")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -16.0]).show(ctx, |ui| {
        egui::Frame::NONE.fill(Color32::from_black_alpha(190)).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(width);
            super::timeline::scrubber(ui, st);
            ui.horizontal(|ui| {
                let ready = st.player.as_ref().map(|p| p.ready()).unwrap_or(false);
                ui.add_enabled_ui(ready, |ui| {
                    if ui.button("< Frame").on_hover_text(&tip_prev).clicked() {
                        st.player.as_mut().unwrap().step(-1);
                    }
                    let playing = st.player.as_ref().map(|p| p.is_playing()).unwrap_or(false);
                    if ui.add_sized([70.0, 24.0], egui::Button::new(if playing { "Pause" } else { "Play" })).on_hover_text(&tip_play).clicked() {
                        st.player.as_mut().unwrap().toggle_play();
                    }
                    if ui.button("Frame >").on_hover_text(&tip_next).clicked() {
                        st.player.as_mut().unwrap().step(1);
                    }
                });
                if let Some(p) = &st.player {
                    if p.ready() {
                        ui.separator();
                        let mono = |s: String| egui::RichText::new(s).monospace().color(Color32::WHITE);
                        ui.label(mono(format!("Frame {}", p.display_frame())));
                        ui.label(mono(p.time_readout()));
                        ui.label(mono(p.stamp_readout()));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Exit full screen").on_hover_text(&tip_exit).clicked() {
                        st.exit_fullscreen();
                    }
                    if ui.button("Capture").on_hover_text(&tip_cap).clicked() {
                        st.begin_capture();
                    }
                    if super::save_button::button(ui, st) {
                        st.request_save();
                    }
                    if ui.add_enabled(st.fs_view.is_zoomed(), egui::Button::new("Fit")).on_hover_text(&tip_fit).clicked() {
                        st.fs_view.reset();
                    }
                });
            });
        });
    });
    if area.response.contains_pointer() {
        st.fs_last_activity = st.now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_shows_on_activity_and_hides_after_two_seconds() {
        assert!(overlay_visible(10.0, 10.0, false));
        assert!(overlay_visible(11.9, 10.0, false));
        assert!(!overlay_visible(12.1, 10.0, false));
        assert!(overlay_visible(100.0, 10.0, true), "stays up while the mouse button is down / capturing");
    }
}
