//! Annotation vector model. Coordinates are in screenshot (image) pixels. Everything here is
//! serde-serialisable so annotations stay editable after saving. Pure logic (hit testing, handles,
//! history) lives here so it can be unit-tested without a window.

use serde::{Deserialize, Serialize};

pub type Pt = [f32; 2];
pub type Rgba = [u8; 4];

// ---- sizes are relative to the crop -------------------------------------------------------
// `Annotation::width` and the text `size` are stored as a FRACTION of the crop's SHORTER side
// (format version 2), so an annotation looks the same relative to the picture on any crop size.
// The UI works with a unitless "size" (1..=20) that maps linearly to the fraction.
/// Stroke fraction per unit of the stroke slider: size 4 -> 1.4 % of the shorter side.
pub const STROKE_UNIT: f32 = 0.0035;
/// Text fraction per unit of the text-size slider: size 3 -> 3 % of the shorter side.
pub const TEXT_UNIT: f32 = 0.01;
pub const SIZE_MIN: f32 = 1.0;
pub const SIZE_MAX: f32 = 20.0;
pub const DEFAULT_STROKE_SIZE: f32 = 4.0;
pub const DEFAULT_TEXT_SIZE: f32 = 3.0;
/// Default colour of new text and shapes (since v0.3.0): neon green #39FF14. It reads on deep and mid blue water and on dark
/// and mid grey skin (contrast 6.4 / 2.9 / 6.1 / 1.9 against #1B4F72, #2E86C1, #4A4F55, #9AA0A6) and its hue is the one
/// furthest from the blue of the water. The old default was red `[255, 40, 40]`.
pub const DEFAULT_COLOR: Rgba = [0x39, 0xFF, 0x14, 255];
/// Quick colour swatches of the tools panel (first = the default).
pub const SWATCHES: [(&str, Rgba); 8] = [
    ("Green", DEFAULT_COLOR),
    ("White", [255, 255, 255, 255]),
    ("Black", [0, 0, 0, 255]),
    ("Yellow", [255, 235, 0, 255]),
    ("Red", [255, 40, 40, 255]),
    ("Orange", [255, 140, 0, 255]),
    ("Cyan", [0, 220, 255, 255]),
    ("Magenta", [255, 0, 200, 255]),
];
/// Version of the annotation/shot JSON format that uses fractions.
pub const FORMAT_VERSION: u32 = 2;

pub fn stroke_frac(size: f32) -> f32 {
    size * STROKE_UNIT
}
pub fn stroke_size(frac: f32) -> f32 {
    frac / STROKE_UNIT
}
pub fn text_frac(size: f32) -> f32 {
    size * TEXT_UNIT
}
pub fn text_size_units(frac: f32) -> f32 {
    frac / TEXT_UNIT
}
/// Shorter side of an image in pixels (the reference length for all relative sizes).
pub fn short_side(w: u32, h: u32) -> f32 {
    w.min(h).max(1) as f32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    Normal,
    /// The "<file>  5m32s  frame25" label. Editable/movable/hideable like any text object.
    Stamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    /// Rectangle given by two opposite corners (any order).
    Rect { a: Pt, b: Pt },
    /// Ellipse inscribed in the rectangle given by two opposite corners.
    Ellipse { a: Pt, b: Pt },
    Arrow { from: Pt, to: Pt },
    Line { from: Pt, to: Pt },
    Freehand { points: Vec<Pt> },
    /// Text with top-left at `pos`; optional background box.
    Text {
        pos: Pt,
        text: String,
        /// Font size as a fraction of the crop's shorter side (0 = default).
        #[serde(default)]
        size: f32,
        bg: Option<Rgba>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: u32,
    #[serde(default)]
    pub role: Role,
    #[serde(default = "yes")]
    pub visible: bool,
    /// Stroke colour (text colour for text).
    pub color: Rgba,
    /// Stroke width as a fraction of the crop's shorter side (unused for text).
    /// 0 (missing in an old file) means "default".
    #[serde(default)]
    pub width: f32,
    #[serde(flatten)]
    pub kind: Kind,
}

fn yes() -> bool {
    true
}

impl Annotation {
    /// Fill in defaults for values missing from old/partial files.
    pub fn normalize(&mut self) {
        if !(self.width > 0.0) {
            self.width = stroke_frac(DEFAULT_STROKE_SIZE);
        }
        if let Kind::Text { size, .. } = &mut self.kind {
            if !(*size > 0.0) {
                *size = text_frac(DEFAULT_TEXT_SIZE);
            }
        }
    }

    /// Convert a version-1 annotation (absolute pixels) to fractions of `short` (the crop's shorter side in px).
    pub fn migrate_from_px(&mut self, short: f32) {
        let short = short.max(1.0);
        if self.width > 0.0 {
            self.width /= short;
        }
        if let Kind::Text { size, .. } = &mut self.kind {
            if *size > 0.0 {
                *size /= short;
            }
        }
        self.normalize();
    }
}

impl Annotation {
    pub fn new(id: u32, kind: Kind, color: Rgba, width: f32) -> Self {
        Self { id, role: Role::Normal, visible: true, color, width, kind }
    }

    /// `size` is the font size as a fraction of the crop's shorter side.
    pub fn new_stamp(id: u32, text: String, pos: Pt, size: f32, color: Rgba, bg: Option<Rgba>) -> Self {
        Self { id, role: Role::Stamp, visible: true, color, width: stroke_frac(DEFAULT_STROKE_SIZE), kind: Kind::Text { pos, text, size, bg } }
    }

    pub fn label(&self) -> String {
        let base = match &self.kind {
            Kind::Rect { .. } => "Rectangle".to_string(),
            Kind::Ellipse { .. } => "Ellipse".into(),
            Kind::Arrow { .. } => "Arrow".into(),
            Kind::Line { .. } => "Line".into(),
            Kind::Freehand { .. } => "Freehand".into(),
            Kind::Text { text, .. } => {
                let t: String = text.chars().take(18).collect();
                format!("Text \"{}\"", t.replace('\n', " "))
            }
        };
        if self.role == Role::Stamp { format!("Stamp - {base}") } else { base }
    }

    /// Axis-aligned bounds `[x0, y0, x1, y1]` (without stroke width).
    pub fn bounds(&self, short: f32) -> [f32; 4] {
        match &self.kind {
            Kind::Rect { a, b } | Kind::Ellipse { a, b } | Kind::Arrow { from: a, to: b } | Kind::Line { from: a, to: b } => {
                [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
            }
            Kind::Freehand { points } => {
                let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
                for p in points {
                    r = [r[0].min(p[0]), r[1].min(p[1]), r[2].max(p[0]), r[3].max(p[1])];
                }
                if points.is_empty() { [0.0; 4] } else { r }
            }
            Kind::Text { pos, text, size, bg } => {
                let [x, y, w, h] = crate::render::text_bounds(*pos, text, *size * short, bg.is_some());
                [x, y, x + w, y + h]
            }
        }
    }

    /// Does a click at `p` select this annotation? `tol` is the pick tolerance in image pixels.
    /// Shapes are hollow, so rectangles/ellipses are picked by their outline, text by its box.
    pub fn hit(&self, p: Pt, tol: f32, short: f32) -> bool {
        let t = tol + self.width * short * 0.5;
        match &self.kind {
            Kind::Rect { a, b } => {
                let [x0, y0, x1, y1] = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
                let inside_outer = p[0] >= x0 - t && p[0] <= x1 + t && p[1] >= y0 - t && p[1] <= y1 + t;
                let inside_inner = p[0] > x0 + t && p[0] < x1 - t && p[1] > y0 + t && p[1] < y1 - t;
                inside_outer && !inside_inner
            }
            Kind::Ellipse { a, b } => {
                let c = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                let (rx, ry) = (((a[0] - b[0]).abs() * 0.5).max(0.5), ((a[1] - b[1]).abs() * 0.5).max(0.5));
                let nx = (p[0] - c[0]) / rx;
                let ny = (p[1] - c[1]) / ry;
                let d = ((nx * nx + ny * ny).sqrt() - 1.0).abs() * rx.min(ry);
                d <= t
            }
            Kind::Arrow { from, to } | Kind::Line { from, to } => dist_to_segment(p, *from, *to) <= t,
            Kind::Freehand { points } => match points.len() {
                0 => false,
                1 => dist(p, points[0]) <= t,
                _ => points.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) <= t),
            },
            Kind::Text { .. } => {
                let [x0, y0, x1, y1] = self.bounds(short);
                p[0] >= x0 - tol && p[0] <= x1 + tol && p[1] >= y0 - tol && p[1] <= y1 + tol
            }
        }
    }

    /// Resize handles in image coordinates.
    pub fn handles(&self, short: f32) -> Vec<Pt> {
        match &self.kind {
            Kind::Rect { a, b } | Kind::Ellipse { a, b } => vec![*a, [b[0], a[1]], *b, [a[0], b[1]]],
            Kind::Arrow { from, to } | Kind::Line { from, to } => vec![*from, *to],
            Kind::Text { .. } => {
                let [_, _, x1, y1] = self.bounds(short);
                vec![[x1, y1]]
            }
            Kind::Freehand { .. } => vec![],
        }
    }

    /// Drag handle `i` (as numbered by [`handles`]) to `p`.
    pub fn move_handle(&mut self, i: usize, p: Pt, short: f32) {
        match &mut self.kind {
            Kind::Rect { a, b } | Kind::Ellipse { a, b } => match i {
                0 => *a = p,
                1 => {
                    b[0] = p[0];
                    a[1] = p[1];
                }
                2 => *b = p,
                3 => {
                    a[0] = p[0];
                    b[1] = p[1];
                }
                _ => {}
            },
            Kind::Arrow { from, to } | Kind::Line { from, to } => match i {
                0 => *from = p,
                1 => *to = p,
                _ => {}
            },
            Kind::Text { pos, text, size, bg } => {
                // Scale the font so the box's bottom edge follows the pointer.
                let px = *size * short;
                let [_, y, _, h] = crate::render::text_bounds(*pos, text, px, bg.is_some());
                let ratio = h / px.max(1.0);
                *size = (((p[1] - y) / ratio.max(0.1)) / short).clamp(0.01, 0.4);
            }
            Kind::Freehand { .. } => {}
        }
    }

    pub fn translate(&mut self, d: Pt) {
        let mv = |q: &mut Pt| {
            q[0] += d[0];
            q[1] += d[1];
        };
        match &mut self.kind {
            Kind::Rect { a, b } | Kind::Ellipse { a, b } => {
                mv(a);
                mv(b);
            }
            Kind::Arrow { from, to } | Kind::Line { from, to } => {
                mv(from);
                mv(to);
            }
            Kind::Freehand { points } => points.iter_mut().for_each(mv),
            Kind::Text { pos, .. } => mv(pos),
        }
    }
}

pub fn dist(a: Pt, b: Pt) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

pub fn dist_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-9 {
        return dist(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
    dist(p, [a[0] + t * dx, a[1] + t * dy])
}

/// The two wing end points of an arrow head at `to`; `width_px` is the stroke width in pixels, the head scales with it.
pub fn arrow_head(from: Pt, to: Pt, width_px: f32) -> [Pt; 2] {
    let len = (width_px * 4.5).max(1.0);
    let ang = (from[1] - to[1]).atan2(from[0] - to[0]);
    let spread = 0.45f32;
    let w = |a: f32| [to[0] + len * a.cos(), to[1] + len * a.sin()];
    [w(ang + spread), w(ang - spread)]
}

pub fn next_id(anns: &[Annotation]) -> u32 {
    anns.iter().map(|a| a.id).max().unwrap_or(0) + 1
}

/// Topmost visible annotation under `p` (later = on top).
pub fn pick(anns: &[Annotation], p: Pt, tol: f32, short: f32) -> Option<usize> {
    anns.iter().enumerate().rev().find(|(_, a)| a.visible && a.hit(p, tol, short)).map(|(i, _)| i)
}

/// Snapshot-based undo/redo of the annotation list.
#[derive(Debug, Default, Clone)]
pub struct History {
    undo: Vec<Vec<Annotation>>,
    redo: Vec<Vec<Annotation>>,
    last_key: Option<(String, f64)>,
}

impl History {
    /// Remember `before` as an undo step (call *before* mutating). Clears the redo stack.
    pub fn record(&mut self, before: &[Annotation]) {
        self.undo.push(before.to_vec());
        self.redo.clear();
        self.last_key = None;
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
    }

    /// Like `record`, but merges consecutive calls with the same `key` within 0.8 s (typing,
    /// dragging a slider) into a single undo step.
    pub fn record_coalesced(&mut self, key: &str, before: &[Annotation], now: f64) {
        if let Some((k, t)) = &self.last_key {
            if k == key && now - *t < 0.8 {
                self.last_key = Some((key.to_string(), now));
                return;
            }
        }
        self.record(before);
        self.last_key = Some((key.to_string(), now));
    }

    /// Forget the most recent undo step without applying it.
    pub fn drop_last(&mut self) {
        self.undo.pop();
    }

    pub fn undo(&mut self, current: &[Annotation]) -> Option<Vec<Annotation>> {
        let prev = self.undo.pop()?;
        self.redo.push(current.to_vec());
        self.last_key = None;
        Some(prev)
    }

    pub fn redo(&mut self, current: &[Annotation]) -> Option<Vec<Annotation>> {
        let next = self.redo.pop()?;
        self.undo.push(current.to_vec());
        self.last_key = None;
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All geometry literals in these tests are written in pixels of a 100 px-short-side crop.
    const S: f32 = 100.0;
    fn anp(id: u32, kind: Kind, color: Rgba, width_px: f32) -> Annotation {
        let kind = match kind {
            Kind::Text { pos, text, size, bg } => Kind::Text { pos, text, size: size / S, bg },
            k => k,
        };
        Annotation::new(id, kind, color, width_px / S)
    }

    fn rect(id: u32, a: Pt, b: Pt) -> Annotation {
        anp(id, Kind::Rect { a, b }, [255, 0, 0, 255], 4.0)
    }

    fn all_kinds() -> Vec<Annotation> {
        vec![
            rect(1, [10.0, 20.0], [110.0, 90.0]),
            anp(2, Kind::Ellipse { a: [5.0, 5.0], b: [50.0, 30.0] }, [0, 255, 0, 200], 2.5),
            anp(3, Kind::Arrow { from: [0.0, 0.0], to: [40.0, 40.0] }, [0, 0, 255, 255], 3.0),
            anp(4, Kind::Line { from: [1.0, 2.0], to: [3.0, 4.0] }, [1, 2, 3, 4], 1.0),
            anp(5, Kind::Freehand { points: vec![[1.0, 1.0], [2.0, 3.0], [8.5, 9.25]] }, [9, 9, 9, 255], 6.0),
            anp(6, Kind::Text { pos: [3.0, 4.0], text: "hello\nworld".into(), size: 18.0, bg: Some([0, 0, 0, 128]) }, [255, 255, 255, 255], 1.0),
            Annotation::new_stamp(7, "clip  5m32s  frame25".into(), [6.0, 6.0], 0.14, [255, 255, 255, 255], None),
        ]
    }

    #[test]
    fn serde_round_trip_all_kinds() {
        let anns = all_kinds();
        let json = serde_json::to_string_pretty(&anns).unwrap();
        let back: Vec<Annotation> = serde_json::from_str(&json).unwrap();
        assert_eq!(anns, back);
        // human-readable tagged format
        assert!(json.contains("\"type\": \"rect\"") && json.contains("\"role\": \"stamp\""));
    }

    #[test]
    fn serde_defaults_for_missing_fields() {
        let a: Annotation = serde_json::from_str(r#"{"id":1,"color":[1,2,3,255],"width":2.0,"type":"line","from":[0,0],"to":[5,5]}"#).unwrap();
        assert!(a.visible);
        assert_eq!(a.role, Role::Normal);
    }

    #[test]
    fn hit_rect_outline_only() {
        let r = rect(1, [10.0, 20.0], [110.0, 90.0]);
        assert!(r.hit([10.0, 50.0], 3.0, S)); // on left edge
        assert!(r.hit([60.0, 90.0], 3.0, S)); // bottom edge
        assert!(r.hit([60.0, 92.0], 3.0, S)); // within stroke + tol
        assert!(!r.hit([60.0, 55.0], 3.0, S)); // hollow inside
        assert!(!r.hit([200.0, 55.0], 3.0, S)); // far outside
    }

    #[test]
    fn hit_ellipse_line_arrow_freehand_text() {
        let e = anp(1, Kind::Ellipse { a: [0.0, 0.0], b: [100.0, 50.0] }, [0; 4], 2.0);
        assert!(e.hit([100.0, 25.0], 2.0, S)); // right extreme
        assert!(e.hit([50.0, 0.0], 2.0, S)); // top extreme
        assert!(!e.hit([50.0, 25.0], 2.0, S)); // centre
        let l = anp(2, Kind::Line { from: [0.0, 0.0], to: [100.0, 0.0] }, [0; 4], 2.0);
        assert!(l.hit([50.0, 2.5], 2.0, S));
        assert!(!l.hit([50.0, 10.0], 2.0, S));
        assert!(!l.hit([120.0, 0.0], 2.0, S)); // beyond the end
        let f = anp(3, Kind::Freehand { points: vec![[0.0, 0.0], [10.0, 10.0], [20.0, 0.0]] }, [0; 4], 2.0);
        assert!(f.hit([15.0, 5.0], 2.0, S));
        assert!(!f.hit([10.0, 0.0], 2.0, S));
        let t = anp(4, Kind::Text { pos: [10.0, 10.0], text: "abc".into(), size: 20.0, bg: None }, [0; 4], 1.0);
        let b = t.bounds(S);
        assert!(t.hit([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], 1.0, S));
        assert!(!t.hit([b[2] + 30.0, b[1]], 1.0, S));
    }

    #[test]
    fn pick_returns_topmost_visible() {
        let mut anns = vec![rect(1, [0.0, 0.0], [100.0, 100.0]), rect(2, [0.0, 0.0], [100.0, 100.0])];
        assert_eq!(pick(&anns, [0.0, 50.0], 3.0, S), Some(1));
        anns[1].visible = false;
        assert_eq!(pick(&anns, [0.0, 50.0], 3.0, S), Some(0));
        assert_eq!(pick(&anns, [50.0, 50.0], 3.0, S), None);
    }

    #[test]
    fn handles_resize_and_translate() {
        let mut r = rect(1, [10.0, 20.0], [110.0, 90.0]);
        assert_eq!(r.handles(S).len(), 4);
        r.move_handle(2, [200.0, 150.0], S);
        assert_eq!(r.kind, Kind::Rect { a: [10.0, 20.0], b: [200.0, 150.0] });
        r.move_handle(1, [220.0, 5.0], S); // top-right: x of b, y of a
        assert_eq!(r.kind, Kind::Rect { a: [10.0, 5.0], b: [220.0, 150.0] });
        r.translate([5.0, -5.0]);
        assert_eq!(r.kind, Kind::Rect { a: [15.0, 0.0], b: [225.0, 145.0] });
        let mut l = anp(2, Kind::Arrow { from: [0.0, 0.0], to: [10.0, 10.0] }, [0; 4], 2.0);
        l.move_handle(0, [-5.0, 3.0], S);
        assert_eq!(l.kind, Kind::Arrow { from: [-5.0, 3.0], to: [10.0, 10.0] });
        let mut f = anp(3, Kind::Freehand { points: vec![[0.0, 0.0], [1.0, 1.0]] }, [0; 4], 2.0);
        f.translate([2.0, 3.0]);
        assert_eq!(f.kind, Kind::Freehand { points: vec![[2.0, 3.0], [3.0, 4.0]] });
        assert!(f.handles(S).is_empty());
        let mut t = anp(4, Kind::Text { pos: [0.0, 0.0], text: "x".into(), size: 20.0, bg: None }, [0; 4], 1.0);
        let before = t.bounds(S)[3];
        t.move_handle(0, [50.0, before * 1.5], S);
        match t.kind { Kind::Text { size, .. } => assert!((size - 0.3).abs() < 0.01, "size {size}"), _ => unreachable!() }
    }

    #[test]
    fn history_undo_redo() {
        let mut h = History::default();
        let mut anns: Vec<Annotation> = vec![];
        h.record(&anns);
        anns.push(rect(1, [0.0; 2], [5.0; 2]));
        h.record(&anns);
        anns.push(rect(2, [0.0; 2], [6.0; 2]));
        assert!(h.can_undo() && !h.can_redo());
        anns = h.undo(&anns).unwrap();
        assert_eq!(anns.len(), 1);
        anns = h.undo(&anns).unwrap();
        assert!(anns.is_empty());
        assert!(h.undo(&anns).is_none());
        anns = h.redo(&anns).unwrap();
        assert_eq!(anns.len(), 1);
        anns = h.redo(&anns).unwrap();
        assert_eq!(anns.len(), 2);
        assert!(h.redo(&anns).is_none());
        // a new edit after undo clears redo
        anns = h.undo(&anns).unwrap();
        h.record(&anns);
        assert!(!h.can_redo());
    }

    #[test]
    fn history_coalesces_rapid_edits() {
        let mut h = History::default();
        let mut anns = vec![rect(1, [0.0; 2], [5.0; 2])];
        for i in 0..10 {
            h.record_coalesced("color", &anns, 1.0 + i as f64 * 0.05);
            anns[0].width += 1.0;
        }
        // one undo reverts all ten changes
        let back = h.undo(&anns).unwrap();
        assert_eq!(back[0].width, 0.04);
        assert!(!h.can_undo());
        // a pause starts a new step
        h.record_coalesced("color", &back, 10.0);
        h.record_coalesced("color", &back, 12.0);
        assert!(h.can_undo());
        let _ = h.undo(&back);
        assert!(h.can_undo());
    }

    #[test]
    fn arrow_head_points_back_along_the_line() {
        let [w1, w2] = arrow_head([0.0, 0.0], [100.0, 0.0], 3.0);
        assert!(w1[0] < 100.0 && w2[0] < 100.0);
        assert!((w1[1] + w2[1]).abs() < 1e-3); // symmetric about the line
    }
}
