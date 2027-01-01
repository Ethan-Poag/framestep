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
//!
//! ## v0.2 per-video project folders
//! ```text
//! <video stem>/
//!     <video file>
//!     framestep.json              project marker, flags, video-frame annotations (version 3)
//!     Screenshots/
//!         annotations.json        manifest of all screenshots (uuid, pixel_hash, last_filename, annotations)
//!         <name>.png              virgin PNGs (tEXt: FrameStep-Shot-ID, FrameStep-Role=virgin)
//! ```
//! Everything stored in those JSON files is a bare file name, so the folder can be moved or copied anywhere.

use crate::annotations::Annotation;
use crate::shots::Shot;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

pub const DIR_NAME: &str = ".framestep";

#[derive(Clone, Debug)]
pub struct Project {
    /// The video folder (parent of `.framestep`).
    pub folder: PathBuf,
}

/// Write `bytes` to `path` through a temp file + rename, flushing the data to disk (`fsync`) before the rename and,
/// where the platform allows it (Unix), the parent directory afterwards so the rename itself survives a power cut.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let write = || -> io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    };
    if let Err(e) = write().and_then(|_| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    sync_parent_dir(path);
    Ok(())
}

/// `fsync` the folder that holds `path` (Unix only: Windows cannot open a directory as a file, and NTFS journals the rename).
pub(crate) fn sync_parent_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// `fsync` an existing file without changing it (used by Save for files that have nothing new to write).
pub(crate) fn sync_existing(path: &Path) -> io::Result<()> {
    std::fs::OpenOptions::new().read(true).write(true).open(path).and_then(|f| f.sync_all())?;
    sync_parent_dir(path);
    Ok(())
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
        atomic_write(&self.shot_png(&shot.id), &virgin_png_bytes(pristine, &shot.uuid, shot.stamp_burned_in)?)?;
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
        let original = std::fs::read(self.shot_json(&shot.id)).ok();
        if self.upgrade_in_memory(&mut shot) {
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

    /// Version upgrade without touching the disk. True if the shot changed.
    fn upgrade_in_memory(&self, shot: &mut Shot) -> bool {
        let (w, h) = image::image_dimensions(self.shot_png(&shot.id)).unwrap_or((shot.crop.w, shot.crop.h));
        shot.migrate(crate::annotations::short_side(w, h))
    }

    /// Legacy `.framestep/shots` of one video, upgraded in memory only (**never writes** - used for migration).
    pub fn load_shots_readonly(&self, video: &str) -> Vec<Shot> {
        let Ok(rd) = std::fs::read_dir(self.shots_dir()) else { return vec![] };
        let mut shots: Vec<Shot> = rd
            .flatten()
            .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
            .filter_map(|e| std::fs::read(e.path()).ok())
            .filter_map(|b| serde_json::from_slice::<Shot>(&b).ok())
            .map(|mut s| {
                self.upgrade_in_memory(&mut s);
                s
            })
            .filter(|s| s.video == video)
            .collect();
        shots.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));
        shots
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

// ===========================================================================================
// v0.2: per-video project folders
// ===========================================================================================

pub const PROJECT_FILE: &str = "framestep.json";
pub const SCREENSHOTS_DIR: &str = "Screenshots";
pub const MANIFEST_FILE: &str = "annotations.json";
pub const PROJECT_VERSION: u32 = 3;

/// Contents of `<project>/framestep.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectData {
    pub version: u32,
    /// File name (no directories) of the video inside the project folder.
    pub video: String,
    #[serde(default)]
    pub frame_count: usize,
    #[serde(default = "crate::flags::default_next_annotation_flag")]
    pub next_annotation_flag: u32,
    #[serde(default)]
    pub flags: Vec<crate::flags::Flag>,
    /// Annotations drawn on paused video frames, keyed by exact frame number.
    #[serde(default)]
    pub frame_annotations: BTreeMap<usize, Vec<Annotation>>,
}

impl ProjectData {
    pub fn new(video: &str) -> Self {
        Self { version: PROJECT_VERSION, video: video.to_string(), frame_count: 0, next_annotation_flag: 1, flags: vec![], frame_annotations: BTreeMap::new() }
    }
}

/// `Screenshots/annotations.json`
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShotManifest {
    pub version: u32,
    #[serde(default)]
    pub shots: Vec<Shot>,
}

impl Default for ShotManifest {
    fn default() -> Self {
        Self { version: 1, shots: vec![] }
    }
}

#[derive(Debug)]
pub struct ProjectOpenResult {
    pub project: Project,
    pub video_path: PathBuf,
    pub data: ProjectData,
    pub migrated_flags: usize,
    pub migrated_shots: usize,
}

/// Moving the video into a project folder failed. The original file was not touched.
#[derive(Debug, Clone)]
pub struct ProjectMoveError {
    /// The OS error text, suitable for showing to the user.
    pub message: String,
    pub video_path: PathBuf,
    /// Set only if the video *was* moved but writing project files afterwards failed.
    pub moved_to: Option<PathBuf>,
}

impl std::fmt::Display for ProjectMoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot move {} into a project folder: {}", self.video_path.display(), self.message)
    }
}
impl std::error::Error for ProjectMoveError {}

fn is_bare_file_name(v: &str) -> bool {
    !v.is_empty() && Path::new(v).file_name().map(|n| n == std::ffi::OsStr::new(v)).unwrap_or(false)
}

fn read_marker_video(dir: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct Marker {
        video: String,
    }
    let bytes = std::fs::read(dir.join(PROJECT_FILE)).ok()?;
    let m: Marker = serde_json::from_slice(&bytes).ok()?;
    is_bare_file_name(&m.video).then_some(m.video)
}

/// The video's own folder if it already is a project for exactly this video.
pub fn detect_project_for_video(video_path: &Path) -> Option<PathBuf> {
    let parent = video_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = video_path.file_name()?.to_string_lossy().to_string();
    (read_marker_video(parent)? == name).then(|| parent.to_path_buf())
}

/// If `dir` is a project folder whose video exists, `(dir, video path)`.
pub fn detect_project_dir(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let video = dir.join(read_marker_video(dir)?);
    video.is_file().then(|| (dir.to_path_buf(), video))
}

/// `<parent>/<stem>`, else `<stem> (2)`, `<stem> (3)`, ...
pub fn unique_project_dir(parent: &Path, stem: &str) -> PathBuf {
    let first = parent.join(stem);
    if !first.exists() {
        return first;
    }
    (2..).map(|n| parent.join(format!("{stem} ({n})"))).find(|p| !p.exists()).unwrap()
}

/// PNG bytes of a virgin screenshot: lossless RGBA with the FrameStep ID chunks (when `uuid` is non-empty) and, for a
/// v0.3 clean PNG, the `FrameStep-Stamp-Burned=1` marker.
pub fn virgin_png_bytes(img: &RgbaImage, uuid: &str, stamp_burned: bool) -> io::Result<Vec<u8>> {
    use crate::pngmeta::*;
    let mut meta: Vec<(String, String)> = vec![];
    if !uuid.is_empty() {
        meta.push((KEY_SHOT_ID.into(), uuid.to_string()));
        meta.push((KEY_ROLE.into(), ROLE_VIRGIN.into()));
    }
    if stamp_burned {
        meta.push((KEY_STAMP_BURNED.into(), "1".into()));
    }
    crate::export::encode_png_with_meta(img, &meta).map_err(io::Error::other)
}

fn stem_of(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "video".into())
}

/// Stream-copy `src` to `dst`, hashing the source while copying and then re-reading the destination.
/// On any error or digest mismatch `dst` is removed. Returns the hex digest.
pub fn copy_verified(src: &Path, dst: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let result = (|| -> Result<String, String> {
        let mut input = std::fs::File::open(src).map_err(|e| format!("cannot read {}: {e}", src.display()))?;
        let mut output = std::fs::OpenOptions::new().write(true).create_new(true).open(dst).map_err(|e| format!("cannot create {}: {e}", dst.display()))?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = input.read(&mut buf).map_err(|e| format!("read error: {e}"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            output.write_all(&buf[..n]).map_err(|e| format!("write error: {e}"))?;
        }
        output.sync_all().map_err(|e| format!("flush error: {e}"))?;
        drop(output);
        let src_hash = crate::pngmeta::hex(&hasher.finalize());
        let mut check = std::fs::File::open(dst).map_err(|e| format!("cannot re-read copy: {e}"))?;
        let mut h2 = Sha256::new();
        loop {
            let n = check.read(&mut buf).map_err(|e| format!("verify read error: {e}"))?;
            if n == 0 {
                break;
            }
            h2.update(&buf[..n]);
        }
        let dst_hash = crate::pngmeta::hex(&h2.finalize());
        if src_hash != dst_hash {
            return Err(format!("SHA-256 mismatch after copy (source {src_hash}, copy {dst_hash})"));
        }
        Ok(src_hash)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    result
}

impl Project {
    /// Open the folder of a v0.2 project (does not check that it exists).
    pub fn open_dir(dir: impl Into<PathBuf>) -> Self {
        Self::new(dir)
    }
    /// True if this folder is a v0.2 project (has `framestep.json`).
    pub fn is_project_layout(&self) -> bool {
        self.folder.join(PROJECT_FILE).is_file()
    }
    pub fn project_file(&self) -> PathBuf {
        self.folder.join(PROJECT_FILE)
    }
    pub fn screenshots_dir(&self) -> PathBuf {
        self.folder.join(SCREENSHOTS_DIR)
    }
    pub fn manifest_path(&self) -> PathBuf {
        self.screenshots_dir().join(MANIFEST_FILE)
    }
    /// Where exports go by default: beside the virgins for a project, `.framestep/exports` for a legacy folder.
    pub fn default_export_dir(&self) -> PathBuf {
        if self.is_project_layout() { self.screenshots_dir() } else { self.exports_dir() }
    }

    pub fn load_project_data(&self) -> Option<ProjectData> {
        let mut d: ProjectData = serde_json::from_slice(&std::fs::read(self.project_file()).ok()?).ok()?;
        d.next_annotation_flag = d.next_annotation_flag.max(1);
        Some(d)
    }
    pub fn save_project_data(&self, data: &ProjectData) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(data).map_err(io::Error::other)?;
        atomic_write(&self.project_file(), &json)
    }

    pub fn load_manifest(&self) -> ShotManifest {
        std::fs::read(self.manifest_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save_manifest(&self, m: &ShotManifest) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(m).map_err(io::Error::other)?;
        atomic_write(&self.manifest_path(), &json)
    }

    /// Insert or replace (by uuid) one shot record in the manifest.
    pub fn upsert_manifest_shot(&self, shot: &Shot) -> io::Result<()> {
        let mut m = self.load_manifest();
        match m.shots.iter_mut().find(|s| s.uuid == shot.uuid) {
            Some(slot) => *slot = shot.clone(),
            None => m.shots.push(shot.clone()),
        }
        self.save_manifest(&m)
    }

    /// Persist one screenshot record: into `Screenshots/annotations.json` for a v0.2 project, else the legacy `shots/<id>.json`.
    pub fn save_shot(&self, shot: &Shot) -> io::Result<()> {
        if self.is_project_layout() { self.upsert_manifest_shot(shot) } else { self.save_shot_meta(shot) }
    }

    /// A shot id (`<base>`, `<base>_2`, ...) used by no manifest record and no PNG in `Screenshots/`.
    pub fn unique_shot_id_v2(&self, base: &str) -> String {
        let manifest = self.load_manifest();
        let dir = self.screenshots_dir();
        let mut id = base.to_string();
        let mut n = 2;
        while manifest.shots.iter().any(|s| s.id == id) || dir.join(format!("{id}.png")).exists() || dir.join(format!("{id} clean.png")).exists() {
            id = format!("{base}_{n}");
            n += 1;
        }
        id
    }

    /// Delete a screenshot made in-app: its virgin PNG (at `png`) and its manifest record. Exports beside it are kept.
    pub fn delete_shot_v2(&self, uuid: &str, png: &Path) {
        let _ = std::fs::remove_file(png);
        let mut m = self.load_manifest();
        let before = m.shots.len();
        m.shots.retain(|s| s.uuid != uuid);
        if m.shots.len() != before {
            let _ = self.save_manifest(&m);
        }
    }

    /// An unused `<base>.png` name in `Screenshots/` (`<base>_2.png`, ...).
    pub fn unique_screenshot_name(&self, base: &str) -> String {
        let dir = self.screenshots_dir();
        let mut name = format!("{base}.png");
        let mut n = 2;
        while dir.join(&name).exists() {
            name = format!("{base}_{n}.png");
            n += 1;
        }
        name
    }

    /// Save an untouched native crop into `Screenshots/` (tagged `FrameStep-Shot-ID` / `FrameStep-Role=virgin`) and
    /// record it in the manifest. Fills in `uuid`, `pixel_hash`, `last_filename` (and `id` if empty). Returns the PNG path.
    pub fn save_virgin(&self, shot: &mut Shot, pristine: &RgbaImage) -> io::Result<PathBuf> {
        if shot.uuid.is_empty() {
            shot.uuid = crate::pngmeta::new_uuid();
        }
        shot.pixel_hash = crate::pngmeta::pixel_hash(pristine);
        let base = if shot.id.is_empty() { "screenshot".to_string() } else { shot.id.clone() };
        // v0.3 clean PNG (stamp burned in): `<id> clean.png`; a v0.2-style virgin keeps `<id>.png`
        let name = self.unique_screenshot_name(&if shot.stamp_burned_in { format!("{base} clean") } else { base });
        if shot.id.is_empty() {
            shot.id = name.trim_end_matches(".png").trim_end_matches(" clean").to_string();
        }
        shot.last_filename = name.clone();
        let path = self.screenshots_dir().join(&name);
        atomic_write(&path, &virgin_png_bytes(pristine, &shot.uuid, shot.stamp_burned_in)?)?;
        self.upsert_manifest_shot(shot)?;
        Ok(path)
    }

    /// Current path of a screenshot's virgin PNG (`last_filename`, else `<id>.png`).
    pub fn virgin_path(&self, shot: &Shot) -> PathBuf {
        let name = if shot.last_filename.is_empty() { format!("{}.png", shot.id) } else { shot.last_filename.clone() };
        self.screenshots_dir().join(name)
    }

    /// Scan `Screenshots/*.png` and reconcile with the manifest (see DESIGN-0.2.md section 3). Returns the shots whose
    /// PNG exists, with their current paths, oldest first. The manifest is rewritten if anything changed; records of
    /// deleted PNGs stay in it.
    pub fn rescan_screenshots(&self) -> Vec<(Shot, PathBuf)> {
        use crate::pngmeta::*;
        let mut manifest = self.load_manifest();
        let mut changed = false;
        let video = self.load_project_data().map(|d| d.video).unwrap_or_default();

        let mut pngs: Vec<(PathBuf, Vec<(String, String)>)> = std::fs::read_dir(self.screenshots_dir())
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("png")).unwrap_or(false))
                    .map(|p| {
                        let t = read_png_text(&p);
                        (p, t)
                    })
                    .collect()
            })
            .unwrap_or_default();
        pngs.retain(|(_, t)| !matches!(text_value(t, KEY_ROLE).as_deref(), Some(ROLE_EXPORT) | Some(ROLE_EXPORT_CLEAN)));
        pngs.sort_by(|a, b| a.0.cmp(&b.0));
        let fname = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        // A PNG still sitting under its recorded name wins when an Explorer copy carries the same id.
        pngs.sort_by_key(|(p, t)| {
            let n = fname(p);
            let exact = text_value(t, KEY_SHOT_ID).and_then(|u| manifest.shots.iter().find(|s| s.uuid == u).map(|s| s.last_filename == n)).unwrap_or(false);
            !exact
        });

        let mut claimed: std::collections::HashSet<usize> = Default::default();
        let mut found: Vec<(usize, PathBuf)> = vec![];
        let mut externals: Vec<(PathBuf, Option<String>, bool)> = vec![];
        let mut unmatched: Vec<(PathBuf, Option<String>, bool)> = vec![];
        for (path, texts) in &pngs {
            let uid = text_value(texts, KEY_SHOT_ID);
            let burned = text_value(texts, KEY_STAMP_BURNED).as_deref() == Some("1");
            let hit = uid.as_ref().and_then(|u| manifest.shots.iter().position(|s| &s.uuid == u)).filter(|i| !claimed.contains(i));
            match hit {
                Some(i) => {
                    claimed.insert(i);
                    found.push((i, path.clone()));
                }
                None => unmatched.push((path.clone(), uid, burned)),
            }
        }
        for (path, uid, burned) in unmatched {
            let hash = pixel_hash_of_file(&path);
            let by_hash = hash.as_ref().and_then(|h| manifest.shots.iter().enumerate().position(|(i, s)| !claimed.contains(&i) && &s.pixel_hash == h));
            match by_hash {
                Some(i) => {
                    claimed.insert(i);
                    found.push((i, path));
                }
                None => externals.push((path, uid, burned)),
            }
        }
        for (i, path) in &found {
            let n = fname(path);
            if manifest.shots[*i].last_filename != n {
                manifest.shots[*i].last_filename = n;
                changed = true;
            }
        }
        let mut result: Vec<(Shot, PathBuf)> = found.iter().map(|(i, p)| (manifest.shots[*i].clone(), p.clone())).collect();
        for (path, uid, burned) in externals {
            let Ok(img) = image::open(&path) else { continue };
            let img = img.to_rgba8();
            let (w, h) = img.dimensions();
            let uuid = uid.filter(|u| !manifest.shots.iter().any(|s| &s.uuid == u)).unwrap_or_else(new_uuid);
            let mut id = stem_of(&path);
            let mut n = 2;
            let base = id.clone();
            while manifest.shots.iter().any(|s| s.id == id) {
                id = format!("{base}_{n}");
                n += 1;
            }
            let created = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or_else(unix_now);
            let shot = Shot {
                version: crate::annotations::FORMAT_VERSION,
                id,
                video: video.clone(),
                frame: 0,
                second: 0,
                frame_in_second: 0,
                crop: crate::shots::CropRect { x: 0, y: 0, w, h },
                frame_size: [w, h],
                created,
                annotations: vec![],
                uuid,
                pixel_hash: pixel_hash(&img),
                last_filename: fname(&path),
                stamp_burned_in: burned,
            };
            manifest.shots.push(shot.clone());
            result.push((shot, path));
            changed = true;
        }
        if changed {
            if let Err(e) = self.save_manifest(&manifest) {
                eprintln!("could not save {}: {e}", self.manifest_path().display());
            }
        }
        result.sort_by(|a, b| (a.0.created, &a.0.id).cmp(&(b.0.created, &b.0.id)));
        result
    }

    /// Copy flags and screenshots of `video_file` out of a legacy `<legacy_parent>/.framestep` into this project.
    /// The legacy folder is only read. Returns (flags, shots) migrated.
    fn migrate_legacy(&self, legacy_parent: &Path, video_file: &str, data: &mut ProjectData) -> (usize, usize) {
        let legacy = Project::new(legacy_parent);
        if !legacy.root().is_dir() {
            return (0, 0);
        }
        let mut nflags = 0;
        if let Some(vd) = legacy.load_video_data(video_file) {
            nflags = vd.flags.len();
            data.flags = vd.flags;
            data.frame_count = vd.frame_count;
        }
        let mut manifest = self.load_manifest();
        let mut nshots = 0;
        for mut shot in legacy.load_shots_readonly(video_file) {
            let Ok(bytes) = std::fs::read(legacy.shot_png(&shot.id)) else { continue };
            let Ok(img) = image::load_from_memory(&bytes) else { continue };
            let uuid = crate::pngmeta::new_uuid();
            let Ok(tagged) = crate::pngmeta::embed_png_text(&bytes, &[(crate::pngmeta::KEY_SHOT_ID, &uuid), (crate::pngmeta::KEY_ROLE, crate::pngmeta::ROLE_VIRGIN)]) else { continue };
            let name = self.unique_screenshot_name(&shot.id);
            if atomic_write(&self.screenshots_dir().join(&name), &tagged).is_err() {
                continue;
            }
            shot.uuid = uuid;
            shot.pixel_hash = crate::pngmeta::pixel_hash(&img.to_rgba8());
            shot.last_filename = name;
            manifest.shots.push(shot);
            nshots += 1;
        }
        if nshots > 0 {
            let _ = self.save_manifest(&manifest);
        }
        (nflags, nshots)
    }

    /// Initialise the project files for a video that is already inside `dir`.
    fn init_in_dir(dir: &Path, video_file: &str, legacy_parent: &Path) -> io::Result<ProjectOpenResult> {
        let project = Project::new(dir);
        std::fs::create_dir_all(project.screenshots_dir())?;
        let mut data = ProjectData::new(video_file);
        let (migrated_flags, migrated_shots) = project.migrate_legacy(legacy_parent, video_file, &mut data);
        if !project.manifest_path().exists() {
            project.save_manifest(&ShotManifest::default())?;
        }
        project.save_project_data(&data)?;
        Ok(ProjectOpenResult { project, video_path: dir.join(video_file), data, migrated_flags, migrated_shots })
    }
}

/// Create `<parent>/<stem>/` next to the video and move the video into it with `std::fs::rename` (the bytes are never
/// rewritten or deleted). If the rename fails the directory just created is removed and the video is left where it was.
pub fn create_project_by_move(video_path: &Path) -> Result<ProjectOpenResult, ProjectMoveError> {
    let err = |message: String, moved_to: Option<PathBuf>| ProjectMoveError { message, video_path: video_path.to_path_buf(), moved_to };
    let parent = video_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf();
    let file_name = video_path.file_name().ok_or_else(|| err("not a file path".into(), None))?.to_string_lossy().to_string();
    let dir = unique_project_dir(&parent, &stem_of(video_path));
    std::fs::create_dir(&dir).map_err(|e| err(format!("cannot create {}: {e}", dir.display()), None))?;
    let dest = dir.join(&file_name);
    if let Err(e) = std::fs::rename(video_path, &dest) {
        let _ = std::fs::remove_dir(&dir); // only removes it if empty
        return Err(err(e.to_string(), None));
    }
    Project::init_in_dir(&dir, &file_name, &parent).map_err(|e| err(format!("video moved to {} but project files could not be written: {e}", dest.display()), Some(dest)))
}

/// Fallback when a rename is impossible: copy the video into a new project folder under `target_parent` and verify
/// SHA-256 of source and copy. The original is never touched. On any failure the partial copy and new folder are removed.
pub fn create_project_by_copy(video_path: &Path, target_parent: &Path) -> Result<ProjectOpenResult, String> {
    let file_name = video_path.file_name().ok_or("not a file path")?.to_string_lossy().to_string();
    let legacy_parent = video_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf();
    let dir = unique_project_dir(target_parent, &stem_of(video_path));
    std::fs::create_dir(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let dest = dir.join(&file_name);
    let cleanup = |dir: &Path, dest: &Path| {
        let _ = std::fs::remove_file(dest);
        let _ = std::fs::remove_dir_all(dir.join(SCREENSHOTS_DIR));
        let _ = std::fs::remove_file(dir.join(PROJECT_FILE));
        let _ = std::fs::remove_dir(dir);
    };
    if let Err(e) = copy_verified(video_path, &dest) {
        cleanup(&dir, &dest);
        return Err(e);
    }
    match Project::init_in_dir(&dir, &file_name, &legacy_parent) {
        Ok(r) => Ok(r),
        Err(e) => {
            cleanup(&dir, &dest);
            Err(format!("cannot write project files: {e}"))
        }
    }
}

/// Open an existing project folder (reads `framestep.json`; no files are changed).
pub fn open_project_dir(dir: &Path) -> Option<ProjectOpenResult> {
    let (dir, video_path) = detect_project_dir(dir)?;
    let project = Project::new(&dir);
    let data = project.load_project_data()?;
    Some(ProjectOpenResult { project, video_path, data, migrated_flags: 0, migrated_shots: 0 })
}
