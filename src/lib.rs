//! FrameStep core library: frame-accurate decoding, playback clock, audio output,
//! folder browsing and the egui application. The binary in `main.rs` is a thin wrapper;
//! the headless frame-accuracy tests in `tests/` use the same `media` module.

//pub mod app;
//pub mod browser;
pub mod media;
pub mod playback;
//pub mod ui;

/// Video file extensions shown in the folder browser (lower case, no dot).
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "mov", "avi", "webm", "mpg", "mpeg", "mpe", "m2v", "wmv", "asf", "mts",
    "m2ts", "ts", "flv", "3gp", "3g2", "ogv", "ogm", "vob", "mxf", "divx", "f4v", "dv",
];

pub fn is_video_path(p: &std::path::Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}
