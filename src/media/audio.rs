//! Audio playback: an FFmpeg decode thread fills a ring buffer that a cpal output callback
//! drains. The number of frames the device has consumed gives an audio clock that the
//! playback clock slaves to.
//!
//! Audio is only played at 1.0x speed (no time-stretching); at other speeds it is silent.

use super::Result;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use ffmpeg_next as ffmpeg;
use ffmpeg::format::sample::{Sample, Type as SampleType};
use ffmpeg::software::resampling;
use ffmpeg::ChannelLayout;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct State {
    queue: VecDeque<f32>,
    generation: u64,
    playing: bool,
    /// Container time (s) of the first sample played since the last `start`.
    base_secs: f64,
    played_frames: u64,
}

struct Shared {
    st: Mutex<State>,
    rate: u32,
    /// Channels in the queue (1 or 2).
    queue_channels: usize,
}

enum Cmd {
    Start { generation: u64, secs: f64 },
    Stop,
    Quit,
}

pub struct AudioEngine {
    shared: Arc<Shared>,
    tx: Sender<Cmd>,
    stream: cpal::Stream,
    generation: u64,
    pub device_name: String,
}

impl AudioEngine {
    /// Returns Err if the file has no audio or there is no usable output device.
    pub fn open(path: &Path) -> Result<Self> {
        super::init();
        {
            let ictx = ffmpeg::format::input(&path).map_err(|e| e.to_string())?;
            if ictx.streams().best(ffmpeg::media::Type::Audio).is_none() {
                return Err("no audio stream".into());
            }
        }
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("no audio output device")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let rate = config.sample_rate as u32;
        let dev_channels = config.channels as usize;
        let shared = Arc::new(Shared {
            st: Mutex::new(State { queue: VecDeque::new(), generation: 0, playing: false, base_secs: 0.0, played_frames: 0 }),
            rate,
            queue_channels: dev_channels.min(2).max(1),
        });
        let stream = match format {
            cpal::SampleFormat::F32 => build_stream::<f32>(&device, config, shared.clone(), dev_channels),
            cpal::SampleFormat::I16 => build_stream::<i16>(&device, config, shared.clone(), dev_channels),
            cpal::SampleFormat::U16 => build_stream::<u16>(&device, config, shared.clone(), dev_channels),
            cpal::SampleFormat::I32 => build_stream::<i32>(&device, config, shared.clone(), dev_channels),
            other => Err(format!("unsupported sample format {other:?}")),
        }?;
        let (tx, rx) = channel();
        let sh = shared.clone();
        let p: PathBuf = path.to_path_buf();
        std::thread::Builder::new()
            .name("framestep-audio".into())
            .spawn(move || audio_thread(p, sh, rx))
            .map_err(|e| e.to_string())?;
        let device_name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "default".into());
        Ok(Self { shared, tx, stream, generation: 0, device_name })
    }

    /// Start (or restart) playback from container time `secs`.
    pub fn start(&mut self, secs: f64) {
        self.generation += 1;
        {
            let mut st = self.shared.st.lock().unwrap();
            st.queue.clear();
            st.generation = self.generation;
            st.base_secs = secs;
            st.played_frames = 0;
            st.playing = true;
        }
        let _ = self.tx.send(Cmd::Start { generation: self.generation, secs });
        let _ = self.stream.play();
    }

    pub fn stop(&mut self) {
        {
            let mut st = self.shared.st.lock().unwrap();
            st.playing = false;
            st.queue.clear();
            st.generation = self.generation + 1000;
        }
        self.generation += 1;
        let _ = self.tx.send(Cmd::Stop);
        let _ = self.stream.pause();
    }

    /// Container time of what the device has consumed so far, once audio has begun.
    pub fn position(&self) -> Option<f64> {
        let st = self.shared.st.lock().unwrap();
        if st.playing && st.played_frames > 0 {
            Some(st.base_secs + st.played_frames as f64 / self.shared.rate as f64)
        } else {
            None
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
    }
}

fn build_stream<T>(device: &cpal::Device, config: cpal::StreamConfig, shared: Arc<Shared>, dev_ch: usize) -> Result<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let qc = shared.queue_channels;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let mut st = shared.st.lock().unwrap();
                for frame in data.chunks_mut(dev_ch) {
                    let mut vals = [0.0f32; 2];
                    if st.playing && st.queue.len() >= qc {
                        for v in vals.iter_mut().take(qc) {
                            *v = st.queue.pop_front().unwrap_or(0.0);
                        }
                        st.played_frames += 1;
                    }
                    for (i, s) in frame.iter_mut().enumerate() {
                        let v = if qc == 1 { vals[0] } else if i < 2 { vals[i] } else { 0.0 };
                        *s = T::from_sample(v);
                    }
                }
            },
            |e| eprintln!("audio stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

struct Decoding {
    ictx: ffmpeg::format::context::Input,
    si: usize,
    tb: f64,
    decoder: ffmpeg::decoder::Audio,
    swr: Option<resampling::Context>,
    generation: u64,
    /// Container time of the next resampled sample, once known.
    clock: Option<f64>,
    target: f64,
    eof: bool,
}

fn audio_thread(path: PathBuf, shared: Arc<Shared>, rx: std::sync::mpsc::Receiver<Cmd>) {
    let mut cur: Option<Decoding> = None;
    loop {
        let cmd = if cur.is_some() {
            match rx.recv_timeout(Duration::from_millis(5)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        };
        match cmd {
            Some(Cmd::Quit) => return,
            Some(Cmd::Stop) => cur = None,
            Some(Cmd::Start { generation, secs }) => cur = open_at(&path, generation, secs).ok(),
            None => {}
        }
        let Some(d) = cur.as_mut() else { continue };
        // Keep ~0.5 s buffered.
        let want = (shared.rate as usize / 2) * shared.queue_channels;
        loop {
            let (len, gen) = {
                let st = shared.st.lock().unwrap();
                (st.queue.len(), st.generation)
            };
            if gen != d.generation || len >= want {
                break;
            }
            if !pump(d, &shared) {
                break;
            }
        }
    }
}

fn open_at(path: &Path, generation: u64, secs: f64) -> Result<Decoding> {
    let mut ictx = ffmpeg::format::input(&path).map_err(|e| e.to_string())?;
    let (si, tb, params) = {
        let s = ictx.streams().best(ffmpeg::media::Type::Audio).ok_or("no audio")?;
        let tb = s.time_base();
        (s.index(), tb.numerator() as f64 / tb.denominator() as f64, s.parameters())
    };
    let decoder = ffmpeg::codec::context::Context::from_parameters(params)
        .map_err(|e| e.to_string())?
        .decoder()
        .audio()
        .map_err(|e| e.to_string())?;
    if secs > 0.05 {
        let ts = (secs / tb) as i64;
        unsafe {
            ffmpeg::ffi::av_seek_frame(ictx.as_mut_ptr(), si as i32, ts, ffmpeg::ffi::AVSEEK_FLAG_BACKWARD as i32);
        }
    }
    Ok(Decoding { ictx, si, tb, decoder, swr: None, generation, clock: None, target: secs, eof: false })
}

/// Decode one packet worth of audio into the queue. Returns false when nothing more can be
/// produced (end of stream).
fn pump(d: &mut Decoding, shared: &Shared) -> bool {
    if d.eof {
        return false;
    }
    let mut got = false;
    let mut packet_opt = None;
    for (stream, packet) in d.ictx.packets() {
        if stream.index() == d.si {
            packet_opt = Some(packet);
            break;
        }
    }
    match packet_opt {
        Some(p) => {
            got = d.decoder.send_packet(&p).is_ok();
        }
        None => {
            let _ = d.decoder.send_eof();
            d.eof = true;
        }
    }
    let mut frame = ffmpeg::frame::Audio::empty();
    while d.decoder.receive_frame(&mut frame).is_ok() {
        push_frame(d, &frame, shared);
    }
    got || d.eof
}

fn push_frame(d: &mut Decoding, frame: &ffmpeg::frame::Audio, shared: &Shared) {
    let out_layout = if shared.queue_channels == 1 { ChannelLayout::MONO } else { ChannelLayout::STEREO };
    if d.swr.is_none() {
        let mut layout = frame.channel_layout();
        if layout.is_empty() {
            layout = ChannelLayout::default(frame.channels() as i32);
        }
        match resampling::Context::get(frame.format(), layout, frame.rate(), Sample::F32(SampleType::Packed), out_layout, shared.rate) {
            Ok(c) => d.swr = Some(c),
            Err(e) => {
                eprintln!("audio resampler: {e}");
                d.eof = true;
                return;
            }
        }
    }
    if d.clock.is_none() {
        d.clock = Some(frame.pts().map(|p| p as f64 * d.tb).unwrap_or(d.target));
    }
    let swr = d.swr.as_mut().unwrap();
    let mut out = ffmpeg::frame::Audio::empty();
    if swr.run(frame, &mut out).is_err() || out.samples() == 0 {
        return;
    }
    let ch = shared.queue_channels;
    let samples: &[f32] = &out.plane::<f32>(0)[..out.samples() * ch];
    let start = d.clock.unwrap();
    let dur = out.samples() as f64 / shared.rate as f64;
    d.clock = Some(start + dur);
    // Drop samples that precede the requested start (seek lands on an earlier packet).
    let skip_frames = if start < d.target { (((d.target - start) * shared.rate as f64) as usize).min(out.samples()) } else { 0 };
    let slice = &samples[skip_frames * ch..];
    if slice.is_empty() {
        return;
    }
    let mut st = shared.st.lock().unwrap();
    if st.generation == d.generation {
        st.queue.extend(slice.iter().copied());
    }
}
