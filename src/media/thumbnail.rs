//! Thumbnail + quick probe for the folder browser (runs on a background thread).

use super::decoder::pack_rgba;
use super::{err, Result};
use ffmpeg_next as ffmpeg;
use ffmpeg::format::Pixel;
use ffmpeg::software::scaling;
use std::path::Path;

pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub duration_secs: f64,
    pub video_width: u32,
    pub video_height: u32,
    pub codec: String,
}

/// Decode one frame (at ~10% of the duration, to skip black intros) and scale it to fit
/// inside `max_w` x `max_h`.
pub fn make_thumbnail(path: &Path, max_w: u32, max_h: u32) -> Result<Thumb> {
    super::init();
    let duration = {
        let ictx = ffmpeg::format::input(&path).map_err(err("open"))?;
        ictx.duration().max(0) as f64 / ffmpeg::ffi::AV_TIME_BASE as f64
    };
    // Try the 10% mark first, then fall back to the very start.
    let attempts: &[f64] = if duration > 1.0 { &[0.1, 0.0] } else { &[0.0] };
    let mut last_err = String::from("no frame");
    for frac in attempts {
        match thumb_at(path, duration, duration * frac, max_w, max_h) {
            Ok(t) => return Ok(t),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn thumb_at(path: &Path, duration: f64, at_secs: f64, max_w: u32, max_h: u32) -> Result<Thumb> {
    let mut ictx = ffmpeg::format::input(&path).map_err(err("open"))?;
    let (si, params) = {
        let s = ictx.streams().best(ffmpeg::media::Type::Video).ok_or("no video stream")?;
        (s.index(), s.parameters())
    };
    let mut decoder = ffmpeg::codec::context::Context::from_parameters(params)
        .map_err(err("params"))?
        .decoder()
        .video()
        .map_err(err("decoder"))?;
    if at_secs > 0.0 {
        let ts = (at_secs * ffmpeg::ffi::AV_TIME_BASE as f64) as i64;
        ictx.seek(ts, ..ts).map_err(err("seek"))?;
    }
    let mut raw = ffmpeg::frame::Video::empty();
    let mut got = false;
    for (stream, packet) in ictx.packets() {
        if stream.index() != si {
            continue;
        }
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        if decoder.receive_frame(&mut raw).is_ok() {
            got = true;
            break;
        }
    }
    if !got {
        let _ = decoder.send_eof();
        got = decoder.receive_frame(&mut raw).is_ok();
    }
    if !got {
        return Err("could not decode a frame".into());
    }
    let (vw, vh) = (raw.width(), raw.height());
    let scale = (max_w as f64 / vw as f64).min(max_h as f64 / vh as f64).min(1.0);
    let (tw, th) = (((vw as f64 * scale) as u32).max(2) & !1, ((vh as f64 * scale) as u32).max(2) & !1);
    let mut sws = scaling::Context::get(raw.format(), vw, vh, Pixel::RGBA, tw, th, scaling::Flags::AREA)
        .map_err(err("scaler"))?;
    let mut out = ffmpeg::frame::Video::empty();
    sws.run(&raw, &mut out).map_err(err("scale"))?;
    Ok(Thumb {
        width: tw,
        height: th,
        rgba: pack_rgba(&out),
        duration_secs: duration,
        video_width: vw,
        video_height: vh,
        codec: decoder.id().name().to_string(),
    })
}
