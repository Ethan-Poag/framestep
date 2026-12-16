//! Display-only zoom / pan of an image inside a pane. Pure math, unit-tested.
//!
//! `zoom` is relative to "fit" (1.0 = the whole image fits the pane, letterboxed); `pan` moves the
//! image centre away from the pane centre, in points. Only the on-screen rectangle of the image
//! changes - captured/annotated coordinates always map back through that rectangle to native pixels.

use egui::{pos2, vec2, Pos2, Rect, Vec2};

/// Largest magnification (screen points per image pixel) reachable by zooming.
pub const MAX_SCALE: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewTransform {
    pub zoom: f32,
    pub pan: Vec2,
}

impl Default for ViewTransform {
    fn default() -> Self {
        Self { zoom: 1.0, pan: Vec2::ZERO }
    }
}

/// Size of the image when it exactly fits `pane` (aspect kept).
pub fn fit_size(pane: Rect, img_w: f32, img_h: f32) -> Vec2 {
    let s = (pane.width() / img_w.max(1.0)).min(pane.height() / img_h.max(1.0));
    vec2(img_w * s, img_h * s)
}

impl ViewTransform {
    pub fn is_zoomed(&self) -> bool {
        self.zoom > 1.0 + 1e-3
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Largest allowed `zoom` for this pane/image: `MAX_SCALE` points per image pixel (never below fit).
    pub fn max_zoom(pane: Rect, img_w: f32, img_h: f32) -> f32 {
        let fit_scale = fit_size(pane, img_w, img_h).x / img_w.max(1.0);
        (MAX_SCALE / fit_scale.max(1e-6)).max(1.0)
    }

    /// On-screen rectangle of the whole image.
    pub fn image_rect(&self, pane: Rect, img_w: f32, img_h: f32) -> Rect {
        Rect::from_center_size(pane.center() + self.pan, fit_size(pane, img_w, img_h) * self.zoom)
    }

    /// Keep the image from being dragged away: where it is larger than the pane it must cover the
    /// pane; where it is smaller it stays centred. Also clamps `zoom` to [1, max].
    pub fn clamp(&mut self, pane: Rect, img_w: f32, img_h: f32) {
        self.zoom = self.zoom.clamp(1.0, Self::max_zoom(pane, img_w, img_h));
        let size = fit_size(pane, img_w, img_h) * self.zoom;
        let lim = |img: f32, p: f32| ((img - p) / 2.0).max(0.0);
        let (lx, ly) = (lim(size.x, pane.width()), lim(size.y, pane.height()));
        self.pan = vec2(self.pan.x.clamp(-lx, lx), self.pan.y.clamp(-ly, ly));
    }

    /// Multiply the zoom by `factor`, keeping the image pixel under `cursor` fixed on screen.
    pub fn zoom_at(&mut self, cursor: Pos2, factor: f32, pane: Rect, img_w: f32, img_h: f32) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let old = self.image_rect(pane, img_w, img_h);
        // relative position of the cursor inside the image (0..1), may be outside for cursors in the letterbox
        let u = vec2((cursor.x - old.min.x) / old.width().max(1e-6), (cursor.y - old.min.y) / old.height().max(1e-6));
        self.zoom = (self.zoom * factor).clamp(1.0, Self::max_zoom(pane, img_w, img_h));
        let size = fit_size(pane, img_w, img_h) * self.zoom;
        let min = pos2(cursor.x - u.x * size.x, cursor.y - u.y * size.y);
        let centre = min + size / 2.0;
        self.pan = centre - pane.center();
        self.clamp(pane, img_w, img_h);
    }

    pub fn pan_by(&mut self, delta: Vec2, pane: Rect, img_w: f32, img_h: f32) {
        self.pan += delta;
        self.clamp(pane, img_w, img_h);
    }

    /// Native image coordinate under a screen position (inverse of `image_rect`).
    pub fn screen_to_image(&self, p: Pos2, pane: Rect, img_w: f32, img_h: f32) -> [f32; 2] {
        let r = self.image_rect(pane, img_w, img_h);
        [(p.x - r.min.x) / r.width() * img_w, (p.y - r.min.y) / r.height() * img_h]
    }
}

/// Zoom factor for a scroll amount (points): one typical wheel notch (~50 pt) = ~12 %.
pub fn scroll_to_factor(scroll_y: f32) -> f32 {
    (scroll_y * 0.0023).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANE: fn() -> Rect = || Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 500.0));
    const W: f32 = 1920.0;
    const H: f32 = 1080.0;

    #[test]
    fn fit_is_letterboxed_and_centred() {
        let v = ViewTransform::default();
        let r = v.image_rect(PANE(), W, H);
        assert!((r.width() - 800.0).abs() < 1e-3 && (r.height() - 450.0).abs() < 1e-3);
        assert_eq!(r.center(), PANE().center());
        assert!(!v.is_zoomed());
    }

    #[test]
    fn anchor_pixel_stays_under_the_cursor_when_zooming_in_and_out() {
        let pane = PANE();
        let mut v = ViewTransform::default();
        let cursor = pos2(300.0, 200.0);
        let anchor = v.screen_to_image(cursor, pane, W, H);
        for step in [1.2f32, 1.5, 2.0, 1.3] {
            v.zoom_at(cursor, step, pane, W, H);
            let now = v.screen_to_image(cursor, pane, W, H);
            assert!((now[0] - anchor[0]).abs() < 0.05 && (now[1] - anchor[1]).abs() < 0.05, "zoom in {step}: {now:?} vs {anchor:?}");
        }
        assert!(v.zoom > 4.0);
        // zoom back out (the clamp may bite near fit, so stay above it)
        for step in [1.0 / 1.3, 1.0 / 2.0] {
            v.zoom_at(cursor, step, pane, W, H);
            let now = v.screen_to_image(cursor, pane, W, H);
            assert!((now[0] - anchor[0]).abs() < 0.05 && (now[1] - anchor[1]).abs() < 0.05, "zoom out: {now:?}");
        }
    }

    #[test]
    fn zoom_is_clamped_between_fit_and_32x() {
        let pane = PANE();
        let mut v = ViewTransform::default();
        v.zoom_at(pane.center(), 0.1, pane, W, H);
        assert_eq!(v.zoom, 1.0, "cannot zoom out past fit");
        v.zoom_at(pane.center(), 1e6, pane, W, H);
        let max = ViewTransform::max_zoom(pane, W, H);
        assert_eq!(v.zoom, max);
        let scale = v.image_rect(pane, W, H).width() / W;
        assert!((scale - MAX_SCALE).abs() < 1e-3, "32 screen points per image pixel at the limit, got {scale}");
        // a tiny image that is already >32x at fit can't zoom at all
        let mut t = ViewTransform::default();
        t.zoom_at(pane.center(), 10.0, pane, 10.0, 10.0);
        assert_eq!(t.zoom, 1.0);
        // nonsense factors are ignored
        t.zoom_at(pane.center(), f32::NAN, pane, W, H);
        assert_eq!(t.zoom, 1.0);
    }

    #[test]
    fn pan_cannot_drag_the_image_away() {
        let pane = PANE();
        let mut v = ViewTransform::default();
        // at fit nothing can be panned along the letterboxed axis, and none along the exactly fitting one
        v.pan_by(vec2(500.0, 500.0), pane, W, H);
        assert_eq!(v.pan, Vec2::ZERO);
        v.zoom_at(pane.center(), 4.0, pane, W, H);
        v.pan_by(vec2(1e6, 1e6), pane, W, H);
        let r = v.image_rect(pane, W, H);
        assert!(r.min.x <= pane.min.x + 1e-3 && r.min.y <= pane.min.y + 1e-3, "image still covers the pane's top-left");
        assert!((r.min.x - pane.min.x).abs() < 1e-3 && (r.min.y - pane.min.y).abs() < 1e-3, "dragged to the limit, edge meets edge");
        v.pan_by(vec2(-1e6, -1e6), pane, W, H);
        let r = v.image_rect(pane, W, H);
        assert!((r.max.x - pane.max.x).abs() < 1e-3 && (r.max.y - pane.max.y).abs() < 1e-3);
        // image always covers the pane while zoomed
        assert!(r.contains_rect(pane) || (r.min.x <= pane.min.x && r.max.x >= pane.max.x && r.min.y <= pane.min.y && r.max.y >= pane.max.y));
    }

    #[test]
    fn zoom_out_to_fit_recentres_and_reset_restores_fit() {
        let pane = PANE();
        let mut v = ViewTransform::default();
        v.zoom_at(pos2(150.0, 80.0), 8.0, pane, W, H);
        v.pan_by(vec2(-30.0, 20.0), pane, W, H);
        assert!(v.is_zoomed());
        v.zoom_at(pos2(150.0, 80.0), 1e-3, pane, W, H);
        assert_eq!(v, ViewTransform::default(), "zooming out to fit centres the image again");
        v.zoom_at(pane.center(), 3.0, pane, W, H);
        v.reset();
        assert_eq!(v, ViewTransform::default());
    }

    #[test]
    fn works_with_portrait_images_and_cursor_in_the_letterbox() {
        let pane = PANE();
        let (w, h) = (500.0, 1000.0);
        let mut v = ViewTransform::default();
        let cursor = pos2(120.0, 300.0); // in the left letterbox bar
        v.zoom_at(cursor, 2.0, pane, w, h);
        assert!(v.zoom == 2.0);
        let r = v.image_rect(pane, w, h);
        assert!(r.contains_rect(Rect::from_min_size(pane.center() - vec2(1.0, 1.0), vec2(2.0, 2.0))));
    }

    #[test]
    fn screen_to_native_mapping_under_zoom_and_pan() {
        let pane = PANE();
        let mut v = ViewTransform::default();
        v.zoom_at(pos2(500.0, 300.0), 6.0, pane, W, H);
        v.pan_by(vec2(-120.0, 40.0), pane, W, H);
        let r = v.image_rect(pane, W, H);
        // choose a native region, project it to the screen, then recover it with the capture mapping
        let c = v.screen_to_image(pane.center(), pane, W, H);
        let want = crate::shots::CropRect { x: c[0] as u32 - 45, y: c[1] as u32 - 28, w: 90, h: 57 };
        let sx = r.width() / W;
        let sel = Rect::from_min_max(
            pos2(r.min.x + want.x as f32 * sx, r.min.y + want.y as f32 * sx),
            pos2(r.min.x + (want.x + want.w) as f32 * sx, r.min.y + (want.y + want.h) as f32 * sx),
        );
        // the region must actually be visible for this to be a realistic selection
        assert!(pane.contains_rect(sel), "{sel:?} not inside {pane:?}");
        let got = crate::shots::crop_from_screen_rect(r, W as u32, H as u32, sel).unwrap();
        assert_eq!(got, want);
        // pointer -> native coordinate agrees
        let p = v.screen_to_image(sel.center(), pane, W, H);
        assert!((p[0] - (want.x as f32 + want.w as f32 / 2.0)).abs() < 0.01);
    }

    #[test]
    fn scroll_factor_is_symmetric_and_smooth() {
        assert!((scroll_to_factor(50.0) * scroll_to_factor(-50.0) - 1.0).abs() < 1e-6);
        assert!(scroll_to_factor(50.0) > 1.1 && scroll_to_factor(50.0) < 1.15);
        assert_eq!(scroll_to_factor(0.0), 1.0);
    }
}
