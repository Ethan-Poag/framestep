use crate::app::AppState;
use crate::state_update::UpdateState;
use crate::update;
use egui::RichText;

pub fn show(ctx: &egui::Context, st: &mut AppState) {
    if !st.update_dialog_open {
        return;
    }
    let state = st.update_state.clone();
    let mut open = true;
    let title = match &state {
        UpdateState::Available(i) => format!("FrameStep v{} is available", i.version),
        UpdateState::UpToDate => "FrameStep is up to date".to_string(),
        UpdateState::Checking => "Checking for updates".to_string(),
        UpdateState::CheckFailed(_) => "Update check".to_string(),
        UpdateState::Downloading | UpdateState::Installing => "Updating FrameStep".to_string(),
        UpdateState::DownloadFailed(_) => "Update failed".to_string(),
        UpdateState::Idle => "Updates".to_string(),
    };
    egui::Window::new(title).id(egui::Id::unique("update-window")).open(&mut open).collapsible(false).resizable(true).default_width(560.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| match &state {
        UpdateState::Available(info) => {
            ui.label(format!("You have version {}. The newest version is {}.", update::current_version(), info.version));
            ui.add_space(4.0);
            ui.label(RichText::new("What's new").strong());
            egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                let notes = if info.notes.trim().is_empty() { "(no release notes)" } else { info.notes.trim() };
                ui.add(egui::Label::new(notes).wrap());
            });
            ui.add_space(8.0);
            if cfg!(windows) {
                ui.weak("FrameStep downloads the installer, checks it, closes, updates itself and starts again. Your screenshots, flags and settings are not touched.");
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Update now").strong()).clicked() {
                        st.start_update_download();
                    }
                    if ui.button("Later").clicked() {
                        st.close_update_dialog();
                    }
                    if ui.button("Skip this version").clicked() {
                        st.skip_update_version();
                    }
                });
            } else {
                let repo = update::detect_repo();
                let mut cmd = update::linux_update_command(repo.as_deref());
                if repo.is_some() {
                    ui.label("To update this source build, run this in a terminal:");
                } else {
                    ui.label("To update a source build, run this in a terminal (replace the folder with your FrameStep source folder):");
                }
                ui.add(egui::TextEdit::multiline(&mut cmd).desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                ui.horizontal(|ui| {
                    if ui.button("Copy command").clicked() {
                        ctx.copy_text(update::linux_update_command(repo.as_deref()));
                        st.toast("Update command copied");
                    }
                    if ui.button("Later").clicked() {
                        st.close_update_dialog();
                    }
                    if ui.button("Skip this version").clicked() {
                        st.skip_update_version();
                    }
                });
            }
            if !info.page_url.is_empty() {
                ui.add_space(4.0);
                ui.hyperlink_to("Release page", &info.page_url);
            }
        }
        UpdateState::UpToDate => {
            ui.label(format!("You have the newest version ({}).", update::current_version()));
            if ui.button("OK").clicked() {
                st.close_update_dialog();
            }
        }
        UpdateState::Checking => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Looking for a newer version...");
            });
        }
        UpdateState::CheckFailed(e) => {
            ui.label("Could not check for updates right now (no internet connection, or GitHub is busy). Try again later.");
            ui.weak(e);
            if ui.button("OK").clicked() {
                st.close_update_dialog();
            }
        }
        UpdateState::Downloading => {
            ui.label("Downloading the update...");
            ui.add(egui::ProgressBar::new(st.update_rt.progress.fraction()).show_percentage().desired_width(360.0));
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        UpdateState::Installing => {
            ui.label("Installing... FrameStep will close and start again by itself.");
        }
        UpdateState::DownloadFailed(e) => {
            ui.colored_label(egui::Color32::from_rgb(255, 150, 120), e);
            ui.weak("Your current version keeps working. You can try again from Help > Check for updates.");
            if ui.button("OK").clicked() {
                st.close_update_dialog();
            }
        }
        UpdateState::Idle => {}
    });
    if !open {
        st.close_update_dialog();
    }
}
