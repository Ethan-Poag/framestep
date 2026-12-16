//! Media layer: everything that touches FFmpeg.

pub mod audio;
pub mod decoder;
pub mod index;
pub mod thumbnail;
pub mod timebase;
pub mod worker;

use std::sync::Once;

static INIT: Once = Once::new();

/// Initialise FFmpeg once (idempotent). Silences FFmpeg's own logging below error level.
pub fn init() {
    INIT.call_once(|| {
        ffmpeg_next::init().expect("ffmpeg init failed");
        ffmpeg_next::util::log::set_level(ffmpeg_next::util::log::Level::Error);
    });
}

pub type Result<T> = std::result::Result<T, String>;

pub(crate) fn err<E: std::fmt::Display>(ctx: &str) -> impl FnOnce(E) -> String + '_ {
    move |e| format!("{ctx}: {e}")
}
