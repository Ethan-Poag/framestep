use framestep::settings::{Settings, SETTINGS_VERSION};
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("framestep-v020mig-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn write(dir: &PathBuf, text: &str) {
    std::fs::write(Settings::path_in(dir), text).unwrap();
}
fn v(ver: u32, text: f32, stamp: f32) -> String {
    format!(r#"{{"version":{ver},"annotation":{{"text_size":{text:?}}},"stamp":{{"font_size":{stamp:?}}}}}"#)
}
fn disk(dir: &PathBuf) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(Settings::path_in(dir)).unwrap()).unwrap()
}
fn bak(dir: &PathBuf) -> PathBuf {
    dir.join("settings.json.v2.bak")
}

#[test]
fn version_is_4() {
    assert_eq!(SETTINGS_VERSION, 4);
}

#[test]
fn v2_untouched_defaults_migrate() {
    let dir = tmp("defaults");
    let old = v(2, 6.0, 0.0);
    write(&dir, &old);
    let s = Settings::load_from(&dir);
    assert_eq!((s.annotation.text_size, s.stamp.font_size, s.version), (3.0, 0.0, 4));
    let d = disk(&dir);
    assert_eq!(d["version"], 4);
    assert_eq!(d["annotation"]["text_size"], 3.0);
    assert_eq!(d["stamp"]["font_size"], 0.0);
    assert_eq!(std::fs::read_to_string(bak(&dir)).unwrap(), old);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v2_deliberate_values_are_kept() {
    for (text, stamp) in [(8.0, 0.0), (8.0, 5.5), (3.0, 4.0), (8.0, 4.0)] {
        let dir = tmp("custom");
        write(&dir, &v(2, text, stamp));
        let s = Settings::load_from(&dir);
        assert_eq!((s.annotation.text_size, s.stamp.font_size, s.version), (text, stamp, 4));
        assert_eq!(disk(&dir)["version"], 4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn v2_text_default_with_changed_stamp() {
    let dir = tmp("mixed");
    write(&dir, &v(2, 6.0, 5.5));
    let s = Settings::load_from(&dir);
    assert_eq!((s.annotation.text_size, s.stamp.font_size), (3.0, 5.5));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v3_file_keeps_its_text_size_and_is_only_stepped_to_v4() {
    let dir = tmp("v3");
    let old = v(3, 6.0, 0.0);
    write(&dir, &old);
    let s = Settings::load_from(&dir);
    assert_eq!((s.annotation.text_size, s.version), (6.0, 4));
    assert!(!bak(&dir).exists(), "no v2 backup for a v3 file");
    assert_eq!(std::fs::read_to_string(dir.join("settings.json.v3.bak")).unwrap(), old);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn runs_once_and_user_six_afterwards_is_kept() {
    let dir = tmp("once");
    write(&dir, &v(2, 6.0, 0.0));
    let mut s = Settings::load_from(&dir);
    assert_eq!(s.annotation.text_size, 3.0);
    assert_eq!(Settings::load_from(&dir).annotation.text_size, 3.0);
    s.annotation.text_size = 6.0;
    s.save_to(&dir).unwrap();
    assert_eq!(Settings::load_from(&dir).annotation.text_size, 6.0);
    assert_eq!(Settings::load_from(&dir).annotation.text_size, 6.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn existing_v2_backup_is_not_overwritten() {
    let dir = tmp("bak");
    std::fs::write(bak(&dir), "keep me").unwrap();
    write(&dir, &v(2, 6.0, 0.0));
    Settings::load_from(&dir);
    assert_eq!(std::fs::read_to_string(bak(&dir)).unwrap(), "keep me");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_version_is_treated_as_current_and_not_migrated() {
    let dir = tmp("nover");
    let raw = r#"{"annotation":{"text_size":6.0}}"#;
    write(&dir, raw);
    let s = Settings::load_from(&dir);
    assert_eq!((s.version, s.annotation.text_size), (4, 6.0));
    assert_eq!(std::fs::read_to_string(Settings::path_in(&dir)).unwrap(), raw);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v1_pixel_file_ends_at_v4_and_follows_the_same_rule() {
    let dir = tmp("v1");
    write(&dir, r#"{"version":1,"annotation":{"text_size":60.0},"stamp":{"font_size":0.0}}"#);
    let s = Settings::load_from(&dir);
    assert_eq!((s.version, s.annotation.text_size, s.stamp.font_size), (4, 20.0, 0.0));
    assert_eq!(disk(&dir)["version"], 4);
    assert!(dir.join("settings.json.v1.bak").exists());
    // Converted value that happens to be exactly 6.0 follows the v2 -> v3 rule (-> 3.0).
    let mut m = Settings::default();
    m.version = 1;
    m.annotation.text_size = 6.0;
    m.migrate_v2_to_v3();
    assert_eq!((m.annotation.text_size, m.version), (3.0, 4));
    let _ = std::fs::remove_dir_all(&dir);
}
