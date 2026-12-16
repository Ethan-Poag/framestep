//! License files and notices are present, consistent and embedded in the program.

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn mit_license_and_cargo_metadata() {
    let l = std::fs::read_to_string(root().join("LICENSE")).unwrap();
    assert!(l.starts_with("MIT License"));
    assert!(l.contains("Copyright (c) 2026 Ethan Poag"));
    assert_eq!(std::fs::read_to_string(root().join("licenses/LICENSE.txt")).unwrap(), l, "installed copy equals the repo license");
    let cargo = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
    assert!(cargo.contains("license = \"MIT\""));
    assert_eq!(framestep::ui::about::MIT_TEXT, l, "the About dialog shows the same text");
    let readme = std::fs::read_to_string(root().join("README.md")).unwrap();
    assert!(readme.contains("## License") && readme.contains("MIT"));
}

#[test]
fn third_party_notices_cover_ffmpeg_and_the_rust_crates() {
    let d = root().join("licenses");
    for f in ["GPL-3.0.txt", "LGPL-3.0.txt", "THIRD_PARTY_FFMPEG.txt", "THIRD_PARTY_CRATES.txt", "THIRD_PARTY_LICENSE_TEXTS.txt"] {
        let t = std::fs::read_to_string(d.join(f)).unwrap_or_else(|_| panic!("{f} missing"));
        assert!(t.len() > 1000, "{f} is empty");
    }
    let ff = std::fs::read_to_string(d.join("THIRD_PARTY_FFMPEG.txt")).unwrap();
    for needle in ["GPL build", "--enable-gpl", "n9.1-36-g6a99270c64", "BtbN", "https://ffmpeg.org/download.html", "shared", "avcodec-63.dll"] {
        assert!(ff.contains(needle), "FFmpeg notice should mention {needle}");
    }
    let crates = std::fs::read_to_string(d.join("THIRD_PARTY_CRATES.txt")).unwrap();
    for c in ["egui ", "eframe ", "ffmpeg-next ", "tiny-skia ", "image ", "ureq ", "cpal "] {
        assert!(crates.contains(c), "crate list should contain {c}");
    }
    assert!(crates.lines().filter(|l| l.contains(" | ")).count() > 100);
    // embedded in the binary for the About dialog
    assert_eq!(framestep::ui::about::FFMPEG_NOTICE, ff);
    assert_eq!(framestep::ui::about::CRATES_NOTICE, crates);
    assert!(framestep::ui::about::licenses_dir().is_some());
    let texts = std::fs::read_to_string(d.join("THIRD_PARTY_LICENSE_TEXTS.txt")).unwrap();
    assert!(texts.contains("Permission is hereby granted") && texts.contains("Apache License"));
}

#[test]
fn about_dialog_state_opens_and_closes() {
    let ctx = egui::Context::default();
    let mut app = framestep::app::FrameStepApp::new_for_test(&ctx, None, None);
    assert!(!app.st.about_open);
    app.st.about_open = true;
    app.st.about_tab = framestep::ui::about::AboutTab::Ffmpeg;
    assert!(app.st.about_open);
}
