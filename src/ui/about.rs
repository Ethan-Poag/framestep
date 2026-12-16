//! Help > About: version, MIT license, FFmpeg and third-party notices (the texts are embedded in the program).

use crate::app::AppState;
use egui::RichText;

pub const MIT_TEXT: &str = include_str!("../../LICENSE");
pub const FFMPEG_NOTICE: &str = include_str!("../../licenses/THIRD_PARTY_FFMPEG.txt");
pub const CRATES_NOTICE: &str = include_str!("../../licenses/THIRD_PARTY_CRATES.txt");

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AboutTab {
    #[default]
    About,
    License,
    Ffmpeg,
    Libraries,
}

/// Folder with the full license files: `licenses/` next to the program (installed / zip) or in the source tree (source builds).
pub fn licenses_dir() -> Option<std::path::PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("licenses")));
    let source = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("licenses");
    [beside, Some(source)].into_iter().flatten().find(|p| p.join("THIRD_PARTY_LICENSE_TEXTS.txt").exists())
}

fn open_folder(p: &std::path::Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

pub fn show(ctx: &egui::Context, st: &mut AppState) {
    if !st.about_open {
        return;
    }
    let mut open = true;
    egui::Window::new("About FrameStep").id(egui::Id::unique("about-window")).open(&mut open).collapsible(false).default_size([640.0, 480.0]).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (t, l) in [(AboutTab::About, "About"), (AboutTab::License, "FrameStep license"), (AboutTab::Ffmpeg, "FFmpeg"), (AboutTab::Libraries, "Other libraries")] {
                ui.selectable_value(&mut st.about_tab, t, l);
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt(("about-scroll", st.about_tab as u8)).auto_shrink([false, false]).max_height(ui.available_height() - 4.0).show(ui, |ui| match st.about_tab {
            AboutTab::About => {
                ui.label(RichText::new(format!("FrameStep {}", env!("CARGO_PKG_VERSION"))).heading());
                ui.label("Free, open-source (MIT), cross-platform, frame-accurate video player for research and analysis: step frame by frame, flag moments, and capture native-pixel screenshots with annotations and a time/frame stamp. Used for wildlife and animal behaviour research (whales included), sports and motion study, lab experiments, and video QA and review.");
                ui.add_space(8.0);
                ui.label(RichText::new("License").strong());
                ui.label("FrameStep is free software under the MIT License.");
                ui.label("Copyright (c) 2026 Ethan Poag");
                ui.add_space(8.0);
                ui.label(RichText::new("FFmpeg").strong());
                ui.add(egui::Label::new("Video and audio are read with the FFmpeg libraries (the Windows download ships a GPL build of FFmpeg, shared libraries). FFmpeg is licensed under the GNU GPL / LGPL - see the FFmpeg tab for the license, the version and where to get the source code.").wrap());
                ui.add_space(8.0);
                ui.label(RichText::new("Other libraries").strong());
                ui.add(egui::Label::new("FrameStep is built with many open-source Rust libraries (egui, image, tiny-skia, cpal, ...), mostly under MIT or Apache-2.0 licenses. They are listed in the Other libraries tab; the full license texts are in the licenses folder.").wrap());
                ui.add_space(8.0);
                match licenses_dir() {
                    Some(dir) => {
                        ui.label(format!("License files: {}", dir.display()));
                        if ui.button("Open the licenses folder").clicked() {
                            open_folder(&dir);
                        }
                    }
                    None => {
                        ui.label("The full license files are in the \"licenses\" folder next to framestep.exe (and in the source code).");
                    }
                }
                ui.add_space(6.0);
                ui.hyperlink_to("Project page: github.com/Ethan-Poag/framestep", "https://github.com/Ethan-Poag/framestep");
            }
            AboutTab::License => {
                ui.add(egui::Label::new(RichText::new(MIT_TEXT).monospace()).wrap());
            }
            AboutTab::Ffmpeg => {
                ui.add(egui::Label::new(RichText::new(FFMPEG_NOTICE).monospace().size(12.0)).wrap());
            }
            AboutTab::Libraries => {
                ui.weak("Full license texts: the licenses folder (THIRD_PARTY_LICENSE_TEXTS.txt).");
                ui.add(egui::Label::new(RichText::new(CRATES_NOTICE).monospace().size(11.0)).wrap());
            }
        });
    });
    if !open {
        st.about_open = false;
    }
}
