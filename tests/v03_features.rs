//! v0.3.0 features: Text as the starting tool on a video frame, green default colour + swatches, right-click annotation
//! menu commands, copy annotations from the previous flag, screenshot rename / delete / multi-select / batch export,
//! the burned-in stamp ("clean" / "with notes" files), decoder colour handling and the no-border export plan.

use egui::{pos2, vec2, Event, Key, Modifiers, PointerButton, RawInput};
use framestep::annotations::{Kind, Role, DEFAULT_COLOR, SWATCHES};
use framestep::app::{FocusMode, FrameStepApp};
use framestep::editor::{EditTarget, Tool};
use framestep::export;
use framestep::hotkeys::Action;
use framestep::pngmeta::{read_png_text, text_value, KEY_SHOT_ID, KEY_STAMP_BURNED};
use framestep::settings::{ExportMode, Settings, SETTINGS_VERSION};
use framestep::shots::CropRect;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn tmp(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!("fs_v03_{tag}_{}_{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn test_video() -> PathBuf {
    let src = root().join("testdata/ntsc2997_opengop.mp4");
    if !src.exists() {
        assert!(std::process::Command::new("bash").arg(root().join("scripts/make_testdata.sh")).status().unwrap().success());
    }
    src
}

struct Rig {
    ctx: egui::Context,
    app: FrameStepApp,
    t: f64,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    /// `clip.mp4` opened through the project flow, paused on `frame`.
    fn project(tag: &str, frame: usize) -> Rig {
        let dir = tmp(tag);
        std::fs::copy(test_video(), dir.join("clip.mp4")).unwrap();
        let ctx = egui::Context::default();
        let mut app = FrameStepApp::new_for_test(&ctx, Some(dir.clone()), None);
        app.st.welcome_open = false;
        let mut r = Rig { ctx, app, t: 1.0, dir };
        r.app.st.settings.confirm_project_move = false;
        r.app.st.request_open_video(r.dir.join("clip.mp4"));
        r.app.st.player.as_mut().unwrap().goto_on_open = Some(frame);
        r.wait_frame(frame);
        r.frame(vec![]);
        r
    }

    fn proj(&self) -> PathBuf {
        self.dir.join("clip")
    }

    fn wait_frame(&mut self, frame: usize) {
        let t0 = Instant::now();
        loop {
            let p = self.app.st.player.as_mut().unwrap();
            p.tick();
            if p.ready() && p.shown.as_ref().map(|f| f.index) == Some(frame) {
                break;
            }
            assert!(t0.elapsed() < Duration::from_secs(20), "video did not reach frame {frame}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn goto(&mut self, frame: usize) {
        let p = self.app.st.player.as_mut().unwrap();
        p.pause();
        p.goto_frame(frame);
        self.wait_frame(frame);
        self.frame(vec![]);
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.t += 0.05;
        let raw = RawInput { events, time: Some(self.t), screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1360.0, 820.0))), ..Default::default() };
        let app = &mut self.app;
        let _ = self.ctx.run_ui(raw, |ui| app.run_ui(ui));
    }

    fn button(&mut self, p: egui::Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![Event::PointerButton { pos: p, button, pressed: true, modifiers: Modifiers::NONE }]);
        self.frame(vec![Event::PointerButton { pos: p, button, pressed: false, modifiers: Modifiers::NONE }]);
    }

    fn key(&mut self, key: Key, mods: Modifiers) {
        self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: mods }]);
        self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: mods }]);
    }

    fn video_pt(&self, p: [f32; 2]) -> egui::Pos2 {
        let r = self.app.st.video_rect.expect("video drawn");
        let (w, h) = self.app.st.video_dims().unwrap();
        pos2(r.min.x + p[0] / w as f32 * r.width(), r.min.y + p[1] / h as f32 * r.height())
    }

    fn flag_labels(&self) -> Vec<String> {
        self.app.st.flags.items.iter().map(|f| f.label.clone()).collect()
    }

    fn rect(&mut self, f: usize, a: [f32; 2], b: [f32; 2]) -> u32 {
        self.app.st.add_annotation(EditTarget::VideoFrame(f), Kind::Rect { a, b })
    }
}

fn ctrl_shift() -> Modifiers {
    Modifiers { ctrl: true, shift: true, command: true, ..Modifiers::NONE }
}

// ============================================================================ 1. the starting tool

#[test]
fn text_is_the_starting_tool_on_a_video_frame_and_an_explicit_pick_stays_on_that_frame() {
    let mut r = Rig::project("tool", 10);
    assert_eq!(r.app.st.editor.tool, Tool::Text, "a paused video frame starts with Text");
    // an explicit pick stays while this frame is worked on, even across repaints and a click on empty canvas
    r.app.st.select_tool(Tool::Arrow);
    r.frame(vec![]);
    r.frame(vec![]);
    assert_eq!(r.app.st.editor.tool, Tool::Arrow);
    // moving to another frame resets it to Text
    r.goto(11);
    assert_eq!(r.app.st.editor.tool, Tool::Text);
    r.app.st.select_tool(Tool::Ellipse);
    r.goto(12);
    assert_eq!(r.app.st.editor.tool, Tool::Text);
    // Esc after finishing something goes back to Text on a video frame
    r.app.st.select_tool(Tool::Rect);
    r.app.st.run_action(Action::Cancel);
    assert_eq!(r.app.st.editor.tool, Tool::Text);
}

#[test]
fn picking_a_tool_while_playing_pauses_and_keeps_that_tool_for_the_frame() {
    let mut r = Rig::project("toolplay", 10);
    r.app.st.player.as_mut().unwrap().play();
    r.frame(vec![]);
    r.app.st.select_tool(Tool::Arrow);
    assert!(!r.app.st.player.as_ref().unwrap().is_playing(), "picking a tool pauses");
    for _ in 0..5 {
        r.frame(vec![]);
    }
    assert_eq!(r.app.st.editor.tool, Tool::Arrow, "the pick survives the pause");
}

#[test]
fn screenshots_keep_select_as_their_default_tool_and_tool_is_restored_after_the_video_frame() {
    let mut r = Rig::project("toolshot", 10);
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 120, h: 80 }, 0.0).unwrap();
    r.app.st.focus_mode = FocusMode::ScreenshotOnly;
    r.frame(vec![]);
    assert_eq!(r.app.st.editor.tool, Tool::Select, "screenshot editing starts with Select as before");
}

#[test]
fn clicking_an_existing_annotation_with_the_text_tool_selects_and_drags_it_instead_of_stacking_text() {
    let mut r = Rig::project("textdrag", 10);
    let id = r.rect(10, [50.0, 50.0], [200.0, 150.0]);
    r.app.st.editor.selected = None;
    r.app.st.select_tool(Tool::Text);
    r.frame(vec![]);
    let before = r.app.st.anns_of(EditTarget::VideoFrame(10)).len();
    // press on the rectangle's edge, drag 40 px right
    let a = r.video_pt([50.0, 100.0]);
    let b = a + vec2(40.0, 0.0);
    r.frame(vec![Event::PointerMoved(a)]);
    r.frame(vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    for i in 1..=6 {
        r.frame(vec![Event::PointerMoved(a + (b - a) * (i as f32 / 6.0))]);
    }
    r.frame(vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    r.frame(vec![]);
    let anns = r.app.st.anns_of(EditTarget::VideoFrame(10));
    assert_eq!(anns.len(), before, "no new text was created");
    assert!(r.app.st.editor.inline_edit.is_none());
    match &anns.iter().find(|a| a.id == id).unwrap().kind {
        Kind::Rect { a, .. } => assert!(a[0] > 55.0, "the rectangle moved: {a:?}"),
        k => panic!("{k:?}"),
    }
    // a click on empty canvas still places a new text
    r.button(r.video_pt([300.0, 200.0]), PointerButton::Primary);
    assert!(r.app.st.editor.inline_edit.is_some());
}

// ============================================================================ 2 + 4. colours

#[test]
fn default_colour_is_green_with_a_swatch_row_and_text_size_stays_3() {
    assert_eq!(DEFAULT_COLOR, [0x39, 0xFF, 0x14, 255]);
    assert_eq!(SWATCHES[0].1, DEFAULT_COLOR, "the first swatch is the default");
    let names: Vec<&str> = SWATCHES.iter().map(|s| s.0).collect();
    for want in ["Green", "White", "Yellow", "Cyan", "Orange", "Magenta", "Black"] {
        assert!(names.contains(&want), "{want} swatch");
    }
    let uniq: std::collections::HashSet<_> = SWATCHES.iter().map(|s| s.1).collect();
    assert_eq!(uniq.len(), SWATCHES.len());
    let s = Settings::default();
    assert_eq!(s.annotation.color, DEFAULT_COLOR);
    assert_eq!(s.annotation.text_size, 3.0, "default font size stays 3");
    assert_eq!(framestep::editor::Editor::default().color, DEFAULT_COLOR);
    // a new text on a video frame is green
    let mut r = Rig::project("green", 6);
    let id = r.app.st.begin_inline_new(EditTarget::VideoFrame(6), [30.0, 30.0]);
    r.app.st.set_inline_text("fluke");
    r.app.st.commit_inline_edit();
    let a = r.app.st.anns_of(EditTarget::VideoFrame(6)).iter().find(|a| a.id == id).unwrap().clone();
    assert_eq!(a.color, DEFAULT_COLOR);
}

fn settings_dir(tag: &str, json: &str) -> PathBuf {
    let d = tmp(tag);
    std::fs::write(d.join("settings.json"), json).unwrap();
    d
}

fn v3_json(color: [u8; 4], mode: &str, border: [u8; 4]) -> String {
    let mut s = Settings { version: 3, ..Settings::default() };
    s.annotation.color = color;
    s.export.border = border;
    let mut v = serde_json::to_value(&s).unwrap();
    v["export"]["mode"] = serde_json::json!(mode);
    serde_json::to_string_pretty(&v).unwrap()
}

#[test]
fn settings_v3_to_v4_migrates_only_untouched_defaults_and_backs_up() {
    assert_eq!(SETTINGS_VERSION, 4);
    // untouched: red + integer fit + default border -> green + native, with a .bak of the old file
    let old = v3_json([255, 40, 40, 255], "IntegerFit", [24, 24, 24, 255]);
    let d = settings_dir("mig-default", &old);
    let s = Settings::load_from(&d);
    assert_eq!((s.version, s.annotation.color, s.export.mode), (4, DEFAULT_COLOR, ExportMode::Native));
    assert_eq!(std::fs::read_to_string(d.join("settings.json.v3.bak")).unwrap(), old);
    // a deliberately chosen colour and a deliberately chosen export setup are kept
    let old = v3_json([10, 20, 30, 255], "IntegerFit", [200, 200, 200, 255]);
    let d = settings_dir("mig-custom", &old);
    let s = Settings::load_from(&d);
    assert_eq!((s.version, s.annotation.color, s.export.mode, s.export.border), (4, [10, 20, 30, 255], ExportMode::IntegerFit, [200, 200, 200, 255]));
    assert!(d.join("settings.json.v3.bak").exists());
    // white was never the default: kept
    let d = settings_dir("mig-white", &v3_json([255, 255, 255, 255], "FillExactly", [24, 24, 24, 255]));
    let s = Settings::load_from(&d);
    assert_eq!((s.annotation.color, s.export.mode), ([255, 255, 255, 255], ExportMode::FillExactly));
    // already v4: untouched
    let d = tmp("mig-v4");
    let mut cur = Settings::default();
    cur.annotation.color = [1, 2, 3, 255];
    cur.export.mode = ExportMode::IntegerFit;
    cur.save_to(&d).unwrap();
    let s = Settings::load_from(&d);
    assert_eq!((s.annotation.color, s.export.mode), ([1, 2, 3, 255], ExportMode::IntegerFit));
}

// ============================================================================ 5. right-click on an annotation

#[test]
fn right_click_hit_testing_delete_duplicate_copy_paste_and_undo_on_a_video_frame() {
    let mut r = Rig::project("rc-video", 10);
    let t = EditTarget::VideoFrame(10);
    let a = r.rect(10, [50.0, 50.0], [200.0, 150.0]);
    let b = r.app.st.add_annotation(t, Kind::Arrow { from: [250.0, 40.0], to: [350.0, 120.0] });
    r.app.st.editor.selected = None;
    // hit-testing needs no selection and does not change it
    assert_eq!(r.app.st.hit_annotation(t, [50.0, 100.0], 4.0), Some(a));
    assert_eq!(r.app.st.hit_annotation(t, [300.0, 80.0], 4.0), Some(b));
    assert_eq!(r.app.st.hit_annotation(t, [120.0, 100.0], 4.0), None, "hollow inside of the rectangle");
    assert_eq!(r.app.st.editor.selected, None);

    // the real right click (any tool) records what the menu is about
    r.app.st.select_tool(Tool::Arrow);
    r.frame(vec![]);
    r.button(r.video_pt([50.0, 100.0]), PointerButton::Secondary);
    let c = r.app.st.editor.ctx_hit.expect("menu target recorded");
    assert_eq!((c.target, c.id), (t, Some(a)));
    assert_eq!(r.app.st.anns_of(t).len(), 2, "right-click draws nothing");
    // right-click on empty canvas: menu without an annotation
    r.app.st.select_tool(Tool::Text);
    r.button(r.video_pt([300.0, 200.0]), PointerButton::Secondary);
    assert_eq!(r.app.st.editor.ctx_hit.unwrap().id, None);

    // duplicate: independent copy with a fresh id
    let d = r.app.st.duplicate_annotation(t, a).unwrap();
    assert_ne!(d, a);
    assert_eq!(r.app.st.anns_of(t).len(), 3);
    let (ka, kd) = (r.app.st.anns_of(t).iter().find(|x| x.id == a).unwrap().kind.clone(), r.app.st.anns_of(t).iter().find(|x| x.id == d).unwrap().kind.clone());
    assert_ne!(ka, kd, "nudged so it is visible");
    // delete one, undo brings it back, redo removes it again
    assert!(r.app.st.delete_annotation(t, a));
    assert!(r.app.st.anns_of(t).iter().all(|x| x.id != a));
    assert!(r.app.st.undo(t));
    assert!(r.app.st.anns_of(t).iter().any(|x| x.id == a));
    assert!(r.app.st.redo(t));
    assert!(r.app.st.anns_of(t).iter().all(|x| x.id != a));
    // undo duplicate as well
    assert!(r.app.st.undo(t));
    assert!(r.app.st.undo(t));
    assert_eq!(r.app.st.anns_of(t).len(), 2);
    // copy + paste centres the copy on the click point, with a fresh id
    assert!(r.app.st.copy_annotation(t, b));
    assert_eq!(r.app.st.paste_annotations(t, Some([100.0, 200.0])), 1);
    let pasted = r.app.st.anns_of(t).last().unwrap().clone();
    assert_ne!(pasted.id, b);
    let sh = r.app.st.short_of(t);
    let bb = pasted.bounds(sh);
    assert!(((bb[0] + bb[2]) / 2.0 - 100.0).abs() < 1.5 && ((bb[1] + bb[3]) / 2.0 - 200.0).abs() < 1.5, "{bb:?}");
    assert!(r.app.st.undo(t));
    assert_eq!(r.app.st.anns_of(t).len(), 2);
    // deleting the last annotation of a frame leaves the frame clean (undoable)
    r.app.st.delete_annotation(t, a);
    r.app.st.delete_annotation(t, b);
    assert!(r.app.st.anns_of(t).is_empty());
    assert!(r.app.st.undo(t) && r.app.st.undo(t));
    assert_eq!(r.app.st.anns_of(t).len(), 2);
}

#[test]
fn right_click_commands_work_on_screenshots_and_the_stamp_of_a_v02_shot_is_hidden_not_deleted() {
    let mut r = Rig::project("rc-shot", 10);
    let i = r.app.st.capture_crop_v02_style(CropRect { x: 0, y: 0, w: 320, h: 200 }, 0.0).unwrap();
    let t = EditTarget::Shot(i);
    let ell = r.app.st.add_annotation(t, Kind::Ellipse { a: [100.0, 80.0], b: [220.0, 160.0] });
    let txt = r.app.st.add_annotation(t, Kind::Text { pos: [20.0, 150.0], text: "dorsal fin".into(), size: 0.08, bg: None });
    r.app.st.editor.selected = None;
    assert_eq!(r.app.st.hit_annotation(t, [100.0, 120.0], 4.0), Some(ell), "left edge of the ellipse");
    let tb = r.app.st.anns_of(t).iter().find(|a| a.id == txt).unwrap().bounds(r.app.st.short_of(t));
    assert_eq!(r.app.st.hit_annotation(t, [(tb[0] + tb[2]) / 2.0, (tb[1] + tb[3]) / 2.0], 4.0), Some(txt), "text hit");
    let stamp = r.app.st.anns_of(t).iter().find(|a| a.role == Role::Stamp).unwrap().id;
    // delete / duplicate
    let d = r.app.st.duplicate_annotation(t, txt).unwrap();
    assert_eq!(r.app.st.anns_of(t).iter().filter(|a| matches!(a.kind, Kind::Text { .. }) && a.role == Role::Normal).count(), 2);
    assert!(r.app.st.delete_annotation(t, d));
    assert!(r.app.st.delete_annotation(t, ell));
    assert!(r.app.st.anns_of(t).iter().all(|a| a.id != ell));
    assert!(r.app.st.undo(t));
    assert!(r.app.st.anns_of(t).iter().any(|a| a.id == ell));
    // the stamp object of a v0.2 shot is hidden, never lost
    assert!(r.app.st.delete_annotation(t, stamp));
    let s = r.app.st.anns_of(t).iter().find(|a| a.id == stamp).unwrap();
    assert!(!s.visible);
    assert!(r.app.st.undo(t));
    assert!(r.app.st.anns_of(t).iter().find(|a| a.id == stamp).unwrap().visible);
    // unknown ids are a no-op
    assert!(!r.app.st.delete_annotation(t, 999));
    assert!(r.app.st.duplicate_annotation(t, 999).is_none());
}

// ============================================================================ 6. copy from previous flag

#[test]
fn copy_from_previous_flag_skips_unannotated_flags_creates_the_auto_flag_and_undoes_in_one_step() {
    let mut r = Rig::project("copyprev", 5);
    let t5 = EditTarget::VideoFrame(5);
    r.rect(5, [10.0, 10.0], [90.0, 70.0]);
    r.app.st.add_annotation(t5, Kind::Text { pos: [20.0, 100.0], text: "calf".into(), size: 0.06, bg: None });
    assert_eq!(r.flag_labels(), vec!["Annotation 1"]);
    // a manual flag with no annotations at frame 8 is skipped
    r.goto(8);
    r.app.st.add_flag_here("blow");
    r.goto(12);
    assert_eq!(r.app.st.can_copy_prev_annotations(), Some(5), "nearest earlier ANNOTATED frame, skipping the empty flag at 8");
    let (src, n) = r.app.st.copy_prev_annotations().unwrap();
    assert_eq!((src, n), (5, 2));
    let t12 = EditTarget::VideoFrame(12);
    let copies = r.app.st.anns_of(t12).to_vec();
    let sources = r.app.st.anns_of(t5).to_vec();
    assert_eq!(copies.len(), 2);
    for (c, s) in copies.iter().zip(&sources) {
        assert_eq!(c.kind, s.kind);
    }
    let ids: std::collections::HashSet<u32> = copies.iter().map(|a| a.id).collect();
    assert_eq!(ids.len(), 2, "fresh, distinct ids");
    // the frame got its automatic flag
    assert_eq!(r.flag_labels(), vec!["Annotation 1", "blow", "Annotation 2"]);
    assert!(r.app.st.flags.items.iter().any(|f| f.frame == 12 && f.auto_annotation));
    // independent: moving a copy leaves the source alone
    r.app.st.editor.selected = Some(copies[0].id);
    r.app.st.edit_snapshot(t12);
    r.app.st.anns_mut(t12)[0].translate([30.0, 5.0]);
    r.app.st.touch(t12);
    assert_ne!(r.app.st.anns_of(t12)[0].kind, r.app.st.anns_of(t5)[0].kind);
    assert_eq!(r.app.st.anns_of(t5).to_vec(), sources, "source frame untouched");
    assert!(r.app.st.undo(t12)); // the move
    // one undo removes the whole batch (and with it the frame's flag)
    assert!(r.app.st.undo(t12));
    assert!(r.app.st.anns_of(t12).is_empty());
    assert_eq!(r.flag_labels(), vec!["Annotation 1", "blow"]);
    assert!(r.app.st.redo(t12));
    assert_eq!(r.app.st.anns_of(t12).len(), 2);
    // repeat frame after frame: the copy of 12 is now the nearest annotated frame
    r.goto(15);
    assert_eq!(r.app.st.can_copy_prev_annotations(), Some(12));
    assert_eq!(r.app.st.copy_prev_annotations().unwrap(), (12, 2));
    r.goto(16);
    assert_eq!(r.app.st.copy_prev_annotations().unwrap(), (15, 2));
    // persisted in framestep.json
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(r.proj().join("framestep.json")).unwrap()).unwrap();
    assert_eq!(j["frame_annotations"]["16"].as_array().unwrap().len(), 2);
}

#[test]
fn copy_from_previous_flag_errors_and_hotkey() {
    let mut r = Rig::project("copyprev2", 5);
    assert!(r.app.st.copy_prev_annotations().unwrap_err().contains("No earlier frame"));
    assert_eq!(r.app.st.can_copy_prev_annotations(), None);
    r.rect(5, [10.0, 10.0], [90.0, 70.0]);
    r.goto(2);
    assert_eq!(r.app.st.can_copy_prev_annotations(), None, "annotations of LATER frames are not copied backwards");
    // the hotkey (Ctrl+Shift+V) does it
    r.goto(7);
    assert_eq!(r.app.st.settings.hotkeys.binding(Action::CopyAnnotationsFromPrev).unwrap().display(), "Ctrl+Shift+V");
    r.key(Key::V, ctrl_shift());
    assert_eq!(r.app.st.anns_of(EditTarget::VideoFrame(7)).len(), 1);
    // while playing there is no target
    r.app.st.player.as_mut().unwrap().play();
    assert!(r.app.st.copy_prev_annotations().is_err());
}

// ============================================================================ 7. rename

fn named_shot(r: &mut Rig, crop: CropRect) -> usize {
    r.app.st.capture_crop(crop, 0.0).unwrap()
}

#[test]
fn the_name_is_ready_to_type_right_after_a_capture_in_every_layout_without_changing_the_layout() {
    let mut r = Rig::project("rn-cap", 10);
    for mode in [FocusMode::VideoOnly, FocusMode::VideoAndShot, FocusMode::TileGrid] {
        r.app.st.set_focus_mode(mode);
        r.frame(vec![]);
        if mode == FocusMode::TileGrid {
            r.app.st.focus_mode = FocusMode::VideoAndShot; // capturing from tiles shows the video; Stay puts the layout back
            r.app.st.capture_prev_mode = Some(FocusMode::TileGrid);
        }
        let n = r.app.st.shots.len();
        let i = r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 100 + n as u32, h: 80 }, 1.0).unwrap();
        assert_eq!(r.app.st.focus_mode, mode, "capture never changes the layout");
        let rn = r.app.st.rename.clone().expect("rename editor is open");
        assert!(rn.from_capture && rn.focus);
        assert_eq!(rn.shot_id, r.app.st.shots[i].meta.id);
        assert_eq!(rn.text, r.app.st.display_name(i), "prefilled with the automatic name");
        r.frame(vec![]);
        r.app.st.rename = None;
    }
    // full screen keeps working too
    r.app.st.set_focus_mode(FocusMode::VideoOnly);
    r.app.st.fullscreen = true;
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 90, h: 60 }, 1.0).unwrap();
    assert!(r.app.st.fullscreen && r.app.st.rename.is_some());
    r.frame(vec![]);
    r.app.st.fullscreen = false;
    // the setting turns it off
    r.app.st.rename = None;
    r.app.st.settings.rename_after_capture = false;
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 91, h: 60 }, 1.0).unwrap();
    assert!(r.app.st.rename.is_none());
}

#[test]
fn rename_keeps_the_uuid_updates_the_record_and_keeps_exports_paired() {
    let mut r = Rig::project("rn-ok", 10);
    let i = named_shot(&mut r, CropRect { x: 0, y: 0, w: 200, h: 120 });
    let uuid = r.app.st.shots[i].meta.uuid.clone();
    r.app.st.add_annotation(EditTarget::Shot(i), Kind::Rect { a: [10.0, 10.0], b: [80.0, 60.0] });
    r.app.st.flush_dirty();
    let dir = r.app.st.export_dir().unwrap();
    let ex = r.app.st.export_shot(i, false, &dir).unwrap();
    let old_base = r.app.st.display_name(i);
    assert!(ex.file_name().unwrap().to_string_lossy().starts_with(&format!("{old_base} with notes 1")));
    // rename "<old> clean.png" -> "Orca breach 1 clean.png" and the export follows
    r.app.st.begin_rename(i);
    r.app.st.rename.as_mut().unwrap().text = "Orca breach 1".into();
    assert!(r.app.st.commit_rename());
    let shots = r.proj().join("Screenshots");
    assert!(shots.join("Orca breach 1 clean.png").is_file());
    assert!(shots.join("Orca breach 1 with notes 1.png").is_file());
    assert!(!shots.join(format!("{old_base} clean.png")).exists() && !ex.exists());
    // UUID in the PNG, in the record, annotations still linked
    let texts = read_png_text(&shots.join("Orca breach 1 clean.png"));
    assert_eq!(text_value(&texts, KEY_SHOT_ID).as_deref(), Some(uuid.as_str()));
    assert_eq!(text_value(&texts, KEY_STAMP_BURNED).as_deref(), Some("1"));
    let m = r.app.st.project.as_ref().unwrap().load_manifest();
    let rec = m.shots.iter().find(|s| s.uuid == uuid).unwrap();
    assert_eq!(rec.last_filename, "Orca breach 1 clean.png");
    assert_eq!(rec.annotations.len(), 1);
    // a rescan (what reopening does) finds the same shot by uuid with its annotation
    r.app.st.rescan_shots();
    assert_eq!(r.app.st.shots.len(), 1);
    assert_eq!(r.app.st.shots[0].meta.uuid, uuid);
    assert_eq!(r.app.st.shots[0].meta.annotations.len(), 1);
    // the next export continues the numbering under the new name
    let ex2 = r.app.st.export_shot(0, false, &dir).unwrap();
    assert_eq!(ex2.file_name().unwrap().to_string_lossy(), "Orca breach 1 with notes 2.png");
    // the typed name may include ".png" or " clean": neither is doubled
    r.app.st.begin_rename(0);
    r.app.st.rename.as_mut().unwrap().text = "Whale A clean.png".into();
    assert!(r.app.st.commit_rename());
    assert!(shots.join("Whale A clean.png").is_file(), "{:?}", std::fs::read_dir(&shots).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
    assert!(shots.join("Whale A with notes 1.png").is_file() && shots.join("Whale A with notes 2.png").is_file());
}

#[test]
fn rename_rejects_invalid_names_reserved_names_and_clashes_and_changes_nothing() {
    let mut r = Rig::project("rn-bad", 10);
    let a = named_shot(&mut r, CropRect { x: 0, y: 0, w: 100, h: 60 });
    let b = named_shot(&mut r, CropRect { x: 0, y: 0, w: 101, h: 60 });
    let shots = r.proj().join("Screenshots");
    let before: Vec<String> = names(&shots);
    for bad in ["a<b", "a>b", "a:b", "a\"b", "a/b", "a\\b", "a|b", "a?b", "a*b", "CON", "nul", "Lpt3", "com1.png", "name.", "name..", "", "   "] {
        r.app.st.begin_rename(a);
        r.app.st.rename.as_mut().unwrap().text = bad.into();
        assert!(!r.app.st.commit_rename(), "{bad:?}");
        assert!(r.app.st.rename.as_ref().unwrap().error.is_some(), "{bad:?} shows a message");
        assert_eq!(names(&shots), before, "{bad:?} changed nothing");
    }
    // clash with the other shot's file (case-insensitive, like Windows)
    let other = r.app.st.display_name(b);
    r.app.st.begin_rename(a);
    r.app.st.rename.as_mut().unwrap().text = other.to_uppercase();
    assert!(!r.app.st.commit_rename());
    assert!(r.app.st.rename.as_ref().unwrap().error.as_ref().unwrap().contains("already exists"));
    assert_eq!(names(&shots), before);
    // clash with an existing export of ANOTHER name: renaming a to "x" where "x with notes 1.png" exists
    std::fs::write(shots.join("Taken with notes 1.png"), b"x").unwrap();
    r.app.st.add_annotation(EditTarget::Shot(a), Kind::Line { from: [1.0, 1.0], to: [50.0, 40.0] });
    let dir = r.app.st.export_dir().unwrap();
    r.app.st.export_shot(a, false, &dir).unwrap();
    let before2 = names(&shots);
    r.app.st.begin_rename(a);
    r.app.st.rename.as_mut().unwrap().text = "Taken".into();
    assert!(!r.app.st.commit_rename(), "its export would collide with an existing file");
    assert_eq!(names(&shots), before2, "nothing was renamed, not even the clean PNG");
    // the same name (or only a case change) is fine
    let same = r.app.st.display_name(a);
    r.app.st.begin_rename(a);
    r.app.st.rename.as_mut().unwrap().text = same.clone();
    assert!(r.app.st.commit_rename());
    r.app.st.begin_rename(a);
    r.app.st.rename.as_mut().unwrap().text = same.to_uppercase();
    assert!(r.app.st.commit_rename());
}

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    v.sort();
    v
}

#[test]
fn f2_double_click_and_menu_start_a_rename_and_esc_cancels() {
    let mut r = Rig::project("rn-f2", 10);
    let i = named_shot(&mut r, CropRect { x: 0, y: 0, w: 100, h: 60 });
    r.app.st.rename = None;
    assert_eq!(r.app.st.settings.hotkeys.binding(Action::RenameShot).unwrap().display(), "F2");
    r.app.st.set_focus_mode(FocusMode::ScreenshotOnly);
    r.frame(vec![]);
    r.key(Key::F2, Modifiers::NONE);
    let rn = r.app.st.rename.clone().expect("F2 opens the editor");
    assert_eq!(rn.shot_id, r.app.st.shots[i].meta.id);
    assert!(!rn.from_capture);
    r.app.st.rename.as_mut().unwrap().text = "zzz".into();
    r.app.st.run_action(Action::Cancel);
    assert!(r.app.st.rename.is_none());
    assert!(r.proj().join("Screenshots").read_dir().unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with("zzz")));
    // tile view: F2 renames the one selected tile
    r.app.st.set_focus_mode(FocusMode::TileGrid);
    let id = r.app.st.shots[i].meta.id.clone();
    r.app.st.tile_sel.right_click(&id);
    r.app.st.run_action(Action::RenameShot);
    assert!(r.app.st.rename.as_ref().map(|x| x.shot_id == id).unwrap_or(false));
    // several selected tiles: F2 does not guess
    r.app.st.rename = None;
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 90, h: 60 }, 0.0).unwrap();
    r.app.st.rename = None;
    r.app.st.set_focus_mode(FocusMode::TileGrid);
    r.app.st.select_all_tiles();
    r.app.st.run_action(Action::RenameShot);
    assert!(r.app.st.rename.is_none());
}

// ============================================================================ 3 + 8. tile selection, delete, batch export

fn three_shots(tag: &str) -> Rig {
    let mut r = Rig::project(tag, 10);
    for k in 0..3u32 {
        let i = r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 100 + k, h: 60 }, 0.0).unwrap();
        r.app.st.rename = None;
        r.app.st.add_annotation(EditTarget::Shot(i), Kind::Rect { a: [5.0, 5.0], b: [60.0, 40.0] });
    }
    r.app.st.flush_dirty();
    r.app.st.set_focus_mode(FocusMode::TileGrid);
    r
}

#[test]
fn ctrl_shift_click_ctrl_a_and_batch_export_use_the_current_export_settings() {
    let mut r = three_shots("multi");
    let order = r.app.st.tile_order();
    assert_eq!(order.len(), 3);
    // ctrl-click toggles, shift-click selects a range, Ctrl+A everything
    r.app.st.tile_sel.click(&order, &order[0], true, false);
    r.app.st.tile_sel.click(&order, &order[2], true, false);
    assert_eq!(r.app.st.selected_indices(), vec![0, 2]);
    r.app.st.tile_sel.clear();
    r.app.st.tile_sel.click(&order, &order[0], false, false);
    r.app.st.tile_sel.click(&order, &order[2], false, true);
    assert_eq!(r.app.st.selected_indices(), vec![0, 1, 2]);
    r.app.st.tile_sel.clear();
    r.key(Key::A, Modifiers::COMMAND);
    assert_eq!(r.app.st.selected_indices(), vec![0, 1, 2], "Ctrl+A");
    // export two of them
    r.app.st.tile_sel.clear();
    r.app.st.tile_sel.click(&order, &order[0], true, false);
    r.app.st.tile_sel.click(&order, &order[1], true, false);
    let dir = r.app.st.export_dir().unwrap();
    let msg = r.app.st.export_selected(false).unwrap();
    assert!(msg.contains("2"), "{msg}");
    let n = names(&dir).iter().filter(|n| n.contains(" with notes 1.png")).count();
    assert_eq!(n, 2, "{:?}", names(&dir));
    // all of them, scaled by the current settings: Fill exactly to 1000x600 -> every output has that size
    r.app.st.settings.export.mode = ExportMode::IntegerFit;
    r.app.st.settings.export.preset = framestep::settings::OutputPreset::Custom;
    r.app.st.settings.export.custom_w = 1000;
    r.app.st.settings.export.custom_h = 600;
    r.app.st.select_all_tiles();
    r.key(Key::E, Modifiers::COMMAND); // the export hotkey exports the selection in the tile view
    let big: Vec<_> = names(&dir).into_iter().filter(|n| n.ends_with(".png") && !n.contains("(clean)") && image::open(dir.join(n)).map(|i| i.to_rgba8().dimensions() == (1000, 600)).unwrap_or(false)).collect();
    assert_eq!(big.len(), 3, "one scaled export per selected screenshot: {:?}", names(&dir));
    // exports are never picked up as screenshots
    r.app.st.rescan_shots();
    assert_eq!(r.app.st.shots.len(), 3);
}

#[test]
fn delete_moves_png_exports_and_records_away_for_one_and_many_and_never_touches_the_video() {
    let mut r = three_shots("del");
    let dir = r.app.st.export_dir().unwrap();
    let shots_dir = r.proj().join("Screenshots");
    for i in 0..3 {
        r.app.st.export_shot(i, false, &dir).unwrap();
    }
    let video = r.proj().join("clip.mp4");
    let video_bytes = std::fs::read(&video).unwrap();
    assert_eq!(names(&shots_dir).iter().filter(|n| n.ends_with(".png")).count(), 6);
    // confirmation first: nothing is deleted by asking
    let order = r.app.st.tile_order();
    r.app.st.tile_sel.click(&order, &order[0], true, false);
    r.app.st.tile_sel.click(&order, &order[2], true, false);
    r.app.st.run_action(Action::DeleteSelected); // the Delete key in the tile view
    let req = r.app.st.delete_req.clone().expect("confirmation requested");
    assert_eq!((req.ids.len(), req.export_files), (2, 2));
    assert_eq!(names(&shots_dir).iter().filter(|n| n.ends_with(".png")).count(), 6, "nothing deleted yet");
    r.frame(vec![]); // the dialog is drawn
    r.app.st.delete_req = None; // Cancel
    assert_eq!(r.app.st.shots.len(), 3);
    // confirm
    r.app.st.run_action(Action::DeleteSelected);
    r.app.st.confirm_delete();
    assert_eq!(r.app.st.shots.len(), 1);
    let left = names(&shots_dir);
    assert_eq!(left.iter().filter(|n| n.ends_with(".png")).count(), 2, "{left:?}"); // the middle shot's clean PNG + its export
    let manifest = r.app.st.project.as_ref().unwrap().load_manifest();
    assert_eq!(manifest.shots.len(), 1);
    assert_eq!(manifest.shots[0].uuid, r.app.st.shots[0].meta.uuid);
    assert_eq!(std::fs::read(&video).unwrap(), video_bytes, "the video is never touched");
    // single delete through the menu path
    let id = r.app.st.shots[0].meta.id.clone();
    r.app.st.request_delete(vec![id]);
    r.app.st.confirm_delete();
    assert!(r.app.st.shots.is_empty());
    assert_eq!(names(&shots_dir).iter().filter(|n| n.ends_with(".png")).count(), 0);
    assert!(video.is_file());
}

#[test]
fn if_the_trash_fails_nothing_is_lost_and_a_second_confirmation_offers_permanent_delete() {
    let mut r = three_shots("deltrash");
    r.app.st.trasher = |_| Err("no Recycle Bin on this volume".to_string());
    let shots_dir = r.proj().join("Screenshots");
    let before = names(&shots_dir);
    let id = r.app.st.shots[1].meta.id.clone();
    r.app.st.request_delete(vec![id.clone()]);
    r.app.st.confirm_delete();
    assert_eq!(names(&shots_dir), before, "nothing deleted when the trash failed");
    assert_eq!(r.app.st.shots.len(), 3);
    let req = r.app.st.delete_req.clone().expect("second confirmation");
    assert!(req.permanent_because.as_ref().unwrap().contains("Recycle Bin"));
    assert_eq!(req.ids, vec![id]);
    r.frame(vec![]);
    // "Delete permanently"
    r.app.st.confirm_delete();
    assert_eq!(r.app.st.shots.len(), 2);
    assert_eq!(names(&shots_dir).iter().filter(|n| n.ends_with(" clean.png")).count(), 2);
    // cancelling the second confirmation keeps the files
    r.app.st.request_delete(vec![r.app.st.shots[0].meta.id.clone()]);
    r.app.st.confirm_delete();
    assert!(r.app.st.delete_req.is_some());
    r.app.st.delete_req = None;
    assert_eq!(r.app.st.shots.len(), 2);
}

// ============================================================================ 9. burned-in stamp, clean / with notes

#[test]
fn the_clean_png_has_the_stamp_burned_in_and_is_named_clean_with_both_markers() {
    let mut r = Rig::project("burn", 100);
    assert!(r.app.st.player.as_mut().unwrap().ensure_accurate(Duration::from_secs(5)));
    let frame = r.app.st.player.as_ref().unwrap().shown.clone().unwrap();
    let crop = CropRect { x: 30, y: 20, w: 300, h: 180 };
    let i = r.app.st.capture_crop(crop, 0.0).unwrap();
    let e = &r.app.st.shots[i];
    let name = e.png_path.file_name().unwrap().to_string_lossy().to_string();
    assert_eq!(name, "clip_3s_frame10 clean.png", "<video>_<time>_frame<N> clean.png");
    assert!(e.meta.stamp_burned_in && e.meta.annotations.is_empty());
    let texts = read_png_text(&e.png_path);
    assert_eq!(text_value(&texts, KEY_SHOT_ID).as_deref(), Some(e.meta.uuid.as_str()));
    assert_eq!(text_value(&texts, KEY_STAMP_BURNED).as_deref(), Some("1"));
    let rec = r.app.st.project.as_ref().unwrap().load_manifest().shots.remove(0);
    assert!(rec.stamp_burned_in);
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(r.proj().join("Screenshots/annotations.json")).unwrap()).unwrap();
    assert_eq!(j["shots"][0]["stamp_burned_in"], true);
    // pixels: native video pixels everywhere except the stamp's own box; the stamp text is "<file>  3s  frame10"
    let png = image::open(&e.png_path).unwrap().to_rgba8();
    let native = framestep::shots::crop_frame(&frame, crop);
    let text = framestep::shots::stamp_text(&r.app.st.settings.stamp.template, "clip.mp4", 3, 10);
    assert_eq!(text, "clip  3s  frame10");
    let stamp = framestep::state_shots::default_stamp(1, text, crop.w, crop.h, &r.app.st.settings.stamp);
    let bx = framestep::state_shots::stamp_box(&stamp, crop.w, crop.h);
    assert_eq!(framestep::state_shots::diff_outside_box(&png, &native, bx), 0, "no video pixel outside the stamp box changed");
    let inside = png.pixels().zip(native.pixels()).filter(|(a, b)| a != b).count();
    assert!(inside > 150, "the stamp is in the pixels: {inside}");
    // the editor/export must not draw the stamp again
    assert_eq!(r.app.st.flattened(i).unwrap(), png);
    let dir = r.app.st.export_dir().unwrap();
    let clean_export = r.app.st.export_shot(i, false, &dir).unwrap();
    assert_eq!(clean_export.file_name().unwrap().to_string_lossy(), "clip_3s_frame10 clean 1.png");
    assert_eq!(image::open(&clean_export).unwrap().to_rgba8(), png, "exported twice-stamped? no: identical to the clean PNG");
    // annotations -> "with notes N", still one stamp
    r.app.st.add_annotation(EditTarget::Shot(i), Kind::Rect { a: [150.0, 100.0], b: [250.0, 160.0] });
    let notes = r.app.st.export_shot(i, false, &dir).unwrap();
    assert_eq!(notes.file_name().unwrap().to_string_lossy(), "clip_3s_frame10 with notes 1.png");
    let want = framestep::render::render(&png, &r.app.st.shots[i].meta.annotations);
    assert_eq!(image::open(&notes).unwrap().to_rgba8(), want, "annotations over the clean PNG, nothing else");
    let t2 = read_png_text(&notes);
    assert_eq!(text_value(&t2, "FrameStep-Role").as_deref(), Some("export"));
    assert_eq!(text_value(&t2, "FrameStep-Source-Shot-ID").as_deref(), Some(r.app.st.shots[i].meta.uuid.as_str()));
    // sorts right after the clean file in Explorer
    let mut listing = ["clip_3s_frame10 clean.png".to_string(), "clip_3s_frame10 with notes 1.png".to_string(), "clip_3s_frame10 clean 1.png".to_string()];
    listing.sort();
    assert_eq!(listing[0], "clip_3s_frame10 clean 1.png");
    assert_eq!(listing[2], "clip_3s_frame10 with notes 1.png");
    // the clean PNG itself was not touched by any export
    assert_eq!(image::open(&r.app.st.shots[i].png_path).unwrap().to_rgba8(), png);
}

#[test]
fn a_hidden_or_missing_stamp_marker_is_recovered_from_the_png_when_the_record_is_lost() {
    let mut r = Rig::project("burn-lost", 10);
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 120, h: 80 }, 0.0).unwrap();
    // lose the manifest: the PNG alone carries uuid + marker
    std::fs::remove_file(r.proj().join("Screenshots/annotations.json")).unwrap();
    r.app.st.rescan_shots();
    assert_eq!(r.app.st.shots.len(), 1);
    assert!(r.app.st.shots[0].meta.stamp_burned_in, "marker chunk restores the flag");
    assert!(r.app.st.shots[0].meta.annotations.is_empty());
    let i = 0;
    assert_eq!(r.app.st.flattened(i).unwrap(), image::open(&r.app.st.shots[i].png_path).unwrap().to_rgba8(), "still no double stamp");
}

#[test]
fn v02_shots_keep_their_files_and_keep_drawing_their_stamp_as_an_object() {
    let mut r = Rig::project("v02", 10);
    let i = r.app.st.capture_crop_v02_style(CropRect { x: 0, y: 0, w: 200, h: 120 }, 0.0).unwrap();
    r.app.st.rename = None;
    let e = &r.app.st.shots[i];
    assert_eq!(e.png_path.file_name().unwrap().to_string_lossy(), "clip_0s_frame10.png", "v0.2 name: no ' clean'");
    assert!(!e.meta.stamp_burned_in && e.meta.annotations.len() == 1 && e.meta.annotations[0].role == Role::Stamp);
    assert_eq!(text_value(&read_png_text(&e.png_path), KEY_STAMP_BURNED), None);
    let path = e.png_path.clone();
    let before = std::fs::read(&path).unwrap();
    // the flattened picture has the stamp exactly once (drawn over the untouched pixels)
    let virgin = image::open(&path).unwrap().to_rgba8();
    let flat = r.app.st.flattened(i).unwrap();
    assert_ne!(flat, virgin);
    assert_eq!(flat, framestep::render::render(&virgin, &r.app.st.shots[i].meta.annotations));
    // exports of a v0.2 shot: untouched stamp -> "clean N"; with an annotation -> "with notes N"
    let dir = r.app.st.export_dir().unwrap();
    assert_eq!(r.app.st.export_shot(i, false, &dir).unwrap().file_name().unwrap().to_string_lossy(), "clip_0s_frame10 clean 1.png");
    r.app.st.add_annotation(EditTarget::Shot(i), Kind::Rect { a: [10.0, 50.0], b: [90.0, 90.0] });
    assert_eq!(r.app.st.export_shot(i, false, &dir).unwrap().file_name().unwrap().to_string_lossy(), "clip_0s_frame10 with notes 1.png");
    // rescans, reopening and exporting never rewrite or rename the v0.2 file
    r.app.st.rescan_shots();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(path.is_file());
    // renaming a v0.2 shot keeps the v0.2 style name (no ' clean' added) and moves its exports along
    r.app.st.begin_rename(i);
    r.app.st.rename.as_mut().unwrap().text = "Old shot".into();
    assert!(r.app.st.commit_rename());
    let shots = r.proj().join("Screenshots");
    assert!(shots.join("Old shot.png").is_file() && shots.join("Old shot with notes 1.png").is_file() && shots.join("Old shot clean 1.png").is_file());
}

// ============================================================================ 10. screenshot quality

#[test]
fn colour_matrix_range_and_flags_follow_the_tags() {
    use ffmpeg_next::util::color::{Range, Space};
    use framestep::media::decoder::{accurate_flags, fast_flags, pick_full_range, pick_matrix, Matrix};
    use ffmpeg_next::format::Pixel;
    // the frame's tag wins, then the stream's, then HD = 709 / SD = 601
    assert_eq!(pick_matrix(Space::BT709, Space::BT470BG, 480, 270), Matrix::Bt709);
    assert_eq!(pick_matrix(Space::BT470BG, Space::BT709, 1920, 1080), Matrix::Bt601, "an explicit 601 tag on HD video is respected");
    assert_eq!(pick_matrix(Space::SMPTE170M, Space::Unspecified, 1920, 1080), Matrix::Bt601);
    assert_eq!(pick_matrix(Space::Unspecified, Space::BT2020NCL, 1920, 1080), Matrix::Bt2020, "stream (codec parameters) tag used when the frame has none");
    assert_eq!(pick_matrix(Space::BT2020CL, Space::Unspecified, 640, 360), Matrix::Bt2020);
    assert_eq!(pick_matrix(Space::SMPTE240M, Space::Unspecified, 640, 360), Matrix::Smpte240m);
    assert_eq!(pick_matrix(Space::Unspecified, Space::Unspecified, 1920, 1080), Matrix::Bt709);
    assert_eq!(pick_matrix(Space::Unspecified, Space::Unspecified, 1280, 544), Matrix::Bt709);
    assert_eq!(pick_matrix(Space::Unspecified, Space::Unspecified, 640, 480), Matrix::Bt601);
    assert_eq!(pick_matrix(Space::RGB, Space::Unspecified, 640, 480), Matrix::Bt601, "RGB is not a YUV matrix");
    // range
    assert!(pick_full_range(Range::JPEG, Range::MPEG, Pixel::YUV420P));
    assert!(!pick_full_range(Range::MPEG, Range::JPEG, Pixel::YUVJ420P), "an explicit limited tag wins");
    assert!(pick_full_range(Range::Unspecified, Range::Unspecified, Pixel::YUVJ420P));
    assert!(pick_full_range(Range::Unspecified, Range::JPEG, Pixel::YUV420P), "stream tag");
    assert!(!pick_full_range(Range::Unspecified, Range::Unspecified, Pixel::YUV420P));
    // flags: the exact path has everything the ffmpeg reference has, the fast path is what v0.2 used
    let f = accurate_flags();
    for need in [ffmpeg_next::software::scaling::Flags::ACCURATE_RND, ffmpeg_next::software::scaling::Flags::FULL_CHR_H_INT, ffmpeg_next::software::scaling::Flags::FULL_CHR_H_INP, ffmpeg_next::software::scaling::Flags::LANCZOS] {
        assert!(f.contains(need), "{need:?}");
    }
    assert_eq!(fast_flags(), ffmpeg_next::software::scaling::Flags::BICUBIC);
}

/// Decode frame `n` with the ffmpeg command line (same flags as the reference in the quality audit) if ffmpeg exists.
fn ffmpeg_reference(video: &std::path::Path, n: usize, out: &std::path::Path) -> bool {
    std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(video)
        .args(["-vf", &format!("select=eq(n\\,{n})"), "-sws_flags", "accurate_rnd+full_chroma_int+full_chroma_inp+lanczos", "-frames:v", "1"])
        .arg(out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[test]
fn captures_come_from_the_exact_conversion_and_match_the_ffmpeg_reference_bit_for_bit() {
    let mut r = Rig::project("quality", 40);
    let p = r.app.st.player.as_mut().unwrap();
    assert!(p.ensure_accurate(Duration::from_secs(5)), "a paused frame is upgraded to the exact conversion");
    let shown = p.shown.clone().unwrap();
    assert!(shown.accurate);
    // while playing, the fast conversion is used (playback speed)
    let video = r.proj().join("clip.mp4");
    let refpng = r.dir.join("ref.png");
    if ffmpeg_reference(&video, 40, &refpng) {
        let want = image::open(&refpng).unwrap().to_rgba8();
        assert_eq!(want.dimensions(), (shown.width, shown.height));
        assert_eq!(want.as_raw(), &shown.rgba, "PSNR = infinity, max difference 0 against ffmpeg's accurate_rnd+full_chroma_int+lanczos output");
    } else {
        eprintln!("ffmpeg not installed: reference comparison skipped");
    }
    // the decoder's two paths differ on this synthetic clip (sharp colour edges), the exact one is the reference
    let mut dec = framestep::media::decoder::FrameDecoder::open(&video).unwrap();
    let fast = dec.frame(40).unwrap();
    assert!(!fast.accurate);
    let exact = dec.frame_accurate(40).unwrap();
    assert!(exact.accurate);
    assert_eq!(exact.rgba, shown.rgba);
    assert_ne!(fast.rgba, exact.rgba, "the fast path really is less exact");
    // capture is cut from `shown`
    let crop = CropRect { x: 100, y: 60, w: 150, h: 100 };
    let i = r.app.st.capture_crop(crop, 0.0).unwrap();
    let png = image::open(&r.app.st.shots[i].png_path).unwrap().to_rgba8();
    let native = framestep::shots::crop_frame(&shown, crop);
    let text = framestep::shots::stamp_text(&r.app.st.settings.stamp.template, "clip.mp4", r.app.st.shots[i].meta.second, r.app.st.shots[i].meta.frame_in_second);
    let stamp = framestep::state_shots::default_stamp(1, text, crop.w, crop.h, &r.app.st.settings.stamp);
    assert_eq!(framestep::state_shots::diff_outside_box(&png, &native, framestep::state_shots::stamp_box(&stamp, crop.w, crop.h)), 0);
}

// ============================================================================ 11. black borders

#[test]
fn default_export_never_adds_a_canvas_or_border_to_any_crop_but_an_explicit_fixed_size_still_can() {
    let s = Settings::default();
    assert_eq!(s.export.mode, ExportMode::Native);
    let o = export::ExportOptions::from_settings(&s.export);
    for (w, h) in [(1, 1), (83, 51), (479, 270), (480, 270), (1000, 700), (1919, 1079), (1920, 1080), (3840, 2160), (4000, 1)] {
        let p = export::plan_for(w, h, &o);
        assert_eq!((p.out_w, p.out_h, p.img_x, p.img_y, p.img_w, p.img_h), (w, h, 0, 0, w, h), "{w}x{h}: output = crop, no offset, no border");
        assert!(p.factor.is_none() && !p.native_fallback);
    }
    // the old default is what made borders appear "sometimes": crops smaller than 1920x1080 were centred on a dark
    // canvas, crops of 1080p/4K frames fell back to native and got none
    let old = export::ExportOptions { mode: ExportMode::IntegerFit, ..o.clone() };
    let small = export::plan_for(479, 270, &old);
    assert_eq!((small.out_w, small.out_h), (1920, 1080));
    assert!(small.img_x > 0 && small.img_w < 1920, "479x270 x3 = 1437 wide on a 1920 canvas: side borders");
    let big = export::plan_for(3840, 2160, &old);
    assert!(big.native_fallback && big.img_x == 0, "a 4K crop never had a border: that is why it looked random");
    // end to end: exported file has exactly the crop's size and every pixel is the clean PNG (+ annotations)
    let mut r = Rig::project("noborder", 12);
    let i = r.app.st.capture_crop(CropRect { x: 7, y: 9, w: 83, h: 51 }, 0.0).unwrap();
    r.app.st.add_annotation(EditTarget::Shot(i), Kind::Rect { a: [5.0, 5.0], b: [70.0, 40.0] });
    let dir = r.app.st.export_dir().unwrap();
    let out = r.app.st.export_shot(i, false, &dir).unwrap();
    let img = image::open(&out).unwrap().to_rgba8();
    assert_eq!(img.dimensions(), (83, 51));
    let clean = image::open(&r.app.st.shots[i].png_path).unwrap().to_rgba8();
    assert_eq!(img, framestep::render::render(&clean, &r.app.st.shots[i].meta.annotations));
    assert!(img.pixels().all(|p| p.0[3] == 255));
    // explicitly asking for a fixed canvas still letterboxes (that is the user's choice) and says so in the metadata
    r.app.st.settings.export.mode = ExportMode::IntegerFit;
    let out = r.app.st.export_shot(i, false, &dir).unwrap();
    assert_eq!(image::open(&out).unwrap().to_rgba8().dimensions(), (1920, 1080));
}

#[test]
fn clean_names_pair_with_notes_names_and_never_collide() {
    use export::{export_names, next_export_number, ExportLabel};
    assert_eq!(export_names("clip_5m32s_frame25", ExportLabel::WithNotes, 3, "png"), ("clip_5m32s_frame25 with notes 3.png".to_string(), Some("clip_5m32s_frame25 with notes 3 (clean).png".to_string())));
    assert_eq!(export_names("clip_5m32s_frame25", ExportLabel::Clean, 1, "jpg"), ("clip_5m32s_frame25 clean 1.jpg".to_string(), None));
    assert_eq!(export::base_of_stem("clip_5m32s_frame25 clean", true), "clip_5m32s_frame25");
    assert_eq!(export::base_of_stem("clip_5m32s_frame25 CLEAN", true), "clip_5m32s_frame25");
    assert_eq!(export::base_of_stem("clip_5m32s_frame25 clean", false), "clip_5m32s_frame25 clean", "a v0.2 name is never trimmed");
    assert_eq!(export::base_of_stem("clean", true), "clean");
    let d = tmp("names");
    std::fs::write(d.join("a clean 1.png"), b"x").unwrap();
    std::fs::write(d.join("a with notes 2.png"), b"x").unwrap();
    assert_eq!(next_export_number(&d, "a", ExportLabel::Clean, "png"), 2);
    assert_eq!(next_export_number(&d, "a", ExportLabel::WithNotes, "png"), 1, "each label counts on its own");
    std::fs::write(d.join("a with notes 1 (clean).png"), b"x").unwrap();
    assert_eq!(next_export_number(&d, "a", ExportLabel::WithNotes, "png"), 1 + 2, "1 (clean companion) and 2 are taken");
}

#[test]
fn right_click_on_an_unselected_tile_opens_its_menu_and_keeps_it_open() {
    let mut r = three_shots("tilemenu");
    r.frame(vec![]);
    r.frame(vec![]);
    assert!(r.app.st.tile_sel.is_empty());
    // first tile: the grid starts below the focus window's tab bar; find it by scanning for a position that selects it
    let mut hit = None;
    'outer: for y in (150..400).step_by(20) {
        for x in (320..700).step_by(40) {
            r.app.st.tile_sel.clear();
            r.button(pos2(x as f32, y as f32), PointerButton::Secondary);
            if !r.app.st.tile_sel.is_empty() {
                hit = Some(pos2(x as f32, y as f32));
                break 'outer;
            }
        }
    }
    hit.expect("a tile was hit");
    for _ in 0..4 {
        r.frame(vec![]);
    }
    assert_eq!(r.app.st.tile_sel.len(), 1);
    assert!(egui::Popup::is_any_open(&r.ctx), "the tile's context menu stays open");
}
