//! The dewarp engine: window -> reference -> field -> remap.

use super::flow::{self, par_map, Field, FlowParams, Gray};
use super::{DewarpResult, FieldMap, Interp, Params, RefMethod};
use image::RgbaImage;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub struct Cancelled;

/// Estimation-resolution gray image of a frame (ROI crop, box-downscaled by `k`).
pub fn gray_for(rgba: &[u8], fw: u32, fh: u32, p: &Params) -> (Gray, usize, [u32; 4]) {
    let roi = p.roi_rect(fw, fh);
    let k = (roi[2].max(roi[3]) as usize).div_ceil(p.flow_max_dim as usize).max(1);
    let g = Gray::from_rgba_crop(rgba, fw as usize, [roi[0] as usize, roi[1] as usize, roi[2] as usize, roi[3] as usize], k);
    (g, k, roi)
}

pub fn flow_params(p: &Params) -> FlowParams {
    FlowParams { alpha: 6.0 + 60.0 * p.smoothness, ..FlowParams::default() }
}

/// Estimate the (unlimited) registration field of window frame `center` against the temporal
/// reference of the whole window. `win` are estimation-resolution gray frames.
/// Returns the raw field and, if the motion guard is active, a per-pixel weight (0..1, in `dx`).
pub fn estimate_field(win: &[Arc<Gray>], center: usize, p: &Params, k: usize, cancel: &AtomicBool) -> Result<(Field, Option<Field>), Cancelled> {
    let fp = flow_params(p);
    let ctr = &win[center];
    if win.len() == 1 {
        return Ok((Field::zeros(ctr.w, ctr.h), None));
    }
    // 1. global translation alignment of the window frames to the centre frame (estimation copies only)
    let aligned: Vec<Gray> = if p.align_global {
        let idx: Vec<usize> = (0..win.len()).collect();
        let res = par_map(&idx, cancel, |&i| if i == center { (**ctr).clone() } else {
            let (tx, ty) = flow::estimate_translation(&win[i], ctr);
            win[i].shifted(tx, ty)
        });
        res.into_iter().collect::<Option<Vec<_>>>().ok_or(Cancelled)?
    } else {
        win.iter().map(|g| (**g).clone()).collect()
    };
    // 2. reference. Ripple fields are smooth, so the expensive per-frame registrations of the
    //    reference construction run at half the estimation resolution; the reference actually
    //    used by the final (full estimation resolution) flow is rebuilt from the full-res frames.
    let use_coarse = p.reference == RefMethod::IterativeRegisteredMean && ctr.w.min(ctr.h) >= 120;
    let mut mean_disp: Option<Field> = None;
    let mut weight: Option<Field> = None;
    let reference = match p.reference {
        RefMethod::TemporalMedian => Gray::median_of(&aligned),
        RefMethod::TemporalMean => Gray::mean_of(&aligned),
        RefMethod::IterativeRegisteredMean => {
            let work: Vec<Gray> = if use_coarse { aligned.iter().map(|g| g.half()).collect() } else { aligned.clone() };
            let mut reference = Gray::mean_of(&work);
            let mut fields: Vec<Field> = vec![];
            for _ in 0..p.iterations {
                let res = par_map(&work, cancel, |g| flow::estimate(g, &reference, &fp));
                fields = res.into_iter().collect::<Option<Vec<_>>>().ok_or(Cancelled)?;
                let warped: Vec<Gray> = work.iter().zip(&fields).map(|(g, f)| g.warp(&f.dx, &f.dy)).collect();
                reference = Gray::mean_of(&warped);
            }
            // Ripple displaces the surface with zero mean over time, so the mean displacement of
            // all window frames to the reference is the reference's own geometric bias
            // (it lives in "mean-warped" coordinates). It is removed from the final field below.
            let mut m = Field::zeros(fields[0].w, fields[0].h);
            for f in &fields {
                for i in 0..m.dx.len() {
                    m.dx[i] += f.dx[i];
                    m.dy[i] += f.dy[i];
                }
            }
            let inv = 1.0 / fields.len() as f32;
            m.dx.iter_mut().for_each(|v| *v *= inv);
            m.dy.iter_mut().for_each(|v| *v *= inv);
            if p.motion_guard_px > 0.0 && fields.len() >= 3 {
                // per-pixel linear trend of the displacement over the window: real motion drifts
                // steadily, ripple is zero-mean. extent = |slope| * half window (full-res px)
                let c = center as f32;
                let sxx: f32 = (0..fields.len()).map(|i| (i as f32 - c).powi(2)).sum();
                let half = (fields.len() - 1) as f32 / 2.0;
                let scale = k as f32 * if use_coarse { 2.0 } else { 1.0 };
                let mut wf = Field::zeros(m.w, m.h);
                for j in 0..m.dx.len() {
                    let (mut bx, mut by) = (0.0f32, 0.0f32);
                    for (i, f) in fields.iter().enumerate() {
                        let t = i as f32 - c;
                        bx += t * (f.dx[j] - m.dx[j]);
                        by += t * (f.dy[j] - m.dy[j]);
                    }
                    let ext = ((bx * bx + by * by).sqrt() / sxx.max(1e-6)) * half * scale;
                    let r = ext / p.motion_guard_px;
                    wf.dx[j] = 1.0 / (1.0 + r * r * r * r);
                }
                let wf = if use_coarse { wf.resized(ctr.w, ctr.h, 1.0) } else { wf };
                weight = Some(wf);
            }
            if use_coarse {
                let up = |f: &Field| f.resized(ctr.w, ctr.h, ctr.w as f32 / f.w as f32);
                let warped: Vec<Gray> = aligned.iter().zip(&fields).map(|(g, f)| {
                    let u = up(f);
                    g.warp(&u.dx, &u.dy)
                }).collect();
                reference = Gray::mean_of(&warped);
                m = up(&m);
            }
            mean_disp = Some(m);
            reference
        }
    };
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(Cancelled);
    }
    // 3. centre frame -> reference
    let mut f = flow::estimate(ctr, &reference, &fp);
    if let Some(m) = mean_disp {
        for i in 0..f.dx.len() {
            f.dx[i] -= m.dx[i];
            f.dy[i] -= m.dy[i];
        }
    }
    Ok((f, weight))
}

/// Turn a raw estimated field into the field that is applied: smoothing, strength, bound, ROI taper.
pub fn finalize_field(mut f: Field, weight: Option<Field>, p: &Params, k: usize, roi: [u32; 4], fw: u32, fh: u32) -> Field {
    // A ripple correction must not translate the whole picture (that would be stabilisation /
    // following camera or animal motion): remove the mean displacement of the region.
    let (mx, my) = f.mean();
    f.dx.iter_mut().for_each(|v| *v -= mx);
    f.dy.iter_mut().for_each(|v| *v -= my);
    f.smooth(0.6 + 2.0 * p.smoothness);
    if let Some(mut wf) = weight {
        wf.smooth(1.5);
        for i in 0..f.dx.len() {
            f.dx[i] *= wf.dx[i];
            f.dy[i] *= wf.dx[i];
        }
    }
    let kf = k as f32;
    let s = p.strength;
    f.dx.iter_mut().for_each(|v| *v *= s);
    f.dy.iter_mut().for_each(|v| *v *= s);
    f.soft_limit(p.max_disp / kf);
    // fade the correction out towards ROI edges that are inside the frame (no visible seam)
    let tw = (24.0 / kf).max(2.0);
    let (w, h) = (f.w, f.h);
    let edge = [roi[0] > 0, roi[1] > 0, roi[0] + roi[2] < fw, roi[1] + roi[3] < fh];
    for y in 0..h {
        for x in 0..w {
            let mut a = 1.0f32;
            let mut t = |d: f32| a = a.min((d / tw).clamp(0.0, 1.0));
            if edge[0] {
                t(x as f32 + 0.5);
            }
            if edge[1] {
                t(y as f32 + 0.5);
            }
            if edge[2] {
                t((w - x) as f32 - 0.5);
            }
            if edge[3] {
                t((h - y) as f32 - 0.5);
            }
            let a = a * a * (3.0 - 2.0 * a);
            f.dx[y * w + x] *= a;
            f.dy[y * w + x] *= a;
        }
    }
    f
}

/// `out(p) = src(p + d(p))`, with `src` untouched. Nearest picks one source pixel; bilinear
/// interpolates between the four neighbouring pixels *of the same frame*.
pub fn remap(src: &RgbaImage, map: &FieldMap, interp: Interp) -> RgbaImage {
    let (w, h) = (src.width() as usize, src.height() as usize);
    let sp = src.as_raw();
    let mut out = vec![0u8; w * h * 4];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(16);
    let rows_per = h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (ci, chunk) in out.chunks_mut(rows_per * w * 4).enumerate() {
            s.spawn(move || {
                for (ry, row) in chunk.chunks_mut(w * 4).enumerate() {
                    let y = ci * rows_per + ry;
                    for x in 0..w {
                        let (dx, dy) = map.at(x as u32, y as u32);
                        let (sx, sy) = (x as f32 + dx, y as f32 + dy);
                        let o = x * 4;
                        match interp {
                            Interp::Nearest => {
                                let xi = (sx + 0.5).floor().clamp(0.0, (w - 1) as f32) as usize;
                                let yi = (sy + 0.5).floor().clamp(0.0, (h - 1) as f32) as usize;
                                row[o..o + 4].copy_from_slice(&sp[(yi * w + xi) * 4..(yi * w + xi) * 4 + 4]);
                            }
                            Interp::Bilinear => {
                                let sx = sx.clamp(0.0, (w - 1) as f32);
                                let sy = sy.clamp(0.0, (h - 1) as f32);
                                let (x0, y0) = (sx.floor() as usize, sy.floor() as usize);
                                let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                                let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
                                for c in 0..4 {
                                    let v = |xx: usize, yy: usize| sp[(yy * w + xx) * 4 + c] as f32;
                                    let a = v(x0, y0) * (1.0 - fx) + v(x1, y0) * fx;
                                    let b = v(x0, y1) * (1.0 - fx) + v(x1, y1) * fx;
                                    row[o + c] = (a * (1.0 - fy) + b * fy + 0.5) as u8;
                                }
                            }
                        }
                    }
                }
            });
        }
    });
    RgbaImage::from_raw(w as u32, h as u32, out).unwrap()
}

/// Process one frame given the already prepared estimation images of its window.
/// `frame` is the original, unmodified centre frame.
pub fn process_prepared(frame: &RgbaImage, frame_index: usize, win: &[Arc<Gray>], center: usize, k: usize, roi: [u32; 4], p: &Params, cancel: &AtomicBool) -> Result<DewarpResult, Cancelled> {
    let t0 = std::time::Instant::now();
    let (fw, fh) = (frame.width(), frame.height());
    let (raw, weight) = estimate_field(win, center, p, k, cancel)?;
    let field = finalize_field(raw, weight, p, k, roi, fw, fh);
    let map = FieldMap { field, k, roi, full_w: fw, full_h: fh };
    let corrected = remap(frame, &map, p.interp);
    let (mean_disp, max_disp) = map.stats();
    Ok(DewarpResult { frame_index, width: fw, height: fh, corrected, field: map, mean_disp, max_disp, millis: t0.elapsed().as_secs_f64() * 1000.0 })
}

/// Convenience for tests/tools: process frame `center` of an in-memory window of RGBA frames.
pub fn process_window(frames: &[RgbaImage], center: usize, p: &Params) -> DewarpResult {
    let p = p.clone().sanitized();
    let (fw, fh) = (frames[center].width(), frames[center].height());
    let mut k = 1;
    let mut roi = [0, 0, fw, fh];
    let win: Vec<Arc<Gray>> = frames
        .iter()
        .map(|f| {
            let (g, kk, r) = gray_for(f.as_raw(), fw, fh, &p);
            k = kk;
            roi = r;
            Arc::new(g)
        })
        .collect();
    let cancel = AtomicBool::new(false);
    process_prepared(&frames[center], 0, &win, center, k, roi, &p, &cancel).ok().expect("not cancelled")
}
