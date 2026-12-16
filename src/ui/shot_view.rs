use crate::annotations::{dist, Annotation, Kind, Pt};
use crate::app::{AppState, FocusMode};
use crate::editor::{DragOp, Tool};
use crate::shots::fit_rect;
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};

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

/// Right half of "video + last screenshot".
pub fn last_shot_pane(ui: &mut egui::Ui, rect: Rect, st: &mut AppState) {
    ui.painter().rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(1.0, Color32::from_gray(40)), egui::StrokeKind::Inside);
    let Some(idx) = st.selected.filter(|&i| i < st.shots.len()).or(st.shots.len().checked_sub(1)) else {
        super::focus::centered_text(ui, rect, "No screenshots yet", "Press S and drag a rectangle over the frame");
        return;
    };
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
    selection_overlay(ui, r, pane, scale, st, idx);
    if view.is_zoomed() {
        ui.painter_at(pane).text(pane.right_top() + Vec2::new(-8.0, 8.0), egui::Align2::RIGHT_TOP, format!("{:.1}x", scale), egui::FontId::monospace(12.0), Color32::from_white_alpha(190));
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
    ui.label(egui::RichText::new(&st.shots[idx].meta.id).strong());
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
    if ui.button("Delete").on_hover_text("Delete this screenshot and its project files").clicked() {
        st.confirm_delete = Some(idx);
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
    let to_img = |p: Pos2| -> Pt { [(p.x - r.min.x) / scale, (p.y - r.min.y) / scale] };
    let to_screen = |q: Pt| -> Pos2 { Pos2::new(r.min.x + q[0] * scale, r.min.y + q[1] * scale) };
    let tool = st.editor.tool;
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(match tool {
            Tool::Select => egui::CursorIcon::Default,
            Tool::Text => egui::CursorIcon::Text,
            _ => egui::CursorIcon::Crosshair,
        });
    }
    let pressed = ui.input(|i| i.pointer.primary_pressed()) && resp.hovered() && !space;
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let tol = 6.0 / scale;
    if pressed {
        st.auto_return.cancel();
        if let Some(pp) = pointer {
            let p = to_img(pp);
            match tool {
                Tool::Select => {
                    st.editor.drag = None;
                    st.editor.drag_snapshotted = false;
                    if let Some(i) = st.selected_ann_index(idx) {
                        let short = st.short_of(idx);
                        for (hi, h) in st.shots[idx].meta.annotations[i].handles(short).iter().enumerate() {
                            if dist([pp.x, pp.y], [to_screen(*h).x, to_screen(*h).y]) < 9.0 {
                                st.editor.drag = Some(DragOp::Handle(hi));
                                break;
                            }
                        }
                    }
                    if st.editor.drag.is_none() {
                        if st.select_at(idx, p, tol).is_some() {
                            st.editor.drag = Some(DragOp::Move);
                        }
                    }
                }
                Tool::Text => {
                    let size = crate::annotations::text_frac(st.editor.text_size);
                    let id = st.add_annotation(idx, Kind::Text { pos: p, text: "Text".into(), size, bg: None });
                    let _ = id;
                    st.editor.focus_text = true;
                    st.editor.tool = Tool::Select;
                }
                _ => {
                    // start drawing: the draft lives in the list so the composite shows it live
                    let kind = match tool {
                        Tool::Rect => Kind::Rect { a: p, b: p },
                        Tool::Ellipse => Kind::Ellipse { a: p, b: p },
                        Tool::Arrow => Kind::Arrow { from: p, to: p },
                        Tool::Line => Kind::Line { from: p, to: p },
                        _ => Kind::Freehand { points: vec![p] },
                    };
                    let id = st.add_annotation(idx, kind);
                    st.editor.draft = Some(id);
                }
            }
        }
    }
    if resp.dragged() {
        if let Some(pp) = pointer {
            let p = to_img(pp);
            if let Some(did) = st.editor.draft {
                if let Some(i) = st.shots[idx].meta.annotations.iter().position(|a| a.id == did) {
                    match &mut st.shots[idx].meta.annotations[i].kind {
                        Kind::Rect { b, .. } | Kind::Ellipse { b, .. } => *b = p,
                        Kind::Arrow { to, .. } | Kind::Line { to, .. } => *to = p,
                        Kind::Freehand { points } => {
                            if points.last().map(|l| dist(*l, p) > 1.5).unwrap_or(true) {
                                points.push(p);
                            }
                        }
                        _ => {}
                    }
                    st.touch(idx);
                }
            } else if let (Some(op), Some(i)) = (st.editor.drag, st.selected_ann_index(idx)) {
                let d = resp.drag_delta();
                if d != Vec2::ZERO {
                    if !st.editor.drag_snapshotted {
                        st.edit_snapshot(idx);
                        st.editor.drag_snapshotted = true;
                    }
                    let short = st.short_of(idx);
                    let a = &mut st.shots[idx].meta.annotations[i];
                    match op {
                        DragOp::Move => a.translate([d.x / scale, d.y / scale]),
                        DragOp::Handle(h) => a.move_handle(h, p, short),
                    }
                    st.touch(idx);
                }
            }
        }
    }
    if resp.drag_stopped() {
        if let Some(did) = st.editor.draft.take() {
            // discard accidental clicks (tiny shapes) and their undo step
            let short = st.short_of(idx);
            let tiny = st.shots[idx].meta.annotations.iter().find(|a| a.id == did).map(|a| {
                let b = a.bounds(short);
                !matches!(a.kind, Kind::Freehand { .. }) && (b[2] - b[0]).abs() < 3.0 && (b[3] - b[1]).abs() < 3.0
            });
            if tiny == Some(true) {
                st.shots[idx].meta.annotations.retain(|a| a.id != did);
                st.undo_discard(idx);
                st.editor.selected = None;
            }
        }
        st.editor.drag = None;
        st.editor.drag_snapshotted = false;
        st.flush_dirty();
    }
    if resp.clicked() && tool == Tool::Select {
        // plain click on empty space already deselected on press
    }
}

fn selection_overlay(ui: &mut egui::Ui, r: Rect, pane: Rect, scale: f32, st: &AppState, idx: usize) {
    let Some(i) = st.selected_ann_index(idx) else { return };
    let a: &Annotation = &st.shots[idx].meta.annotations[i];
    let short = st.short_of(idx);
    let b = a.bounds(short);
    let pad = a.width * short * 0.5 * scale + 3.0;
    let br = Rect::from_min_max(
        Pos2::new(r.min.x + b[0] * scale - pad, r.min.y + b[1] * scale - pad),
        Pos2::new(r.min.x + b[2] * scale + pad, r.min.y + b[3] * scale + pad),
    );
    let p = ui.painter_at(pane.expand(6.0).intersect(r.expand(12.0)));
    let stroke = Stroke::new(1.0, Color32::from_rgb(80, 170, 255));
    // dashed outline
    for (s, e) in [(br.left_top(), br.right_top()), (br.right_top(), br.right_bottom()), (br.right_bottom(), br.left_bottom()), (br.left_bottom(), br.left_top())] {
        p.extend(Shape_dashed(s, e, stroke));
    }
    for h in a.handles(short) {
        let c = Pos2::new(r.min.x + h[0] * scale, r.min.y + h[1] * scale);
        let hr = Rect::from_center_size(c, Vec2::splat(9.0));
        p.rect_filled(hr, 1.0, Color32::WHITE);
        p.rect_stroke(hr, 1.0, Stroke::new(1.5, Color32::from_rgb(80, 170, 255)), egui::StrokeKind::Middle);
    }
}

#[allow(non_snake_case)]
fn Shape_dashed(a: Pos2, b: Pos2, stroke: Stroke) -> Vec<egui::Shape> {
    egui::Shape::dashed_line(&[a, b], stroke, 5.0, 4.0)
}
