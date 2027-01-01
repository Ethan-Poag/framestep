//! The always-visible Save button (vector disk / checkmark icons, no font glyphs) and the confirmation toast.

use crate::app::AppState;
use crate::hotkeys::Action;
use egui::{epaint::PathStroke, pos2, vec2, Color32, Rect, Stroke, Vec2};

pub const SAVE_GREEN: Color32 = Color32::from_rgb(46, 160, 67);
pub const SAVE_RED: Color32 = Color32::from_rgb(200, 45, 45);

/// A checkmark drawn as a polyline inside `r`.
pub fn paint_check(p: &egui::Painter, r: Rect, color: Color32, width: f32) {
    let c = r.center();
    let s = r.width().min(r.height());
    let pts = vec![c + vec2(-0.40, 0.02) * s, c + vec2(-0.12, 0.30) * s, c + vec2(0.42, -0.30) * s];
    p.add(egui::Shape::line(pts, PathStroke::new(width, color)));
}

/// The button. Same size whether it shows the disk or the checkmark, so nothing around it moves.
/// Returns true if it was clicked.
pub fn button(ui: &mut egui::Ui, st: &AppState) -> bool {
    let now = st.now;
    let flash = st.save.flash_active(now);
    let failed = st.save.error_active(now);
    let tip = st.tip("Save everything now (the project, annotations and settings are also saved automatically)", Action::Save);
    let galley_w = ui.painter().layout_no_wrap("Save".into(), egui::FontId::proportional(14.0), Color32::WHITE).size().x;
    let size = vec2(14.0 + 6.0 + galley_w + 16.0, ui.spacing().interact_size.y.max(22.0));
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let resp = resp.on_hover_text(tip);
    let vis = ui.style().interact(&resp);
    let (bg, fg) = if flash {
        (SAVE_GREEN, Color32::WHITE)
    } else if failed {
        (SAVE_RED, Color32::WHITE)
    } else {
        (vis.bg_fill, vis.fg_stroke.color)
    };
    let p = ui.painter();
    let border = if resp.has_focus() { ui.visuals().selection.stroke } else if vis.bg_stroke.width > 0.0 { vis.bg_stroke } else { Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color) };
    p.rect(rect, vis.corner_radius, bg, border, egui::StrokeKind::Inside);
    let icon = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - 7.0), Vec2::splat(14.0));
    if flash {
        paint_check(p, icon, fg, 2.4);
    } else if failed {
        // an exclamation mark: bar + dot
        let c = icon.center();
        p.rect_filled(Rect::from_center_size(c - vec2(0.0, 2.5), vec2(2.4, 8.0)), 1.0, fg);
        p.circle_filled(c + vec2(0.0, 5.0), 1.5, fg);
    } else {
        // the disk's cut-outs take the button's colour
        let hole = if bg.a() == 255 { bg } else { ui.visuals().panel_fill };
        paint_disk_on(p, icon, fg, hole);
    }
    p.text(pos2(icon.right() + 6.0, rect.center().y), egui::Align2::LEFT_CENTER, "Save", egui::FontId::proportional(14.0), fg);
    resp.clicked()
}

/// A floppy disk drawn with shapes (body with a cut corner, shutter at the top, label at the bottom); `hole` is the colour behind it.
pub fn paint_disk_on(p: &egui::Painter, r: Rect, color: Color32, hole: Color32) {
    let s = r.width().min(r.height());
    let u = s / 14.0;
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let cut = 3.5 * u;
    p.add(egui::Shape::convex_polygon(vec![pos2(l, t), pos2(rt - cut, t), pos2(rt, t + cut), pos2(rt, b), pos2(l, b)], color, Stroke::NONE));
    p.rect_filled(Rect::from_min_max(pos2(l + 3.0 * u, t), pos2(rt - 4.5 * u, t + 4.0 * u)), 0.0, hole);
    p.rect_filled(Rect::from_min_max(pos2(l + 8.0 * u, t + 0.8 * u), pos2(l + 9.4 * u, t + 3.2 * u)), 0.0, color);
    p.rect_filled(Rect::from_min_max(pos2(l + 2.5 * u, b - 6.0 * u), pos2(rt - 2.5 * u, b)), 0.0, hole);
    p.rect_filled(Rect::from_min_max(pos2(l + 4.0 * u, b - 4.4 * u), pos2(rt - 4.0 * u, b - 3.8 * u)), 0.0, color);
    p.rect_filled(Rect::from_min_max(pos2(l + 4.0 * u, b - 2.6 * u), pos2(rt - 4.0 * u, b - 2.0 * u)), 0.0, color);
}

/// The quiet status text ("All changes saved" / "Saving…") to the left of the button.
pub fn status_label(ui: &mut egui::Ui, st: &AppState) {
    let text = st.save_status_text();
    let color = if text == "Not saved" { SAVE_RED } else { ui.visuals().weak_text_color() };
    ui.label(egui::RichText::new(text).small().color(color));
}

/// The green "Saved ✓ 14:32:07" toast (or the red error naming the files), drawn over the content like the normal toast
/// but above it. The checkmark is a drawn shape, so it renders with any font.
pub fn draw_save_toast(ui: &egui::Ui, rect: Rect, st: &AppState, from_bottom: f32) {
    let now = st.now;
    let font = egui::FontId::proportional(15.0);
    let p = ui.painter();
    if st.save.error_active(now) {
        let wrap = (rect.width() - 60.0).clamp(200.0, 760.0);
        let g = p.layout(st.save.error_text(), font, Color32::WHITE, wrap);
        let r = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - from_bottom), g.size() + Vec2::splat(20.0));
        p.rect_filled(r, 8.0, SAVE_RED);
        p.galley(r.min + Vec2::splat(10.0), g, Color32::WHITE);
    } else if st.save.toast_active(now) {
        let clock = st.save.ok.as_ref().map(|(_, c)| c.clone()).unwrap_or_default();
        let a = p.layout_no_wrap("Saved".into(), font.clone(), Color32::WHITE);
        let b = p.layout_no_wrap(clock, font, Color32::WHITE);
        let check = 16.0;
        let w = a.size().x + 8.0 + check + 8.0 + b.size().x;
        let h = a.size().y.max(check);
        let r = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - from_bottom), vec2(w, h) + Vec2::splat(20.0));
        p.rect_filled(r, 8.0, SAVE_GREEN);
        let mut x = r.left() + 10.0;
        let cy = r.center().y;
        let ah = a.size().y;
        p.galley(pos2(x, cy - ah / 2.0), a.clone(), Color32::WHITE);
        x += a.size().x + 8.0;
        paint_check(p, Rect::from_min_size(pos2(x, cy - check / 2.0), Vec2::splat(check)), Color32::WHITE, 2.6);
        x += check + 8.0;
        p.galley(pos2(x, cy - b.size().y / 2.0), b, Color32::WHITE);
    }
}
