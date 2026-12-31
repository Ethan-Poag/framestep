//! Milestone 5.2: pixel integrity. Screenshots must be the exact native decoded pixels, stored and
//! exported losslessly (PNG), with no scaling anywhere between decode and file.

use framestep::app::FrameStepApp;
use framestep::media::decoder::FrameDecoder;
use framestep::shots::CropRect;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("framestep-m52-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn testvideo(name: &str) -> PathBuf {
    let p = root().join("testdata").join(name);
    if !p.exists() {
        assert!(Command::new("bash").arg(root().join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    p
}

fn open_app(video: &Path, frame: usize) -> FrameStepApp {
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, Some(video.to_path_buf()), Some(frame));
    let t0 = Instant::now();
    loop {
        let p = app.st.player.as_mut().unwrap();
        p.tick();
        if p.ready() && p.shown.as_ref().map(|f| f.index) == Some(frame) {
            return app;
        }
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Raw RGBA bytes of a region of the decoded frame, extracted independently of `crop_frame`.
fn region(rgba: &[u8], fw: u32, c: CropRect) -> Vec<u8> {
    let mut v = vec![];
    for y in c.y..c.y + c.h {
        let start = ((y * fw + c.x) * 4) as usize;
        v.extend_from_slice(&rgba[start..start + (c.w * 4) as usize]);
    }
    v
}

#[test]
fn captured_crop_is_byte_identical_to_the_decoded_frame_region() {
    let dir = tmp("bytes");
    let video = dir.join("clip.mp4");
    std::fs::copy(testvideo("ntsc2997_opengop.mp4"), &video).unwrap();
    let mut app = open_app(&video, 77);
    assert!(app.st.player.as_mut().unwrap().ensure_accurate(std::time::Duration::from_secs(5)));
    let frame = app.st.player.as_ref().unwrap().shown.clone().unwrap();
    let (fw, fh) = (frame.width, frame.height);
    assert_eq!((fw, fh), (480, 270));
    let crops = [
        CropRect { x: 0, y: 0, w: fw, h: fh },          // whole frame
        CropRect { x: 0, y: 0, w: 1, h: 1 },            // single pixel, top-left corner
        CropRect { x: fw - 1, y: fh - 1, w: 1, h: 1 },  // single pixel, bottom-right corner
        CropRect { x: 13, y: 7, w: 7, h: 9 },           // odd size
        CropRect { x: 101, y: 33, w: 211, h: 99 },      // odd width/height, inner
        CropRect { x: fw - 37, y: 0, w: 37, h: fh },    // touches right edge
        CropRect { x: 0, y: fh - 5, w: fw, h: 5 },      // touches bottom edge, full width
    ];
    for c in crops {
        let idx = app.st.capture_crop_v02_style(c, 0.0).unwrap();
        let id = app.st.shots[idx].meta.id.clone();
        let proj = app.st.project.clone().unwrap();
        // PNG on disk: 8-bit RGBA, no palette
        let bytes = std::fs::read(proj.shot_png(&id)).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        assert_eq!(bytes[24], 8, "bit depth");
        assert_eq!(bytes[25], 6, "colour type must be RGBA (not palette/grey): {c:?}");
        let img = proj.load_shot_image(&id).unwrap();
        assert_eq!(img.dimensions(), (c.w, c.h), "no scaling: {c:?}");
        assert_eq!(img.as_raw().as_slice(), region(&frame.rgba, fw, c).as_slice(), "bytes differ for {c:?}");
        assert!(img.pixels().all(|p| p.0[3] == 255), "alpha must be opaque");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn png_export_without_annotations_is_byte_identical_and_same_size() {
    let dir = tmp("export");
    let video = dir.join("clip.mp4");
    std::fs::copy(testvideo("cfr30_gop12_bframes.mp4"), &video).unwrap();
    let mut app = open_app(&video, 61);
    assert!(app.st.player.as_mut().unwrap().ensure_accurate(std::time::Duration::from_secs(5)));
    app.st.settings.export.mode = framestep::settings::ExportMode::Native; // these tests check native-size exports
    let frame = app.st.player.as_ref().unwrap().shown.clone().unwrap();
    let c = CropRect { x: 21, y: 17, w: 143, h: 87 };
    let idx = app.st.capture_crop_v02_style(c, 0.0).unwrap();
    // hide the stamp: nothing is drawn, the export must equal the pristine crop
    let b = app.st.shots[idx].meta.annotations[0].bounds(c.w.min(c.h) as f32);
    app.st.select_at(idx, [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], 3.0).unwrap();
    assert!(app.st.delete_selected(idx));
    let out_dir = app.st.export_dir().unwrap();
    let png = app.st.export_shot(idx, false, &out_dir).unwrap();
    let exported = image::open(&png).unwrap().to_rgba8();
    assert_eq!(exported.dimensions(), (c.w, c.h));
    assert_eq!(exported.as_raw().as_slice(), region(&frame.rgba, frame.width, c).as_slice());
    // with the stamp and an annotation the size is still the crop size (never resized)
    assert!(app.st.undo(idx));
    app.st.add_annotation(idx, framestep::annotations::Kind::Rect { a: [5.0, 5.0], b: [60.0, 40.0] });
    let png = app.st.export_shot(idx, false, &out_dir).unwrap();
    let with = image::open(&png).unwrap().to_rgba8();
    assert_eq!(with.dimensions(), (c.w, c.h));
    // pixels far from the stamp/rectangle are still exact
    let src = region(&frame.rgba, frame.width, c);
    let (x, y) = (c.w - 1, c.h - 1);
    let i = ((y * c.w + x) * 4) as usize;
    assert_eq!(with.get_pixel(x, y).0.as_slice(), &src[i..i + 4]);
    // JPG export also keeps the dimensions (but is lossy by nature)
    let jpg = app.st.export_shot(idx, true, &out_dir).unwrap();
    let j = image::open(jpg).unwrap();
    assert_eq!((j.width(), j.height()), (c.w, c.h));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Make a variant of a test video with extra metadata, using the ffmpeg CLI (skipped if absent).
fn variant(dir: &Path, name: &str, args: &[&str], pre: &[&str]) -> Option<PathBuf> {
    let out = dir.join(name);
    let st = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(pre).arg("-i").arg(testvideo("cfr30_gop12_bframes.mp4")).args(args).arg(&out).status().ok()?;
    st.success().then_some(out)
}

#[test]
fn non_square_pixels_and_rotation_metadata_do_not_change_the_native_grid() {
    let dir = tmp("sar");
    let Some(sar) = variant(&dir, "sar.mp4", &["-vf", "setsar=4/3", "-c:v", "libx264", "-an"], &[]) else {
        eprintln!("SKIPPED: no ffmpeg CLI");
        return;
    };
    let mut cases = vec![("setsar=4/3", sar)];
    if let Some(rot) = variant(&dir, "rot.mp4", &["-c", "copy", "-an"], &["-display_rotation", "90"]) {
        cases.push(("display rotation 90", rot));
    }
    for (what, path) in cases {
        let mut dec = FrameDecoder::open(&path).unwrap();
        let f = dec.frame(40).unwrap();
        // The decoded frame is the stored pixel grid (480x270), regardless of SAR / rotation tags.
        assert_eq!((f.width, f.height), (480, 270), "{what}: decoder must output the stored resolution");
        assert_eq!(f.rgba.len(), 480 * 270 * 4);
        assert_eq!((dec.info.width, dec.info.height), (480, 270));
        // and a crop of it copies pixels 1:1
        let c = CropRect { x: 11, y: 5, w: 33, h: 21 };
        let img = framestep::shots::crop_frame(&f, c);
        assert_eq!(img.as_raw().as_slice(), region(&f.rgba, 480, c).as_slice(), "{what}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zoom_filter_setting_defaults_on_and_persists() {
    let cfg = tmp("zoomcfg");
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_with_settings_dir(&ctx, None, None, cfg.clone());
    assert!(app.st.settings.nearest_when_zoomed, "default ON");
    // magnification decision through AppState (1 ppp): 100 px image at 250 px wide -> nearest
    assert!(app.st.nearest_for(&ctx, 250.0, 100));
    assert!(!app.st.nearest_for(&ctx, 100.0, 100));
    assert!(!app.st.nearest_for(&ctx, 60.0, 100));
    app.st.settings.nearest_when_zoomed = false;
    assert!(!app.st.nearest_for(&ctx, 250.0, 100));
    app.save_all();
    drop(app);
    let app2 = FrameStepApp::new_with_settings_dir(&ctx, None, None, cfg.clone());
    assert!(!app2.st.settings.nearest_when_zoomed);
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn texture_cache_switches_filter_when_crossing_100_percent() {
    let dir = tmp("texswitch");
    let video = dir.join("clip.mp4");
    std::fs::copy(testvideo("cfr30_gop12_bframes.mp4"), &video).unwrap();
    let mut app = open_app(&video, 30);
    assert!(app.st.player.as_mut().unwrap().ensure_accurate(std::time::Duration::from_secs(5)));
    let idx = app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 48 }, 0.0).unwrap();
    let ctx = app.st.ctx.clone();
    let a = app.st.composite_tex(&ctx, idx, false).unwrap();
    let b = app.st.composite_tex(&ctx, idx, true).unwrap();
    assert_ne!(a.id(), b.id(), "separate textures per filter");
    assert_eq!(a.resolution(), b.resolution(), "same pixels, only the sampling differs");
    assert_eq!(app.st.composite_tex(&ctx, idx, true).unwrap().id(), b.id(), "cached");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn player_video_filter_follows_the_flag() {
    let dir = tmp("vidfilter");
    let video = dir.join("clip.mp4");
    std::fs::copy(testvideo("cfr30_gop12_bframes.mp4"), &video).unwrap();
    let mut app = open_app(&video, 5);
    assert!(app.st.player.as_mut().unwrap().ensure_accurate(std::time::Duration::from_secs(5)));
    let p = app.st.player.as_mut().unwrap();
    assert!(!p.is_nearest());
    p.set_nearest(true);
    p.tick(); // re-uploads the current frame with the new filter
    assert!(p.is_nearest());
    assert!(p.texture.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
