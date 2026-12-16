//! Software rasteriser: flattens annotations onto a screenshot at native resolution. The same
//! function feeds the on-screen editor (WYSIWYG) and the PNG/JPG export.

use crate::annotations::{Annotation, Kind, Rgba};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::RgbaImage;
use tiny_skia::{Pixmap, PremultipliedColorU8};

fn font() -> &'static FontRef<'static> {
    static F: std::sync::OnceLock<FontRef<'static>> = std::sync::OnceLock::new();
    F.get_or_init(|| FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).expect("builtin font"))
}

/// Pixel size of a (possibly multi-line) text at `size` px.
pub fn text_size(text: &str, size: f32) -> (f32, f32) {
    let sf = font().as_scaled(PxScale::from(size));
    let line_h = sf.height() + sf.line_gap();
    let mut w = 0.0f32;
    let mut lines = 0;
    for line in text.split('\n') {
        lines += 1;
        let mut lw = 0.0;
        let mut prev = None;
        for c in line.chars() {
            let g = sf.scaled_glyph(c).id;
            if let Some(p) = prev {
                lw += sf.kern(p, g);
            }
            lw += sf.h_advance(g);
            prev = Some(g);
        }
        w = w.max(lw);
    }
    (w, line_h * lines.max(1) as f32)
}

pub const TEXT_PAD: f32 = 0.25; // padding around text with a background, in units of size

/// Bounding box (x, y, w, h) of a text annotation including its background padding.
pub fn text_bounds(pos: [f32; 2], text: &str, size: f32, has_bg: bool) -> [f32; 4] {
    let (w, h) = text_size(text, size);
    let pad = if has_bg { size * TEXT_PAD } else { 0.0 };
    [pos[0], pos[1], w + 2.0 * pad, h + 2.0 * pad]
}

fn blend(pm: &mut Pixmap, x: i32, y: i32, c: Rgba, coverage: f32) {
    if x < 0 || y < 0 || x >= pm.width() as i32 || y >= pm.height() as i32 {
        return;
    }
    let a = (c[3] as f32 / 255.0) * coverage.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let idx = (y as u32 * pm.width() + x as u32) as usize;
    let px = pm.pixels()[idx];
    let inv = 1.0 - a;
    let r = c[0] as f32 * a + px.red() as f32 * inv;
    let g = c[1] as f32 * a + px.green() as f32 * inv;
    let b = c[2] as f32 * a + px.blue() as f32 * inv;
    let al = 255.0 * a + px.alpha() as f32 * inv;
    // premultiplied storage: colour channels must not exceed alpha
    let al8 = al.round().clamp(0.0, 255.0) as u8;
    let cl = |v: f32| (v.round().clamp(0.0, 255.0) as u8).min(al8);
    if let Some(p) = PremultipliedColorU8::from_rgba(cl(r), cl(g), cl(b), al8) {
        pm.pixels_mut()[idx] = p;
    }
}

fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
    let (x0, y0) = (x.floor().max(0.0) as i32, y.floor().max(0.0) as i32);
    let (x1, y1) = (((x + w).ceil() as i32).min(pm.width() as i32), ((y + h).ceil() as i32).min(pm.height() as i32));
    for yy in y0..y1 {
        for xx in x0..x1 {
            blend(pm, xx, yy, c, 1.0);
        }
    }
}

fn draw_text(pm: &mut Pixmap, pos: [f32; 2], text: &str, size: f32, color: Rgba, bg: Option<Rgba>) {
    let f = font();
    let scale = PxScale::from(size);
    let sf = f.as_scaled(scale);
    let [bx, by, bw, bh] = text_bounds(pos, text, size, bg.is_some());
    if let Some(bg) = bg {
        fill_rect(pm, bx, by, bw, bh, bg);
    }
    let pad = if bg.is_some() { size * TEXT_PAD } else { 0.0 };
    let line_h = sf.height() + sf.line_gap();
    for (li, line) in text.split('\n').enumerate() {
        let mut x = pos[0] + pad;
        let baseline = pos[1] + pad + li as f32 * line_h + sf.ascent();
        let mut prev = None;
        for ch in line.chars() {
            let gid = sf.scaled_glyph(ch).id;
            if let Some(p) = prev {
                x += sf.kern(p, gid);
            }
            let glyph = gid.with_scale_and_position(scale, ab_glyph::point(x, baseline));
            x += sf.h_advance(gid);
            prev = Some(gid);
            if let Some(og) = f.outline_glyph(glyph) {
                let bb = og.px_bounds();
                og.draw(|gx, gy, cov| blend(pm, bb.min.x as i32 + gx as i32, bb.min.y as i32 + gy as i32, color, cov));
            }
        }
    }
}

/// Flatten all *visible* annotations onto a copy of `base`.
pub fn render(base: &RgbaImage, anns: &[Annotation]) -> RgbaImage {
    let (w, h) = base.dimensions();
    let mut pm = Pixmap::new(w, h).expect("pixmap");
    // image straight alpha -> premultiplied (screenshots are opaque, so this is a plain copy)
    for (i, p) in base.pixels().enumerate() {
        let a = p.0[3] as u32;
        let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
        pm.pixels_mut()[i] = PremultipliedColorU8::from_rgba(m(p.0[0]), m(p.0[1]), m(p.0[2]), a as u8).unwrap();
    }
    for a in anns.iter().filter(|a| a.visible) {
        match &a.kind {
            Kind::Text { pos, text, size, bg } => draw_text(&mut pm, *pos, text, *size, a.color, *bg),
        }
    }
    let mut out = RgbaImage::new(w, h);
    for (i, p) in pm.pixels().iter().enumerate() {
        let d = p.demultiply();
        out.pixels_mut().nth(i).unwrap().0 = [d.red(), d.green(), d.blue(), d.alpha()];
    }
    out
}

/// Encode as PNG or JPEG (quality 1-100) bytes. JPEG drops alpha.
pub fn encode(img: &RgbaImage, jpeg: bool, quality: u8) -> Result<Vec<u8>, String> {
    let mut buf = std::io::Cursor::new(Vec::new());
    if jpeg {
        let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100));
        rgb.write_with_encoder(enc).map_err(|e| e.to_string())?;
    } else {
        img.write_to(&mut buf, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    }
    Ok(buf.into_inner())
}
