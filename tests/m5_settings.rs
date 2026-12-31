//! Milestone 5: settings persistence and their effect on behaviour, hotkey dispatch and layout persistence.

use egui_dock::{DockState, NodeIndex};
use framestep::app::{FocusMode, FrameStepApp};
use framestep::hotkeys::{Action, KeyBinding};
use framestep::settings::{Corner, Settings, Theme};
use framestep::shots::CropRect;
use framestep::state_shots::CaptureState;
use framestep::ui::{default_layout, Tab};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("framestep-m5-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn video_in(dir: &Path, name: &str) -> PathBuf {
    let src = root().join("testdata").join(name);
    if !src.exists() {
        assert!(std::process::Command::new("bash").arg(root().join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    let dst = dir.join(name);
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn wait_frame(app: &mut FrameStepApp, frame: usize) {
    let t0 = Instant::now();
    loop {
        let p = app.st.player.as_mut().unwrap();
        p.tick();
        if p.ready() && p.shown.as_ref().map(|f| f.index) == Some(frame) {
            return;
        }
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn app_at(cfg: &Path, video: Option<&Path>, frame: usize) -> FrameStepApp {
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_with_settings_dir(&ctx, video.map(|v| v.to_path_buf()), Some(frame), cfg.to_path_buf());
    if video.is_some() {
        wait_frame(&mut app, frame);
    }
    app
}

#[test]
fn settings_persist_between_runs() {
    let cfg = tmpdir("persist-cfg");
    let mut app = app_at(&cfg, None, 0);
    {
        let s = &mut app.st.settings;
        s.theme = Theme::Light;
        s.ui_scale = 1.25;
        s.audio_default = false;
        s.auto_return_secs = 5.0;
        s.stamp.template = "{file} / {time} / {frame}".into();
        s.stamp.corner = Corner::BottomRight;
        s.export.jpeg = true;
        s.export.jpeg_quality = 60;
        s.annotation.width = 11.0;
        s.hotkeys.bind(Action::Capture, KeyBinding::new(egui::Key::C), false).unwrap();
    }
    app.st.mark_settings_dirty();
    app.st.update_timers(100.0); // debounce elapsed -> written without an explicit save
    assert!(Settings::path_in(&cfg).exists(), "settings are auto-saved shortly after a change");
    let want = app.st.settings.clone();
    drop(app);
    let app2 = app_at(&cfg, None, 0);
    assert_eq!(app2.st.settings, want);
    assert_eq!(app2.st.editor.width, 11.0, "editor defaults come from settings");
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn last_folder_is_remembered() {
    let cfg = tmpdir("lastfolder-cfg");
    let videos = tmpdir("lastfolder-videos");
    let sub = videos.join("trip2");
    std::fs::create_dir_all(&sub).unwrap();
    let mut app = app_at(&cfg, None, 0);
    app.st.browser.navigate(sub.clone());
    app.st.update_timers(1.0);
    app.save_all();
    drop(app);
    let app2 = app_at(&cfg, None, 0);
    assert_eq!(app2.st.browser.dir, framestep::clean_canonical(&sub), "starts in the last used folder");
    // an explicit command line folder still wins
    let ctx = egui::Context::default();
    let app3 = FrameStepApp::new_with_settings_dir(&ctx, Some(videos.clone()), None, cfg.clone());
    assert_eq!(app3.st.browser.dir, framestep::clean_canonical(&videos));
    let _ = std::fs::remove_dir_all(&cfg);
    let _ = std::fs::remove_dir_all(&videos);
}

#[test]
fn stamp_settings_drive_new_screenshots() {
    let cfg = tmpdir("stamp-cfg");
    let vdir = tmpdir("stamp-video");
    let video = video_in(&vdir, "cfr30_gop12_bframes.mp4");
    let mut app = app_at(&cfg, Some(&video), 100);
    app.st.settings.stamp.template = "{filename} >> {time} #{frame}".into();
    app.st.settings.stamp.corner = Corner::BottomRight;
    app.st.settings.stamp.font_size = 8.0; // unitless text size: 8 % of the shorter side
    app.st.settings.stamp.margin = 4.0; // percent of the shorter side
    app.st.settings.stamp.color = [255, 255, 0, 255];
    app.st.settings.stamp.background = false;
    let idx = app.st.capture_crop_v02_style(CropRect { x: 0, y: 0, w: 400, h: 240 }, 0.0).unwrap();
    let st = app.st.shots[idx].meta.annotations[0].clone();
    match &st.kind {
        framestep::annotations::Kind::Text { pos, text, size, bg } => {
            assert_eq!(text, "cfr30_gop12_bframes.mp4 >> 3s #10");
            assert!((*size - 0.08).abs() < 1e-6, "font size is a fraction of the shorter side: {size}");
            assert!(bg.is_none());
            let b = st.bounds(240.0);
            assert!((b[2] - (400.0 - 9.6)).abs() < 1.5, "right edge at width - margin, got {}", b[2]);
            assert!((b[3] - (240.0 - 9.6)).abs() < 1.5, "bottom edge at height - margin, got {}", b[3]);
            assert!(pos[0] > 20.0 && pos[1] > 150.0, "bottom-right placement: {pos:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(st.color, [255, 255, 0, 255]);
    // the shot's id/filename stays <stem>_<time>_frame<n> regardless of the stamp template
    assert_eq!(app.st.shots[idx].meta.id, "cfr30_gop12_bframes_3s_frame10");
    let _ = std::fs::remove_dir_all(&cfg);
    let _ = std::fs::remove_dir_all(&vdir);
}

#[test]
fn auto_return_timer_setting() {
    let cfg = tmpdir("auto-cfg");
    let vdir = tmpdir("auto-video");
    let video = video_in(&vdir, "cfr30_gop12_bframes.mp4");
    let mut app = app_at(&cfg, Some(&video), 20);
    app.st.settings.auto_return_secs = 5.0;
    app.st.settings.after_capture = framestep::settings::AfterCapture::OpenScreenshot;
    app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 64 }, 100.0).unwrap();
    app.st.update_timers(104.0);
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly);
    app.st.update_timers(105.5);
    assert_eq!(app.st.focus_mode, FocusMode::TileGrid, "5 s timer");
    app.st.settings.auto_return_secs = 0.0; // disabled
    app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 64 }, 200.0).unwrap();
    assert!(!app.st.auto_return.pending());
    app.st.update_timers(10_000.0);
    assert_eq!(app.st.focus_mode, FocusMode::ScreenshotOnly, "0 = never return");
    let _ = std::fs::remove_dir_all(&cfg);
    let _ = std::fs::remove_dir_all(&vdir);
}

#[test]
fn export_settings_folder_format_and_quality() {
    let cfg = tmpdir("exp-cfg");
    let vdir = tmpdir("exp-video");
    let outdir = tmpdir("exp-out");
    let video = video_in(&vdir, "ntsc2997_opengop.mp4");
    let mut app = app_at(&cfg, Some(&video), 100);
    app.st.settings.export.mode = framestep::settings::ExportMode::Native; // these tests check native-size exports
    let idx = app.st.capture_crop_v02_style(CropRect { x: 0, y: 0, w: 400, h: 240 }, 0.0).unwrap();
    // default folder
    assert_eq!(app.st.export_dir().unwrap(), framestep::clean_canonical(&vdir).join(".framestep/exports"));
    // custom absolute folder + JPG quality via the hotkey action
    app.st.settings.export.folder = Some(outdir.display().to_string());
    app.st.settings.export.jpeg = true;
    app.st.settings.export.jpeg_quality = 95;
    app.st.run_action(Action::ExportShot);
    let hi = std::fs::metadata(outdir.join("ntsc2997_opengop_3s_frame10.jpg")).unwrap().len();
    app.st.settings.export.jpeg_quality = 20;
    app.st.run_action(Action::ExportShot);
    let lo = std::fs::metadata(outdir.join("ntsc2997_opengop_3s_frame10.jpg")).unwrap().len();
    assert!(lo < hi, "lower JPG quality gives a smaller file ({lo} < {hi})");
    // PNG default
    app.st.settings.export.jpeg = false;
    app.st.run_action(Action::ExportShot);
    assert!(outdir.join("ntsc2997_opengop_3s_frame10.png").exists());
    // relative folder is relative to the video folder
    app.st.settings.export.folder = Some("rel_out".into());
    let p = app.st.export_shot(idx, false, &app.st.export_dir().unwrap()).unwrap();
    assert!(p.starts_with(framestep::clean_canonical(&vdir).join("rel_out")));
    for d in [&cfg, &vdir, &outdir] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn audio_default_applies_when_opening_a_video() {
    let cfg = tmpdir("audio-cfg");
    let vdir = tmpdir("audio-video");
    let video = video_in(&vdir, "cfr30_gop12_bframes.mp4");
    let ctx = egui::Context::default();
    let mut s = Settings::default();
    s.audio_default = false;
    s.save_to(&cfg).unwrap();
    let app = FrameStepApp::new_with_settings_dir(&ctx, Some(video.clone()), None, cfg.clone());
    assert!(!app.st.player.as_ref().unwrap().audio_enabled);
    s.audio_default = true;
    s.save_to(&cfg).unwrap();
    let app = FrameStepApp::new_with_settings_dir(&ctx, Some(video), None, cfg.clone());
    assert!(app.st.player.as_ref().unwrap().audio_enabled);
    let _ = std::fs::remove_dir_all(&cfg);
    let _ = std::fs::remove_dir_all(&vdir);
}

#[test]
fn rebound_hotkeys_dispatch_to_the_new_actions() {
    let cfg = tmpdir("keys-cfg");
    let vdir = tmpdir("keys-video");
    let video = video_in(&vdir, "cfr30_gop12_bframes.mp4");
    let mut app = app_at(&cfg, Some(&video), 10);
    use egui::Key::*;
    // defaults
    assert_eq!(app.st.dispatch_key(ArrowRight, false, false, false), Some(Action::StepForward));
    wait_frame(&mut app, 11);
    assert_eq!(app.st.dispatch_key(ArrowRight, false, true, false), Some(Action::StepForward10));
    wait_frame(&mut app, 21);
    // rebind step-forward to D, free key; ArrowRight no longer does anything
    app.st.settings.hotkeys.bind(Action::StepForward, KeyBinding::new(D), false).unwrap();
    assert_eq!(app.st.dispatch_key(ArrowRight, false, false, false), None);
    assert_eq!(app.st.dispatch_key(D, false, false, false), Some(Action::StepForward));
    wait_frame(&mut app, 22);
    // conflict: AddFlag wanting D is refused until replace=true, which unbinds StepForward
    let err = app.st.settings.hotkeys.bind(Action::AddFlag, KeyBinding::new(D), false).unwrap_err();
    assert_eq!(err.with, Action::StepForward);
    app.st.settings.hotkeys.bind(Action::AddFlag, KeyBinding::new(D), true).unwrap();
    assert_eq!(app.st.dispatch_key(D, false, false, false), Some(Action::AddFlag));
    assert_eq!(app.st.flags.items.len(), 1);
    assert_eq!(app.st.settings.hotkeys.binding(Action::StepForward), None);
    // Capture on a custom chord
    app.st.settings.hotkeys.bind(Action::Capture, KeyBinding { key: K, ctrl: true, shift: false, alt: true }, false).unwrap();
    assert_eq!(app.st.dispatch_key(K, true, false, true), Some(Action::Capture));
    assert_eq!(app.st.capture, CaptureState::Armed);
    assert_eq!(app.st.dispatch_key(Escape, false, false, false), Some(Action::Cancel));
    assert_eq!(app.st.capture, CaptureState::Idle);
    // view switching hotkeys
    app.st.dispatch_key(Num4, false, false, false);
    assert_eq!(app.st.focus_mode, FocusMode::TileGrid);
    app.st.dispatch_key(Num1, false, false, false);
    assert_eq!(app.st.focus_mode, FocusMode::VideoOnly);
    // bindings survive a restart
    app.st.mark_settings_dirty();
    app.save_all();
    drop(app);
    let app2 = app_at(&cfg, Some(&video), 0);
    assert_eq!(app2.st.settings.hotkeys.binding(Action::AddFlag), Some(KeyBinding::new(D)));
    assert_eq!(app2.st.settings.hotkeys.binding(Action::StepForward), None);
    let _ = std::fs::remove_dir_all(&cfg);
    let _ = std::fs::remove_dir_all(&vdir);
}

#[test]
fn panel_layout_persists_and_bad_layouts_fall_back() {
    let cfg = tmpdir("layout-cfg");
    let mut app = app_at(&cfg, None, 0);
    // a different but valid arrangement: timeline on the left, everything else tabbed in the centre
    let mut d = DockState::new(vec![Tab::Focus, Tab::Browser, Tab::Tools, Tab::Flags]);
    d.main_surface_mut().split_left(NodeIndex::root(), 0.3, vec![Tab::Timeline]);
    let want = framestep::ui::layout_to_json(&d).unwrap();
    assert_ne!(want, framestep::ui::layout_to_json(&default_layout()).unwrap());
    app.set_dock(d);
    app.save_all();
    drop(app);
    let app2 = app_at(&cfg, None, 0);
    assert_eq!(framestep::ui::layout_to_json(app2.dock_state()).unwrap(), want, "layout restored");
    drop(app2);
    // a layout with a missing panel is rejected
    let mut s = Settings::load_from(&cfg);
    s.layout = Some(serde_json::to_value(DockState::new(vec![Tab::Focus])).unwrap());
    s.save_to(&cfg).unwrap();
    let app3 = app_at(&cfg, None, 0);
    assert_eq!(framestep::ui::layout_to_json(app3.dock_state()).unwrap(), framestep::ui::layout_to_json(&default_layout()).unwrap());
    // garbage layout too
    s.layout = Some(serde_json::json!({"nope": 1}));
    s.save_to(&cfg).unwrap();
    let app4 = app_at(&cfg, None, 0);
    assert_eq!(framestep::ui::layout_to_json(app4.dock_state()).unwrap(), framestep::ui::layout_to_json(&default_layout()).unwrap());
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn corrupt_settings_file_does_not_stop_the_app() {
    let cfg = tmpdir("bad-cfg");
    std::fs::write(Settings::path_in(&cfg), "{{{{ garbage").unwrap();
    let app = app_at(&cfg, None, 0);
    assert_eq!(app.st.settings, Settings::default());
    assert!(cfg.join("settings.json.bad").exists());
    let _ = std::fs::remove_dir_all(&cfg);
}
