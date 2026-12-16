use crate::app::AppState;
use crate::browser::{human_size, ThumbState, THUMB_H, THUMB_W};
use egui::{Color32, RichText, Sense, Vec2};

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    // Path entry row
    let mut navigate_to = None;
    ui.horizontal(|ui| {
        if ui.button("Up").on_hover_text("Parent folder").clicked() {
            st.browser.go_up();
        }
        let resp = ui.add(
            egui::TextEdit::singleline(&mut st.browser.path_text)
                .desired_width(ui.available_width() - 80.0)
                .hint_text("Type a folder path and press Enter"),
        );
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            navigate_to = Some(std::path::PathBuf::from(st.browser.path_text.trim()));
        }
        if ui.button("Reload").on_hover_text("Refresh").clicked() {
            st.browser.refresh();
        }
    });
    if ui.button("Open folder…").clicked() {
        st.pick_folder();
    }
    if let Some(p) = navigate_to {
        if p.is_dir() {
            st.browser.navigate(p);
        } else {
            st.browser.error = Some(format!("Not a folder: {}", p.display()));
        }
    }
    if let Some(e) = &st.browser.error {
        ui.colored_label(Color32::LIGHT_RED, e);
    }
    ui.separator();

    let mut open: Option<std::path::PathBuf> = None;
    let mut enter: Option<std::path::PathBuf> = None;
    let current = st.player.as_ref().map(|p| p.path.clone());
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for d in &st.browser.subdirs {
            let name = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if ui.selectable_label(false, format!("[folder]  {name}")).clicked() {
                enter = Some(d.clone());
            }
        }
        if st.browser.videos.is_empty() && st.browser.error.is_none() {
            ui.add_space(8.0);
            ui.weak("No video files in this folder.");
        }
        for v in &st.browser.videos {
            let selected = current.as_ref() == Some(&v.path);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), THUMB_H as f32 * 0.75 + 12.0), Sense::click());
            let painter = ui.painter();
            if selected {
                painter.rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
            } else if resp.hovered() {
                painter.rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            let th_size = Vec2::new(THUMB_W as f32, THUMB_H as f32) * 0.75;
            let th_rect = egui::Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), th_size);
            painter.rect_filled(th_rect, 2.0, Color32::from_gray(25));
            match &v.thumb {
                ThumbState::Ready { texture, .. } => {
                    let ts = texture.resolution_vec2();
                    let scale = (th_size.x / ts.x).min(th_size.y / ts.y);
                    let r = egui::Rect::from_center_size(th_rect.center(), ts * scale);
                    painter.image(texture.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
                ThumbState::Pending => {
                    painter.text(th_rect.center(), egui::Align2::CENTER_CENTER, "…", egui::FontId::proportional(18.0), Color32::GRAY);
                }
                ThumbState::Failed(_) => {
                    painter.text(th_rect.center(), egui::Align2::CENTER_CENTER, "no preview", egui::FontId::proportional(11.0), Color32::LIGHT_RED);
                }
            }
            let tx = th_rect.right() + 8.0;
            let text_w = (rect.right() - tx - 4.0).max(20.0);
            let name_galley = painter.layout(v.name.clone(), egui::FontId::proportional(13.0), ui.visuals().text_color(), text_w);
            painter.galley(egui::pos2(tx, rect.top() + 8.0), name_galley, Color32::WHITE);
            let detail = match &v.thumb {
                ThumbState::Ready { info, .. } => format!("{info}\n{}", human_size(v.size)),
                ThumbState::Failed(e) => format!("{}\n{e}", human_size(v.size)),
                ThumbState::Pending => human_size(v.size),
            };
            let g = painter.layout(detail, egui::FontId::proportional(11.0), ui.visuals().weak_text_color(), text_w);
            painter.galley(egui::pos2(tx, rect.top() + 42.0), g, Color32::WHITE);
            if resp.on_hover_text(v.path.display().to_string()).clicked() {
                open = Some(v.path.clone());
            }
        }
    });
    if let Some(d) = enter {
        st.browser.navigate(d);
    }
    if let Some(p) = open {
        st.open_video(p);
    }
    let _ = RichText::new("");
}
