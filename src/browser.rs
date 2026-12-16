//! Folder browser model: lists sub-folders and video files of a directory and loads
//! thumbnails on background threads. UI lives in `ui/browser_panel.rs`.

use crate::is_video_path;
use crate::media::thumbnail::{make_thumbnail, Thumb};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};

pub const THUMB_W: u32 = 160;
pub const THUMB_H: u32 = 90;

pub enum ThumbState {
    Pending,
    Ready { texture: egui::TextureHandle, info: String },
    Failed(String),
}

pub struct VideoEntry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub thumb: ThumbState,
}

struct Job {
    generation: u64,
    path: PathBuf,
}

struct JobQueue {
    jobs: Mutex<VecDeque<Job>>,
    cv: Condvar,
}

pub struct ThumbResult {
    generation: u64,
    path: PathBuf,
    result: Result<Thumb, String>,
}

pub struct FolderBrowser {
    pub dir: PathBuf,
    pub path_text: String,
    pub subdirs: Vec<PathBuf>,
    pub videos: Vec<VideoEntry>,
    pub error: Option<String>,
    generation: Arc<AtomicU64>,
    queue: Arc<JobQueue>,
    results: Receiver<ThumbResult>,
}

impl FolderBrowser {
    pub fn new(ctx: &egui::Context, dir: PathBuf) -> Self {
        let generation = Arc::new(AtomicU64::new(0));
        let queue = Arc::new(JobQueue { jobs: Mutex::new(VecDeque::new()), cv: Condvar::new() });
        let (tx, results) = channel();
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 3);
        for i in 0..workers {
            let (q, g, tx, ctx) = (queue.clone(), generation.clone(), tx.clone(), ctx.clone());
            std::thread::Builder::new()
                .name(format!("framestep-thumb-{i}"))
                .spawn(move || thumb_worker(q, g, tx, ctx))
                .expect("spawn thumbnail thread");
        }
        let mut b = Self {
            dir: PathBuf::new(),
            path_text: String::new(),
            subdirs: vec![],
            videos: vec![],
            error: None,
            generation,
            queue,
            results,
        };
        b.navigate(dir);
        b
    }

    /// Change folder and (re)start thumbnail loading.
    pub fn navigate(&mut self, dir: PathBuf) {
        let dir = crate::clean_canonical(&dir);
        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.queue.jobs.lock().unwrap().clear();
        self.path_text = dir.display().to_string();
        self.subdirs.clear();
        self.videos.clear();
        self.error = None;
        match std::fs::read_dir(&dir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let p = e.path();
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        continue; // hides .framestep and other dot folders/files
                    }
                    let Ok(meta) = e.metadata().or_else(|_| std::fs::metadata(&p)) else { continue };
                    if meta.is_dir() {
                        self.subdirs.push(p);
                    } else if is_video_path(&p) {
                        self.videos.push(VideoEntry { path: p, name, size: meta.len(), thumb: ThumbState::Pending });
                    }
                }
                self.subdirs.sort_by_key(|p| p.file_name().map(|n| n.to_ascii_lowercase()));
                self.videos.sort_by_key(|v| v.name.to_lowercase());
                let mut q = self.queue.jobs.lock().unwrap();
                for v in &self.videos {
                    q.push_back(Job { generation: gen, path: v.path.clone() });
                }
                self.queue.cv.notify_all();
            }
            Err(e) => self.error = Some(format!("Cannot read folder: {e}")),
        }
        self.dir = dir;
    }

    pub fn go_up(&mut self) {
        if let Some(parent) = self.dir.parent() {
            let p = parent.to_path_buf();
            self.navigate(p);
        }
    }

    pub fn refresh(&mut self) {
        let d = self.dir.clone();
        self.navigate(d);
    }

    /// Turn finished thumbnails into GPU textures. Call once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let cur = self.generation.load(Ordering::SeqCst);
        while let Ok(r) = self.results.try_recv() {
            if r.generation != cur {
                continue;
            }
            let Some(v) = self.videos.iter_mut().find(|v| v.path == r.path) else { continue };
            v.thumb = match r.result {
                Ok(t) => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([t.width as usize, t.height as usize], &t.rgba);
                    let texture = ctx.load_texture(format!("thumb:{}", v.path.display()), img, egui::TextureOptions::LINEAR);
                    let info = format!(
                        "{}  {}x{}  {}",
                        crate::media::timebase::format_duration_short(t.duration_secs),
                        t.video_width,
                        t.video_height,
                        t.codec
                    );
                    ThumbState::Ready { texture, info }
                }
                Err(e) => ThumbState::Failed(e),
            };
        }
    }
}

impl Drop for FolderBrowser {
    fn drop(&mut self) {
        // Make workers' stale checks fail; threads exit with the process.
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

fn thumb_worker(q: Arc<JobQueue>, gen: Arc<AtomicU64>, tx: Sender<ThumbResult>, ctx: egui::Context) {
    loop {
        let job = {
            let mut jobs = q.jobs.lock().unwrap();
            loop {
                if let Some(j) = jobs.pop_front() {
                    break j;
                }
                jobs = q.cv.wait(jobs).unwrap();
            }
        };
        if job.generation != gen.load(Ordering::SeqCst) {
            continue;
        }
        let result = make_thumbnail(&job.path, THUMB_W, THUMB_H);
        if tx.send(ThumbResult { generation: job.generation, path: job.path, result }).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

pub fn human_size(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", U[i]) }
}

pub fn default_start_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    if let Some(h) = home {
        for sub in ["Videos", "Movies"] {
            let p = h.join(sub);
            if p.is_dir() {
                return p;
            }
        }
        return h;
    }
    Path::new(".").to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_sizes() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024 * 1024), "5.0 GB");
    }
}
