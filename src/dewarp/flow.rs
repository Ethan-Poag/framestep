//! Dense optical flow (pure Rust, no dependencies): coarse-to-fine Horn-Schunck with warping,
//! a robust (Charbonnier-style) data weight and a smoothness term. Used only to *estimate* the
//! warp field; it never produces output pixels.
//!
//! Convention everywhere in this module: a field `d` registers `frame` to `reference` when
//! `frame(x + d(x)) ~= reference(x)`; remapping an image with `out(x) = img(x + d(x))` therefore
//! pulls the frame back onto the reference geometry.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Single-channel float image (luma, 0..255).
#[derive(Clone, Debug)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub d: Vec<f32>,
}

impl Gray {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, d: vec![0.0; w * h] }
    }

    /// Luma of an RGBA crop `roi = [x, y, w, h]`, box-downscaled by the integer factor `k`.
    pub fn from_rgba_crop(rgba: &[u8], fw: usize, roi: [usize; 4], k: usize) -> Gray {
        let k = k.max(1);
        let (ow, oh) = ((roi[2] / k).max(1), (roi[3] / k).max(1));
        let mut g = Gray::new(ow, oh);
        let inv = 1.0 / (k * k) as f32;
        for oy in 0..oh {
            for ox in 0..ow {
                let mut s = 0.0f32;
                for yy in 0..k {
                    let row = ((roi[1] + oy * k + yy) * fw + roi[0] + ox * k) * 4;
                    for xx in 0..k {
                        let p = row + xx * 4;
                        s += 0.2126 * rgba[p] as f32 + 0.7152 * rgba[p + 1] as f32 + 0.0722 * rgba[p + 2] as f32;
                    }
                }
                g.d[oy * ow + ox] = s * inv;
            }
        }
        g
    }

    #[inline]
    pub fn at(&self, x: isize, y: isize) -> f32 {
        let xi = x.clamp(0, self.w as isize - 1) as usize;
        let yi = y.clamp(0, self.h as isize - 1) as usize;
        self.d[yi * self.w + xi]
    }

    #[inline]
    pub fn bilinear(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0.0, (self.w - 1) as f32);
        let y = y.clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let a = self.d[y0 * self.w + x0] * (1.0 - fx) + self.d[y0 * self.w + x1] * fx;
        let b = self.d[y1 * self.w + x0] * (1.0 - fx) + self.d[y1 * self.w + x1] * fx;
        a * (1.0 - fy) + b * fy
    }

    /// `out(x) = self(x + d(x))`
    pub fn warp(&self, dx: &[f32], dy: &[f32]) -> Gray {
        let mut o = Gray::new(self.w, self.h);
        for y in 0..self.h {
            for x in 0..self.w {
                let i = y * self.w + x;
                o.d[i] = self.bilinear(x as f32 + dx[i], y as f32 + dy[i]);
            }
        }
        o
    }

    pub fn shifted(&self, tx: f32, ty: f32) -> Gray {
        let mut o = Gray::new(self.w, self.h);
        for y in 0..self.h {
            for x in 0..self.w {
                o.d[y * self.w + x] = self.bilinear(x as f32 + tx, y as f32 + ty);
            }
        }
        o
    }

    /// [1 2 1]/4 separable blur.
    pub fn blur(&self) -> Gray {
        let mut t = Gray::new(self.w, self.h);
        for y in 0..self.h {
            for x in 0..self.w as isize {
                t.d[y * self.w + x as usize] = 0.25 * self.at(x - 1, y as isize) + 0.5 * self.at(x, y as isize) + 0.25 * self.at(x + 1, y as isize);
            }
        }
        let mut o = Gray::new(self.w, self.h);
        for y in 0..self.h as isize {
            for x in 0..self.w {
                o.d[y as usize * self.w + x] = 0.25 * t.at(x as isize, y - 1) + 0.5 * t.at(x as isize, y) + 0.25 * t.at(x as isize, y + 1);
            }
        }
        o
    }

    pub fn half(&self) -> Gray {
        let b = self.blur();
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let mut o = Gray::new(w, h);
        for y in 0..h {
            for x in 0..w {
                o.d[y * w + x] = 0.25 * (b.at(2 * x as isize, 2 * y as isize) + b.at(2 * x as isize + 1, 2 * y as isize) + b.at(2 * x as isize, 2 * y as isize + 1) + b.at(2 * x as isize + 1, 2 * y as isize + 1));
            }
        }
        o
    }

    pub fn mean_of(items: &[Gray]) -> Gray {
        let mut o = Gray::new(items[0].w, items[0].h);
        for g in items {
            for (a, b) in o.d.iter_mut().zip(&g.d) {
                *a += *b;
            }
        }
        let inv = 1.0 / items.len() as f32;
        o.d.iter_mut().for_each(|v| *v *= inv);
        o
    }

    pub fn median_of(items: &[Gray]) -> Gray {
        let mut o = Gray::new(items[0].w, items[0].h);
        let mut buf = vec![0.0f32; items.len()];
        for i in 0..o.d.len() {
            for (b, g) in buf.iter_mut().zip(items) {
                *b = g.d[i];
            }
            buf.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let n = buf.len();
            o.d[i] = if n % 2 == 1 { buf[n / 2] } else { 0.5 * (buf[n / 2 - 1] + buf[n / 2]) };
        }
        o
    }
}

/// A displacement field in the pixel units of the image it was estimated on.
#[derive(Clone, Debug)]
pub struct Field {
    pub w: usize,
    pub h: usize,
    pub dx: Vec<f32>,
    pub dy: Vec<f32>,
}

impl Field {
    pub fn zeros(w: usize, h: usize) -> Self {
        Self { w, h, dx: vec![0.0; w * h], dy: vec![0.0; w * h] }
    }

    #[inline]
    pub fn sample(&self, x: f32, y: f32) -> (f32, f32) {
        let x = x.clamp(0.0, (self.w - 1) as f32);
        let y = y.clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let w00 = (1.0 - fx) * (1.0 - fy);
        let w10 = fx * (1.0 - fy);
        let w01 = (1.0 - fx) * fy;
        let w11 = fx * fy;
        let (i00, i10, i01, i11) = (y0 * self.w + x0, y0 * self.w + x1, y1 * self.w + x0, y1 * self.w + x1);
        (
            self.dx[i00] * w00 + self.dx[i10] * w10 + self.dx[i01] * w01 + self.dx[i11] * w11,
            self.dy[i00] * w00 + self.dy[i10] * w10 + self.dy[i01] * w01 + self.dy[i11] * w11,
        )
    }

    /// Resize to `nw x nh` (bilinear) and multiply the vectors by `mul`.
    pub fn resized(&self, nw: usize, nh: usize, mul: f32) -> Field {
        let mut o = Field::zeros(nw, nh);
        let (sx, sy) = (self.w as f32 / nw as f32, self.h as f32 / nh as f32);
        for y in 0..nh {
            for x in 0..nw {
                let (a, b) = self.sample((x as f32 + 0.5) * sx - 0.5, (y as f32 + 0.5) * sy - 0.5);
                o.dx[y * nw + x] = a * mul;
                o.dy[y * nw + x] = b * mul;
            }
        }
        o
    }

    /// Gaussian smoothing of both components (sigma in field pixels).
    pub fn smooth(&mut self, sigma: f32) {
        if sigma < 0.05 {
            return;
        }
        let r = (sigma * 3.0).ceil() as isize;
        let kern: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
        let sum: f32 = kern.iter().sum();
        let kern: Vec<f32> = kern.iter().map(|k| k / sum).collect();
        for comp in [&mut self.dx, &mut self.dy] {
            let (w, h) = (self.w as isize, self.h as isize);
            let mut t = vec![0.0f32; comp.len()];
            for y in 0..h {
                for x in 0..w {
                    let mut s = 0.0;
                    for (j, k) in kern.iter().enumerate() {
                        let xx = (x + j as isize - r).clamp(0, w - 1);
                        s += k * comp[(y * w + xx) as usize];
                    }
                    t[(y * w + x) as usize] = s;
                }
            }
            for y in 0..h {
                for x in 0..w {
                    let mut s = 0.0;
                    for (j, k) in kern.iter().enumerate() {
                        let yy = (y + j as isize - r).clamp(0, h - 1);
                        s += k * t[(yy * w + x) as usize];
                    }
                    comp[(y * w + x) as usize] = s;
                }
            }
        }
    }

    pub fn mean(&self) -> (f32, f32) {
        let n = self.dx.len().max(1) as f32;
        (self.dx.iter().sum::<f32>() / n, self.dy.iter().sum::<f32>() / n)
    }

    /// Soft limit: vectors longer than `max` are compressed smoothly (`max * tanh(|d| / max)`),
    /// so the field stays smooth and bounded (never exceeds `max`).
    pub fn soft_limit(&mut self, max: f32) {
        if max <= 0.0 {
            self.dx.iter_mut().for_each(|v| *v = 0.0);
            self.dy.iter_mut().for_each(|v| *v = 0.0);
            return;
        }
        for i in 0..self.dx.len() {
            let m = (self.dx[i] * self.dx[i] + self.dy[i] * self.dy[i]).sqrt();
            if m > 1e-6 {
                let s = max * (m / max).tanh() / m;
                self.dx[i] *= s;
                self.dy[i] *= s;
            }
        }
    }

    pub fn magnitude_stats(&self) -> (f32, f32) {
        let mut sum = 0.0f64;
        let mut mx = 0.0f32;
        for i in 0..self.dx.len() {
            let m = (self.dx[i] * self.dx[i] + self.dy[i] * self.dy[i]).sqrt();
            sum += m as f64;
            mx = mx.max(m);
        }
        ((sum / self.dx.len().max(1) as f64) as f32, mx)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FlowParams {
    /// Smoothness weight (Horn-Schunck alpha, intensity units 0..255).
    pub alpha: f32,
    /// Warping iterations per pyramid level.
    pub warps: usize,
    /// Gauss-Seidel sweeps per warp on the finest level (coarser levels use more).
    pub sweeps: usize,
}

impl Default for FlowParams {
    fn default() -> Self {
        Self { alpha: 20.0, warps: 3, sweeps: 14 }
    }
}

fn pyramid(g: &Gray, levels: usize) -> Vec<Gray> {
    let mut v = vec![g.blur()];
    for _ in 1..levels {
        let n = v.last().unwrap().half();
        v.push(n);
    }
    v
}

fn level_count(w: usize, h: usize) -> usize {
    let mut n = 1;
    let (mut w, mut h) = (w, h);
    while w.min(h) >= 32 && n < 6 {
        w /= 2;
        h /= 2;
        n += 1;
    }
    n
}

fn grad(g: &Gray, x: usize, y: usize) -> (f32, f32) {
    let (xi, yi) = (x as isize, y as isize);
    (0.5 * (g.at(xi + 1, yi) - g.at(xi - 1, yi)), 0.5 * (g.at(xi, yi + 1) - g.at(xi, yi - 1)))
}

/// Dense flow registering `frame` to `reference` (same size). See module docs for the convention.
pub fn estimate(frame: &Gray, reference: &Gray, p: &FlowParams) -> Field {
    assert_eq!((frame.w, frame.h), (reference.w, reference.h));
    let levels = level_count(frame.w, frame.h);
    let pf = pyramid(frame, levels);
    let pr = pyramid(reference, levels);
    let mut field: Option<Field> = None;
    for l in (0..levels).rev() {
        let (f, r) = (&pf[l], &pr[l]);
        let (w, h) = (f.w, f.h);
        let mut cur = match field.take() {
            None => Field::zeros(w, h),
            Some(prev) => prev.resized(w, h, w as f32 / prev.w as f32),
        };
        // coarser levels are small, so they can afford (and need) more sweeps to spread the smoothness
        let sweeps = p.sweeps + 4 * l * p.sweeps / 3;
        for _ in 0..p.warps {
            let wf = f.warp(&cur.dx, &cur.dy);
            let n = w * h;
            let mut ix = vec![0.0f32; n];
            let mut iy = vec![0.0f32; n];
            let mut it = vec![0.0f32; n];
            let mut wt = vec![0.0f32; n];
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let (a, b) = grad(&wf, x, y);
                    let (c, d) = grad(r, x, y);
                    ix[i] = 0.5 * (a + c);
                    iy[i] = 0.5 * (b + d);
                    it[i] = wf.d[i] - r.d[i];
                    let q = it[i] / 12.0;
                    wt[i] = 1.0 / (1.0 + q * q).sqrt();
                }
            }
            // Constant part of the linearised brightness constancy for the *total* field.
            let c0: Vec<f32> = (0..n).map(|i| it[i] - ix[i] * cur.dx[i] - iy[i] * cur.dy[i]).collect();
            let a2 = p.alpha * p.alpha;
            for _ in 0..sweeps {
                for y in 0..h {
                    for x in 0..w {
                        let i = y * w + x;
                        let (xl, xr) = (if x > 0 { i - 1 } else { i }, if x + 1 < w { i + 1 } else { i });
                        let (yu, yd) = (if y > 0 { i - w } else { i }, if y + 1 < h { i + w } else { i });
                        let ub = 0.25 * (cur.dx[xl] + cur.dx[xr] + cur.dx[yu] + cur.dx[yd]);
                        let vb = 0.25 * (cur.dy[xl] + cur.dy[xr] + cur.dy[yu] + cur.dy[yd]);
                        let wi = wt[i];
                        let t = wi * (ix[i] * ub + iy[i] * vb + c0[i]) / (a2 + wi * (ix[i] * ix[i] + iy[i] * iy[i]));
                        cur.dx[i] = ub - ix[i] * t;
                        cur.dy[i] = vb - iy[i] * t;
                    }
                }
            }
        }
        field = Some(cur);
    }
    field.unwrap()
}

/// Best global translation `t` such that `frame(x + t) ~= reference(x)` (Lucas-Kanade, pyramid).
pub fn estimate_translation(frame: &Gray, reference: &Gray) -> (f32, f32) {
    let levels = level_count(frame.w, frame.h);
    let pf = pyramid(frame, levels);
    let pr = pyramid(reference, levels);
    let (mut tx, mut ty) = (0.0f32, 0.0f32);
    for l in (0..levels).rev() {
        if l + 1 < levels {
            tx *= 2.0;
            ty *= 2.0;
        }
        let (f, r) = (&pf[l], &pr[l]);
        for _ in 0..4 {
            let wf = f.shifted(tx, ty);
            let (mut a, mut b, mut c, mut e, mut g) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for y in 0..f.h {
                for x in 0..f.w {
                    let (p1, p2) = grad(&wf, x, y);
                    let (q1, q2) = grad(r, x, y);
                    let (gx, gy) = (0.5 * (p1 + q1) as f64, 0.5 * (p2 + q2) as f64);
                    let t = (wf.d[y * f.w + x] - r.d[y * f.w + x]) as f64;
                    a += gx * gx;
                    b += gx * gy;
                    c += gy * gy;
                    e += gx * t;
                    g += gy * t;
                }
            }
            let det = a * c - b * b;
            if det.abs() < 1e-9 {
                break;
            }
            let (ddx, ddy) = (-(c * e - b * g) / det, -(a * g - b * e) / det);
            tx += ddx as f32;
            ty += ddy as f32;
            if ddx.abs() < 0.01 && ddy.abs() < 0.01 {
                break;
            }
        }
    }
    (tx, ty)
}

/// Run `f` over `items` on up to `threads` scoped threads, preserving order. Stops early (leaving
/// `None`) once `cancel` is set.
pub fn par_map<T: Sync, R: Send>(items: &[T], cancel: &AtomicBool, f: impl Fn(&T) -> R + Sync) -> Vec<Option<R>> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(items.len()).max(1);
    let next = AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<R>>> = items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= items.len() {
                    break;
                }
                *out[i].lock().unwrap() = Some(f(&items[i]));
            });
        }
    });
    out.into_iter().map(|m| m.into_inner().unwrap()).collect()
}
