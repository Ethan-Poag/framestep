use crate::app::{AppState, FocusMode};
use crate::shots::{crop_from_screen_rect, fit_rect};
use crate::state_shots::CaptureState;
use egui::{Color32, Rect, Vec2};

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    ui.horizontal(|ui| {
        for m in FocusMode::ALL {
            let tip = st.tip(m.label(), m.action());
            if ui.selectable_label(st.focus_mode == m, m.label()).on_hover_text(tip).clicked() {
                st.set_focus_mode(m);
            }
        }
        ui.separator();
        let armed = st.capture == CaptureState::Armed;
        let btn = egui::Button::new(if armed { "Drag a rectangle…" } else { "Capture" }).selected(armed);
        if ui.add_enabled(st.player.as_ref().map(|p| p.ready()).unwrap_or(false), btn).on_hover_text(st.tip("Pause and drag a rectangle over the frame", crate::hotkeys::Action::Capture)).clicked() {
            if armed { st.cancel_capture() } else { st.begin_capture() }
        }
        if let Some(p) = &st.player {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(&p.file_name).weak());
            });
        }
    });
    let avail = ui.available_rect_before_wrap();
    let (rect, _) = ui.allocate_exact_size(avail.size(), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Color32::from_gray(12));
    st.video_rect = None;

    match st.focus_mode {
        FocusMode::VideoOnly => video_pane(ui, rect, st),
        FocusMode::VideoAndShot => {
            let mid = rect.center().x;
            let l = Rect::from_min_max(rect.min, egui::pos2(mid - 2.0, rect.max.y));
            let r = Rect::from_min_max(egui::pos2(mid + 2.0, rect.min.y), rect.max);
            video_pane(ui, l, st);
            super::shot_view::last_shot_pane(ui, r, st);
        }
        FocusMode::ScreenshotOnly => super::shot_view::show(ui, rect, st),
        FocusMode::TileGrid => super::tiles::show(ui, rect, st),
    }
    // toast
    if let Some((msg, _)) = &st.toast {
        let p = ui.painter();
        let g = p.layout_no_wrap(msg.clone(), egui::FontId::proportional(14.0), Color32::WHITE);
        let r = Rect::from_center_size(egui::pos2(rect.center().x, rect.bottom() - 28.0), g.size() + Vec2::splat(14.0));
        p.rect_filled(r, 6.0, Color32::from_black_alpha(220));
        p.galley(r.min + Vec2::splat(7.0), g, Color32::WHITE);
    }
}

pub fn centered_text(ui: &egui::Ui, rect: Rect, big: &str, small: &str) {
    let p = ui.painter();
    p.text(rect.center() - Vec2::new(0.0, 10.0), egui::Align2::CENTER_CENTER, big, egui::FontId::proportional(20.0), Color32::from_gray(150));
    if !small.is_empty() {
        p.text(rect.center() + Vec2::new(0.0, 16.0), egui::Align2::CENTER_CENTER, small, egui::FontId::proportional(12.0), Color32::from_gray(100));
    }
}

fn video_pane(ui: &mut egui::Ui, rect: Rect, st: &mut AppState) {
    let Some(p) = st.player.as_ref() else {
        centered_text(ui, rect, "No video open", "Pick a video in the folder panel on the left");
        return;
    };
    if let Some(e) = &p.error {
        centered_text(ui, rect, "Cannot play this file", e);
        return;
    }
    let Some(tex) = &p.texture else {
        let msg = if p.ready() { "Decoding…".to_string() } else { format!("Opening and indexing… {:.0}%", p.index_progress * 100.0) };
        centered_text(ui, rect, &msg, "");
        return;
    };
    let ts = tex.resolution_vec2();
    let r = fit_rect(rect, ts.x, ts.y);
    let want_nearest = crate::shots::use_nearest(crate::shots::display_scale(r.width(), ui.ctx().pixels_per_point(), ts.x as u32), st.settings.nearest_when_zoomed);
    ui.painter().image(tex.id(), r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    let frame_dims = p.shown.as_ref().map(|f| (f.width, f.height));
    st.video_rect = Some(r);
    if let Some(p) = st.player.as_mut() {
        p.set_nearest(want_nearest);
    }

    if st.capture != CaptureState::Armed {
        return;
    }
    // ---- region selection ----
    let resp = ui.interact(rect, ui.make_persistent_id(("capture", rect.min.x as i32)), egui::Sense::click_and_drag());
    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    let painter = ui.painter();
    painter.text(
        egui::pos2(rect.center().x, rect.top() + 14.0),
        egui::Align2::CENTER_CENTER,
        "Drag a rectangle over the frame to capture it  (Esc to cancel)",
        egui::FontId::proportional(14.0),
        Color32::from_rgb(255, 220, 90),
    );
    let Some((fw, fh)) = frame_dims else { return };
    if resp.dragged() {
        let start = ui.input(|i| i.pointer.press_origin());
        let end = ui.input(|i| i.pointer.latest_pos());
        if let (Some(a), Some(b)) = (start, end) {
            st.capture_drag = Some((a, b));
        }
    }
    if resp.dragged() || resp.drag_stopped() {
        // On the release frame egui has already forgotten the press origin: use the last seen drag.
        if let Some((a, b)) = st.capture_drag {
            let sel = Rect::from_two_pos(a, b);
            let crop = crop_from_screen_rect(r, fw, fh, sel);
            let vis = sel.intersect(r);
            if vis.is_positive() {
                let dim = Color32::from_black_alpha(130);
                let p = ui.painter();
                p.rect_filled(Rect::from_min_max(r.min, egui::pos2(r.max.x, vis.min.y)), 0.0, dim);
                p.rect_filled(Rect::from_min_max(egui::pos2(r.min.x, vis.max.y), r.max), 0.0, dim);
                p.rect_filled(Rect::from_min_max(egui::pos2(r.min.x, vis.min.y), egui::pos2(vis.min.x, vis.max.y)), 0.0, dim);
                p.rect_filled(Rect::from_min_max(egui::pos2(vis.max.x, vis.min.y), egui::pos2(r.max.x, vis.max.y)), 0.0, dim);
                p.rect_stroke(vis, 0.0, egui::Stroke::new(1.5, Color32::from_rgb(255, 220, 90)), egui::StrokeKind::Middle);
                if let Some(c) = crop {
                    p.text(vis.left_top() + Vec2::new(4.0, -10.0), egui::Align2::LEFT_CENTER, format!("{} x {} px", c.w, c.h), egui::FontId::monospace(12.0), Color32::from_rgb(255, 220, 90));
                }
            }
            if resp.drag_stopped() {
                st.capture_drag = None;
                match crop {
                    Some(c) => {
                        let now = st.now;
                        if let Err(e) = st.capture_crop(c, now) {
                            st.toast(e);
                        }
                    }
                    None => st.toast("Selection too small - drag a larger rectangle"),
                }
            }
        }
    }
}
