//! Screenshot-quality probe (v0.3, item 10).
//!   quality_probe dump <video> <frame> <out.png>      decode frame N exactly like a capture (exact conversion) and write it as PNG
//!   quality_probe dump-fast <video> <frame> <out.png> the same with the fast playback conversion (= v0.2 behaviour for every frame)
//!   quality_probe bench <video> <frames>               sequential decode+convert timing
//!   quality_probe diff <a.png> <b.png>                 PSNR (dB, all RGB channels) and max per-channel difference
use framestep::media::decoder::FrameDecoder;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some(mode @ ("dump" | "dump-fast")) => {
            let mut d = FrameDecoder::open(std::path::Path::new(&a[2])).expect("open");
            let n = a[3].parse().unwrap();
            let f = if mode == "dump" { d.frame_accurate(n) } else { d.frame(n) }.expect("frame");
            let img = image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).unwrap();
            img.save(&a[4]).unwrap();
        }
        Some("bench") => {
            let mut d = FrameDecoder::open(std::path::Path::new(&a[2])).expect("open");
            let n: usize = a[3].parse().unwrap();
            let t = std::time::Instant::now();
            for i in 0..n {
                d.frame(i).expect("frame");
            }
            println!("{n} frames in {:.0} ms ({:.2} ms/frame)", t.elapsed().as_secs_f64() * 1e3, t.elapsed().as_secs_f64() * 1e3 / n as f64);
        }
        Some("diff") => {
            let x = image::open(&a[2]).unwrap().to_rgb8();
            let y = image::open(&a[3]).unwrap().to_rgb8();
            assert_eq!(x.dimensions(), y.dimensions(), "size differs");
            let (mut se, mut mx, mut n) = (0f64, 0i32, 0u64);
            for (p, q) in x.as_raw().iter().zip(y.as_raw()) {
                let d = (*p as i32 - *q as i32).abs();
                se += (d * d) as f64;
                mx = mx.max(d);
                n += 1;
            }
            let mse = se / n as f64;
            let psnr = if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
            println!("psnr={psnr:.2} dB max_diff={mx}");
        }
        _ => eprintln!("usage: quality_probe dump <video> <frame> <out.png> | diff <a.png> <b.png>"),
    }
}
