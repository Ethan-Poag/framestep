//! Key handling of full screen through a real UI pass (`FrameStepApp::run_ui`) with synthetic key events:
//! F11 / Esc must toggle the state AND send `ViewportCommand::Fullscreen(..)` to the window.

use egui::{Event, Key, Modifiers, RawInput, ViewportCommand, ViewportId};
use framestep::app::FrameStepApp;
use framestep::state_shots::CaptureState;
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Rig {
    ctx: egui::Context,
    app: FrameStepApp,
    t: f64,
    dir: PathBuf,
}

fn rig(tag: &str) -> Rig {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("framestep-keys-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = root.join("testdata/cfr30_gop12_bframes.mp4");
    if !src.exists() {
        assert!(std::process::Command::new("bash").arg(root.join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    let video = dir.join("clip.mp4");
    std::fs::copy(src, &video).unwrap();
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, Some(video), Some(5));
    let t0 = Instant::now();
    while !(app.st.player.as_ref().unwrap().ready() && app.st.player.as_ref().unwrap().shown.is_some()) {
        app.st.player.as_mut().unwrap().tick();
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
    }
    app.st.welcome_open = false; // the first-run guide would otherwise take the Esc key first
    let mut r = Rig { ctx, app, t: 1.0, dir };
    r.frame(vec![]); // settle
    r
}

impl Rig {
    /// Run one UI pass with these events; returns the window commands that were sent.
    fn frame(&mut self, events: Vec<Event>) -> Vec<ViewportCommand> {
        self.t += 0.05;
        let raw = RawInput { time: Some(self.t), events, screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 820.0))), ..Default::default() };
        let app = &mut self.app;
        let out = self.ctx.run_ui(raw, |ui| app.run_ui(ui));
        out.viewport_output.get(&ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
    }

    fn press(&mut self, key: Key, repeat: bool) -> Vec<ViewportCommand> {
        let down = Event::Key { key, physical_key: Some(key), pressed: true, repeat, modifiers: Modifiers::NONE };
        let mut cmds = self.frame(vec![down]);
        let up = Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: Modifiers::NONE };
        cmds.extend(self.frame(vec![up]));
        cmds
    }
}

fn has(cmds: &[ViewportCommand], on: bool) -> bool {
    cmds.iter().any(|c| matches!(c, ViewportCommand::Fullscreen(v) if *v == on))
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn f11_enters_and_leaves_full_screen_and_tells_the_window() {
    let mut r = rig("f11");
    assert!(!r.app.st.fullscreen);
    let c = r.press(Key::F11, false);
    assert!(r.app.st.fullscreen, "F11 from windowed enters full screen");
    assert!(has(&c, true), "Fullscreen(true) must be sent to the window: {c:?}");
    let c = r.press(Key::F11, false);
    assert!(!r.app.st.fullscreen, "F11 again leaves");
    assert!(has(&c, false), "Fullscreen(false) must be sent: {c:?}");
}

#[test]
fn escape_leaves_full_screen_and_tells_the_window() {
    let mut r = rig("esc");
    r.press(Key::F11, false);
    assert!(r.app.st.fullscreen);
    let c = r.press(Key::Escape, false);
    assert!(!r.app.st.fullscreen, "Esc leaves full screen");
    assert!(has(&c, false), "Fullscreen(false) must be sent on Esc: {c:?}");
    // Esc in the normal window does not send any full-screen command
    let c = r.press(Key::Escape, false);
    assert!(!c.iter().any(|c| matches!(c, ViewportCommand::Fullscreen(_))));
}

#[test]
fn held_key_auto_repeat_does_not_flicker_full_screen() {
    let mut r = rig("repeat");
    // OS auto-repeat of a held F11: first press toggles, repeats are ignored
    let c = r.frame(vec![Event::Key { key: Key::F11, physical_key: Some(Key::F11), pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    assert!(has(&c, true));
    for _ in 0..5 {
        r.frame(vec![Event::Key { key: Key::F11, physical_key: Some(Key::F11), pressed: true, repeat: true, modifiers: Modifiers::NONE }]);
    }
    assert!(r.app.st.fullscreen, "repeats must not toggle back out");
    // and a held Esc leaves exactly once (does not matter further)
    r.press(Key::Escape, false);
    assert!(!r.app.st.fullscreen);
    // frame stepping still auto-repeats
    let before = r.app.st.player.as_ref().unwrap().cur;
    r.frame(vec![Event::Key { key: Key::ArrowRight, physical_key: Some(Key::ArrowRight), pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    for _ in 0..3 {
        r.frame(vec![Event::Key { key: Key::ArrowRight, physical_key: Some(Key::ArrowRight), pressed: true, repeat: true, modifiers: Modifiers::NONE }]);
    }
    assert_eq!(r.app.st.player.as_ref().unwrap().cur, before + 4, "arrow repeat steps frames");
}

#[test]
fn escape_precedence_capture_then_full_screen_then_settings() {
    let mut r = rig("prec");
    r.press(Key::F11, false);
    r.app.st.begin_capture();
    assert_eq!(r.app.st.capture, CaptureState::Armed);
    // 1st Esc: cancel the capture only
    let c = r.press(Key::Escape, false);
    assert_eq!(r.app.st.capture, CaptureState::Idle);
    assert!(r.app.st.fullscreen && !has(&c, false), "still full screen after cancelling capture");
    // 2nd Esc: leave full screen
    let c = r.press(Key::Escape, false);
    assert!(!r.app.st.fullscreen && has(&c, false));
    // settings open in the normal window: Esc closes them (and does nothing to full screen)
    r.app.st.settings_open = true;
    r.press(Key::Escape, false);
    assert!(!r.app.st.settings_open);
}

#[test]
fn f11_works_after_leaving_with_the_overlay_button_path_and_double_click_path() {
    let mut r = rig("paths");
    r.app.st.enter_fullscreen(); // what the toolbar button / double-click call
    let c = r.frame(vec![]);
    assert!(has(&c, true), "state changed outside a key press still reaches the window: {c:?}");
    r.app.st.exit_fullscreen(); // overlay "Exit full screen" button
    let c = r.frame(vec![]);
    assert!(has(&c, false));
    // F11 afterwards enters again
    let c = r.press(Key::F11, false);
    assert!(has(&c, true) && r.app.st.fullscreen);
}

#[test]
fn typing_in_a_text_field_does_not_flip_screenshots_or_step_frames() {
    use framestep::app::FocusMode;
    use framestep::shots::CropRect;
    let mut r = rig("text");
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 40, h: 30 }, 0.0).unwrap();
    r.app.st.capture_crop(CropRect { x: 5, y: 5, w: 40, h: 30 }, 0.0).unwrap();
    r.app.st.set_focus_mode(FocusMode::ScreenshotOnly);
    r.app.st.select_shot(0);
    // open the flag label editor: its text box takes keyboard focus
    let id = r.app.st.add_flag_here("").unwrap();
    r.app.st.flag_editing = Some(id);
    r.app.st.flag_edit_focus = true;
    for _ in 0..4 {
        r.frame(vec![]);
    }
    assert!(r.ctx.egui_wants_keyboard_input(), "the label field has focus");
    let frame_before = r.app.st.player.as_ref().unwrap().cur;
    r.press(Key::ArrowRight, false);
    r.press(Key::ArrowLeft, false);
    r.press(Key::ArrowDown, false);
    assert_eq!(r.app.st.selected, Some(0), "arrows move the text cursor, not the screenshot selection");
    assert_eq!(r.app.st.player.as_ref().unwrap().cur, frame_before, "nor the video frame");
}

#[test]
fn question_mark_key_opens_the_help_even_with_shift() {
    let mut r = rig("help");
    assert!(!r.app.st.welcome_open);
    let tap = |r: &mut Rig, shift: bool| {
        let m = Modifiers { shift, ..Modifiers::NONE };
        r.frame(vec![Event::Key { key: Key::Questionmark, physical_key: Some(Key::Questionmark), pressed: true, repeat: false, modifiers: m }]);
        r.frame(vec![Event::Key { key: Key::Questionmark, physical_key: Some(Key::Questionmark), pressed: false, repeat: false, modifiers: m }]);
    };
    tap(&mut r, true);
    assert!(r.app.st.welcome_open, "Shift+/ typed as ? opens the guide");
    r.press(Key::Escape, false);
    assert!(!r.app.st.welcome_open, "Esc closes it");
    tap(&mut r, false);
    assert!(r.app.st.welcome_open, "also when the layout reports ? without Shift");
    tap(&mut r, true);
    assert!(!r.app.st.welcome_open, "the same key toggles it closed");
}
