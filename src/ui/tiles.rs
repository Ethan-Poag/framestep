use crate::app::{AppState, FocusMode};
use crate::tile_select::TileClick;
use egui::{Color32, Rect, Sense, Vec2};

const SEL_FILL: Color32 = Color32::from_rgba_premultiplied(30, 70, 140, 110);
const SEL_STROKE: Color32 = Color32::from_rgb(90, 170, 255);
const BAR_H: f32 = 32.0;

pub fn show(ui: &mut egui::Ui, rect: Rect, st: &mut AppState) {
    if st.shots.is_empty() {
        super::focus::centered_text(ui, rect, "No screenshots yet", "Press S while a video is open, then drag a rectangle over the frame");
        return;
    }
    // selection bar: "3 selected", batch export, delete, clear. It sits at the BOTTOM so that selecting never moves the
    // tiles (a right-click that creates the selection must not shift the tile under the pointer and close its menu).
    let mut rect = rect;
    if !st.tile_sel.is_empty() {
        let bar = Rect::from_min_size(egui::pos2(rect.min.x, rect.max.y - BAR_H), Vec2::new(rect.width(), BAR_H));
        rect.max.y -= BAR_H;
        selection_bar(ui, bar, st);
    }
    let tile_w = 240.0f32;
    let gap = 10.0;
    let cols = (((rect.width() - gap) / (tile_w + gap)).floor() as usize).max(1);
    let tile_w = ((rect.width() - gap) / cols as f32 - gap).min(360.0);
    let tile_h = tile_w * 0.68;
    let mut open: Option<usize> = None;
    let mut ui_rect = rect;
    ui_rect.min.y += 2.0;
    let order = st.tile_order();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui_rect));
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut child, |ui| {
        ui.add_space(gap);
        let n = st.shots.len();
        for row_start in (0..n).step_by(cols) {
            ui.horizontal(|ui| {
                ui.add_space(gap);
                ui.spacing_mut().item_spacing.x = gap;
                for i in row_start..(row_start + cols).min(n) {
                    let id = st.shots[i].meta.id.clone();
                    // explicit, global ids: the tile's response (and the context menu keyed by it) must not change when the selection
                    // bar appears and shifts the automatic widget ids
                    let (r, _) = ui.allocate_exact_size(Vec2::new(tile_w, tile_h + 20.0), Sense::hover());
                    let resp = ui.interact(r, egui::Id::NULL.with(("fs-tile", &id)), Sense::click());
                    let img_rect = Rect::from_min_size(r.min, Vec2::new(tile_w, tile_h));
                    let in_sel = st.tile_sel.contains(&id);
                    let current = st.selected == Some(i) && st.tile_sel.is_empty();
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
                    // multi-selection: blue wash + thick blue frame + check badge (hover and "current" stay amber)
                    if in_sel {
                        ui.painter().rect_filled(img_rect, 3.0, SEL_FILL);
                        ui.painter().rect_stroke(img_rect, 3.0, egui::Stroke::new(3.0, SEL_STROKE), egui::StrokeKind::Outside);
                        let badge = Rect::from_min_size(img_rect.min + Vec2::new(6.0, 6.0), Vec2::splat(18.0));
                        ui.painter().rect_filled(badge, 9.0, SEL_STROKE);
                        let c = badge.center();
                        ui.painter().add(egui::Shape::line(vec![c + Vec2::new(-4.5, 0.5), c + Vec2::new(-1.5, 3.5), c + Vec2::new(4.5, -3.5)], egui::Stroke::new(2.0, Color32::from_rgb(10, 20, 40))));
                    } else {
                        let stroke = if resp.hovered() || current { egui::Stroke::new(2.0, Color32::from_rgb(255, 200, 60)) } else { egui::Stroke::new(1.0, Color32::from_gray(60)) };
                        ui.painter().rect_stroke(img_rect, 3.0, stroke, egui::StrokeKind::Outside);
                    }
                    // name label (file name without .png); double-click renames
                    let label_rect = Rect::from_min_size(egui::pos2(r.left(), r.bottom() - 19.0), Vec2::new(tile_w, 19.0));
                    let name = st.display_name(i);
                    let renaming = matches!(&st.rename, Some(rn) if rn.shot_id == id);
                    if !renaming {
                        ui.painter().with_clip_rect(label_rect).text(egui::pos2(r.left(), r.bottom() - 2.0), egui::Align2::LEFT_BOTTOM, &name, egui::FontId::proportional(11.0), if in_sel { Color32::WHITE } else { Color32::from_gray(170) });
                    }
                    let label = ui.interact(label_rect, egui::Id::NULL.with(("fs-tile-label", &id)), Sense::click());
                    let label = label.on_hover_text("Double-click to rename");
                    let mut clicked = resp.clone().on_hover_text("Click to open - Ctrl+click selects - Shift+click selects a range - right-click for more").clicked();
                    if label.double_clicked() {
                        st.begin_rename(i);
                    } else if label.clicked() {
                        // a single click on the name never opens the screenshot (it may be the start of a double-click)
                        let m = ui.input(|i| i.modifiers);
                        if m.command || m.shift {
                            clicked = true;
                        }
                    }
                    if clicked {
                        let m = ui.input(|i| i.modifiers);
                        if st.tile_sel.click(&order, &id, m.command, m.shift) == TileClick::Open {
                            open = Some(i);
                        }
                    }
                    if resp.secondary_clicked() || label.secondary_clicked() {
                        st.tile_sel.right_click(&id);
                    }
                    resp.context_menu(|ui| tile_menu(ui, st, i));
                    label.context_menu(|ui| tile_menu(ui, st, i));
                    if renaming && st.focus_mode == FocusMode::TileGrid && !st.rename.as_ref().map(|r| r.from_capture).unwrap_or(false) {
                        super::shot_dialogs::rename_editor(ui.ctx(), st, egui::pos2(r.left(), r.bottom() - 4.0), tile_w);
                    }
                }
            });
            ui.add_space(gap * 0.5);
        }
    });
    if let Some(i) = open {
        st.select_shot(i);
        st.set_focus_mode(FocusMode::ScreenshotOnly);
    }
}

fn selection_bar(ui: &mut egui::Ui, bar: Rect, st: &mut AppState) {
    ui.painter().rect_filled(bar, 0.0, Color32::from_rgb(24, 40, 66));
    let mut b = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(Vec2::new(8.0, 3.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut b;
    let n = st.tile_sel.len();
    ui.label(egui::RichText::new(format!("{n} selected")).strong().color(Color32::WHITE));
    ui.separator();
    let can_export = st.export_dir().is_some();
    for (label, jpeg) in [("Export selected (PNG)", false), ("Export selected (JPG)", true)] {
        if ui.add_enabled(can_export, egui::Button::new(label)).on_hover_text("Uses the current export settings; files are written beside each screenshot").clicked() {
            st.export_selected(jpeg);
        }
    }
    if ui.button("Delete selected").on_hover_text("Delete key").clicked() {
        let ids = st.tile_sel.ordered(&st.tile_order());
        st.request_delete(ids);
    }
    if ui.button("Clear selection").on_hover_text("Esc").clicked() {
        st.tile_sel.clear();
    }
}

fn tile_menu(ui: &mut egui::Ui, st: &mut AppState, i: usize) {
    let n = st.tile_sel.len();
    if n <= 1 {
        let renamable = st.can_rename();
        if ui.add_enabled(renamable, egui::Button::new("Rename")).on_disabled_hover_text("Renaming needs a project folder").clicked() {
            st.begin_rename(i);
            ui.close();
        }
        if ui.button("Delete").clicked() {
            let id = st.shots[i].meta.id.clone();
            st.request_delete(vec![id]);
            ui.close();
        }
    } else {
        let can_export = st.export_dir().is_some();
        if ui.add_enabled(can_export, egui::Button::new(format!("Export selected ({n}) as PNG"))).clicked() {
            st.export_selected(false);
            ui.close();
        }
        if ui.add_enabled(can_export, egui::Button::new(format!("Export selected ({n}) as JPG"))).clicked() {
            st.export_selected(true);
            ui.close();
        }
        ui.separator();
        if ui.button(format!("Delete {n} selected")).clicked() {
            let ids = st.tile_sel.ordered(&st.tile_order());
            st.request_delete(ids);
            ui.close();
        }
    }
}
