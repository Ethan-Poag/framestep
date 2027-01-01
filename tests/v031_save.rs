//! v0.3.1 Save button / File > Save / Ctrl+S: everything pending is flushed to disk, the confirmation state is set,
//! write failures name the file, saving with nothing new still confirms, and the layout never changes.

use egui::{pos2, vec2, Event, Key, Modifiers, RawInput};
use framestep::annotations::Kind;
use framestep::app::{FocusMode, FrameStepApp};
use framestep::editor::EditTarget;
use framestep::hotkeys::{Action, KeyBinding};
use framestep::shots::CropRect;
use framestep::state_save::{SAVE_FLASH_SECS, SAVE_TOAST_SECS};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn tmp(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!("fs_v031_{tag}_{}_{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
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

fn ctrl() -> Modifiers {
    Modifiers { ctrl: true, command: true, ..Modifiers::NONE }
}

impl Rig {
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
        let t0 = Instant::now();
        loop {
            let p = r.app.st.player.as_mut().unwrap();
            p.tick();
            if p.ready() && p.shown.as_ref().map(|f| f.index) == Some(frame) {
                break;
            }
            assert!(t0.elapsed() < Duration::from_secs(20), "video did not reach frame {frame}");
            std::thread::sleep(Duration::from_millis(2));
        }
        r.frame(vec![]);
        r
    }

    fn proj(&self) -> PathBuf {
        self.dir.join("clip")
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.t += 0.05;
        let raw = RawInput { events, time: Some(self.t), screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1360.0, 820.0))), ..Default::default() };
        let app = &mut self.app;
        let _ = self.ctx.run_ui(raw, |ui| app.run_ui(ui));
    }

    fn key(&mut self, key: Key, mods: Modifiers) {
        self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: mods }]);
        self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: mods }]);
    }

    fn project_json(&self) -> String {
        std::fs::read_to_string(self.proj().join("framestep.json")).unwrap()
    }

    fn manifest(&self) -> String {
        std::fs::read_to_string(self.proj().join("Screenshots/annotations.json")).unwrap_or_default()
    }

    /// A captured screenshot with one rectangle annotation (queued for the 0.4 s debounce, not yet on disk).
    fn shot_with_rect(&mut self) -> usize {
        let i = self.app.st.capture_crop(CropRect { x: 10, y: 10, w: 100, h: 60 }, 0.0).unwrap();
        self.app.st.add_annotation(EditTarget::Shot(i), Kind::Rect { a: [0.2, 0.2], b: [0.7, 0.6] });
        i
    }

    fn layout_signature(&self) -> String {
        let st = &self.app.st;
        format!(
            "{:?}|{}|{:?}|{:?}|{:?}|{:?}|{}",
            st.focus_mode,
            st.fullscreen,
            st.selected,
            st.pane_focus,
            st.video_view,
            st.fs_view,
            serde_json::to_string(&framestep::ui::layout_to_json(self.app.dock_state())).unwrap()
        )
    }
}

fn no_tmp_files(dir: &std::path::Path) -> bool {
    fn walk(d: &std::path::Path, bad: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, bad);
            } else if p.extension().map(|x| x.to_string_lossy().contains("tmp")).unwrap_or(false) {
                bad.push(p);
            }
        }
    }
    let mut bad = vec![];
    walk(dir, &mut bad);
    bad.is_empty()
}

#[test]
fn ctrl_s_commits_the_text_being_typed_and_flushes_every_pending_file() {
    let mut r = Rig::project("flush", 10);
    // a text being typed in place: its text only reaches framestep.json when the edit is committed
    r.app.st.begin_inline_new(EditTarget::VideoFrame(10), [0.3, 0.3]);
    r.app.st.set_inline_text("breach at dusk");
    assert!(!r.project_json().contains("breach at dusk"), "typing alone is not on disk yet");
    // a screenshot annotation waiting for the debounce, and a settings change waiting for its timer
    let shot = r.shot_with_rect();
    r.app.st.settings.ui_scale = 1.0;
    r.app.st.mark_settings_dirty();
    assert!(r.app.st.has_unsaved_changes());
    assert_eq!(r.app.st.save_status_text(), "Saving\u{2026}");
    let _ = shot;
    assert!(!r.manifest().contains("\"rect\""), "the shot annotation is still only queued");
    let settings_path = framestep::settings::Settings::path_in(&r.app.st.settings_dir);
    let _ = std::fs::remove_file(&settings_path);

    r.key(Key::S, ctrl());

    assert_eq!(r.app.st.save.count, 1);
    assert!(r.app.st.editor.inline_edit.is_none(), "the in-place edit was committed");
    assert!(r.project_json().contains("breach at dusk"), "typed text is in framestep.json");
    assert!(r.manifest().contains("\"rect\""), "screenshot annotations are in Screenshots/annotations.json");
    assert!(settings_path.is_file(), "settings.json was written");
    let s = std::fs::read_to_string(&settings_path).unwrap();
    assert!(s.contains("\"layout\""), "the panel layout is part of the saved settings");
    assert!(r.app.st.settings_dirty_since.is_none());
    assert!(!r.app.st.has_unsaved_changes());
    assert_eq!(r.app.st.save_status_text(), "All changes saved");
    let names: Vec<String> = r.app.st.save.last_files.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
    for want in ["framestep.json", "annotations.json", "settings.json"] {
        assert!(names.iter().any(|n| n == want), "{want} was flushed: {names:?}");
    }
    assert!(no_tmp_files(&r.proj()), "no temp files left behind");
}

#[test]
fn success_sets_the_green_confirmation_and_the_checkmark_for_two_seconds() {
    let mut r = Rig::project("confirm", 10);
    assert!(r.app.st.save.ok.is_none() && !r.app.st.save.flash_active(r.app.st.now));
    r.app.st.run_action(Action::Save); // what File > Save and the button do
    r.frame(vec![]);
    let now = r.app.st.now;
    let (_, clock) = r.app.st.save.ok.clone().expect("confirmation set");
    assert_eq!(clock.len(), 8, "HH:MM:SS: {clock}");
    assert_eq!(clock.matches(':').count(), 2);
    assert!(r.app.st.save.failures.is_empty());
    assert!(r.app.st.save.flash_active(now), "checkmark on the button");
    assert!(r.app.st.save.toast_active(now));
    assert_eq!(r.app.st.save.toast_text().unwrap(), format!("Saved \u{2713} {clock}"));
    let saved_at = r.app.st.save.ok.as_ref().unwrap().0;
    assert!(!r.app.st.save.flash_active(saved_at + SAVE_FLASH_SECS + 0.01), "checkmark goes away after ~2 s");
    assert!(r.app.st.save.flash_active(saved_at + SAVE_FLASH_SECS - 0.1));
    assert!(!r.app.st.save.toast_active(saved_at + SAVE_TOAST_SECS + 0.01));
}

#[test]
fn saving_with_nothing_new_still_saves_and_confirms_without_changing_the_files() {
    let mut r = Rig::project("clean", 10);
    r.frame(vec![]);
    assert!(r.app.save_now().is_empty());
    let before = r.project_json();
    r.app.st.save.ok = None;
    assert!(r.app.save_now().is_empty());
    assert!(r.app.st.save.ok.is_some(), "confirms even though nothing changed");
    assert!(r.app.save_now().is_empty());
    assert_eq!(r.app.st.save.count, 3);
    assert_eq!(r.project_json(), before, "an idle save leaves the project file as it was");
    assert!(r.app.st.save.last_files.iter().any(|p| p.ends_with("framestep.json")));
}

#[test]
fn a_write_failure_names_the_file_shows_no_success_and_the_other_files_are_still_saved() {
    let mut r = Rig::project("fail", 10);
    r.app.st.begin_inline_new(EditTarget::VideoFrame(10), [0.3, 0.3]);
    r.app.st.set_inline_text("still saved");
    r.shot_with_rect();
    // make two of the files unwritable: a folder where the file has to go
    let manifest = r.proj().join("Screenshots/annotations.json");
    let _ = std::fs::remove_file(&manifest);
    std::fs::create_dir_all(&manifest).unwrap();
    let settings_json = framestep::settings::Settings::path_in(&r.app.st.settings_dir);
    let _ = std::fs::remove_file(&settings_json);
    std::fs::create_dir_all(&settings_json).unwrap();

    let failures = r.app.save_now();
    let failed: Vec<String> = failures.iter().map(|f| f.file.file_name().unwrap().to_string_lossy().to_string()).collect();
    assert!(failed.contains(&"annotations.json".to_string()) && failed.contains(&"settings.json".to_string()), "{failed:?}");
    assert!(!failed.contains(&"framestep.json".to_string()));
    assert!(r.app.st.save.ok.is_none(), "no success confirmation when a write failed");
    assert!(r.app.st.save.toast_text().is_none());
    let now = r.app.st.now;
    assert!(r.app.st.save.error_active(now));
    let msg = r.app.st.save.error_text();
    assert!(msg.contains("annotations.json") && msg.contains("settings.json"), "{msg}");
    assert!(!r.app.st.save.flash_active(now));
    assert_eq!(r.app.st.save_status_text(), "Not saved");
    assert!(r.project_json().contains("still saved"), "the files that could be written were written");
    assert!(r.app.st.editor.dirty.is_some(), "the shot record stays queued for the autosave");

    // fix the problem: the next save succeeds, clears the error and writes the queued record
    std::fs::remove_dir_all(&manifest).unwrap();
    std::fs::remove_dir_all(&settings_json).unwrap();
    assert!(r.app.save_now().is_empty());
    assert!(r.app.st.save.failures.is_empty() && r.app.st.save.ok.is_some());
    assert!(r.manifest().contains("\"rect\""));
}

#[test]
fn saving_never_changes_the_layout_in_any_view_or_in_full_screen() {
    let mut r = Rig::project("layout", 10);
    r.shot_with_rect();
    for mode in FocusMode::ALL {
        r.app.st.set_focus_mode(mode);
        r.frame(vec![]);
        let before = r.layout_signature();
        r.key(Key::S, ctrl()); // Ctrl+S
        r.app.st.run_action(Action::Save); // button / File > Save
        r.frame(vec![]);
        r.frame(vec![]);
        assert!(r.app.st.save.ok.is_some());
        assert_eq!(r.layout_signature(), before, "{mode:?}");
    }
    // full screen stays full screen
    r.app.st.set_focus_mode(FocusMode::VideoOnly);
    r.app.st.enter_fullscreen();
    r.frame(vec![]);
    let before = r.layout_signature();
    r.key(Key::S, ctrl());
    r.frame(vec![]);
    assert!(r.app.st.fullscreen && r.app.st.save.ok.is_some());
    assert_eq!(r.layout_signature(), before);
    // and the plain S (capture) is not stolen: Ctrl is required for Save
    assert_ne!(Action::Save.default_binding(), Action::Capture.default_binding());
}

#[test]
fn ctrl_s_is_a_rebindable_hotkey_and_works_while_typing() {
    let mut r = Rig::project("rebind", 10);
    assert_eq!(r.app.st.settings.hotkeys.binding(Action::Save).unwrap().display(), "Ctrl+S");
    assert_eq!(r.app.st.settings.hotkeys.action_for(Key::S, true, false, false), Some(Action::Save));
    // rebind to Ctrl+Shift+W
    let b = KeyBinding { ctrl: true, shift: true, ..KeyBinding::new(Key::W) };
    r.app.st.settings.hotkeys.bind(Action::Save, b, false).unwrap();
    r.key(Key::S, ctrl());
    assert_eq!(r.app.st.save.count, 0, "the old binding no longer saves");
    r.key(Key::W, Modifiers { ctrl: true, shift: true, command: true, ..Modifiers::NONE });
    assert_eq!(r.app.st.save.count, 1, "the new binding saves");
    // typing in place: Ctrl+S still saves and commits the text
    r.app.st.settings.hotkeys.reset(Action::Save);
    r.app.st.begin_inline_new(EditTarget::VideoFrame(10), [0.4, 0.4]);
    r.app.st.set_inline_text("typed text");
    r.key(Key::S, ctrl());
    assert_eq!(r.app.st.save.count, 2);
    assert!(r.app.st.editor.inline_edit.is_none());
    assert!(r.project_json().contains("typed text"));
}

#[test]
fn the_save_button_is_drawn_and_a_click_on_it_saves() {
    let mut r = Rig::project("click", 10);
    // find the button: it is the only widget in the top bar that reacts to a click at the right edge
    let top_right = |r: &Rig| {
        let rect = r.ctx.content_rect();
        (rect.right(), r.app.st.save.count)
    };
    let (right, _) = top_right(&r);
    let mut hit = false;
    for dx in (20..130).step_by(8) {
        let p = pos2(right - dx as f32, 12.0);
        r.frame(vec![Event::PointerMoved(p)]);
        r.frame(vec![Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        r.frame(vec![Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        r.frame(vec![]);
        if r.app.st.save.count > 0 {
            hit = true;
            break;
        }
    }
    assert!(hit, "clicking the Save button at the right of the top bar saves");
    assert!(r.app.st.save.ok.is_some());
}

#[test]
fn save_retries_a_screenshot_whose_autosave_failed_earlier() {
    let mut r = Rig::project("failed_autosave", 10);
    let shot = r.shot_with_rect();
    let manifest = r.proj().join("Screenshots/annotations.json");
    let original = std::fs::read(&manifest).unwrap();
    let tmp = manifest.with_extension(format!("tmp{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();

    r.app.st.flush_dirty();
    assert_eq!(std::fs::read(&manifest).unwrap(), original);
    assert_eq!(r.app.st.save_status_text(), "Not saved");

    // While writing is still blocked, Save must report an error instead of confirming the old file.
    let failures = r.app.save_now();
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(r.app.st.save.error_text().contains("annotations.json"));
    assert!(r.app.st.save.ok.is_none());

    std::fs::remove_dir_all(&tmp).unwrap();
    assert!(r.app.save_now().is_empty());
    assert!(r.app.st.save.ok.is_some());
    let saved: framestep::project::ShotManifest = serde_json::from_str(&r.manifest()).unwrap();
    let meta = &r.app.st.shots[shot].meta;
    assert_eq!(saved.shots.iter().find(|s| s.uuid == meta.uuid).unwrap(), meta);
    assert_eq!(r.app.st.save_status_text(), "All changes saved");
}
