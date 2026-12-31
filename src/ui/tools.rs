use crate::annotations::{stroke_frac, stroke_size, text_frac, text_size_units, Kind, Role, SIZE_MAX, SIZE_MIN};
use crate::app::AppState;
use crate::editor::{EditTarget, Tool};

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        tools_section(ui, st);
        ui.separator();
        export_section(ui, st);
    });
}

fn tools_section(ui: &mut egui::Ui, st: &mut AppState) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Annotation tools").strong());
    let target = st.tool_target();
    match target {
        None => {
            ui.weak("Open a screenshot (Screenshot mode or click a tile) - or pause the video - to annotate it.");
        }
        Some(EditTarget::VideoFrame(f)) => {
            ui.weak(format!("Annotating video frame {f}. Annotations stay with the project; screenshots start blank."));
        }
        Some(EditTarget::Shot(_)) => {}
    }
    ui.add_enabled_ui(target.is_some(), |ui| {
        for t in Tool::ALL {
            let hint = match t {
                Tool::Select => "Click an object to select it, drag to move, drag handles to resize",
                Tool::Text => "Click on the image to place text and type right there (Esc or Ctrl+Enter to finish). On a video frame Text is the starting tool; clicking an existing annotation still selects and moves it.",
                _ => "Drag on the image to draw",
            };
            if ui.add_sized([ui.available_width(), 26.0], egui::Button::new(t.label()).selected(st.editor.tool == t)).on_hover_text(hint).clicked() {
                st.select_tool(t);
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
        if let Some(c) = swatch_row(ui, st.editor.color) {
            st.editor.color = c;
        }
        ui.add(egui::Slider::new(&mut st.editor.width, SIZE_MIN..=SIZE_MAX).text("Stroke")).on_hover_text("Relative to the screenshot size: looks the same on small and large crops");
        ui.add(egui::Slider::new(&mut st.editor.text_size, SIZE_MIN..=SIZE_MAX).text("Text size"));
    });
    st.sync_settings_from_editor();
    let Some(t) = target else { return };
    ui.separator();
    ui.horizontal(|ui| {
        if ui.add_enabled(st.can_undo(t), egui::Button::new("Undo")).on_hover_text(st.tip("Undo", crate::hotkeys::Action::Undo)).clicked() {
            st.undo(t);
        }
        if ui.add_enabled(st.can_redo(t), egui::Button::new("Redo")).on_hover_text(st.tip("Redo", crate::hotkeys::Action::Redo)).clicked() {
            st.redo(t);
        }
    });

    if matches!(t, EditTarget::VideoFrame(_)) {
        let src = st.can_copy_prev_annotations();
        let tip = match src {
            Some(f) => format!("Copy every annotation of the nearest earlier annotated frame (frame {f}) onto this frame, then edit them freely. One Undo removes them all.{}", st.settings.hotkeys.binding(crate::hotkeys::Action::CopyAnnotationsFromPrev).map(|b| format!(" ({})", b.pretty())).unwrap_or_default()),
            None => "No earlier frame has annotations yet.".to_string(),
        };
        if ui.add_enabled(src.is_some(), egui::Button::new("Copy annotations from previous flag")).on_hover_text(tip).clicked() {
            if let Err(e) = st.copy_prev_annotations() {
                st.toast(e);
            }
        }
    }
    selected_section(ui, st, t);
    objects_section(ui, st, t);
}

/// A row of quick colour swatches; the one equal to `current` is outlined. Returns the clicked colour.
fn swatch_row(ui: &mut egui::Ui, current: crate::annotations::Rgba) -> Option<crate::annotations::Rgba> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (name, rgba) in crate::annotations::SWATCHES {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
            let fill = egui::Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
            ui.painter().rect_filled(r, 3.0, fill);
            if rgba == current {
                // two-tone outline: visible on both the dark and the light theme
                ui.painter().rect_stroke(r.expand(2.0), 4.0, egui::Stroke::new(2.0, ui.visuals().strong_text_color()), egui::StrokeKind::Outside);
            } else {
                ui.painter().rect_stroke(r, 3.0, egui::Stroke::new(1.0, egui::Color32::from_gray(110)), egui::StrokeKind::Inside);
            }
            if resp.on_hover_text(name).clicked() {
                picked = Some(rgba);
            }
        }
    });
    picked
}

fn objects_section(ui: &mut egui::Ui, st: &mut AppState, t: EditTarget) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Objects").strong());
    let items: Vec<(u32, String, bool)> = st.anns_of(t).iter().map(|a| (a.id, a.label(), a.visible)).collect();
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

fn selected_section(ui: &mut egui::Ui, st: &mut AppState, t: EditTarget) {
    let Some(i) = st.selected_ann_index(t) else { return };
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Selected object").strong());
    let a = st.anns_of(t)[i].clone();
    let mut visible = a.visible;
    if ui.checkbox(&mut visible, if a.role == Role::Stamp { "Show stamp" } else { "Visible" }).changed() {
        st.set_selected(t, "visible", |a| a.visible = visible);
    }
    let mut c = egui::Color32::from_rgba_unmultiplied(a.color[0], a.color[1], a.color[2], a.color[3]);
    ui.horizontal(|ui| {
        ui.label("Colour");
        if ui.color_edit_button_srgba(&mut c).changed() {
            let rgba = c.to_srgba_unmultiplied();
            st.set_selected(t, "color", |a| a.color = rgba);
        }
    });
    if let Some(rgba) = swatch_row(ui, a.color) {
        st.set_selected(t, "color", |a| a.color = rgba);
    }
    if !matches!(a.kind, Kind::Text { .. }) {
        let mut w = stroke_size(a.width);
        if ui.add(egui::Slider::new(&mut w, SIZE_MIN..=SIZE_MAX).text("Stroke")).changed() {
            st.set_selected(t, "width", |a| a.width = stroke_frac(w));
        }
    }
    if let Kind::Text { text, size, bg, .. } = &a.kind {
        let mut txt = text.clone();
        let r = ui.add(egui::TextEdit::multiline(&mut txt).desired_rows(2).desired_width(f32::INFINITY));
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
            if st.editor.inline_edit == Some(a.id) {
                // being edited in place on the canvas: same annotation, same undo step
                st.set_inline_text(&txt);
            } else {
                st.set_selected(t, "text", |a| {
                    if let Kind::Text { text, .. } = &mut a.kind {
                        *text = txt.clone();
                    }
                });
            }
        }
        let mut s = text_size_units(*size);
        if ui.add(egui::Slider::new(&mut s, SIZE_MIN..=SIZE_MAX).text("Size")).changed() {
            st.set_selected(t, "size", |a| {
                if let Kind::Text { size, .. } = &mut a.kind {
                    *size = text_frac(s);
                }
            });
        }
        let mut has_bg = bg.is_some();
        if ui.checkbox(&mut has_bg, "Background box").changed() {
            st.set_selected(t, "bg", |a| {
                if let Kind::Text { bg, .. } = &mut a.kind {
                    *bg = if has_bg { Some([0, 0, 0, 170]) } else { None };
                }
            });
        }
    }
    if ui.button(if a.role == Role::Stamp { "Hide stamp" } else { "Delete object" }).on_hover_text(st.tip("Delete", crate::hotkeys::Action::DeleteSelected)).clicked() {
        st.delete_selected(t);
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
