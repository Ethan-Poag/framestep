//! Generates the app icon (assets/icons/framestep.svg, PNGs and the Windows .ico) from one shape
//! list, so SVG and bitmaps always match.
//!
//! LEGACY: the app icon is now the pygmy killer whale artwork stored in assets/icons/. This example
//! refuses to run unless `--restore-old-whale-tail` is passed, so it cannot overwrite the current icon by accident.

use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode, Transform};

type P = (f32, f32);

// All coordinates in a 256x256 box.
const BG_RADIUS: f32 = 52.0;
const TOP: &str = "#0e4a80";
const BOTTOM: &str = "#06223f";
const WHITE: &str = "#f4f9ff";
const WATER: &str = "#59b4e8";

fn tail_left() -> Vec<P> {
    vec![(128.0, 158.0), (104.0, 154.0), (80.0, 138.0), (62.0, 112.0), (54.0, 66.0), (76.0, 84.0), (98.0, 100.0), (116.0, 112.0), (128.0, 126.0)]
}
fn mirror(v: &[P]) -> Vec<P> {
    v.iter().rev().map(|&(x, y)| (256.0 - x, y)).collect()
}
fn stalk() -> Vec<P> {
    vec![(118.0, 212.0), (138.0, 212.0), (133.0, 150.0), (123.0, 150.0)]
}
/// Viewfinder corner brackets (film-frame motif): 4 L-shapes.
fn brackets() -> Vec<Vec<P>> {
    let (a, b, t, l) = (34.0, 222.0, 10.0, 40.0);
    vec![
        vec![(a, a), (a + l, a), (a + l, a + t), (a + t, a + t), (a + t, a + l), (a, a + l)],
        vec![(b, a), (b, a + l), (b - t, a + l), (b - t, a + t), (b - l, a + t), (b - l, a)],
        vec![(a, b), (a, b - l), (a + t, b - l), (a + t, b - t), (a + l, b - t), (a + l, b)],
        vec![(b, b), (b - l, b), (b - l, b - t), (b - t, b - t), (b - t, b - l), (b, b - l)],
    ]
}
fn water() -> Vec<P> {
    vec![(70.0, 212.0), (186.0, 212.0), (186.0, 219.0), (70.0, 219.0)]
}

fn svg() -> String {
    let poly = |v: &[P], fill: &str| {
        let pts: Vec<String> = v.iter().map(|(x, y)| format!("{x},{y}")).collect();
        format!("  <polygon points=\"{}\" fill=\"{fill}\"/>\n", pts.join(" "))
    };
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"256\" height=\"256\" viewBox=\"0 0 256 256\">\n");
    s += &format!("  <defs><linearGradient id=\"bg\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0\" stop-color=\"{TOP}\"/><stop offset=\"1\" stop-color=\"{BOTTOM}\"/></linearGradient></defs>\n");
    s += &format!("  <rect width=\"256\" height=\"256\" rx=\"{BG_RADIUS}\" fill=\"url(#bg)\"/>\n");
    for b in brackets() {
        s += &poly(&b, WHITE);
    }
    s += &poly(&water(), WATER);
    s += &poly(&stalk(), WHITE);
    s += &poly(&tail_left(), WHITE);
    s += &poly(&mirror(&tail_left()), WHITE);
    s + "</svg>\n"
}

fn hex(h: &str) -> Color {
    let v = |i| u8::from_str_radix(&h[i..i + 2], 16).unwrap();
    Color::from_rgba8(v(1), v(3), v(5), 255)
}

fn render(size: u32) -> Pixmap {
    let mut pm = Pixmap::new(size, size).unwrap();
    let k = size as f32 / 256.0;
    let tf = Transform::from_scale(k, k);
    let mut bg = Paint::default();
    bg.shader = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(0.0, 256.0),
        vec![GradientStop::new(0.0, hex(TOP)), GradientStop::new(1.0, hex(BOTTOM))],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    let mut pb = PathBuilder::new();
    let r = BG_RADIUS;
    pb.move_to(r, 0.0);
    pb.line_to(256.0 - r, 0.0);
    pb.quad_to(256.0, 0.0, 256.0, r);
    pb.line_to(256.0, 256.0 - r);
    pb.quad_to(256.0, 256.0, 256.0 - r, 256.0);
    pb.line_to(r, 256.0);
    pb.quad_to(0.0, 256.0, 0.0, 256.0 - r);
    pb.line_to(0.0, r);
    pb.quad_to(0.0, 0.0, r, 0.0);
    pb.close();
    pm.fill_path(&pb.finish().unwrap(), &bg, FillRule::Winding, tf, None);
    let mut fill = |v: &[P], col: &str| {
        let mut pb = PathBuilder::new();
        pb.move_to(v[0].0, v[0].1);
        for p in &v[1..] {
            pb.line_to(p.0, p.1);
        }
        pb.close();
        let mut paint = Paint::default();
        paint.set_color(hex(col));
        paint.anti_alias = true;
        pm.fill_path(&pb.finish().unwrap(), &paint, FillRule::Winding, tf, None);
    };
    for b in brackets() {
        fill(&b, WHITE);
    }
    fill(&water(), WATER);
    fill(&stalk(), WHITE);
    fill(&tail_left(), WHITE);
    fill(&mirror(&tail_left()), WHITE);
    pm
}

fn png(size: u32) -> Vec<u8> {
    let pm = render(size);
    let mut img = image::RgbaImage::new(size, size);
    for (i, p) in pm.pixels().iter().enumerate() {
        let d = p.demultiply();
        img.pixels_mut().nth(i).unwrap().0 = [d.red(), d.green(), d.blue(), d.alpha()];
    }
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn ico(sizes: &[u32]) -> Vec<u8> {
    let imgs: Vec<(u32, Vec<u8>)> = sizes.iter().map(|&s| (s, png(s))).collect();
    let mut out = vec![0, 0, 1, 0];
    out.extend((imgs.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * imgs.len();
    for (s, data) in &imgs {
        out.push(if *s >= 256 { 0 } else { *s as u8 });
        out.push(if *s >= 256 { 0 } else { *s as u8 });
        out.extend([0, 0, 1, 0, 32, 0]);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, d) in imgs {
        out.extend(d);
    }
    out
}

fn main() {
    // Since the pygmy killer whale artwork became the app icon, assets/icons/ holds that image
    // (PNG-compressed .ico with 16..256 px). This generator still draws the OLD whale-tail icon and
    // would overwrite it, so it only runs when explicitly asked.
    if !std::env::args().any(|a| a == "--restore-old-whale-tail") {
        eprintln!(
            "make_icon: refused. assets/icons/ holds the current app icon artwork; this generator draws the old whale-tail icon.\n\
             Pass --restore-old-whale-tail to overwrite assets/icons/ with the old whale-tail icon."
        );
        std::process::exit(2);
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("framestep.svg"), svg()).unwrap();
    for s in [48, 128, 256] {
        std::fs::write(dir.join(format!("framestep-{s}.png")), png(s)).unwrap();
    }
    std::fs::write(dir.join("framestep.ico"), ico(&[16, 32, 48, 64, 128, 256])).unwrap();
    println!("wrote icons to {}", dir.display());
}
