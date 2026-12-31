//! Milestone 3: annotation editing commands, persistence, undo/redo and export flattening,
//! driven through the same `AppState` functions the GUI calls.

use framestep::annotations::{Kind, Role};
use framestep::app::{FocusMode, FrameStepApp};
use framestep::shots::CropRect;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn temp_copy(name: &str, tag: &str) -> PathBuf {
    let src = root().join("testdata").join(name);
    if !src.exists() {
        assert!(std::process::Command::new("bash").arg(root().join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    let dir = std::env::temp_dir().join(format!("framestep-m3-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join(name);
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn open_app(video: &Path, frame: usize) -> FrameStepApp {
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, Some(video.to_path_buf()), Some(frame));
    app.st.settings.after_capture = framestep::settings::AfterCapture::OpenScreenshot; // these tests exercise the screenshot view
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

const RED: [u8; 4] = [255, 40, 40, 255];

fn app_with_shot(tag: &str) -> (FrameStepApp, PathBuf, usize) {
    let video = temp_copy("cfr30_gop12_bframes.mp4", tag);
    let mut app = open_app(&video, 60);
    let idx = app.st.capture_crop_v02_style(CropRect { x: 0, y: 0, w: 320, h: 200 }, 0.0).unwrap();
    (app, video, idx)
}

#[test]
fn add_select_move_resize_delete_with_undo_redo() {
    let (mut app, video, idx) = app_with_shot("edit");
    let st = &mut app.st;
    assert_eq!(st.shots[idx].meta.annotations.len(), 1); // stamp
    st.editor.color = RED;
    st.editor.width = 4.0;
    let r = st.add_annotation(idx, Kind::Rect { a: [50.0, 60.0], b: [150.0, 140.0] });
    let e = st.add_annotation(idx, Kind::Ellipse { a: [160.0, 40.0], b: [300.0, 120.0] });
    assert_eq!(st.shots[idx].meta.annotations.len(), 3);
    assert_eq!(st.editor.selected, Some(e));

    // hit-testing / selection through the command used by the canvas
    let sel = st.select_at(idx, [50.0, 100.0], 3.0).unwrap(); // on the rect's left edge
    assert_eq!(st.shots[idx].meta.annotations[sel].id, r);
    assert!(st.select_at(idx, [100.0, 100.0], 3.0).is_none(), "hollow interior must not select");
    st.select_at(idx, [50.0, 100.0], 3.0);

    // move (what a drag does): one snapshot, then translate
    st.edit_snapshot(idx);
    let i = st.selected_ann_index(idx).unwrap();
    st.shots[idx].meta.annotations[i].translate([10.0, 5.0]);
    st.touch(idx);
    assert_eq!(st.shots[idx].meta.annotations[i].kind, Kind::Rect { a: [60.0, 65.0], b: [160.0, 145.0] });
    // resize via handle 2 (bottom-right)
    st.edit_snapshot(idx);
    st.shots[idx].meta.annotations[i].move_handle(2, [200.0, 190.0], 200.0);
    assert_eq!(st.shots[idx].meta.annotations[i].kind, Kind::Rect { a: [60.0, 65.0], b: [200.0, 190.0] });

    // property change is one coalesced undo step
    st.set_selected(idx, "color", |a| a.color = [0, 0, 255, 255]);
    st.set_selected(idx, "color", |a| a.color = [0, 255, 255, 255]);
    assert_eq!(st.shots[idx].meta.annotations[i].color, [0, 255, 255, 255]);

    // undo everything step by step, then redo
    assert!(st.undo(idx)); // colour change(s)
    assert_eq!(st.shots[idx].meta.annotations[i].color, RED);
    assert!(st.undo(idx)); // resize
    assert_eq!(st.shots[idx].meta.annotations[i].kind, Kind::Rect { a: [60.0, 65.0], b: [160.0, 145.0] });
    assert!(st.undo(idx)); // move
    assert_eq!(st.shots[idx].meta.annotations[i].kind, Kind::Rect { a: [50.0, 60.0], b: [150.0, 140.0] });
    assert!(st.redo(idx));
    assert_eq!(st.shots[idx].meta.annotations[i].kind, Kind::Rect { a: [60.0, 65.0], b: [160.0, 145.0] });

    // delete + undo restores; deleting is also undoable after redo chain
    st.select_at(idx, [60.0, 100.0], 3.0);
    assert!(st.delete_selected(idx));
    assert_eq!(st.shots[idx].meta.annotations.len(), 2);
    assert!(st.undo(idx));
    assert_eq!(st.shots[idx].meta.annotations.len(), 3);
    assert!(st.redo(idx));
    assert_eq!(st.shots[idx].meta.annotations.len(), 2);
    let _ = e;
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn stamp_is_an_editable_object_hide_move_retext() {
    let (mut app, video, idx) = app_with_shot("stamp");
    let st = &mut app.st;
    let stamp_id = st.shots[idx].meta.annotations[0].id;
    assert_eq!(st.shots[idx].meta.annotations[0].role, Role::Stamp);
    // click on the stamp selects it
    st.select_at(idx, [10.0, 10.0], 3.0).unwrap();
    assert_eq!(st.editor.selected, Some(stamp_id));
    // move the stamp
    st.edit_snapshot(idx);
    st.shots[idx].meta.annotations[0].translate([100.0, 100.0]);
    // edit its text
    st.set_selected(idx, "text", |a| {
        if let Kind::Text { text, .. } = &mut a.kind {
            *text = "custom label".into();
        }
    });
    let flat = st.flattened(idx).unwrap();
    let pristine = st.ensure_image(idx).unwrap();
    // original stamp area (top-left) is back to the pristine pixels, new one differs
    assert_eq!(flat.get_pixel(8, 8), pristine.get_pixel(8, 8));
    assert_ne!(flat.get_pixel(110, 110), pristine.get_pixel(110, 110));
    // "Delete" hides the stamp rather than destroying it; the object stays in the list
    assert!(st.delete_selected(idx));
    assert!(!st.shots[idx].meta.annotations[0].visible);
    let flat = st.flattened(idx).unwrap();
    assert_eq!(&flat, &*pristine, "hidden stamp must not be rendered");
    assert!(st.undo(idx));
    assert!(st.shots[idx].meta.annotations[0].visible);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn annotations_persist_and_are_still_editable_after_reopen() {
    let (mut app, video, idx) = app_with_shot("persist");
    {
        let st = &mut app.st;
        st.editor.color = RED;
        st.add_annotation(idx, Kind::Rect { a: [20.0, 30.0], b: [120.0, 110.0] });
        st.add_annotation(idx, Kind::Arrow { from: [200.0, 150.0], to: [260.0, 100.0] });
        st.add_annotation(idx, Kind::Freehand { points: vec![[10.0, 190.0], [40.0, 170.0], [80.0, 185.0]] });
        st.add_annotation(idx, Kind::Text { pos: [150.0, 20.0], text: "hello whale".into(), size: 0.12, bg: Some([0, 0, 0, 200]) });
        st.flush_dirty();
    }
    let saved = app.st.shots[idx].meta.clone();
    drop(app);

    let mut app2 = open_app(&video, 0);
    assert_eq!(app2.st.shots.len(), 1);
    assert_eq!(app2.st.shots[0].meta, saved, "annotation vectors reload exactly");
    // and can still be edited: recolour the rectangle, then flatten
    app2.st.select_at(0, [20.0, 70.0], 3.0).unwrap();
    app2.st.set_selected(0, "color", |a| a.color = [0, 255, 0, 255]);
    assert_eq!(app2.st.shots[0].meta.annotations.iter().filter(|a| a.color == [0, 255, 0, 255]).count(), 1);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn export_flattens_shapes_text_and_stamp_at_expected_pixels() {
    let (mut app, video, idx) = app_with_shot("export");
    app.st.settings.export.mode = framestep::settings::ExportMode::Native; // these tests check native-size exports
    let st = &mut app.st;
    st.editor.color = RED;
    st.editor.width = 6.0;
    st.add_annotation(idx, Kind::Rect { a: [40.0, 60.0], b: [140.0, 140.0] });
    st.editor.color = [0, 255, 0, 255];
    st.add_annotation(idx, Kind::Line { from: [10.0, 190.0], to: [310.0, 190.0] });
    st.editor.color = [0, 0, 255, 255];
    st.add_annotation(idx, Kind::Ellipse { a: [170.0, 60.0], b: [300.0, 150.0] });
    st.add_annotation(idx, Kind::Text { pos: [20.0, 150.0], text: "WHALE".into(), size: 0.16, bg: Some([255, 255, 0, 255]) });
    let dir = st.project.as_ref().unwrap().exports_dir();
    let png = st.export_shot(idx, false, &dir).unwrap();
    let out = image::open(&png).unwrap().to_rgba8();
    let pristine = st.ensure_image(idx).unwrap();
    assert_eq!(out.dimensions(), (320, 200));
    let at = |x, y| out.get_pixel(x, y).0;
    assert_eq!(at(40, 100), RED); // rectangle left edge
    assert_eq!(at(140, 100), RED);
    assert_eq!(at(150, 190), [0, 255, 0, 255]); // line
    assert_eq!(at(300, 105), [0, 0, 255, 255]); // ellipse right extreme
    assert_eq!(at(90, 100), pristine.get_pixel(90, 100).0, "rectangle interior untouched");
    assert_eq!(at(24, 154), [255, 255, 0, 255], "text background box");
    assert_ne!(at(8, 8), pristine.get_pixel(8, 8).0, "stamp burned into top-left");
    // far corner untouched
    assert_eq!(at(319, 0), pristine.get_pixel(319, 0).0);
    // pristine file on disk is still unannotated
    let disk = st.project.as_ref().unwrap().load_shot_image(&st.shots[idx].meta.id).unwrap();
    assert_eq!(disk, *pristine);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn batch_export_this_video_and_whole_folder() {
    let video_a = temp_copy("cfr30_gop12_bframes.mp4", "batch");
    let folder = video_a.parent().unwrap().to_path_buf();
    // a second video in the same folder
    let video_b = folder.join("other.mp4");
    std::fs::copy(root().join("testdata/cfr30_longgop.mp4"), &video_b).unwrap();
    let mut a = open_app(&video_a, 10);
    a.st.capture_crop(CropRect { x: 0, y: 0, w: 100, h: 60 }, 0.0).unwrap();
    a.st.capture_crop(CropRect { x: 10, y: 10, w: 100, h: 60 }, 0.0).unwrap();
    drop(a);
    let mut b = open_app(&video_b, 40);
    b.st.settings.export.mode = framestep::settings::ExportMode::Native;
    b.st.capture_crop(CropRect { x: 0, y: 0, w: 80, h: 40 }, 0.0).unwrap();
    let dir = b.st.project.as_ref().unwrap().exports_dir();
    let n = b.st.export_all(false, false, &dir).unwrap();
    assert_eq!(n, 1, "this video only");
    let n = b.st.export_all(true, true, &dir).unwrap();
    assert_eq!(n, 3, "whole folder");
    let mut names = names_all(&dir);
    names.sort();
    assert_eq!(
        names,
        vec!["cfr30_gop12_bframes_0s_frame10.jpg", "cfr30_gop12_bframes_0s_frame10_2.jpg", "other_1s_frame10.jpg", "other_1s_frame10.png"]
    );
    let _ = std::fs::remove_dir_all(&folder);
}

fn names_all(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()
}

#[test]
fn editing_a_shot_cancels_the_auto_return() {
    let (mut app, video, idx) = app_with_shot("cancel");
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    assert!(app.st.auto_return.pending());
    app.st.add_annotation(idx, Kind::Line { from: [0.0, 0.0], to: [10.0, 10.0] });
    assert!(!app.st.auto_return.pending(), "starting an edit keeps the screenshot open");
    app.st.update_timers(10_000.0);
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}
