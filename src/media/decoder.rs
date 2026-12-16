//! Frame-accurate video decoding.
//!
//! See docs/ARCHITECTURE.md ("Decoder design"). In short:
//! * At open time every video packet is scanned (no decoding) to build a [`VideoIndex`]:
//!   the exact, PTS-ordered list of frames and the keyframes.
//! * Frame `n` is produced by seeking to the keyframe that precedes it, decoding forward and
//!   picking the decoded frame whose PTS equals `index.pts[n]`. Nothing is guessed from time
//!   arithmetic, so B-frames, open GOPs and VFR streams are handled exactly.
//! * Recently produced frames live in a byte-budgeted LRU cache; stepping backwards decodes a
//!   whole window of earlier frames at once, so repeated "step back" is cheap.

use super::index::{PacketInfo, VideoIndex};
use super::timebase::TimeBase;
use super::{err, Result};
use ffmpeg_next as ffmpeg;
use ffmpeg::format::Pixel;
use ffmpeg::software::scaling;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

/// A decoded frame converted to RGBA at the stream's native resolution.
pub struct Frame {
    pub index: usize,
    pub pts: i64,
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub frame_count: usize,
    pub duration_secs: f64,
    pub codec: String,
    pub has_audio: bool,
}

/// Skip-ahead limit: when the target is in the same GOP as the decoder position, decode
/// forward instead of seeking.
const CACHE_BUDGET_BYTES: usize = 384 * 1024 * 1024;
const BACK_WINDOW: usize = 32;

struct FrameCache {
    map: HashMap<usize, Arc<Frame>>,
    order: VecDeque<usize>, // front = least recently used
    bytes: usize,
}

impl FrameCache {
    fn new() -> Self {
        Self { map: HashMap::new(), order: VecDeque::new(), bytes: 0 }
    }
    fn get(&mut self, n: usize) -> Option<Arc<Frame>> {
        let f = self.map.get(&n).cloned()?;
        if let Some(pos) = self.order.iter().position(|&x| x == n) {
            self.order.remove(pos);
        }
        self.order.push_back(n);
        Some(f)
    }
    fn contains(&self, n: usize) -> bool {
        self.map.contains_key(&n)
    }
    fn insert(&mut self, f: Arc<Frame>, protect: usize) {
        let n = f.index;
        if let Some(old) = self.map.insert(n, f.clone()) {
            self.bytes -= old.rgba.len();
            if let Some(pos) = self.order.iter().position(|&x| x == n) {
                self.order.remove(pos);
            }
        }
        self.bytes += f.rgba.len();
        self.order.push_back(n);
        while self.bytes > CACHE_BUDGET_BYTES && self.order.len() > 1 {
            let victim = *self.order.front().unwrap();
            if victim == protect {
                self.order.rotate_left(1);
                continue;
            }
            self.order.pop_front();
            if let Some(old) = self.map.remove(&victim) {
                self.bytes -= old.rgba.len();
            }
        }
    }
}

pub struct FrameDecoder {
    ictx: ffmpeg::format::context::Input,
    stream_index: usize,
    decoder: ffmpeg::decoder::Video,
    scaler: Option<(scaling::Context, Pixel, u32, u32)>,
    pub index: Arc<VideoIndex>,
    pub info: VideoInfo,
    cache: FrameCache,
    /// Frame number the decoder will emit next (None = unknown, must seek first).
    cursor: Option<usize>,
    last_request: Option<usize>,
}

/// Scan all packets of the best video stream. Returns (stream index, time base, packets).
fn scan_packets(path: &Path, progress: &mut dyn FnMut(f32)) -> Result<(usize, TimeBase, Vec<PacketInfo>)> {
    let total = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0).max(1) as f32;
    let mut ictx = ffmpeg::format::input(&path).map_err(err("open"))?;
    let (si, tb) = {
        let s = ictx
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or("no video stream")?;
        let tb = s.time_base();
        (s.index(), TimeBase::new(tb.numerator() as i64, tb.denominator() as i64))
    };
    let mut pkts = Vec::new();
    let mut count = 0u32;
    for (stream, packet) in ictx.packets() {
        count += 1;
        if count % 256 == 0 && packet.position() > 0 {
            progress((packet.position() as f32 / total).min(1.0));
        }
        if stream.index() != si {
            continue;
        }
        let Some(pts) = packet.pts().or(packet.dts()) else { continue };
        pkts.push(PacketInfo { pts, has_pts: packet.pts().is_some(), dts: packet.dts(), key: packet.is_key() });
    }
    if pkts.is_empty() {
        return Err("video stream has no packets".into());
    }
    Ok((si, tb, pkts))
}

impl FrameDecoder {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_progress(path, &mut |_| {})
    }

    /// Like `open`, reporting the packet-scan progress (0..1).
    pub fn open_with_progress(path: &Path, progress: &mut dyn FnMut(f32)) -> Result<Self> {
        super::init();
        let (si, tb, pkts) = scan_packets(path, progress)?;
        let index = Arc::new(VideoIndex::build(tb, &pkts));
        let ictx = ffmpeg::format::input(&path).map_err(err("open"))?;
        let has_audio = ictx.streams().best(ffmpeg::media::Type::Audio).is_some();
        let stream = ictx.stream(si).ok_or("video stream vanished")?;
        let mut ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .map_err(err("codec params"))?;
        ctx.set_threading(ffmpeg::threading::Config {
            kind: ffmpeg::threading::Type::Frame,
            count: 0,
        });
        let decoder = ctx.decoder().video().map_err(err("open decoder"))?;
        let codec = decoder.id().name().to_string();
        let info = VideoInfo {
            width: decoder.width(),
            height: decoder.height(),
            fps: index.table.avg_fps(),
            frame_count: index.frame_count(),
            duration_secs: index.table.duration_secs(),
            codec,
            has_audio,
        };
        Ok(Self {
            ictx,
            stream_index: si,
            decoder,
            scaler: None,
            index,
            info,
            cache: FrameCache::new(),
            cursor: None,
            last_request: None,
        })
    }

    pub fn frame_count(&self) -> usize {
        self.index.frame_count()
    }

    /// Return frame number `n` (presentation order), decoding as needed.
    pub fn frame(&mut self, n: usize) -> Result<Arc<Frame>> {
        let count = self.frame_count();
        if n >= count {
            return Err(format!("frame {n} out of range (0..{count})"));
        }
        if let Some(f) = self.cache.get(n) {
            self.last_request = Some(n);
            return Ok(f);
        }
        let frame_bytes = self.info.width as usize * self.info.height as usize * 4;
        let max_window = (CACHE_BUDGET_BYTES / 2 / frame_bytes.max(1)).clamp(1, BACK_WINDOW);
        // A miss right below the previous request = the user is stepping backwards: decode a
        // window of earlier frames as well so the next steps are cache hits.
        let stepping_back = matches!(self.last_request, Some(l) if n < l && l - n <= 2);
        let keep = if stepping_back { max_window } else { 1 };
        self.last_request = Some(n);
        self.decode_to(n, keep)?;
        self.cache
            .get(n)
            .ok_or_else(|| format!("frame {n} could not be decoded"))
    }

    /// Cache probe without decoding.
    pub fn is_cached(&self, n: usize) -> bool {
        self.cache.contains(n)
    }

    fn decode_to(&mut self, target: usize, keep: usize) -> Result<()> {
        let keep_from = target.saturating_sub(keep - 1);
        let first_key = self.index.key_index_for(keep_from);
        let need_seek = match self.cursor {
            // Same GOP and the decoder has not passed the first wanted frame: decode forward.
            Some(c) => !(c <= keep_from && self.index.key_index_for(c.min(self.frame_count() - 1)) == first_key),
            None => true,
        };
        let mut key_idx = first_key;
        if !need_seek && self.run_decoder(target, keep_from)? {
            return Ok(());
        }
        // Seek (and if the demuxer lands past the wanted keyframe, retry from earlier ones).
        loop {
            self.seek_to_key(key_idx)?;
            if self.run_decoder(target, keep_from)? {
                return Ok(());
            }
            if key_idx == 0 {
                return Err(format!("could not reach frame {target}"));
            }
            key_idx -= 1;
        }
    }

    fn seek_to_key(&mut self, key_idx: usize) -> Result<()> {
        let ts = self.index.keys[key_idx].seek_ts;
        unsafe {
            let r = ffmpeg::ffi::av_seek_frame(
                self.ictx.as_mut_ptr(),
                self.stream_index as i32,
                ts,
                ffmpeg::ffi::AVSEEK_FLAG_BACKWARD as i32,
            );
            if r < 0 {
                // e.g. synthetic start key (i64::MIN): fall back to byte 0.
                let r2 = ffmpeg::ffi::av_seek_frame(
                    self.ictx.as_mut_ptr(),
                    self.stream_index as i32,
                    0,
                    (ffmpeg::ffi::AVSEEK_FLAG_BYTE | ffmpeg::ffi::AVSEEK_FLAG_BACKWARD) as i32,
                );
                if r2 < 0 {
                    return Err(format!("seek failed ({r}/{r2})"));
                }
            }
        }
        self.decoder.flush();
        self.cursor = None;
        Ok(())
    }

    /// Feed packets / drain frames until `target` has been produced. Frames in
    /// `keep_from..=target` are converted and cached. Returns Ok(false) if the decoder output
    /// passed the target without producing it (seek landed too late) or hit end of stream.
    fn run_decoder(&mut self, target: usize, keep_from: usize) -> Result<bool> {
        let mut raw = ffmpeg::frame::Video::empty();
        let mut eof = false;
        loop {
            // Drain everything the decoder has ready.
            loop {
                match self.decoder.receive_frame(&mut raw) {
                    Ok(()) => {
                        let m = if self.index.pts_reliable {
                            let pts = raw.pts().or(raw.timestamp());
                            match pts.and_then(|p| self.index.table.index_of_pts(p)) {
                                Some(m) => m,
                                None => continue, // not a frame we indexed (should not happen)
                            }
                        } else {
                            // No usable pts: output order == presentation order, counted from
                            // the keyframe we resynchronised on (see below).
                            match self.cursor {
                                Some(c) if c < self.frame_count() => c,
                                _ => continue,
                            }
                        };
                        // Expected next is m+1 (decoder output is in presentation order).
                        self.cursor = Some(m + 1);
                        if m >= keep_from && m <= target {
                            let f = self.convert(&raw, m)?;
                            self.cache.insert(Arc::new(f), target);
                        }
                        if m == target {
                            return Ok(true);
                        }
                        if m > target {
                            self.cursor = None;
                            return Ok(false);
                        }
                    }
                    Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::util::error::EAGAIN => break,
                    Err(ffmpeg::Error::Eof) => {
                        self.cursor = None;
                        return Ok(false);
                    }
                    Err(e) => return Err(format!("decode: {e}")),
                }
            }
            if eof {
                self.cursor = None;
                return Ok(false);
            }
            // Need more input.
            let mut got = false;
            for (stream, packet) in self.ictx.packets() {
                if stream.index() != self.stream_index {
                    continue;
                }
                if !self.index.pts_reliable && self.cursor.is_none() {
                    // First packet after a seek: find out which keyframe the demuxer landed on.
                    let ts = packet.dts().or(packet.pts());
                    let key = self.index.keys.iter().find(|k| Some(k.seek_ts) == ts);
                    self.cursor = Some(key.map(|k| k.frame).unwrap_or(0));
                }
                if let Err(e) = self.decoder.send_packet(&packet) {
                    // Corrupt packet: skip it, keep going.
                    if !matches!(e, ffmpeg::Error::InvalidData) {
                        return Err(format!("send_packet: {e}"));
                    }
                }
                got = true;
                break;
            }
            if !got {
                let _ = self.decoder.send_eof();
                eof = true;
            }
        }
    }

    fn convert(&mut self, raw: &ffmpeg::frame::Video, index: usize) -> Result<Frame> {
        let (w, h) = (raw.width(), raw.height());
        let fmt = raw.format();
        let need_new = !matches!(&self.scaler, Some((_, f, sw, sh)) if *f == fmt && *sw == w && *sh == h);
        if need_new {
            let mut ctx = scaling::Context::get(fmt, w, h, Pixel::RGBA, w, h, scaling::Flags::BICUBIC)
                .map_err(err("scaler"))?;
            set_colorspace(&mut ctx, raw);
            self.scaler = Some((ctx, fmt, w, h));
        }
        let (ctx, ..) = self.scaler.as_mut().unwrap();
        let mut out = ffmpeg::frame::Video::empty();
        ctx.run(raw, &mut out).map_err(err("convert"))?;
        Ok(Frame {
            index,
            pts: self.index.table.pts[index],
            width: w,
            height: h,
            rgba: pack_rgba(&out),
        })
    }
}

/// Use BT.709 for HD-looking or tagged content, BT.601 (swscale default) otherwise.
fn set_colorspace(ctx: &mut scaling::Context, raw: &ffmpeg::frame::Video) {
    use ffmpeg::util::color::Space;
    let is_rgb_like = matches!(raw.format(), Pixel::RGB24 | Pixel::BGR24 | Pixel::RGBA | Pixel::BGRA | Pixel::GBRP);
    if is_rgb_like {
        return;
    }
    let bt709 = match raw.color_space() {
        Space::BT709 => true,
        Space::Unspecified | Space::Reserved => raw.height() >= 720 || raw.width() >= 1280,
        _ => false,
    };
    let full_range = matches!(raw.color_range(), ffmpeg::util::color::Range::JPEG)
        || matches!(raw.format(), Pixel::YUVJ420P | Pixel::YUVJ422P | Pixel::YUVJ444P);
    unsafe {
        let src = ffmpeg::ffi::sws_getCoefficients(if bt709 {
            ffmpeg::ffi::SWS_CS_ITU709 as i32
        } else {
            ffmpeg::ffi::SWS_CS_DEFAULT as i32
        });
        let dst = ffmpeg::ffi::sws_getCoefficients(ffmpeg::ffi::SWS_CS_DEFAULT as i32);
        ffmpeg::ffi::sws_setColorspaceDetails(
            ctx.as_mut_ptr(),
            src,
            full_range as i32,
            dst,
            1,
            0,
            1 << 16,
            1 << 16,
        );
    }
}

/// Copy an RGBA frame into a tightly packed Vec (strips line padding).
pub fn pack_rgba(f: &ffmpeg::frame::Video) -> Vec<u8> {
    let (w, h) = (f.width() as usize, f.height() as usize);
    let stride = f.stride(0);
    let data = f.data(0);
    if stride == w * 4 {
        return data[..w * h * 4].to_vec();
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        out.extend_from_slice(&data[y * stride..y * stride + w * 4]);
    }
    out
}
