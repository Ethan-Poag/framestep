use crate::annotations::{stroke_frac, stroke_size, text_frac, text_size_units, Kind, Role, SIZE_MAX, SIZE_MIN};
use crate::app::{AppState, FocusMode};
use crate::editor::Tool;

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        tools_section(ui, st);
        ui.separator();
        export_section(ui, st);
    });
}

fn editing_idx(st: &AppState) -> Option<usize> {
    if st.focus_mode != FocusMode::ScreenshotOnly {
        return None;
    }
    st.selected.filter(|&i| i < st.shots.len())
}

fn tools_section(ui: &mut egui::Ui, st: &mut AppState) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Annotation tools").strong());
    let idx = editing_idx(st);
    if idx.is_none() {
        ui.weak("Open a screenshot (Screenshot mode or click a tile) to annotate it.");
    }
    ui.add_enabled_ui(idx.is_some(), |ui| {
        for t in Tool::ALL {
            let hint = match t {
                Tool::Select => "Click an object to select it, drag to move, drag handles to resize",
                Tool::Text => "Click on the image to place text",
                _ => "Drag on the image to draw",
            };
            if ui.add_sized([ui.available_width(), 26.0], egui::Button::new(t.label()).selected(st.editor.tool == t)).on_hover_text(hint).clicked() {
                st.editor.tool = t;
                st.auto_return.cancel();
            }
        }
        ui.add_space(6.0);
        ui.label("New objects");
        ui.horizontal(|ui| {
            ui.label("Colour");
            let mut c = egui::Color32::from_rgba_unmultiplied(st.editor.color[0], st.editor.color[1], st.editor.color[2], st.editor.color[3]);
            if ui.color_edit_button_srgba(&mut c).changed() {
                st.editor.color = c.to_srgba_unmultiplied();
            }
        });
        ui.add(egui::Slider::new(&mut st.editor.width, SIZE_MIN..=SIZE_MAX).text("Stroke")).on_hover_text("Relative to the screenshot size: looks the same on small and large crops");
        ui.add(egui::Slider::new(&mut st.editor.text_size, SIZE_MIN..=SIZE_MAX).text("Text size"));
    });
    st.sync_settings_from_editor();
    let Some(idx) = idx else { return };
    ui.separator();
    ui.horizontal(|ui| {
        if ui.add_enabled(st.can_undo(idx), egui::Button::new("Undo")).on_hover_text(st.tip("Undo", crate::hotkeys::Action::Undo)).clicked() {
            st.undo(idx);
        }
        if ui.add_enabled(st.can_redo(idx), egui::Button::new("Redo")).on_hover_text(st.tip("Redo", crate::hotkeys::Action::Redo)).clicked() {
            st.redo(idx);
        }
    });

    selected_section(ui, st, idx);
    objects_section(ui, st, idx);
}

fn objects_section(ui: &mut egui::Ui, st: &mut AppState, idx: usize) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Objects").strong());
    let items: Vec<(u32, String, bool)> = st.shots[idx].meta.annotations.iter().map(|a| (a.id, a.label(), a.visible)).collect();
    for (id, label, visible) in items.iter().rev() {
        let sel = st.editor.selected == Some(*id);
        let text = if *visible { egui::RichText::new(label) } else { egui::RichText::new(format!("{label} (hidden)")).weak() };
        if ui.selectable_label(sel, text).clicked() {
            st.editor.selected = Some(*id);
            st.editor.tool = Tool::Select;
            st.auto_return.cancel();
        }
    }

}

fn selected_section(ui: &mut egui::Ui, st: &mut AppState, idx: usize) {
    let Some(i) = st.selected_ann_index(idx) else { return };
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Selected object").strong());
    let a = st.shots[idx].meta.annotations[i].clone();
    let mut visible = a.visible;
    if ui.checkbox(&mut visible, if a.role == Role::Stamp { "Show stamp" } else { "Visible" }).changed() {
        st.set_selected(idx, "visible", |a| a.visible = visible);
    }
    let mut c = egui::Color32::from_rgba_unmultiplied(a.color[0], a.color[1], a.color[2], a.color[3]);
    ui.horizontal(|ui| {
        ui.label("Colour");
        if ui.color_edit_button_srgba(&mut c).changed() {
            let rgba = c.to_srgba_unmultiplied();
            st.set_selected(idx, "color", |a| a.color = rgba);
        }
    });
    if !matches!(a.kind, Kind::Text { .. }) {
        let mut w = stroke_size(a.width);
        if ui.add(egui::Slider::new(&mut w, SIZE_MIN..=SIZE_MAX).text("Stroke")).changed() {
            st.set_selected(idx, "width", |a| a.width = stroke_frac(w));
        }
    }
    if let Kind::Text { text, size, bg, .. } = &a.kind {
        let mut t = text.clone();
        let r = ui.add(egui::TextEdit::multiline(&mut t).desired_rows(2).desired_width(f32::INFINITY));
        if st.editor.focus_text {
            // A TextEdit gives up focus on a click elsewhere, and the click that created the text
            // completes on mouse release - so wait until the button is up.
            if ui.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) {
                r.request_focus();
                r.scroll_to_me(None);
                st.editor.focus_text = false;
            } else {
                ui.ctx().request_repaint();
            }
        }
        if r.changed() {
            st.set_selected(idx, "text", |a| {
                if let Kind::Text { text, .. } = &mut a.kind {
                    *text = t.clone();
                }
            });
        }
        let mut s = text_size_units(*size);
        if ui.add(egui::Slider::new(&mut s, SIZE_MIN..=SIZE_MAX).text("Size")).changed() {
            st.set_selected(idx, "size", |a| {
                if let Kind::Text { size, .. } = &mut a.kind {
                    *size = text_frac(s);
                }
            });
        }
        let mut has_bg = bg.is_some();
        if ui.checkbox(&mut has_bg, "Background box").changed() {
            st.set_selected(idx, "bg", |a| {
                if let Kind::Text { bg, .. } = &mut a.kind {
                    *bg = if has_bg { Some([0, 0, 0, 170]) } else { None };
                }
            });
        }
    }
    if ui.button(if a.role == Role::Stamp { "Hide stamp" } else { "Delete object" }).on_hover_text(st.tip("Delete", crate::hotkeys::Action::DeleteSelected)).clicked() {
        st.delete_selected(idx);
    }
}

fn export_section(ui: &mut egui::Ui, st: &mut AppState) {
    ui.label(egui::RichText::new("Export").strong());
    ui.weak("Annotations and the stamp are drawn as vectors; the crop's pixels are only replicated, never smoothed (Settings > Export).");
    if let Some(i) = st.selected.filter(|&i| i < st.shots.len()) {
        let plan = st.export_plan(i);
        ui.label(egui::RichText::new(crate::export::describe(&plan)).small().color(if plan.native_fallback { egui::Color32::from_rgb(255, 200, 90) } else { ui.visuals().weak_text_color() }));
    }
    ui.horizontal(|ui| {
        ui.selectable_value(&mut st.settings.export.jpeg, false, "PNG");
        ui.selectable_value(&mut st.settings.export.jpeg, true, "JPG (lossy)");
    });
    let enabled = st.project.is_some() && !st.shots.is_empty();
    let Some(dir) = st.export_dir() else {
        ui.weak("Open a video to export.");
        return;
    };
    ui.add_enabled_ui(enabled, |ui| {
        if let Some(idx) = st.selected.filter(|&i| i < st.shots.len()) {
            if ui.button("Export this screenshot").clicked() {
                let jpeg = st.settings.export.jpeg;
                match st.export_shot(idx, jpeg, &dir) {
                    Ok(p) => st.toast(format!("Exported {}", p.display())),
                    Err(e) => st.toast(format!("Export failed: {e}")),
                }
            }
        }
        if ui.button("Export all (this video)").clicked() {
            let jpeg = st.settings.export.jpeg;
            match st.export_all(false, jpeg, &dir) {
                Ok(n) => st.toast(format!("Exported {n} screenshots to {}", dir.display())),
                Err(e) => st.toast(e),
            }
        }
        if ui.button("Export all (whole folder)").on_hover_text("Every screenshot of every video in this folder").clicked() {
            let jpeg = st.settings.export.jpeg;
            match st.export_all(true, jpeg, &dir) {
                Ok(n) => st.toast(format!("Exported {n} screenshots to {}", dir.display())),
                Err(e) => st.toast(e),
            }
        }
    });
    ui.weak(format!("Folder: {}", dir.display()));
}
