//! Processed video copy: re-encodes the dewarped frames as a NEW, clearly labelled file
//! (`<name>.dewarp-experimental.<ext>`). The source file is only ever opened for reading
//! (audio packets are stream-copied unchanged); the output path comes from
//! [`super::pathguard::reserve_output`], which can never return the source.

use super::DewarpResult;
use crate::media::timebase::FrameTable;
use ffmpeg_next as ffmpeg;
use ffmpeg::{codec, encoder, format, frame, media, Dictionary, Packet, Rational};
use ffmpeg::format::Pixel;
use ffmpeg::software::scaling;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    /// H.264 (libx264), constant rate factor, yuv420p
    H264Crf(u8),
    /// FFV1 lossless (RGB), always Matroska
    Ffv1Lossless,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    /// MP4 when the audio (if any) fits, otherwise Matroska
    Auto,
    Mp4,
    Mkv,
}

#[derive(Clone, Debug)]
pub struct VideoOpts {
    pub codec: VideoCodec,
    pub container: Container,
    pub watermark: bool,
    pub copy_audio: bool,
}

impl Default for VideoOpts {
    fn default() -> Self {
        Self { codec: VideoCodec::H264Crf(14), container: Container::Auto, watermark: true, copy_audio: true }
    }
}

/// Audio codecs that can be stream-copied into MP4.
const MP4_AUDIO: &[&str] = &["aac", "mp3", "ac3", "eac3", "alac"];

/// File extension for the processed copy given the source's audio codec name (if any).
pub fn choose_ext(o: &VideoOpts, src_audio_codec: Option<&str>) -> &'static str {
    if o.codec == VideoCodec::Ffv1Lossless {
        return "mkv";
    }
    match o.container {
        Container::Mp4 => "mp4",
        Container::Mkv => "mkv",
        Container::Auto => match src_audio_codec {
            Some(c) if o.copy_audio && !MP4_AUDIO.contains(&c) => "mkv",
            _ => "mp4",
        },
    }
}

/// Name of the source's best audio codec, if any.
pub fn source_audio_codec(src: &Path) -> Option<String> {
    crate::media::init();
    let ictx = format::input(&src).ok()?;
    let s = ictx.streams().best(media::Type::Audio)?;
    let id = s.parameters().id();
    Some(id.name().to_string())
}

fn rational_fps(fps: f64) -> (i32, i32) {
    for (n, d) in [(24000, 1001), (30000, 1001), (60000, 1001), (120000, 1001), (24, 1), (25, 1), (30, 1), (48, 1), (50, 1), (60, 1), (120, 1)] {
        if (fps - n as f64 / d as f64).abs() / fps < 0.001 {
            return (n, d);
        }
    }
    ((fps * 1000.0).round() as i32, 1000)
}

fn is_cfr(table: &FrameTable, first: usize, last: usize) -> bool {
    if last <= first + 1 {
        return true;
    }
    let (mut lo, mut hi) = (i64::MAX, i64::MIN);
    for n in first..last {
        let d = table.pts[n + 1] - table.pts[n];
        lo = lo.min(d);
        hi = hi.max(d);
    }
    hi - lo <= 1
}

fn burn_watermark(img: &mut image::RgbaImage) {
    let size = (img.height() as f32 * 0.028).clamp(11.0, 36.0);
    let text = "FrameStep experimental dewarp - processed copy, not original";
    let w = super::export::text_width(text, size) as i32;
    let x = (img.width() as i32 - w - 12).max(4);
    let y = (img.height() as f32 - size * 1.7).max(2.0) as i32;
    super::export::draw_label(img, x, y, size, text, [255, 214, 64]);
}

fn set_dst_colorspace(ctx: &mut scaling::Context, bt709: bool) {
    unsafe {
        let src = ffmpeg::ffi::sws_getCoefficients(ffmpeg::ffi::SWS_CS_DEFAULT as i32);
        let dst = ffmpeg::ffi::sws_getCoefficients(if bt709 { ffmpeg::ffi::SWS_CS_ITU709 as i32 } else { ffmpeg::ffi::SWS_CS_DEFAULT as i32 });
        ffmpeg::ffi::sws_setColorspaceDetails(ctx.as_mut_ptr(), src, 1, dst, 0, 0, 1 << 16, 1 << 16);
    }
}

struct AudioPkt {
    secs: f64,
    pkt: Packet,
}

/// Collect the source's audio packets of `[t0, t1)` seconds (read-only access to the source).
fn collect_audio(src: &Path, t0: f64, t1: f64) -> Result<Option<(ffmpeg::codec::Parameters, Rational, Vec<AudioPkt>)>, String> {
    let mut ictx = format::input(&src).map_err(|e| format!("open source for audio: {e}"))?;
    let Some((idx, params, tb)) = ictx.streams().best(media::Type::Audio).map(|s| (s.index(), s.parameters(), s.time_base())) else { return Ok(None) };
    if t0 > 0.0 {
        let ts = (t0 * ffmpeg::ffi::AV_TIME_BASE as f64) as i64;
        let _ = ictx.seek(ts, ..ts);
    }
    let tbf = tb.numerator() as f64 / tb.denominator() as f64;
    let shift = (t0 / tbf).round() as i64;
    let mut out = vec![];
    for (s, mut p) in ictx.packets() {
        if s.index() != idx {
            continue;
        }
        let Some(pts) = p.pts().or(p.dts()) else { continue };
        let secs = pts as f64 * tbf;
        if secs >= t1 {
            break;
        }
        if secs < t0 - 1e-6 {
            continue;
        }
        if let Some(v) = p.pts() {
            p.set_pts(Some(v - shift));
        }
        if let Some(v) = p.dts() {
            p.set_dts(Some(v - shift));
        }
        out.push(AudioPkt { secs: secs - t0, pkt: p });
    }
    Ok(Some((params, tb, out)))
}

/// Encode frames `first..=last` (as returned by `provider`) into `out` (an already reserved,
/// empty file). `progress(i)` is called after each frame and returns `false` to cancel.
#[allow(clippy::too_many_arguments)]
pub fn write_video(
    src: &Path,
    out: &Path,
    first: usize,
    last: usize,
    table: &FrameTable,
    fps: f64,
    opts: &VideoOpts,
    comment: &str,
    provider: &mut dyn FnMut(usize) -> Result<Arc<DewarpResult>, String>,
    progress: &mut dyn FnMut(usize) -> bool,
) -> Result<usize, String> {
    crate::media::init();
    let first_res = provider(first)?;
    let (w, h) = (first_res.width, first_res.height);
    let ffv1 = opts.codec == VideoCodec::Ffv1Lossless;
    let (ew, eh) = if ffv1 { (w, h) } else { (w & !1, h & !1) };
    let dst_fmt = if ffv1 { Pixel::BGRZ } else { Pixel::YUV420P };

    let t0 = table.tb.ticks_to_secs(table.pts[first]); // absolute stream time of the first frame (audio uses the same clock)
    let t1 = t0 + (last - first + 1) as f64 / fps.max(1.0);
    let audio = if opts.copy_audio { collect_audio(src, t0, t1)? } else { None };

    let mut octx = format::output(&out).map_err(|e| format!("create output: {e}"))?;
    let global_header = octx.format().flags().contains(format::Flags::GLOBAL_HEADER);

    // timing: CFR sources get a clean 1/fps time base, VFR sources keep their own time base and pts
    let cfr = is_cfr(table, first, last);
    let (tb, frame_rate) = if cfr {
        let (n, d) = rational_fps(fps);
        (Rational(d, n), Some(Rational(n, d)))
    } else {
        (Rational(table.tb.num as i32, table.tb.den as i32), None)
    };

    let codec = if ffv1 { encoder::find(codec::Id::FFV1) } else { encoder::find_by_name("libx264") }.ok_or(if ffv1 { "FFV1 encoder not available in this FFmpeg build" } else { "libx264 encoder not available in this FFmpeg build" })?;
    let mut ost = octx.add_stream(codec).map_err(|e| format!("add video stream: {e}"))?;
    let mut enc = codec::context::Context::new_with_codec(codec).encoder().video().map_err(|e| format!("encoder: {e}"))?;
    ost.set_parameters(&enc);
    enc.set_width(ew);
    enc.set_height(eh);
    enc.set_format(dst_fmt);
    enc.set_time_base(tb);
    if let Some(fr) = frame_rate {
        enc.set_frame_rate(Some(fr));
    }
    let bt709 = eh >= 720;
    if !ffv1 {
        enc.set_colorspace(if bt709 { ffmpeg::color::Space::BT709 } else { ffmpeg::color::Space::BT470BG });
        enc.set_color_range(ffmpeg::color::Range::MPEG);
    }
    if global_header {
        enc.set_flags(codec::Flags::GLOBAL_HEADER);
    }
    let mut eopts = Dictionary::new();
    match opts.codec {
        VideoCodec::H264Crf(crf) => {
            eopts.set("crf", &crf.to_string());
            eopts.set("preset", "medium");
        }
        VideoCodec::Ffv1Lossless => {
            eopts.set("level", "3");
            eopts.set("coder", "1");
            eopts.set("context", "1");
            eopts.set("slicecrc", "1");
        }
    }
    let mut enc = enc.open_with(eopts).map_err(|e| format!("open encoder: {e}"))?;
    ost.set_parameters(&enc);
    ost.set_time_base(tb);
    let mut vmeta = Dictionary::new();
    vmeta.set("title", super::VIDEO_TITLE);
    vmeta.set("comment", comment);
    ost.set_metadata(vmeta);
    let v_index = ost.index();

    let mut a_state: Option<(usize, Rational, Vec<AudioPkt>)> = None;
    if let Some((params, atb, pkts)) = audio {
        let mut ast = octx.add_stream(encoder::find(codec::Id::None)).map_err(|e| format!("add audio stream: {e}"))?;
        ast.set_parameters(params);
        unsafe {
            (*ast.parameters().as_mut_ptr()).codec_tag = 0;
        }
        let ai = ast.index();
        a_state = Some((ai, atb, pkts));
    }

    let mut md = Dictionary::new();
    md.set("title", super::VIDEO_TITLE);
    md.set("comment", comment);
    md.set("description", comment);
    md.set("encoder", &format!("FrameStep {} experimental dewarp ({})", env!("CARGO_PKG_VERSION"), super::ALGORITHM_VERSION));
    octx.set_metadata(md);
    let mut hdr = Dictionary::new();
    if octx.format().name().contains("mp4") {
        hdr.set("movflags", "+faststart");
    }
    octx.write_header_with(hdr).map_err(|e| format!("write header: {e}"))?;
    let out_tb = octx.stream(v_index).map(|s| s.time_base()).unwrap_or(tb);
    let mut audio_q: std::collections::VecDeque<(f64, Packet)> = Default::default();
    let mut a_idx = 0usize;
    if let Some((ai, atb, pkts)) = a_state.take() {
        a_idx = ai;
        let out_atb = octx.stream(ai).map(|s| s.time_base()).unwrap_or(atb);
        for mut ap in pkts {
            ap.pkt.rescale_ts(atb, out_atb);
            ap.pkt.set_position(-1);
            ap.pkt.set_stream(ai);
            audio_q.push_back((ap.secs, ap.pkt));
        }
    }
    let vtb_f = out_tb.numerator() as f64 / out_tb.denominator() as f64;

    let mut scaler = scaling::Context::get(Pixel::RGBA, ew, eh, dst_fmt, ew, eh, scaling::Flags::BICUBIC | scaling::Flags::ACCURATE_RND).map_err(|e| format!("scaler: {e}"))?;
    if !ffv1 {
        set_dst_colorspace(&mut scaler, bt709);
    }

    let write_packets = |enc: &mut encoder::Video, octx: &mut format::context::Output, audio_q: &mut std::collections::VecDeque<(f64, Packet)>| -> Result<(), String> {
        let mut pkt = Packet::empty();
        while enc.receive_packet(&mut pkt).is_ok() {
            pkt.set_stream(v_index);
            pkt.rescale_ts(tb, out_tb);
            let t = pkt.dts().or(pkt.pts()).unwrap_or(0) as f64 * vtb_f;
            while matches!(audio_q.front(), Some((s, _)) if *s <= t) {
                let (_, ap) = audio_q.pop_front().unwrap();
                ap.write_interleaved(octx).map_err(|e| format!("write audio: {e}"))?;
            }
            pkt.write_interleaved(octx).map_err(|e| format!("write video: {e}"))?;
        }
        Ok(())
    };

    let mut written = 0usize;
    let base_pts = table.pts[first];
    for n in first..=last {
        let res = if n == first { first_res.clone() } else { provider(n)? };
        let mut img = res.corrected.clone();
        if opts.watermark {
            burn_watermark(&mut img);
        }
        let mut vf = frame::Video::new(Pixel::RGBA, ew, eh);
        let stride = vf.stride(0);
        {
            let dst = vf.data_mut(0);
            let src_raw = img.as_raw();
            for y in 0..eh as usize {
                dst[y * stride..y * stride + ew as usize * 4].copy_from_slice(&src_raw[y * w as usize * 4..y * w as usize * 4 + ew as usize * 4]);
            }
        }
        let mut of = frame::Video::new(dst_fmt, ew, eh);
        scaler.run(&vf, &mut of).map_err(|e| format!("convert: {e}"))?;
        of.set_pts(Some(if cfr { (n - first) as i64 } else { table.pts[n] - base_pts }));
        enc.send_frame(&of).map_err(|e| format!("encode: {e}"))?;
        write_packets(&mut enc, &mut octx, &mut audio_q)?;
        written += 1;
        if !progress(written) {
            return Err("cancelled".into());
        }
    }
    enc.send_eof().map_err(|e| format!("encode flush: {e}"))?;
    write_packets(&mut enc, &mut octx, &mut audio_q)?;
    for (_, mut ap) in audio_q {
        ap.set_stream(a_idx);
        ap.write_interleaved(&mut octx).map_err(|e| format!("write audio: {e}"))?;
    }
    octx.write_trailer().map_err(|e| format!("write trailer: {e}"))?;
    Ok(written)
}
