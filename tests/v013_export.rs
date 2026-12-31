//! v0.1.3: annotated export by nearest-neighbour pixel replication + vector annotations at output resolution.

use framestep::annotations::{Annotation, Kind, Rgba};
use framestep::app::FrameStepApp;
use framestep::export::{plan, source_index};
use framestep::render::render_export;
use framestep::settings::{ExportMode, OutputPreset, Settings};
use framestep::shots::CropRect;
use image::RgbaImage;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn open_app(tag: &str, frame: usize) -> (FrameStepApp, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("framestep-v013-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = root.join("testdata/ntsc2997_opengop.mp4");
    if !src.exists() {
        assert!(std::process::Command::new("bash").arg(root.join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    let video = dir.join("whale clip.mp4");
    std::fs::copy(src, &video).unwrap();
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, Some(video), Some(frame));
    let t0 = Instant::now();
    loop {
        let p = app.st.player.as_mut().unwrap();
        p.tick();
        if p.ready() && p.shown.as_ref().map(|f| f.index) == Some(frame) {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
    }
    (app, dir)
}

fn region(rgba: &[u8], fw: u32, c: CropRect) -> Vec<u8> {
    let mut v = vec![];
    for y in c.y..c.y + c.h {
        let start = ((y * fw + c.x) * 4) as usize;
        v.extend_from_slice(&rgba[start..start + (c.w * 4) as usize]);
    }
    v
}

fn noise(w: u32, h: u32) -> RgbaImage {
    let mut x: u32 = 0x9E37_79B9;
    RgbaImage::from_fn(w, h, |_, _| {
        let mut n = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        };
        image::Rgba([n(), n(), n(), 255])
    })
}

fn text_chunks(path: &Path) -> Vec<(String, String)> {
    let dec = png::Decoder::new(std::fs::File::open(path).unwrap());
    let reader = dec.read_info().unwrap();
    reader.info().uncompressed_latin1_text.iter().map(|t| (t.keyword.clone(), t.text.clone())).collect()
}

const BORDER: Rgba = [24, 24, 24, 255];

#[test]
fn default_export_settings() {
    let s = Settings::default();
    assert_eq!(s.export.mode, ExportMode::Native, "v0.3: exact crop pixels, no canvas, no border by default");
    assert_eq!(s.export.preset, OutputPreset::Hd1080);
    assert_eq!(s.export.output_size(), (1920, 1080));
    assert_eq!(s.export.border, BORDER);
    let mut c = s.clone();
    c.export.preset = OutputPreset::Custom;
    c.export.custom_w = 1000;
    c.export.custom_h = 700;
    assert_eq!(c.export.output_size(), (1000, 700));
}

#[test]
fn integer_fit_image_area_is_exact_replication_and_border_is_plain() {
    // pure render path, several odd crop sizes and output sizes
    for (cw, ch) in [(1u32, 1u32), (7, 9), (48, 31), (101, 57), (160, 90), (333, 17), (25, 400)] {
        for (ow, oh) in [(1920u32, 1080u32), (1000, 700), (2560, 1440)] {
            let base = noise(cw, ch);
            let p = plan(cw, ch, ExportMode::IntegerFit, ow, oh);
            let out = render_export(&base, &[], &p, BORDER);
            assert_eq!(out.dimensions(), (ow, oh), "{cw}x{ch} -> {ow}x{oh}");
            let f = p.factor.unwrap();
            for y in 0..oh {
                for x in 0..ow {
                    let inside = x >= p.img_x && x < p.img_x + p.img_w && y >= p.img_y && y < p.img_y + p.img_h;
                    if inside {
                        let src = base.get_pixel((x - p.img_x) / f, (y - p.img_y) / f);
                        assert_eq!(out.get_pixel(x, y), src, "{cw}x{ch} x{f} at ({x},{y}) not an exact replica");
                    } else {
                        assert_eq!(out.get_pixel(x, y).0, BORDER, "border pixel ({x},{y})");
                    }
                }
            }
        }
    }
}

#[test]
fn fill_exactly_uses_only_native_pixels_with_nearly_even_blocks() {
    for (cw, ch) in [(7u32, 9u32), (48, 31), (101, 57), (333, 17)] {
        let base = noise(cw, ch);
        let colours: HashSet<[u8; 4]> = base.pixels().map(|p| p.0).collect();
        let p = plan(cw, ch, ExportMode::FillExactly, 1920, 1080);
        let out = render_export(&base, &[], &p, BORDER);
        assert_eq!(out.dimensions(), (1920, 1080));
        // image fills one dimension exactly
        assert!(p.img_w == 1920 || p.img_h == 1080);
        let mut col_counts = vec![0u32; cw as usize];
        for y in 0..p.img_h {
            for x in 0..p.img_w {
                let px = out.get_pixel(p.img_x + x, p.img_y + y);
                // nearest neighbour: exactly the mapped native pixel, therefore no new colours
                let sx = source_index(x, p.img_w, cw);
                let sy = source_index(y, p.img_h, ch);
                assert_eq!(px, base.get_pixel(sx, sy));
                assert!(colours.contains(&px.0));
                if y == 0 {
                    col_counts[sx as usize] += 1;
                }
            }
        }
        let (mn, mx) = (col_counts.iter().min().unwrap(), col_counts.iter().max().unwrap());
        assert!(mx - mn <= 1, "{cw}x{ch}: block widths {mn}..{mx} (uneven by at most one pixel)");
        // pixels outside the image area are the plain border
        if p.img_x > 0 {
            assert_eq!(out.get_pixel(0, 0).0, BORDER);
        }
    }
}

#[test]
fn native_mode_is_identical_to_the_old_native_render() {
    let base = noise(60, 40);
    let ann = vec![Annotation::new(1, Kind::Rect { a: [5.0, 5.0], b: [40.0, 30.0] }, [255, 0, 0, 255], 0.03)];
    let p = plan(60, 40, ExportMode::Native, 1920, 1080);
    assert_eq!(render_export(&base, &ann, &p, BORDER), framestep::render::render(&base, &ann));
}

#[test]
fn annotated_export_matches_replication_outside_the_annotations_and_stamp() {
    let (mut app, dir) = open_app("annot", 100);
    app.st.settings.export.mode = ExportMode::IntegerFit;
    let idx = app.st.capture_crop_v02_style(CropRect { x: 101, y: 37, w: 83, h: 51 }, 0.0).unwrap();
    app.st.editor.color = [255, 0, 0, 255];
    app.st.editor.width = 6.0;
    app.st.add_annotation(idx, Kind::Rect { a: [30.0, 20.0], b: [70.0, 45.0] });
    app.st.add_annotation(idx, Kind::Ellipse { a: [10.0, 15.0], b: [40.0, 40.0] });
    let proj = app.st.project.clone().unwrap();
    let id = app.st.shots[idx].meta.id.clone();
    let native = proj.load_shot_image(&id).unwrap();
    let frame = app.st.player.as_ref().unwrap().shown.clone().unwrap();
    // the native PNG is byte-identical to the decoded frame region and stays untouched by exporting
    let before = std::fs::read(proj.shot_png(&id)).unwrap();
    assert_eq!(native.as_raw().as_slice(), region(&frame.rgba, frame.width, app.st.shots[idx].meta.crop).as_slice());

    let out_dir = app.st.export_dir().unwrap();
    let path = app.st.export_shot(idx, false, &out_dir).unwrap();
    assert_eq!(std::fs::read(proj.shot_png(&id)).unwrap(), before, "export never modifies the native crop file");
    let p = plan(83, 51, ExportMode::IntegerFit, 1920, 1080);
    let f = p.factor.unwrap();
    assert_eq!(f, 21);
    assert_eq!(path.file_name().unwrap().to_string_lossy(), format!("{id}_x{f}_1920x1080.png"));
    let out = image::open(&path).unwrap().to_rgba8();
    assert_eq!(out.dimensions(), (1920, 1080));

    // pixels away from every annotation (with a margin for the antialiased edges) are exact NxN replicas
    let short = 51.0f32;
    let margin = (0.0035 * 6.0 * short * f as f32 + 4.0).ceil() as i64;
    let boxes: Vec<[f32; 4]> = app.st.shots[idx].meta.annotations.iter().map(|a| a.bounds(short)).collect();
    let mut checked = 0u64;
    for y in 0..1080u32 {
        for x in 0..1920u32 {
            let near = boxes.iter().any(|b| {
                let (x0, y0) = (p.img_x as f32 + b[0] * f as f32, p.img_y as f32 + b[1] * f as f32);
                let (x1, y1) = (p.img_x as f32 + b[2] * f as f32, p.img_y as f32 + b[3] * f as f32);
                (x as i64) >= x0 as i64 - margin && (x as i64) <= x1 as i64 + margin && (y as i64) >= y0 as i64 - margin && (y as i64) <= y1 as i64 + margin
            });
            if near {
                continue;
            }
            checked += 1;
            let inside = x >= p.img_x && x < p.img_x + p.img_w && y >= p.img_y && y < p.img_y + p.img_h;
            if inside {
                assert_eq!(out.get_pixel(x, y), native.get_pixel((x - p.img_x) / f, (y - p.img_y) / f), "({x},{y})");
            } else {
                assert_eq!(out.get_pixel(x, y).0, BORDER);
            }
        }
    }
    assert!(checked > 1_000_000, "most of the canvas is verified exactly ({checked})");
    // annotations really are drawn (pixels differ from plain replication somewhere)
    let changed = (0..1080u32).flat_map(|y| (0..1920u32).map(move |x| (x, y))).filter(|&(x, y)| {
        x >= p.img_x && x < p.img_x + p.img_w && y >= p.img_y && y < p.img_y + p.img_h && out.get_pixel(x, y) != native.get_pixel((x - p.img_x) / f, (y - p.img_y) / f)
    }).count();
    assert!(changed > 2000, "{changed}");

    // PNG metadata
    let meta = text_chunks(&path);
    let get = |k: &str| meta.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_else(|| panic!("missing {k} in {meta:?}"));
    assert_eq!(get("FrameStep.Scale"), "21");
    assert_eq!(get("FrameStep.ScaleMode"), "integer-fit");
    assert_eq!(get("FrameStep.Resampling"), "nearest neighbour (pixel replication, no interpolation)");
    assert_eq!(get("FrameStep.OutputSize"), "1920x1080");
    assert_eq!(get("FrameStep.NativeCropSize"), "83x51");
    assert_eq!(get("FrameStep.CanvasOffset"), format!("{},{}", p.img_x, p.img_y));
    assert_eq!(get("FrameStep.Border"), "#181818");
    assert_eq!(get("FrameStep.Source"), "whale clip.mp4");
    assert_eq!(get("FrameStep.CropRect"), "101,37,83,51");
    assert!(get("Software").starts_with("FrameStep "));

    // JPG export: same canvas size and file-name suffix
    let jpg = app.st.export_shot(idx, true, &out_dir).unwrap();
    assert!(jpg.file_name().unwrap().to_string_lossy().ends_with("_x21_1920x1080.jpg"));
    let j = image::open(&jpg).unwrap();
    assert_eq!((j.width(), j.height()), (1920, 1080));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn crop_larger_than_output_exports_native_with_a_note() {
    let (mut app, dir) = open_app("large", 60);
    app.st.settings.export.mode = ExportMode::IntegerFit;
    app.st.settings.export.preset = OutputPreset::Custom;
    app.st.settings.export.custom_w = 100;
    app.st.settings.export.custom_h = 60;
    let idx = app.st.capture_crop(CropRect { x: 0, y: 0, w: 200, h: 120 }, 0.0).unwrap();
    let pl = app.st.export_plan(idx);
    assert!(pl.native_fallback);
    assert!(framestep::export::describe(&pl).contains("crop larger than output size"));
    let out_dir = app.st.export_dir().unwrap();
    let path = app.st.export_shot(idx, false, &out_dir).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    assert!(!name.contains("_x") && !name.contains("fill"), "no scale suffix: {name}");
    assert_eq!(image::open(&path).unwrap().width(), 200, "never downscaled");
    let meta = text_chunks(&path);
    assert!(meta.iter().any(|(k, v)| k == "FrameStep.ScaleMode" && v.contains("native")));
    assert!(meta.iter().any(|(k, v)| k == "FrameStep.Scale" && v == "1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fill_exactly_export_file_name_and_batch_export_use_the_settings() {
    let (mut app, dir) = open_app("fill", 10);
    app.st.settings.export.mode = ExportMode::FillExactly;
    app.st.settings.export.preset = OutputPreset::Qhd1440;
    let a = app.st.capture_crop(CropRect { x: 0, y: 0, w: 111, h: 90 }, 0.0).unwrap();
    app.st.capture_crop(CropRect { x: 5, y: 5, w: 64, h: 36 }, 0.0).unwrap();
    let out_dir = app.st.export_dir().unwrap();
    let path = app.st.export_shot(a, false, &out_dir).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    assert!(name.contains("_fill16.00_2560x1440"), "{name}"); // 1440/90 = 16
    assert_eq!(image::open(&path).unwrap().width(), 2560);
    let n = app.st.export_all(false, false, &out_dir).unwrap();
    assert_eq!(n, 2);
    let names: Vec<String> = std::fs::read_dir(&out_dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    assert!(names.iter().filter(|n| n.ends_with("_2560x1440.png")).count() >= 2, "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Height in output pixels of the opaque stamp background box (bright magenta so it is unmistakable).
fn stamp_box_height(out: &RgbaImage) -> u32 {
    let magenta = [255u8, 0, 255, 255];
    let mut rows = 0;
    for y in 0..out.height() {
        if (0..out.width()).any(|x| out.get_pixel(x, y).0 == magenta) {
            rows += 1;
        }
    }
    rows
}

#[test]
fn annotation_proportions_are_the_same_at_every_scale_factor() {
    let colour = [255u8, 255, 255, 255];
    let mut stroke_ratios = vec![];
    let mut stamp_ratios = vec![];
    for (cw, ch, ow, oh) in [(60u32, 40u32, 1920u32, 1080u32), (240, 160, 1920, 1080), (97, 61, 2560, 1440), (30, 20, 3840, 2160)] {
        let base = RgbaImage::from_pixel(cw, ch, image::Rgba([0, 0, 0, 255]));
        let p = plan(cw, ch, ExportMode::IntegerFit, ow, oh);
        let f = p.factor.unwrap() as f32;
        let short_out = cw.min(ch) as f32 * f;
        // stroke: a horizontal line through the middle; measure its thickness in the middle column
        let line = Annotation::new(1, Kind::Line { from: [0.1 * cw as f32, 0.5 * ch as f32], to: [0.9 * cw as f32, 0.5 * ch as f32] }, colour, 0.035);
        let out = render_export(&base, &[line], &p, BORDER);
        let x = p.img_x + p.img_w / 2;
        let thick: f32 = (0..oh).map(|y| (out.get_pixel(x, y).0[0] as f32 - 0.0) / 255.0 - if y < p.img_y || y >= p.img_y + p.img_h { BORDER[0] as f32 / 255.0 } else { 0.0 }).filter(|v| *v > 0.0).sum();
        stroke_ratios.push(thick / short_out);
        // stamp: opaque magenta background box, relative text size 7 % of the shorter side
        let mut st = Annotation::new_stamp(2, "H".into(), [0.0, 0.0], 0.07, colour, Some([255, 0, 255, 255]));
        st.visible = true;
        let out = render_export(&base, &[st], &p, BORDER);
        stamp_ratios.push(stamp_box_height(&out) as f32 / short_out);
    }
    let spread = |v: &[f32]| (v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)) / v[0];
    assert!(spread(&stroke_ratios) < 0.03, "stroke thickness / output shorter side: {stroke_ratios:?}");
    assert!(spread(&stamp_ratios) < 0.03, "stamp box height / output shorter side: {stamp_ratios:?}");
    assert!((stroke_ratios[0] - 0.035).abs() < 0.002);
}
