//! Project persistence: a hidden `.framestep` folder inside each video folder.
//!
//! ```text
//! <video folder>/.framestep/
//!     shots/<base>.png     pristine native-resolution crop (never modified by annotating)
//!     shots/<base>.json    screenshot metadata + annotation vectors (incl. the stamp)
//!     videos/<file>.json   per-video data (flags)           (milestone 4)
//!     exports/             default target of flattened PNG/JPG exports
//! ```
//! All JSON writes are atomic (temp file + rename).

use crate::shots::Shot;
use image::RgbaImage;
use std::io;
use std::path::{Path, PathBuf};

pub const DIR_NAME: &str = ".framestep";

#[derive(Clone, Debug)]
pub struct Project {
    /// The video folder (parent of `.framestep`).
    pub folder: PathBuf,
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

impl Project {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }
    pub fn root(&self) -> PathBuf {
        self.folder.join(DIR_NAME)
    }
    pub fn shots_dir(&self) -> PathBuf {
        self.root().join("shots")
    }
    pub fn exports_dir(&self) -> PathBuf {
        self.root().join("exports")
    }
    pub fn videos_dir(&self) -> PathBuf {
        self.root().join("videos")
    }
    pub fn shot_png(&self, id: &str) -> PathBuf {
        self.shots_dir().join(format!("{id}.png"))
    }
    pub fn shot_json(&self, id: &str) -> PathBuf {
        self.shots_dir().join(format!("{id}.json"))
    }

    /// A screenshot id (`<base>`, `<base>_2`, ...) not used yet.
    pub fn unique_id(&self, base: &str) -> String {
        let mut id = base.to_string();
        let mut n = 2;
        while self.shot_json(&id).exists() || self.shot_png(&id).exists() {
            id = format!("{base}_{n}");
            n += 1;
        }
        id
    }

    /// Write the pristine crop (once) and the metadata.
    pub fn save_new_shot(&self, shot: &Shot, pristine: &RgbaImage) -> io::Result<()> {
        std::fs::create_dir_all(self.shots_dir())?;
        let bytes = crate::render::encode(pristine, false, 100).map_err(io::Error::other)?;
        atomic_write(&self.shot_png(&shot.id), &bytes)?;
        self.save_shot_meta(shot)
    }

    pub fn save_shot_meta(&self, shot: &Shot) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(shot).map_err(io::Error::other)?;
        atomic_write(&self.shot_json(&shot.id), &json)
    }

    pub fn load_shot_image(&self, id: &str) -> Result<RgbaImage, String> {
        image::open(self.shot_png(id)).map(|i| i.to_rgba8()).map_err(|e| e.to_string())
    }

    /// All screenshots in the project (optionally only those of one video), oldest first.
    pub fn load_shots(&self, video: Option<&str>) -> Vec<Shot> {
        let Ok(rd) = std::fs::read_dir(self.shots_dir()) else { return vec![] };
        let mut shots: Vec<Shot> = rd
            .flatten()
            .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
            .filter_map(|e| std::fs::read(e.path()).ok())
            .filter_map(|b| serde_json::from_slice::<Shot>(&b).ok())
            .map(|s| self.upgrade(s))
            .filter(|s| video.map(|v| s.video == v).unwrap_or(true))
            .collect();
        shots.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));
        shots
    }

    /// `.framestep/videos/<file>.json`
    pub fn video_json(&self, video_file: &str) -> PathBuf {
        self.videos_dir().join(format!("{}.json", crate::shots::sanitize(video_file)))
    }

    pub fn load_video_data(&self, video_file: &str) -> Option<crate::flags::VideoData> {
        let bytes = std::fs::read(self.video_json(video_file)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn save_video_data(&self, data: &crate::flags::VideoData) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(data).map_err(io::Error::other)?;
        atomic_write(&self.video_json(&data.file), &json)
    }

    /// Bring an old-format shot up to date. The pristine PNG's size gives the crop's shorter side
    /// (falling back to the recorded crop). The original JSON is kept once as `<id>.json.v1.bak`
    /// and the new one is written atomically, so nothing is lost if anything goes wrong.
    fn upgrade(&self, mut shot: Shot) -> Shot {
        let (w, h) = image::image_dimensions(self.shot_png(&shot.id)).unwrap_or((shot.crop.w, shot.crop.h));
        let original = std::fs::read(self.shot_json(&shot.id)).ok();
        if shot.migrate(crate::annotations::short_side(w, h)) {
            if let Some(orig) = original {
                let bak = self.shot_json(&shot.id).with_extension("json.v1.bak");
                if !bak.exists() {
                    let _ = std::fs::write(bak, orig);
                }
            }
            if let Err(e) = self.save_shot_meta(&shot) {
                eprintln!("could not save migrated {}: {e}", shot.id);
            }
        }
        shot
    }

    pub fn delete_shot(&self, id: &str) {
        let _ = std::fs::remove_file(self.shot_png(id));
        let _ = std::fs::remove_file(self.shot_json(id));
    }
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Flatten and write several screenshots of this project to `dir`. Returns (written, errors).
pub fn export_batch(project: &Project, shots: &[Shot], opts: &crate::export::ExportOptions, dir: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let mut done = vec![];
    let mut errors = vec![];
    if let Err(e) = std::fs::create_dir_all(dir) {
        return (done, vec![format!("cannot create {}: {e}", dir.display())]);
    }
    for s in shots {
        let r = project
            .load_shot_image(&s.id)
            .and_then(|img| crate::export::export_bytes(&img, s, opts))
            .and_then(|(bytes, suffix, _plan)| {
                let path = dir.join(format!("{}{}.{}", s.id, suffix, if opts.jpeg { "jpg" } else { "png" }));
                std::fs::write(&path, bytes).map(|_| path).map_err(|e| e.to_string())
            });
        match r {
            Ok(p) => done.push(p),
            Err(e) => errors.push(format!("{}: {e}", s.id)),
        }
    }
    (done, errors)
}
