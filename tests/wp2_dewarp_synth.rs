//! WP-2: deterministic synthetic ground-truth tests of the geometric water dewarp.
//! Run with `-- --nocapture` to see the numbers.
use framestep::dewarp::engine::{gray_for, process_prepared, process_window};
use framestep::dewarp::flow::Gray;
use framestep::dewarp::metrics::*;
use framestep::dewarp::synth::*;
use framestep::dewarp::{Interp, Params};
use image::{Rgba, RgbaImage};
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const W: u32 = 640;
const H: u32 = 360;
const M: u32 = 24; // border excluded from the metrics (edge clamping region)

fn sequence(n: usize, amp: f32) -> (RgbaImage, Vec<RgbaImage>, Vec<(Vec<f32>, Vec<f32>)>) {
    let gt = scene(W, H);
    let mut frames = vec![];
    let mut fields = vec![];
    for t in 0..n {
        let (dx, dy) = ripple(W, H, t, amp);
        frames.push(distort(&gt, &dx, &dy));
        fields.push((dx, dy));
    }
    (gt, frames, fields)
}

fn crop(img: &RgbaImage) -> RgbaImage {
    image::imageops::crop_imm(img, M, M, img.width() - 2 * M, img.height() - 2 * M).to_image()
}

fn central_epe(ax: &[f32], ay: &[f32], bx: &[f32], by: &[f32]) -> f64 {
    let (mut s, mut n) = (0.0f64, 0u64);
    for y in M as usize..(H - M) as usize {
        for x in M as usize..(W - M) as usize {
            let i = y * W as usize + x;
            s += (((ax[i] - bx[i]).powi(2) + (ay[i] - by[i]).powi(2)) as f64).sqrt();
            n += 1;
        }
    }
    s / n as f64
}

fn window(frames: &[RgbaImage], centre: usize, n: usize) -> (&[RgbaImage], usize) {
    let h = n / 2;
    (&frames[centre - h..=centre + h], h)
}

#[test]
fn ripple_is_removed_psnr_ssim_and_epe_improve() {
    let (gt, frames, fields) = sequence(27, 3.0);
    let p = Params::default();
    println!("params: {}", p.key());
    for interp in [Interp::Nearest, Interp::Bilinear] {
        let p = Params { interp, ..p.clone() };
        let (mut pr, mut sr, mut pc, mut sc, mut e0, mut e1) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let targets = [7usize, 13, 19];
        for &t in &targets {
            let (w, c) = window(&frames, t, p.window);
            let r = process_window(w, c, &p);
            let (tx, ty) = true_inverse(W, H, &fields[t].0, &fields[t].1);
            let (ex, ey) = r.field.to_full();
            let zero = vec![0.0f32; tx.len()];
            pr += psnr(&crop(&gt), &crop(&frames[t]));
            sr += ssim(&crop(&gt), &crop(&frames[t]));
            pc += psnr(&crop(&gt), &crop(&r.corrected));
            sc += ssim(&crop(&gt), &crop(&r.corrected));
            e0 += central_epe(&tx, &ty, &zero, &zero);
            e1 += central_epe(&tx, &ty, &ex, &ey);
            assert!(r.max_disp <= p.max_disp + 1e-3, "bounded");
            if t == 13 && interp == Interp::Nearest {
                // before/after picture for the docs: original (rippled) | processed | displacement, plus ground truth
                let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("artifacts/water_dewarp");
                std::fs::create_dir_all(&dir).unwrap();
                framestep::dewarp::export::comparison(&frames[t], &r, r.max_disp.max(1.0)).save(dir.join("synthetic_compare.png")).unwrap();
                gt.save(dir.join("synthetic_ground_truth.png")).unwrap();
            }
        }
        let n = targets.len() as f64;
        println!(
            "SYNTH[{:?}, N={}]: PSNR raw {:.2} -> corrected {:.2} dB | SSIM raw {:.4} -> corrected {:.4} | EPE (uncorrected = zero field) {:.3} -> estimated {:.3} px",
            interp, p.window, pr / n, pc / n, sr / n, sc / n, e0 / n, e1 / n
        );
        assert!(pc / n > pr / n + 2.5, "PSNR gain {:.2}", pc / n - pr / n);
        assert!(sc / n > sr / n + 0.15, "SSIM gain");
        assert!(e1 / n < 0.65 * e0 / n, "EPE must drop by at least a third");
    }
}

fn strong_edges(img: &RgbaImage, thr: f32) -> Vec<bool> {
    sobel(img).iter().map(|v| *v > thr).collect()
}

fn dilate(mask: &[bool], r: i32) -> Vec<bool> {
    let (w, h) = (W as i32, H as i32);
    let mut o = vec![false; mask.len()];
    for y in 0..h {
        for x in 0..w {
            if mask[(y * w + x) as usize] {
                for dy in -r..=r {
                    for dx in -r..=r {
                        let (xx, yy) = (x + dx, y + dy);
                        if xx >= 0 && yy >= 0 && xx < w && yy < h {
                            o[(yy * w + xx) as usize] = true;
                        }
                    }
                }
            }
        }
    }
    o
}

#[test]
fn no_structure_is_added() {
    let (gt, mut frames, _) = sequence(15, 3.0);
    // an object that exists in ONE other window frame only (e.g. a bird shadow), nowhere in the ground truth
    let blob = (150u32, 120u32, 48u32, 48u32);
    for y in blob.1..blob.1 + blob.3 {
        for x in blob.0..blob.0 + blob.2 {
            frames[3].put_pixel(x, y, Rgba([250, 20, 20, 255]));
        }
    }
    let p = Params::default();
    let r = process_window(&frames, 7, &p);
    let m = 8;
    // (1) edges of the corrected frame are a subset of the ground-truth edges (3 px tolerance)
    let gt_edges = dilate(&strong_edges(&gt, 30.0), 3);
    let frac_outside = |img: &RgbaImage| {
        let e = strong_edges(img, 30.0);
        let (mut out, mut tot) = (0u64, 0u64);
        for y in M..H - M {
            for x in M..W - M {
                let i = (y * W + x) as usize;
                if e[i] {
                    tot += 1;
                    if !gt_edges[i] {
                        out += 1;
                    }
                }
            }
        }
        out as f64 / tot.max(1) as f64
    };
    let (f_raw, f_cor) = (frac_outside(&frames[7]), frac_outside(&r.corrected));
    println!("NO-NEW-STRUCTURE: strong edge pixels farther than 3 px from any ground-truth edge: raw {:.2}% -> corrected {:.2}%", f_raw * 100.0, f_cor * 100.0);
    assert!(f_cor <= f_raw * 0.9 + 1e-9, "dewarp must not create more off-GT edges than the rippled input");
    assert!(f_cor < 0.15, "off-GT edge fraction {f_cor}");
    // (2) the transient object never shows up in the output
    let mut red = 0;
    for y in blob.1 + m..blob.1 + blob.3 - m {
        for x in blob.0 + m..blob.0 + blob.2 - m {
            let p = r.corrected.get_pixel(x, y);
            if p[0] > 200 && p[1] < 60 && p[2] < 60 {
                red += 1;
            }
        }
    }
    println!("NO-NEW-STRUCTURE: red pixels of the transient object in the output: {red}");
    assert_eq!(red, 0);
    // (3) provenance: with nearest interpolation every output pixel is a pixel of the *same* frame
    let set: HashSet<[u8; 4]> = frames[7].pixels().map(|p| p.0).collect();
    let foreign = r.corrected.pixels().filter(|p| !set.contains(&p.0)).count();
    println!("NO-NEW-STRUCTURE: output pixels whose value does not occur in the source frame: {foreign}");
    assert_eq!(foreign, 0);
}

#[test]
fn output_is_independent_of_other_frames_pixel_values() {
    // Same centre frame, wildly different neighbours: the output may differ in *where* it samples
    // but every value must come from the centre frame (nearest), whatever the neighbours contain.
    let (_gt, mut frames, _) = sequence(15, 3.0);
    let centre_set: HashSet<[u8; 4]> = frames[7].pixels().map(|p| p.0).collect();
    for (i, f) in frames.iter_mut().enumerate() {
        if i != 7 {
            for (j, p) in f.pixels_mut().enumerate() {
                *p = Rgba([(j * 7 + i * 13) as u8, (j * 3) as u8, (i * 31) as u8, 255]);
            }
        }
    }
    let r = process_window(&frames, 7, &Params::default());
    assert!(r.corrected.pixels().all(|p| centre_set.contains(&p.0)));
}

#[test]
fn static_input_comes_out_identical() {
    let gt = scene(W, H);
    let frames: Vec<RgbaImage> = (0..15).map(|_| gt.clone()).collect();
    let r = process_window(&frames, 7, &Params::default());
    println!("STATIC: mean |d| {:.5} px, max |d| {:.5} px, output identical: {}", r.mean_disp, r.max_disp, r.corrected == gt);
    assert!(r.mean_disp < 0.05 && r.max_disp < 0.4);
    assert_eq!(r.corrected, gt, "nearest remap of a ~zero field must be the identity");
}

#[test]
fn strength_zero_and_roi_and_bound_are_respected() {
    let (_gt, frames, _) = sequence(15, 3.0);
    let r0 = process_window(&frames, 7, &Params { strength: 0.0, ..Params::default() });
    assert_eq!(r0.corrected, frames[7], "strength 0 = identity");
    let roi = [200u32, 100, 240, 160];
    let r = process_window(&frames, 7, &Params { roi: Some(roi), ..Params::default() });
    let mut changed_inside = 0;
    for y in 0..H {
        for x in 0..W {
            let inside = x >= roi[0] && x < roi[0] + roi[2] && y >= roi[1] && y < roi[1] + roi[3];
            let same = r.corrected.get_pixel(x, y) == frames[7].get_pixel(x, y);
            if !inside {
                assert!(same, "pixel outside the ROI changed at {x},{y}");
            } else if !same {
                changed_inside += 1;
            }
        }
    }
    assert!(changed_inside > 1000, "ROI region was corrected");
    let rb = process_window(&frames, 7, &Params { max_disp: 1.5, ..Params::default() });
    println!("BOUND: max_disp setting 1.5 px -> applied max {:.3} px, mean {:.3} px", rb.max_disp, rb.mean_disp);
    assert!(rb.max_disp <= 1.5 + 1e-3);
}

#[test]
fn processing_can_be_cancelled() {
    let (_gt, frames, _) = sequence(15, 3.0);
    let p = Params::default().sanitized();
    let win: Vec<Arc<Gray>> = frames.iter().map(|f| Arc::new(gray_for(f.as_raw(), W, H, &p).0)).collect();
    let cancel = AtomicBool::new(true);
    let (_, k, roi) = gray_for(frames[7].as_raw(), W, H, &p);
    assert!(process_prepared(&frames[7], 7, &win, 7, k, roi, &p, &cancel).is_err());
}

#[test]
fn a_moving_object_is_not_dragged_around() {
    // a bright disc swimming 4 px/frame over a rippled scene: the correction must leave it alone
    let (_gt, mut frames, _) = sequence(15, 3.0);
    let draw = |img: &mut RgbaImage, cx: f32, cy: f32| {
        for y in 0..H {
            for x in 0..W {
                if ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() < 26.0 {
                    img.put_pixel(x, y, Rgba([245, 235, 120, 255]));
                }
            }
        }
    };
    for (t, f) in frames.iter_mut().enumerate() {
        draw(f, 200.0 + 4.0 * t as f32, 150.0);
    }
    let centre = (200.0 + 4.0 * 7.0, 150.0);
    let probe = |r: &framestep::dewarp::DewarpResult| {
        let mut m = 0.0f32;
        for dy in -12i32..=12 {
            for dx in -12i32..=12 {
                let (a, b) = r.field.at((centre.0 as i32 + dx) as u32, (centre.1 as i32 + dy) as u32);
                m = m.max((a * a + b * b).sqrt());
            }
        }
        m
    };
    let on = process_window(&frames, 7, &Params::default());
    let off = process_window(&frames, 7, &Params { motion_guard_px: 0.0, ..Params::default() });
    println!("MOVING OBJECT: max applied shift inside the object: guard on {:.2} px, guard off {:.2} px", probe(&on), probe(&off));
    assert!(probe(&on) < 1.5, "object protected");
    // and the ripple elsewhere is still corrected
    let (gt, _, _) = sequence(1, 3.0);
    let bg = |im: &RgbaImage| image::imageops::crop_imm(im, 24, 200, 400, 120).to_image();
    assert!(psnr(&bg(&gt), &bg(&on.corrected)) > psnr(&bg(&gt), &bg(&frames[7])) + 2.0);
}
