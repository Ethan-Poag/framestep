//! v0.3 dialogs for screenshots: the inline rename editor, the delete confirmation and the "could not delete" notice.

use crate::app::AppState;
use crate::state_ops::trash_name;
use egui::{Color32, Key, Pos2};

/// Inline rename editor, shown at `pos` (the screenshot's name label). Enter / OK renames, Esc / Cancel / a click
/// elsewhere closes it without changing anything. A bad name keeps it open with the reason underneath.
pub fn rename_editor(ctx: &egui::Context, st: &mut AppState, pos: Pos2, width: f32) {
    let Some(r) = st.rename.clone() else { return };
    let suffix = st.shot_index(&r.shot_id).map(|i| st.name_suffix(i)).unwrap_or(".png");
    let mut text = r.text.clone();
    let (mut commit, mut cancel) = (false, false);
    let field_id = egui::Id::NULL.with("rename-text");
    let area = egui::Area::new(egui::Id::NULL.with("rename-editor")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(width.max(280.0));
            ui.horizontal(|ui| {
                let mut out = egui::TextEdit::singleline(&mut text).id(field_id).desired_width(ui.available_width() - 120.0).show(ui);
                if r.focus {
                    out.response.request_focus();
                    // select the whole stem so typing replaces it
                    let n = text.chars().count();
                    out.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                    out.state.store(ui.ctx(), field_id);
                }
                if out.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    commit = true;
                }
                ui.label(suffix);
                if ui.button("OK").clicked() {
                    commit = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
            if let Some(e) = &r.error {
                ui.colored_label(Color32::from_rgb(255, 110, 110), e);
            }
        });
    });
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        cancel = true;
    }
    if !r.focus && ctx.input(|i| i.pointer.primary_pressed()) {
        if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
            if !area.response.rect.contains(p) {
                cancel = true;
            }
        }
    }
    if cancel {
        st.rename = None;
        return;
    }
    if let Some(cur) = &mut st.rename {
        if cur.text != text {
            cur.text = text;
            cur.error = None;
        }
        cur.focus = false;
    }
    if commit {
        st.commit_rename();
    }
}

/// The editing row shared by the screenshot header and the capture bar: text field + ".png" suffix + OK / Cancel and the
/// error text. Enter or OK renames, Esc or Cancel closes without changes. Returns nothing; it updates `st.rename`.
pub fn rename_row(ui: &mut egui::Ui, st: &mut AppState, field_width: f32) {
    let Some(r) = st.rename.clone() else { return };
    let suffix = st.shot_index(&r.shot_id).map(|i| st.name_suffix(i)).unwrap_or(".png");
    let mut text = r.text.clone();
    let (mut commit, mut cancel) = (false, false);
    let field_id = egui::Id::NULL.with("rename-inline-text");
    let mut out = egui::TextEdit::singleline(&mut text).id(field_id).desired_width(field_width).hint_text("name").show(ui);
    if r.focus {
        out.response.request_focus();
        let n = text.chars().count();
        out.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
        out.state.store(ui.ctx(), field_id);
    }
    if out.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        commit = true;
    }
    if out.response.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        cancel = true;
    }
    ui.label(suffix);
    if ui.button("OK").on_hover_text("Rename (Enter)").clicked() {
        commit = true;
    }
    if ui.button("Cancel").on_hover_text("Keep the current name (Esc)").clicked() {
        cancel = true;
    }
    if let Some(e) = &r.error {
        ui.colored_label(Color32::from_rgb(255, 110, 110), e);
    }
    if cancel {
        st.rename = None;
        return;
    }
    if let Some(cur) = &mut st.rename {
        if cur.text != text {
            cur.text = text;
            cur.error = None;
        }
        cur.focus = false;
    }
    if commit {
        st.commit_rename();
    }
}

/// Compact rename bar over the top of the window, for a rename that has no header to live in (video only, full screen,
/// tile grid right after a capture). The layout underneath is not touched.
pub fn rename_bar(ctx: &egui::Context, st: &mut AppState) {
    let Some(r) = st.rename.clone() else { return };
    let Some(idx) = st.shot_index(&r.shot_id) else { return };
    let tile_popup = st.focus_mode == crate::app::FocusMode::TileGrid && !r.from_capture;
    if st.shot_header_visible(idx) || tile_popup {
        return;
    }
    egui::Area::new(egui::Id::NULL.with("rename-bar")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_TOP, [0.0, 44.0]).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).fill(Color32::from_rgb(24, 40, 66)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(if r.from_capture { "Screenshot saved - name it:" } else { "Rename screenshot:" }).strong().color(Color32::WHITE));
                rename_row(ui, st, 300.0);
            });
        });
    });
}

/// Delete confirmation and notices; call once per frame.
pub fn show(ctx: &egui::Context, st: &mut AppState) {
    rename_bar(ctx, st);
    if let Some(req) = st.delete_req.clone() {
        let n = req.ids.len();
        let mut act = None;
        let perm = req.permanent_because.is_some();
        let title = if perm { "Cannot use the Recycle Bin" } else if n == 1 { "Delete screenshot?" } else { "Delete screenshots?" };
        egui::Window::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(480.0);
            if let Some(why) = &req.permanent_because {
                ui.colored_label(Color32::from_rgb(255, 170, 90), format!("The {} could not take the file{}: {why}", trash_name(), if n == 1 { "" } else { "s" }));
                ui.label(if n == 1 { "Delete it PERMANENTLY instead? This cannot be undone.".to_string() } else { format!("Delete these {n} screenshots PERMANENTLY instead? This cannot be undone.") });
            } else {
                ui.label(if n == 1 { "Delete this screenshot?".to_string() } else { format!("Delete {n} screenshots?") });
            }
            ui.add_space(4.0);
            for name in req.names.iter().take(8) {
                ui.label(egui::RichText::new(name).strong());
            }
            if n > 8 {
                ui.label(format!("… and {} more", n - 8));
            }
            ui.add_space(4.0);
            if !perm {
                let exports = if req.export_files > 0 { format!(" and {} export file{} made from {}", req.export_files, if req.export_files == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" }) } else { String::new() };
                ui.label(format!("The clean PNG{exports} and the annotations are moved to the {}. The video is not touched.", trash_name()));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = if perm { format!("Delete permanently ({n})") } else { format!("Delete ({n})") };
                if ui.button(label).clicked() {
                    act = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    act = Some(false);
                }
            });
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) && act.is_none() {
            act = Some(false);
        }
        match act {
            Some(true) => st.confirm_delete(),
            Some(false) => st.delete_req = None,
            None => {}
        }
    }
    if let Some((title, body)) = st.notice.clone() {
        let mut close = false;
        egui::Window::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(body);
            if ui.button("OK").clicked() {
                close = true;
            }
        });
        if close {
            st.notice = None;
        }
    }
}
