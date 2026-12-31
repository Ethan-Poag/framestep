//! Milestone 4: flags (add / edit / delete / jump / next / previous) and whole-project
//! persistence (flags + screenshots + annotations come back when the video is reopened).

use framestep::annotations::Kind;
use framestep::app::FrameStepApp;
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
    let dir = std::env::temp_dir().join(format!("framestep-m4-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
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
        assert!(t0.elapsed() < Duration::from_secs(20), "timeout waiting for frame {frame}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn open_app(video: &Path, frame: usize) -> FrameStepApp {
    let ctx = egui::Context::default();
    let mut app = FrameStepApp::new_for_test(&ctx, Some(video.to_path_buf()), Some(frame));
    wait_frame(&mut app, frame);
    app
}

fn goto(app: &mut FrameStepApp, n: usize) {
    app.st.player.as_mut().unwrap().goto_frame(n);
    wait_frame(app, n);
}

#[test]
fn add_rename_recolour_delete_flags() {
    let video = temp_copy("cfr30_gop12_bframes.mp4", "crud");
    let mut app = open_app(&video, 45);
    let a = app.st.add_flag_here("").unwrap();
    assert_eq!(app.st.flags.get(a).unwrap().frame, 45);
    assert_eq!(app.st.flags.get(a).unwrap().label, "Flag 1");
    assert!((app.st.flags.get(a).unwrap().time - 1.5).abs() < 1e-6);
    goto(&mut app, 100);
    let b = app.st.add_flag_here("breach").unwrap();
    app.st.rename_flag(a, "spout");
    app.st.set_flag_color(b, [1, 2, 3, 255]);
    assert_eq!(app.st.flags.get(a).unwrap().label, "spout");
    assert_eq!(app.st.flags.get(b).unwrap().color, [1, 2, 3, 255]);
    app.st.flag_editing = Some(b);
    app.st.delete_flag(b);
    assert!(app.st.flags.get(b).is_none());
    assert_eq!(app.st.flag_editing, None, "editor closes when its flag is deleted");
    assert_eq!(app.st.flags.items.len(), 1);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn jump_next_previous_move_the_player_to_exact_frames() {
    let video = temp_copy("cfr30_gop12_bframes.mp4", "nav");
    let mut app = open_app(&video, 0);
    for f in [30usize, 95, 140] {
        app.st.add_flag_at(f, "");
    }
    // next from frame 0
    let id = app.st.next_flag().unwrap();
    assert_eq!(app.st.flags.get(id).unwrap().frame, 30);
    wait_frame(&mut app, 30);
    app.st.next_flag().unwrap();
    wait_frame(&mut app, 95);
    app.st.next_flag().unwrap();
    wait_frame(&mut app, 140);
    assert!(app.st.next_flag().is_none(), "no flag after the last one");
    app.st.prev_flag().unwrap();
    wait_frame(&mut app, 95);
    app.st.prev_flag().unwrap();
    wait_frame(&mut app, 30);
    assert!(app.st.prev_flag().is_none());
    // jumping pauses playback and lands exactly (also from the middle of a GOP boundary)
    let id = app.st.flags.items[1].id;
    app.st.player.as_mut().unwrap().play();
    app.st.jump_to_flag(id);
    assert!(!app.st.player.as_ref().unwrap().is_playing());
    wait_frame(&mut app, 95);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn flags_persist_across_reopen() {
    let video = temp_copy("cfr30_gop12_bframes.mp4", "persist-flags");
    let mut app = open_app(&video, 10);
    app.st.add_flag_at(10, "first");
    let b = app.st.add_flag_at(120, "second").unwrap();
    app.st.rename_flag(b, "second (renamed)");
    app.st.set_flag_color(b, [9, 8, 7, 255]);
    let saved = app.st.flags.items.clone();
    let json = std::fs::read_to_string(app.st.project.as_ref().unwrap().video_json("cfr30_gop12_bframes.mp4")).unwrap();
    assert!(json.contains("second (renamed)") && json.contains("\"frame_count\": 180"));
    drop(app);
    let app2 = open_app(&video, 0);
    assert_eq!(app2.st.flags.items, saved);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn whole_project_round_trip_flags_screenshots_annotations() {
    let video = temp_copy("ntsc2997_opengop.mp4", "whole");
    let mut app = open_app(&video, 100);
    app.st.add_flag_here("whale blow");
    let idx = app.st.capture_crop(CropRect { x: 20, y: 10, w: 200, h: 120 }, 0.0).unwrap();
    app.st.editor.color = [0, 255, 0, 255];
    app.st.add_annotation(idx, Kind::Ellipse { a: [20.0, 20.0], b: [120.0, 90.0] });
    app.st.add_annotation(idx, Kind::Text { pos: [10.0, 90.0], text: "dorsal fin".into(), size: 0.1, bg: None });
    app.st.flush_dirty();
    // second video state in the same folder must not leak into this one
    let flags = app.st.flags.items.clone();
    let shot = app.st.shots[idx].meta.clone();
    let pristine = app.st.ensure_image(idx).unwrap();
    drop(app);

    let mut app2 = open_app(&video, 5);
    assert_eq!(app2.st.flags.items, flags);
    assert_eq!(app2.st.shots.len(), 1);
    assert_eq!(app2.st.shots[0].meta, shot);
    assert_eq!(*app2.st.ensure_image(0).unwrap(), *pristine);
    assert_eq!(app2.st.shots[0].meta.annotations.len(), 2); // ellipse + text (the stamp is burned into the PNG)
    // reopening and changing nothing must not alter the files
    let before = std::fs::read(app2.st.project.as_ref().unwrap().shot_json(&shot.id)).unwrap();
    drop(app2);
    let app3 = open_app(&video, 5);
    let after = std::fs::read(app3.st.project.as_ref().unwrap().shot_json(&shot.id)).unwrap();
    assert_eq!(before, after);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}

#[test]
fn flags_are_kept_per_video_in_a_shared_folder() {
    let a = temp_copy("cfr30_gop12_bframes.mp4", "multi");
    let folder = a.parent().unwrap().to_path_buf();
    let b = folder.join("second.mp4");
    std::fs::copy(root().join("testdata/cfr30_longgop.mp4"), &b).unwrap();
    let mut app = open_app(&a, 10);
    app.st.add_flag_at(10, "only in A");
    drop(app);
    let mut app = open_app(&b, 20);
    assert!(app.st.flags.items.is_empty(), "flags of A must not show up in B");
    app.st.add_flag_at(20, "only in B");
    drop(app);
    let app = open_app(&a, 0);
    assert_eq!(app.st.flags.items.len(), 1);
    assert_eq!(app.st.flags.items[0].label, "only in A");
    assert!(folder.join(".framestep/videos").read_dir().unwrap().count() == 2);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn corrupt_or_foreign_json_is_ignored_not_fatal() {
    let video = temp_copy("cfr30_gop12_bframes.mp4", "corrupt");
    let dir = video.parent().unwrap().join(".framestep/videos");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cfr30_gop12_bframes.mp4.json"), "{ this is not json").unwrap();
    let shots = video.parent().unwrap().join(".framestep/shots");
    std::fs::create_dir_all(&shots).unwrap();
    std::fs::write(shots.join("junk.json"), "[1,2,3]").unwrap();
    let mut app = open_app(&video, 3);
    assert!(app.st.flags.items.is_empty());
    assert!(app.st.shots.is_empty());
    // and the app keeps working: adding a flag overwrites the broken file
    app.st.add_flag_here("ok");
    drop(app);
    let app = open_app(&video, 0);
    assert_eq!(app.st.flags.items.len(), 1);
    let _ = std::fs::remove_dir_all(video.parent().unwrap());
}
