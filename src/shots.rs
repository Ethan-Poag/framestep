//! Screenshot model: mapping a rectangle dragged on screen to native frame pixels, cropping,
//! stamp text and file naming, and the auto-return timer. All pure / headless-testable.

use crate::annotations::Annotation;
use crate::media::decoder::Frame;
use crate::media::timebase::{format_stamp_time, FrameTable};
use serde::{Deserialize, Serialize};

/// Rectangle in *native frame pixels*.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Largest rectangle with the aspect ratio of `w x h` that fits centred in `avail`
/// (exactly how the video is drawn in the focus window).
pub fn fit_rect(avail: egui::Rect, w: f32, h: f32) -> egui::Rect {
    let scale = (avail.width() / w).min(avail.height() / h);
    egui::Rect::from_center_size(avail.center(), egui::vec2(w * scale, h * scale))
}

/// On-screen magnification of an image: physical screen pixels per image pixel.
/// `width_points` is the displayed width in egui points.
pub fn display_scale(width_points: f32, pixels_per_point: f32, image_w: u32) -> f32 {
    width_points * pixels_per_point / image_w.max(1) as f32
}

/// Whether a texture shown at `scale` should be sampled with nearest-neighbour filtering:
/// only when magnified past 100% and the setting is on. At or below 100% (shrunk to fit) the
/// smoother linear filter is used.
pub fn use_nearest(scale: f32, setting_on: bool) -> bool {
    setting_on && scale > 1.0 + 1e-4
}

pub fn texture_options(nearest: bool) -> egui::TextureOptions {
    if nearest { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR }
}

/// Size of the (display-only) tile texture for an image: long side limited to 480 px.
pub fn tile_dims(w: u32, h: u32) -> (u32, u32) {
    let s = (480.0 / w.max(h) as f32).min(1.0);
    if s < 1.0 { (((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1)) } else { (w, h) }
}

/// Move the drag end point `end` so the rectangle from `start` has aspect ratio `ratio` (width / height), keeping the
/// drag direction and the larger of the two extents (so the rectangle only grows, never shrinks below what was dragged).
pub fn snap_to_aspect(start: egui::Pos2, end: egui::Pos2, ratio: f32) -> egui::Pos2 {
    let (dx, dy) = (end.x - start.x, end.y - start.y);
    let (w, h) = (dx.abs(), dy.abs());
    if ratio <= 0.0 || (w == 0.0 && h == 0.0) {
        return end;
    }
    let nw = w.max(h * ratio);
    let nh = nw / ratio;
    egui::pos2(start.x + nw * if dx < 0.0 { -1.0 } else { 1.0 }, start.y + nh * if dy < 0.0 { -1.0 } else { 1.0 })
}

/// Map a selection rectangle in screen coordinates to native frame pixels.
/// `video_rect` is where the full frame (`frame_w x frame_h`) is drawn on screen. The selection
/// is clamped to the frame (so dragging into the letterbox bars is fine); the result outwardly
/// rounds to whole pixels so the selected region is always fully included. `None` if the
/// selection does not overlap the frame or is smaller than 2x2 native pixels.
pub fn crop_from_screen_rect(video_rect: egui::Rect, frame_w: u32, frame_h: u32, sel: egui::Rect) -> Option<CropRect> {
    if video_rect.width() <= 0.0 || video_rect.height() <= 0.0 {
        return None;
    }
    let sx = frame_w as f32 / video_rect.width();
    let sy = frame_h as f32 / video_rect.height();
    let fx0 = ((sel.min.x - video_rect.min.x) * sx).clamp(0.0, frame_w as f32);
    let fx1 = ((sel.max.x - video_rect.min.x) * sx).clamp(0.0, frame_w as f32);
    let fy0 = ((sel.min.y - video_rect.min.y) * sy).clamp(0.0, frame_h as f32);
    let fy1 = ((sel.max.y - video_rect.min.y) * sy).clamp(0.0, frame_h as f32);
    // Tolerate float noise so a selection ending exactly on a pixel edge doesn't grow by 1.
    let x0 = (fx0 + 1e-3).floor() as u32;
    let y0 = (fy0 + 1e-3).floor() as u32;
    let x1 = ((fx1 - 1e-3).ceil() as u32).min(frame_w);
    let y1 = ((fy1 - 1e-3).ceil() as u32).min(frame_h);
    if x1 < x0 + 2 || y1 < y0 + 2 {
        return None;
    }
    Some(CropRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// Copy the crop out of the decoded frame (native resolution, no scaling).
pub fn crop_frame(frame: &Frame, c: CropRect) -> image::RgbaImage {
    assert!(c.x + c.w <= frame.width && c.y + c.h <= frame.height, "crop outside frame");
    let mut out = Vec::with_capacity((c.w * c.h * 4) as usize);
    let stride = frame.width as usize * 4;
    for row in c.y..c.y + c.h {
        let start = row as usize * stride + c.x as usize * 4;
        out.extend_from_slice(&frame.rgba[start..start + c.w as usize * 4]);
    }
    image::RgbaImage::from_raw(c.w, c.h, out).unwrap()
}

pub const DEFAULT_STAMP_TEMPLATE: &str = "{file}  {time}  frame{frame}";

/// Stamp text. Placeholders: `{file}` (file name without extension), `{filename}` (with
/// extension), `{time}` (5m32s), `{frame}` (index within the second).
pub fn stamp_text(template: &str, file_name: &str, whole_secs: i64, frame_in_second: usize) -> String {
    let stem = std::path::Path::new(file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| file_name.to_string());
    template
        .replace("{filename}", file_name)
        .replace("{file}", &stem)
        .replace("{time}", &format_stamp_time(whole_secs))
        .replace("{frame}", &frame_in_second.to_string())
}

/// Stamp for frame `n` of a video.
pub fn stamp_for_frame(template: &str, file_name: &str, table: &FrameTable, n: usize) -> String {
    stamp_text(template, file_name, table.second_of(n), table.frame_in_second(n))
}

/// Base file name (no extension) used for the screenshot files: `<stem>_5m32s_frame25`.
pub fn shot_base_name(file_name: &str, whole_secs: i64, frame_in_second: usize) -> String {
    let stem = std::path::Path::new(file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "video".into());
    sanitize(&format!("{stem}_{}_frame{frame_in_second}", format_stamp_time(whole_secs)))
}

/// Replace characters that are illegal in Windows/Linux file names.
pub fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c })
        .collect::<String>()
        .trim()
        .trim_end_matches('.')
        .to_string()
}

/// Persisted metadata of one screenshot (`.framestep/shots/<id>.json`). The pristine crop lives
/// next to it as `<id>.png`; annotations (including the stamp) are vectors in this file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub version: u32,
    pub id: String,
    /// Video file name (in the same folder as `.framestep`).
    pub video: String,
    pub frame: usize,
    pub second: i64,
    pub frame_in_second: usize,
    pub crop: CropRect,
    /// Native size of the full video frame the crop was taken from.
    pub frame_size: [u32; 2],
    /// Seconds since the Unix epoch.
    pub created: u64,
    #[serde(default)]
    pub annotations: Vec<Annotation>,
    /// Stable identity (also embedded in the virgin PNG as `FrameStep-Shot-ID`). Empty in legacy files.
    #[serde(default)]
    pub uuid: String,
    /// SHA-256 of the virgin PNG's raw RGBA pixels (fallback match if the PNG metadata was stripped).
    #[serde(default)]
    pub pixel_hash: String,
    /// File name of the virgin PNG in `Screenshots/` the last time we saw it (follows Explorer renames).
    #[serde(default)]
    pub last_filename: String,
    /// v0.3+: the frame-number stamp is part of the PNG's pixels (burned in at native resolution when the shot was taken;
    /// the file also carries the `FrameStep-Stamp-Burned=1` text chunk). Then `annotations` holds no stamp object and
    /// nothing draws the stamp a second time. `false` for v0.2 shots: their stamp is still a vector annotation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stamp_burned_in: bool,
}

impl Shot {
    /// Upgrade a version-1 shot (absolute pixel sizes) to the relative format using the pristine
    /// image's shorter side `short_px`. No-op for current versions. Returns true if changed.
    pub fn migrate(&mut self, short_px: f32) -> bool {
        if self.version >= crate::annotations::FORMAT_VERSION {
            for a in &mut self.annotations {
                a.normalize();
            }
            return false;
        }
        for a in &mut self.annotations {
            a.migrate_from_px(short_px);
        }
        self.version = crate::annotations::FORMAT_VERSION;
        true
    }
}

/// Timer that returns the focus window to the tile view 20 s (configurable) after a capture,
/// unless the user interacted. Time is supplied by the caller (monotonic seconds) so the logic
/// is testable without sleeping.
#[derive(Debug, Default, Clone)]
pub struct AutoReturn {
    deadline: Option<f64>,
}

impl AutoReturn {
    pub fn start(&mut self, now: f64, secs: f64) {
        self.deadline = Some(now + secs);
    }
    /// User clicked / started editing: stay on the screenshot.
    pub fn cancel(&mut self) {
        self.deadline = None;
    }
    pub fn pending(&self) -> bool {
        self.deadline.is_some()
    }
    /// True exactly once, when the deadline has passed.
    pub fn expired(&mut self, now: f64) -> bool {
        match self.deadline {
            Some(d) if now >= d => {
                self.deadline = None;
                true
            }
            _ => false,
        }
    }
    pub fn remaining(&self, now: f64) -> Option<f64> {
        self.deadline.map(|d| (d - now).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::timebase::TimeBase;
    use egui::{pos2, Rect};

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn snap_rectangle_to_the_output_aspect() {
        let s = pos2(100.0, 100.0);
        // wide drag: height follows
        let e = snap_to_aspect(s, pos2(260.0, 120.0), 16.0 / 9.0);
        assert!(((e.x - s.x) / (e.y - s.y) - 16.0 / 9.0).abs() < 1e-4 && e.x >= 260.0);
        // tall drag: width grows
        let e = snap_to_aspect(s, pos2(120.0, 280.0), 16.0 / 9.0);
        assert!(((e.x - s.x) / (e.y - s.y) - 16.0 / 9.0).abs() < 1e-4 && e.y >= 280.0);
        // up-left drag keeps its direction
        let e = snap_to_aspect(s, pos2(20.0, 60.0), 2.0);
        assert!(e.x < s.x && e.y < s.y && ((s.x - e.x) / (s.y - e.y) - 2.0).abs() < 1e-4);
        // degenerate
        assert_eq!(snap_to_aspect(s, s, 1.5), s);
    }

    #[test]
    fn zoom_filter_selection() {
        // 100x50 image shown 200 px wide at 1 ppp -> 2x magnification
        assert_eq!(display_scale(200.0, 1.0, 100), 2.0);
        assert_eq!(display_scale(100.0, 2.0, 100), 2.0, "HiDPI: physical pixels count");
        assert!(use_nearest(2.0, true), "past 100% with the setting on -> nearest");
        assert!(!use_nearest(2.0, false), "setting off -> linear");
        assert!(!use_nearest(1.0, true), "exactly 100% -> linear");
        assert!(!use_nearest(0.5, true), "shrunk to fit -> linear");
        assert!(use_nearest(1.01, true));
        assert_eq!(texture_options(true).magnification, egui::TextureFilter::Nearest);
        assert_eq!(texture_options(false).magnification, egui::TextureFilter::Linear);
    }

    #[test]
    fn tile_dims_only_shrink() {
        assert_eq!(tile_dims(240, 100), (240, 100));
        assert_eq!(tile_dims(960, 480), (480, 240));
    }

    #[test]
    fn fit_rect_letterboxes() {
        // 1920x1080 in a 1000x1000 area: full width, bars top/bottom
        let v = fit_rect(r(0.0, 0.0, 1000.0, 1000.0), 1920.0, 1080.0);
        assert!((v.width() - 1000.0).abs() < 1e-3);
        assert!((v.height() - 562.5).abs() < 1e-3);
        assert!((v.min.y - 218.75).abs() < 1e-3);
        // tall area, pillarbox
        let v = fit_rect(r(0.0, 0.0, 400.0, 100.0), 200.0, 100.0);
        assert!((v.width() - 200.0).abs() < 1e-3 && (v.min.x - 100.0).abs() < 1e-3);
    }

    #[test]
    fn crop_maps_through_scaling_and_offset() {
        // 1920x1080 frame drawn at half scale (960x540) at offset (300, 100)
        let video = r(300.0, 100.0, 1260.0, 640.0);
        let sel = r(300.0 + 100.0, 100.0 + 50.0, 300.0 + 400.0, 100.0 + 250.0);
        let c = crop_from_screen_rect(video, 1920, 1080, sel).unwrap();
        assert_eq!(c, CropRect { x: 200, y: 100, w: 600, h: 400 });
    }

    #[test]
    fn crop_handles_upscaled_display_and_rounds_outward() {
        // 100x50 frame displayed at 4x (400x200) at origin: 1 frame pixel = 4 screen pixels
        let video = r(0.0, 0.0, 400.0, 200.0);
        let c = crop_from_screen_rect(video, 100, 50, r(5.0, 5.0, 17.0, 13.0)).unwrap();
        // x: 1.25..4.25 -> 1..5, y: 1.25..3.25 -> 1..4
        assert_eq!(c, CropRect { x: 1, y: 1, w: 4, h: 3 });
        // selection edges exactly on pixel boundaries stay exact
        let c = crop_from_screen_rect(video, 100, 50, r(8.0, 8.0, 40.0, 40.0)).unwrap();
        assert_eq!(c, CropRect { x: 2, y: 2, w: 8, h: 8 });
    }

    #[test]
    fn crop_is_clamped_to_frame_even_when_dragged_into_letterbox() {
        let video = r(100.0, 200.0, 500.0, 400.0); // 400x200 on screen, frame 800x400
        let c = crop_from_screen_rect(video, 800, 400, r(0.0, 0.0, 1000.0, 1000.0)).unwrap();
        assert_eq!(c, CropRect { x: 0, y: 0, w: 800, h: 400 });
        let c = crop_from_screen_rect(video, 800, 400, r(450.0, 150.0, 900.0, 300.0)).unwrap();
        assert_eq!(c, CropRect { x: 700, y: 0, w: 100, h: 200 });
        // entirely outside, or degenerate
        assert!(crop_from_screen_rect(video, 800, 400, r(0.0, 0.0, 50.0, 50.0)).is_none());
        assert!(crop_from_screen_rect(video, 800, 400, r(200.0, 250.0, 200.4, 250.4)).is_none());
    }

    #[test]
    fn crop_reversed_drag_is_same_rect() {
        // egui Rect::from_two_pos normalises; emulate drag from bottom-right to top-left
        let video = r(0.0, 0.0, 200.0, 100.0);
        let sel = Rect::from_two_pos(pos2(150.0, 80.0), pos2(50.0, 20.0));
        let c = crop_from_screen_rect(video, 400, 200, sel).unwrap();
        assert_eq!(c, CropRect { x: 100, y: 40, w: 200, h: 120 });
    }

    #[test]
    fn crop_frame_copies_native_pixels() {
        let (w, h) = (10u32, 6u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[x as u8, y as u8, 7, 255]);
            }
        }
        let f = Frame { index: 0, pts: 0, width: w, height: h, rgba, accurate: true };
        let img = crop_frame(&f, CropRect { x: 3, y: 2, w: 4, h: 3 });
        assert_eq!(img.dimensions(), (4, 3));
        for y in 0..3 {
            for x in 0..4 {
                assert_eq!(img.get_pixel(x, y).0, [(x + 3) as u8, (y + 2) as u8, 7, 255]);
            }
        }
    }

    #[test]
    fn stamp_and_filename_30fps() {
        // frame 9948 at 30 fps = 331.6 s -> 5m31s frame18 ; frame 9985 -> 332.83 -> 5m32s frame25
        let tb = TimeBase::new(1, 30);
        let t = FrameTable::from_unsorted(tb, (0..12000).collect());
        let n = 332 * 30 + 25;
        assert_eq!(stamp_for_frame(DEFAULT_STAMP_TEMPLATE, "whale_01.mp4", &t, n), "whale_01  5m32s  frame25");
        assert_eq!(shot_base_name("whale_01.mp4", t.second_of(n), t.frame_in_second(n)), "whale_01_5m32s_frame25");
        assert_eq!(stamp_for_frame(DEFAULT_STAMP_TEMPLATE, "a.mp4", &t, 0), "a  0s  frame0");
    }

    #[test]
    fn stamp_and_filename_2997() {
        // 30000/1001 fps; time base 1/30000: frame k at k*1001 ticks.
        let t = FrameTable::from_unsorted(TimeBase::new(1, 30000), (0..12000).map(|k| k * 1001).collect());
        // frame 30 is at 1.001 s: first frame of second 1
        assert_eq!(stamp_for_frame(DEFAULT_STAMP_TEMPLATE, "x.mov", &t, 29), "x  0s  frame29");
        assert_eq!(stamp_for_frame(DEFAULT_STAMP_TEMPLATE, "x.mov", &t, 30), "x  1s  frame0");
        // frame 9988 at 9988*1.001/30 = 333.26 s ... compute expectation independently
        let n = 9988usize;
        let secs = (n as f64 * 1001.0 / 30000.0).floor() as i64;
        let first = (0..=n).find(|&k| (k as f64 * 1001.0 / 30000.0).floor() as i64 == secs).unwrap();
        let expect = format!("x  {}  frame{}", format_stamp_time(secs), n - first);
        assert_eq!(stamp_for_frame(DEFAULT_STAMP_TEMPLATE, "x.mov", &t, n), expect);
        assert_eq!(shot_base_name("x.mov", secs, n - first), format!("x_{}_frame{}", format_stamp_time(secs), n - first));
    }

    #[test]
    fn custom_template_and_sanitize() {
        assert_eq!(stamp_text("{filename} @ {time}/{frame}", "my clip.MP4", 65, 3), "my clip.MP4 @ 1m05s/3");
        assert_eq!(sanitize("a:b*c?.png."), "a_b_c_.png");
        assert_eq!(shot_base_name("we:ird.mp4", 5, 1), "we_ird_5s_frame1");
    }

    #[test]
    fn auto_return_timer() {
        let mut t = AutoReturn::default();
        assert!(!t.expired(100.0));
        t.start(10.0, 20.0);
        assert!(t.pending());
        assert!(!t.expired(29.9));
        assert_eq!(t.remaining(25.0), Some(5.0));
        assert!(t.expired(30.0)); // fires once
        assert!(!t.expired(31.0));
        assert!(!t.pending());
        // user interaction cancels it
        t.start(0.0, 20.0);
        t.cancel();
        assert!(!t.expired(100.0));
        // a new capture restarts it
        t.start(50.0, 20.0);
        assert!(!t.expired(69.0));
        assert!(t.expired(70.5));
    }
}
