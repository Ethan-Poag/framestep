//! Screenshot-related behaviour of `AppState` (capture, load/save, export, textures).

use crate::annotations::{next_id, Annotation};
use crate::app::{AppState, FocusMode};
use crate::project::{unix_now, Project};
use crate::render;
use crate::shots::{crop_frame, shot_base_name, stamp_for_frame, CropRect, Shot};
use image::RgbaImage;
use std::sync::Arc;

pub struct ShotEntry {
    pub meta: Shot,
    /// Pristine crop, loaded lazily from disk.
    pub image: Option<Arc<RgbaImage>>,
    /// Bumped whenever the annotations change (invalidates cached textures).
    pub rev: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CaptureState {
    #[default]
    Idle,
    /// Waiting for the user to drag a rectangle over the video.
    Armed,
}


impl AppState {
    pub fn project_for(path: &std::path::Path) -> Project {
        Project::new(path.parent().map(|p| p.to_path_buf()).unwrap_or_default())
    }

    /// (Re)load the screenshots belonging to the open video from `.framestep`.
    pub fn load_project_for_player(&mut self) {
        self.shots.clear();
        self.selected = None;
        self.project = None;
        let Some(p) = self.player.as_ref() else { return };
        let project = Self::project_for(&p.path);
        for meta in project.load_shots(Some(&p.file_name)) {
            self.shots.push(ShotEntry { meta, image: None, rev: 0 });
        }
        self.project = Some(project);
        self.selected = self.shots.len().checked_sub(1);
    }

    pub fn begin_capture(&mut self) {
        let Some(p) = self.player.as_mut() else {
            self.toast("Open a video first");
            return;
        };
        if !p.ready() {
            return;
        }
        p.pause();
        if matches!(self.focus_mode, FocusMode::ScreenshotOnly | FocusMode::TileGrid) {
            self.focus_mode = FocusMode::VideoAndShot;
        }
        self.capture = CaptureState::Armed;
    }

    pub fn cancel_capture(&mut self) {
        self.capture = CaptureState::Idle;
    }

    /// Take the screenshot: crop the frame currently shown (native resolution), stamp it, save
    /// it into `.framestep`, select it and start the auto-return timer.
    pub fn capture_crop(&mut self, crop: CropRect, now: f64) -> Result<usize, String> {
        let p = self.player.as_ref().ok_or("no video open")?;
        let frame = p.shown.clone().ok_or("no frame decoded yet")?;
        let ix = p.index.clone().ok_or("video not indexed")?;
        let project = self.project.clone().unwrap_or_else(|| Self::project_for(&p.path));
        let file_name = p.file_name.clone();
        let n = frame.index;
        let (sec, fis) = (ix.table.second_of(n), ix.table.frame_in_second(n));
        let pristine = crop_frame(&frame, crop);
        let id = project.unique_id(&shot_base_name(&file_name, sec, fis));
        let stamp = stamp_for_frame(&self.settings.stamp.template, &file_name, &ix.table, n);
        let mut anns: Vec<Annotation> = vec![];
        anns.push(default_stamp(next_id(&anns), stamp, pristine.width(), pristine.height(), &self.settings.stamp));
        let shot = Shot {
            version: crate::annotations::FORMAT_VERSION,
            id,
            video: file_name,
            frame: n,
            second: sec,
            frame_in_second: fis,
            crop,
            frame_size: [frame.width, frame.height],
            created: unix_now(),
            annotations: anns,
        };
        project.save_new_shot(&shot, &pristine).map_err(|e| format!("saving screenshot: {e}"))?;
        self.project = Some(project);
        self.shots.push(ShotEntry { meta: shot, image: Some(Arc::new(pristine)), rev: 0 });
        let idx = self.shots.len() - 1;
        self.select_shot(idx);
        self.focus_mode = FocusMode::ScreenshotOnly;
        self.capture = CaptureState::Idle;
        let secs = self.settings.auto_return_secs;
        if secs > 0.0 {
            self.auto_return.start(now, secs);
        } else {
            self.auto_return.cancel();
        }
        Ok(idx)
    }

    /// Make screenshot `idx` the current one (saves pending edits, clears the selection).
    pub fn select_shot(&mut self, idx: usize) {
        if self.selected != Some(idx) {
            self.shot_view.reset();
            self.flush_dirty();
            self.editor.selected = None;
            self.editor.draft = None;
        }
        self.selected = Some(idx);
    }

    /// Export every screenshot of the open video (or of the whole folder) flattened.
    pub fn export_all(&mut self, whole_folder: bool, jpeg: bool, dir: &std::path::Path) -> Result<usize, String> {
        self.flush_dirty();
        let project = self.project.clone().ok_or("no project")?;
        let video = self.player.as_ref().map(|p| p.file_name.clone());
        let shots = project.load_shots(if whole_folder { None } else { video.as_deref() });
        let q = self.settings.export.jpeg_quality;
        let (done, errors) = crate::project::export_batch(&project, &shots, jpeg, q, dir);
        if errors.is_empty() { Ok(done.len()) } else { Err(format!("{} exported, {} failed: {}", done.len(), errors.len(), errors[0])) }
    }

    pub fn ensure_image(&mut self, idx: usize) -> Option<Arc<RgbaImage>> {
        if self.shots[idx].image.is_none() {
            let project = self.project.as_ref()?;
            match project.load_shot_image(&self.shots[idx].meta.id) {
                Ok(i) => self.shots[idx].image = Some(Arc::new(i)),
                Err(e) => {
                    self.toast(format!("Cannot load screenshot: {e}"));
                    return None;
                }
            }
        }
        self.shots[idx].image.clone()
    }

    /// Flattened (annotations + stamp burned in) image of a screenshot.
    pub fn flattened(&mut self, idx: usize) -> Option<RgbaImage> {
        let img = self.ensure_image(idx)?;
        Some(render::render(&img, &self.shots[idx].meta.annotations))
    }

    pub fn save_meta(&mut self, idx: usize) {
        self.shots[idx].rev += 1;
        if let Some(pr) = &self.project {
            if let Err(e) = pr.save_shot_meta(&self.shots[idx].meta) {
                self.toast(format!("Cannot save: {e}"));
            }
        }
    }

    pub fn delete_shot(&mut self, idx: usize) {
        if let Some(pr) = &self.project {
            pr.delete_shot(&self.shots[idx].meta.id);
        }
        self.flush_dirty();
        self.editor.selected = None;
        self.editor.histories.remove(&self.shots[idx].meta.id);
        self.shots.remove(idx);
        self.selected = if self.shots.is_empty() { None } else { Some(idx.min(self.shots.len() - 1)) };
        if self.shots.is_empty() {
            self.focus_mode = FocusMode::VideoOnly;
        }
    }

    /// Export one screenshot flattened to `<dir>/<id>.png|jpg`. Returns the written path.
    pub fn export_shot(&mut self, idx: usize, jpeg: bool, dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
        self.flush_dirty();
        let img = self.flattened(idx).ok_or("cannot load image")?;
        let bytes = render::encode(&img, jpeg, self.settings.export.jpeg_quality)?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{}.{}", self.shots[idx].meta.id, if jpeg { "jpg" } else { "png" }));
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), self.now + 4.0));
    }
}

/// Automatic stamp font size: this fraction of the crop's shorter side (shrunk if the text would
/// be wider than 92 % of the crop).
pub const AUTO_STAMP_FRAC: f32 = 0.055;

/// Default stamp object for a new screenshot of `w x h`. Everything is relative to the crop:
/// font size (fraction of the shorter side; unitless setting x TEXT_UNIT, 0 = automatic) and margin
/// (setting is a percentage of the shorter side).
pub fn default_stamp(id: u32, text: String, w: u32, h: u32, cfg: &crate::settings::StampSettings) -> Annotation {
    let short = crate::annotations::short_side(w, h);
    let (tw, _) = render::text_size(&text, 1.0);
    let pad = if cfg.background { render::TEXT_PAD } else { 0.0 };
    let frac = if cfg.font_size > 0.0 {
        crate::annotations::text_frac(cfg.font_size)
    } else {
        let fit_px = (w as f32 * 0.92) / (tw + 2.0 * pad);
        AUTO_STAMP_FRAC.min(fit_px / short).max(0.005)
    };
    let size_px = frac * short;
    let [_, _, bw, bh] = render::text_bounds([0.0, 0.0], &text, size_px, cfg.background);
    use crate::settings::Corner::*;
    let m = cfg.margin / 100.0 * short;
    let x = match cfg.corner {
        TopLeft | BottomLeft => m,
        TopRight | BottomRight => (w as f32 - bw - m).max(0.0),
    };
    let y = match cfg.corner {
        TopLeft | TopRight => m,
        BottomLeft | BottomRight => (h as f32 - bh - m).max(0.0),
    };
    Annotation::new_stamp(id, text, [x, y], frac, cfg.color, if cfg.background { Some(cfg.bg_color) } else { None })
}
impl AppState {
    fn tex_from(ctx: &egui::Context, name: String, img: &RgbaImage, nearest: bool) -> egui::TextureHandle {
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        ctx.load_texture(name, ci, crate::shots::texture_options(nearest))
    }

    /// Would a screenshot of `w x h` image pixels, drawn `width_points` wide, be magnified past
    /// 100% (so it should use nearest-neighbour sampling)?
    pub fn nearest_for(&self, ctx: &egui::Context, width_points: f32, image_w: u32) -> bool {
        crate::shots::use_nearest(crate::shots::display_scale(width_points, ctx.pixels_per_point(), image_w), self.settings.nearest_when_zoomed)
    }

    /// Full-resolution composite (image + annotations + stamp), cached per revision and filter.
    /// `nearest` selects the sampling filter; the cache is keyed by it so crossing 100% swaps textures.
    pub fn composite_tex(&mut self, ctx: &egui::Context, idx: usize, nearest: bool) -> Option<egui::TextureHandle> {
        let key = (self.shots[idx].meta.id.clone(), self.shots[idx].rev, nearest);
        let pass = ctx.cumulative_pass_nr();
        if let Some((t, used)) = self.tex_cache.get_mut(&key) {
            *used = pass;
            return Some(t.clone());
        }
        let flat = self.flattened(idx)?;
        let t = Self::tex_from(ctx, format!("shot:{}:{}:{}", key.0, key.1, nearest), &flat, nearest);
        self.tex_cache.insert(key, (t.clone(), pass));
        Some(t)
    }

    /// Small texture for the tile grid (<= 480 px on the long side; display only - the stored
    /// pixels are never resampled).
    pub fn tile_tex(&mut self, ctx: &egui::Context, idx: usize, nearest: bool) -> Option<egui::TextureHandle> {
        let key = (self.shots[idx].meta.id.clone(), self.shots[idx].rev, nearest);
        let pass = ctx.cumulative_pass_nr();
        if let Some((t, used)) = self.tile_cache.get_mut(&key) {
            *used = pass;
            return Some(t.clone());
        }
        let flat = self.flattened(idx)?;
        let (w, h) = flat.dimensions();
        let (tw, th) = crate::shots::tile_dims(w, h);
        let small = if (tw, th) != (w, h) { image::imageops::resize(&flat, tw, th, image::imageops::FilterType::Triangle) } else { flat };
        let t = Self::tex_from(ctx, format!("tile:{}:{}:{}", key.0, key.1, nearest), &small, nearest);
        self.tile_cache.insert(key, (t.clone(), pass));
        Some(t)
    }

    /// Drop textures that were not drawn recently (called once per frame).
    pub fn gc_textures(&mut self, ctx: &egui::Context) {
        let pass = ctx.cumulative_pass_nr();
        self.tex_cache.retain(|_, (_, used)| pass.saturating_sub(*used) < 3);
        self.tile_cache.retain(|_, (_, used)| pass.saturating_sub(*used) < 600);
    }
}

