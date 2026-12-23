//! Milestone 2: capture pipeline (headless, driven through the same AppState functions the GUI
//! calls), plus pixel-exactness of crops against ffmpeg ground truth.

use framestep::app::{FocusMode, FrameStepApp};
use framestep::shots::{crop_frame, crop_from_screen_rect, fit_rect, CropRect};
use framestep::state_shots::CaptureState;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn testvideo(name: &str) -> PathBuf {
    let p = root().join("testdata").join(name);
    if !p.exists() {
        assert!(std::process::Command::new("bash").arg(root().join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    p
}

/// Copy a test video into a fresh temp folder so `.framestep` lands there.
fn temp_copy(name: &str, tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("framestep-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join(name);
    std::fs::copy(testvideo(name), &dst).unwrap();
    dst
}

fn open_app(video: &Path, frame: usize) -> FrameStepApp {
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, Some(video.to_path_buf()), Some(frame));
    wait_frame(&mut app, frame);
    app.st.settings.after_capture = framestep::settings::AfterCapture::OpenScreenshot; // these tests exercise the screenshot view
    app
}

fn wait_frame(app: &mut FrameStepApp, frame: usize) {
    let t0 = Instant::now();
    loop {
        let p = app.st.player.as_mut().unwrap();
        p.tick();
        if p.ready() && p.shown.as_ref().map(|f| f.index) == Some(frame) {
            return;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "timeout waiting for frame {frame}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn crop_pixels_equal_region_of_decoded_native_frame() {
    // Ground truth: ffmpeg CLI decode of the whole clip (cached by the frame_accuracy test).
    let v = testvideo("cfr30_gop12_bframes.mp4");
    let mut dec = framestep::media::decoder::FrameDecoder::open(&v).unwrap();
    let (w, h) = (dec.info.width, dec.info.height);
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"]).arg(&v)
        .args(["-map", "0:v:0", "-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
        .output().unwrap();
    let sz = (w * h * 4) as usize;
    for (n, c) in [(5usize, CropRect { x: 10, y: 20, w: 100, h: 50 }), (47, CropRect { x: 0, y: 0, w: w, h: h }), (100, CropRect { x: 333, y: 201, w: 7, h: 9 })] {
        let f = dec.frame(n).unwrap();
        let img = crop_frame(&f, c);
        let gt = &out.stdout[n * sz..(n + 1) * sz];
        for y in 0..c.h {
            for x in 0..c.w {
                let i = (((c.y + y) * w + c.x + x) * 4) as usize;
                let got = img.get_pixel(x, y).0;
                for k in 0..3 {
                    assert!((got[k] as i32 - gt[i + k] as i32).abs() <= 1, "frame {n} pixel ({x},{y}) differs");
                }
            }
        }
    }
}

#[test]
fn screen_rect_to_native_crop_for_several_window_sizes() {
    // The same on-screen *relative* selection must give the same native crop at any window size.
    let (fw, fh) = (480u32, 270u32);
    let sel_rel = (0.25f32, 0.40f32, 0.75f32, 0.90f32); // fractions of the displayed video
    let mut crops = vec![];
    for (aw, ah, ox, oy) in [(836.0, 600.0, 306.0, 80.0), (300.0, 900.0, 5.0, 5.0), (2400.0, 700.0, 0.0, 0.0)] {
        let avail = egui::Rect::from_min_size(egui::pos2(ox, oy), egui::vec2(aw, ah));
        let v = fit_rect(avail, fw as f32, fh as f32);
        let sel = egui::Rect::from_min_max(
            egui::pos2(v.min.x + v.width() * sel_rel.0, v.min.y + v.height() * sel_rel.1),
            egui::pos2(v.min.x + v.width() * sel_rel.2, v.min.y + v.height() * sel_rel.3),
        );
        crops.push(crop_from_screen_rect(v, fw, fh, sel).unwrap());
    }
    for c in &crops {
        // 0.25*480 = 120, 0.4*270 = 108, width 240, height 135 (+-1 px for float rounding)
        assert!((c.x as i32 - 120).abs() <= 1 && (c.y as i32 - 108).abs() <= 1, "{c:?}");
        assert!((c.w as i32 - 240).abs() <= 2 && (c.h as i32 - 135).abs() <= 2, "{c:?}");
    }
}

#[test]
fn capture_saves_stamped_native_crop_and_reloads() {
    let video = temp_copy("cfr30_gop12_bframes.mp4", "cap30");
    let mut app = open_app(&video, 100); // frame 100 @30fps = 3.333 s -> "3s frame10"
    app.st.settings.export.mode = framestep::settings::ExportMode::Native; // these tests check native-size exports
    app.st.begin_capture();
    assert_eq!(app.st.capture, CaptureState::Armed);
    assert!(!app.st.player.as_ref().unwrap().is_playing());

    let crop = CropRect { x: 40, y: 30, w: 200, h: 120 };
    let idx = app.st.capture_crop(crop, 1000.0).unwrap();
    assert_eq!(app.st.capture, CaptureState::Idle);
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    let meta = app.st.shots[idx].meta.clone();
    assert_eq!(meta.id, "cfr30_gop12_bframes_3s_frame10");
    assert_eq!((meta.frame, meta.second, meta.frame_in_second), (100, 3, 10));
    assert_eq!(meta.crop, crop);
    // stamp is an annotation object with the spec'd text
    let stamp = &meta.annotations[0];
    assert_eq!(stamp.role, framestep::annotations::Role::Stamp);
    match &stamp.kind {
        framestep::annotations::Kind::Text { text, .. } => assert_eq!(text, "cfr30_gop12_bframes  3s  frame10"),
        other => panic!("stamp must be a text object, got {other:?}"),
    }
    // files on disk: pristine crop at native resolution, no stamp burned into it
    let proj = app.st.project.clone().unwrap();
    assert!(proj.shot_json(&meta.id).exists());
    let pristine = proj.load_shot_image(&meta.id).unwrap();
    assert_eq!(pristine.dimensions(), (200, 120));
    let frame = app.st.player.as_ref().unwrap().shown.clone().unwrap();
    assert_eq!(pristine, crop_frame(&frame, crop), "saved crop must equal the decoded frame region");

    // second capture of the same frame gets a unique id
    let idx2 = app.st.capture_crop(CropRect { x: 0, y: 0, w: 50, h: 50 }, 1001.0).unwrap();
    assert_eq!(app.st.shots[idx2].meta.id, "cfr30_gop12_bframes_3s_frame10_2");

    // flattened export has the stamp burned in (pixels differ from pristine inside the stamp box)
    let flat = app.st.flattened(idx).unwrap();
    assert_eq!(flat.dimensions(), pristine.dimensions());
    // (default stamp is size 3 = 3 % of the shorter side since v0.2.0, so fewer pixels than the old size 5.5)
    let changed = flat.pixels().zip(pristine.pixels()).filter(|(a, b)| a != b).count();
    assert!(changed > 300, "stamp should change many pixels, changed {changed}");
    // outside the stamp's box (bottom-right corner) nothing changes
    assert_eq!(flat.get_pixel(199, 119), pristine.get_pixel(199, 119));
    let exported = app.st.export_shot(idx, false, &proj.exports_dir()).unwrap();
    assert!(exported.ends_with("cfr30_gop12_bframes_3s_frame10.png"));
    let back = image::open(&exported).unwrap().to_rgba8();
    assert_eq!(back, flat);
    let jpg = app.st.export_shot(idx, true, &proj.exports_dir()).unwrap();
    assert!(image::open(jpg).unwrap().width() == 200);

    // reopen the video in a fresh app: screenshots come back from .framestep
    drop(app);
    let app2 = open_app(&video, 0);
    assert_eq!(app2.st.shots.len(), 2);
    assert_eq!(app2.st.shots[0].meta, meta);
    assert_eq!(app2.st.shots[1].meta.id, "cfr30_gop12_bframes_3s_frame10_2");
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn capture_stamp_for_2997_fps() {
    let video = temp_copy("ntsc2997_opengop.mp4", "cap2997");
    // frame 100 at 29.97: 3.337 s -> second 3; first frame of second 3 is #90 (3.003 s) -> frame10
    let mut app = open_app(&video, 100);
    let idx = app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 64 }, 0.0).unwrap();
    assert_eq!(app.st.shots[idx].meta.id, "ntsc2997_opengop_3s_frame10");
    // frame 30 = 1.001 s = first frame of second 1
    app.st.player.as_mut().unwrap().goto_frame(30);
    wait_frame(&mut app, 30);
    let idx = app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 64 }, 0.0).unwrap();
    assert_eq!(app.st.shots[idx].meta.id, "ntsc2997_opengop_1s_frame0");
    app.st.player.as_mut().unwrap().goto_frame(29);
    wait_frame(&mut app, 29);
    let idx = app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 64 }, 0.0).unwrap();
    assert_eq!(app.st.shots[idx].meta.id, "ntsc2997_opengop_0s_frame29");
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn auto_return_to_tiles_after_20s_unless_interacted() {
    let video = temp_copy("cfr30_gop12_bframes.mp4", "auto");
    let mut app = open_app(&video, 10);
    // capture at t=100 -> screenshot view, timer pending
    app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 64 }, 100.0).unwrap();
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    app.st.update_timers(119.0);
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly, "still within 20 s");
    app.st.update_timers(120.1);
    assert_eq!(app.st.focus_mode, FocusMode::TileGrid, "returns to tiles after 20 s");

    // with interaction (click / edit cancels the timer) it stays
    app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 64 }, 200.0).unwrap();
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    app.st.update_timers(210.0);
    app.st.auto_return.cancel(); // what a click on the image / starting an edit does
    app.st.update_timers(260.0);
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn delete_removes_files() {
    let video = temp_copy("cfr30_gop12_bframes.mp4", "del");
    let mut app = open_app(&video, 10);
    let idx = app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 64 }, 0.0).unwrap();
    let proj = app.st.project.clone().unwrap();
    let id = app.st.shots[idx].meta.id.clone();
    app.st.delete_shot(idx);
    assert!(!proj.shot_png(&id).exists() && !proj.shot_json(&id).exists());
    assert!(app.st.shots.is_empty());
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}
