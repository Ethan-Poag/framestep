//! Real-footage evaluation of the experimental dewarp (no ground truth: proxy metrics).
//! `cargo run --release --example dewarp_eval -- <video> <start-frame> <count> <out-dir> <name> [key=value ...]`
//! keys: window ref(mean|median|iter) iters strength maxdisp smooth interp(nearest|bilinear) est align(0|1) roi=x,y,w,h
use framestep::dewarp::export::{comparison, flow_viz};
use framestep::dewarp::flow::{estimate, FlowParams, Gray};
use framestep::dewarp::job::Processor;
use framestep::dewarp::metrics::*;
use framestep::dewarp::{Interp, Params, RefMethod};
use image::RgbaImage;
use std::sync::atomic::AtomicBool;

fn flow_mag(a: &RgbaImage, b: &RgbaImage, k: usize) -> f64 {
    let g = |im: &RgbaImage| Gray::from_rgba_crop(im.as_raw(), im.width() as usize, [0, 0, im.width() as usize, im.height() as usize], k);
    let f = estimate(&g(a), &g(b), &FlowParams::default());
    f.magnitude_stats().0 as f64 * k as f64
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (video, start, count, out, name) = (&a[1], a[2].parse::<usize>().unwrap(), a[3].parse::<usize>().unwrap(), std::path::PathBuf::from(&a[4]), &a[5]);
    std::fs::create_dir_all(&out).unwrap();
    let mut p = Params::default();
    for kv in &a[6..] {
        let (k, v) = kv.split_once('=').unwrap();
        match k {
            "window" => p.window = v.parse().unwrap(),
            "ref" => p.reference = match v { "mean" => RefMethod::TemporalMean, "median" => RefMethod::TemporalMedian, _ => RefMethod::IterativeRegisteredMean },
            "iters" => p.iterations = v.parse().unwrap(),
            "strength" => p.strength = v.parse().unwrap(),
            "maxdisp" => p.max_disp = v.parse().unwrap(),
            "smooth" => p.smoothness = v.parse().unwrap(),
            "interp" => p.interp = if v == "bilinear" { Interp::Bilinear } else { Interp::Nearest },
            "guard" => p.motion_guard_px = v.parse().unwrap(),
            "est" => p.flow_max_dim = v.parse().unwrap(),
            "align" => p.align_global = v == "1",
            "roi" => {
                let n: Vec<u32> = v.split(',').map(|x| x.parse().unwrap()).collect();
                p.roi = Some([n[0], n[1], n[2], n[3]]);
            }
            _ => panic!("unknown key {k}"),
        }
    }
    let p = p.sanitized();
    let path = std::path::Path::new(video);
    let mut proc = Processor::open(path).unwrap();
    let info = proc.dec.info.clone();
    let cancel = AtomicBool::new(false);
    let mut raw: Vec<RgbaImage> = vec![];
    let mut cor: Vec<RgbaImage> = vec![];
    let (mut ms, mut mean_d, mut max_d) = (vec![], vec![], 0.0f32);
    let mut mid = None;
    for n in start..start + count {
        let f = proc.dec.frame(n).unwrap();
        raw.push(RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).unwrap());
        let r = proc.process(n, &p, &cancel).unwrap();
        ms.push(r.millis);
        mean_d.push(r.mean_disp);
        max_d = max_d.max(r.max_disp);
        cor.push(r.corrected.clone());
        if n == start + count / 2 {
            mid = Some(r);
        }
    }
    let roi = p.roi;
    let n = raw.len();
    let mad = |v: &Vec<RgbaImage>| (0..n - 1).map(|i| mean_abs_diff(&v[i], &v[i + 1], roi)).sum::<f64>() / (n - 1) as f64;
    let k = (info.width.max(info.height) as usize).div_ceil(640);
    let flow = |v: &Vec<RgbaImage>| (0..n - 1).map(|i| flow_mag(&v[i + 1], &v[i], k)).sum::<f64>() / (n - 1) as f64;
    let crop = |im: RgbaImage| match roi {
        Some([x, y, w, h]) => image::imageops::crop_imm(&im, x, y, w, h).to_image(),
        None => im,
    };
    let mean_raw = crop(mean_image(&raw.iter().collect::<Vec<_>>()));
    let mean_cor = crop(mean_image(&cor.iter().collect::<Vec<_>>()));
    let (ge0, ge1) = (gradient_energy(&mean_raw), gradient_energy(&mean_cor));
    let (lv0, lv1) = (laplacian_variance(&mean_raw), laplacian_variance(&mean_cor));
    let (m0, m1) = (mad(&raw), mad(&cor));
    let (f0, f1) = (flow(&raw), flow(&cor));
    let mean_ms = ms.iter().sum::<f64>() / ms.len() as f64;
    println!("CLIP {name}: {}x{} {:.2} fps, frames {start}..{} ({n} processed), params {}", info.width, info.height, info.fps, start + count - 1, p.key());
    println!("  temporal stability (consecutive frames): mean|dI| {m0:.3} -> {m1:.3} ({:+.1}%) | mean flow {f0:.3} -> {f1:.3} px ({:+.1}%)", (m1 / m0 - 1.0) * 100.0, (f1 / f0 - 1.0) * 100.0);
    println!("  sharpness of the mean over {n} frames: gradient energy {ge0:.2} -> {ge1:.2} ({:+.1}%) | Laplacian variance {lv0:.2} -> {lv1:.2} ({:+.1}%)", (ge1 / ge0 - 1.0) * 100.0, (lv1 / lv0 - 1.0) * 100.0);
    println!("  applied displacement: mean {:.3} px (avg over frames), max {max_d:.2} px (setting {:.1})", mean_d.iter().sum::<f32>() / mean_d.len() as f32, p.max_disp);
    println!("  time per frame at native {}x{}: mean {mean_ms:.0} ms (min {:.0}, max {:.0}); estimation size {} px longest side", info.width, info.height, ms.iter().cloned().fold(f64::MAX, f64::min), ms.iter().cloned().fold(0.0, f64::max), p.flow_max_dim);
    if let Some(r) = mid {
        let orig = &raw[count / 2];
        comparison(orig, &r, r.max_disp.max(1.0)).save(out.join(format!("{name}_compare.png"))).unwrap();
        let both = {
            let (w, h) = (mean_raw.width(), mean_raw.height());
            let mut c = RgbaImage::new(w * 2 + 6, h);
            image::imageops::replace(&mut c, &mean_raw, 0, 0);
            image::imageops::replace(&mut c, &mean_cor, w as i64 + 6, 0);
            c
        };
        both.save(out.join(format!("{name}_mean_raw_vs_corrected.png"))).unwrap();
        let _ = flow_viz;
    }
}
