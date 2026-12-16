//! Software rasteriser: flattens annotations onto a screenshot at native resolution. The same
//! function feeds the on-screen editor (WYSIWYG) and the PNG/JPG export.

use crate::annotations::{arrow_head, Annotation, Kind, Rgba};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::RgbaImage;
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Stroke, Transform};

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

fn stroke_path(pm: &mut Pixmap, path: &tiny_skia::Path, color: Rgba, width: f32) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    let stroke = Stroke { width: width.max(0.5), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    pm.stroke_path(path, &paint, &stroke, Transform::identity(), None);
}

fn fill_path(pm: &mut Pixmap, path: &tiny_skia::Path, color: Rgba) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    pm.fill_path(path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
}

fn draw_shape(pm: &mut Pixmap, a: &Annotation, short: f32) {
    // stroke width: fraction of the shorter side -> pixels (never thinner than 1 px)
    let width = (a.width * short).max(1.0);
    let line = |pm: &mut Pixmap, p: [f32; 2], q: [f32; 2]| {
        let mut pb = PathBuilder::new();
        pb.move_to(p[0], p[1]);
        pb.line_to(q[0], q[1]);
        if let Some(path) = pb.finish() {
            stroke_path(pm, &path, a.color, width);
        }
    };
    match &a.kind {
        Kind::Rect { a: p, b: q } => {
            let (x0, y0, x1, y1) = (p[0].min(q[0]), p[1].min(q[1]), p[0].max(q[0]), p[1].max(q[1]));
            if let Some(r) = tiny_skia::Rect::from_ltrb(x0, y0, x1.max(x0 + 0.01), y1.max(y0 + 0.01)) {
                stroke_path(pm, &PathBuilder::from_rect(r), a.color, width);
            }
        }
        Kind::Ellipse { a: p, b: q } => {
            let (x0, y0, x1, y1) = (p[0].min(q[0]), p[1].min(q[1]), p[0].max(q[0]), p[1].max(q[1]));
            if let Some(r) = tiny_skia::Rect::from_ltrb(x0, y0, x1.max(x0 + 0.01), y1.max(y0 + 0.01)) {
                if let Some(path) = PathBuilder::from_oval(r) {
                    stroke_path(pm, &path, a.color, width);
                }
            }
        }
        Kind::Line { from, to } => line(pm, *from, *to),
        Kind::Arrow { from, to } => {
            line(pm, *from, *to);
            let [w1, w2] = arrow_head(*from, *to, width);
            let mut pb = PathBuilder::new();
            pb.move_to(to[0], to[1]);
            pb.line_to(w1[0], w1[1]);
            pb.line_to(w2[0], w2[1]);
            pb.close();
            if let Some(path) = pb.finish() {
                fill_path(pm, &path, a.color);
                stroke_path(pm, &path, a.color, width * 0.5);
            }
        }
        Kind::Freehand { points } => match points.len() {
            0 => {}
            1 => {
                let mut pb = PathBuilder::new();
                pb.push_circle(points[0][0], points[0][1], (width * 0.5).max(0.5));
                if let Some(path) = pb.finish() {
                    fill_path(pm, &path, a.color);
                }
            }
            _ => {
                let mut pb = PathBuilder::new();
                pb.move_to(points[0][0], points[0][1]);
                for p in &points[1..] {
                    pb.line_to(p[0], p[1]);
                }
                if let Some(path) = pb.finish() {
                    stroke_path(pm, &path, a.color, width);
                }
            }
        },
        Kind::Text { .. } => {}
    }
}

/// Flatten all *visible* annotations onto a copy of `base`.
pub fn render(base: &RgbaImage, anns: &[Annotation]) -> RgbaImage {
    // Nothing to draw: return the pixels untouched (no colour-space or premultiply round trip).
    if !anns.iter().any(|a| a.visible) {
        return base.clone();
    }
    let (w, h) = base.dimensions();
    let mut pm = Pixmap::new(w, h).expect("pixmap");
    // image straight alpha -> premultiplied (screenshots are opaque, so this is a plain copy)
    for (i, p) in base.pixels().enumerate() {
        let a = p.0[3] as u32;
        let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
        pm.pixels_mut()[i] = PremultipliedColorU8::from_rgba(m(p.0[0]), m(p.0[1]), m(p.0[2]), a as u8).unwrap();
    }
    let short = w.min(h).max(1) as f32;
    for a in anns.iter().filter(|a| a.visible) {
        match &a.kind {
            // font size: fraction of the shorter side -> pixels
            Kind::Text { pos, text, size, bg } => draw_text(&mut pm, *pos, text, (*size * short).max(4.0), a.color, *bg),
            _ => draw_shape(&mut pm, a, short),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::Annotation;

    /// Build an annotation from PIXEL sizes on `base` (converted to the crop-relative format).
    fn ann_px(id: u32, kind: Kind, color: Rgba, width_px: f32, base: &RgbaImage) -> Annotation {
        let short = base.width().min(base.height()) as f32;
        let kind = match kind {
            Kind::Text { pos, text, size, bg } => Kind::Text { pos, text, size: size / short, bg },
            k => k,
        };
        Annotation::new(id, kind, color, width_px / short)
    }

    fn blank(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]))
    }
    fn px(img: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
        img.get_pixel(x, y).0
    }
    const RED: Rgba = [255, 0, 0, 255];

    /// Deterministic noisy opaque image (every channel value occurs, incl. 0 and 255).
    fn noise(w: u32, h: u32) -> RgbaImage {
        let mut x: u32 = 0x1234_5678;
        RgbaImage::from_fn(w, h, |_, _| {
            let mut n = || {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 8) as u8
            };
            image::Rgba([n(), n(), n(), 255])
        })
    }

    #[test]
    fn pixels_outside_annotations_are_bit_exact_even_for_noise() {
        let base = noise(97, 61);
        // no visible annotation: identical
        let hidden = Annotation { visible: false, ..ann_px(1, Kind::Line { from: [0.0, 0.0], to: [50.0, 50.0] }, RED, 5.0, &base) };
        assert_eq!(render(&base, &[hidden]), base);
        // a small annotation in one corner: every pixel far from it must equal the input exactly
        let a = ann_px(2, Kind::Rect { a: [2.0, 2.0], b: [20.0, 15.0] }, RED, 3.0, &base);
        let out = render(&base, &[a]);
        assert_eq!(out.dimensions(), base.dimensions());
        for y in 0..61 {
            for x in 0..97 {
                if x > 30 || y > 25 {
                    assert_eq!(out.get_pixel(x, y), base.get_pixel(x, y), "pixel ({x},{y}) changed");
                }
            }
        }
    }

    #[test]
    fn untouched_pixels_stay_identical() {
        let base = blank(50, 40);
        let out = render(&base, &[]);
        assert_eq!(out, base);
    }

    #[test]
    fn rectangle_outline_is_drawn_and_inside_is_not() {
        let base = blank(100, 80);
        let a = ann_px(1, Kind::Rect { a: [20.0, 10.0], b: [80.0, 60.0] }, RED, 4.0, &base);
        let out = render(&base, &[a]);
        assert_eq!(px(&out, 20, 30), RED); // left edge (centre of stroke)
        assert_eq!(px(&out, 50, 10), RED); // top edge
        assert_eq!(px(&out, 80, 40), RED); // right edge
        assert_eq!(px(&out, 50, 60), RED); // bottom edge
        assert_eq!(px(&out, 50, 35), [10, 20, 30, 255]); // hollow
        assert_eq!(px(&out, 5, 5), [10, 20, 30, 255]); // outside
    }

    #[test]
    fn ellipse_touches_axis_extremes_not_corners() {
        let base = blank(100, 100);
        let a = ann_px(1, Kind::Ellipse { a: [10.0, 20.0], b: [90.0, 80.0] }, RED, 4.0, &base);
        let out = render(&base, &[a]);
        assert_eq!(px(&out, 10, 50), RED);
        assert_eq!(px(&out, 90, 50), RED);
        assert_eq!(px(&out, 50, 20), RED);
        assert_eq!(px(&out, 50, 80), RED);
        assert_eq!(px(&out, 12, 22), [10, 20, 30, 255]); // bounding-box corner is empty
        assert_eq!(px(&out, 50, 50), [10, 20, 30, 255]);
    }

    #[test]
    fn line_and_arrow_head() {
        let base = blank(120, 60);
        let l = ann_px(1, Kind::Line { from: [10.0, 30.0], to: [60.0, 30.0] }, [0, 255, 0, 255], 4.0, &base);
        let out = render(&base, &[l]);
        assert_eq!(px(&out, 35, 30), [0, 255, 0, 255]);
        assert_eq!(px(&out, 35, 40), [10, 20, 30, 255]);
        let ar = ann_px(2, Kind::Arrow { from: [10.0, 30.0], to: [100.0, 30.0] }, RED, 4.0, &base);
        let out = render(&base, &[ar]);
        assert_eq!(px(&out, 50, 30), RED); // shaft
        assert_eq!(px(&out, 95, 30), RED); // inside the head
        // head is wider than the shaft: a pixel 3 px off the axis near the tip is covered, but not further back
        assert_eq!(px(&out, 92, 27), RED);
        assert_eq!(px(&out, 50, 25), [10, 20, 30, 255]);
    }

    #[test]
    fn freehand_follows_points() {
        let base = blank(60, 60);
        let f = ann_px(1, Kind::Freehand { points: vec![[5.0, 5.0], [30.0, 30.0], [55.0, 5.0]] }, RED, 3.0, &base);
        let out = render(&base, &[f]);
        assert_eq!(px(&out, 30, 30), RED);
        assert_eq!(px(&out, 17, 17), RED);
        assert_eq!(px(&out, 43, 17), RED);
        assert_eq!(px(&out, 30, 5), [10, 20, 30, 255]);
    }

    #[test]
    fn translucent_colour_blends() {
        let base = blank(40, 40);
        let a = ann_px(1, Kind::Line { from: [0.0, 20.0], to: [40.0, 20.0] }, [255, 255, 255, 128], 6.0, &base);
        let out = render(&base, &[a]);
        let p = px(&out, 20, 20);
        assert!(p[0] > 120 && p[0] < 140 && p[3] == 255, "{p:?}");
    }

    #[test]
    fn text_and_stamp_appear_where_expected() {
        let base = blank(300, 80);
        let stamp = Annotation::new_stamp(1, "clip  5m32s  frame25".into(), [6.0, 6.0], 20.0 / 80.0, [255, 255, 255, 255], Some([0, 0, 0, 255]));
        let out = render(&base, &[stamp.clone()]);
        // background box is opaque black at its interior; image elsewhere untouched
        assert_eq!(px(&out, 8, 8), [0, 0, 0, 255]);
        assert_eq!(px(&out, 290, 70), [10, 20, 30, 255]);
        // some white-ish glyph pixels exist inside the stamp box
        let [x0, y0, x1, y1] = stamp.bounds(80.0);
        let mut white = 0;
        for y in y0 as u32..y1 as u32 {
            for x in x0 as u32..(x1 as u32).min(299) {
                if px(&out, x, y)[0] > 200 {
                    white += 1;
                }
            }
        }
        assert!(white > 60, "expected glyph pixels, got {white}");
        // hidden stamp is not rendered
        let mut hidden = stamp;
        hidden.visible = false;
        assert_eq!(render(&base, &[hidden]), base);
    }

    #[test]
    fn text_without_background_only_touches_glyph_pixels() {
        let base = blank(200, 60);
        let t = ann_px(1, Kind::Text { pos: [10.0, 10.0], text: "ABC".into(), size: 30.0, bg: None }, [255, 255, 0, 255], 1.0, &base);
        let out = render(&base, &[t]);
        let changed = out.pixels().zip(base.pixels()).filter(|(a, b)| a != b).count();
        assert!(changed > 80 && changed < 1800, "changed {changed}");
        assert_eq!(px(&out, 190, 50), [10, 20, 30, 255]);
    }

    #[test]
    fn later_annotations_draw_on_top() {
        let base = blank(40, 40);
        let a = ann_px(1, Kind::Line { from: [0.0, 20.0], to: [40.0, 20.0] }, RED, 8.0, &base);
        let b = ann_px(2, Kind::Line { from: [0.0, 20.0], to: [40.0, 20.0] }, [0, 0, 255, 255], 8.0, &base);
        assert_eq!(px(&render(&base, &[a.clone(), b.clone()]), 20, 20), [0, 0, 255, 255]);
        assert_eq!(px(&render(&base, &[b, a]), 20, 20), RED);
    }

    #[test]
    fn encode_png_and_jpeg() {
        let img = blank(32, 32);
        let png = encode(&img, false, 90).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let jpg = encode(&img, true, 90).unwrap();
        assert_eq!(&jpg[0..2], &[0xFF, 0xD8]);
        let back = image::load_from_memory(&jpg).unwrap().to_rgba8();
        let p = back.get_pixel(5, 5).0;
        assert!((p[0] as i32 - 10).abs() < 4 && (p[2] as i32 - 30).abs() < 4);
    }
}
