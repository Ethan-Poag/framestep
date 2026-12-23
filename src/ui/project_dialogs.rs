//! Project dialogs (confirm the move into a project folder, copy fallback) and the drag-and-drop overlay.

use crate::app::AppState;
use egui::{Color32, RichText};

pub fn show(ctx: &egui::Context, st: &mut AppState) {
    confirm_move(ctx, st);
    move_failed(ctx, st);
}

fn stem(p: &std::path::Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

fn confirm_move(ctx: &egui::Context, st: &mut AppState) {
    let Some(c) = st.move_confirm.clone() else { return };
    let mut dont_ask = c.dont_ask;
    let (mut go, mut cancel) = (false, false);
    egui::Modal::new(egui::Id::unique("confirm-project-move")).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.heading("Create a project folder?");
        ui.add_space(6.0);
        let name = c.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        ui.label(format!("FrameStep keeps flags, annotations and screenshots of a video together in one folder. To open \"{name}\" it will:"));
        ui.add_space(4.0);
        ui.label(format!("  • create a folder \"{}/\" beside the video, and", stem(&c.path)));
        ui.label("  • move the video into it (a rename on the same disk - the video's bytes are not rewritten or copied).");
        ui.add_space(4.0);
        ui.weak("You can move or copy the whole folder anywhere (e.g. a USB drive) and everything stays together.");
        ui.add_space(8.0);
        ui.checkbox(&mut dont_ask, "Don't ask again");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Move & Open").clicked() {
                go = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if let Some(m) = st.move_confirm.as_mut() {
        m.dont_ask = dont_ask;
    }
    if go {
        st.accept_move_confirm();
    } else if cancel {
        st.cancel_move_confirm();
    }
}

fn move_failed(ctx: &egui::Context, st: &mut AppState) {
    let Some(f) = st.move_failure.clone() else { return };
    let (mut copy_here, mut choose, mut cancel) = (false, false, false);
    egui::Modal::new(egui::Id::unique("project-move-failed")).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.heading("Could not move the video");
        ui.add_space(6.0);
        ui.label(RichText::new(&f.message).color(Color32::from_rgb(255, 150, 130)));
        ui.add_space(4.0);
        ui.label(RichText::new("The original video was NOT modified or deleted.").strong());
        ui.add_space(4.0);
        ui.label("You can instead copy it into a new project folder. The copy is verified with SHA-256 against the original; if it does not match, the copy is removed and nothing changes.");
        ui.add_space(8.0);
        if ui.button("Copy into project folder (SHA-256 verified)").clicked() {
            copy_here = true;
        }
        if ui.button("Choose folder & copy (SHA-256 verified)").on_hover_text("Pick where the new project folder is created (e.g. when this folder is read-only)").clicked() {
            choose = true;
        }
        if ui.button("Cancel").clicked() {
            cancel = true;
        }
    });
    if copy_here {
        let parent = f.path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        st.copy_into_project(f.path, &parent);
    } else if choose {
        st.pick_copy_target();
    } else if cancel {
        st.cancel_move_failure();
    }
}

/// A subtle hint while files are dragged over the window.
pub fn drop_overlay(ctx: &egui::Context) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop-target-overlay")));
    let r = ctx.content_rect();
    p.rect_filled(r, 0.0, Color32::from_black_alpha(110));
    p.rect_stroke(r.shrink(8.0), 8.0, egui::Stroke::new(2.0, Color32::from_rgb(80, 170, 255)), egui::StrokeKind::Inside);
    p.text(r.center(), egui::Align2::CENTER_CENTER, "Drop a video or folder to open it", egui::FontId::proportional(22.0), Color32::from_gray(235));
}
