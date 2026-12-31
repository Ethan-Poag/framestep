//! v0.1.3 additions: free-ratio export, welcome dialog, arrow-key routing, after-capture behaviour.

use framestep::app::{FocusMode, FrameStepApp, PaneFocus};
use framestep::export::{describe, file_suffix, plan_free, png_metadata, source_index};
use framestep::hotkeys::{Action, KeyBinding};
use framestep::render::render_export;
use framestep::settings::{AfterCapture, ExportMode, LockAxis, RatioMode, Settings};
use framestep::shots::CropRect;
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BORDER: [u8; 4] = [24, 24, 24, 255];

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("framestep-v013b-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open_app_cfg(tag: &str, frame: usize, cfg: Option<&Path>) -> (FrameStepApp, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = tmpdir(tag);
    let src = root.join("testdata/ntsc2997_opengop.mp4");
    if !src.exists() {
        assert!(std::process::Command::new("bash").arg(root.join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    let video = dir.join("clip.mp4");
    std::fs::copy(src, &video).unwrap();
    let ctx = egui::Context::default();
    let mut app = match cfg {
        Some(c) => FrameStepApp::new_with_settings_dir(&ctx, Some(video), Some(frame), c.to_path_buf()),
        None => FrameStepApp::new_for_test(&ctx, Some(video), Some(frame)),
    };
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

fn open_app(tag: &str, frame: usize) -> (FrameStepApp, PathBuf) {
    open_app_cfg(tag, frame, None)
}

fn noise(w: u32, h: u32) -> RgbaImage {
    let mut x: u32 = 0xC0FF_EE11;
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

// ------------------------------------------------------------------ A. free ratio

#[test]
fn free_ratio_locked_height_integer_fit_pads_only_vertically() {
    let p = plan_free(83, 51, ExportMode::IntegerFit, LockAxis::Height, 1080);
    assert_eq!(p.factor, Some(21)); // 1080 / 51 = 21.17
    assert_eq!((p.img_w, p.img_h), (1743, 1071));
    assert_eq!((p.out_w, p.out_h), (1743, 1080), "height exactly 1080, width follows the crop");
    assert_eq!((p.img_x, p.img_y), (0, 4), "no horizontal padding; (1080-1071)/2 vertically");
    // crop that divides the locked side exactly: no padding at all
    let p = plan_free(40, 54, ExportMode::IntegerFit, LockAxis::Height, 1080);
    assert_eq!((p.factor, p.out_w, p.out_h, p.img_y), (Some(20), 800, 1080, 0));
}

#[test]
fn free_ratio_locked_width_integer_fit_pads_only_horizontally() {
    let p = plan_free(83, 51, ExportMode::IntegerFit, LockAxis::Width, 1000);
    assert_eq!(p.factor, Some(12)); // 1000 / 83 = 12.05
    assert_eq!((p.img_w, p.img_h), (996, 612));
    assert_eq!((p.out_w, p.out_h), (1000, 612), "width exactly 1000, height follows the crop");
    assert_eq!((p.img_x, p.img_y), (2, 0));
    // portrait crop, width locked
    let p = plan_free(30, 200, ExportMode::IntegerFit, LockAxis::Width, 1920);
    assert_eq!((p.factor, p.out_w, p.out_h), (Some(64), 1920, 12800));
}

#[test]
fn free_ratio_fill_exactly_has_the_exact_locked_side_and_no_padding() {
    let p = plan_free(83, 51, ExportMode::FillExactly, LockAxis::Height, 1080);
    assert_eq!((p.out_h, p.img_h, p.img_y, p.img_x), (1080, 1080, 0, 0));
    assert_eq!(p.out_w, p.img_w);
    assert_eq!(p.img_w, (83.0f64 * 1080.0 / 51.0).round() as u32);
    assert!(p.factor.is_none());
    let p = plan_free(83, 51, ExportMode::FillExactly, LockAxis::Width, 1000);
    assert_eq!((p.out_w, p.img_w, p.img_x, p.img_y), (1000, 1000, 0, 0));
    assert_eq!(p.out_h, (51.0f64 * 1000.0 / 83.0).round() as u32);
}

#[test]
fn free_ratio_never_downscales_and_native_stays_native() {
    for lock in [LockAxis::Width, LockAxis::Height] {
        let (cw, ch) = (480, 270);
        let px = if lock == LockAxis::Width { 400 } else { 200 };
        for mode in [ExportMode::IntegerFit, ExportMode::FillExactly] {
            let p = plan_free(cw, ch, mode, lock, px);
            assert!(p.native_fallback && p.mode == ExportMode::Native, "{lock:?} {mode:?}");
            assert_eq!((p.out_w, p.out_h), (cw, ch));
            assert!(describe(&p).contains("larger than output size"));
            assert_eq!(file_suffix(&p), "");
        }
    }
    let p = plan_free(83, 51, ExportMode::Native, LockAxis::Height, 1080);
    assert_eq!((p.out_w, p.out_h, p.native_fallback), (83, 51, false));
    // equal to the target: factor 1, still fine
    let p = plan_free(83, 1080, ExportMode::IntegerFit, LockAxis::Height, 1080);
    assert_eq!((p.factor, p.out_w, p.out_h), (Some(1), 83, 1080));
}

#[test]
fn free_ratio_replication_is_byte_exact_and_padding_is_border_only_on_the_locked_axis() {
    for (cw, ch, lock, px) in [(83u32, 51u32, LockAxis::Height, 1080u32), (83, 51, LockAxis::Width, 1000), (7, 9, LockAxis::Height, 100), (25, 300, LockAxis::Width, 77)] {
        let base = noise(cw, ch);
        let p = plan_free(cw, ch, ExportMode::IntegerFit, lock, px);
        let out = render_export(&base, &[], &p, BORDER);
        assert_eq!((out.width(), out.height()), (p.out_w, p.out_h));
        let locked = if lock == LockAxis::Width { out.width() } else { out.height() };
        assert_eq!(locked, px, "{cw}x{ch} {lock:?}");
        let f = p.factor.unwrap();
        for y in 0..out.height() {
            for x in 0..out.width() {
                let inside = x >= p.img_x && x < p.img_x + p.img_w && y >= p.img_y && y < p.img_y + p.img_h;
                if inside {
                    assert_eq!(out.get_pixel(x, y), base.get_pixel((x - p.img_x) / f, (y - p.img_y) / f));
                } else {
                    assert_eq!(out.get_pixel(x, y).0, BORDER);
                    // padding exists only along the locked axis
                    if lock == LockAxis::Height {
                        assert!(y < p.img_y || y >= p.img_y + p.img_h, "unexpected horizontal padding at ({x},{y})");
                    } else {
                        assert!(x < p.img_x || x >= p.img_x + p.img_w, "unexpected vertical padding at ({x},{y})");
                    }
                }
            }
        }
    }
}

#[test]
fn free_ratio_fill_exactly_uses_only_mapped_native_pixels() {
    for (cw, ch, lock, px) in [(83u32, 51u32, LockAxis::Height, 1080u32), (83, 51, LockAxis::Width, 1000), (7, 9, LockAxis::Width, 100)] {
        let base = noise(cw, ch);
        let p = plan_free(cw, ch, ExportMode::FillExactly, lock, px);
        let out = render_export(&base, &[], &p, BORDER);
        assert_eq!((out.width(), out.height()), (p.out_w, p.out_h));
        for y in 0..out.height() {
            for x in 0..out.width() {
                assert_eq!(out.get_pixel(x, y), base.get_pixel(source_index(x, p.img_w, cw), source_index(y, p.img_h, ch)));
            }
        }
    }
}

#[test]
fn free_ratio_metadata_and_file_names_record_mode_scale_and_factor() {
    let p = plan_free(83, 51, ExportMode::IntegerFit, LockAxis::Height, 1080);
    assert_eq!(file_suffix(&p), "_free-h1080_x21_1743x1080");
    let m = png_metadata(&p, BORDER, &[]);
    let get = |k: &str| m.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
    assert_eq!(get("FrameStep.RatioMode"), "free (height locked to 1080)");
    assert_eq!(get("FrameStep.ScaleMode"), "integer-fit");
    assert_eq!(get("FrameStep.Scale"), "21");
    assert_eq!(get("FrameStep.OutputSize"), "1743x1080");
    assert_eq!(get("FrameStep.CanvasOffset"), "0,4");
    let p = plan_free(83, 51, ExportMode::FillExactly, LockAxis::Width, 1000);
    assert!(file_suffix(&p).starts_with("_free-w1000_fill12.0"));
    let m = png_metadata(&p, BORDER, &[]);
    assert!(m.iter().any(|(k, v)| k == "FrameStep.RatioMode" && v == "free (width locked to 1000)"));
    // fixed ratio is recorded as fixed
    let f = framestep::export::plan(83, 51, ExportMode::IntegerFit, 1920, 1080);
    assert!(png_metadata(&f, BORDER, &[]).iter().any(|(k, v)| k == "FrameStep.RatioMode" && v == "fixed"));
}

#[test]
fn free_ratio_export_through_the_app_uses_the_settings() {
    let (mut app, dir) = open_app("freeapp", 40);
    app.st.settings.export.mode = ExportMode::IntegerFit;
    app.st.settings.export.ratio = RatioMode::Free;
    app.st.settings.export.free_lock = LockAxis::Height;
    app.st.settings.export.free_px = 1080;
    let idx = app.st.capture_crop(CropRect { x: 100, y: 50, w: 83, h: 51 }, 0.0).unwrap();
    let out_dir = app.st.export_dir().unwrap();
    let png = app.st.export_shot(idx, false, &out_dir).unwrap();
    assert!(png.file_name().unwrap().to_string_lossy().ends_with("_free-h1080_x21_1743x1080.png"), "{png:?}");
    let img = image::open(&png).unwrap();
    assert_eq!((img.width(), img.height()), (1743, 1080));
    assert!(describe(&app.st.export_plan(idx)).contains("padded only along the height"));
    // JPG too, and the native clean crop is untouched
    let jpg = app.st.export_shot(idx, true, &out_dir).unwrap();
    assert!(jpg.file_name().unwrap().to_string_lossy().ends_with("_free-h1080_x21_1743x1080.jpg"));
    let nat = app.st.project.as_ref().unwrap().load_shot_image(&app.st.shots[idx].meta.id).unwrap();
    assert_eq!((nat.width(), nat.height()), (83, 51));
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ B. welcome dialog

#[test]
fn welcome_shows_on_first_launch_and_not_after_dont_show_again() {
    let cfg = tmpdir("welcome-cfg");
    let vdir = tmpdir("welcome-v");
    let ctx = egui::Context::default();
    // first launch: nothing saved yet
    let app = FrameStepApp::new_with_settings_dir(&ctx, None, None, cfg.clone());
    assert!(Settings::default().show_welcome);
    assert!(app.st.welcome_open, "welcome is shown on first launch");
    drop(app);
    // closing it WITHOUT ticking the box keeps showing it next time
    let mut app = FrameStepApp::new_with_settings_dir(&ctx, None, None, cfg.clone());
    app.st.welcome_open = false;
    app.save_all();
    drop(app);
    let mut app = FrameStepApp::new_with_settings_dir(&ctx, None, None, cfg.clone());
    assert!(app.st.welcome_open, "still shown because 'Don't show this again' was not ticked");
    // tick "Don't show this again" (what the checkbox does) and restart
    app.st.settings.show_welcome = false;
    app.st.welcome_open = false;
    app.save_all();
    drop(app);
    let mut app = FrameStepApp::new_with_settings_dir(&ctx, None, None, cfg.clone());
    assert!(!app.st.welcome_open, "not shown again after restart");
    // reopenable any time through the action (the ? key / Help menu)
    app.st.run_action(Action::ShowHelp);
    assert!(app.st.welcome_open);
    app.st.run_action(Action::Cancel); // Esc closes it
    assert!(!app.st.welcome_open);
    app.st.run_action(Action::ShowHelp);
    app.st.run_action(Action::ShowHelp);
    assert!(!app.st.welcome_open, "toggles");
    // reopening does not switch the preference back on
    assert!(!app.st.settings.show_welcome);
    let _ = std::fs::remove_dir_all(&cfg);
    let _ = std::fs::remove_dir_all(&vdir);
}

#[test]
fn welcome_hotkey_table_and_guide_read_the_live_bindings() {
    use framestep::ui::welcome::{guide, key_text};
    let (mut app, dir) = open_app("welcome-keys", 3);
    assert_eq!(key_text(&app.st, Action::PlayPause), "Space");
    assert_eq!(key_text(&app.st, Action::ShowHelp), "?");
    assert_eq!(key_text(&app.st, Action::NextFlag), ".");
    for a in Action::ALL {
        assert!(!key_text(&app.st, a).is_empty(), "{a:?} has a displayed binding");
    }
    app.st.settings.hotkeys.bind(Action::PlayPause, KeyBinding::new(egui::Key::P), false).unwrap();
    app.st.settings.hotkeys.bind(Action::Capture, KeyBinding { key: egui::Key::K, ctrl: true, shift: false, alt: false }, false).unwrap();
    app.st.settings.hotkeys.unbind(Action::AddFlag);
    assert_eq!(key_text(&app.st, Action::PlayPause), "P");
    assert_eq!(key_text(&app.st, Action::AddFlag), "not set");
    let text: String = guide(&app.st).iter().flat_map(|(h, ps)| std::iter::once(h.to_string()).chain(ps.clone())).collect::<Vec<_>>().join("\n");
    assert!(text.contains("P plays and pauses"), "{text}");
    assert!(text.contains("Ctrl+K"), "rebound capture key appears in the guide");
    assert!(text.contains("not set"), "unbound keys are shown as not set");
    // all the topics the owner asked for are covered, in plain words
    for topic in ["Open a folder", "Step through", "Flag a moment", "capture a screenshot", "Draw on a screenshot", "stamp", ".framestep", "exports", "Full screen", "zoom", "Size of exported", "Free ratio", "After capture", "flip to the previous and next screenshot"] {
        assert!(text.to_lowercase().contains(&topic.to_lowercase()), "guide should mention '{topic}'");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ C. arrow keys follow the focused pane

fn arrow(app: &mut FrameStepApp, key: egui::Key) {
    app.st.dispatch_key(key, false, false, false);
}

fn wait_cur(app: &mut FrameStepApp, n: usize) {
    let t0 = Instant::now();
    loop {
        let p = app.st.player.as_mut().unwrap();
        p.tick();
        if p.shown.as_ref().map(|f| f.index) == Some(n) {
            return;
        }
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn arrows_step_frames_when_the_video_has_focus() {
    let (mut app, dir) = open_app("arrow-video", 20);
    for i in 0..3 {
        app.st.capture_crop(CropRect { x: i * 5, y: 0, w: 40, h: 30 }, 0.0).unwrap();
    }
    app.st.set_focus_mode(FocusMode::VideoOnly);
    assert_eq!(app.st.effective_pane_focus(), PaneFocus::Video);
    arrow(&mut app, egui::Key::ArrowRight);
    wait_cur(&mut app, 21);
    arrow(&mut app, egui::Key::ArrowLeft);
    arrow(&mut app, egui::Key::ArrowLeft);
    wait_cur(&mut app, 19);
    // video + screenshot pane, video half focused: still frames
    app.st.set_focus_mode(FocusMode::VideoAndShot);
    app.st.pane_focus = PaneFocus::Video;
    let sel = app.st.selected;
    arrow(&mut app, egui::Key::ArrowRight);
    wait_cur(&mut app, 20);
    assert_eq!(app.st.selected, sel, "screenshots untouched");
    // Up/Down mean nothing for the video
    arrow(&mut app, egui::Key::ArrowUp);
    arrow(&mut app, egui::Key::ArrowDown);
    assert_eq!(app.st.selected, sel);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn arrows_flip_screenshots_when_the_screenshots_have_focus() {
    let (mut app, dir) = open_app("arrow-shots", 20);
    for i in 0..4 {
        app.st.capture_crop(CropRect { x: i * 5, y: 0, w: 40, h: 30 }, 0.0).unwrap();
    }
    let frame = app.st.player.as_ref().unwrap().cur;
    // screenshot editor
    app.st.set_focus_mode(FocusMode::ScreenshotOnly);
    app.st.select_shot(3);
    assert_eq!(app.st.effective_pane_focus(), PaneFocus::Shots);
    arrow(&mut app, egui::Key::ArrowLeft);
    assert_eq!(app.st.selected, Some(2));
    arrow(&mut app, egui::Key::ArrowRight);
    arrow(&mut app, egui::Key::ArrowRight);
    assert_eq!(app.st.selected, Some(3), "clamped at the last screenshot");
    arrow(&mut app, egui::Key::ArrowUp);
    assert_eq!(app.st.selected, Some(2), "Up = previous");
    arrow(&mut app, egui::Key::ArrowDown);
    arrow(&mut app, egui::Key::ArrowDown);
    assert_eq!(app.st.selected, Some(3), "Down = next, clamped");
    for _ in 0..6 {
        arrow(&mut app, egui::Key::ArrowLeft);
    }
    assert_eq!(app.st.selected, Some(0), "clamped at the first");
    assert_eq!(app.st.player.as_ref().unwrap().cur, frame, "the video did not move");
    // tile grid
    app.st.set_focus_mode(FocusMode::TileGrid);
    arrow(&mut app, egui::Key::ArrowRight);
    arrow(&mut app, egui::Key::ArrowDown);
    assert_eq!(app.st.selected, Some(2));
    // video + screenshots with the screenshot half focused (clicked)
    app.st.set_focus_mode(FocusMode::VideoAndShot);
    app.st.pane_focus = PaneFocus::Shots;
    arrow(&mut app, egui::Key::ArrowLeft);
    assert_eq!(app.st.selected, Some(1));
    assert_eq!(app.st.player.as_ref().unwrap().cur, frame);
    // full screen is always the video
    app.st.enter_fullscreen();
    arrow(&mut app, egui::Key::ArrowRight);
    wait_cur(&mut app, 21);
    assert_eq!(app.st.selected, Some(1));
    app.st.exit_fullscreen();
    // Shift+arrow jumps 10 (clamped) and the keys are rebindable
    app.st.dispatch_key(egui::Key::ArrowLeft, false, true, false);
    assert_eq!(app.st.selected, Some(0));
    app.st.settings.hotkeys.bind(Action::NextShot, KeyBinding::new(egui::Key::N), false).unwrap();
    app.st.dispatch_key(egui::Key::N, false, false, false);
    assert_eq!(app.st.selected, Some(1));
    assert!(app.st.dispatch_key(egui::Key::ArrowDown, false, false, false).is_none(), "old Down binding no longer does anything");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_selected_annotation_does_not_change_what_the_arrows_do() {
    use framestep::annotations::Kind;
    let (mut app, dir) = open_app("arrow-sel", 20);
    app.st.capture_crop(CropRect { x: 0, y: 0, w: 60, h: 40 }, 0.0).unwrap();
    let idx = app.st.capture_crop(CropRect { x: 5, y: 0, w: 60, h: 40 }, 0.0).unwrap();
    app.st.set_focus_mode(FocusMode::ScreenshotOnly);
    app.st.add_annotation(idx, Kind::Rect { a: [5.0, 5.0], b: [30.0, 20.0] });
    assert!(app.st.editor.selected.is_some());
    let before = app.st.shots[idx].meta.annotations.clone();
    arrow(&mut app, egui::Key::ArrowLeft);
    assert_eq!(app.st.selected, Some(0), "arrows flip screenshots even with an annotation selected (arrows never nudge)");
    assert_eq!(app.st.shots[idx].meta.annotations, before, "the annotation was not moved");
    assert!(app.st.editor.selected.is_none(), "selection belongs to the previous screenshot");
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ D. after capture

#[test]
fn capture_stays_on_the_current_view_by_default_with_a_confirmation() {
    let (mut app, dir) = open_app("stay", 100);
    assert_eq!(app.st.settings.after_capture, AfterCapture::Stay);
    // from the plain video view
    app.st.set_focus_mode(FocusMode::VideoOnly);
    app.st.begin_capture();
    app.st.capture_crop(CropRect { x: 10, y: 10, w: 64, h: 48 }, 5.0).unwrap();
    assert_eq!(app.st.focus_mode, FocusMode::VideoOnly, "stays on the video");
    assert!(!app.st.auto_return.pending());
    let toast = app.st.toast.clone().unwrap().0;
    assert_eq!(toast, "Saved shot 3s frame10", "frame 100 at 29.97 fps");
    assert_eq!(app.st.shots.len(), 1);
    assert_eq!(app.st.selected, Some(0), "the new screenshot is the selected one");
    // from full screen: still full screen, same mode, toast shown
    app.st.toast = None;
    app.st.enter_fullscreen();
    app.st.capture_crop(CropRect { x: 20, y: 20, w: 64, h: 48 }, 6.0).unwrap();
    assert!(app.st.fullscreen);
    assert_eq!(app.st.focus_mode, FocusMode::VideoOnly, "capture in full screen does not switch the underlying view");
    assert!(app.st.toast.as_ref().unwrap().0.starts_with("Saved shot "));
    app.st.exit_fullscreen();
    assert_eq!(app.st.focus_mode, FocusMode::VideoOnly, "after leaving full screen we are still on the video");
    // video + last screenshot stays too
    app.st.set_focus_mode(FocusMode::VideoAndShot);
    app.st.capture_crop(CropRect { x: 30, y: 30, w: 64, h: 48 }, 7.0).unwrap();
    assert_eq!(app.st.focus_mode, FocusMode::VideoAndShot);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_screenshot_setting_restores_the_old_behaviour() {
    let (mut app, dir) = open_app("open", 100);
    app.st.settings.after_capture = AfterCapture::OpenScreenshot;
    app.st.capture_crop(CropRect { x: 10, y: 10, w: 64, h: 48 }, 5.0).unwrap();
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    assert!(app.st.auto_return.pending(), "auto-return timer runs in this mode");
    // also from full screen (shown after leaving, as before)
    app.st.set_focus_mode(FocusMode::VideoOnly);
    app.st.enter_fullscreen();
    app.st.capture_crop(CropRect { x: 20, y: 20, w: 64, h: 48 }, 6.0).unwrap();
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    // the setting persists
    app.st.mark_settings_dirty();
    app.save_all();
    let cfg = app.st.settings_dir.clone();
    assert_eq!(Settings::load_from(&cfg).after_capture, AfterCapture::OpenScreenshot);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn capture_never_changes_the_layout_in_any_view_unless_the_setting_says_so() {
    let (mut app, dir) = open_app("layout", 100);
    let crop = |i: u32| CropRect { x: 10 + i, y: 10, w: 64, h: 48 };
    let mut n = 0;
    for mode in [FocusMode::VideoOnly, FocusMode::VideoAndShot, FocusMode::TileGrid, FocusMode::ScreenshotOnly] {
        for fullscreen in [false, true] {
            if fullscreen && mode != FocusMode::VideoOnly && mode != FocusMode::TileGrid {
                continue;
            }
            app.st.exit_fullscreen();
            app.st.set_focus_mode(mode);
            if fullscreen {
                app.st.enter_fullscreen();
            }
            // the real flow: arm the capture (S), then finish the drag
            app.st.begin_capture();
            app.st.capture_crop(crop(n), 1.0 + n as f64).unwrap();
            n += 1;
            assert_eq!(app.st.focus_mode, mode, "layout changed by a capture started in {mode:?} (fullscreen={fullscreen})");
            assert_eq!(app.st.fullscreen, fullscreen, "full screen state changed");
            assert!(!app.st.auto_return.pending(), "no auto-return timer in keep-layout mode");
            assert_eq!(app.st.selected, Some(app.st.shots.len() - 1), "new screenshot is selected (shown in the screenshot pane / tile highlight)");
            assert!(app.st.toast.as_ref().unwrap().0.starts_with("Saved shot "), "confirmation toast");
            // arming and cancelling also leaves the layout alone
            app.st.begin_capture();
            app.st.cancel_capture();
            assert_eq!(app.st.focus_mode, mode, "cancelled capture changed the layout");
        }
    }
    // an explicit view change while armed wins over restoring the old layout
    app.st.exit_fullscreen();
    app.st.set_focus_mode(FocusMode::TileGrid);
    app.st.begin_capture();
    app.st.set_focus_mode(FocusMode::VideoOnly);
    app.st.capture_crop(crop(99), 50.0).unwrap();
    assert_eq!(app.st.focus_mode, FocusMode::VideoOnly);
    // the old behaviour only when the setting asks for it
    app.st.settings.after_capture = AfterCapture::OpenScreenshot;
    for mode in [FocusMode::VideoOnly, FocusMode::VideoAndShot, FocusMode::TileGrid] {
        app.st.set_focus_mode(mode);
        app.st.begin_capture();
        app.st.capture_crop(crop(100), 60.0).unwrap();
        assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly, "switch-to-screenshot setting from {mode:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
