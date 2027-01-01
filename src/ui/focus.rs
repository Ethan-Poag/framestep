use crate::app::{AppState, FocusMode};
use crate::shots::crop_from_screen_rect;
use crate::state_view::ViewSlot;
use crate::state_shots::CaptureState;
use crate::editor::{EditTarget, Tool};
use super::canvas::Geo;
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
        let zoomed = st.active_view_zoomed();
        if ui.add_enabled(zoomed, egui::Button::new("Fit")).on_hover_text(st.tip("Reset zoom: fit the whole image in the view (scroll wheel zooms, middle-drag or Space+drag pans)", crate::hotkeys::Action::ResetZoom)).clicked() {
            st.reset_zoom();
        }
        if ui.add_enabled(st.player.is_some(), egui::Button::new("Full screen")).on_hover_text(st.tip("Full-screen video (double-click the video also works)", crate::hotkeys::Action::ToggleFullscreen)).clicked() {
            st.enter_fullscreen();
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

    // which pane do the arrow keys control? a click in the video half / the screenshot half decides
    let mid = rect.center().x;
    let (l, r) = (Rect::from_min_max(rect.min, egui::pos2(mid - 2.0, rect.max.y)), Rect::from_min_max(egui::pos2(mid + 2.0, rect.min.y), rect.max));
    if st.focus_mode == FocusMode::VideoAndShot && ui.input(|i| i.pointer.primary_pressed()) {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            if l.contains(p) {
                st.pane_focus = crate::app::PaneFocus::Video;
            } else if r.contains(p) {
                st.pane_focus = crate::app::PaneFocus::Shots;
            }
        }
    }
    match st.focus_mode {
        FocusMode::VideoOnly => video_pane(ui, rect, st, ViewSlot::Windowed),
        FocusMode::VideoAndShot => {
            video_pane(ui, l, st, ViewSlot::Windowed);
            super::shot_view::last_shot_pane(ui, r, st);
        }
        FocusMode::ScreenshotOnly => super::shot_view::show(ui, rect, st),
        FocusMode::TileGrid => super::tiles::show(ui, rect, st),
    }
    // visible focus: an accent border around the pane the arrow keys control
    let active = match (st.focus_mode, st.effective_pane_focus()) {
        (FocusMode::VideoAndShot, crate::app::PaneFocus::Video) => l,
        (FocusMode::VideoAndShot, _) => r,
        _ => rect,
    };
    ui.painter().rect_stroke(active.shrink(1.0), 0.0, egui::Stroke::new(2.0, Color32::from_rgb(60, 140, 220)), egui::StrokeKind::Inside);
    draw_toast(ui, rect, st, 28.0);
    super::save_button::draw_save_toast(ui, rect, st, 68.0);
}

pub fn draw_toast(ui: &egui::Ui, rect: Rect, st: &AppState, from_bottom: f32) {
    if let Some((msg, _)) = &st.toast {
        let p = ui.painter();
        let g = p.layout_no_wrap(msg.clone(), egui::FontId::proportional(14.0), Color32::WHITE);
        let r = Rect::from_center_size(egui::pos2(rect.center().x, rect.bottom() - from_bottom), g.size() + Vec2::splat(14.0));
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

/// The video with zoom/pan, region capture and double-click-to-full-screen. Used in the normal layout and in
/// full screen (`slot` picks the zoom state). `rect` is the pane; the image rectangle on screen is
/// `view.image_rect(rect, ..)` and every screen -> native mapping goes through it.
pub fn video_pane(ui: &mut egui::Ui, rect: Rect, st: &mut AppState, slot: ViewSlot) {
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
    let tex_id = tex.id();
    let frame_dims = p.shown.as_ref().map(|f| (f.width, f.height));
    let armed = st.capture == CaptureState::Armed;
    let shown_frame = st.player.as_ref().and_then(|p| p.shown.as_ref()).map(|f| f.index);
    // A paused video frame can be annotated like a screenshot (not in full screen, not while a capture rectangle is dragged).
    let interactive = slot == ViewSlot::Windowed && st.video_target(true).is_some();
    let tool_busy = interactive && (st.editor.tool != Tool::Select || st.editor.drag.is_some() || st.editor.draft.is_some() || st.editor.inline_edit.is_some());

    let resp = ui.interact(rect, ui.make_persistent_id(("video-pane", slot as u8)), egui::Sense::click_and_drag());
    let mut view = st.view(slot);
    // ---- zoom toward the cursor (wheel / pinch) ----
    if resp.hovered() {
        let (scroll, pinch, ptr) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta(), i.pointer.hover_pos()));
        let factor = crate::view::scroll_to_factor(scroll) * pinch;
        if (factor - 1.0).abs() > 1e-6 {
            if let Some(ptr) = ptr {
                view.zoom_at(ptr, factor, rect, ts.x, ts.y);
            }
        }
    }
    // ---- pan: middle drag, Space + drag, or plain drag when zoomed and not selecting a region ----
    let space = ui.input(|i| i.key_down(egui::Key::Space));
    let panning = resp.dragged_by(egui::PointerButton::Middle) || (resp.dragged_by(egui::PointerButton::Primary) && (space || (!armed && view.is_zoomed() && !tool_busy)));
    if panning {
        let d = ui.input(|i| i.pointer.delta());
        view.pan_by(d, rect, ts.x, ts.y);
        if space && st.space_pending.is_some() {
            st.space_pending = Some(true); // this Space press was a pan, not play/pause
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    view.clamp(rect, ts.x, ts.y);
    st.set_view(slot, view);

    let r = view.image_rect(rect, ts.x, ts.y);
    ui.painter_at(rect).image(tex_id, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    let want_nearest = crate::shots::use_nearest(crate::shots::display_scale(r.width(), ui.ctx().pixels_per_point(), ts.x as u32), st.settings.nearest_when_zoomed);
    if let Some(p) = st.player.as_mut() {
        p.set_nearest(want_nearest);
    }
    st.video_rect = Some(r);
    // vector overlay of the annotations of exactly this frame (nothing to do - and nothing cached - for other frames)
    if let Some(f) = shown_frame {
        let n = st.frame_annotations.get(&f).map(|v| v.len()).unwrap_or(0);
        if n > 0 {
            if let Some((ov, at)) = st.overlay_tex_for(ui.ctx(), EditTarget::VideoFrame(f), r, rect) {
                ui.painter_at(rect).image(ov.id(), at, super::shot_view::UV, Color32::WHITE);
            }
            let g = ui.painter_at(rect).layout_no_wrap(format!("Annotated ({n})"), egui::FontId::proportional(12.0), Color32::from_rgb(255, 235, 150));
            let b = Rect::from_min_size(rect.left_top() + Vec2::new(8.0, 8.0), g.size() + Vec2::new(12.0, 6.0));
            let p = ui.painter_at(rect);
            p.rect_filled(b, 4.0, Color32::from_black_alpha(170));
            p.galley(b.min + Vec2::new(6.0, 3.0), g, Color32::WHITE);
        }
    }
    let mut used_double = false;
    if interactive && !panning {
        if let Some(t) = st.video_target(true) {
            let g = Geo { r, pane: rect, scale: r.width() / ts.x };
            used_double = super::canvas::interact(ui, &resp, g, st, t);
            super::canvas::selection_overlay(ui, g, st, t);
        }
    }
    if view.is_zoomed() {
        ui.painter_at(rect).text(rect.right_top() + Vec2::new(-8.0, 8.0), egui::Align2::RIGHT_TOP, format!("{:.1}x", r.width() / ts.x), egui::FontId::monospace(12.0), Color32::from_white_alpha(170));
    }

    if !armed {
        let annotating = interactive && (st.editor.tool != Tool::Select || st.editor.selected.is_some() || st.editor.inline_edit.is_some());
        if resp.double_clicked() && !used_double && !annotating {
            st.toggle_fullscreen();
        }
        return;
    }
    // ---- region selection ----
    if panning {
        return;
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    let painter = ui.painter_at(rect);
    painter.text(
        egui::pos2(rect.center().x, rect.top() + 14.0),
        egui::Align2::CENTER_CENTER,
        "Drag a rectangle over the frame to capture it  (Esc to cancel; hold Shift to snap to the export shape)",
        egui::FontId::proportional(14.0),
        Color32::from_rgb(255, 220, 90),
    );
    let Some((fw, fh)) = frame_dims else { return };
    if resp.dragged() {
        let start = ui.input(|i| i.pointer.press_origin());
        let end = ui.input(|i| i.pointer.latest_pos());
        if let (Some(a), Some(b)) = (start, end) {
            // Shift: snap the rectangle to the export's fixed aspect ratio (fixed-ratio, scaled modes only)
            let e = &st.settings.export;
            let b = if ui.input(|i| i.modifiers.shift) && e.ratio == crate::settings::RatioMode::Fixed && e.mode != crate::settings::ExportMode::Native {
                let (w, h) = e.output_size();
                crate::shots::snap_to_aspect(a, b, w as f32 / h as f32)
            } else {
                b
            };
            st.capture_drag = Some((a, b));
        }
    }
    if resp.dragged() || resp.drag_stopped() {
        // On the release frame egui has already forgotten the press origin: use the last seen drag.
        if let Some((a, b)) = st.capture_drag {
            let sel = Rect::from_two_pos(a, b);
            let crop = crop_from_screen_rect(r, fw, fh, sel);
            let vis = sel.intersect(r).intersect(rect);
            if vis.is_positive() {
                let dim = Color32::from_black_alpha(130);
                let vr = r.intersect(rect);
                let p = ui.painter_at(rect);
                p.rect_filled(Rect::from_min_max(vr.min, egui::pos2(vr.max.x, vis.min.y)), 0.0, dim);
                p.rect_filled(Rect::from_min_max(egui::pos2(vr.min.x, vis.max.y), vr.max), 0.0, dim);
                p.rect_filled(Rect::from_min_max(egui::pos2(vr.min.x, vis.min.y), egui::pos2(vis.min.x, vis.max.y)), 0.0, dim);
                p.rect_filled(Rect::from_min_max(egui::pos2(vis.max.x, vis.min.y), egui::pos2(vr.max.x, vis.max.y)), 0.0, dim);
                p.rect_stroke(vis, 0.0, egui::Stroke::new(1.5, Color32::from_rgb(255, 220, 90)), egui::StrokeKind::Middle);
                if let Some(c) = crop {
                    p.text(vis.left_top() + Vec2::new(4.0, -10.0), egui::Align2::LEFT_CENTER, format!("{} x {} px", c.w, c.h), egui::FontId::monospace(12.0), Color32::from_rgb(255, 220, 90));
                }
            }
            if resp.drag_stopped() {
                st.capture_drag = None;
                // the selection is limited to what is visible in the pane
                let crop = crop_from_screen_rect(r, fw, fh, sel.intersect(rect));
                match crop {
                    Some(c) => {
                        let now = st.now;
                        match st.capture_crop(c, now) {
                            Ok(_) if st.fullscreen => {
                                let id = st.shots.last().map(|s| s.meta.id.clone()).unwrap_or_default();
                                st.toast(format!("Screenshot saved: {id}"));
                            }
                            Ok(_) => {}
                            Err(e) => st.toast(e),
                        }
                    }
                    None => st.toast("Selection too small - drag a larger rectangle"),
                }
            }
        }
    }
}
