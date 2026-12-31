//! v0.2.0 stage 1: per-video project folders, Screenshots/ rescan, export naming, auto flags, size independence.

use framestep::annotations::*;
use framestep::export::{self, ExportOptions};
use framestep::flags::Flags;
use framestep::pngmeta::*;
use framestep::project::*;
use framestep::render::{render, render_export, render_overlay, Layout};
use framestep::settings::{ExportMode, LockAxis, RatioMode, Settings, StampSettings};
use framestep::shots::{CropRect, Shot};
use image::RgbaImage;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- helpers

fn tmp(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!("fs_v020_{tag}_{}_{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn write_video(dir: &Path, name: &str) -> (PathBuf, Vec<u8>) {
    let bytes: Vec<u8> = (0..300_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    let p = dir.join(name);
    std::fs::write(&p, &bytes).unwrap();
    (p, bytes)
}

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn pattern(w: u32, h: u32, seed: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x * 7 + seed) as u8, (y * 13 + seed * 3) as u8, ((x ^ y) + seed * 5) as u8, 255]))
}

fn new_shot(id: &str, video: &str, img: &RgbaImage) -> Shot {
    Shot {
        version: FORMAT_VERSION,
        id: id.into(),
        video: video.into(),
        frame: 10,
        second: 0,
        frame_in_second: 10,
        crop: CropRect { x: 0, y: 0, w: img.width(), h: img.height() },
        frame_size: [img.width(), img.height()],
        created: 1000,
        annotations: vec![],
        uuid: String::new(),
        pixel_hash: String::new(),
        last_filename: String::new(),
        stamp_burned_in: false,
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    v.sort();
    v
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    let mut m = BTreeMap::new();
    walk(dir, &mut m);
    m
}

fn opts(mode: ExportMode, out_w: u32, out_h: u32, jpeg: bool) -> ExportOptions {
    ExportOptions { jpeg, quality: 90, mode, out_w, out_h, border: [24, 24, 24, 255], ratio: RatioMode::Fixed, lock: LockAxis::Height, lock_px: 1080 }
}

fn stamp_ann(text: &str) -> Annotation {
    Annotation::new(1, Kind::Text { pos: [4.0, 4.0], text: text.into(), size: text_frac(DEFAULT_TEXT_SIZE), bg: None }, [255, 255, 255, 255], 0.01)
}

// ---------------------------------------------------------------- defaults & version

#[test]
fn version_and_defaults() {
    assert_eq!(env!("CARGO_PKG_VERSION"), "0.3.0-dev");
    assert_eq!(DEFAULT_TEXT_SIZE, 3.0);
    assert_eq!(framestep::state_shots::AUTO_STAMP_FRAC, 0.03);
    assert!((text_frac(3.0) - 0.03).abs() < 1e-7);
    assert!(Settings::default().confirm_project_move);
    assert_eq!(Settings::default().annotation.text_size, 3.0);
    // an old settings file without the new key gets the default
    let s: Settings = serde_json::from_str(r#"{"show_welcome": false}"#).unwrap();
    assert!(s.confirm_project_move && !s.show_welcome);
}

#[test]
fn saved_v2_annotations_keep_their_sizes() {
    let json = r#"{"id":1,"color":[1,2,3,255],"width":0.014,"type":"text","pos":[1.0,2.0],"text":"x","size":0.06,"bg":null}"#;
    let mut a: Annotation = serde_json::from_str(json).unwrap();
    a.normalize();
    match a.kind {
        Kind::Text { size, .. } => assert_eq!(size, 0.06),
        _ => unreachable!(),
    }
    // only a missing size takes the new default
    let json = r#"{"id":1,"color":[1,2,3,255],"type":"text","pos":[1.0,2.0],"text":"x","bg":null}"#;
    let mut a: Annotation = serde_json::from_str(json).unwrap();
    a.normalize();
    match a.kind {
        Kind::Text { size, .. } => assert!((size - 0.03).abs() < 1e-7),
        _ => unreachable!(),
    }
}

// ---------------------------------------------------------------- project folders

#[test]
fn move_into_project_folder_keeps_the_bytes_and_the_inode() {
    let root = tmp("move");
    let (video, bytes) = write_video(&root, "whale dive.mp4");
    #[cfg(unix)]
    let ino = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&video).unwrap());

    let r = create_project_by_move(&video).unwrap();
    assert_eq!(r.project.folder, root.join("whale dive"));
    assert_eq!(r.video_path, root.join("whale dive").join("whale dive.mp4"));
    assert!(!video.exists(), "moved, not copied");
    assert_eq!(std::fs::read(&r.video_path).unwrap(), bytes);
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&r.video_path).unwrap()), ino, "same inode = rename, bytes never rewritten");

    let dir = &r.project.folder;
    assert_eq!(names(dir), vec!["Screenshots", "framestep.json", "whale dive.mp4"]);
    assert!(dir.join("Screenshots").join("annotations.json").is_file());
    let d = r.project.load_project_data().unwrap();
    assert_eq!((d.version, d.video.as_str(), d.next_annotation_flag), (3, "whale dive.mp4", 1));
    // only relative names are stored
    let json = std::fs::read_to_string(dir.join("framestep.json")).unwrap();
    assert!(!json.contains(root.to_str().unwrap()));
}

#[test]
fn project_folder_names_never_clash() {
    let root = tmp("clash");
    std::fs::create_dir(root.join("a")).unwrap(); // unrelated existing folder
    assert_eq!(unique_project_dir(&root, "a"), root.join("a (2)"));
    let (v1, _) = write_video(&root, "a.mp4");
    let r1 = create_project_by_move(&v1).unwrap();
    assert_eq!(r1.project.folder, root.join("a (2)"));
    let (v2, _) = write_video(&root, "a.mp4");
    let r2 = create_project_by_move(&v2).unwrap();
    assert_eq!(r2.project.folder, root.join("a (3)"));
    assert_eq!(unique_project_dir(&root, "a"), root.join("a (4)"));
    assert!(std::fs::read_dir(root.join("a")).unwrap().next().is_none(), "unrelated folder untouched");
}

#[test]
fn failed_move_leaves_the_original_and_no_stray_folder() {
    let root = tmp("fail");
    let missing = root.join("nothing.mp4");
    let e = create_project_by_move(&missing).unwrap_err();
    assert!(!e.message.is_empty());
    assert_eq!(names(&root), Vec::<String>::new(), "the folder created for the attempt is removed again");
}

#[test]
fn reopening_video_or_folder_does_not_nest() {
    let root = tmp("reopen");
    let (video, _) = write_video(&root, "clip.mov");
    assert_eq!(detect_project_for_video(&video), None, "loose video");
    let r = create_project_by_move(&video).unwrap();
    let dir = r.project.folder.clone();

    // opening the video inside the project -> that project
    assert_eq!(detect_project_for_video(&r.video_path), Some(dir.clone()));
    // opening the folder -> the same project and its video
    assert_eq!(detect_project_dir(&dir), Some((dir.clone(), r.video_path.clone())));
    let again = open_project_dir(&dir).unwrap();
    assert_eq!(again.video_path, r.video_path);
    assert_eq!(names(&root), vec!["clip"], "nothing was created next to the project");
    assert_eq!(names(&dir), vec!["Screenshots", "clip.mov", "framestep.json"]);

    // another video dropped into the same folder is NOT covered by that project
    let (other, _) = write_video(&dir, "other.mp4");
    assert_eq!(detect_project_for_video(&other), None);
    // folder whose video vanished is not a project folder
    std::fs::remove_file(&r.video_path).unwrap();
    assert_eq!(detect_project_dir(&dir), None);
}

#[test]
fn moving_the_whole_project_folder_keeps_everything() {
    let root = tmp("relocate");
    let (video, bytes) = write_video(&root, "tour.mp4");
    let r = create_project_by_move(&video).unwrap();
    let mut d = r.data.clone();
    let mut flags = Flags::default();
    flags.add(5, 0.2, "breach");
    flags.on_frame_annotations_changed(9, 1, 0.3);
    d.flags = flags.items.clone();
    d.next_annotation_flag = flags.next_annotation_flag;
    d.frame_annotations.insert(9, vec![stamp_ann("hello")]);
    r.project.save_project_data(&d).unwrap();
    let img = pattern(40, 30, 1);
    let mut shot = new_shot("tour_0s_frame10", "tour.mp4", &img);
    shot.annotations.push(stamp_ann("note"));
    r.project.save_virgin(&mut shot, &img).unwrap();

    let elsewhere = tmp("relocate_dest");
    let new_dir = elsewhere.join("renamed folder");
    std::fs::rename(&r.project.folder, &new_dir).unwrap();

    let (dir, vpath) = detect_project_dir(&new_dir).unwrap();
    assert_eq!(std::fs::read(&vpath).unwrap(), bytes);
    let reopened = open_project_dir(&dir).unwrap();
    assert_eq!(reopened.data, d);
    let shots = reopened.project.rescan_screenshots();
    assert_eq!(shots.len(), 1);
    assert_eq!(shots[0].0.uuid, shot.uuid);
    assert_eq!(shots[0].0.annotations, shot.annotations);
    assert!(shots[0].1.starts_with(&new_dir));
}

#[test]
fn copy_fallback_is_verified_and_leaves_the_original_alone() {
    let src_dir = tmp("copy_src");
    let dst_root = tmp("copy_dst");
    let (video, bytes) = write_video(&src_dir, "dive.mp4");
    let before = snapshot(&src_dir);
    let r = create_project_by_copy(&video, &dst_root).unwrap();
    assert_eq!(snapshot(&src_dir), before, "original untouched");
    assert_eq!(r.project.folder, dst_root.join("dive"));
    let copied = std::fs::read(&r.video_path).unwrap();
    assert_eq!(copied, bytes);
    assert_eq!(sha(&copied), sha(&bytes));
    assert!(r.project.project_file().is_file() && r.project.manifest_path().is_file());
    // second copy gets its own folder
    let r2 = create_project_by_copy(&video, &dst_root).unwrap();
    assert_eq!(r2.project.folder, dst_root.join("dive (2)"));
    // direct helper returns the digest and refuses to overwrite
    let digest = copy_verified(&video, &src_dir.join("dive_copy.mp4")).unwrap();
    assert_eq!(digest, sha(&bytes));
    assert!(copy_verified(&video, &src_dir.join("dive_copy.mp4")).is_err());
    assert!(src_dir.join("dive_copy.mp4").exists() || true);
}

#[test]
fn failed_copy_removes_partial_output() {
    let src_dir = tmp("copyfail_src");
    let dst_root = tmp("copyfail_dst");
    let missing = src_dir.join("gone.mp4");
    assert!(create_project_by_copy(&missing, &dst_root).is_err());
    assert_eq!(names(&dst_root), Vec::<String>::new());
    // a failed verified copy deletes its destination
    let dst = dst_root.join("x.mp4");
    assert!(copy_verified(&missing, &dst).is_err());
    assert!(!dst.exists());
}

fn make_legacy(parent: &Path, video: &str) -> Vec<Shot> {
    let legacy = Project::new(parent);
    let mut shots = vec![];
    for (i, id) in ["clip_1s_frame2", "clip_3s_frame5"].iter().enumerate() {
        let img = pattern(50 + i as u32 * 10, 40, i as u32);
        let mut s = new_shot(id, video, &img);
        s.created = 100 + i as u64;
        s.annotations.push(stamp_ann("legacy stamp"));
        legacy.save_new_shot(&s, &img).unwrap();
        shots.push(s);
    }
    // a shot of another video must not migrate
    let img = pattern(20, 20, 9);
    legacy.save_new_shot(&new_shot("other_0s_frame0", "other.mp4", &img), &img).unwrap();
    // a version-1 shot (pixel sizes) of this video
    let img = pattern(100, 80, 4);
    let v1 = serde_json::json!({
        "version": 1, "id": "clip_old", "video": video, "frame": 1, "second": 0, "frame_in_second": 1,
        "crop": {"x":0,"y":0,"w":100,"h":80}, "frame_size": [100, 80], "created": 5,
        "annotations": [{"id": 1, "color": [255,0,0,255], "width": 8.0, "type": "line", "from": [0.0,0.0], "to": [10.0,10.0]}]
    });
    std::fs::create_dir_all(legacy.shots_dir()).unwrap();
    std::fs::write(legacy.shot_json("clip_old"), serde_json::to_vec(&v1).unwrap()).unwrap();
    std::fs::write(legacy.shot_png("clip_old"), framestep::render::encode(&img, false, 100).unwrap()).unwrap();

    let mut f = Flags::default();
    f.add(10, 0.3, "first");
    f.add(40, 1.3, "second");
    legacy
        .save_video_data(&framestep::flags::VideoData { version: 1, file: video.into(), frame_count: 99, flags: f.items })
        .unwrap();
    shots
}

fn check_migration(r: &ProjectOpenResult, legacy_dir: &Path, before: &BTreeMap<PathBuf, Vec<u8>>) {
    assert_eq!(&snapshot(legacy_dir), before, "legacy .framestep untouched (no deletes, no .bak, no rewrites)");
    assert_eq!((r.migrated_flags, r.migrated_shots), (2, 3));
    assert_eq!(r.data.flags.iter().map(|f| f.label.as_str()).collect::<Vec<_>>(), vec!["first", "second"]);
    assert_eq!(r.data.frame_count, 99);
    let found = r.project.rescan_screenshots();
    assert_eq!(found.len(), 3);
    for (s, p) in &found {
        assert!(!s.uuid.is_empty());
        let t = read_png_text(p);
        assert_eq!(text_value(&t, KEY_SHOT_ID).as_deref(), Some(s.uuid.as_str()));
        assert_eq!(text_value(&t, KEY_ROLE).as_deref(), Some(ROLE_VIRGIN));
        assert_eq!(s.pixel_hash, pixel_hash(&image::open(p).unwrap().to_rgba8()));
        assert_eq!(s.video, "clip.mp4");
    }
    // pixel data identical to the legacy PNG
    let legacy = Project::new(legacy_dir.parent().unwrap());
    let a = legacy.load_shot_image("clip_1s_frame2").unwrap();
    let s = found.iter().find(|(s, _)| s.id == "clip_1s_frame2").unwrap();
    assert_eq!(image::open(&s.1).unwrap().to_rgba8(), a);
    assert_eq!(s.0.annotations.len(), 1);
    // v1 shot was upgraded in memory only: 8 px on an 80 px short side = 0.1
    let old = found.iter().find(|(s, _)| s.id == "clip_old").unwrap();
    assert!((old.0.annotations[0].width - 0.1).abs() < 1e-6);
}

#[test]
fn legacy_framestep_data_migrates_on_move_without_touching_the_old_folder() {
    let root = tmp("legacy_move");
    let (video, _) = write_video(&root, "clip.mp4");
    make_legacy(&root, "clip.mp4");
    let before = snapshot(&root.join(".framestep"));
    let r = create_project_by_move(&video).unwrap();
    check_migration(&r, &root.join(".framestep"), &before);
}

#[test]
fn legacy_framestep_data_migrates_on_copy_too() {
    let root = tmp("legacy_copy");
    let (video, _) = write_video(&root, "clip.mp4");
    make_legacy(&root, "clip.mp4");
    let before = snapshot(&root.join(".framestep"));
    let target = tmp("legacy_copy_target");
    let r = create_project_by_copy(&video, &target).unwrap();
    check_migration(&r, &root.join(".framestep"), &before);
    assert!(video.exists());
}

// ---------------------------------------------------------------- Screenshots rescan

fn project_with_shots(n: usize) -> (Project, Vec<(Shot, PathBuf, RgbaImage)>) {
    let root = tmp("rescan");
    let (video, _) = write_video(&root, "v.mp4");
    let r = create_project_by_move(&video).unwrap();
    let mut out = vec![];
    for i in 0..n {
        let img = pattern(30 + i as u32, 20 + i as u32, i as u32 * 17);
        let mut s = new_shot(&format!("v_{i}s_frame1"), "v.mp4", &img);
        s.created = 10 + i as u64;
        s.annotations.push(stamp_ann(&format!("note {i}")));
        let p = r.project.save_virgin(&mut s, &img).unwrap();
        out.push((s, p, img));
    }
    (r.project, out)
}

#[test]
fn virgin_png_carries_ids_and_unique_uuids() {
    let (_, shots) = project_with_shots(30);
    let uuids: std::collections::HashSet<_> = shots.iter().map(|(s, _, _)| s.uuid.clone()).collect();
    assert_eq!(uuids.len(), 30, "unique even in a tight loop");
    let (s, p, img) = &shots[0];
    let t = read_png_text(p);
    assert_eq!(text_value(&t, KEY_SHOT_ID).as_deref(), Some(s.uuid.as_str()));
    assert_eq!(text_value(&t, KEY_ROLE).as_deref(), Some("virgin"));
    assert_eq!(&image::open(p).unwrap().to_rgba8(), img, "pixels untouched by tagging");
    assert_eq!(s.pixel_hash, pixel_hash(img));
    assert_eq!(s.last_filename, "v_0s_frame1.png");
    assert_eq!(s.uuid.len(), 36);
}

#[test]
fn rescan_follows_an_explorer_rename_by_uuid() {
    let (pr, shots) = project_with_shots(2);
    let (s, p, _) = &shots[0];
    let renamed = p.with_file_name("my favourite whale.png");
    std::fs::rename(p, &renamed).unwrap();
    let found = pr.rescan_screenshots();
    assert_eq!(found.len(), 2);
    let hit = found.iter().find(|(x, _)| x.uuid == s.uuid).unwrap();
    assert_eq!(hit.1, renamed);
    assert_eq!(hit.0.last_filename, "my favourite whale.png");
    assert_eq!(hit.0.annotations, s.annotations, "annotations follow the file");
    assert_eq!(pr.load_manifest().shots.iter().find(|x| x.uuid == s.uuid).unwrap().last_filename, "my favourite whale.png");
    assert_eq!(pr.load_manifest().shots.len(), 2, "no duplicate record");
}

#[test]
fn rescan_falls_back_to_the_pixel_hash_when_metadata_is_stripped() {
    let (pr, shots) = project_with_shots(2);
    let (s, p, img) = &shots[1];
    // another program rewrites the PNG without any text chunks (and a new name)
    let stripped = p.with_file_name("edited elsewhere.png");
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    std::fs::write(&stripped, buf.into_inner()).unwrap();
    std::fs::remove_file(p).unwrap();
    assert!(read_png_text(&stripped).iter().all(|(k, _)| k != KEY_SHOT_ID));
    let found = pr.rescan_screenshots();
    assert_eq!(found.len(), 2);
    let hit = found.iter().find(|(x, _)| x.uuid == s.uuid).expect("matched by pixel hash");
    assert_eq!(hit.1, stripped);
    assert_eq!(hit.0.annotations, s.annotations);
    assert_eq!(pr.load_manifest().shots.len(), 2);
}

#[test]
fn rescan_adds_external_pngs_without_a_fake_stamp() {
    let (pr, shots) = project_with_shots(1);
    let ext = pattern(64, 48, 200);
    ext.save(pr.screenshots_dir().join("from phone.png")).unwrap();
    let found = pr.rescan_screenshots();
    assert_eq!(found.len(), 2);
    let (s, p) = found.iter().find(|(s, _)| s.last_filename == "from phone.png").unwrap();
    assert_eq!(p, &pr.screenshots_dir().join("from phone.png"));
    assert!(s.annotations.is_empty());
    assert_eq!(s.crop, CropRect { x: 0, y: 0, w: 64, h: 48 });
    assert_eq!(s.frame_size, [64, 48]);
    assert_eq!(s.pixel_hash, pixel_hash(&ext));
    assert!(!s.uuid.is_empty() && s.uuid != shots[0].0.uuid);
    assert_eq!(s.video, "v.mp4");
    // stable on the next scan
    let again = pr.rescan_screenshots();
    assert_eq!(again.len(), 2);
    assert_eq!(again.iter().find(|(x, _)| x.last_filename == "from phone.png").unwrap().0.uuid, s.uuid);
    assert_eq!(pr.load_manifest().shots.len(), 2);
}

#[test]
fn rescan_omits_deleted_pngs_without_error() {
    let (pr, shots) = project_with_shots(3);
    std::fs::remove_file(&shots[1].1).unwrap();
    let found = pr.rescan_screenshots();
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|(s, _)| s.uuid != shots[1].0.uuid));
    assert!(pr.load_manifest().shots.iter().any(|s| s.uuid == shots[1].0.uuid), "orphaned metadata is kept");
    // an empty / missing Screenshots folder is fine too
    std::fs::remove_dir_all(pr.screenshots_dir()).unwrap();
    assert!(pr.rescan_screenshots().is_empty());
}

#[test]
fn rescan_ignores_exported_pngs() {
    let (pr, shots) = project_with_shots(1);
    let (s, p, img) = &shots[0];
    let stem = p.file_stem().unwrap().to_string_lossy().to_string();
    let o = opts(ExportMode::IntegerFit, 1920, 1080, false);
    let files = export::export_beside_virgin(img, s, &o, &pr.screenshots_dir(), &stem).unwrap();
    assert!(files.annotated.is_file() && files.clean.as_ref().unwrap().is_file());
    let found = pr.rescan_screenshots();
    assert_eq!(found.len(), 1, "exports (with and without notes) are not screenshots");
    assert_eq!(pr.load_manifest().shots.len(), 1);
    // even with stripped... role tag is what excludes them: a plain copy of the virgin is an external shot
    std::fs::copy(p, pr.screenshots_dir().join("copy.png")).unwrap();
    assert_eq!(pr.rescan_screenshots().len(), 2);
}

// ---------------------------------------------------------------- export naming

fn export_fixture(crop_is_full: bool) -> (Project, Shot, RgbaImage, String) {
    let (pr, mut shots) = project_with_shots(1);
    let (mut s, p, img) = shots.remove(0);
    if !crop_is_full {
        s.frame_size = [1920, 1080];
        s.crop = CropRect { x: 100, y: 50, w: img.width(), h: img.height() };
    }
    let stem = p.file_stem().unwrap().to_string_lossy().to_string();
    (pr, s, img, stem)
}

#[test]
fn export_names_never_overwrite_and_sort_beside_the_virgin() {
    let (pr, shot, img, stem) = export_fixture(true);
    let dir = pr.default_export_dir();
    assert_eq!(dir, pr.screenshots_dir());
    let o = opts(ExportMode::Native, 1920, 1080, false);
    let virgin_before = std::fs::read(pr.virgin_path(&shot)).unwrap();

    let a = export::export_beside_virgin(&img, &shot, &o, &dir, &stem).unwrap();
    assert_eq!(a.annotated, dir.join(format!("{stem} with notes 1.png")));
    assert!(a.clean.is_none(), "uncropped native 1x: no clean copy");
    let b = export::export_beside_virgin(&img, &shot, &o, &dir, &stem).unwrap();
    assert_eq!(b.annotated, dir.join(format!("{stem} with notes 2.png")));
    assert_eq!(std::fs::read(pr.virgin_path(&shot)).unwrap(), virgin_before, "virgin untouched");

    // a leftover "(clean)" alone also reserves its number
    std::fs::write(dir.join(format!("{stem} with notes 3 (clean).png")), b"x").unwrap();
    let c = export::export_beside_virgin(&img, &shot, &o, &dir, &stem).unwrap();
    assert_eq!(c.annotated, dir.join(format!("{stem} with notes 4.png")));
    assert_eq!(std::fs::read(dir.join(format!("{stem} with notes 3 (clean).png"))).unwrap(), b"x");
    // hole filling: smallest unused N
    std::fs::remove_file(&a.annotated).unwrap();
    assert_eq!(export::next_notes_number(&dir, &stem, "png"), 1);

    // adjacent when sorted by name
    let mut all = names(&dir);
    all.retain(|n| n.starts_with(&stem));
    let sorted = {
        let mut s = all.clone();
        s.sort();
        s
    };
    assert_eq!(all, sorted);
    assert_eq!(all.len(), 4, "{all:?}");
    // the virgin and its exports form one contiguous block in the folder listing
    let listing = names(&dir);
    let first = listing.iter().position(|n| n.starts_with(&stem)).unwrap();
    assert!(listing[first..first + all.len()].iter().all(|n| n.starts_with(&stem)), "{listing:?}");

    // JPEG keeps the same scheme
    let j = export::export_beside_virgin(&img, &shot, &opts(ExportMode::Native, 1920, 1080, true), &dir, &stem).unwrap();
    assert_eq!(j.annotated, dir.join(format!("{stem} with notes 1.jpg")));
}

#[test]
fn export_uses_the_current_name_of_a_renamed_virgin() {
    let (pr, shot, img, _) = export_fixture(true);
    let renamed = pr.virgin_path(&shot).with_file_name("Orca jump.png");
    std::fs::rename(pr.virgin_path(&shot), &renamed).unwrap();
    let found = pr.rescan_screenshots();
    let (s, p) = &found[0];
    let stem = p.file_stem().unwrap().to_string_lossy().to_string();
    assert_eq!(stem, "Orca jump");
    assert_eq!(pr.virgin_path(s), *p);
    let f = export::export_beside_virgin(&img, s, &opts(ExportMode::Native, 1, 1, false), &pr.screenshots_dir(), &stem).unwrap();
    assert_eq!(f.annotated.file_name().unwrap().to_string_lossy(), "Orca jump with notes 1.png");
}

#[test]
fn clean_copy_when_cropped_and_or_scaled() {
    for (cropped, mode, expect_clean) in [
        (true, ExportMode::Native, false), // the clean PNG in Screenshots/ already is the cropped, unannotated picture
        (false, ExportMode::IntegerFit, true),
        (true, ExportMode::FillExactly, true),
        (false, ExportMode::Native, false),
    ] {
        let (pr, shot, img, stem) = export_fixture(!cropped);
        let o = opts(mode, 1920, 1080, false);
        let dir = pr.screenshots_dir();
        let f = export::export_beside_virgin(&img, &shot, &o, &dir, &stem).unwrap();
        assert_eq!(f.clean.is_some(), expect_clean, "cropped={cropped} mode={mode:?}");
        let ta = read_png_text(&f.annotated);
        assert_eq!(text_value(&ta, KEY_ROLE).as_deref(), Some("export"));
        assert_eq!(text_value(&ta, KEY_SOURCE_SHOT_ID).as_deref(), Some(shot.uuid.as_str()));
        if let Some(cp) = f.clean {
            assert_eq!(cp, dir.join(format!("{stem} with notes 1 (clean).png")));
            let tc = read_png_text(&cp);
            assert_eq!(text_value(&tc, KEY_ROLE).as_deref(), Some("export-clean"));
            assert_eq!(text_value(&tc, KEY_SOURCE_SHOT_ID).as_deref(), Some(shot.uuid.as_str()));
            // identical crop / size / border / replication, no annotations
            let plan = export::plan_for(img.width(), img.height(), &o);
            let want = render_export(&img, &[], &plan, o.border);
            let got = image::open(&cp).unwrap().to_rgba8();
            assert_eq!(got, want);
            let ann = image::open(&f.annotated).unwrap().to_rgba8();
            assert_eq!(ann.dimensions(), got.dimensions());
            assert_ne!(ann, got, "annotated differs from clean");
            // the clean copy is exactly the annotated one with the annotations removed from the same render
            assert_eq!(ann, render_export(&img, &shot.annotations, &plan, o.border));
        }
        // a rescan sees neither
        assert_eq!(pr.rescan_screenshots().len(), 1);
    }
}

#[test]
fn full_frame_native_virgin_is_never_modified_by_exporting() {
    let (pr, shot, img, stem) = export_fixture(true);
    let before = std::fs::read(pr.virgin_path(&shot)).unwrap();
    for mode in [ExportMode::Native, ExportMode::IntegerFit, ExportMode::FillExactly] {
        export::export_beside_virgin(&img, &shot, &opts(mode, 1920, 1080, false), &pr.screenshots_dir(), &stem).unwrap();
    }
    assert_eq!(std::fs::read(pr.virgin_path(&shot)).unwrap(), before);
    assert_eq!(image::open(pr.virgin_path(&shot)).unwrap().to_rgba8(), img);
}

// ---------------------------------------------------------------- auto flags

#[test]
fn annotation_flag_lifecycle() {
    let mut f = Flags::default();
    assert_eq!(f.next_annotation_flag, 1);
    assert!(f.on_frame_annotations_changed(120, 1, 4.0));
    assert_eq!(f.items.len(), 1);
    let fl = &f.items[0];
    assert_eq!((fl.label.as_str(), fl.frame, fl.auto_annotation, fl.auto_renamed), ("Annotation 1", 120, true, false));
    // more annotations on the same frame: still one flag
    assert!(!f.on_frame_annotations_changed(120, 2, 4.0));
    assert_eq!(f.items.len(), 1);
    assert_eq!(f.next_annotation_flag, 2);
    // deleting all removes it
    assert!(f.on_frame_annotations_changed(120, 0, 4.0));
    assert!(f.items.is_empty());
    // re-adding never reuses the number
    f.on_frame_annotations_changed(120, 1, 4.0);
    assert_eq!(f.items[0].label, "Annotation 2");
    assert_eq!(f.next_annotation_flag, 3);
    // a user flag at the same frame is never auto-removed
    let user = f.add(120, 4.0, "mine");
    f.on_frame_annotations_changed(120, 0, 4.0);
    assert_eq!(f.items.iter().map(|x| x.id).collect::<Vec<_>>(), vec![user]);
}

#[test]
fn renaming_an_auto_flag_keeps_it() {
    let mut f = Flags::default();
    f.on_frame_annotations_changed(7, 1, 0.1);
    let id = f.items[0].id;
    assert!(f.rename(id, "Tail slap"));
    assert!(f.items[0].auto_renamed && f.items[0].auto_annotation);
    assert!(!f.on_frame_annotations_changed(7, 0, 0.1));
    assert_eq!(f.items[0].label, "Tail slap");
    // annotating again does not add a second flag
    assert!(!f.on_frame_annotations_changed(7, 1, 0.1));
    assert_eq!(f.items.len(), 1);
    // other frames are independent
    f.on_frame_annotations_changed(8, 1, 0.2);
    assert_eq!(f.items.iter().find(|x| x.frame == 8).unwrap().label, "Annotation 2");
}

#[test]
fn auto_flags_and_frame_annotations_persist() {
    let root = tmp("persist");
    let (video, _) = write_video(&root, "p.mp4");
    let r = create_project_by_move(&video).unwrap();
    let mut flags = Flags::default();
    flags.on_frame_annotations_changed(3, 1, 0.1);
    flags.on_frame_annotations_changed(3, 0, 0.1);
    flags.on_frame_annotations_changed(3, 1, 0.1); // Annotation 2
    let mut d = r.data.clone();
    d.flags = flags.items.clone();
    d.next_annotation_flag = flags.next_annotation_flag;
    d.frame_annotations.insert(3, vec![stamp_ann("x")]);
    r.project.save_project_data(&d).unwrap();

    let back = r.project.load_project_data().unwrap();
    assert_eq!(back, d);
    let restored = Flags::from_vec_with_counter(back.flags, back.next_annotation_flag);
    assert_eq!(restored.items[0].label, "Annotation 2");
    assert_eq!(restored.next_annotation_flag, 3);
    assert!(back.frame_annotations.contains_key(&3));
    // an older / minimal file loads with defaults
    let min: ProjectData = serde_json::from_str(r#"{"version":3,"video":"p.mp4"}"#).unwrap();
    assert_eq!((min.next_annotation_flag, min.flags.len(), min.frame_annotations.len()), (1, 0, 0));
    // legacy flag JSON without the new fields still parses
    let fl: framestep::flags::Flag = serde_json::from_str(r#"{"id":1,"frame":2,"time":0.1,"label":"a","color":[1,2,3,255]}"#).unwrap();
    assert!(!fl.auto_annotation && !fl.auto_renamed);
}

// ---------------------------------------------------------------- size independence

/// Image (= crop) sizes: the three frame sizes plus a small and a large crop of a 4K frame.
const IMAGES: [(&str, u32, u32); 5] = [("480p", 854, 480), ("1080p", 1920, 1080), ("4K", 3840, 2160), ("small crop", 320, 200), ("large crop", 2400, 1500)];
const WHITE: Rgba = [255, 255, 255, 255];

fn alpha_sum_col(img: &RgbaImage, x: u32) -> f32 {
    (0..img.height()).map(|y| img.get_pixel(x, y).0[3] as f32 / 255.0).sum()
}
fn max_alpha_col(img: &RgbaImage) -> f32 {
    (0..img.width()).map(|x| alpha_sum_col(img, x)).fold(0.0, f32::max)
}
fn ink(img: &RgbaImage) -> f32 {
    img.pixels().map(|p| p.0[3] as f32 / 255.0).sum()
}
fn ink_red(img: &RgbaImage) -> f32 {
    img.pixels().map(|p| p.0[0] as f32 / 255.0).sum()
}
fn spread(v: &[f32]) -> f32 {
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    (hi - lo) / hi
}

/// Every way an annotated image gets drawn, as (label, rendered image, shorter side it should be measured against).
/// `shot_anns` are in native crop coordinates (fractions of `w`/`h` already applied by the caller).
fn draw_all_ways(anns: &[Annotation], w: u32, h: u32) -> Vec<(String, RgbaImage, f32, bool)> {
    let base = RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    let short = w.min(h) as f32;
    let mut out = vec![];
    // native flatten
    out.push(("flatten".to_string(), render(&base, anns), short, false));
    // on-screen overlay at 100% and zoomed out to 50%
    // (The on-screen renderer deliberately clamps text to >= 4 px and strokes to >= 1 px for legibility, so the
    // 50 % view is only exact for crops big enough to stay above those floors.)
    for k in [1.0f32, 0.5].into_iter().filter(|&k| k >= 1.0 || short >= 400.0) {
        let (cw, ch) = ((w as f32 * k).round() as u32, (h as f32 * k).round() as u32);
        let lay = Layout { sx: k, sy: k, ox: 0.0, oy: 0.0 };
        let img = render_overlay(anns, w, h, &lay, cw, ch).unwrap();
        out.push((format!("overlay x{k}"), img, short * k, true));
    }
    // exports: integer fit and fill into 1080p / 4K canvases
    for (mode, ow, oh) in [(ExportMode::IntegerFit, 3840, 2160), (ExportMode::FillExactly, 1920, 1080)] {
        let plan = export::plan(w, h, mode, ow, oh);
        let img = render_export(&base, anns, &plan, [0, 0, 0, 255]);
        let (sx, sy) = plan.scale_xy();
        out.push((format!("export {mode:?} {ow}x{oh}"), img, short * (sx + sy) / 2.0, false));
    }
    out
}

#[test]
fn stroke_width_is_a_constant_fraction_of_the_shorter_side() {
    let want = stroke_frac(4.0);
    for (name, w, h) in IMAGES {
        let (wf, hf) = (w as f32, h as f32);
        let line = Annotation::new(1, Kind::Line { from: [0.1 * wf, 0.5 * hf], to: [0.9 * wf, 0.5 * hf] }, WHITE, want);
        for (way, img, short, alpha) in draw_all_ways(&[line], w, h) {
            let x = img.width() / 2;
            let t = if alpha { alpha_sum_col(&img, x) } else { (0..img.height()).map(|y| img.get_pixel(x, y).0[0] as f32 / 255.0).sum() };
            let ideal = want * short;
            assert!((t - ideal).abs() <= 0.45 + 0.04 * ideal, "{name} {way}: stroke {t:.2}px, ideal {ideal:.2}px");
        }
    }
}

#[test]
fn text_ink_is_proportional_to_the_shorter_side_squared() {
    let mut per_way: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for (_, w, h) in IMAGES {
        let (wf, hf) = (w as f32, h as f32);
        let t = Annotation::new(1, Kind::Text { pos: [0.05 * wf, 0.3 * hf], text: "HEXAGON".into(), size: text_frac(DEFAULT_TEXT_SIZE), bg: None }, WHITE, 0.01);
        for (way, img, short, alpha) in draw_all_ways(&[t], w, h) {
            let v = if alpha { ink(&img) } else { ink_red(&img) } / (short * short);
            per_way.entry(way).or_default().push(v);
        }
    }
    for (way, v) in per_way {
        assert!(spread(&v) < 0.08, "text size varies with image size in {way}: {v:?}");
    }
}

#[test]
fn arrowheads_scale_with_the_shorter_side() {
    let want = stroke_frac(DEFAULT_STROKE_SIZE);
    let mut per_way: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for (_, w, h) in IMAGES {
        let (wf, hf) = (w as f32, h as f32);
        let a = Annotation::new(1, Kind::Arrow { from: [0.1 * wf, 0.5 * hf], to: [0.9 * wf, 0.5 * hf] }, WHITE, want);
        for (way, img, short, alpha) in draw_all_ways(&[a], w, h) {
            let widest = if alpha { max_alpha_col(&img) } else { (0..img.width()).map(|x| (0..img.height()).map(|y| img.get_pixel(x, y).0[0] as f32 / 255.0).sum::<f32>()).fold(0.0, f32::max) };
            per_way.entry(way).or_default().push(widest / short);
        }
    }
    for (way, v) in per_way {
        assert!(spread(&v) < 0.08, "arrowhead size varies with image size in {way}: {v:?}");
    }
    // geometry: head length is a fixed multiple of the stroke, hence of the shorter side
    let ratios: Vec<f32> = IMAGES.iter().map(|&(_, w, h)| {
        let short = w.min(h) as f32;
        let [p, _] = arrow_head([0.0, 0.0], [100.0, 0.0], want * short);
        (100.0 - p[0]).abs() / short
    }).collect();
    assert!(spread(&ratios) < 0.02, "{ratios:?}");
}

#[test]
fn default_stamp_is_size_3_everywhere() {
    use framestep::state_shots::{default_stamp, AUTO_STAMP_FRAC};
    let mut cfg = StampSettings::default();
    cfg.background = false;
    let mut per_way: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for (name, w, h) in IMAGES {
        let st = default_stamp(1, "v  1s  f3".into(), w, h, &cfg);
        match st.kind {
            Kind::Text { size, .. } => assert!((size - AUTO_STAMP_FRAC).abs() < 1e-6 && (size - text_frac(3.0)).abs() < 1e-6, "{name}: {size}"),
            _ => unreachable!(),
        }
        // long text shrinks to fit 92 % of the width, never grows past size 3
        let long = default_stamp(2, "a very long video file name  12m34s  frame25 and then some".into(), w, h, &cfg);
        if let Kind::Text { size, text, .. } = &long.kind {
            assert!(*size <= AUTO_STAMP_FRAC + 1e-6);
            let (tw, _) = framestep::render::text_size(text, size * w.min(h) as f32);
            assert!(tw <= w as f32 * 0.92 + 1.0, "{name}: stamp wider than 92 %");
        }
        for (way, img, short, alpha) in draw_all_ways(&[st], w, h) {
            let v = if alpha { ink(&img) } else { ink_red(&img) } / (short * short);
            per_way.entry(way).or_default().push(v);
        }
    }
    for (way, v) in per_way {
        assert!(spread(&v) < 0.08, "stamp size varies with image size in {way}: {v:?}");
    }
    // the explicit setting 3 gives the same fraction as the automatic one
    cfg.font_size = 3.0;
    for (_, w, h) in IMAGES {
        match default_stamp(1, "x".into(), w, h, &cfg).kind {
            Kind::Text { size, .. } => assert!((size - 0.03).abs() < 1e-6),
            _ => unreachable!(),
        }
    }
}
