//! Background processing: decoding of the window frames and the dewarp itself run on a worker
//! thread (never on the UI thread). Results go into a shared byte-budgeted cache, progress and
//! cancellation use atomics, the UI is woken with `request_repaint`.

use super::engine::{self, gray_for};
use super::flow::Gray;
use super::video::{self, VideoOpts};
use super::{DewarpResult, Params};
use crate::media::decoder::FrameDecoder;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

const CACHE_BUDGET: usize = 700 * 1024 * 1024;

type Key = (String, usize, String); // (video, frame, params key)

/// LRU cache of processed frames, shared between the UI and the worker.
#[derive(Default)]
pub struct ResultCache {
    map: HashMap<Key, Arc<DewarpResult>>,
    order: VecDeque<Key>,
    bytes: usize,
}

impl ResultCache {
    fn size(r: &DewarpResult) -> usize {
        r.corrected.as_raw().len() + r.field.field.dx.len() * 8
    }
    pub fn get(&mut self, video: &str, frame: usize, params: &Params) -> Option<Arc<DewarpResult>> {
        let k = (video.to_string(), frame, params.key());
        let r = self.map.get(&k).cloned()?;
        if let Some(p) = self.order.iter().position(|x| *x == k) {
            let key = self.order.remove(p).unwrap();
            self.order.push_back(key);
        }
        Some(r)
    }
    pub fn contains(&self, video: &str, frame: usize, params: &Params) -> bool {
        self.map.contains_key(&(video.to_string(), frame, params.key()))
    }
    pub fn insert(&mut self, video: &str, frame: usize, params: &Params, r: Arc<DewarpResult>) {
        let k = (video.to_string(), frame, params.key());
        if let Some(old) = self.map.insert(k.clone(), r.clone()) {
            self.bytes -= Self::size(&old);
            self.order.retain(|x| *x != k);
        }
        self.bytes += Self::size(&r);
        self.order.push_back(k);
        while self.bytes > CACHE_BUDGET && self.order.len() > 1 {
            let v = self.order.pop_front().unwrap();
            if let Some(old) = self.map.remove(&v) {
                self.bytes -= Self::size(&old);
            }
        }
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
        self.bytes = 0;
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    /// Frames cached for this video+params, sorted.
    pub fn frames(&self, video: &str, params: &Params) -> Vec<usize> {
        let pk = params.key();
        let mut v: Vec<usize> = self.map.keys().filter(|k| k.0 == video && k.2 == pk).map(|k| k.1).collect();
        v.sort_unstable();
        v
    }
}

pub type SharedCache = Arc<Mutex<ResultCache>>;

#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub cancel: AtomicBool,
    pub phase: Mutex<String>,
}

pub enum Msg {
    /// A frame result is available in the cache.
    Frame(usize),
    FramesDone { cancelled: bool, error: Option<String>, processed: usize, millis: f64 },
    VideoDone { result: Result<PathBuf, String>, frames: usize },
}

pub struct Job {
    pub rx: Receiver<Msg>,
    pub progress: Arc<Progress>,
    pub is_video: bool,
    pub started: std::time::Instant,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Job {
    pub fn cancel(&self) {
        self.progress.cancel.store(true, Ordering::SeqCst);
    }
    pub fn fraction(&self) -> f32 {
        let t = self.progress.total.load(Ordering::Relaxed).max(1);
        (self.progress.done.load(Ordering::Relaxed) as f32 / t as f32).clamp(0.0, 1.0)
    }
    pub fn finished(&self) -> bool {
        self.handle.as_ref().map(|h| h.is_finished()).unwrap_or(true)
    }
    pub fn join(&mut self) {
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Decoder + prepared estimation images, owned by one worker thread.
pub struct Processor {
    pub dec: FrameDecoder,
    video_key: String,
    grays: HashMap<usize, Arc<Gray>>,
    gray_key: String,
    gray_k: usize,
    gray_roi: [u32; 4],
}

impl Processor {
    pub fn open(path: &Path) -> Result<Self, String> {
        Ok(Self { dec: FrameDecoder::open(path)?, video_key: path.display().to_string(), grays: HashMap::new(), gray_key: String::new(), gray_k: 1, gray_roi: [0; 4] })
    }

    pub fn window_range(&self, n: usize, p: &Params) -> (usize, usize) {
        let h = p.window / 2;
        (n.saturating_sub(h), (n + h).min(self.dec.frame_count() - 1))
    }

    pub fn process(&mut self, n: usize, p: &Params, cancel: &AtomicBool) -> Result<DewarpResult, String> {
        let (lo, hi) = self.window_range(n, p);
        let centre = self.dec.frame(n)?;
        let (fw, fh) = (centre.width, centre.height);
        // estimation images only depend on ROI + flow size; drop them if those changed
        let prep_key = format!("{:?}|{}|{}x{}", p.roi, p.flow_max_dim, fw, fh);
        if prep_key != self.gray_key {
            self.grays.clear();
            self.gray_key = prep_key;
        }
        self.grays.retain(|&i, _| i + 64 >= lo && i <= hi + 64);
        let mut win = vec![];
        for i in lo..=hi {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            if let Some(g) = self.grays.get(&i) {
                win.push(g.clone());
                continue;
            }
            let f = self.dec.frame(i)?;
            let (g, k, roi) = gray_for(&f.rgba, f.width, f.height, p);
            self.gray_k = k;
            self.gray_roi = roi;
            let g = Arc::new(g);
            self.grays.insert(i, g.clone());
            win.push(g);
        }
        let (k, roi) = if self.gray_roi == [0; 4] {
            let (_, k, roi) = gray_for(&centre.rgba, fw, fh, p);
            (k, roi)
        } else {
            (self.gray_k, self.gray_roi)
        };
        let img = image::RgbaImage::from_raw(fw, fh, centre.rgba.clone()).ok_or("bad frame buffer")?;
        match engine::process_prepared(&img, n, &win, n - lo, k, roi, p, cancel) {
            Ok(r) => Ok(r),
            Err(_) => Err("cancelled".into()),
        }
    }

    pub fn video_key(&self) -> &str {
        &self.video_key
    }
}

fn wake(ctx: &Option<egui::Context>) {
    if let Some(c) = ctx {
        c.request_repaint();
    }
}

/// Process `frames` (in order) with `params`; results land in `cache`.
pub fn spawn_frames(ctx: Option<egui::Context>, path: PathBuf, frames: Vec<usize>, params: Params, cache: SharedCache) -> Job {
    let progress = Arc::new(Progress::default());
    progress.total.store(frames.len(), Ordering::SeqCst);
    *progress.phase.lock().unwrap() = "Opening video".into();
    let (tx, rx) = channel();
    let pr = progress.clone();
    let handle = std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        let params = params.sanitized();
        let mut processed = 0;
        let res = (|| -> Result<(), String> {
            let mut proc = Processor::open(&path)?;
            let key = path.display().to_string();
            for &n in &frames {
                if pr.cancel.load(Ordering::SeqCst) {
                    return Err("cancelled".into());
                }
                *pr.phase.lock().unwrap() = format!("Frame {n}");
                let cached = cache.lock().unwrap().contains(&key, n, &params);
                if !cached {
                    let r = proc.process(n, &params, &pr.cancel)?;
                    cache.lock().unwrap().insert(&key, n, &params, Arc::new(r));
                    processed += 1;
                }
                pr.done.fetch_add(1, Ordering::SeqCst);
                let _ = tx.send(Msg::Frame(n));
                wake(&ctx);
            }
            Ok(())
        })();
        let (cancelled, error) = match res {
            Ok(()) => (false, None),
            Err(e) if e == "cancelled" => (true, None),
            Err(e) => (false, Some(e)),
        };
        let _ = tx.send(Msg::FramesDone { cancelled, error, processed, millis: t0.elapsed().as_secs_f64() * 1000.0 });
        wake(&ctx);
    });
    Job { rx, progress, is_video: false, started: std::time::Instant::now(), handle: Some(handle) }
}

/// Render the processed copy of `first..=last` as a new video file under `dir`.
#[allow(clippy::too_many_arguments)]
pub fn spawn_video(ctx: Option<egui::Context>, path: PathBuf, first: usize, last: usize, params: Params, opts: VideoOpts, dir: PathBuf, cache: SharedCache) -> Job {
    let progress = Arc::new(Progress::default());
    progress.total.store(last + 1 - first, Ordering::SeqCst);
    *progress.phase.lock().unwrap() = "Opening video".into();
    let (tx, rx) = channel();
    let pr = progress.clone();
    let handle = std::thread::spawn(move || {
        let params = params.sanitized();
        let mut frames_done = 0;
        let result = (|| -> Result<PathBuf, String> {
            let mut proc = Processor::open(&path)?;
            let key = path.display().to_string();
            let audio = video::source_audio_codec(&path);
            let ext = video::choose_ext(&opts, audio.as_deref());
            let desired = dir.join(super::pathguard::processed_video_name(&path, ext));
            let (out, file) = super::pathguard::reserve_output(&path, &desired).map_err(|e| e.to_string())?;
            drop(file);
            let comment = format!(
                "{} | source: {} | frames {}-{} | {} | window {} | {} | strength {:.2} | max displacement {:.1}px | interpolation {} | algorithm {}",
                super::VIDEO_TITLE,
                path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                first,
                last,
                if params.roi.is_some() { "ROI" } else { "whole frame" },
                params.window,
                params.reference.label(),
                params.strength,
                params.max_disp,
                params.interp.label(),
                super::ALGORITHM_VERSION
            );
            let table = proc.dec.index.table.clone();
            let fps = proc.dec.info.fps;
            let cache2 = cache.clone();
            let pr2 = pr.clone();
            let params2 = params.clone();
            let r = {
                let mut provider = |n: usize| -> Result<Arc<DewarpResult>, String> {
                    if pr2.cancel.load(Ordering::SeqCst) {
                        return Err("cancelled".into());
                    }
                    *pr2.phase.lock().unwrap() = format!("Frame {n}");
                    if let Some(r) = cache2.lock().unwrap().get(&key, n, &params2) {
                        return Ok(r);
                    }
                    let r = Arc::new(proc.process(n, &params2, &pr2.cancel)?);
                    cache2.lock().unwrap().insert(&key, n, &params2, r.clone());
                    Ok(r)
                };
                let mut progress_cb = |i: usize| {
                    pr.done.store(i, Ordering::SeqCst);
                    frames_done = i;
                    wake(&ctx);
                    !pr.cancel.load(Ordering::SeqCst)
                };
                video::write_video(&path, &out, first, last, &table, fps, &opts, &comment, &mut provider, &mut progress_cb)
            };
            match r {
                Ok(_) => Ok(out),
                Err(e) => {
                    // the file was created by us (create_new): safe to remove the partial output
                    let _ = std::fs::remove_file(&out);
                    Err(e)
                }
            }
        })();
        let _ = tx.send(Msg::VideoDone { result, frames: frames_done });
        wake(&ctx);
    });
    Job { rx, progress, is_video: true, started: std::time::Instant::now(), handle: Some(handle) }
}
