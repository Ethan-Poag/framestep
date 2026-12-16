use crate::app::{AppState, FocusMode};
use crate::player::Player;
use egui::{Color32, Rect, Vec2};

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    ui.horizontal(|ui| {
        for m in FocusMode::ALL {
            ui.selectable_value(&mut st.focus_mode, m, m.label());
        }
        if let Some(p) = &st.player {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(&p.file_name).weak());
            });
        }
    });
    let avail = ui.available_rect_before_wrap();
    let (rect, _) = ui.allocate_exact_size(avail.size(), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Color32::from_gray(12));

    match st.focus_mode {
        FocusMode::VideoOnly => video_pane(ui, rect, st.player.as_ref()),
        FocusMode::VideoAndShot => {
            let (l, r) = split_h(rect);
            video_pane(ui, l, st.player.as_ref());
            empty_shots(ui, r, "Last screenshot");
        }
        FocusMode::ScreenshotOnly => empty_shots(ui, rect, "Screenshot"),
        FocusMode::TileGrid => empty_shots(ui, rect, "Screenshot tiles"),
    }
}

fn split_h(rect: Rect) -> (Rect, Rect) {
    let mid = rect.center().x;
    (
        Rect::from_min_max(rect.min, egui::pos2(mid - 2.0, rect.max.y)),
        Rect::from_min_max(egui::pos2(mid + 2.0, rect.min.y), rect.max),
    )
}

fn centered_text(ui: &egui::Ui, rect: Rect, big: &str, small: &str) {
    let p = ui.painter();
    p.text(rect.center() - Vec2::new(0.0, 10.0), egui::Align2::CENTER_CENTER, big, egui::FontId::proportional(20.0), Color32::from_gray(150));
    if !small.is_empty() {
        p.text(rect.center() + Vec2::new(0.0, 16.0), egui::Align2::CENTER_CENTER, small, egui::FontId::proportional(12.0), Color32::from_gray(100));
    }
}

fn empty_shots(ui: &egui::Ui, rect: Rect, _title: &str) {
    ui.painter().rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(1.0, Color32::from_gray(40)), egui::StrokeKind::Inside);
    centered_text(ui, rect, "No screenshots yet", "Screenshot capture arrives in milestone 2");
}

fn video_pane(ui: &egui::Ui, rect: Rect, player: Option<&Player>) {
    let Some(p) = player else {
        centered_text(ui, rect, "No video open", "Pick a video in the folder panel on the left");
        return;
    };
    if let Some(e) = &p.error {
        centered_text(ui, rect, "Cannot play this file", e);
        return;
    }
    let Some(tex) = &p.texture else {
        centered_text(ui, rect, if p.ready() { "Decoding…" } else { "Opening and indexing…" }, "");
        return;
    };
    let ts = tex.resolution_vec2();
    let scale = (rect.width() / ts.x).min(rect.height() / ts.y);
    let r = Rect::from_center_size(rect.center(), ts * scale);
    ui.painter().image(tex.id(), r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
}
