//! v0.2.0 stage 2: opening videos/folders/drops, the project move flow, browser project tiles, Screenshots/ wiring
//! in the app state, video-frame annotations (with their auto flag), inline text editing, and real UI passes.

use egui::{pos2, vec2, Event, Key, Modifiers, PointerButton, RawInput};
use framestep::annotations::{Kind, Role};
use framestep::app::{FocusMode, FrameStepApp};
use framestep::browser::{scan_folder, VIDEO_EXTS};
use framestep::editor::{EditTarget, Tool};
use framestep::hotkeys::{Action, Hotkeys, KeyBinding};
use framestep::project::*;
use framestep::settings::AfterCapture;
use framestep::shots::CropRect;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn tmp(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!("fs_v020s2_{tag}_{}_{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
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
    /// A loose `clip.mp4` in a fresh folder; the app is started without a video.
    fn loose(tag: &str) -> Rig {
        let dir = tmp(tag);
        std::fs::copy(test_video(), dir.join("clip.mp4")).unwrap();
        let ctx = egui::Context::default();
        let mut app = FrameStepApp::new_for_test(&ctx, Some(dir.clone()), None);
        app.st.welcome_open = false;
        Rig { ctx, app, t: 1.0, dir }
    }

    /// Open `clip.mp4` through the project flow (no prompt) and wait until `frame` is shown, paused.
    fn project(tag: &str, frame: usize) -> Rig {
        let mut r = Rig::loose(tag);
        r.app.st.settings.confirm_project_move = false;
        r.app.st.request_open_video(r.dir.join("clip.mp4"));
        r.app.st.player.as_mut().unwrap().goto_on_open = Some(frame);
        r.wait_frame(frame);
        r.frame(vec![]);
        r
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

    fn proj(&self) -> PathBuf {
        self.dir.join("clip")
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.frame_with(RawInput { events, ..Default::default() });
    }

    fn frame_with(&mut self, mut raw: RawInput) {
        self.t += 0.05;
        raw.time = Some(self.t);
        raw.screen_rect = Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1360.0, 820.0)));
        let app = &mut self.app;
        let _ = self.ctx.run_ui(raw, |ui| app.run_ui(ui));
    }

    fn click(&mut self, p: egui::Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        self.frame(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    }

    fn drag(&mut self, a: egui::Pos2, b: egui::Pos2) {
        self.frame(vec![Event::PointerMoved(a)]);
        self.frame(vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        let steps = 6;
        for i in 1..=steps {
            let p = a + (b - a) * (i as f32 / steps as f32);
            self.frame(vec![Event::PointerMoved(p)]);
        }
        self.frame(vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        self.frame(vec![]);
    }

    fn key(&mut self, key: Key, mods: Modifiers) {
        self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: mods }]);
        self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: mods }]);
    }

    /// Screen position of image point `p` of the video as drawn in the last frame.
    fn video_pt(&self, p: [f32; 2]) -> egui::Pos2 {
        let r = self.app.st.video_rect.expect("video drawn");
        let (w, h) = self.app.st.video_dims().unwrap();
        pos2(r.min.x + p[0] / w as f32 * r.width(), r.min.y + p[1] / h as f32 * r.height())
    }

    fn flag_labels(&self) -> Vec<String> {
        self.app.st.flags.items.iter().map(|f| f.label.clone()).collect()
    }

    fn project_json(&self) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(self.proj().join("framestep.json")).unwrap()).unwrap()
    }
}

// ------------------------------------------------------------------------------------------ 1. open

#[test]
fn every_common_video_extension_is_recognised_and_open_hotkeys_are_bound() {
    for e in ["mp4", "mov", "mkv", "avi", "webm", "m4v", "mts", "m2ts", "ts", "wmv", "flv", "mpg", "mpeg", "3gp", "ogv"] {
        assert!(VIDEO_EXTS.contains(&e), "{e}");
        assert!(framestep::is_video_path(Path::new(&format!("x/Clip.{}", e.to_uppercase()))), "{e} (upper case)");
    }
    assert!(!framestep::is_video_path(Path::new("notes.txt")));
    let hk = Hotkeys::default();
    assert_eq!(hk.binding(Action::OpenVideo), Some(KeyBinding { ctrl: true, ..KeyBinding::new(Key::O) }));
    assert_eq!(hk.binding(Action::OpenFolder), Some(KeyBinding { ctrl: true, shift: true, ..KeyBinding::new(Key::O) }));
    assert_eq!(hk.action_for(Key::O, true, false, false), Some(Action::OpenVideo));
    assert_eq!(hk.action_for(Key::O, true, true, false), Some(Action::OpenFolder));
    assert!(hk.tip("Open Video…", Action::OpenVideo).contains("Ctrl+O"));
    assert!(hk.tip("Open Folder…", Action::OpenFolder).contains("Ctrl+Shift+O"));
}

#[test]
fn browser_lists_project_folders_as_videos_and_never_moves_anything() {
    let dir = tmp("browse");
    std::fs::write(dir.join("loose.mp4"), b"x").unwrap();
    std::fs::write(dir.join("notes.txt"), b"x").unwrap();
    std::fs::create_dir(dir.join("plain")).unwrap();
    // a project folder
    let pd = dir.join("proj");
    std::fs::create_dir(&pd).unwrap();
    std::fs::write(pd.join("inside.mov"), b"yy").unwrap();
    std::fs::write(pd.join("framestep.json"), serde_json::to_vec(&ProjectData::new("inside.mov")).unwrap()).unwrap();
    // a folder with a marker whose video is missing is just a folder
    let broken = dir.join("broken");
    std::fs::create_dir(&broken).unwrap();
    std::fs::write(broken.join("framestep.json"), serde_json::to_vec(&ProjectData::new("gone.mp4")).unwrap()).unwrap();

    let before: Vec<String> = walk(&dir);
    let l = scan_folder(&dir).unwrap();
    assert_eq!(walk(&dir), before, "browsing changes nothing on disk");
    let sub: Vec<String> = l.subdirs.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
    assert_eq!(sub, vec!["broken", "plain"], "project folders are not listed as sub-folders");
    let proj = l.videos.iter().find(|v| v.is_project).expect("project tile");
    assert_eq!(proj.path, pd.join("inside.mov"));
    assert_eq!(proj.project_dir.as_deref(), Some(pd.as_path()));
    assert_eq!(proj.size, 2);
    let loose = l.videos.iter().find(|v| v.name == "loose.mp4").unwrap();
    assert!(!loose.is_project && loose.project_dir.is_none());
    assert_eq!(l.videos.len(), 2);
    assert!(dir.join("loose.mp4").is_file(), "loose video not moved");
}

#[derive(Debug)]
struct Dropped(PathBuf);
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn walk(d: &Path) -> Vec<String> {
    let mut out = vec![];
    fn rec(d: &Path, base: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            out.push(p.strip_prefix(base).unwrap().display().to_string());
            if p.is_dir() {
                rec(&p, base, out);
            }
        }
    }
    rec(d, d, &mut out);
    out.sort();
    out
}

#[test]
fn loose_video_asks_first_then_moves_and_dont_ask_again_is_remembered() {
    let mut r = Rig::loose("confirm");
    let video = r.dir.join("clip.mp4");
    assert!(r.app.st.settings.confirm_project_move, "default: ask");
    r.app.st.request_open_video(video.clone());
    assert!(r.app.st.move_confirm.is_some(), "asks before touching anything");
    assert!(video.is_file() && !r.proj().exists(), "nothing moved yet");
    assert!(r.app.st.player.is_none());
    // the dialog is drawn without trouble
    r.frame(vec![]);
    // Cancel changes nothing
    r.app.st.cancel_move_confirm();
    assert!(video.is_file() && r.app.st.move_confirm.is_none());
    // Move & Open with "Don't ask again"
    r.app.st.request_open_video(video.clone());
    r.app.st.move_confirm.as_mut().unwrap().dont_ask = true;
    r.app.st.accept_move_confirm();
    assert!(!video.exists(), "moved");
    assert!(r.proj().join("clip.mp4").is_file() && r.proj().join("framestep.json").is_file() && r.proj().join("Screenshots/annotations.json").is_file());
    assert!(!r.app.st.settings.confirm_project_move);
    let saved = framestep::settings::Settings::load_from(&r.app.st.settings_dir);
    assert!(!saved.confirm_project_move, "persisted");
    assert_eq!(r.app.st.player.as_ref().unwrap().path, r.proj().join("clip.mp4"));
    assert!(r.app.st.project.as_ref().unwrap().is_project_layout());
    // the browser shows the moved video as a project tile right away
    assert!(r.app.st.browser.videos.iter().any(|v| v.is_project && v.path == r.proj().join("clip.mp4")), "browser refreshed");
    assert!(!r.app.st.browser.videos.iter().any(|v| !v.is_project && v.name == "clip.mp4"));

    // a second loose video now opens without a prompt
    std::fs::copy(test_video(), r.dir.join("other.mp4")).unwrap();
    r.app.st.request_open_video(r.dir.join("other.mp4"));
    assert!(r.app.st.move_confirm.is_none());
    assert!(r.dir.join("other/other.mp4").is_file() && !r.dir.join("other.mp4").exists());
}

#[test]
fn a_video_inside_its_project_opens_directly_without_prompt_or_nesting() {
    let mut r = Rig::project("direct", 3);
    let before = walk(&r.dir);
    r.app.st.settings.confirm_project_move = true;
    r.app.st.request_open_video(r.proj().join("clip.mp4"));
    assert!(r.app.st.move_confirm.is_none(), "no prompt");
    assert_eq!(walk(&r.dir), before, "no nested project, nothing moved");
    assert!(r.app.st.project.as_ref().unwrap().is_project_layout());
}

#[test]
fn failed_move_shows_the_fallback_and_the_verified_copy_leaves_the_original_alone() {
    let mut r = Rig::loose("fail");
    r.app.st.settings.confirm_project_move = false;
    // a video that cannot be renamed (it does not exist): the OS error is reported, nothing is created
    let ghost = r.dir.join("ghost.mp4");
    r.app.st.request_open_video(ghost.clone());
    let f = r.app.st.move_failure.clone().expect("fallback dialog state");
    assert!(!f.message.is_empty());
    assert!(!r.dir.join("ghost").exists(), "no leftover project folder");
    r.frame(vec![]); // dialog renders
    r.app.st.cancel_move_failure();
    assert!(r.app.st.move_failure.is_none());

    // the fallback copy for a real video
    let video = r.dir.join("clip.mp4");
    let before = std::fs::read(&video).unwrap();
    r.app.st.move_failure = Some(framestep::state_open::MoveFailure { path: video.clone(), message: "simulated: cross-device link".into() });
    let target = tmp("copytarget");
    r.app.st.copy_into_project(video.clone(), &target);
    assert!(r.app.st.move_failure.is_none());
    assert_eq!(std::fs::read(&video).unwrap(), before, "original untouched");
    assert_eq!(std::fs::read(target.join("clip/clip.mp4")).unwrap(), before, "verified copy");
    assert!(target.join("clip/framestep.json").is_file());
    assert_eq!(r.app.st.player.as_ref().unwrap().path, target.join("clip/clip.mp4"));
    let _ = std::fs::remove_dir_all(target);
}

#[test]
fn dropping_videos_and_folders() {
    let mut r = Rig::loose("drop");
    r.app.st.settings.confirm_project_move = false;
    // a plain folder navigates the browser
    let plain = r.dir.join("plain");
    std::fs::create_dir(&plain).unwrap();
    r.app.st.handle_dropped(plain.clone());
    assert_eq!(r.app.st.browser.dir, framestep::clean_canonical(&plain));
    // a loose video goes through the project flow
    r.app.st.handle_dropped(r.dir.join("clip.mp4"));
    assert!(r.proj().join("clip.mp4").is_file());
    assert!(r.app.st.player.is_some());
    // dropping the project folder opens its video (browser moves to the parent)
    r.app.st.player = None;
    r.app.st.handle_dropped(r.proj());
    assert_eq!(r.app.st.player.as_ref().unwrap().path, framestep::clean_canonical(&r.proj()).join("clip.mp4"));
    assert_eq!(r.app.st.browser.dir, framestep::clean_canonical(&r.dir));
    // junk is ignored with a message
    std::fs::write(r.dir.join("a.txt"), b"x").unwrap();
    r.app.st.handle_dropped(r.dir.join("a.txt"));
    assert!(r.app.st.toast.is_some());

    // through a real UI pass: hovered files draw the overlay, dropped files open
    let mut r2 = Rig::loose("drop2");
    r2.app.st.settings.confirm_project_move = false;
    r2.frame_with(RawInput { hovered_files: vec![egui::HoveredFile::default()], ..Default::default() });
    let dropped: egui::DroppedFileHandle = std::sync::Arc::new(Dropped(r2.dir.join("clip.mp4")));
    r2.frame_with(RawInput { dropped_files: vec![dropped], ..Default::default() });
    assert!(r2.dir.join("clip/clip.mp4").is_file(), "dropped video opened through the project flow");
    assert!(r2.app.st.player.is_some());
}

// ------------------------------------------------------------------------------- 2. screenshots

#[test]
fn project_screenshots_capture_rescan_and_export_beside_the_virgin() {
    let mut r = Rig::project("shots", 12);
    r.app.st.settings.after_capture = AfterCapture::Stay;
    // a video-frame annotation must never leak into a screenshot
    r.app.st.add_annotation(EditTarget::VideoFrame(12), Kind::Rect { a: [10.0, 10.0], b: [100.0, 80.0] });
    r.app.st.focus_mode = FocusMode::TileGrid;
    let i = r.app.st.capture_crop(CropRect { x: 20, y: 10, w: 200, h: 120 }, 1.0).unwrap();
    assert_eq!(r.app.st.focus_mode, FocusMode::TileGrid, "Stay never changes the layout");
    let shot = &r.app.st.shots[i];
    assert_eq!(shot.png_path.parent().unwrap(), r.proj().join("Screenshots"));
    assert!(shot.png_path.is_file());
    let texts = framestep::pngmeta::read_png_text(&shot.png_path);
    assert_eq!(framestep::pngmeta::text_value(&texts, framestep::pngmeta::KEY_SHOT_ID).as_deref(), Some(shot.meta.uuid.as_str()));
    assert_eq!(framestep::pngmeta::text_value(&texts, framestep::pngmeta::KEY_ROLE).as_deref(), Some("virgin"));
    // v0.3: the stamp is burned into the clean PNG (named "<id> clean.png"), so the record has no annotations
    assert!(shot.meta.annotations.is_empty(), "blank: the stamp is in the pixels");
    assert!(shot.meta.stamp_burned_in);
    assert_eq!(framestep::pngmeta::text_value(&texts, framestep::pngmeta::KEY_STAMP_BURNED).as_deref(), Some("1"));
    assert!(shot.png_path.file_name().unwrap().to_string_lossy().ends_with(" clean.png"), "{:?}", shot.png_path);
    let uuid = shot.meta.uuid.clone();
    assert!(r.proj().join("Screenshots/annotations.json").is_file());
    assert!(!r.dir.join(".framestep").exists(), "no legacy folder for a project");

    // a second shot, then the user renames the first one in Explorer, deletes nothing yet
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 100, h: 60 }, 2.0).unwrap();
    r.app.st.select_shot(0);
    let old = r.app.st.shots[0].png_path.clone();
    let renamed = old.with_file_name("my best shot.png");
    std::fs::rename(&old, &renamed).unwrap();
    r.app.st.rescan_shots();
    assert_eq!(r.app.st.shots.len(), 2);
    assert_eq!(r.app.st.shots[r.app.st.selected.unwrap()].meta.uuid, uuid, "selection follows the shot by uuid");
    assert_eq!(r.app.st.shots[0].png_path, renamed);
    assert!(r.app.st.ensure_image(0).is_some(), "renamed PNG loads cleanly");

    // export goes beside the virgin and follows the new name (untouched stamp only -> "clean N", since v0.3)
    let dir = r.app.st.export_dir().unwrap();
    assert_eq!(dir, r.proj().join("Screenshots"));
    let out = r.app.st.export_shot(0, false, &dir).unwrap();
    assert_eq!(out.file_name().unwrap().to_string_lossy(), "my best shot clean 1.png");
    assert_eq!(r.app.st.shots.len(), 2, "exports are not picked up as screenshots by the rescan");

    // deleted PNG disappears, an externally added one shows up
    std::fs::remove_file(&renamed).unwrap();
    image::RgbaImage::from_pixel(30, 20, image::Rgba([1, 2, 3, 255])).save(r.proj().join("Screenshots/from outside.png")).unwrap();
    r.app.st.rescan_shots();
    let names: Vec<String> = r.app.st.shots.iter().map(|s| s.png_path.file_name().unwrap().to_string_lossy().to_string()).collect();
    assert_eq!(r.app.st.shots.len(), 2, "{names:?}");
    assert!(names.contains(&"from outside.png".to_string()));
    let ext = r.app.st.shots.iter().find(|s| s.png_path.ends_with("from outside.png")).unwrap();
    assert!(ext.meta.annotations.is_empty() && ext.meta.crop.w == 30);

    // deleting in the app removes the PNG and its record
    let idx = r.app.st.shots.iter().position(|s| s.png_path.ends_with("from outside.png")).unwrap();
    let p = r.app.st.shots[idx].png_path.clone();
    r.app.st.delete_shot(idx);
    assert!(!p.exists());
    assert!(r.app.st.project.as_ref().unwrap().load_manifest().shots.iter().all(|s| s.last_filename != "from outside.png"));
}

#[test]
fn reopening_a_project_restores_shots_flags_and_frame_annotations() {
    let mut r = Rig::project("reopen", 6);
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 64, h: 48 }, 1.0).unwrap();
    r.app.st.add_annotation(EditTarget::VideoFrame(6), Kind::Ellipse { a: [5.0, 5.0], b: [60.0, 40.0] });
    r.app.st.flush_dirty();
    let ctx = egui::Context::default();
    let mut app2 = FrameStepApp::new_for_test(&ctx, Some(r.proj().join("clip.mp4")), Some(6));
    assert_eq!(app2.st.shots.len(), 1);
    assert_eq!(app2.st.frame_annotations.get(&6).map(|v| v.len()), Some(1));
    assert_eq!(app2.st.flags.items.len(), 1);
    assert_eq!(app2.st.flags.items[0].label, "Annotation 1");
    assert_eq!(app2.st.selected, Some(0));
    app2.st.player = None;
}

// ------------------------------------------------------------------- 3. video-frame annotations

#[test]
fn frame_annotations_follow_their_frame_and_drive_the_auto_flag() {
    let mut r = Rig::project("frameann", 8);
    let t = EditTarget::VideoFrame(8);
    assert_eq!(r.app.st.edit_target(), Some(t), "a paused video can be annotated");
    r.app.st.add_annotation(t, Kind::Rect { a: [10.0, 10.0], b: [90.0, 70.0] });
    assert_eq!(r.flag_labels(), vec!["Annotation 1"]);
    assert!(r.app.st.flags.items[0].auto_annotation && !r.app.st.flags.items[0].auto_renamed);
    // persisted at once
    let j = r.project_json();
    assert_eq!(j["frame_annotations"]["8"].as_array().unwrap().len(), 1);
    assert_eq!(j["flags"].as_array().unwrap().len(), 1);
    assert_eq!(j["next_annotation_flag"], 2);
    // a second annotation on the same frame does not add a flag
    r.app.st.add_annotation(t, Kind::Line { from: [0.0, 0.0], to: [50.0, 50.0] });
    assert_eq!(r.app.st.flags.items.len(), 1);
    // undo twice: the last one removes the auto flag
    assert!(r.app.st.can_undo(t));
    r.app.st.undo(t);
    assert_eq!(r.app.st.flags.items.len(), 1);
    r.app.st.undo(t);
    assert!(r.app.st.flags.items.is_empty(), "all annotations gone -> auto flag removed");
    assert!(r.project_json()["frame_annotations"].as_object().map(|o| o.is_empty()).unwrap_or(true));
    // redo brings the annotation back with a fresh number (numbers are never reused)
    r.app.st.redo(t);
    assert_eq!(r.flag_labels(), vec!["Annotation 2"]);
    // a renamed flag stays when the annotations are deleted
    let id = r.app.st.flags.items[0].id;
    r.app.st.rename_flag(id, "tail slap");
    r.app.st.editor.selected = Some(r.app.st.anns_of(t)[0].id);
    assert!(r.app.st.delete_selected(t));
    assert!(r.app.st.anns_of(t).is_empty());
    assert_eq!(r.flag_labels(), vec!["tail slap"]);

    // histories are per frame
    r.goto(9);
    assert_eq!(r.app.st.edit_target(), Some(EditTarget::VideoFrame(9)));
    assert!(!r.app.st.can_undo(EditTarget::VideoFrame(9)));
    assert!(r.app.st.anns_of(EditTarget::VideoFrame(9)).is_empty(), "annotations only show on their exact frame");
    r.app.st.add_annotation(EditTarget::VideoFrame(9), Kind::Arrow { from: [1.0, 1.0], to: [60.0, 60.0] });
    assert!(r.app.st.can_undo(EditTarget::VideoFrame(8)) && r.app.st.can_undo(EditTarget::VideoFrame(9)));
}

#[test]
fn overlay_is_only_rendered_on_the_exact_frame_and_a_badge_marks_it() {
    let mut r = Rig::project("overlay", 4);
    r.app.st.add_annotation(EditTarget::VideoFrame(4), Kind::Rect { a: [10.0, 10.0], b: [100.0, 80.0] });
    let (w, h) = r.app.st.video_dims().unwrap();
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w as f32, h as f32));
    let ctx = r.ctx.clone();
    assert!(r.app.st.overlay_tex_for(&ctx, EditTarget::VideoFrame(4), rect, rect).is_some());
    assert!(r.app.st.overlay_tex_for(&ctx, EditTarget::VideoFrame(5), rect, rect).is_none(), "other frames draw nothing");
    r.frame(vec![]); // pane (with the "Annotated (1)" badge) renders fine
    r.goto(5);
    r.frame(vec![]);
    assert_eq!(r.app.st.frame_annotations.get(&4).map(|v| v.len()), Some(1));
}

#[test]
fn picking_a_tool_pauses_a_playing_video() {
    let mut r = Rig::project("toolpause", 2);
    r.app.st.player.as_mut().unwrap().play();
    assert!(r.app.st.player.as_ref().unwrap().is_playing());
    assert_eq!(r.app.st.edit_target(), None, "no annotating while playing");
    assert!(matches!(r.app.st.tool_target(), Some(EditTarget::VideoFrame(_))), "but the tools stay usable");
    r.app.st.select_tool(Tool::Rect);
    assert!(!r.app.st.player.as_ref().unwrap().is_playing(), "paused so the frame can be annotated right away");
    assert_eq!(r.app.st.editor.tool, Tool::Rect);
    assert!(matches!(r.app.st.edit_target(), Some(EditTarget::VideoFrame(_))));
}

#[test]
fn drawing_with_the_mouse_on_a_paused_video_creates_a_frame_annotation() {
    let mut r = Rig::project("mousedraw", 7);
    r.app.st.select_tool(Tool::Rect);
    let a = r.video_pt([50.0, 40.0]);
    let b = r.video_pt([200.0, 150.0]);
    r.drag(a, b);
    let anns = r.app.st.frame_annotations.get(&7).expect("annotation stored on frame 7");
    assert_eq!(anns.len(), 1);
    assert!(matches!(anns[0].kind, Kind::Rect { .. }));
    assert_eq!(r.flag_labels(), vec!["Annotation 1"]);
    assert_eq!(r.project_json()["frame_annotations"]["7"].as_array().unwrap().len(), 1);
    // an accidental click with the tool leaves nothing behind (no annotation, no flag, no undo step)
    r.click(r.video_pt([300.0, 200.0]));
    assert_eq!(r.app.st.frame_annotations.get(&7).unwrap().len(), 1);
    assert_eq!(r.app.st.flags.items.len(), 1);
    // capture still takes the untouched pixels
    r.app.st.settings.after_capture = AfterCapture::Stay;
    r.app.st.capture_crop(CropRect { x: 0, y: 0, w: 320, h: 180 }, 1.0).unwrap();
    assert_eq!(r.app.st.shots.last().unwrap().meta.annotations.len(), 0, "stamp is burned in, nothing else");
}

// ------------------------------------------------------------------------- 4. inline text editing

#[test]
fn inline_edit_commit_discard_and_undo() {
    let mut r = Rig::project("inline", 3);
    let t = EditTarget::VideoFrame(3);
    // new text starts empty and is discarded (with its undo step and without an auto flag) when left empty
    let id = r.app.st.begin_inline_new(t, [30.0, 30.0]);
    assert_eq!(r.app.st.editor.inline_edit, Some(id));
    assert!(r.app.st.editor.inline_edit_is_new && r.app.st.editor.inline_edit_focus);
    assert!(r.app.st.flags.items.is_empty(), "an empty new text is not an annotation yet");
    r.app.st.set_inline_text("   ");
    assert!(r.app.st.commit_inline_edit());
    assert!(r.app.st.anns_of(t).is_empty());
    assert!(!r.app.st.can_undo(t), "its undo step is gone too");
    assert!(r.app.st.flags.items.is_empty() && r.app.st.editor.inline_edit.is_none());

    // typed text is kept; one undo step covers the whole edit
    let id = r.app.st.begin_inline_new(t, [30.0, 30.0]);
    r.app.st.set_inline_text("h");
    r.app.st.set_inline_text("hello");
    r.app.st.commit_inline_edit();
    assert_eq!(r.flag_labels(), vec!["Annotation 1"], "committed text counts");
    assert!(matches!(&r.app.st.anns_of(t)[0].kind, Kind::Text { text, .. } if text == "hello"));
    assert_eq!(r.app.st.editor.selected, Some(id));
    // editing it again in place, then undo restores the old text
    assert!(r.app.st.begin_inline_edit(t, id));
    r.app.st.set_inline_text("hello world");
    r.app.st.commit_inline_edit();
    assert!(matches!(&r.app.st.anns_of(t)[0].kind, Kind::Text { text, .. } if text == "hello world"));
    r.app.st.undo(t);
    assert!(matches!(&r.app.st.anns_of(t)[0].kind, Kind::Text { text, .. } if text == "hello"));
    r.app.st.redo(t);
    assert!(matches!(&r.app.st.anns_of(t)[0].kind, Kind::Text { text, .. } if text == "hello world"));
    // an edit that changes nothing leaves no undo step
    r.app.st.begin_inline_edit(t, id);
    r.app.st.commit_inline_edit();
    r.app.st.undo(t);
    assert!(matches!(&r.app.st.anns_of(t)[0].kind, Kind::Text { text, .. } if text == "hello"), "the no-op edit added no step");
    // non-text objects cannot be edited in place
    let rid = r.app.st.add_annotation(t, Kind::Rect { a: [0.0, 0.0], b: [20.0, 20.0] });
    assert!(!r.app.st.begin_inline_edit(t, rid));
    assert!(!r.app.st.enter_inline_on_selected());
}

#[test]
fn inline_edit_works_on_the_screenshot_stamp_and_sidebar_text_stays_in_sync() {
    let mut r = Rig::project("stamp", 5);
    r.app.st.settings.after_capture = AfterCapture::Stay;
    r.app.st.capture_crop_v02_style(CropRect { x: 0, y: 0, w: 200, h: 120 }, 1.0).unwrap();
    r.app.st.focus_mode = FocusMode::ScreenshotOnly;
    let t = r.app.st.edit_target().unwrap();
    assert_eq!(t, EditTarget::Shot(0));
    let stamp = r.app.st.anns_of(t)[0].clone();
    assert_eq!(stamp.role, Role::Stamp);
    assert!(r.app.st.begin_inline_edit(t, stamp.id));
    assert!(r.app.st.shots[0].rev > 0);
    r.app.st.set_inline_text("renamed stamp");
    r.app.st.commit_inline_edit();
    assert!(matches!(&r.app.st.anns_of(t)[0].kind, Kind::Text { text, .. } if text == "renamed stamp"));
    assert_eq!(r.app.st.anns_of(t)[0].role, Role::Stamp, "still the stamp");
    r.app.st.flush_dirty();
    let m = r.app.st.project.as_ref().unwrap().load_manifest();
    assert!(matches!(&m.shots[0].annotations[0].kind, Kind::Text { text, .. } if text == "renamed stamp"), "saved to Screenshots/annotations.json");
    // the sidebar path changes the same annotation
    r.app.st.editor.selected = Some(stamp.id);
    r.app.st.set_selected(t, "text", |a| {
        if let Kind::Text { text, .. } = &mut a.kind {
            *text = "from sidebar".into();
        }
    });
    assert!(matches!(&r.app.st.anns_of(t)[0].kind, Kind::Text { text, .. } if text == "from sidebar"));
}

#[test]
fn enter_and_double_click_edit_text_in_place_on_the_canvas_and_hotkeys_stay_quiet() {
    let mut r = Rig::project("canvasedit", 10);
    let t = EditTarget::VideoFrame(10);
    let id = r.app.st.add_annotation(t, Kind::Text { pos: [40.0, 40.0], text: "note".into(), size: 0.06, bg: None });
    r.frame(vec![]);
    // Enter on the selected text starts the in-place editor
    assert_eq!(r.app.st.editor.selected, Some(id));
    r.key(Key::Enter, Modifiers::NONE);
    assert_eq!(r.app.st.editor.inline_edit, Some(id));
    assert!(!r.app.st.editor.inline_edit_is_new);
    // let it get focus, then type: the text changes live and Space/S/F do not trigger hotkeys
    for _ in 0..4 {
        r.frame(vec![]);
    }
    let playing_before = r.app.st.player.as_ref().unwrap().is_playing();
    r.frame(vec![Event::Text("!".into())]);
    r.key(Key::Space, Modifiers::NONE);
    r.key(Key::S, Modifiers::NONE);
    r.key(Key::F, Modifiers::NONE);
    assert_eq!(r.app.st.player.as_ref().unwrap().is_playing(), playing_before, "Space did not toggle playback while typing");
    assert_eq!(r.app.st.capture, framestep::state_shots::CaptureState::Idle, "S did not start a capture");
    assert!(r.app.st.flags.items.iter().all(|f| f.frame != 10 || f.auto_annotation), "F did not add a flag");
    assert!(r.app.st.editor.inline_edit.is_some(), "still editing");
    // Ctrl+Enter commits
    r.key(Key::Enter, Modifiers::COMMAND);
    assert!(r.app.st.editor.inline_edit.is_none());
    let Kind::Text { text, .. } = &r.app.st.anns_of(t)[0].kind else { panic!() };
    assert!(text.starts_with("note"), "{text:?}");
    // double-click on the text enters the editor again; Esc commits
    r.frame(vec![]);
    r.app.st.editor.selected = None;
    let p = r.video_pt([45.0, 45.0]);
    r.click(p);
    r.click(p);
    assert_eq!(r.app.st.editor.inline_edit, Some(id), "double-click edits in place");
    r.key(Key::Escape, Modifiers::NONE);
    assert!(r.app.st.editor.inline_edit.is_none(), "Esc commits");
    assert!(r.app.st.player.is_some() && !r.app.st.fullscreen, "the double-click did not toggle full screen");
}

#[test]
fn text_tool_places_empty_text_and_clicking_elsewhere_commits_and_discards_it() {
    let mut r = Rig::project("texttool", 11);
    r.app.st.select_tool(Tool::Text);
    let p = r.video_pt([60.0, 60.0]);
    r.click(p);
    let id = r.app.st.editor.inline_edit.expect("editor opened right away");
    assert!(r.app.st.editor.inline_edit_is_new);
    assert_eq!(r.app.st.editor.tool, Tool::Text, "v0.3: on a video frame Text stays the tool, so the next click places the next text");
    assert!(matches!(&r.app.st.anns_of(EditTarget::VideoFrame(11))[0].kind, Kind::Text { text, .. } if text.is_empty()));
    for _ in 0..3 {
        r.frame(vec![]);
    }
    // click far away on the canvas: commits; still empty -> discarded
    r.click(r.video_pt([400.0, 250.0]));
    assert!(r.app.st.editor.inline_edit.is_none());
    assert!(r.app.st.anns_of(EditTarget::VideoFrame(11)).iter().all(|a| a.id != id), "empty new text discarded");
    assert!(r.app.st.flags.items.is_empty());
    assert!(!r.app.st.can_undo(EditTarget::VideoFrame(11)));
}

#[test]
fn leaving_the_frame_commits_the_inline_edit_and_drops_the_selection() {
    let mut r = Rig::project("leave", 13);
    let t = EditTarget::VideoFrame(13);
    let id = r.app.st.begin_inline_new(t, [20.0, 20.0]);
    r.app.st.set_inline_text("keep me");
    r.goto(14);
    assert!(r.app.st.editor.inline_edit.is_none(), "stepping away commits");
    assert!(r.app.st.anns_of(t).iter().any(|a| a.id == id), "text was kept");
    assert_eq!(r.app.st.editor.selected, None, "selection belongs to the old frame");
    assert_eq!(r.flag_labels(), vec!["Annotation 1"]);
}

#[test]
fn screenshots_folder_is_rescanned_periodically_but_not_while_editing() {
    let mut r = Rig::project("periodic", 5);
    r.app.st.settings.after_capture = AfterCapture::Stay;
    r.app.st.capture_crop_v02_style(CropRect { x: 0, y: 0, w: 80, h: 50 }, 1.0).unwrap();
    r.app.st.capture_crop_v02_style(CropRect { x: 0, y: 0, w: 90, h: 50 }, 2.0).unwrap();
    r.app.st.select_shot(1);
    let uuid = r.app.st.shots[1].meta.uuid.clone();
    let p = r.app.st.shots[0].png_path.clone();
    std::fs::rename(&p, p.with_file_name("first.png")).unwrap();
    let base = r.app.st.now;
    // too early: nothing happens
    r.app.st.update_timers(base + 0.5);
    assert_eq!(r.app.st.shots[0].png_path, p);
    // while a text is being typed the rescan waits
    r.app.st.focus_mode = FocusMode::ScreenshotOnly;
    let id = r.app.st.anns_of(EditTarget::Shot(1))[0].id;
    r.app.st.begin_inline_edit(EditTarget::Shot(1), id);
    r.app.st.update_timers(base + 3.0);
    assert_eq!(r.app.st.shots[0].png_path, p, "no rescan while editing in place");
    r.app.st.commit_inline_edit();
    r.app.st.update_timers(base + 6.0);
    assert!(r.app.st.shots[0].png_path.ends_with("first.png"), "picked up the rename");
    assert_eq!(r.app.st.shots[r.app.st.selected.unwrap()].meta.uuid, uuid, "selection kept");
    // an unchanged folder is not re-read
    let sig = r.app.st.scan_sig.clone();
    r.app.st.update_timers(base + 9.0);
    assert_eq!(r.app.st.scan_sig, sig);
}
