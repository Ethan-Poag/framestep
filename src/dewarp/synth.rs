//! Deterministic synthetic ripple scenes (used by the tests and the evaluation tool).

use image::{Rgba, RgbaImage};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }
}

fn value_noise(w: usize, h: usize, cell: usize, seed: u64) -> Vec<f32> {
    let (gw, gh) = (w / cell + 3, h / cell + 3);
    let mut r = Rng(seed);
    let grid: Vec<f32> = (0..gw * gh).map(|_| r.next()).collect();
    let mut o = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / cell as f32, y as f32 / cell as f32);
            let (x0, y0) = (fx as usize, fy as usize);
            let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
            let (tx, ty) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
            let g = |xx: usize, yy: usize| grid[yy * gw + xx];
            let a = g(x0, y0) * (1.0 - tx) + g(x0 + 1, y0) * tx;
            let b = g(x0, y0 + 1) * (1.0 - tx) + g(x0 + 1, y0 + 1) * tx;
            o[y * w + x] = a * (1.0 - ty) + b * ty;
        }
    }
    o
}

/// Textured "sea floor" with an animal-like shape (body, tail fluke, spots, hard edges).
pub fn scene(w: u32, h: u32) -> RgbaImage {
    let (wu, hu) = (w as usize, h as usize);
    let n1 = value_noise(wu, hu, 24, 1);
    let n2 = value_noise(wu, hu, 9, 2);
    let n3 = value_noise(wu, hu, 4, 3);
    let mut img = RgbaImage::new(w, h);
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.52);
    for y in 0..hu {
        for x in 0..wu {
            let i = y * wu + x;
            let t = 0.5 * n1[i] + 0.3 * n2[i] + 0.2 * n3[i];
            let mut c = [60.0 + 90.0 * t, 85.0 + 80.0 * t, 70.0 + 70.0 * t];
            let (fx, fy) = (x as f32 - cx, y as f32 - cy);
            // body: ellipse
            let body = (fx / (w as f32 * 0.26)).powi(2) + (fy / (h as f32 * 0.11)).powi(2);
            // tail fluke: two lobes to the right
            let tx = fx - w as f32 * 0.27;
            let fluke = ((tx / (w as f32 * 0.07)).powi(2) + ((fy.abs() - h as f32 * 0.07) / (h as f32 * 0.045)).powi(2)) < 1.0 && tx > -4.0;
            if body < 1.0 || fluke {
                let shade = 1.0 - 0.45 * (fy / (h as f32 * 0.11)).clamp(-1.0, 1.0).abs();
                let spots = if n3[i] > 0.72 { 1.5 } else { 1.0 };
                c = [38.0 * shade * spots + 25.0 * n2[i], 42.0 * shade * spots + 28.0 * n2[i], 58.0 * shade * spots + 30.0 * n2[i]];
                // white belly stripe (strong edge)
                if (fy - h as f32 * 0.03).abs() < 3.0 && fx.abs() < w as f32 * 0.2 {
                    c = [225.0, 225.0, 230.0];
                }
            }
            // high-contrast pebbles on the background
            if body >= 1.0 && !fluke && n3[i] > 0.86 {
                c = [210.0, 200.0, 170.0];
            }
            img.put_pixel(x as u32, y as u32, Rgba([c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8, 255]));
        }
    }
    img
}

/// Smooth, time-varying ripple displacement field `w_t(p)` (pixels): travelling sine waves.
pub fn ripple(w: u32, h: u32, t: usize, amp: f32) -> (Vec<f32>, Vec<f32>) {
    let mut r = Rng(1000 + t as u64 * 7919);
    // (wavelength px, direction angle, phase, amplitude fraction); phases/amplitudes re-drawn each frame
    let waves: Vec<(f32, f32, f32, f32)> = (0..4)
        .map(|i| {
            let wl = [34.0, 52.0, 78.0, 120.0][i];
            let ang = r.next() * std::f32::consts::TAU;
            let ph = r.next() * std::f32::consts::TAU;
            let a = amp * (0.35 + 0.65 * r.next()) / (1 + i / 2) as f32;
            (wl, ang, ph, a)
        })
        .collect();
    let mut dx = vec![0.0; (w * h) as usize];
    let mut dy = vec![0.0; (w * h) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let (mut sx, mut sy) = (0.0, 0.0);
            for (wl, ang, ph, a) in &waves {
                let k = std::f32::consts::TAU / wl;
                let s = (k * (x as f32 * ang.cos() + y as f32 * ang.sin()) + ph).sin();
                // refraction displaces mostly along the wave normal, with a transverse part
                sx += a * s * ang.cos() - 0.4 * a * s * ang.sin();
                sy += a * s * ang.sin() + 0.4 * a * s * ang.cos();
            }
            dx[y as usize * w as usize + x] = sx;
            dy[y as usize * w as usize + x] = sy;
        }
    }
    (dx, dy)
}

fn sample_rgba(img: &RgbaImage, x: f32, y: f32) -> [f32; 3] {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mut o = [0.0; 3];
    for c in 0..3 {
        let v = |xx: usize, yy: usize| img.get_pixel(xx as u32, yy as u32)[c] as f32;
        let a = v(x0, y0) * (1.0 - fx) + v(x1, y0) * fx;
        let b = v(x0, y1) * (1.0 - fx) + v(x1, y1) * fx;
        o[c] = a * (1.0 - fy) + b * fy;
    }
    o
}

/// `F(x) = GT(x + w(x))` (what the camera sees through the rippled surface).
pub fn distort(gt: &RgbaImage, dx: &[f32], dy: &[f32]) -> RgbaImage {
    let (w, h) = (gt.width(), gt.height());
    let mut o = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let c = sample_rgba(gt, x as f32 + dx[i], y as f32 + dy[i]);
            o.put_pixel(x, y, Rgba([(c[0] + 0.5) as u8, (c[1] + 0.5) as u8, (c[2] + 0.5) as u8, 255]));
        }
    }
    o
}

/// The exact correction field `d` with `F(x + d(x)) = GT(x)`: `d(x) = -w(x + d(x))` (fixed point).
pub fn true_inverse(w: u32, h: u32, dx: &[f32], dy: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let field = crate::dewarp::flow::Field { w: w as usize, h: h as usize, dx: dx.to_vec(), dy: dy.to_vec() };
    let mut ix = vec![0.0f32; dx.len()];
    let mut iy = vec![0.0f32; dx.len()];
    for _ in 0..30 {
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = y * w as usize + x;
                let (a, b) = field.sample(x as f32 + ix[i], y as f32 + iy[i]);
                ix[i] = -a;
                iy[i] = -b;
            }
        }
    }
    (ix, iy)
}
