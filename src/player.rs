//! The open video: decode worker, playback state, current frame texture, audio.

use crate::media::audio::AudioEngine;
use crate::media::decoder::{Frame, VideoInfo};
use crate::media::index::VideoIndex;
use crate::media::timebase::{format_clock, format_stamp_time};
use crate::media::worker::{Event, VideoWorker};
use crate::playback::PlaybackClock;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Player {
    pub path: PathBuf,
    pub file_name: String,
    worker: VideoWorker,
    pub info: Option<VideoInfo>,
    pub index: Option<Arc<VideoIndex>>,
    pub clock: PlaybackClock,
    /// Frame we want to show (target). The frame actually on screen may lag a little.
    pub cur: usize,
    requested: Option<usize>,
    pub shown: Option<Arc<Frame>>,
    pub texture: Option<egui::TextureHandle>,
    texture_frame: Option<usize>,
    /// The texture holds an exact (`Frame::accurate`) conversion.
    texture_accurate: bool,
    /// Frame for which an exact conversion was already asked.
    refine_requested: Option<usize>,
    /// Sampling filter of the video texture (nearest when magnified past 100%).
    nearest: bool,
    audio: Option<AudioEngine>,
    pub audio_enabled: bool,
    pub audio_status: String,
    pub error: Option<String>,
    /// Fraction of the file scanned while indexing (0..1).
    pub index_progress: f32,
    /// While dragging the scrubber: whether to resume playing on release.
    resume_after_scrub: Option<bool>,
    /// Frame to jump to as soon as the index is ready (`--frame N` on the command line).
    pub goto_on_open: Option<usize>,
    ctx: egui::Context,
}

impl Player {
    pub fn open(ctx: &egui::Context, path: PathBuf) -> Self {
        let wake_ctx = ctx.clone();
        let worker = VideoWorker::spawn(path.clone(), move || wake_ctx.request_repaint());
        let (audio, audio_status) = match AudioEngine::open(&path) {
            Ok(a) => {
                let s = format!("Audio output: {}", a.device_name);
                (Some(a), s)
            }
            Err(e) => (None, format!("Audio unavailable: {e}")),
        };
        Self {
            file_name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            path,
            worker,
            info: None,
            index: None,
            clock: PlaybackClock::default(),
            cur: 0,
            requested: None,
            shown: None,
            texture: None,
            texture_frame: None,
            texture_accurate: false,
            refine_requested: None,
            nearest: false,
            audio,
            audio_enabled: true,
            audio_status,
            error: None,
            index_progress: 0.0,
            resume_after_scrub: None,
            goto_on_open: None,
            ctx: ctx.clone(),
        }
    }

    pub fn ready(&self) -> bool {
        self.index.is_some()
    }
    pub fn frame_count(&self) -> usize {
        self.index.as_ref().map(|i| i.frame_count()).unwrap_or(0)
    }
    pub fn duration(&self) -> f64 {
        self.index.as_ref().map(|i| i.table.duration_secs()).unwrap_or(0.0)
    }
    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }
    pub fn is_playing(&self) -> bool {
        self.clock.playing
    }
    /// Container time of frame 0 (added to media time for the audio device).
    fn origin_secs(&self) -> f64 {
        self.index.as_ref().map(|i| i.table.tb.ticks_to_secs(i.table.origin())).unwrap_or(0.0)
    }

    // ---- transport ----------------------------------------------------------------------

    pub fn play(&mut self) {
        if !self.ready() || self.frame_count() == 0 {
            return;
        }
        // Restart from the beginning when pressing play at the end.
        if self.cur + 1 >= self.frame_count() {
            self.goto_frame(0);
        }
        self.clock.play();
        self.update_audio_state();
    }

    pub fn pause(&mut self) {
        if self.clock.playing {
            self.clock.pause();
            // Snap the clock to the exact frame we stopped on.
            self.snap_clock_to_cur();
        }
        self.update_audio_state();
    }

    pub fn toggle_play(&mut self) {
        if self.is_playing() { self.pause() } else { self.play() }
    }

    fn snap_clock_to_cur(&mut self) {
        if let Some(ix) = &self.index {
            let t = ix.table.time_secs(self.cur.min(ix.frame_count().saturating_sub(1)));
            self.clock.set_time(t);
        }
    }

    pub fn goto_frame(&mut self, n: usize) {
        let last = self.frame_count().saturating_sub(1);
        self.cur = n.min(last);
        self.snap_clock_to_cur();
        if self.clock.playing {
            self.update_audio_state(); // restart audio at the new position
        }
    }

    /// Exact single-frame (or n-frame) step. Always pauses.
    pub fn step(&mut self, delta: isize) {
        self.pause();
        let last = self.frame_count().saturating_sub(1) as isize;
        let n = (self.cur as isize + delta).clamp(0, last.max(0)) as usize;
        self.goto_frame(n);
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.clock.set_speed(speed);
        self.update_audio_state();
    }

    pub fn set_audio_enabled(&mut self, on: bool) {
        self.audio_enabled = on;
        self.update_audio_state();
    }

    pub fn begin_scrub(&mut self) {
        if self.resume_after_scrub.is_none() {
            self.resume_after_scrub = Some(self.is_playing());
            self.pause();
        }
    }

    pub fn end_scrub(&mut self) {
        if let Some(true) = self.resume_after_scrub.take() {
            self.play();
        }
    }

    pub fn scrubbing(&self) -> bool {
        self.resume_after_scrub.is_some()
    }

    fn update_audio_state(&mut self) {
        let want = self.audio_enabled && self.clock.playing && (self.clock.speed - 1.0).abs() < 1e-9;
        let t = self.clock.now() + self.origin_secs();
        if let Some(a) = self.audio.as_mut() {
            if want {
                a.start(t.max(0.0));
            } else {
                a.stop();
            }
        }
    }

    /// True if audio is audibly playing right now.
    pub fn audio_active(&self) -> bool {
        self.audio.is_some() && self.audio_enabled && self.clock.playing && (self.clock.speed - 1.0).abs() < 1e-9
    }

    // ---- per-frame update -----------------------------------------------------------------

    /// Drain decoder events, advance playback, request frames, upload textures.
    pub fn tick(&mut self) {
        while let Ok(ev) = self.worker.rx.try_recv() {
            match ev {
                Event::Opened { info, index } => {
                    self.info = Some(info);
                    self.index = Some(index);
                    let n = self.goto_on_open.take().unwrap_or(0);
                    self.goto_frame(n);
                }
                Event::OpenFailed(e) => self.error = Some(e),
                Event::Progress(p) => self.index_progress = p,
                Event::Frame(f) => {
                    // an exact frame answers a refine request; never let a late fast frame of the same number replace it
                    let keep = matches!(&self.shown, Some(s) if s.index == f.index && s.accurate && !f.accurate);
                    if !keep {
                        self.shown = Some(f);
                    }
                }
                Event::Error { frame, message } => {
                    self.error = Some(format!("Decode error at frame {frame}: {message}"));
                }
            }
        }
        if !self.ready() {
            return;
        }
        let count = self.frame_count();
        if self.clock.playing {
            if self.audio_active() {
                if let Some(pos) = self.audio.as_ref().and_then(|a| a.position()) {
                    self.clock.sync_to(pos - self.origin_secs(), 0.06);
                }
            }
            let t = self.clock.now();
            let table = &self.index.as_ref().unwrap().table;
            if t >= table.duration_secs() {
                self.cur = count - 1;
                self.pause();
            } else {
                self.cur = table.frame_at_time(t);
            }
            self.ctx.request_repaint();
        }
        if self.requested != Some(self.cur) {
            self.requested = Some(self.cur);
            self.worker.request(self.cur);
        }
        // Keep the playing UI repainting while a requested frame is still pending.
        if self.shown.as_ref().map(|f| f.index) != Some(self.cur) {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(8));
        }
        // At rest (paused, not scrubbing) the frame on screen is upgraded to the exact conversion; while playing the
        // fast one is used. Screenshots are cut from the exact frame (`ensure_accurate`).
        if !self.clock.playing && self.resume_after_scrub.is_none() {
            if let Some(f) = &self.shown {
                if f.index == self.cur && !f.accurate && self.refine_requested != Some(f.index) {
                    self.refine_requested = Some(f.index);
                    self.worker.refine(f.index);
                }
            }
        } else {
            self.refine_requested = None;
        }
        if let Some(f) = self.shown.clone() {
            if self.texture_frame != Some(f.index) || self.texture_accurate != f.accurate {
                let img = egui::ColorImage::from_rgba_unmultiplied([f.width as usize, f.height as usize], &f.rgba);
                match &mut self.texture {
                    Some(t) if t.resolution() == [f.width as usize, f.height as usize] => t.set(img, crate::shots::texture_options(self.nearest)),
                    _ => self.texture = Some(self.ctx.load_texture("video-frame", img, crate::shots::texture_options(self.nearest))),
                }
                self.texture_frame = Some(f.index);
                self.texture_accurate = f.accurate;
            }
        }
    }

    /// Make sure `shown` is the exact conversion of the current frame (used right before a screenshot is cut from it).
    /// Normally it already is: the frame is upgraded as soon as the player rests. Otherwise this asks for it and waits
    /// up to `timeout` for the answer. Returns whether the shown frame is exact.
    pub fn ensure_accurate(&mut self, timeout: std::time::Duration) -> bool {
        let t0 = std::time::Instant::now();
        loop {
            self.tick();
            match &self.shown {
                Some(f) if f.accurate && f.index == self.cur => return true,
                Some(f) if f.index == self.cur && self.refine_requested != Some(f.index) => {
                    self.refine_requested = Some(f.index);
                    self.worker.refine(f.index);
                }
                _ => {}
            }
            if t0.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Choose the sampling filter for the video texture. Takes effect by re-uploading the frame
    /// on the next `tick` (egui textures carry their filter from the upload).
    pub fn set_nearest(&mut self, nearest: bool) {
        if self.nearest != nearest {
            self.nearest = nearest;
            self.texture_frame = None;
        }
    }

    pub fn is_nearest(&self) -> bool {
        self.nearest
    }

    // ---- readouts -------------------------------------------------------------------------

    /// Frame number currently on screen (falls back to the target before the first decode).
    pub fn display_frame(&self) -> usize {
        self.shown.as_ref().map(|f| f.index).unwrap_or(self.cur)
    }

    pub fn time_readout(&self) -> String {
        let Some(ix) = &self.index else { return "-".into() };
        let n = self.display_frame().min(ix.frame_count().saturating_sub(1));
        format!("{} / {}", format_clock(ix.table.time_secs(n)), format_clock(ix.table.duration_secs()))
    }

    /// "5m32s  frame25" - the stamp that will be burned into screenshots (milestone 2).
    pub fn stamp_readout(&self) -> String {
        let Some(ix) = &self.index else { return "-".into() };
        let n = self.display_frame().min(ix.frame_count().saturating_sub(1));
        format!("{}  frame{}", format_stamp_time(ix.table.second_of(n)), ix.table.frame_in_second(n))
    }
}
