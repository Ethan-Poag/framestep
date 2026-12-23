//! Screenshot-related behaviour of `AppState` (capture, load/save, export, textures).

use crate::annotations::{next_id, Annotation};
use crate::app::{AppState, FocusMode};
use crate::project::{unix_now, Project};
use crate::render;
use crate::shots::{crop_frame, shot_base_name, stamp_for_frame, CropRect, Shot};
use egui::{vec2, Rect};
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
        // The video must be visible to drag a rectangle on it. If we have to switch to the split view for that,
        // remember the layout so it is put back when the capture is done or cancelled (a capture never changes the layout).
        if matches!(self.focus_mode, FocusMode::ScreenshotOnly | FocusMode::TileGrid) && !self.fullscreen {
            self.capture_prev_mode = Some(self.focus_mode);
            self.focus_mode = FocusMode::VideoAndShot;
        }
        if self.focus_mode == FocusMode::VideoAndShot {
            self.pane_focus = crate::app::PaneFocus::Video;
        }
        self.capture = CaptureState::Armed;
    }

    pub fn cancel_capture(&mut self) {
        self.capture = CaptureState::Idle;
        if let Some(m) = self.capture_prev_mode.take() {
            self.focus_mode = m;
        }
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
            id: id.clone(),
            video: file_name,
            frame: n,
            second: sec,
            frame_in_second: fis,
            crop,
            frame_size: [frame.width, frame.height],
            created: unix_now(),
            annotations: anns,
            uuid: crate::pngmeta::new_uuid(),
            pixel_hash: crate::pngmeta::pixel_hash(&pristine),
            last_filename: format!("{id}.png"),
        };
        project.save_new_shot(&shot, &pristine).map_err(|e| format!("saving screenshot: {e}"))?;
        self.project = Some(project);
        self.shots.push(ShotEntry { meta: shot, image: Some(Arc::new(pristine)), rev: 0 });
        let idx = self.shots.len() - 1;
        self.select_shot(idx);
        self.capture = CaptureState::Idle;
        let prev_mode = self.capture_prev_mode.take();
        let (sec, fis) = (self.shots[idx].meta.second, self.shots[idx].meta.frame_in_second);
        match self.settings.after_capture {
            crate::settings::AfterCapture::OpenScreenshot => {
                // old behaviour: show the new screenshot, return to the tiles after the timer
                self.focus_mode = FocusMode::ScreenshotOnly;
                let secs = self.settings.auto_return_secs;
                if secs > 0.0 {
                    self.auto_return.start(now, secs);
                } else {
                    self.auto_return.cancel();
                }
            }
            crate::settings::AfterCapture::Stay => {
                // Keep the layout: put back the view we came from (tiles / screenshot view) if capturing had to
                // show the video; the split view just shows the new screenshot in its screenshot pane.
                if let Some(m) = prev_mode {
                    self.focus_mode = m;
                }
                self.toast(format!("Saved shot {} frame{}", crate::media::timebase::format_stamp_time(sec), fis));
            }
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
        let opts = crate::export::ExportOptions::from_settings(&self.settings.export).with_jpeg(jpeg);
        let (done, errors) = crate::project::export_batch(&project, &shots, &opts, dir);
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

    /// What an export of screenshot `idx` would do with the current settings.
    pub fn export_plan(&self, idx: usize) -> crate::export::ExportPlan {
        let o = crate::export::ExportOptions::from_settings(&self.settings.export);
        let c = self.shots[idx].meta.crop;
        crate::export::plan_for(c.w, c.h, &o)
    }

    /// Export one screenshot flattened (annotations + stamp burned in, scaled per the export settings) to
    /// `<dir>/<id>[_x4_1920x1080].png|jpg`. Returns the written path.
    pub fn export_shot(&mut self, idx: usize, jpeg: bool, dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
        self.flush_dirty();
        let img = self.ensure_image(idx).ok_or("cannot load image")?;
        let opts = crate::export::ExportOptions::from_settings(&self.settings.export).with_jpeg(jpeg);
        if let Some(project) = self.project.clone().filter(|p| p.is_project_layout()) {
            // v0.2 project: "<virgin stem> with notes N" (+ "(clean)") beside the virgin, following Explorer renames.
            let meta = &self.shots[idx].meta;
            let virgin = project.virgin_path(meta);
            let stem = virgin.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| meta.id.clone());
            return crate::export::export_beside_virgin(&img, meta, &opts, dir, &stem).map(|f| f.annotated);
        }
        let (bytes, suffix, _plan) = crate::export::export_bytes(&img, &self.shots[idx].meta, &opts)?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{}{}.{}", self.shots[idx].meta.id, suffix, if jpeg { "jpg" } else { "png" }));
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), self.now + 4.0));
    }
}

/// Automatic stamp font size: this fraction of the crop's shorter side (shrunk if the text would
/// be wider than 92 % of the crop).
pub const AUTO_STAMP_FRAC: f32 = 0.03;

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

    /// The untouched crop as a texture (no annotations), cached per filter. Annotations are drawn on top
    /// as a vector overlay at screen resolution (`overlay_tex`).
    pub fn pristine_tex(&mut self, ctx: &egui::Context, idx: usize, nearest: bool) -> Option<egui::TextureHandle> {
        let key = (self.shots[idx].meta.id.clone(), u64::MAX, nearest);
        let pass = ctx.cumulative_pass_nr();
        if let Some((t, used)) = self.tex_cache.get_mut(&key) {
            *used = pass;
            return Some(t.clone());
        }
        let img = self.ensure_image(idx)?;
        let t = Self::tex_from(ctx, format!("pristine:{}:{}", key.0, nearest), &img, nearest);
        self.tex_cache.insert(key, (t.clone(), pass));
        Some(t)
    }

    /// Annotations + stamp rendered as vectors at physical-pixel resolution for the visible part
    /// (`clip`, points) of an image drawn at `img_rect` (points). Returns the texture and the rect to paint it at.
    pub fn overlay_tex(&mut self, ctx: &egui::Context, idx: usize, img_rect: egui::Rect, clip: egui::Rect) -> Option<(egui::TextureHandle, egui::Rect)> {
        let ppp = ctx.pixels_per_point();
        let clip = clip.intersect(img_rect);
        if !clip.is_positive() {
            return None;
        }
        let (cw, ch) = (((clip.width() * ppp).round() as u32).max(1), ((clip.height() * ppp).round() as u32).max(1));
        let c = self.shots[idx].meta.crop;
        let lay = crate::render::Layout {
            sx: img_rect.width() * ppp / c.w as f32,
            sy: img_rect.height() * ppp / c.h as f32,
            ox: (img_rect.min.x - clip.min.x) * ppp,
            oy: (img_rect.min.y - clip.min.y) * ppp,
        };
        let q = |v: f32| (v * 100.0).round() as i64;
        let key = (self.shots[idx].meta.id.clone(), self.shots[idx].rev, cw, ch, q(lay.sx), q(lay.sy), q(lay.ox), q(lay.oy));
        if let Some((k, tex)) = &self.overlay_cache {
            if *k == key {
                return Some((tex.clone(), Rect::from_min_size(clip.min, vec2(cw as f32 / ppp, ch as f32 / ppp))));
            }
        }
        let img = crate::render::render_overlay(&self.shots[idx].meta.annotations, c.w, c.h, &lay, cw, ch);
        let Some(img) = img else {
            self.overlay_cache = None;
            return None;
        };
        let ci = egui::ColorImage::from_rgba_unmultiplied([cw as usize, ch as usize], img.as_raw());
        let tex = ctx.load_texture("annotation-overlay", ci, egui::TextureOptions::NEAREST);
        self.overlay_cache = Some((key, tex.clone()));
        Some((tex, Rect::from_min_size(clip.min, vec2(cw as f32 / ppp, ch as f32 / ppp))))
    }

    /// Drop textures that were not drawn recently (called once per frame).
    pub fn gc_textures(&mut self, ctx: &egui::Context) {
        let pass = ctx.cumulative_pass_nr();
        self.tex_cache.retain(|_, (_, used)| pass.saturating_sub(*used) < 3);
        self.tile_cache.retain(|_, (_, used)| pass.saturating_sub(*used) < 600);
    }
}

