//! Milestone 5.3: annotation sizes are relative to the crop (fraction of the shorter side).

use framestep::annotations::*;
use framestep::project::Project;
use framestep::render::render;
use framestep::settings::{Settings, SETTINGS_VERSION};
use framestep::shots::Shot;
use image::RgbaImage;
use std::path::PathBuf;

fn blank(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]))
}

/// Coverage-weighted thickness (px) of a stroke measured along column `x`.
fn thickness_at_column(img: &RgbaImage, x: u32) -> f32 {
    (0..img.height()).map(|y| img.get_pixel(x, y).0[0] as f32 / 255.0).sum()
}
fn thickness_at_row(img: &RgbaImage, y: u32) -> f32 {
    (0..img.width()).map(|x| img.get_pixel(x, y).0[0] as f32 / 255.0).sum()
}

/// Measured thickness matches the ideal one within 3 % plus a third of a pixel (anti-aliasing quantisation).
fn within(measured: f32, ideal: f32) -> bool {
    (measured - ideal).abs() <= 0.35 + 0.03 * ideal
}

const WHITE: Rgba = [255, 255, 255, 255];
const SIZES: [(u32, u32); 5] = [(200, 150), (333, 500), (640, 360), (1000, 1500), (1500, 1000)];

#[test]
fn stroke_thickness_over_shorter_side_is_constant_across_crop_sizes() {
    let size_units = 6.0; // unitless slider value
    let want = stroke_frac(size_units);
    for (w, h) in SIZES {
        let short = w.min(h) as f32;
        let base = blank(w, h);
        // horizontal line through the middle, ellipse filling most of the crop, rectangle
        let line = Annotation::new(1, Kind::Line { from: [0.1 * w as f32, 0.5 * h as f32], to: [0.9 * w as f32, 0.5 * h as f32] }, WHITE, want);
        let out = render(&base, &[line]);
        let t = thickness_at_column(&out, w / 2);
        assert!(within(t, want * short), "line on {w}x{h}: thickness {t:.2}px = {:.4} of short side, want {want:.4}", t / short);

        let ell = Annotation::new(2, Kind::Ellipse { a: [0.2 * w as f32, 0.2 * h as f32], b: [0.8 * w as f32, 0.8 * h as f32] }, WHITE, want);
        let out = render(&base, &[ell]);
        let t = thickness_at_row(&out, h / 2) / 2.0; // two crossings (left and right side of the ellipse)
        assert!(within(t, want * short), "ellipse on {w}x{h}: {:.4}", t / short);

        let rect = Annotation::new(3, Kind::Rect { a: [0.25 * w as f32, 0.25 * h as f32], b: [0.75 * w as f32, 0.75 * h as f32] }, WHITE, want);
        let out = render(&base, &[rect]);
        let t = thickness_at_column(&out, w / 2) / 2.0;
        assert!(within(t, want * short), "rect on {w}x{h}: {:.4}", t / short);
    }
}

#[test]
fn text_height_and_arrow_head_scale_with_the_crop() {
    let mut ratios = vec![];
    for (w, h) in SIZES {
        let short = w.min(h) as f32;
        let base = blank(w, h);
        let t = Annotation::new(1, Kind::Text { pos: [0.1 * w as f32, 0.1 * h as f32], text: "H".into(), size: text_frac(10.0), bg: None }, WHITE, 0.01);
        let out = render(&base, &[t]);
        // glyph extent: rows containing any bright pixel
        let rows: Vec<u32> = (0..h).filter(|&y| (0..w).any(|x| out.get_pixel(x, y).0[0] > 128)).collect();
        let height = (rows.last().unwrap() - rows[0] + 1) as f32;
        ratios.push(height / short);
    }
    let (min, max) = ratios.iter().fold((f32::MAX, f32::MIN), |(a, b), &r| (a.min(r), a.max(r)));
    assert!((max - min) / max < 0.06, "text height/short side must be constant: {ratios:?}");

    // arrow head length is proportional to the (relative) stroke width
    let mut head_ratio = vec![];
    for (w, h) in SIZES {
        let short = w.min(h) as f32;
        let width_px = stroke_frac(6.0) * short;
        let [w1, _] = arrow_head([0.0, 0.0], [100.0, 0.0], width_px);
        head_ratio.push((100.0 - w1[0]).abs() / short);
    }
    // all within the 5 px minimum clamp only for tiny crops - the sizes here are all large enough
    let (min, max) = head_ratio.iter().fold((f32::MAX, f32::MIN), |(a, b), &r| (a.min(r), a.max(r)));
    assert!((max - min) / max < 0.02, "{head_ratio:?}");
}

#[test]
fn unitless_size_maps_linearly_to_fractions() {
    assert!((stroke_frac(1.0) - 0.0035).abs() < 1e-9);
    assert!((stroke_frac(20.0) - 0.07).abs() < 1e-6);
    assert!((text_frac(1.0) - 0.01).abs() < 1e-9);
    assert!((text_frac(20.0) - 0.2).abs() < 1e-6);
    for s in [1.0, 4.0, 7.5, 20.0] {
        assert!((stroke_size(stroke_frac(s)) - s).abs() < 1e-4);
        assert!((text_size_units(text_frac(s)) - s).abs() < 1e-4);
    }
}

#[test]
fn hit_test_tolerance_scales_with_the_stroke() {
    // same relative stroke on a small and a large crop: the clickable band is proportionally thicker
    let mk = |short: f32| Annotation::new(1, Kind::Line { from: [0.0, 0.0], to: [short, 0.0] }, WHITE, stroke_frac(10.0));
    let (small, large) = (mk(200.0), mk(2000.0));
    let off_small = 0.5 * 0.035 * 200.0 - 0.5; // inside the half stroke of the small one
    assert!(small.hit([100.0, off_small], 0.0, 200.0));
    assert!(!small.hit([100.0, off_small + 2.0], 0.0, 200.0));
    assert!(large.hit([1000.0, off_small * 10.0], 0.0, 2000.0));
}

// ---------------------------------------------------------------- migration

const V1_SHOT: &str = r#"{
  "version": 1,
  "id": "old_1s_frame3",
  "video": "old.mp4",
  "frame": 33,
  "second": 1,
  "frame_in_second": 3,
  "crop": {"x": 0, "y": 0, "w": 400, "h": 200},
  "frame_size": [480, 270],
  "created": 1700000000,
  "annotations": [
    {"id": 1, "role": "stamp", "visible": true, "color": [255,255,255,255], "width": 1.0, "type": "text", "pos": [6.0, 6.0], "text": "old  1s  frame3", "size": 20.0, "bg": [0,0,0,170]},
    {"id": 2, "color": [255,0,0,255], "width": 4.0, "type": "rect", "a": [10.0, 10.0], "b": [100.0, 80.0]},
    {"id": 3, "color": [0,255,0,255], "type": "line", "from": [0.0, 0.0], "to": [50.0, 50.0]},
    {"id": 4, "color": [0,0,255,255], "width": 10.0, "type": "text", "pos": [30.0, 100.0], "text": "no size field"}
  ]
}"#;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("framestep-m53-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn version1_shot_json_migrates_to_fractions_and_is_resaved_atomically() {
    let dir = tmp("migrate");
    let pr = Project::new(&dir);
    std::fs::create_dir_all(pr.shots_dir()).unwrap();
    // pristine PNG is 400 x 200 -> shorter side 200
    blank(400, 200).save(pr.shot_png("old_1s_frame3")).unwrap();
    std::fs::write(pr.shot_json("old_1s_frame3"), V1_SHOT).unwrap();

    let shots = pr.load_shots(Some("old.mp4"));
    assert_eq!(shots.len(), 1);
    let s = &shots[0];
    assert_eq!(s.version, FORMAT_VERSION);
    let a = &s.annotations;
    // stamp: text size 20 px / 200 = 0.10, width 1 px / 200
    match &a[0].kind {
        Kind::Text { size, text, .. } => {
            assert!((size - 0.10).abs() < 1e-6, "{size}");
            assert_eq!(text, "old  1s  frame3");
        }
        _ => panic!(),
    }
    assert!((a[0].width - 1.0 / 200.0).abs() < 1e-6);
    assert_eq!(a[0].role, Role::Stamp);
    // rectangle: 4 px / 200 = 0.02; geometry untouched (still image pixels)
    assert!((a[1].width - 0.02).abs() < 1e-6);
    assert_eq!(a[1].kind, Kind::Rect { a: [10.0, 10.0], b: [100.0, 80.0] });
    // missing width -> default
    assert!((a[2].width - stroke_frac(DEFAULT_STROKE_SIZE)).abs() < 1e-6);
    // missing text size -> default, width 10px/200
    match &a[3].kind {
        Kind::Text { size, .. } => assert!((size - text_frac(DEFAULT_TEXT_SIZE)).abs() < 1e-6),
        _ => panic!(),
    }
    // re-saved with the new version, the original kept as a backup, no temp files left
    let saved: Shot = serde_json::from_slice(&std::fs::read(pr.shot_json("old_1s_frame3")).unwrap()).unwrap();
    assert_eq!(saved.version, FORMAT_VERSION);
    assert_eq!(&saved, s);
    let bak = std::fs::read_to_string(pr.shots_dir().join("old_1s_frame3.json.v1.bak")).unwrap();
    assert_eq!(bak, V1_SHOT, "original file preserved");
    let leftovers: Vec<_> = std::fs::read_dir(pr.shots_dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("tmp")).collect();
    assert!(leftovers.is_empty());
    // loading again does not convert twice
    let again = pr.load_shots(Some("old.mp4"));
    assert_eq!(again[0].annotations[1].width, s.annotations[1].width);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migration_uses_the_png_size_and_survives_a_missing_png() {
    let dir = tmp("migrate2");
    let pr = Project::new(&dir);
    std::fs::create_dir_all(pr.shots_dir()).unwrap();
    // no PNG on disk: falls back to the crop recorded in the JSON (400x200 -> short 200)
    std::fs::write(pr.shot_json("old_1s_frame3"), V1_SHOT).unwrap();
    let s = &pr.load_shots(None)[0];
    assert!((s.annotations[1].width - 0.02).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn current_version_files_are_not_touched() {
    let dir = tmp("current");
    let pr = Project::new(&dir);
    std::fs::create_dir_all(pr.shots_dir()).unwrap();
    let mut s: Shot = serde_json::from_str(V1_SHOT).unwrap();
    assert!(s.migrate(200.0));
    assert!(!s.migrate(200.0), "second migrate is a no-op");
    pr.save_shot_meta(&s).unwrap();
    let before = std::fs::read(pr.shot_json(&s.id)).unwrap();
    let loaded = pr.load_shots(None);
    assert_eq!(loaded[0], s);
    assert_eq!(std::fs::read(pr.shot_json(&s.id)).unwrap(), before);
    assert!(!pr.shots_dir().join(format!("{}.json.v1.bak", s.id)).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn old_settings_with_pixel_values_are_migrated() {
    let dir = tmp("settings");
    std::fs::write(
        Settings::path_in(&dir),
        r#"{"version":1,"annotation":{"color":[1,2,3,255],"width":9.0,"text_size":60.0},"stamp":{"font_size":30.0,"margin":15.0,"corner":"TopRight"},"theme":"Light"}"#,
    )
    .unwrap();
    let s = Settings::load_from(&dir);
    assert_eq!(s.version, SETTINGS_VERSION);
    // reference crop 300 px: 9 px -> 3 % -> size 8.57 ; 60 px -> 20 % -> size 20 ; font 30 px -> 10 % -> 10 ; margin 15 px -> 5 %
    assert!((s.annotation.width - 9.0 / 300.0 / STROKE_UNIT).abs() < 1e-3, "{}", s.annotation.width);
    assert_eq!(s.annotation.text_size, 20.0);
    assert!((s.stamp.font_size - 10.0).abs() < 1e-3);
    assert!((s.stamp.margin - 5.0).abs() < 1e-3);
    assert_eq!(s.annotation.color, [1, 2, 3, 255]);
    assert_eq!(s.stamp.corner, framestep::settings::Corner::TopRight, "non-size fields kept");
    // file re-saved in the new version with a backup of the old one
    let disk: serde_json::Value = serde_json::from_slice(&std::fs::read(Settings::path_in(&dir)).unwrap()).unwrap();
    assert_eq!(disk["version"], SETTINGS_VERSION);
    assert!(dir.join("settings.v1.bak").exists() || dir.join("settings.json.v1.bak").exists());
    // fields absent in the old file keep the new-unit defaults, automatic stamp size stays automatic
    std::fs::write(Settings::path_in(&dir), r#"{"version":1,"stamp":{"font_size":0.0}}"#).unwrap();
    let s = Settings::load_from(&dir);
    assert_eq!(s.stamp.font_size, 0.0);
    assert_eq!(s.annotation.width, DEFAULT_STROKE_SIZE);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stamp_is_the_same_relative_size_on_every_crop() {
    use framestep::settings::StampSettings;
    use framestep::state_shots::default_stamp;
    let cfg = StampSettings::default();
    let mut ratios = vec![];
    for (w, h) in SIZES {
        let st = default_stamp(1, "whale  1s  f3".into(), w, h, &cfg);
        if let Kind::Text { size, .. } = st.kind {
            ratios.push(size);
        }
        // margin is proportional too
        let b = st.bounds(w.min(h) as f32);
        let short = w.min(h) as f32;
        assert!((b[0] / short - cfg.margin / 100.0).abs() < 1e-3);
    }
    assert!(ratios.iter().all(|r| (r - AUTO_STAMP).abs() < 1e-6), "automatic stamp = same fraction for short text: {ratios:?}");
    // fixed size setting = unitless size x TEXT_UNIT
    let mut fixed = StampSettings::default();
    fixed.font_size = 8.0;
    for (w, h) in SIZES {
        match default_stamp(1, "x".into(), w, h, &fixed).kind {
            Kind::Text { size, .. } => assert!((size - 0.08).abs() < 1e-6),
            _ => unreachable!(),
        }
    }
}
const AUTO_STAMP: f32 = framestep::state_shots::AUTO_STAMP_FRAC;
