use crate::app::AppState;
use crate::media::timebase::format_clock;
use egui::Color32;

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Flags").strong());
    let ready = st.player.as_ref().map(|p| p.ready()).unwrap_or(false);
    ui.horizontal(|ui| {
        ui.add_enabled_ui(ready, |ui| {
            if ui.button("+ Add at current frame").on_hover_text(st.tip("Add a flag at the current frame", crate::hotkeys::Action::AddFlag)).clicked() {
                if let Some(id) = st.add_flag_here("") {
                    st.flag_editing = Some(id);
                    st.flag_edit_focus = true;
                }
            }
        });
    });
    ui.horizontal(|ui| {
        ui.add_enabled_ui(ready && !st.flags.items.is_empty(), |ui| {
            if ui.button("|< Previous").on_hover_text(st.tip("Previous flag", crate::hotkeys::Action::PrevFlag)).clicked() {
                st.prev_flag();
            }
            if ui.button("Next >|").on_hover_text(st.tip("Next flag", crate::hotkeys::Action::NextFlag)).clicked() {
                st.next_flag();
            }
        });
    });
    ui.separator();
    if st.flags.items.is_empty() {
        ui.weak("No flags yet. Press F, use the + Flag button, or right-click the timeline to flag an interesting moment.");
        return;
    }
    let cur = st.player.as_ref().map(|p| p.display_frame());
    let items = st.flags.items.clone();
    let mut jump = None;
    let mut delete = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for f in &items {
            let here = cur == Some(f.frame);
            egui::Frame::NONE.fill(if here { Color32::from_rgba_unmultiplied(80, 140, 220, 50) } else { Color32::TRANSPARENT }).inner_margin(3.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut c = Color32::from_rgba_unmultiplied(f.color[0], f.color[1], f.color[2], f.color[3]);
                    if ui.color_edit_button_srgba(&mut c).changed() {
                        st.set_flag_color(f.id, c.to_srgba_unmultiplied());
                    }
                    if ui.small_button("Go").on_hover_text("Jump to this frame").clicked() {
                        jump = Some(f.id);
                    }
                    if ui.small_button("x").on_hover_text("Delete flag").clicked() {
                        delete = Some(f.id);
                    }
                    ui.weak(format!("#{}  {}", f.frame, format_clock(f.time)));
                });
                let mut label = f.label.clone();
                if ui.add(egui::TextEdit::singleline(&mut label).desired_width(f32::INFINITY)).changed() {
                    st.rename_flag(f.id, &label);
                }
            });
        }
    });
    if let Some(id) = jump {
        st.jump_to_flag(id);
    }
    if let Some(id) = delete {
        st.delete_flag(id);
    }
}
