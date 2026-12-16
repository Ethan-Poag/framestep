// Hide the console window on Windows release builds.
#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

use framestep::app::FrameStepApp;

fn main() -> eframe::Result {
    use framestep::cli::{self, Cli};
    let (arg, start_frame) = match cli::parse(std::env::args_os().skip(1)) {
        Ok(Cli::Run { path, frame }) => (path, frame),
        Ok(Cli::Help) => {
            cli::print(cli::USAGE, false);
            std::process::exit(0);
        }
        Ok(Cli::Version) => {
            cli::print(&format!("{}\n", cli::version_line()), false);
            std::process::exit(0);
        }
        Err(e) => {
            cli::print(&format!("framestep: {e}\n\n{}", cli::USAGE), true);
            std::process::exit(2);
        }
    };
    framestep::media::init();
    // FRAMESTEP_WINDOW_SIZE=WxH overrides the start size (used for 1920x1080 test screenshots)
    let win = std::env::var("FRAMESTEP_WINDOW_SIZE").ok().and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
    }).unwrap_or([1360.0, 820.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(win)
            .with_min_inner_size([760.0, 480.0])
            .with_title("FrameStep")
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "FrameStep",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
            {
                let mut app = FrameStepApp::new(&cc.egui_ctx, arg, start_frame);
                app.enable_startup_update_check();
                Ok(Box::new(app))
            }
        }),
    )
}

/// Window / taskbar icon (the 256 px PNG is embedded in the binary).
fn window_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/icons/framestep-256.png")).expect("embedded icon").to_rgba8();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}
