//! App-side state of the "Experimental" tab (geometric water-ripple dewarp). Everything here
//! works on *copies*: the player, the decoded frames, screenshots and exports of the normal
//! views are never touched.

use crate::app::AppState;
use crate::dewarp::job::{self, Job, Msg, ResultCache, SharedCache};
use crate::dewarp::video::{Container, VideoCodec, VideoOpts};
use crate::dewarp::{DewarpResult, Params};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RangeMode {
    Current,
    Flags,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompareView {
    SideBySide,
    Swipe,
    Toggle,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VideoRange {
    Whole,
    Selected,
}

pub struct DewarpUi {
    pub params: Params,
    pub cache: SharedCache,
    pub job: Option<Job>,
    pub status: String,
    pub range_mode: RangeMode,
    pub first: usize,
    pub last: usize,
    pub flag_a: Option<u32>,
    pub flag_b: Option<u32>,
    pub auto: bool,
    pub auto_seen: Option<(usize, f64)>,
    pub view: CompareView,
    pub swipe: f32,
    pub show_flow: bool,
    pub show_processed_in_toggle: bool,
    pub window_open: bool,
    pub roi_mode: bool,
    pub roi_drag: Option<(egui::Pos2, egui::Pos2)>,
    pub tex_proc: Option<(String, egui::TextureHandle)>,
    pub tex_flow: Option<(String, egui::TextureHandle)>,
    pub export_stamp: bool,
    pub export_compare: bool,
    pub ffv1: bool,
    pub crf: u8,
    pub container: Container,
    pub watermark: bool,
    pub copy_audio: bool,
    pub video_next_to_source: bool,
    pub video_range: VideoRange,
    pub last_outputs: Vec<String>,
    pub last_ms_per_frame: Option<f64>,
    /// Longest time the UI-side poll/draw took (ms) - shown nowhere, used by the responsiveness test.
    pub max_ui_ms: f64,
    pub job_params: Option<Params>,
    pub job_range: (usize, usize),
}

impl Default for DewarpUi {
    fn default() -> Self {
        Self {
            params: Params::default(),
            cache: Arc::new(Mutex::new(ResultCache::default())),
            job: None,
            status: String::new(),
            range_mode: RangeMode::Current,
            first: 0,
            last: 0,
            flag_a: None,
            flag_b: None,
            auto: false,
            auto_seen: None,
            view: CompareView::SideBySide,
            swipe: 0.5,
            show_flow: false,
            show_processed_in_toggle: true,
            window_open: false,
            roi_mode: false,
            roi_drag: None,
            tex_proc: None,
            tex_flow: None,
            export_stamp: true,
            export_compare: true,
            ffv1: false,
            crf: 14,
            container: Container::Auto,
            watermark: true,
            copy_audio: true,
            video_next_to_source: false,
            video_range: VideoRange::Selected,
            last_outputs: vec![],
            last_ms_per_frame: None,
            max_ui_ms: 0.0,
            job_params: None,
            job_range: (0, 0),
        }
    }
}

impl DewarpUi {
    pub fn video_opts(&self) -> VideoOpts {
        VideoOpts {
            codec: if self.ffv1 { VideoCodec::Ffv1Lossless } else { VideoCodec::H264Crf(self.crf) },
            container: self.container,
            watermark: self.watermark,
            copy_audio: self.copy_audio,
        }
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

impl AppState {
    fn dewarp_video_key(&self) -> Option<String> {
        self.player.as_ref().map(|p| p.path.display().to_string())
    }

    /// The processed result for the frame on screen, if it was computed with the current settings.
    pub fn dewarp_current_result(&self) -> Option<Arc<DewarpResult>> {
        let p = self.player.as_ref().filter(|p| p.ready())?;
        let key = self.dewarp_video_key()?;
        self.dewarp.cache.lock().ok()?.get(&key, p.display_frame(), &self.dewarp.params.clone().sanitized())
    }

    /// Frames of the range selected in the tab (inclusive), clipped to the video.
    pub fn dewarp_selected_range(&self) -> Option<(usize, usize)> {
        let p = self.player.as_ref().filter(|p| p.ready())?;
        let max = p.frame_count().checked_sub(1)?;
        let cur = p.display_frame();
        let (a, b) = match self.dewarp.range_mode {
            RangeMode::Current => (cur, cur),
            RangeMode::Custom => (self.dewarp.first, self.dewarp.last),
            RangeMode::Flags => {
                let fa = self.flags.items.iter().find(|f| Some(f.id) == self.dewarp.flag_a)?.frame;
                let fb = self.flags.items.iter().find(|f| Some(f.id) == self.dewarp.flag_b)?.frame;
                (fa, fb)
            }
        };
        let (a, b) = (a.min(b).min(max), a.max(b).min(max));
        Some((a, b))
    }

    pub fn dewarp_start_frames(&mut self, first: usize, last: usize) {
        if self.dewarp.job.is_some() {
            return;
        }
        let Some(path) = self.player.as_ref().filter(|p| p.ready()).map(|p| p.path.clone()) else { return };
        let params = self.dewarp.params.clone().sanitized();
        let frames: Vec<usize> = (first..=last).collect();
        self.dewarp.job_params = Some(params.clone());
        self.dewarp.job_range = (first, last);
        self.dewarp.status = format!("Processing {} frame(s)…", frames.len());
        self.dewarp.job = Some(job::spawn_frames(Some(self.ctx.clone()), path, frames, params, self.dewarp.cache.clone()));
    }

    pub fn dewarp_start_video(&mut self) {
        if self.dewarp.job.is_some() {
            return;
        }
        let Some(p) = self.player.as_ref().filter(|p| p.ready()) else { return };
        let (path, count) = (p.path.clone(), p.frame_count());
        let (first, last) = match self.dewarp.video_range {
            VideoRange::Whole => (0, count - 1),
            VideoRange::Selected => self.dewarp_selected_range().unwrap_or((0, count - 1)),
        };
        if last <= first {
            self.toast("Choose a range of at least two frames for a video copy (or the whole video).");
            return;
        }
        let params = self.dewarp.params.clone().sanitized();
        let dir = if self.dewarp.video_next_to_source {
            path.parent().map(|d| d.to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
        } else {
            self.export_dir().unwrap_or_else(|| path.parent().map(|d| d.join(crate::project::DIR_NAME).join("exports")).unwrap_or_default())
        };
        self.dewarp.job_params = Some(params.clone());
        self.dewarp.job_range = (first, last);
        self.dewarp.status = format!("Rendering processed video copy ({} frames)…", last - first + 1);
        let opts = self.dewarp.video_opts();
        self.dewarp.job = Some(job::spawn_video(Some(self.ctx.clone()), path, first, last, params, opts, dir, self.dewarp.cache.clone()));
    }

    pub fn dewarp_cancel(&mut self) {
        if let Some(j) = &self.dewarp.job {
            j.cancel();
            self.dewarp.status = "Cancelling…".into();
        }
    }

    /// Drain worker messages; called every frame (cheap).
    pub fn dewarp_poll(&mut self) {
        let t0 = std::time::Instant::now();
        let mut finished = false;
        let mut note: Option<String> = None;
        let mut video_done: Option<(Result<PathBuf, String>, usize)> = None;
        if let Some(j) = &self.dewarp.job {
            while let Ok(m) = j.rx.try_recv() {
                match m {
                    Msg::Frame(_) => {}
                    Msg::FramesDone { cancelled, error, processed, millis } => {
                        finished = true;
                        if processed > 0 {
                            self.dewarp.last_ms_per_frame = Some(millis / processed as f64);
                        }
                        note = Some(match (cancelled, error) {
                            (true, _) => "Cancelled.".into(),
                            (_, Some(e)) => format!("Error: {e}"),
                            _ => format!("Done: {processed} frame(s) processed in {:.1} s{}.", millis / 1000.0, if processed == 0 { " (all were already cached)" } else { "" }),
                        });
                    }
                    Msg::VideoDone { result, frames } => {
                        finished = true;
                        video_done = Some((result, frames));
                    }
                }
            }
        }
        if finished {
            if let Some(mut j) = self.dewarp.job.take() {
                j.join();
            }
        }
        if let Some((res, frames)) = video_done {
            match res {
                Ok(path) => {
                    note = Some(format!("Processed video copy written: {}", path.display()));
                    self.dewarp.last_outputs = vec![path.display().to_string()];
                    self.dewarp_log("video-export", frames, vec![path.display().to_string()], "processed video copy (separate file; the original video was not modified)", None);
                }
                Err(e) if e == "cancelled" => note = Some("Cancelled; the partial video file was removed.".into()),
                Err(e) => note = Some(format!("Video export failed: {e}")),
            }
        }
        if let Some(n) = note {
            self.dewarp.status = n.clone();
            self.toast(n);
        }
        self.dewarp.max_ui_ms = self.dewarp.max_ui_ms.max(t0.elapsed().as_secs_f64() * 1000.0);
    }

    fn dewarp_log(&mut self, kind: &str, frames: usize, outputs: Vec<String>, note: &str, stats: Option<(f32, f32)>) {
        let (Some(project), Some(p)) = (self.project.as_ref(), self.player.as_ref()) else { return };
        let params = self.dewarp.job_params.clone().unwrap_or_else(|| self.dewarp.params.clone());
        let (a, b) = self.dewarp.job_range;
        let rec = crate::dewarp::project::record(kind, &p.file_name, a, b, frames, &params, stats, outputs, note);
        if let Err(e) = crate::dewarp::project::append(&project.root(), &p.file_name, rec) {
            eprintln!("could not write dewarp log: {e}");
        }
    }

    /// Export the processed frame on screen (PNG + flow visualisation + raw field + sidecar).
    pub fn dewarp_export_current(&mut self) {
        let Some(r) = self.dewarp_current_result() else {
            self.toast("Process the current frame first (with the current settings).");
            return;
        };
        let Some(dir) = self.export_dir() else { return };
        let Some(p) = self.player.as_ref() else { return };
        let (path, name, n) = (p.path.clone(), p.file_name.clone(), r.frame_index);
        let table = p.index.as_ref().map(|i| i.table.clone());
        let Some(orig) = self.dewarp_original_image(n) else {
            self.toast("Could not read the original frame.");
            return;
        };
        let params = self.dewarp.params.clone().sanitized();
        let mut stamp_lines = vec![];
        if let Some(t) = &table {
            stamp_lines.push(crate::shots::stamp_for_frame(&self.settings.stamp.template, &name, t, n));
        }
        let h = params.window / 2;
        let stem = std::path::Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
        let opts = crate::dewarp::export::ExportOpts {
            dir: &dir,
            source: &path,
            source_name: &name,
            base: format!("{}_f{:06}_dewarp-experimental", crate::shots::sanitize(&stem), n),
            burn_stamp: self.dewarp.export_stamp,
            stamp_lines,
            compare: self.dewarp.export_compare,
            window: (n.saturating_sub(h), n + h),
        };
        match crate::dewarp::export::export_frame(&orig, &r, &params, &opts) {
            Ok(files) => {
                let mut outs = vec![files.processed_png.display().to_string(), files.flow_png.display().to_string(), files.field_npy.display().to_string(), files.sidecar_json.display().to_string()];
                if let Some(c) = &files.compare_png {
                    outs.push(c.display().to_string());
                }
                self.dewarp.status = format!("Saved processed frame {n}: {}", files.processed_png.display());
                self.dewarp.job_params = Some(params.clone());
                self.dewarp.job_range = (n, n);
                let line = format!("Saved {} files for frame {n} in {}", outs.len(), dir.display());
                self.dewarp.last_outputs = outs.clone();
                self.dewarp_log("frame-export", 1, outs, "processed frame, displacement visualisation, raw field (.npy), sidecar", Some((r.mean_disp, r.max_disp)));
                self.toast(line);
            }
            Err(e) => {
                self.dewarp.status = format!("Export failed: {e}");
                self.toast(format!("Export failed: {e}"));
            }
        }
    }

    /// Original (unmodified) decoded frame `n` as an image. Read from the player's frame when it
    /// is the one on screen, otherwise decoded from the file again - never altered.
    pub fn dewarp_original_image(&self, n: usize) -> Option<image::RgbaImage> {
        let p = self.player.as_ref()?;
        if let Some(f) = p.shown.as_ref().filter(|f| f.index == n) {
            return image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone());
        }
        let mut dec = crate::media::decoder::FrameDecoder::open(&p.path).ok()?;
        let f = dec.frame(n).ok()?;
        image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone())
    }

    /// Optionally start processing the frame on screen once it has been still for a moment.
    pub fn dewarp_auto_tick(&mut self) {
        if !self.dewarp.auto || self.dewarp.job.is_some() {
            return;
        }
        let Some(p) = self.player.as_ref().filter(|p| p.ready() && !p.is_playing()) else { return };
        let cur = p.display_frame();
        match self.dewarp.auto_seen {
            Some((f, _)) if f == cur => {}
            _ => {
                self.dewarp.auto_seen = Some((cur, self.now));
                return;
            }
        }
        let since = self.dewarp.auto_seen.map(|s| s.1).unwrap_or(self.now);
        if self.now - since > 0.35 && self.dewarp_current_result().is_none() {
            self.dewarp_start_frames(cur, cur);
        }
    }
}
