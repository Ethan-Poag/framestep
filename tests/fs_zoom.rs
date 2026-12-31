//! v0.1.2: full-screen state transitions, zoom/pan and capture through a zoomed view.

use egui::{pos2, vec2, Rect};
use framestep::app::{FocusMode, FrameStepApp};
use framestep::hotkeys::{Action, KeyBinding};
use framestep::shots::{crop_from_screen_rect, CropRect};
use framestep::state_shots::CaptureState;
use framestep::ui::{default_layout, layout_to_json};
use framestep::view::ViewTransform;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn open_app(tag: &str, frame: usize) -> (FrameStepApp, PathBuf) {
    let dir = std::env::temp_dir().join(format!("framestep-fs-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = root().join("testdata/ntsc2997_opengop.mp4");
    if !src.exists() {
        assert!(std::process::Command::new("bash").arg(root().join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    let video = dir.join("clip.mp4");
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

#[test]
fn default_bindings_for_fullscreen_and_zoom_reset() {
    let hk = framestep::hotkeys::Hotkeys::default();
    assert_eq!(hk.binding(Action::ToggleFullscreen), Some(KeyBinding::new(egui::Key::F11)));
    assert_eq!(hk.binding(Action::ResetZoom), Some(KeyBinding::new(egui::Key::Num0)));
    assert!(hk.tip("Full screen", Action::ToggleFullscreen).contains("F11"));
}

#[test]
fn entering_and_leaving_fullscreen_restores_everything() {
    let (mut app, dir) = open_app("fs", 40);
    // a distinctive normal-window state
    app.st.focus_mode = FocusMode::VideoAndShot;
    app.st.video_view.zoom_at(pos2(300.0, 200.0), 4.0, Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 450.0)), 480.0, 270.0);
    assert!(app.st.video_view.is_zoomed());
    let before_view = app.st.video_view;
    let dock_before = layout_to_json(app.dock_state()).unwrap();
    let mut custom = egui_dock::DockState::new(vec![framestep::ui::Tab::Focus, framestep::ui::Tab::Browser, framestep::ui::Tab::Tools, framestep::ui::Tab::Flags]);
    custom.main_surface_mut().split_left(egui_dock::NodeIndex::root(), 0.3, vec![framestep::ui::Tab::Timeline]);
    app.set_dock(custom);
    let dock_custom = layout_to_json(app.dock_state()).unwrap();
    assert_ne!(dock_before, dock_custom);

    assert!(app.st.dispatch_key(egui::Key::F11, false, false, false) == Some(Action::ToggleFullscreen));
    assert!(app.st.fullscreen);
    assert!(!app.st.fs_view.is_zoomed(), "full screen starts at fit");
    // zoom inside full screen does not touch the normal view
    app.st.fs_view.zoom_at(pos2(500.0, 300.0), 6.0, Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0)), 480.0, 270.0);
    assert!(app.st.fs_view.is_zoomed());
    assert_eq!(app.st.video_view, before_view);
    // Num0 resets the zoom of the view being looked at (full screen's)
    app.st.dispatch_key(egui::Key::Num0, false, false, false);
    assert_eq!(app.st.fs_view, ViewTransform::default());
    assert_eq!(app.st.video_view, before_view, "reset in full screen leaves the windowed zoom alone");

    app.st.dispatch_key(egui::Key::F11, false, false, false);
    assert!(!app.st.fullscreen);
    assert_eq!(app.st.focus_mode, FocusMode::VideoAndShot);
    assert_eq!(app.st.video_view, before_view);
    assert_eq!(layout_to_json(app.dock_state()).unwrap(), dock_custom, "dock layout untouched");
    // Num0 outside full screen resets the windowed video zoom
    app.st.dispatch_key(egui::Key::Num0, false, false, false);
    assert_eq!(app.st.video_view, ViewTransform::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn escape_precedence_and_other_ways_out() {
    let (mut app, dir) = open_app("esc", 10);
    app.st.enter_fullscreen();
    app.st.begin_capture();
    assert_eq!(app.st.capture, CaptureState::Armed);
    // 1st Esc cancels the capture and stays in full screen, 2nd Esc leaves it
    app.st.dispatch_key(egui::Key::Escape, false, false, false);
    assert_eq!(app.st.capture, CaptureState::Idle);
    assert!(app.st.fullscreen);
    app.st.dispatch_key(egui::Key::Escape, false, false, false);
    assert!(!app.st.fullscreen);
    // opening settings leaves full screen (settings live in the normal window)
    app.st.enter_fullscreen();
    app.st.run_action(Action::OpenSettings);
    assert!(!app.st.fullscreen && app.st.settings_open);
    // playback hotkeys keep working in full screen
    app.st.settings_open = false;
    app.st.enter_fullscreen();
    app.st.dispatch_key(egui::Key::ArrowRight, false, false, false);
    app.st.dispatch_key(egui::Key::F, false, false, false);
    assert_eq!(app.st.flags.items.len(), 1, "F adds a flag in full screen");
    app.st.dispatch_key(egui::Key::S, false, false, false);
    assert_eq!(app.st.capture, CaptureState::Armed, "S arms capture in full screen");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fullscreen_needs_a_video() {
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, None, None);
    app.st.toggle_fullscreen();
    assert!(!app.st.fullscreen);
}

/// Box the burned-in stamp of the shot `id` may touch (recomputed from the stamp text of that frame).
fn stamp_box_of(app: &FrameStepApp, id: &str, crop: CropRect) -> [u32; 4] {
    let e = app.st.shots.iter().find(|s| s.meta.id == id).unwrap();
    let text = framestep::shots::stamp_text(&app.st.settings.stamp.template, &e.meta.video, e.meta.second, e.meta.frame_in_second);
    let ann = framestep::state_shots::default_stamp(1, text, crop.w, crop.h, &app.st.settings.stamp);
    framestep::state_shots::stamp_box(&ann, crop.w, crop.h)
}

/// Region of an RGBA frame, extracted independently of `crop_frame`.
fn region(rgba: &[u8], fw: u32, c: CropRect) -> Vec<u8> {
    let mut v = vec![];
    for y in c.y..c.y + c.h {
        let start = ((y * fw + c.x) * 4) as usize;
        v.extend_from_slice(&rgba[start..start + (c.w * 4) as usize]);
    }
    v
}

#[test]
fn capture_through_a_zoomed_and_panned_view_is_byte_identical_to_the_native_region() {
    let (mut app, dir) = open_app("zoomcap", 77);
    // captures are cut from the exact conversion of the frame (v0.3): compare against that one
    assert!(app.st.player.as_mut().unwrap().ensure_accurate(std::time::Duration::from_secs(5)));
    let frame = app.st.player.as_ref().unwrap().shown.clone().unwrap();
    let (fw, fh) = (frame.width, frame.height);
    for (pane, zoom_at, factor, pan) in [
        (Rect::from_min_size(pos2(306.0, 124.0), vec2(836.0, 470.0)), pos2(500.0, 300.0), 5.0, vec2(-40.0, 25.0)), // windowed
        (Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0)), pos2(900.0, 500.0), 9.0, vec2(60.0, -80.0)),     // full screen
        (Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0)), pos2(10.0, 10.0), 1.0, vec2(0.0, 0.0)),          // full screen, fit (letterboxed)
    ] {
        let mut v = ViewTransform::default();
        v.zoom_at(zoom_at, factor, pane, fw as f32, fh as f32);
        v.pan_by(pan, pane, fw as f32, fh as f32);
        let r = v.image_rect(pane, fw as f32, fh as f32);
        // a drag rectangle in the middle of the visible part of the pane
        let sel = Rect::from_center_size(pane.center() + vec2(7.0, -3.0), vec2(173.0, 91.0)).intersect(r.intersect(pane));
        let crop = crop_from_screen_rect(r, fw, fh, sel).expect("selection overlaps the frame");
        // the mapping must agree with the inverse transform of the selection's corners (within rounding outward)
        let tl = v.screen_to_image(sel.min, pane, fw as f32, fh as f32);
        assert!((crop.x as f32 - tl[0]).abs() <= 1.0 && (crop.y as f32 - tl[1]).abs() <= 1.0, "{crop:?} vs {tl:?}");
        let idx = app.st.capture_crop(crop, 0.0).unwrap();
        let id = app.st.shots[idx].meta.id.clone();
        let proj = app.st.project.clone().unwrap();
        let img = proj.load_shot_image(&id).unwrap();
        assert_eq!(img.dimensions(), (crop.w, crop.h), "no scaling, whatever the zoom");
        // v0.3: the stamp is burned into the PNG; every pixel outside its box is the video's pixel, byte for byte
        let native = region(&frame.rgba, fw, crop);
        let sb = stamp_box_of(&app, &id, crop);
        for y in 0..crop.h {
            for x in 0..crop.w {
                let i = ((y * crop.w + x) * 4) as usize;
                if x >= sb[0] && x < sb[2] && y >= sb[1] && y < sb[3] {
                    continue;
                }
                assert_eq!(&img.as_raw()[i..i + 4], &native[i..i + 4], "pixel ({x},{y}) differs for view {v:?}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shot_view_zoom_resets_when_switching_screenshots() {
    let (mut app, dir) = open_app("shotview", 20);
    app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 48 }, 0.0).unwrap();
    app.st.capture_crop(CropRect { x: 10, y: 10, w: 64, h: 48 }, 0.0).unwrap();
    let pane = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 500.0));
    app.st.shot_view.zoom_at(pos2(300.0, 200.0), 5.0, pane, 64.0, 48.0);
    assert!(app.st.shot_view.is_zoomed());
    app.st.select_shot(0);
    assert!(!app.st.shot_view.is_zoomed(), "a different screenshot opens at fit");
    // the active view for Num0 in screenshot mode is the shot view
    app.st.focus_mode = FocusMode::ScreenshotOnly;
    app.st.shot_view.zoom_at(pos2(300.0, 200.0), 5.0, pane, 64.0, 48.0);
    assert!(app.st.active_view_zoomed());
    app.st.run_action(Action::ResetZoom);
    assert!(!app.st.shot_view.is_zoomed());
    let _ = default_layout();
    let _ = std::fs::remove_dir_all(&dir);
}
