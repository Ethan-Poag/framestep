use crate::app::{AppState, FocusMode};
use egui::{Color32, Rect, Sense, Vec2};

pub fn show(ui: &mut egui::Ui, rect: Rect, st: &mut AppState) {
    if st.shots.is_empty() {
        super::focus::centered_text(ui, rect, "No screenshots yet", "Press S while a video is open, then drag a rectangle over the frame");
        return;
    }
    let tile_w = 240.0f32;
    let gap = 10.0;
    let cols = (((rect.width() - gap) / (tile_w + gap)).floor() as usize).max(1);
    let tile_w = ((rect.width() - gap) / cols as f32 - gap).min(360.0);
    let tile_h = tile_w * 0.68;
    let mut open: Option<usize> = None;
    let mut ui_rect = rect;
    ui_rect.min.y += 2.0;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui_rect));
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut child, |ui| {
        ui.add_space(gap);
        let n = st.shots.len();
        for row_start in (0..n).step_by(cols) {
            ui.horizontal(|ui| {
                ui.add_space(gap);
                ui.spacing_mut().item_spacing.x = gap;
                for i in row_start..(row_start + cols).min(n) {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(tile_w, tile_h + 20.0), Sense::click());
                    let img_rect = Rect::from_min_size(r.min, Vec2::new(tile_w, tile_h));
                    let sel = st.selected == Some(i);
                    ui.painter().rect_filled(img_rect, 3.0, Color32::from_gray(28));
                    let (iw, ih) = (st.shots[i].meta.crop.w, st.shots[i].meta.crop.h);
                    let (tw, th) = crate::shots::tile_dims(iw, ih);
                    let shown_w = tw as f32 * (tile_w / tw as f32).min(tile_h / th as f32);
                    let nearest = st.nearest_for(ui.ctx(), shown_w, tw);
                    if let Some(tex) = st.tile_tex(ui.ctx(), i, nearest) {
                        let ts = tex.resolution_vec2();
                        let s = (tile_w / ts.x).min(tile_h / ts.y);
                        ui.painter().image(tex.id(), Rect::from_center_size(img_rect.center(), ts * s), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    let stroke = if resp.hovered() || sel { egui::Stroke::new(2.0, Color32::from_rgb(255, 200, 60)) } else { egui::Stroke::new(1.0, Color32::from_gray(60)) };
                    ui.painter().rect_stroke(img_rect, 3.0, stroke, egui::StrokeKind::Outside);
                    let m = &st.shots[i].meta;
                    ui.painter().text(egui::pos2(r.left(), r.bottom() - 2.0), egui::Align2::LEFT_BOTTOM, &m.id, egui::FontId::proportional(11.0), Color32::from_gray(170));
                    if resp.on_hover_text("Click to open").clicked() {
                        open = Some(i);
                    }
                }
            });
            ui.add_space(gap * 0.5);
        }
    });
    if let Some(i) = open {
        st.select_shot(i);
        st.focus_mode = FocusMode::ScreenshotOnly;
        st.auto_return.cancel();
    }
}
