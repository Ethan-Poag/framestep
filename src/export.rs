//! Annotated export: scaling plan, PNG metadata and encoding.
//!
//! Policy (docs/PIXEL_INTEGRITY.md): the crop's pixels are only ever **replicated** (nearest
//! neighbour: every output pixel is an exact copy of one native pixel, no interpolation). Annotations and the stamp are rendered
//! as antialiased vectors at the *output* resolution on top. The untouched native crop PNG in `.framestep/shots` is never changed.

use crate::annotations::Rgba;
use crate::settings::{ExportMode, ExportSettings, LockAxis, RatioMode};

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub jpeg: bool,
    pub quality: u8,
    pub mode: ExportMode,
    pub out_w: u32,
    pub out_h: u32,
    pub border: Rgba,
    pub ratio: RatioMode,
    pub lock: LockAxis,
    pub lock_px: u32,
}

impl ExportOptions {
    pub fn from_settings(s: &ExportSettings) -> Self {
        let (out_w, out_h) = s.output_size();
        Self { jpeg: s.jpeg, quality: s.jpeg_quality, mode: s.mode, out_w, out_h, border: s.border, ratio: s.ratio, lock: s.free_lock, lock_px: s.free_px }
    }
    pub fn with_jpeg(mut self, jpeg: bool) -> Self {
        self.jpeg = jpeg;
        self
    }
}

/// Where the crop goes on the output canvas and how it is scaled.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportPlan {
    /// The mode that is actually used (Native when the crop is not smaller than the output).
    pub mode: ExportMode,
    pub out_w: u32,
    pub out_h: u32,
    /// Image area on the canvas.
    pub img_x: u32,
    pub img_y: u32,
    pub img_w: u32,
    pub img_h: u32,
    pub crop_w: u32,
    pub crop_h: u32,
    /// Whole-number factor (IntegerFit only).
    pub factor: Option<u32>,
    /// True if a scaling mode was requested but the crop is larger than the output: exported at native size.
    pub native_fallback: bool,
    /// Fixed W x H canvas, or free shape with one locked side (then `lock` is set).
    pub ratio: RatioMode,
    pub lock: Option<(LockAxis, u32)>,
}

impl ExportPlan {
    /// Horizontal / vertical scale from native pixels to output pixels.
    pub fn scale_xy(&self) -> (f32, f32) {
        (self.img_w as f32 / self.crop_w as f32, self.img_h as f32 / self.crop_h as f32)
    }
    /// Mean scale (used for stroke widths and font sizes).
    pub fn scale(&self) -> f32 {
        let (a, b) = self.scale_xy();
        (a + b) / 2.0
    }
}

/// Decide the scaling for a `crop_w x crop_h` crop. Never downscales: a crop that does not fit inside
/// `out_w x out_h` in both dimensions is exported at native size.
pub fn plan(crop_w: u32, crop_h: u32, mode: ExportMode, out_w: u32, out_h: u32) -> ExportPlan {
    let native = |fallback: bool| ExportPlan { mode: ExportMode::Native, out_w: crop_w, out_h: crop_h, img_x: 0, img_y: 0, img_w: crop_w, img_h: crop_h, crop_w, crop_h, factor: None, native_fallback: fallback, ratio: RatioMode::Fixed, lock: None };
    if mode == ExportMode::Native {
        return native(false);
    }
    let (cw, ch) = (crop_w.max(1), crop_h.max(1));
    if cw > out_w || ch > out_h {
        return native(true);
    }
    let centre = |iw: u32, ih: u32| ((out_w - iw) / 2, (out_h - ih) / 2);
    match mode {
        ExportMode::IntegerFit => {
            let f = (out_w / cw).min(out_h / ch).max(1);
            let (iw, ih) = (cw * f, ch * f);
            let (x, y) = centre(iw, ih);
            ExportPlan { mode, out_w, out_h, img_x: x, img_y: y, img_w: iw, img_h: ih, crop_w: cw, crop_h: ch, factor: Some(f), native_fallback: false, ratio: RatioMode::Fixed, lock: None }
        }
        _ => {
            let s = (out_w as f64 / cw as f64).min(out_h as f64 / ch as f64);
            let iw = ((cw as f64 * s).round() as u32).clamp(1, out_w);
            let ih = ((ch as f64 * s).round() as u32).clamp(1, out_h);
            let (x, y) = centre(iw, ih);
            ExportPlan { mode: ExportMode::FillExactly, out_w, out_h, img_x: x, img_y: y, img_w: iw, img_h: ih, crop_w: cw, crop_h: ch, factor: None, native_fallback: false, ratio: RatioMode::Fixed, lock: None }
        }
    }
}

/// Free ratio: the output side `lock` is exactly `px` pixels, the other side follows the crop's shape.
/// Integer fit replicates by the largest whole factor that fits the locked side and pads **only along that axis**;
/// fill exactly scales by a non-integer factor so the locked side is exact with no padding at all.
/// A crop whose locked side is already larger than `px` is exported at native size (never downscaled).
pub fn plan_free(crop_w: u32, crop_h: u32, mode: ExportMode, lock: LockAxis, px: u32) -> ExportPlan {
    let (cw, ch) = (crop_w.max(1), crop_h.max(1));
    let mk = |mode, out: (u32, u32), img: (u32, u32), off: (u32, u32), factor, fallback| ExportPlan { mode, out_w: out.0, out_h: out.1, img_x: off.0, img_y: off.1, img_w: img.0, img_h: img.1, crop_w: cw, crop_h: ch, factor, native_fallback: fallback, ratio: RatioMode::Free, lock: Some((lock, px)) };
    let c_lock = if lock == LockAxis::Width { cw } else { ch };
    if mode == ExportMode::Native {
        return mk(ExportMode::Native, (cw, ch), (cw, ch), (0, 0), None, false);
    }
    if c_lock > px {
        return mk(ExportMode::Native, (cw, ch), (cw, ch), (0, 0), None, true);
    }
    match mode {
        ExportMode::IntegerFit => {
            let f = (px / c_lock).max(1);
            let (iw, ih) = (cw * f, ch * f);
            match lock {
                LockAxis::Width => mk(mode, (px, ih), (iw, ih), ((px - iw) / 2, 0), Some(f), false),
                LockAxis::Height => mk(mode, (iw, px), (iw, ih), (0, (px - ih) / 2), Some(f), false),
            }
        }
        _ => {
            let s = px as f64 / c_lock as f64;
            let other = |c: u32| ((c as f64 * s).round() as u32).max(1);
            match lock {
                LockAxis::Width => mk(ExportMode::FillExactly, (px, other(ch)), (px, other(ch)), (0, 0), None, false),
                LockAxis::Height => mk(ExportMode::FillExactly, (other(cw), px), (other(cw), px), (0, 0), None, false),
            }
        }
    }
}

/// The plan for a crop under the given export options (fixed canvas or free ratio).
pub fn plan_for(crop_w: u32, crop_h: u32, o: &ExportOptions) -> ExportPlan {
    match o.ratio {
        RatioMode::Fixed => plan(crop_w, crop_h, o.mode, o.out_w, o.out_h),
        RatioMode::Free => plan_free(crop_w, crop_h, o.mode, o.lock, o.lock_px),
    }
}

/// Source pixel index for output pixel `d` along one axis of the image area (nearest neighbour).
pub fn source_index(d: u32, dst_len: u32, src_len: u32) -> u32 {
    if dst_len == src_len {
        return d;
    }
    (((d as u64 * 2 + 1) * src_len as u64) / (dst_len as u64 * 2)).min(src_len as u64 - 1) as u32
}

/// File name suffix: "" for native, `_x4_1920x1080` for integer fit, `_fill4.27_1920x1080` for fill exactly.
pub fn file_suffix(p: &ExportPlan) -> String {
    let free = match p.lock {
        Some((LockAxis::Width, px)) if p.ratio == RatioMode::Free => format!("_free-w{px}"),
        Some((LockAxis::Height, px)) if p.ratio == RatioMode::Free => format!("_free-h{px}"),
        _ => String::new(),
    };
    match (p.mode, p.factor) {
        (ExportMode::IntegerFit, Some(f)) => format!("{free}_x{f}_{}x{}", p.out_w, p.out_h),
        (ExportMode::FillExactly, _) => format!("{free}_fill{:.2}_{}x{}", p.scale(), p.out_w, p.out_h),
        _ => String::new(),
    }
}

/// Human-readable description for the UI.
pub fn describe(p: &ExportPlan) -> String {
    if p.native_fallback {
        return format!("crop larger than output size: exported at native size {}x{}", p.crop_w, p.crop_h);
    }
    if let (RatioMode::Free, Some((axis, px))) = (p.ratio, p.lock) {
        let side = if axis == LockAxis::Width { "width" } else { "height" };
        return match p.factor {
            Some(f) => format!("free ratio, {side} {px}px: {}x{} output, crop x{f}, padded only along the {side}", p.out_w, p.out_h),
            None => format!("free ratio, {side} {px}px: {}x{} output, scaled x{:.2} with uneven pixel blocks", p.out_w, p.out_h, p.scale()),
        };
    }
    match (p.mode, p.factor) {
        (ExportMode::Native, _) => format!("native size {}x{}", p.crop_w, p.crop_h),
        (ExportMode::IntegerFit, Some(f)) => format!("{}x{} output, crop x{f} ({}x{} px) centred", p.out_w, p.out_h, p.img_w, p.img_h),
        _ => format!("{}x{} output, crop scaled x{:.2} with uneven pixel blocks", p.out_w, p.out_h, p.scale()),
    }
}

/// PNG text chunks documenting how the export was made (keywords are ASCII).
pub fn png_metadata(p: &ExportPlan, border: Rgba, source: &[(&str, String)]) -> Vec<(String, String)> {
    let mut m: Vec<(String, String)> = vec![("Software".into(), format!("FrameStep {}", env!("CARGO_PKG_VERSION")))];
    let mode = match (p.mode, p.native_fallback) {
        (ExportMode::Native, false) => "native",
        (ExportMode::Native, true) => "native (crop larger than output size)",
        (ExportMode::IntegerFit, _) => "integer-fit",
        (ExportMode::FillExactly, _) => "fill-exactly",
    };
    let scale = match (p.mode, p.factor) {
        (ExportMode::Native, _) => "1".to_string(),
        (_, Some(f)) => f.to_string(),
        _ => format!("{:.4}", p.scale()),
    };
    let resampling = if p.mode == ExportMode::Native { "none (native pixels)" } else { "nearest neighbour (pixel replication, no interpolation)" };
    let mut push = |k: &str, v: String| m.push((format!("FrameStep.{k}"), v));
    push("Scale", scale);
    push("ScaleMode", mode.to_string());
    push("Resampling", resampling.to_string());
    push("RatioMode", match (p.ratio, p.lock) {
        (RatioMode::Free, Some((LockAxis::Width, px))) => format!("free (width locked to {px})"),
        (RatioMode::Free, Some((LockAxis::Height, px))) => format!("free (height locked to {px})"),
        _ => "fixed".to_string(),
    });
    push("OutputSize", format!("{}x{}", p.out_w, p.out_h));
    push("NativeCropSize", format!("{}x{}", p.crop_w, p.crop_h));
    push("CanvasOffset", format!("{},{}", p.img_x, p.img_y));
    push("ImageArea", format!("{}x{}", p.img_w, p.img_h));
    push("Border", format!("#{:02x}{:02x}{:02x}", border[0], border[1], border[2]));
    push("Annotations", "vector, antialiased, rendered at output resolution".to_string());
    for (k, v) in source {
        push(k, v.clone());
    }
    m
}

/// Lossless 8-bit RGBA PNG with text chunks.
pub fn encode_png_with_meta(img: &image::RgbaImage, meta: &[(String, String)]) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, img.width(), img.height());
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Default);
        enc.set_adaptive_filter(png::AdaptiveFilterType::Adaptive);
        for (k, v) in meta {
            enc.add_text_chunk(k.clone(), v.clone()).map_err(|e| e.to_string())?;
        }
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(img.as_raw()).map_err(|e| e.to_string())?;
    }
    Ok(buf)
}

/// Render + encode one screenshot for export. Returns (bytes, file-name suffix, plan).
pub fn export_bytes(base: &image::RgbaImage, shot: &crate::shots::Shot, opts: &ExportOptions) -> Result<(Vec<u8>, String, ExportPlan), String> {
    let p = plan_for(base.width(), base.height(), opts);
    let img = crate::render::render_export(base, &shot.annotations, &p, opts.border);
    let suffix = file_suffix(&p);
    let bytes = if opts.jpeg {
        crate::render::encode(&img, true, opts.quality)?
    } else {
        let src = [
            ("Source", shot.video.clone()),
            ("Frame", shot.frame.to_string()),
            ("SecondAndFrame", format!("{}s frame{}", shot.second, shot.frame_in_second)),
            ("CropRect", format!("{},{},{},{}", shot.crop.x, shot.crop.y, shot.crop.w, shot.crop.h)),
        ];
        let mut meta = png_metadata(&p, opts.border, &src);
        add_role_tags(&mut meta, crate::pngmeta::ROLE_EXPORT, &shot.uuid);
        encode_png_with_meta(&img, &meta)?
    };
    Ok((bytes, suffix, p))
}

/// `FrameStep-Role` and `FrameStep-Source-Shot-ID` chunks so a rescan of `Screenshots/` ignores exports.
fn add_role_tags(meta: &mut Vec<(String, String)>, role: &str, uuid: &str) {
    meta.push((crate::pngmeta::KEY_ROLE.into(), role.into()));
    if !uuid.is_empty() {
        meta.push((crate::pngmeta::KEY_SOURCE_SHOT_ID.into(), uuid.into()));
    }
}

/// Is the shot cropped from its video frame?
pub fn is_cropped(shot: &crate::shots::Shot) -> bool {
    let c = shot.crop;
    c.x != 0 || c.y != 0 || c.w < shot.frame_size[0] || c.h < shot.frame_size[1]
}

/// An annotated export that is scaled or put on a canvas gets a matching "(clean)" file (same size, no annotations). At
/// native size the clean PNG in `Screenshots/` already is that file, so none is written.
pub fn needs_clean_copy(shot: &crate::shots::Shot, plan: &ExportPlan, base: &image::RgbaImage) -> bool {
    has_notes(shot) && (plan.mode != ExportMode::Native || plan.out_w != base.width() || plan.out_h != base.height())
}

/// Which label a default export name carries. `Clean`: nothing but the automatic frame-number stamp is on the picture.
/// `WithNotes`: the researcher added or changed something (see `has_notes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportLabel {
    Clean,
    WithNotes,
}

impl ExportLabel {
    pub fn word(self) -> &'static str {
        match self {
            ExportLabel::Clean => "clean",
            ExportLabel::WithNotes => "with notes",
        }
    }
}

/// Does the screenshot carry notes? Yes if any visible annotation exists. A v0.2 shot (stamp not burned in) also counts
/// as annotated when its stamp object was hidden; moving, recolouring or editing the stamp does not count. A v0.3 clean
/// PNG has no stamp object (the stamp is in its pixels), so there only the researcher's own annotations count.
pub fn has_notes(shot: &crate::shots::Shot) -> bool {
    use crate::annotations::Role;
    shot.annotations.iter().any(|a| match a.role {
        Role::Normal => a.visible,
        Role::Stamp => !a.visible,
    })
}

pub fn export_label(shot: &crate::shots::Shot) -> ExportLabel {
    if has_notes(shot) { ExportLabel::WithNotes } else { ExportLabel::Clean }
}

/// The name an export is built on: the virgin's file stem without the trailing ` clean` that the v0.3 clean PNG
/// carries (`clip_5m32s_frame25 clean` -> `clip_5m32s_frame25`), so `<base> clean.png` and `<base> with notes N.png` pair up.
/// A v0.2 virgin (`stamp_burned_in == false`) is used as it is.
pub fn base_of_stem(virgin_stem: &str, stamp_burned_in: bool) -> String {
    if stamp_burned_in {
        let n = virgin_stem.len();
        if n > 6 && virgin_stem.is_char_boundary(n - 6) && virgin_stem[n - 6..].eq_ignore_ascii_case(" clean") {
            return virgin_stem[..n - 6].to_string();
        }
    }
    virgin_stem.to_string()
}

/// File names of export number `n`: (main, companion). `<base> clean N.<ext>` or `<base> with notes N.<ext>`; the companion
/// `<base> with notes N (clean).<ext>` (the same size/canvas without the notes) exists for annotated exports only.
pub fn export_names(base: &str, label: ExportLabel, n: u32, ext: &str) -> (String, Option<String>) {
    let main = format!("{base} {} {n}.{ext}", label.word());
    let companion = (label == ExportLabel::WithNotes).then(|| format!("{base} with notes {n} (clean).{ext}"));
    (main, companion)
}

/// Smallest `N >= 1` such that neither `<base> <label> N.<ext>` nor (annotated exports) `<base> with notes N (clean).<ext>`
/// exists in `dir`. Each label counts on its own: the first annotated export is always `with notes 1`.
pub fn next_export_number(dir: &std::path::Path, base: &str, label: ExportLabel, ext: &str) -> u32 {
    (1u32..)
        .find(|&n| {
            let (a, b) = export_names(base, label, n, ext);
            !dir.join(a).exists() && b.map(|b| !dir.join(b).exists()).unwrap_or(true)
        })
        .unwrap()
}

/// Kept for compatibility: the number the next `with notes` export gets.
pub fn next_notes_number(dir: &std::path::Path, stem: &str, ext: &str) -> u32 {
    next_export_number(dir, stem, ExportLabel::WithNotes, ext)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportedFiles {
    pub annotated: std::path::PathBuf,
    pub clean: Option<std::path::PathBuf>,
}

/// Export one screenshot beside its virgin: `<base> clean N.<ext>` (nothing but the stamp) or `<base> with notes N.<ext>`
/// (see `has_notes` and `base_of_stem`) plus, for an annotated export that is scaled or on a canvas, the companion
/// `<base> with notes N (clean).<ext>` rendered with the same size, border and pixel replication but no annotations.
/// Never overwrites a file and never touches the virgin.
pub fn export_beside_virgin(base: &image::RgbaImage, shot: &crate::shots::Shot, opts: &ExportOptions, dir: &std::path::Path, virgin_stem: &str) -> Result<ExportedFiles, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let ext = if opts.jpeg { "jpg" } else { "png" };
    let (annotated_bytes, _suffix, plan) = export_bytes(base, shot, opts)?;
    let clean_bytes = if needs_clean_copy(shot, &plan, base) {
        let img = crate::render::render_export(base, &[], &plan, opts.border);
        Some(if opts.jpeg {
            crate::render::encode(&img, true, opts.quality)?
        } else {
            let mut meta: Vec<(String, String)> = png_metadata(&plan, opts.border, &[("Source", shot.video.clone())]);
            meta.retain(|(k, _)| k != "FrameStep.Annotations");
            meta.push(("FrameStep.Annotations".into(), "none (clean copy)".into()));
            add_role_tags(&mut meta, crate::pngmeta::ROLE_EXPORT_CLEAN, &shot.uuid);
            encode_png_with_meta(&img, &meta)?
        })
    } else {
        None
    };
    let base_name = base_of_stem(virgin_stem, shot.stamp_burned_in);
    let label = export_label(shot);
    let n = next_export_number(dir, &base_name, label, ext);
    let (main_name, companion_name) = export_names(&base_name, label, n, ext);
    let annotated = dir.join(main_name);
    let clean_path = clean_bytes.as_ref().and(companion_name).map(|c| dir.join(c));
    let write_new = |path: &std::path::Path, bytes: &[u8]| -> Result<(), String> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        f.write_all(bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    write_new(&annotated, &annotated_bytes)?;
    if let (Some(p), Some(b)) = (&clean_path, &clean_bytes) {
        if let Err(e) = write_new(p, b) {
            let _ = std::fs::remove_file(&annotated);
            return Err(e);
        }
    }
    Ok(ExportedFiles { annotated, clean: clean_path })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ExportMode::*;

    #[test]
    fn integer_fit_picks_largest_fitting_factor() {
        let p = plan(100, 60, IntegerFit, 1920, 1080);
        assert_eq!(p.factor, Some(18)); // min(1920/100=19, 1080/60=18)
        assert_eq!((p.img_w, p.img_h), (1800, 1080));
        assert_eq!((p.img_x, p.img_y), (60, 0));
        assert_eq!((p.out_w, p.out_h), (1920, 1080));
        // portrait crop: height limits
        let p = plan(48, 200, IntegerFit, 1920, 1080);
        assert_eq!(p.factor, Some(5));
        assert_eq!((p.img_w, p.img_h, p.img_x, p.img_y), (240, 1000, 840, 40));
        // exactly equal to the output: factor 1, no border
        let p = plan(1920, 1080, IntegerFit, 1920, 1080);
        assert_eq!((p.factor, p.img_x, p.img_y, p.native_fallback), (Some(1), 0, 0, false));
        // divides exactly
        let p = plan(480, 270, IntegerFit, 1920, 1080);
        assert_eq!((p.factor, p.img_w, p.img_h), (Some(4), 1920, 1080));
        // other presets
        assert_eq!(plan(100, 60, IntegerFit, 3840, 2160).factor, Some(36));
        assert_eq!(plan(100, 60, IntegerFit, 2560, 1440).factor, Some(24));
    }

    #[test]
    fn canvas_is_always_exactly_the_output_size_and_image_is_centred() {
        for (cw, ch) in [(1, 1), (7, 9), (333, 17), (640, 360), (1919, 1079), (1920, 1080), (25, 1000)] {
            for mode in [IntegerFit, FillExactly] {
                let p = plan(cw, ch, mode, 1920, 1080);
                assert_eq!((p.out_w, p.out_h), (1920, 1080), "{cw}x{ch} {mode:?}");
                assert!(p.img_x + p.img_w <= 1920 && p.img_y + p.img_h <= 1080);
                // centred (to within one pixel for odd leftovers)
                assert!((p.img_x as i64 - (1920 - p.img_w - p.img_x) as i64).abs() <= 1);
                assert!((p.img_y as i64 - (1080 - p.img_h - p.img_y) as i64).abs() <= 1);
            }
        }
    }

    #[test]
    fn crop_larger_than_output_is_never_downscaled() {
        for (cw, ch) in [(1921, 100), (100, 1081), (4000, 3000)] {
            for mode in [IntegerFit, FillExactly] {
                let p = plan(cw, ch, mode, 1920, 1080);
                assert!(p.native_fallback && p.mode == Native, "{cw}x{ch}");
                assert_eq!((p.out_w, p.out_h, p.img_w, p.img_h), (cw, ch, cw, ch));
                assert!(describe(&p).contains("larger than output"));
                assert_eq!(file_suffix(&p), "");
            }
        }
        let p = plan(100, 60, Native, 1920, 1080);
        assert!(!p.native_fallback && (p.out_w, p.out_h) == (100, 60));
    }

    #[test]
    fn fill_exactly_preserves_aspect_and_fills_one_dimension() {
        let p = plan(100, 60, FillExactly, 1920, 1080); // 100:60 is wider than 16:9? 1.667 < 1.778 -> height limits
        assert_eq!(p.img_h, 1080);
        assert_eq!(p.img_w, 1800);
        assert!(p.factor.is_none());
        let p = plan(160, 90, FillExactly, 1920, 1080); // same aspect: fills exactly
        assert_eq!((p.img_w, p.img_h, p.img_x, p.img_y), (1920, 1080, 0, 0));
        let p = plan(111, 90, FillExactly, 1920, 1080);
        assert_eq!(p.img_h, 1080);
        assert!((p.scale() - 12.0).abs() < 0.01);
    }

    #[test]
    fn source_index_is_nearest_neighbour() {
        // integer factor 4: blocks of exactly 4
        let idx: Vec<u32> = (0..12).map(|d| source_index(d, 12, 3)).collect();
        assert_eq!(idx, vec![0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2]);
        // non integer: all indices valid and non-decreasing, every source pixel used, block sizes differ by at most 1
        let idx: Vec<u32> = (0..10).map(|d| source_index(d, 10, 3)).collect();
        assert!(idx.windows(2).all(|w| w[0] <= w[1]) && *idx.last().unwrap() == 2 && idx[0] == 0);
        let counts: Vec<usize> = (0..3).map(|s| idx.iter().filter(|&&i| i == s).count()).collect();
        assert!(counts.iter().max().unwrap() - counts.iter().min().unwrap() <= 1, "{counts:?}");
        assert_eq!(source_index(5, 7, 7), 5);
    }

    #[test]
    fn suffixes() {
        assert_eq!(file_suffix(&plan(100, 60, IntegerFit, 1920, 1080)), "_x18_1920x1080");
        assert_eq!(file_suffix(&plan(100, 60, FillExactly, 1920, 1080)), "_fill18.00_1920x1080");
        assert_eq!(file_suffix(&plan(100, 60, Native, 1920, 1080)), "");
    }

    #[test]
    fn metadata_lists_scale_mode_sizes_offset_and_border() {
        let p = plan(100, 60, IntegerFit, 1920, 1080);
        let m = png_metadata(&p, [24, 24, 24, 255], &[("Source", "a.mp4".into())]);
        let get = |k: &str| m.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
        assert_eq!(get("FrameStep.Scale"), "18");
        assert_eq!(get("FrameStep.ScaleMode"), "integer-fit");
        assert_eq!(get("FrameStep.OutputSize"), "1920x1080");
        assert_eq!(get("FrameStep.NativeCropSize"), "100x60");
        assert_eq!(get("FrameStep.CanvasOffset"), "60,0");
        assert_eq!(get("FrameStep.Border"), "#181818");
        assert!(get("FrameStep.Resampling").contains("nearest"));
        assert_eq!(get("FrameStep.Source"), "a.mp4");
        assert!(m.iter().all(|(k, v)| k.len() < 80 && k.is_ascii() && v.is_ascii()));
    }
}
