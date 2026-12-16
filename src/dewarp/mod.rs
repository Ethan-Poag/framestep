//! Experimental geometric water-ripple dewarp.
//!
//! Estimates a smooth, bounded per-frame warp field (frame -> robust temporal reference of a
//! sliding window) and remaps the **same frame's own pixels**. The reference image is used for
//! estimation only: no output pixel is ever taken from another frame, averaged over time or
//! synthesised. See docs/WATER_DEWARP.md.

pub mod engine;
pub mod export;
pub mod flow;
pub mod job;
pub mod metrics;
pub mod pathguard;
pub mod project;
pub mod synth;
pub mod video;

use serde::{Deserialize, Serialize};

/// Bump whenever the numerical behaviour changes (recorded in every export).
pub const ALGORITHM_VERSION: &str = "geo-dewarp-1.0";
pub const PROCESSED_LABEL: &str = "Processed \u{2013} experimental (geometric dewarp)";
pub const PROCESSED_LABEL_ASCII: &str = "Processed - experimental (geometric dewarp)";
pub const STAMP_LINE: &str = "PROCESSED (dewarp, experimental)";
pub const VIDEO_TITLE: &str = "FrameStep experimental geometric dewarp - processed, not original";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefMethod {
    TemporalMean,
    TemporalMedian,
    IterativeRegisteredMean,
}

impl RefMethod {
    pub const ALL: [RefMethod; 3] = [RefMethod::TemporalMean, RefMethod::TemporalMedian, RefMethod::IterativeRegisteredMean];
    pub fn label(self) -> &'static str {
        match self {
            RefMethod::TemporalMean => "Temporal mean",
            RefMethod::TemporalMedian => "Temporal median",
            RefMethod::IterativeRegisteredMean => "Iterative registered mean",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interp {
    Nearest,
    Bilinear,
}

impl Interp {
    pub fn label(self) -> &'static str {
        match self {
            Interp::Nearest => "Nearest neighbour",
            Interp::Bilinear => "Bilinear",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Params {
    /// Window length N (odd, frames centred on the processed frame; clipped at the clip ends).
    pub window: usize,
    pub reference: RefMethod,
    /// Registered-mean refinement passes (only used by `IterativeRegisteredMean`).
    pub iterations: usize,
    /// 0..1: fraction of the estimated correction that is applied.
    pub strength: f32,
    /// Hard upper bound of the applied displacement in full-resolution pixels.
    pub max_disp: f32,
    /// 0..1: 0 = follows fine detail, 1 = very stiff/smooth.
    pub smoothness: f32,
    /// Region of interest `[x, y, w, h]` in full-resolution pixels; `None` = whole frame.
    pub roi: Option<[u32; 4]>,
    pub interp: Interp,
    /// Longest side (px) of the images the flow is estimated on (speed/quality trade-off).
    pub flow_max_dim: u32,
    /// Align window frames by a global translation before building the reference (drone motion).
    pub align_global: bool,
    /// Moving-object protection (full-resolution px, 0 = off): where the displacement of the window
    /// frames drifts steadily in time by more than this over half the window (real motion, not
    /// zero-mean ripple), the correction is faded out so animals are not dragged around.
    #[serde(default = "default_guard")]
    pub motion_guard_px: f32,
}

fn default_guard() -> f32 {
    3.0
}

impl Default for Params {
    fn default() -> Self {
        Self {
            window: 15,
            reference: RefMethod::IterativeRegisteredMean,
            iterations: 2,
            strength: 1.0,
            max_disp: 12.0,
            smoothness: 0.2,
            roi: None,
            interp: Interp::Nearest,
            flow_max_dim: 640,
            align_global: false,
            motion_guard_px: 3.0,
        }
    }
}

impl Params {
    pub fn sanitized(mut self) -> Self {
        self.window = (self.window.clamp(1, 41)) | 1;
        self.iterations = self.iterations.clamp(1, 6);
        self.strength = self.strength.clamp(0.0, 1.0);
        self.max_disp = self.max_disp.clamp(0.0, 64.0);
        self.smoothness = self.smoothness.clamp(0.0, 1.0);
        self.flow_max_dim = self.flow_max_dim.clamp(160, 2048);
        self.motion_guard_px = self.motion_guard_px.clamp(0.0, 20.0);
        self
    }

    /// Stable string identifying everything that changes the result (cache key part).
    pub fn key(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Resolve the ROI against the frame size: clipped, at least 16x16, whole frame if `None`.
    pub fn roi_rect(&self, fw: u32, fh: u32) -> [u32; 4] {
        match self.roi {
            Some([x, y, w, h]) if fw >= 16 && fh >= 16 => {
                let x = x.min(fw - 16);
                let y = y.min(fh - 16);
                [x, y, w.clamp(16, fw - x), h.clamp(16, fh - y)]
            }
            _ => [0, 0, fw, fh],
        }
    }
}

/// The estimated correction, stored at estimation resolution. Maps full-resolution output
/// pixel `p` to the source position `p + d(p)` (zero outside the ROI).
#[derive(Clone, Debug)]
pub struct FieldMap {
    pub field: flow::Field,
    /// Integer downscale factor between the full-resolution frame and `field`.
    pub k: usize,
    /// ROI origin/size in full-resolution pixels (the field covers this region).
    pub roi: [u32; 4],
    pub full_w: u32,
    pub full_h: u32,
}

impl FieldMap {
    /// Displacement at full-resolution pixel (x, y).
    #[inline]
    pub fn at(&self, x: u32, y: u32) -> (f32, f32) {
        if x < self.roi[0] || y < self.roi[1] || x >= self.roi[0] + self.roi[2] || y >= self.roi[1] + self.roi[3] {
            return (0.0, 0.0);
        }
        let k = self.k as f32;
        let lx = ((x - self.roi[0]) as f32 + 0.5) / k - 0.5;
        let ly = ((y - self.roi[1]) as f32 + 0.5) / k - 0.5;
        self.field.sample(lx, ly)
    }

    /// Full-resolution planes (dx, dy), each `full_w * full_h`.
    pub fn to_full(&self) -> (Vec<f32>, Vec<f32>) {
        let (w, h) = (self.full_w as usize, self.full_h as usize);
        let mut dx = vec![0.0f32; w * h];
        let mut dy = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let (a, b) = self.at(x as u32, y as u32);
                dx[y * w + x] = a;
                dy[y * w + x] = b;
            }
        }
        (dx, dy)
    }

    /// (mean, max) displacement magnitude in full-resolution pixels over the ROI.
    pub fn stats(&self) -> (f32, f32) {
        let (m, mx) = self.field.magnitude_stats();
        (m * self.k as f32, mx * self.k as f32)
    }
}

/// Result of processing one frame.
pub struct DewarpResult {
    pub frame_index: usize,
    pub width: u32,
    pub height: u32,
    /// Corrected frame (RGBA): the original frame's pixels, resampled.
    pub corrected: image::RgbaImage,
    pub field: FieldMap,
    pub mean_disp: f32,
    pub max_disp: f32,
    pub millis: f64,
}
