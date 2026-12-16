//! Image quality / proxy metrics used by the tests and the evaluation tool.

use image::RgbaImage;

pub fn luma(img: &RgbaImage) -> Vec<f32> {
    img.pixels().map(|p| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32).collect()
}

/// PSNR (dB) over RGB between two images of the same size.
pub fn psnr(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let mut se = 0.0f64;
    let mut n = 0u64;
    for (p, q) in a.pixels().zip(b.pixels()) {
        for c in 0..3 {
            let d = p[c] as f64 - q[c] as f64;
            se += d * d;
            n += 1;
        }
    }
    let mse = se / n.max(1) as f64;
    if mse < 1e-12 { 99.0 } else { 10.0 * (255.0f64 * 255.0 / mse).log10() }
}

/// Mean SSIM on luma with a uniform 7x7 window (standard constants, 8-bit range).
pub fn ssim(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let (w, h) = (a.width() as usize, a.height() as usize);
    let (la, lb) = (luma(a), luma(b));
    let r = 3usize;
    let n = ((2 * r + 1) * (2 * r + 1)) as f64;
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let mut total = 0.0;
    let mut cnt = 0u64;
    for y in (r..h.saturating_sub(r)).step_by(2) {
        for x in (r..w.saturating_sub(r)).step_by(2) {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
            for yy in y - r..=y + r {
                for xx in x - r..=x + r {
                    let (p, q) = (la[yy * w + xx] as f64, lb[yy * w + xx] as f64);
                    sa += p;
                    sb += q;
                    saa += p * p;
                    sbb += q * q;
                    sab += p * q;
                }
            }
            let (ma, mb) = (sa / n, sb / n);
            let (va, vb, cov) = (saa / n - ma * ma, sbb / n - mb * mb, sab / n - ma * mb);
            total += ((2.0 * ma * mb + c1) * (2.0 * cov + c2)) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            cnt += 1;
        }
    }
    total / cnt.max(1) as f64
}

/// Sobel gradient magnitude on luma.
pub fn sobel(img: &RgbaImage) -> Vec<f32> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let l = luma(img);
    let mut o = vec![0.0f32; w * h];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let g = |dx: isize, dy: isize| l[((y as isize + dy) as usize) * w + (x as isize + dx) as usize];
            let gx = (g(1, -1) + 2.0 * g(1, 0) + g(1, 1)) - (g(-1, -1) + 2.0 * g(-1, 0) + g(-1, 1));
            let gy = (g(-1, 1) + 2.0 * g(0, 1) + g(1, 1)) - (g(-1, -1) + 2.0 * g(0, -1) + g(1, -1));
            o[y * w + x] = (gx * gx + gy * gy).sqrt() / 4.0;
        }
    }
    o
}

/// Mean squared gradient (gradient energy) of luma: higher = sharper.
pub fn gradient_energy(img: &RgbaImage) -> f64 {
    let s = sobel(img);
    s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64
}

/// Variance of the Laplacian of luma.
pub fn laplacian_variance(img: &RgbaImage) -> f64 {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let l = luma(img);
    let mut vals = Vec::with_capacity(w * h);
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            vals.push((4.0 * l[y * w + x] - l[y * w + x - 1] - l[y * w + x + 1] - l[(y - 1) * w + x] - l[(y + 1) * w + x]) as f64);
        }
    }
    let m = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
    vals.iter().map(|v| (v - m).powi(2)).sum::<f64>() / vals.len().max(1) as f64
}

/// Mean absolute luma difference between two images, optionally inside `roi = [x,y,w,h]`.
pub fn mean_abs_diff(a: &RgbaImage, b: &RgbaImage, roi: Option<[u32; 4]>) -> f64 {
    let (w, h) = (a.width(), a.height());
    let r = roi.unwrap_or([0, 0, w, h]);
    let (la, lb) = (luma(a), luma(b));
    let mut s = 0.0f64;
    let mut n = 0u64;
    for y in r[1]..(r[1] + r[3]).min(h) {
        for x in r[0]..(r[0] + r[2]).min(w) {
            let i = (y * w + x) as usize;
            s += (la[i] - lb[i]).abs() as f64;
            n += 1;
        }
    }
    s / n.max(1) as f64
}

/// Average endpoint error between two displacement fields.
pub fn endpoint_error(ax: &[f32], ay: &[f32], bx: &[f32], by: &[f32]) -> f64 {
    let mut s = 0.0f64;
    for i in 0..ax.len() {
        let (dx, dy) = ((ax[i] - bx[i]) as f64, (ay[i] - by[i]) as f64);
        s += (dx * dx + dy * dy).sqrt();
    }
    s / ax.len().max(1) as f64
}

/// Mean of several equally sized images (used for the "mean of the window" sharpness proxy).
pub fn mean_image(imgs: &[&RgbaImage]) -> RgbaImage {
    let (w, h) = (imgs[0].width(), imgs[0].height());
    let mut acc = vec![0.0f32; (w * h * 4) as usize];
    for im in imgs {
        for (a, v) in acc.iter_mut().zip(im.as_raw()) {
            *a += *v as f32;
        }
    }
    let inv = 1.0 / imgs.len() as f32;
    RgbaImage::from_raw(w, h, acc.iter().map(|v| (v * inv + 0.5) as u8).collect()).unwrap()
}
