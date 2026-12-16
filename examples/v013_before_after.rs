//! Generates the v0.1.3 before/after stamp images (docs + artifacts). `cargo run --release --example v013_before_after <out-dir>`
use framestep::app::FrameStepApp;
use framestep::settings::ExportMode;
use framestep::shots::CropRect;

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("out dir"));
    std::fs::create_dir_all(&out).unwrap();
    let work = std::env::temp_dir().join("fs-v013-ba");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let video = work.join("humpback-tail-sailing-maui-noaa.webm");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/cfr24_vp9.webm"), &video).unwrap();
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, Some(video), Some(0));
    while !(app.st.player.as_ref().unwrap().ready() && app.st.player.as_ref().unwrap().shown.is_some()) {
        app.st.player.as_mut().unwrap().tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let idx = app.st.capture_crop(CropRect { x: 150, y: 90, w: 160, h: 90 }, 0.0).unwrap();
    let dir = app.st.export_dir().unwrap();
    app.st.settings.export.mode = ExportMode::Native;
    let native = app.st.export_shot(idx, false, &dir).unwrap();
    std::fs::copy(&native, out.join("v013_stamp_native_1x.png")).unwrap();
    app.st.settings.export.mode = ExportMode::IntegerFit;
    let after = app.st.export_shot(idx, false, &dir).unwrap();
    std::fs::copy(&after, out.join("v013_stamp_after.png")).unwrap();
    println!("{} -> {}", native.display(), after.display());
}
