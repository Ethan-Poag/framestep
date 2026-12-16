// Hide the console window on Windows release builds.
#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

use framestep::app::FrameStepApp;

fn main() -> eframe::Result {
    // Usage: framestep [--frame N] [video-file | folder]
    let mut arg = None;
    let mut start_frame = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        if a == "--frame" {
            start_frame = args.next().and_then(|v| v.to_string_lossy().parse().ok());
        } else {
            arg = Some(std::path::PathBuf::from(a));
        }
    }
    framestep::media::init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([760.0, 480.0])
            .with_title("FrameStep"),
        ..Default::default()
    };
    eframe::run_native(
        "FrameStep",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
            Ok(Box::new(FrameStepApp::new(&cc.egui_ctx, arg, start_frame)))
        }),
    )
}
