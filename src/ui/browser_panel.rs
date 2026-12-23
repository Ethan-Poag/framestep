use crate::app::AppState;
use crate::browser::{human_size, ThumbState};
use super::tile_layout::tile_geom;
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
        if ui.button("Reload").on_hover_text("Refresh the folder list and the screenshots of the open project").clicked() {
            st.browser.refresh();
            st.rescan_shots();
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

    // (video path, is a project tile)
    let mut open: Option<(std::path::PathBuf, bool)> = None;
    let mut enter: Option<std::path::PathBuf> = None;
    let current = st.player.as_ref().map(|p| p.path.clone());
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for d in &st.browser.subdirs {
            let name = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let w = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            let g = elided(ui.painter(), format!("[folder]  {name}"), 13.0, ui.visuals().text_color(), rect.width() - 12.0);
            ui.painter().galley(egui::pos2(rect.left() + 6.0, rect.center().y - g.size().y / 2.0), g, Color32::WHITE);
            if resp.on_hover_text(format!("{name}\n{}", d.display())).clicked() {
                enter = Some(d.clone());
            }
        }
        if st.browser.videos.is_empty() && st.browser.error.is_none() {
            ui.add_space(8.0);
            ui.weak("No video files in this folder.");
        }
        for v in &st.browser.videos {
            let selected = current.as_ref() == Some(&v.path);
            let geom = tile_geom(ui.available_width());
            let (rect, resp) = ui.allocate_exact_size(geom.size, Sense::click());
            let painter = ui.painter();
            if selected {
                painter.rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
            } else if resp.hovered() {
                painter.rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            let th_rect = geom.thumb.translate(rect.min.to_vec2());
            painter.rect_filled(th_rect, 2.0, Color32::from_gray(25));
            let project_tag = v.is_project;
            match &v.thumb {
                ThumbState::Ready { texture, .. } => {
                    let ts = texture.resolution_vec2();
                    let scale = (th_rect.width() / ts.x).min(th_rect.height() / ts.y);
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
            if project_tag {
                // subtle marker: this tile is a FrameStep project folder (flags, annotations, screenshots)
                let g = painter.layout_no_wrap("[project]".into(), egui::FontId::proportional(10.0), Color32::from_gray(225));
                let b = egui::Rect::from_min_size(th_rect.left_top() + Vec2::new(3.0, 3.0), g.size() + Vec2::new(6.0, 2.0));
                painter.rect_filled(b, 3.0, Color32::from_black_alpha(150));
                painter.galley(b.min + Vec2::new(3.0, 1.0), g, Color32::WHITE);
            }
            let (l2, l3) = match &v.thumb {
                ThumbState::Ready { info, .. } => (info.clone(), human_size(v.size)),
                ThumbState::Failed(e) => (human_size(v.size), e.clone()),
                ThumbState::Pending => (human_size(v.size), String::new()),
            };
            let lines = [(v.name.clone(), 13.0, ui.visuals().text_color()), (l2, 11.0, ui.visuals().weak_text_color()), (l3, 11.0, ui.visuals().weak_text_color())];
            for (i, (text, size, color)) in lines.into_iter().enumerate() {
                if text.is_empty() {
                    continue;
                }
                let r = geom.rows[i].translate(rect.min.to_vec2());
                let g = elided(painter, text, size, color, r.width());
                painter.galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::WHITE);
            }
            let tip = match &v.project_dir {
                Some(d) => format!("{}\nProject folder: {}", v.name, d.display()),
                None => format!("{}\n{}", v.name, v.path.display()),
            };
            if resp.on_hover_text(tip).clicked() {
                open = Some((v.path.clone(), v.is_project));
            }
        }
    });
    if let Some(d) = enter {
        st.browser.navigate(d);
    }
    if let Some((p, is_project)) = open {
        if is_project {
            st.open_video(p); // an existing project opens directly: no prompt, nothing is moved
        } else {
            st.request_open_video(p);
        }
    }
    let _ = RichText::new("");
}

/// One line of text, cut off with "…" at `max_w` pixels.
fn elided(painter: &egui::Painter, text: String, size: f32, color: Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text, egui::FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(8.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    painter.layout_job(job)
}
