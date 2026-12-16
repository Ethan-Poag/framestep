use crate::app::{AppState, FocusMode};
use crate::shots::fit_rect;
use egui::{Color32, Rect, Sense, Vec2};

pub const UV: Rect = Rect { min: egui::pos2(0.0, 0.0), max: egui::pos2(1.0, 1.0) };

/// Right half of "video + last screenshot".
pub fn last_shot_pane(ui: &mut egui::Ui, rect: Rect, st: &mut AppState) {
    ui.painter().rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(1.0, Color32::from_gray(40)), egui::StrokeKind::Inside);
    let Some(idx) = st.shots.len().checked_sub(1) else {
        super::focus::centered_text(ui, rect, "No screenshots yet", "Press S and drag a rectangle over the frame");
        return;
    };
    let Some(tex) = st.composite_tex(ui.ctx(), idx) else { return };
    let ts = tex.resolution_vec2();
    let r = fit_rect(rect.shrink(6.0), ts.x, ts.y);
    ui.painter().image(tex.id(), r, UV, Color32::WHITE);
    let resp = ui.interact(r, ui.make_persistent_id("last-shot"), Sense::click());
    if resp.on_hover_text("Click to open and edit").clicked() {
        st.selected = Some(idx);
        st.focus_mode = FocusMode::ScreenshotOnly;
        st.auto_return.cancel();
    }
}

/// The single-screenshot view.
pub fn show(ui: &mut egui::Ui, rect: Rect, st: &mut AppState) {
    if st.shots.is_empty() {
        super::focus::centered_text(ui, rect, "No screenshots yet", "Press S while a video is open, then drag a rectangle over the frame");
        return;
    }
    let idx = st.selected.filter(|&i| i < st.shots.len()).unwrap_or(st.shots.len() - 1);
    st.selected = Some(idx);

    // header strip
    let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 30.0));
    let mut hui = ui.new_child(egui::UiBuilder::new().max_rect(header).layout(egui::Layout::left_to_right(egui::Align::Center)));
    {
        let ui = &mut hui;
        ui.add_space(6.0);
        if ui.add_enabled(idx > 0, egui::Button::new("<")).on_hover_text("Previous screenshot").clicked() {
            st.selected = Some(idx - 1);
            st.auto_return.cancel();
        }
        ui.label(format!("{} / {}", idx + 1, st.shots.len()));
        if ui.add_enabled(idx + 1 < st.shots.len(), egui::Button::new(">")).on_hover_text("Next screenshot").clicked() {
            st.selected = Some(idx + 1);
            st.auto_return.cancel();
        }
        ui.label(egui::RichText::new(&st.shots[idx].meta.id).strong());
        ui.separator();
        let dir = st.project.as_ref().map(|p| p.exports_dir());
        for (label, jpeg) in [("Export PNG", false), ("Export JPG", true)] {
            if ui.button(label).on_hover_text("Flatten annotations and stamp onto the image").clicked() {
                if let Some(d) = &dir {
                    match st.export_shot(idx, jpeg, d) {
                        Ok(p) => st.toast(format!("Exported {}", p.display())),
                        Err(e) => st.toast(format!("Export failed: {e}")),
                    }
                }
            }
        }
        if ui.button("Delete").on_hover_text("Delete this screenshot and its project files").clicked() {
            st.confirm_delete = Some(idx);
        }
        if let Some(rem) = st.auto_return.remaining(st.now) {
            ui.separator();
            ui.weak(format!("Back to tiles in {:.0}s - click the image to stay", rem.ceil()));
        }
    }
    let body = Rect::from_min_max(egui::pos2(rect.min.x, rect.min.y + 32.0), rect.max);
    let Some(tex) = st.composite_tex(ui.ctx(), idx) else { return };
    let ts = tex.resolution_vec2();
    let r = fit_rect(body.shrink(6.0), ts.x, ts.y);
    ui.painter().image(tex.id(), r, UV, Color32::WHITE);
    let resp = ui.interact(r, ui.make_persistent_id("shot-image"), Sense::click_and_drag());
    if resp.clicked() || resp.drag_started() {
        st.auto_return.cancel(); // user is working on it
    }

    if st.confirm_delete == Some(idx) {
        egui::Window::new("Delete screenshot?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ui.ctx(), |ui| {
            ui.label(format!("Delete {} and its files from the .framestep folder?", st.shots[idx].meta.id));
            ui.horizontal(|ui| {
                if ui.button("Delete").clicked() {
                    st.delete_shot(idx);
                    st.confirm_delete = None;
                }
                if ui.button("Cancel").clicked() {
                    st.confirm_delete = None;
                }
            });
        });
    }
}
