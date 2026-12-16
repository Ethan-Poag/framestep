//! Exports of a processed frame: corrected PNG, flow visualisation PNG, raw field `.npy`,
//! comparison PNG and a sidecar JSON. Every file says it is processed.
//!
//! Field file format (`*_field.npy`, NumPy format 1.0): little-endian float32, shape `(H, W, 2)`
//! C-order, `field[y, x, 0] = dx`, `field[y, x, 1] = dy`, in full-resolution pixels. The
//! processed pixel at `(x, y)` was sampled from the *original* frame at `(x + dx, y + dy)`:
//! `processed(x, y) = original(x + dx, y + dy)` (pixel-centre coordinates, edge-clamped).

use super::{DewarpResult, FieldMap, Params};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{Rgba, RgbaImage};
use serde::Serialize;

fn font() -> &'static FontRef<'static> {
    static F: std::sync::OnceLock<FontRef<'static>> = std::sync::OnceLock::new();
    F.get_or_init(|| FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).expect("builtin font"))
}

pub fn text_width(text: &str, size: f32) -> f32 {
    let sf = font().as_scaled(PxScale::from(size));
    text.chars().map(|c| sf.h_advance(sf.scaled_glyph(c).id)).sum()
}

/// Draw one line of text with a translucent dark box behind it.
pub fn draw_label(img: &mut RgbaImage, x: i32, y: i32, size: f32, text: &str, fg: [u8; 3]) {
    let sf = font().as_scaled(PxScale::from(size));
    let pad = (size * 0.3).ceil() as i32;
    let (tw, th) = (text_width(text, size).ceil() as i32, sf.height().ceil() as i32);
    for yy in (y - pad).max(0)..(y + th + pad).min(img.height() as i32) {
        for xx in (x - pad).max(0)..(x + tw + pad).min(img.width() as i32) {
            let p = img.get_pixel_mut(xx as u32, yy as u32);
            for c in 0..3 {
                p[c] = (p[c] as f32 * 0.35) as u8;
            }
        }
    }
    let mut cx = x as f32;
    let base = y as f32 + sf.ascent();
    for ch in text.chars() {
        let g = sf.scaled_glyph(ch);
        let id = g.id;
        let adv = sf.h_advance(id);
        let mut gl = g;
        gl.position = ab_glyph::point(cx, base);
        if let Some(og) = font().outline_glyph(gl) {
            let b = og.px_bounds();
            og.draw(|gx, gy, cov| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                    let p = img.get_pixel_mut(px as u32, py as u32);
                    for c in 0..3 {
                        p[c] = (p[c] as f32 * (1.0 - cov) + fg[c] as f32 * cov) as u8;
                    }
                }
            });
        }
        cx += adv;
    }
}

/// Burn the "processed" stamp (optional extra lines first, e.g. the normal frame stamp) in the
/// bottom-left corner.
pub fn burn_stamp(img: &mut RgbaImage, extra_lines: &[String]) {
    let size = (img.height() as f32 * 0.03).clamp(12.0, 40.0);
    let line_h = (size * 1.4) as i32;
    let mut lines: Vec<String> = extra_lines.to_vec();
    lines.push(super::STAMP_LINE.to_string());
    let mut y = img.height() as i32 - line_h * lines.len() as i32 - 6;
    for (i, l) in lines.iter().enumerate() {
        let col = if i + 1 == lines.len() { [255, 214, 64] } else { [255, 255, 255] };
        draw_label(img, 8, y.max(0), size, l, col);
        y += line_h;
    }
}

fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h6 = (h.rem_euclid(1.0)) * 6.0;
    let i = h6.floor();
    let f = h6 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [(r * 255.0 + 0.5) as u8, (g * 255.0 + 0.5) as u8, (b * 255.0 + 0.5) as u8]
}

/// Colour-wheel flow visualisation: hue = direction, saturation = magnitude / `max_mag`
/// (white = no displacement). A wheel legend and the scale are drawn in the bottom-right corner.
pub fn flow_viz(map: &FieldMap, max_mag: f32) -> RgbaImage {
    let (w, h) = (map.full_w, map.full_h);
    let max_mag = max_mag.max(0.5);
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = map.at(x, y);
            let m = (dx * dx + dy * dy).sqrt();
            let c = hsv(dy.atan2(dx) / std::f32::consts::TAU, (m / max_mag).min(1.0), 1.0);
            img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
        }
    }
    let r = (h as f32 * 0.09).clamp(24.0, 120.0) as i32;
    let (cx, cy) = (w as i32 - r - 12, h as i32 - r - 40.min(h as i32 / 6));
    for y in -r..=r {
        for x in -r..=r {
            let d = ((x * x + y * y) as f32).sqrt();
            if d <= r as f32 {
                let c = hsv((y as f32).atan2(x as f32) / std::f32::consts::TAU, d / r as f32, 1.0);
                img.put_pixel((cx + x) as u32, (cy + y) as u32, Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }
    let size = (h as f32 * 0.028).clamp(11.0, 30.0);
    let label = format!("edge = {:.1} px", max_mag);
    draw_label(&mut img, (cx as f32 + r as f32 - text_width(&label, size)) as i32, cy + r + 6, size, &label, [255, 255, 255]);
    img
}

/// NumPy `.npy` v1.0 bytes of a float32 array of shape (H, W, 2).
pub fn npy_bytes(dx: &[f32], dy: &[f32], w: usize, h: usize) -> Vec<u8> {
    let mut header = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({h}, {w}, 2), }}");
    // total (10-byte preamble + header + '\n') must be a multiple of 64
    let total = 10 + header.len() + 1;
    header.push_str(&" ".repeat((64 - total % 64) % 64));
    header.push('\n');
    let mut out = Vec::with_capacity(10 + header.len() + w * h * 8);
    out.extend_from_slice(b"\x93NUMPY\x01\x00");
    out.extend_from_slice(&(header.len() as u16).to_le_bytes());
    out.extend_from_slice(header.as_bytes());
    for i in 0..w * h {
        out.extend_from_slice(&dx[i].to_le_bytes());
        out.extend_from_slice(&dy[i].to_le_bytes());
    }
    out
}

/// Original | processed | displacement, each panel labelled.
pub fn comparison(original: &RgbaImage, r: &DewarpResult, max_mag: f32) -> RgbaImage {
    let (w, h) = (original.width(), original.height());
    let viz = flow_viz(&r.field, max_mag);
    let mut out = RgbaImage::new(w * 3 + 8, h);
    for p in out.pixels_mut() {
        *p = Rgba([20, 20, 20, 255]);
    }
    image::imageops::replace(&mut out, original, 0, 0);
    image::imageops::replace(&mut out, &r.corrected, (w + 4) as i64, 0);
    image::imageops::replace(&mut out, &viz, (2 * w + 8) as i64, 0);
    let size = (h as f32 * 0.035).clamp(12.0, 44.0);
    draw_label(&mut out, 8, 8, size, "Original", [255, 255, 255]);
    draw_label(&mut out, (w + 4 + 8) as i32, 8, size, super::PROCESSED_LABEL_ASCII, [255, 214, 64]);
    draw_label(&mut out, (2 * w + 8 + 8) as i32, 8, size, "Displacement (processed - original)", [255, 255, 255]);
    out
}

pub fn png_meta(source_file: &str, frame: usize, params: &Params, kind: &str, extra: &[(String, String)]) -> Vec<(String, String)> {
    let mut m: Vec<(String, String)> = vec![
        ("Software".into(), format!("FrameStep {}", env!("CARGO_PKG_VERSION"))),
        ("FrameStep.Processed".into(), "YES - experimental geometric dewarp (pixels resampled from the same frame; not the original image)".into()),
        ("FrameStep.Label".into(), super::PROCESSED_LABEL_ASCII.into()),
        ("FrameStep.Kind".into(), kind.into()),
        ("FrameStep.DewarpAlgorithm".into(), super::ALGORITHM_VERSION.into()),
        ("FrameStep.Source".into(), source_file.into()),
        ("FrameStep.Frame".into(), frame.to_string()),
        ("FrameStep.DewarpParams".into(), params.key()),
        ("FrameStep.Resampling".into(), format!("{} (every output pixel is read from the same frame's original pixels)", params.interp.label())),
    ];
    m.extend_from_slice(extra);
    m
}

#[derive(Serialize)]
pub struct Sidecar<'a> {
    pub label: &'a str,
    pub processed: bool,
    pub algorithm_version: &'a str,
    pub app_version: &'a str,
    pub timestamp_utc: String,
    pub source_file: &'a str,
    pub frame: usize,
    pub frame_width: u32,
    pub frame_height: u32,
    pub window_frames: (usize, usize),
    pub params: &'a Params,
    pub mean_displacement_px: f32,
    pub max_displacement_px: f32,
    pub processing_ms: f64,
    pub files: Vec<String>,
    pub field_format: &'a str,
}

pub const FIELD_FORMAT_DOC: &str = "NumPy .npy v1.0, little-endian float32, shape (H, W, 2), C order; [y,x,0]=dx, [y,x,1]=dy in full-resolution pixels; processed(x,y) = original(x+dx, y+dy)";

/// Files written by [`export_frame`].
pub struct ExportedFiles {
    pub processed_png: std::path::PathBuf,
    pub flow_png: std::path::PathBuf,
    pub field_npy: std::path::PathBuf,
    pub compare_png: Option<std::path::PathBuf>,
    pub sidecar_json: std::path::PathBuf,
}

pub struct ExportOpts<'a> {
    pub dir: &'a std::path::Path,
    pub source: &'a std::path::Path,
    pub source_name: &'a str,
    /// base name without extension, e.g. `clip_f000123_dewarp-experimental`
    pub base: String,
    pub burn_stamp: bool,
    pub stamp_lines: Vec<String>,
    pub compare: bool,
    pub window: (usize, usize),
}

/// Write every artefact of one processed frame into `dir` (never overwriting anything).
pub fn export_frame(original: &RgbaImage, r: &DewarpResult, params: &Params, o: &ExportOpts) -> Result<ExportedFiles, String> {
    use super::pathguard::reserve_output;
    use std::io::Write;
    // one common, unused base name for the whole set of files
    let exts = ["png", "flow.png", "field.npy", "compare.png", "json"];
    let base = (1..10_000)
        .map(|n| if n == 1 { o.base.clone() } else { format!("{}-{n}", o.base) })
        .find(|b| exts.iter().all(|e| std::fs::symlink_metadata(o.dir.join(format!("{b}.{e}"))).is_err()))
        .unwrap_or_else(|| o.base.clone());
    let write = |ext: &str, bytes: &[u8]| -> Result<std::path::PathBuf, String> {
        let (path, mut f) = reserve_output(o.source, &o.dir.join(format!("{base}.{ext}"))).map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    };
    let mut processed = r.corrected.clone();
    if o.burn_stamp {
        burn_stamp(&mut processed, &o.stamp_lines);
    }
    let meta = png_meta(o.source_name, r.frame_index, params, "processed frame", &[("FrameStep.StampBurned".into(), o.burn_stamp.to_string())]);
    let processed_png = write("png", &crate::export::encode_png_with_meta(&processed, &meta)?)?;
    let max_mag = r.max_disp.max(1.0);
    let mut viz = flow_viz(&r.field, max_mag);
    if o.burn_stamp {
        burn_stamp(&mut viz, &["Displacement field (px)".to_string()]);
    }
    let vmeta = png_meta(o.source_name, r.frame_index, params, "displacement visualisation (colour wheel: hue = direction, saturation = magnitude)", &[("FrameStep.FlowScalePx".into(), format!("{max_mag:.3}"))]);
    let flow_png = write("flow.png", &crate::export::encode_png_with_meta(&viz, &vmeta)?)?;
    let (fx, fy) = r.field.to_full();
    let npy = write("field.npy", &npy_bytes(&fx, &fy, r.width as usize, r.height as usize))?;
    let compare_png = if o.compare {
        let cmeta = png_meta(o.source_name, r.frame_index, params, "comparison original | processed | displacement", &[]);
        Some(write("compare.png", &crate::export::encode_png_with_meta(&comparison(original, r, max_mag), &cmeta)?)?)
    } else {
        None
    };
    let mut files = vec![processed_png.display().to_string(), flow_png.display().to_string(), npy.display().to_string()];
    if let Some(c) = &compare_png {
        files.push(c.display().to_string());
    }
    let car = Sidecar {
        label: super::PROCESSED_LABEL_ASCII,
        processed: true,
        algorithm_version: super::ALGORITHM_VERSION,
        app_version: env!("CARGO_PKG_VERSION"),
        timestamp_utc: super::project::iso_utc(crate::project::unix_now()),
        source_file: o.source_name,
        frame: r.frame_index,
        frame_width: r.width,
        frame_height: r.height,
        window_frames: o.window,
        params,
        mean_displacement_px: r.mean_disp,
        max_displacement_px: r.max_disp,
        processing_ms: r.millis,
        files,
        field_format: FIELD_FORMAT_DOC,
    };
    let sidecar_json = write("json", &serde_json::to_vec_pretty(&car).map_err(|e| e.to_string())?)?;
    Ok(ExportedFiles { processed_png, flow_png, field_npy: npy, compare_png, sidecar_json })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npy_header_is_valid_and_aligned() {
        let (w, h) = (5usize, 3usize);
        let dx: Vec<f32> = (0..w * h).map(|i| i as f32).collect();
        let dy: Vec<f32> = (0..w * h).map(|i| -(i as f32)).collect();
        let b = npy_bytes(&dx, &dy, w, h);
        assert_eq!(&b[..6], b"\x93NUMPY");
        assert_eq!((b[6], b[7]), (1, 0));
        let hl = u16::from_le_bytes([b[8], b[9]]) as usize;
        assert_eq!((10 + hl) % 64, 0, "data starts on a 64 byte boundary");
        let hdr = std::str::from_utf8(&b[10..10 + hl]).unwrap();
        assert!(hdr.contains("'descr': '<f4'") && hdr.contains("'fortran_order': False") && hdr.contains("'shape': (3, 5, 2)"));
        assert!(hdr.ends_with('\n'));
        assert_eq!(b.len(), 10 + hl + w * h * 8);
        let d = &b[10 + hl..];
        let f = |i: usize| f32::from_le_bytes([d[i * 4], d[i * 4 + 1], d[i * 4 + 2], d[i * 4 + 3]]);
        // pixel (x=2, y=1) -> index 7: [dx, dy]
        assert_eq!((f(7 * 2), f(7 * 2 + 1)), (7.0, -7.0));
    }
}
