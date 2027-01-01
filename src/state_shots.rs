//! Screenshot-related behaviour of `AppState` (capture, load/save, export, textures).

use crate::annotations::{next_id, Annotation};
use crate::app::{AppState, FocusMode};
use crate::editor::EditTarget;
use crate::project::{unix_now, Project};
use crate::render;
use crate::shots::{crop_frame, shot_base_name, stamp_for_frame, CropRect, Shot};
use egui::{vec2, Rect};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::Arc;

pub struct ShotEntry {
    pub meta: Shot,
    /// Where the virgin PNG currently is (follows renames found by the `Screenshots/` rescan).
    pub png_path: PathBuf,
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

    /// (Re)load the screenshots belonging to the open video: from `Screenshots/` + `framestep.json` for a v0.2 project
    /// (flags, auto-flag counter, video-frame annotations), else from the legacy `.framestep` folder.
    pub fn load_project_for_player(&mut self) {
        self.commit_inline_edit();
        self.shots.clear();
        self.selected = None;
        self.project = None;
        self.frame_annotations.clear();
        self.frame_rev += 1;
        self.editor.frame_histories.clear();
        self.editor.selected = None;
        self.editor.dirty_frame = None;
        self.editor.last_video_frame = None;
        let Some(p) = self.player.as_ref() else { return };
        let (path, file_name) = (p.path.clone(), p.file_name.clone());
        if let Some(dir) = crate::project::detect_project_for_video(&path) {
            let project = Project::open_dir(dir);
            if let Some(d) = project.load_project_data() {
                self.flags = crate::flags::Flags::from_vec_with_counter(d.flags, d.next_annotation_flag);
                self.frame_annotations = d.frame_annotations.into_iter().filter(|(_, v)| !v.is_empty()).collect();
            }
            self.project = Some(project);
            self.last_rescan = self.now;
            self.rescan_shots();
            self.selected = self.shots.len().checked_sub(1);
            return;
        }
        let project = Self::project_for(&path);
        for meta in project.load_shots(Some(&file_name)) {
            let png_path = project.shot_png(&meta.id);
            self.shots.push(ShotEntry { meta, png_path, image: None, rev: 0 });
        }
        self.project = Some(project);
        self.selected = self.shots.len().checked_sub(1);
    }

    /// Cheap fingerprint of `Screenshots/*.png` (names, sizes, modification times) - no file is opened.
    pub fn screenshots_signature(&self) -> Vec<(String, u64, u128)> {
        let Some(pr) = self.project.as_ref().filter(|p| p.is_project_layout()) else { return vec![] };
        let mut v: Vec<(String, u64, u128)> = std::fs::read_dir(pr.screenshots_dir())
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().extension().map(|x| x.eq_ignore_ascii_case("png")).unwrap_or(false))
                    .filter_map(|e| {
                        let m = e.metadata().ok()?;
                        let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
                        Some((e.file_name().to_string_lossy().to_string(), m.len(), t))
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    /// Reconcile `st.shots` with the PNGs in `<project>/Screenshots/` (renamed, deleted and externally added files),
    /// keeping in-memory edits, loaded images and the selection (by shot uuid). v0.2 projects only.
    pub fn rescan_shots(&mut self) {
        let Some(project) = self.project.clone().filter(|p| p.is_project_layout()) else { return };
        self.commit_inline_edit();
        self.flush_dirty();
        let list = project.rescan_screenshots();
        self.scan_sig = self.screenshots_signature();
        let sel_uuid = self.selected.and_then(|i| self.shots.get(i)).map(|s| s.meta.uuid.clone());
        let sel_old = self.selected;
        let mut old: Vec<Option<ShotEntry>> = std::mem::take(&mut self.shots).into_iter().map(Some).collect();
        let mut fresh: Vec<ShotEntry> = vec![];
        for (shot, path) in list {
            let reuse = old.iter().position(|o| o.as_ref().map(|e| e.meta.uuid == shot.uuid).unwrap_or(false));
            match reuse.and_then(|i| old[i].take()) {
                Some(mut e) => {
                    e.png_path = path;
                    e.meta.last_filename = shot.last_filename;
                    fresh.push(e);
                }
                None => fresh.push(ShotEntry { meta: shot, png_path: path, image: None, rev: 0 }),
            }
        }
        self.shots = fresh;
        self.selected = match sel_uuid.clone().and_then(|u| self.shots.iter().position(|s| s.meta.uuid == u)) {
            Some(i) => Some(i),
            None if self.shots.is_empty() => None,
            None => sel_old.map(|i| i.min(self.shots.len() - 1)),
        };
        let kept = sel_uuid.as_ref().map(|u| self.shots.iter().any(|s| &s.meta.uuid == u)).unwrap_or(false);
        if sel_old.is_some() && !kept {
            self.editor.selected = None; // the screenshot whose object was selected is gone
        }
        let order = self.tile_order();
        self.tile_sel.retain_existing(&order);
        if matches!(&self.rename, Some(r) if !order.contains(&r.shot_id)) {
            self.rename = None;
        }
        if let Some(d) = &mut self.delete_req {
            d.ids.retain(|i| order.contains(i));
        }
        if matches!(&self.delete_req, Some(d) if d.ids.is_empty()) {
            self.delete_req = None;
        }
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
        self.capture_crop_impl(crop, now, true)
    }

    /// Capture the way v0.2 did: the stamp is NOT burned into the PNG but kept as an editable vector annotation
    /// (`stamp_burned_in == false`, file `<id>.png`). Only meant for tests of the v0.2 compatibility path.
    pub fn capture_crop_v02_style(&mut self, crop: CropRect, now: f64) -> Result<usize, String> {
        self.capture_crop_impl(crop, now, false)
    }

    fn capture_crop_impl(&mut self, crop: CropRect, now: f64, burn: bool) -> Result<usize, String> {
        // The shot is cut from the exact conversion of the frame (normally already there: the paused frame is upgraded
        // as soon as the player rests); if it is not ready within 3 s the fast one is used and the user is told.
        let exact = self.player.as_mut().ok_or("no video open")?.ensure_accurate(std::time::Duration::from_secs(3));
        let p = self.player.as_ref().ok_or("no video open")?;
        let frame = p.shown.clone().ok_or("no frame decoded yet")?;
        let ix = p.index.clone().ok_or("video not indexed")?;
        let project = self.project.clone().unwrap_or_else(|| Self::project_for(&p.path));
        let file_name = p.file_name.clone();
        let n = frame.index;
        let (sec, fis) = (ix.table.second_of(n), ix.table.frame_in_second(n));
        let pristine = crop_frame(&frame, crop);
        let v2 = project.is_project_layout();
        let base = shot_base_name(&file_name, sec, fis);
        let id = if v2 { project.unique_shot_id_v2(&base) } else { project.unique_id(&base) };
        // v0.3: the frame-number stamp is burned into the PNG at native resolution (a vector drawn on the crop's own
        // pixels - no video pixel is resampled; pixels outside the stamp's box stay bit-identical). The record then
        // has no stamp object, so nothing draws it a second time.
        let stamp = stamp_for_frame(&self.settings.stamp.template, &file_name, &ix.table, n);
        let stamp_ann = default_stamp(next_id(&[]), stamp, pristine.width(), pristine.height(), &self.settings.stamp);
        let (pristine, anns) = if burn { (burn_stamp(&pristine, &stamp_ann), vec![]) } else { (pristine, vec![stamp_ann]) };
        let mut shot = Shot {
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
            stamp_burned_in: burn,
        };
        // v0.2: the untouched virgin goes to `<project>/Screenshots/` tagged with its shot id; legacy: `.framestep/shots`.
        let png_path = if v2 {
            project.save_virgin(&mut shot, &pristine).map_err(|e| format!("saving screenshot: {e}"))?
        } else {
            project.save_new_shot(&shot, &pristine).map_err(|e| format!("saving screenshot: {e}"))?;
            project.shot_png(&id)
        };
        self.project = Some(project);
        self.shots.push(ShotEntry { meta: shot, png_path, image: Some(Arc::new(pristine)), rev: 0 });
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
                self.toast(format!("Saved shot {} frame{}{}", crate::media::timebase::format_stamp_time(sec), fis, if exact { "" } else { " (taken from the fast preview conversion: the exact one was not ready)" }));
            }
        }
        self.begin_rename_after_capture(idx);
        Ok(idx)
    }

    /// Make screenshot `idx` the current one (saves pending edits, clears the selection).
    pub fn select_shot(&mut self, idx: usize) {
        if self.selected != Some(idx) {
            self.shot_view.reset();
            self.commit_inline_edit();
            self.flush_dirty();
            self.editor.selected = None;
            self.editor.draft = None;
        }
        self.selected = Some(idx);
    }

    /// Export every screenshot of the open video (or of the whole folder) flattened. In a v0.2 project every
    /// screenshot goes beside its virgin as `<virgin stem> clean N` / `with notes N` (+ a companion when cropped/scaled).
    pub fn export_all(&mut self, whole_folder: bool, jpeg: bool, dir: &std::path::Path) -> Result<usize, String> {
        self.commit_inline_edit();
        self.flush_dirty();
        let project = self.project.clone().ok_or("no project")?;
        let opts = crate::export::ExportOptions::from_settings(&self.settings.export).with_jpeg(jpeg);
        if project.is_project_layout() {
            let (mut done, mut errors) = (0usize, vec![]);
            for idx in 0..self.shots.len() {
                let r = self.ensure_image(idx).ok_or_else(|| "cannot load image".to_string()).and_then(|img| {
                    let stem = self.shots[idx].png_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| self.shots[idx].meta.id.clone());
                    crate::export::export_beside_virgin(&img, &self.shots[idx].meta, &opts, dir, &stem)
                });
                match r {
                    Ok(_) => done += 1,
                    Err(e) => errors.push(format!("{}: {e}", self.shots[idx].meta.id)),
                }
            }
            self.rescan_shots();
            return if errors.is_empty() { Ok(done) } else { Err(format!("{done} exported, {} failed: {}", errors.len(), errors[0])) };
        }
        let video = self.player.as_ref().map(|p| p.file_name.clone());
        let shots = project.load_shots(if whole_folder { None } else { video.as_deref() });
        let (done, errors) = crate::project::export_batch(&project, &shots, &opts, dir);
        if errors.is_empty() { Ok(done.len()) } else { Err(format!("{} exported, {} failed: {}", done.len(), errors.len(), errors[0])) }
    }

    pub fn ensure_image(&mut self, idx: usize) -> Option<Arc<RgbaImage>> {
        if self.shots[idx].image.is_none() {
            match image::open(&self.shots[idx].png_path).map(|i| i.to_rgba8()) {
                Ok(i) => self.shots[idx].image = Some(Arc::new(i)),
                Err(e) => {
                    let e = e.to_string();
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
            let result = pr.save_shot(&self.shots[idx].meta);
            self.note_shot_write(idx, result.is_ok());
            if let Err(e) = result {
                self.toast(format!("Cannot save: {e}"));
            }
        }
    }

    /// What an export of screenshot `idx` would do with the current settings.
    pub fn export_plan(&self, idx: usize) -> crate::export::ExportPlan {
        let o = crate::export::ExportOptions::from_settings(&self.settings.export);
        let c = self.shots[idx].meta.crop;
        crate::export::plan_for(c.w, c.h, &o)
    }

    /// Export one screenshot flattened (annotations + stamp burned in, scaled per the export settings). In a v0.2 project
    /// beside its virgin as `<stem> clean N` / `<stem> with notes N`; in a legacy folder `<dir>/<id>[_x4_1920x1080].png|jpg`.
    /// Returns the written path.
    pub fn export_shot(&mut self, idx: usize, jpeg: bool, dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
        let r = self.export_one(idx, jpeg, dir);
        if r.is_ok() {
            self.rescan_shots();
        }
        r
    }

    /// `export_shot` without the rescan of `Screenshots/` (batch callers rescan once at the end).
    pub fn export_one(&mut self, idx: usize, jpeg: bool, dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
        self.commit_inline_edit();
        self.flush_dirty();
        let img = self.ensure_image(idx).ok_or("cannot load image")?;
        let opts = crate::export::ExportOptions::from_settings(&self.settings.export).with_jpeg(jpeg);
        if self.project.as_ref().map(|p| p.is_project_layout()).unwrap_or(false) {
            // v0.2 project: "<virgin stem> with notes N" (+ "(clean)") beside the virgin, following Explorer renames.
            let meta = &self.shots[idx].meta;
            let stem = self.shots[idx].png_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| meta.id.clone());
            let files = crate::export::export_beside_virgin(&img, meta, &opts, dir, &stem)?;
            return Ok(files.annotated);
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

/// The crop with the stamp drawn on it at native resolution (antialiased vector text on a translucent pill). Only the
/// pixels inside the stamp's box change.
pub fn burn_stamp(crop: &RgbaImage, stamp: &Annotation) -> RgbaImage {
    render::render(crop, std::slice::from_ref(stamp))
}

/// Pixel box `[x0, y0, x1, y1)` (1 px safety margin for antialiasing) that burning `stamp` into a `w x h` crop can change.
/// Every pixel outside it is bit-identical to the video frame.
pub fn stamp_box(stamp: &Annotation, w: u32, h: u32) -> [u32; 4] {
    let crate::annotations::Kind::Text { pos, text, size, bg } = &stamp.kind else { return [0, 0, w, h] };
    let size_px = (size * crate::annotations::short_side(w, h)).max(4.0); // the renderer's minimum font size
    let [x, y, bw, bh] = render::text_bounds(*pos, text, size_px, bg.is_some());
    [(x.floor() - 1.0).max(0.0) as u32, (y.floor() - 1.0).max(0.0) as u32, ((x + bw).ceil() + 1.0).min(w as f32) as u32, ((y + bh).ceil() + 1.0).min(h as f32) as u32]
}

/// Number of pixels outside `bx` (see `stamp_box`) in which the two images differ (sizes must be equal).
pub fn diff_outside_box(a: &RgbaImage, b: &RgbaImage, bx: [u32; 4]) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    a.enumerate_pixels().filter(|(x, y, p)| !(*x >= bx[0] && *x < bx[2] && *y >= bx[1] && *y < bx[3]) && *p != b.get_pixel(*x, *y)).count()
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
        self.overlay_tex_for(ctx, EditTarget::Shot(idx), img_rect, clip)
    }

    /// `overlay_tex` for a screenshot or a video frame (native size = frame size; only that exact frame's annotations).
    /// The annotation being edited in place is left out (the editor draws it).
    pub fn overlay_tex_for(&mut self, ctx: &egui::Context, t: EditTarget, img_rect: egui::Rect, clip: egui::Rect) -> Option<(egui::TextureHandle, egui::Rect)> {
        let ppp = ctx.pixels_per_point();
        let clip = clip.intersect(img_rect);
        if !clip.is_positive() {
            return None;
        }
        // nothing to draw (the common case while a video plays): no texture work at all
        if !self.anns_of(t).iter().any(|a| a.visible) {
            return None;
        }
        let (nw, nh, rev, name) = match t {
            EditTarget::Shot(i) => {
                let c = self.shots[i].meta.crop;
                (c.w, c.h, self.shots[i].rev, self.shots[i].meta.id.clone())
            }
            EditTarget::VideoFrame(f) => {
                let (w, h) = self.video_dims()?;
                (w, h, self.frame_rev, format!("video-frame:{f}"))
            }
        };
        let (cw, ch) = (((clip.width() * ppp).round() as u32).max(1), ((clip.height() * ppp).round() as u32).max(1));
        let lay = crate::render::Layout {
            sx: img_rect.width() * ppp / nw as f32,
            sy: img_rect.height() * ppp / nh as f32,
            ox: (img_rect.min.x - clip.min.x) * ppp,
            oy: (img_rect.min.y - clip.min.y) * ppp,
        };
        let q = |v: f32| (v * 100.0).round() as i64;
        let key = (name, rev, cw, ch, q(lay.sx), q(lay.sy), q(lay.ox), q(lay.oy));
        let cache = if matches!(t, EditTarget::Shot(_)) { &self.overlay_cache } else { &self.video_overlay_cache };
        if let Some((k, tex)) = cache {
            if *k == key {
                return Some((tex.clone(), Rect::from_min_size(clip.min, vec2(cw as f32 / ppp, ch as f32 / ppp))));
            }
        }
        let editing = self.editor.inline_edit.filter(|_| self.editor.inline_target == Some(t));
        let img = match editing {
            Some(id) => {
                let anns: Vec<Annotation> = self.anns_of(t).iter().filter(|a| a.id != id).cloned().collect();
                crate::render::render_overlay(&anns, nw, nh, &lay, cw, ch)
            }
            None => crate::render::render_overlay(self.anns_of(t), nw, nh, &lay, cw, ch),
        };
        let slot = if matches!(t, EditTarget::Shot(_)) { &mut self.overlay_cache } else { &mut self.video_overlay_cache };
        let Some(img) = img else {
            *slot = None;
            return None;
        };
        let ci = egui::ColorImage::from_rgba_unmultiplied([cw as usize, ch as usize], img.as_raw());
        let tex = ctx.load_texture(if matches!(t, EditTarget::Shot(_)) { "annotation-overlay" } else { "video-annotation-overlay" }, ci, egui::TextureOptions::NEAREST);
        *slot = Some((key, tex.clone()));
        Some((tex, Rect::from_min_size(clip.min, vec2(cw as f32 / ppp, ch as f32 / ppp))))
    }

    /// Drop textures that were not drawn recently (called once per frame).
    pub fn gc_textures(&mut self, ctx: &egui::Context) {
        let pass = ctx.cumulative_pass_nr();
        self.tex_cache.retain(|_, (_, used)| pass.saturating_sub(*used) < 3);
        self.tile_cache.retain(|_, (_, used)| pass.saturating_sub(*used) < 600);
    }
}

