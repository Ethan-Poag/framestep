use crate::app::{AppState, FocusMode};
use crate::editor::EditTarget;
use super::canvas::Geo;
use crate::shots::fit_rect;
use egui::{Color32, Rect, Sense, Vec2};

pub const UV: Rect = Rect { min: egui::pos2(0.0, 0.0), max: egui::pos2(1.0, 1.0) };

/// Draw a screenshot: the untouched pixels (nearest-neighbour when magnified), then the annotations and stamp as
/// vectors rasterised at *screen* resolution, so they stay crisp at any zoom. Same rasteriser and relative sizes as the export.
pub fn paint_shot(ui: &mut egui::Ui, st: &mut AppState, idx: usize, tex: &egui::TextureHandle, r: Rect, clip: Rect) {
    let painter = ui.painter_at(clip);
    painter.image(tex.id(), r, UV, Color32::WHITE);
    if let Some((ov, at)) = st.overlay_tex(ui.ctx(), idx, r, clip) {
        painter.image(ov.id(), at, UV, Color32::WHITE);
    }
}

/// The screenshot's name in a header: a label (double-click renames) or, while renaming, the inline editing row.
fn name_field(ui: &mut egui::Ui, st: &mut AppState, idx: usize, field_w: f32) {
    if matches!(&st.rename, Some(r) if r.shot_id == st.shots[idx].meta.id) {
        super::shot_dialogs::rename_row(ui, st, field_w);
        return;
    }
    let name = st.display_name(idx);
    let resp = ui.add(egui::Label::new(egui::RichText::new(&name).strong()).sense(Sense::click())).on_hover_text("Double-click to rename (F2)");
    if resp.double_clicked() {
        st.begin_rename(idx);
    }
    if ui.add_enabled(st.can_rename(), egui::Button::new("Rename").small()).on_hover_text(st.tip("Rename this screenshot's file (annotations stay linked)", crate::hotkeys::Action::RenameShot)).on_disabled_hover_text("Renaming needs a project folder").clicked() {
        st.begin_rename(idx);
    }
}

/// Right half of "video + last screenshot".
pub fn last_shot_pane(ui: &mut egui::Ui, rect: Rect, st: &mut AppState) {
    ui.painter().rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(1.0, Color32::from_gray(40)), egui::StrokeKind::Inside);
    let Some(idx) = st.selected.filter(|&i| i < st.shots.len()).or(st.shots.len().checked_sub(1)) else {
        super::focus::centered_text(ui, rect, "No screenshots yet", "Press S and drag a rectangle over the frame");
        return;
    };
    // a slim strip with the screenshot's name (ready to type right after a capture); the image sits below it
    let strip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 28.0));
    {
        let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(strip.shrink2(Vec2::new(6.0, 2.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        name_field(&mut sui, st, idx, 130.0);
    }
    let rect = Rect::from_min_max(egui::pos2(rect.min.x, rect.min.y + 28.0), rect.max);
    let (iw, ih) = (st.shots[idx].meta.crop.w, st.shots[idx].meta.crop.h);
    let r = fit_rect(rect.shrink(6.0), iw as f32, ih as f32);
    let nearest = st.nearest_for(ui.ctx(), r.width(), iw);
    let Some(tex) = st.pristine_tex(ui.ctx(), idx, nearest) else { return };
    paint_shot(ui, st, idx, &tex, r, rect);
    let resp = ui.interact(r, ui.make_persistent_id("last-shot"), Sense::click());
    if resp.on_hover_text("Click to open and edit").clicked() {
        st.select_shot(idx);
        st.focus_mode = FocusMode::ScreenshotOnly;
        st.auto_return.cancel();
    }
}

/// The single-screenshot view with the annotation editor.
pub fn show(ui: &mut egui::Ui, rect: Rect, st: &mut AppState) {
    if st.shots.is_empty() {
        super::focus::centered_text(ui, rect, "No screenshots yet", "Press S while a video is open, then drag a rectangle over the frame");
        return;
    }
    let idx = st.selected.filter(|&i| i < st.shots.len()).unwrap_or(st.shots.len() - 1);
    st.select_shot(idx);

    header(ui, rect, st, idx);
    let body = Rect::from_min_max(egui::pos2(rect.min.x, rect.min.y + 32.0), rect.max);
    let (iw, ih) = (st.shots[idx].meta.crop.w, st.shots[idx].meta.crop.h);
    let pane = body.shrink(6.0);
    // zoom toward the cursor with the wheel / pinch (display only; annotations map back through `r`)
    let mut view = st.shot_view;
    if ui.rect_contains_pointer(pane) {
        let (scroll, pinch, ptr) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta(), i.pointer.hover_pos()));
        let factor = crate::view::scroll_to_factor(scroll) * pinch;
        if (factor - 1.0).abs() > 1e-6 {
            if let Some(ptr) = ptr {
                view.zoom_at(ptr, factor, pane, iw as f32, ih as f32);
            }
        }
    }
    view.clamp(pane, iw as f32, ih as f32);
    st.shot_view = view;
    let r = view.image_rect(pane, iw as f32, ih as f32);
    let nearest = st.nearest_for(ui.ctx(), r.width(), iw);
    let Some(tex) = st.pristine_tex(ui.ctx(), idx, nearest) else { return };
    let ts = tex.resolution_vec2();
    paint_shot(ui, st, idx, &tex, r, pane);
    let scale = r.width() / ts.x;
    canvas(ui, r, pane, scale, st, idx);
    super::canvas::selection_overlay(ui, Geo { r, pane, scale }, st, EditTarget::Shot(idx));
    if view.is_zoomed() {
        ui.painter_at(pane).text(pane.right_top() + Vec2::new(-8.0, 8.0), egui::Align2::RIGHT_TOP, format!("{:.1}x", scale), egui::FontId::monospace(12.0), Color32::from_white_alpha(190));
    }
}

fn header(ui: &mut egui::Ui, rect: Rect, st: &mut AppState, idx: usize) {
    let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 30.0));
    let mut hui = ui.new_child(egui::UiBuilder::new().max_rect(header).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut hui;
    ui.add_space(6.0);
    if ui.add_enabled(idx > 0, egui::Button::new("<")).on_hover_text("Previous screenshot").clicked() {
        st.select_shot(idx - 1);
        st.auto_return.cancel();
    }
    ui.label(format!("{} / {}", idx + 1, st.shots.len()));
    if ui.add_enabled(idx + 1 < st.shots.len(), egui::Button::new(">")).on_hover_text("Next screenshot").clicked() {
        st.select_shot(idx + 1);
        st.auto_return.cancel();
    }
    name_field(ui, st, idx, 260.0);
    ui.separator();
    if ui.add_enabled(st.can_undo(idx), egui::Button::new("Undo")).on_hover_text(st.tip("Undo", crate::hotkeys::Action::Undo)).clicked() {
        st.undo(idx);
    }
    if ui.add_enabled(st.can_redo(idx), egui::Button::new("Redo")).on_hover_text(st.tip("Redo", crate::hotkeys::Action::Redo)).clicked() {
        st.redo(idx);
    }
    ui.separator();
    let dir = st.export_dir();
    let export_tip = st.tip("Flatten annotations and stamp onto the image", crate::hotkeys::Action::ExportShot);
    for (label, jpeg) in [("Export PNG", false), ("Export JPG (lossy)", true)] {
        if ui.button(label).on_hover_text(&export_tip).clicked() {
            if let Some(d) = &dir {
                match st.export_shot(idx, jpeg, d) {
                    Ok(p) => st.toast(format!("Exported {}", p.display())),
                    Err(e) => st.toast(format!("Export failed: {e}")),
                }
            }
        }
    }
    if ui.button("Delete").on_hover_text("Move this screenshot and its exports to the Recycle Bin / Trash").clicked() {
        let id = st.shots[idx].meta.id.clone();
        st.request_delete(vec![id]);
    }
    if let Some(rem) = st.auto_return.remaining(st.now) {
        ui.separator();
        ui.weak(format!("Back to tiles in {:.0}s - click the image to stay", rem.ceil()));
    }
}

fn canvas(ui: &mut egui::Ui, r: Rect, pane: Rect, scale: f32, st: &mut AppState, idx: usize) {
    let resp = ui.interact(r.intersect(pane), ui.make_persistent_id("shot-image"), Sense::click_and_drag());
    // pan: middle drag, or Space + drag (Space alone still toggles play/pause); never starts a tool
    let space = ui.input(|i| i.key_down(egui::Key::Space));
    let panning = resp.dragged_by(egui::PointerButton::Middle) || (resp.dragged_by(egui::PointerButton::Primary) && space);
    if panning {
        let (iw, ih) = (st.shots[idx].meta.crop.w as f32, st.shots[idx].meta.crop.h as f32);
        let d = ui.input(|i| i.pointer.delta());
        let mut v = st.shot_view;
        v.pan_by(d, pane, iw, ih);
        st.shot_view = v;
        if space && st.space_pending.is_some() {
            st.space_pending = Some(true);
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        return;
    }
    super::canvas::interact(ui, &resp, Geo { r, pane, scale }, st, EditTarget::Shot(idx));
}
