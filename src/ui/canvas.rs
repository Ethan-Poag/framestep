//! Annotation canvas shared by the screenshot editor and paused video frames: select / move / resize, draw shapes,
//! place text, in-place text editing, and the selection overlay. Works on an `EditTarget`.

use crate::annotations::{dist, Kind, Pt};
use crate::app::AppState;
use crate::editor::{CtxHit, DragOp, EditTarget, Tool};
use egui::{Color32, Key, Modifiers, Pos2, Rect, Response, Stroke, Vec2};

/// Where the image is on screen: `r` is the whole image (points), `pane` the visible clip, `scale` points per image pixel.
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub r: Rect,
    pub pane: Rect,
    pub scale: f32,
}

impl Geo {
    pub fn to_img(&self, p: Pos2) -> Pt {
        [(p.x - self.r.min.x) / self.scale, (p.y - self.r.min.y) / self.scale]
    }
    pub fn to_screen(&self, q: Pt) -> Pos2 {
        Pos2::new(self.r.min.x + q[0] * self.scale, self.r.min.y + q[1] * self.scale)
    }
}

/// Input handling for the annotation tools. `resp` is the response of the widget covering the image. Panning is the
/// caller's business (it returns before calling this). Returns true if a double-click was consumed (text edit).
pub fn interact(ui: &mut egui::Ui, resp: &Response, g: Geo, st: &mut AppState, t: EditTarget) -> bool {
    let inline_here = st.editor.inline_edit.is_some() && st.editor.inline_target == Some(t);
    if inline_here {
        // Esc / Ctrl+Enter / a click outside commit the in-place edit
        let (esc, ctrl_enter) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::Escape), i.consume_key(Modifiers::COMMAND, Key::Enter)));
        let press = ui.input(|i| if i.pointer.primary_pressed() { i.pointer.interact_pos() } else { None });
        let outside = match (press, st.editor.inline_rect) {
            (Some(p), Some(r)) => !r.contains(p),
            _ => false,
        };
        if esc || ctrl_enter || outside {
            st.commit_inline_edit();
        }
    }
    let mut used_double = false;
    if st.editor.inline_edit.is_none() {
        used_double = handle_pointer(ui, resp, g, st, t);
    }
    if st.editor.inline_edit.is_none() {
        // right-click: the menu belongs to the annotation under the pointer, whatever tool is active and without
        // having to select it first (it is highlighted so it is clear which one the menu acts on)
        if resp.secondary_clicked() {
            let hit = g.r.intersect(g.pane);
            if let Some(pp) = ui.input(|i| i.pointer.latest_pos()).filter(|p| hit.contains(*p)) {
                let p = g.to_img(pp);
                let id = st.hit_annotation(t, p, 6.0 / g.scale);
                if id.is_some() {
                    st.editor.selected = id;
                }
                st.editor.ctx_hit = Some(CtxHit { target: t, id, at: p });
            } else {
                st.editor.ctx_hit = Some(CtxHit { target: t, id: None, at: [g.r.width() / g.scale / 2.0, g.r.height() / g.scale / 2.0] });
            }
        }
        resp.context_menu(|ui| context_menu(ui, st, t));
    }
    if st.editor.inline_edit.is_some() && st.editor.inline_target == Some(t) {
        inline_editor(ui, g, st, t);
    }
    used_double
}

fn key_hint(st: &AppState, a: crate::hotkeys::Action) -> String {
    st.settings.hotkeys.binding(a).map(|b| format!("   ({})", b.pretty())).unwrap_or_default()
}

/// Right-click menu of the canvas: Delete / Duplicate / Copy for the annotation that was clicked, Paste, and on a
/// video frame "Copy annotations from previous flag".
fn context_menu(ui: &mut egui::Ui, st: &mut AppState, t: EditTarget) {
    let Some(c) = st.editor.ctx_hit.filter(|c| c.target == t) else {
        ui.close();
        return;
    };
    let id = c.id.filter(|id| st.anns_of(t).iter().any(|a| a.id == *id));
    if let Some(id) = id {
        let label = st.anns_of(t).iter().find(|a| a.id == id).map(|a| a.label()).unwrap_or_default();
        ui.label(egui::RichText::new(label).weak());
        if ui.button("Delete").clicked() {
            st.delete_annotation(t, id);
            ui.close();
        }
        if ui.button("Duplicate").clicked() {
            st.duplicate_annotation(t, id);
            ui.close();
        }
        if ui.button("Copy").clicked() {
            st.copy_annotation(t, id);
            ui.close();
        }
        ui.separator();
    }
    let can_paste = !st.annotation_clipboard.is_empty();
    if ui.add_enabled(can_paste, egui::Button::new("Paste here")).on_disabled_hover_text("Copy an annotation first").clicked() {
        st.paste_annotations(t, Some(c.at));
        ui.close();
    }
    if matches!(t, EditTarget::VideoFrame(_)) {
        let src = st.can_copy_prev_annotations();
        let label = match src {
            Some(f) => format!("Copy annotations from previous flag (frame {f}){}", key_hint(st, crate::hotkeys::Action::CopyAnnotationsFromPrev)),
            None => "Copy annotations from previous flag".to_string(),
        };
        if ui.add_enabled(src.is_some(), egui::Button::new(label)).on_disabled_hover_text("No earlier frame has annotations").clicked() {
            if let Err(e) = st.copy_prev_annotations() {
                st.toast(e);
            }
            ui.close();
        }
    }
}

/// Select-tool press: grab a handle of the selected object, else the topmost object under the pointer (it becomes
/// selected and draggable). Returns whether something was grabbed.
fn grab(st: &mut AppState, g: Geo, t: EditTarget, pp: Pos2, p: Pt, tol: f32) -> bool {
    st.editor.drag = None;
    st.editor.drag_snapshotted = false;
    st.editor.click_edit = None;
    if let Some(i) = st.selected_ann_index(t) {
        let short = st.short_of(t);
        for (hi, h) in st.anns_of(t)[i].handles(short).iter().enumerate() {
            let hs = g.to_screen(*h);
            if dist([pp.x, pp.y], [hs.x, hs.y]) < 9.0 {
                st.editor.drag = Some(DragOp::Handle(hi));
                return true;
            }
        }
    }
    if st.select_at(t, p, tol).is_some() {
        st.editor.drag = Some(DragOp::Move);
        return true;
    }
    false
}

fn handle_pointer(ui: &mut egui::Ui, resp: &Response, g: Geo, st: &mut AppState, t: EditTarget) -> bool {
    let space = ui.input(|i| i.key_down(Key::Space));
    let tool = st.editor.tool;
    let hit = g.r.intersect(g.pane);
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(match tool {
            Tool::Select => egui::CursorIcon::Default,
            Tool::Text => egui::CursorIcon::Text,
            _ => egui::CursorIcon::Crosshair,
        });
    }
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let pressed = ui.input(|i| i.pointer.primary_pressed()) && resp.hovered() && !space && pointer.map(|p| hit.contains(p)).unwrap_or(false);
    let tol = 6.0 / g.scale;
    if pressed {
        st.auto_return.cancel();
        if let Some(pp) = pointer {
            let p = g.to_img(pp);
            match tool {
                Tool::Select => {
                    grab(st, g, t, pp, p, tol);
                }
                Tool::Text => match t {
                    // video frame: Text stays the tool, so the next click places the next text; a click on an existing
                    // text edits that text instead of stacking a new one on it
                    EditTarget::VideoFrame(_) => {
                        // pressing on an existing annotation picks it up exactly like the Select tool (move, resize
                        // by a handle); a plain click on a text edits it; only empty canvas starts a new text
                        if !grab(st, g, t, pp, p, tol) {
                            st.begin_inline_new(t, p);
                        } else if let Some(i) = st.selected_ann_index(t) {
                            if matches!(st.anns_of(t)[i].kind, Kind::Text { .. }) {
                                st.editor.click_edit = Some(st.anns_of(t)[i].id);
                            }
                        }
                    }
                    // screenshot: place one text, then back to Select (unchanged)
                    EditTarget::Shot(_) => {
                        st.begin_inline_new(t, p);
                        st.editor.tool = Tool::Select;
                    }
                },
                _ => {
                    // start drawing: the draft lives in the list so the composite shows it live
                    let kind = match tool {
                        Tool::Rect => Kind::Rect { a: p, b: p },
                        Tool::Ellipse => Kind::Ellipse { a: p, b: p },
                        Tool::Arrow => Kind::Arrow { from: p, to: p },
                        Tool::Line => Kind::Line { from: p, to: p },
                        _ => Kind::Freehand { points: vec![p] },
                    };
                    // the draft exists before the first `touch`, so it never counts towards a frame's auto flag
                    let id = st.add_draft(t, kind);
                    st.editor.draft = Some(id);
                }
            }
        }
    }
    if st.editor.inline_edit.is_some() {
        return false; // a text was just placed: the press belongs to it
    }
    if resp.dragged() {
        if let Some(pp) = pointer {
            let p = g.to_img(pp);
            if let Some(did) = st.editor.draft {
                if let Some(i) = st.anns_of(t).iter().position(|a| a.id == did) {
                    match &mut st.anns_mut(t)[i].kind {
                        Kind::Rect { b, .. } | Kind::Ellipse { b, .. } => *b = p,
                        Kind::Arrow { to, .. } | Kind::Line { to, .. } => *to = p,
                        Kind::Freehand { points } => {
                            if points.last().map(|l| dist(*l, p) > 1.5).unwrap_or(true) {
                                points.push(p);
                            }
                        }
                        _ => {}
                    }
                    st.touch(t);
                }
            } else if let (Some(op), Some(i)) = (st.editor.drag, st.selected_ann_index(t)) {
                let d = resp.drag_delta();
                if d != Vec2::ZERO {
                    st.editor.click_edit = None; // it was a drag, not a click
                    if !st.editor.drag_snapshotted {
                        st.edit_snapshot(t);
                        st.editor.drag_snapshotted = true;
                    }
                    let short = st.short_of(t);
                    let a = &mut st.anns_mut(t)[i];
                    match op {
                        DragOp::Move => a.translate([d.x / g.scale, d.y / g.scale]),
                        DragOp::Handle(h) => a.move_handle(h, p, short),
                    }
                    st.touch(t);
                }
            }
        }
    }
    // a plain click (press + release without moving) ends the gesture too: egui reports it as a click, not a drag
    if resp.drag_stopped() || resp.clicked() {
        if let (true, Some(id)) = (resp.clicked(), st.editor.click_edit.take()) {
            st.begin_inline_edit(t, id);
        }
        st.editor.click_edit = None;
        if let Some(did) = st.editor.draft.take() {
            // discard accidental clicks (tiny shapes) and their undo step
            let short = st.short_of(t);
            let tiny = st.anns_of(t).iter().find(|a| a.id == did).map(|a| {
                let b = a.bounds(short);
                !matches!(a.kind, Kind::Freehand { .. }) && (b[2] - b[0]).abs() < 3.0 && (b[3] - b[1]).abs() < 3.0
            });
            if tiny == Some(true) {
                st.anns_mut(t).retain(|a| a.id != did);
                st.undo_discard(t);
                st.editor.selected = None;
            } else {
                st.touch(t); // the finished shape now counts (auto flag of a video frame)
            }
        }
        st.editor.drag = None;
        st.editor.drag_snapshotted = false;
        st.flush_dirty();
    }
    // double-click on a text (also the stamp): edit it in place
    if resp.double_clicked() && tool == Tool::Select {
        if let Some(pp) = pointer.filter(|p| hit.contains(*p)) {
            let p = g.to_img(pp);
            if let Some(i) = st.select_at(t, p, tol) {
                let a = &st.anns_of(t)[i];
                if matches!(a.kind, Kind::Text { .. }) {
                    let id = a.id;
                    st.editor.drag = None;
                    st.editor.drag_snapshotted = false;
                    return st.begin_inline_edit(t, id);
                }
            }
        }
    }
    false
}

/// The text being edited, drawn as a real `TextEdit` right on the canvas at the annotation's screen position, with the
/// annotation's colour, size (`size * short * scale`) and optional background box, and a subtle dashed border.
fn inline_editor(ui: &mut egui::Ui, g: Geo, st: &mut AppState, t: EditTarget) {
    let Some(id) = st.editor.inline_edit else { return };
    let Some(a) = st.anns_of(t).iter().find(|a| a.id == id).cloned() else {
        st.commit_inline_edit();
        return;
    };
    let Kind::Text { pos, text, size, bg } = &a.kind else {
        st.commit_inline_edit();
        return;
    };
    let short = st.short_of(t);
    let px = (size * short * g.scale).max(6.0);
    let color = Color32::from_rgba_unmultiplied(a.color[0], a.color[1], a.color[2], a.color[3]);
    // same metrics as the rasteriser (it draws with the monospace font): what you type is what gets drawn
    let font = egui::FontId::monospace(px);
    let [bx, by, bw, bh] = crate::render::text_bounds(*pos, text, size * short, bg.is_some());
    let boxr = Rect::from_min_size(g.to_screen([bx, by]), Vec2::new(bw * g.scale, bh * g.scale));
    let pad = if bg.is_some() { size * short * crate::render::TEXT_PAD * g.scale } else { 0.0 };
    if let Some(c) = bg {
        ui.painter_at(g.pane).rect_filled(boxr, 0.0, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
    }
    let galley = ui.painter().layout_no_wrap(text.clone(), font.clone(), color);
    let w = (galley.size().x + px * 2.0).max(px * 4.0);
    let rows = text.split('\n').count().max(1);
    let edit_rect = Rect::from_min_size(boxr.min + Vec2::splat(pad), Vec2::new(w, galley.size().y.max(px * 1.2)));
    let mut buf = text.clone();
    let edit_id = ui.make_persistent_id("framestep-inline-text-edit");
    let te = egui::TextEdit::multiline(&mut buf)
        .id(edit_id)
        .font(font)
        .text_color(color)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(w)
        .desired_rows(rows)
        .lock_focus(true);
    let r = ui.put(edit_rect, te);
    if st.editor.inline_edit_focus {
        // a TextEdit loses focus on the press that created it: wait until the mouse button is up
        if ui.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) {
            r.request_focus();
            st.editor.inline_edit_focus = false;
        } else {
            ui.ctx().request_repaint();
        }
    }
    let outline = boxr.union(r.rect).expand(3.0);
    st.editor.inline_rect = Some(outline);
    let stroke = Stroke::new(1.0, Color32::from_rgb(80, 170, 255));
    let p = ui.painter();
    let c = [outline.left_top(), outline.right_top(), outline.right_bottom(), outline.left_bottom(), outline.left_top()];
    for w in c.windows(2) {
        p.extend(egui::Shape::dashed_line(&[w[0], w[1]], stroke, 4.0, 3.0));
    }
    if r.changed() {
        st.set_inline_text(&buf);
    }
    if r.lost_focus() {
        st.commit_inline_edit();
    }
}

/// Dashed outline and handles of the selected object.
pub fn selection_overlay(ui: &mut egui::Ui, g: Geo, st: &AppState, t: EditTarget) {
    if st.editor.inline_edit.is_some() {
        return; // the in-place editor draws its own border
    }
    let Some(i) = st.selected_ann_index(t) else { return };
    let a = &st.anns_of(t)[i];
    let short = st.short_of(t);
    let b = a.bounds(short);
    let (r, scale) = (g.r, g.scale);
    let pad = a.width * short * 0.5 * scale + 3.0;
    let br = Rect::from_min_max(Pos2::new(r.min.x + b[0] * scale - pad, r.min.y + b[1] * scale - pad), Pos2::new(r.min.x + b[2] * scale + pad, r.min.y + b[3] * scale + pad));
    let p = ui.painter_at(g.pane.expand(6.0).intersect(r.expand(12.0)));
    let stroke = Stroke::new(1.0, Color32::from_rgb(80, 170, 255));
    for (s, e) in [(br.left_top(), br.right_top()), (br.right_top(), br.right_bottom()), (br.right_bottom(), br.left_bottom()), (br.left_bottom(), br.left_top())] {
        p.extend(egui::Shape::dashed_line(&[s, e], stroke, 5.0, 4.0));
    }
    for h in a.handles(short) {
        let c = Pos2::new(r.min.x + h[0] * scale, r.min.y + h[1] * scale);
        let hr = Rect::from_center_size(c, Vec2::splat(9.0));
        p.rect_filled(hr, 1.0, Color32::WHITE);
        p.rect_stroke(hr, 1.0, Stroke::new(1.5, Color32::from_rgb(80, 170, 255)), egui::StrokeKind::Middle);
    }
}
