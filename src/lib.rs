//! FrameStep core library: frame-accurate decoding, playback clock, audio output,
//! folder browsing and the egui application. The binary in `main.rs` is a thin wrapper;
//! the headless frame-accuracy tests in `tests/` use the same `media` module.

pub mod actions;
pub mod annotations;
pub mod app;
pub mod browser;
pub mod cli;
pub mod editor;
pub mod export;
pub mod flags;
pub mod hotkeys;
pub mod media;
pub mod playback;
pub mod player;
pub mod pngmeta;
pub mod project;
pub mod render;
pub mod settings;
pub mod shot_ops;
pub mod state_annot;
pub mod shots;
pub mod state_flags;
pub mod state_ops;
pub mod state_open;
pub mod state_save;
pub mod state_update;
pub mod state_view;
pub mod update;
pub mod state_shots;
pub mod tile_select;
pub mod ui;
pub mod view;

/// Video file extensions shown in the folder browser (lower case, no dot).
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "mov", "avi", "webm", "mpg", "mpeg", "mpe", "m2v", "wmv", "asf", "mts",
    "m2ts", "ts", "flv", "3gp", "3g2", "ogv", "ogm", "vob", "mxf", "divx", "f4v", "dv",
];

/// `canonicalize`, but without the `\\?\` verbatim prefix Windows adds (ugly in the UI and not
/// understood by every API).
pub fn clean_canonical(p: &std::path::Path) -> std::path::PathBuf {
    let c = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let s = c.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        std::path::PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        std::path::PathBuf::from(rest)
    } else {
        c
    }
}

pub fn is_video_path(p: &std::path::Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}
