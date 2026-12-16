//! Pure geometry of a video tile in the folder browser, so it can be tested without a window.
//!
//! Side by side (thumbnail left, text right) when the tile is wide enough, otherwise the text is
//! stacked under the thumbnail. Every text row is exactly one line high (the painter elides the
//! text with "…"), so rows can never overlap whatever the name length or panel width.

use egui::{pos2, vec2, Rect};

pub const PAD: f32 = 6.0;
pub const GAP: f32 = 6.0;
pub const ROW_H: f32 = 16.0;
pub const ROWS: usize = 3; // name, info, size / error
/// Thumbnail box (16:9). Never smaller than MIN_THUMB_W wide.
pub const THUMB_W: f32 = 120.0;
pub const MIN_THUMB_W: f32 = 72.0;
pub const MAX_STACKED_THUMB_W: f32 = 200.0;
/// Minimum text width beside the thumbnail before we stack instead.
pub const MIN_SIDE_TEXT_W: f32 = 96.0;

#[derive(Debug, Clone, PartialEq)]
pub struct TileGeom {
    pub stacked: bool,
    pub size: egui::Vec2,
    pub thumb: Rect,
    pub rows: [Rect; ROWS],
}

/// Geometry relative to the tile's top-left corner for a tile `width` px wide.
pub fn tile_geom(width: f32) -> TileGeom {
    let inner = (width - 2.0 * PAD).max(1.0);
    let side_by_side = inner >= THUMB_W + GAP + MIN_SIDE_TEXT_W;
    if side_by_side {
        let th = vec2(THUMB_W, THUMB_W * 9.0 / 16.0);
        let thumb = Rect::from_min_size(pos2(PAD, PAD), th);
        let tx = PAD + th.x + GAP;
        let tw = (width - PAD - tx).max(1.0);
        let text_h = ROW_H * ROWS as f32;
        // centre the text block vertically against the thumbnail (never above the padding)
        let ty = PAD + ((th.y - text_h) / 2.0).max(0.0);
        let rows = std::array::from_fn(|i| Rect::from_min_size(pos2(tx, ty + i as f32 * ROW_H), vec2(tw, ROW_H)));
        let h = PAD * 2.0 + th.y.max(text_h);
        TileGeom { stacked: false, size: vec2(width, h), thumb, rows }
    } else {
        let tw = inner.clamp(MIN_THUMB_W, MAX_STACKED_THUMB_W);
        let th = vec2(tw, tw * 9.0 / 16.0);
        // centre the thumbnail if the tile is wider than it
        let tx = PAD + ((inner - tw) / 2.0).max(0.0);
        let thumb = Rect::from_min_size(pos2(tx, PAD), th);
        let ty = PAD + th.y + GAP;
        let text_w = inner.max(1.0);
        let rows = std::array::from_fn(|i| Rect::from_min_size(pos2(PAD, ty + i as f32 * ROW_H), vec2(text_w, ROW_H)));
        let h = ty + ROW_H * ROWS as f32 + PAD;
        TileGeom { stacked: true, size: vec2(width, h), thumb, rows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_overlaps_and_fits_for_all_widths() {
        for w in (40..=900).step_by(3) {
            let w = w as f32;
            let g = tile_geom(w);
            let whole = Rect::from_min_size(pos2(0.0, 0.0), g.size);
            assert!(g.size.y >= PAD * 2.0);
            for (i, r) in g.rows.iter().enumerate() {
                assert!((r.height() - ROW_H).abs() < 1e-3, "w={w}: row {i} must be one line high");
                assert!(r.width() >= 1.0);
                assert!(!r.intersects(g.thumb.shrink(0.01)), "w={w}: row {i} overlaps thumbnail");
                if i > 0 {
                    assert!(r.top() >= g.rows[i - 1].bottom() - 1e-3, "w={w}: rows overlap");
                }
                assert!(r.bottom() <= g.size.y + 1e-3, "w={w}: row {i} outside tile");
                if w >= 2.0 * PAD + 10.0 {
                    assert!(r.right() <= w + 1e-3, "w={w}: row {i} wider than the tile");
                }
            }
            assert!(whole.contains_rect(g.thumb) || w < 2.0 * PAD + MIN_THUMB_W, "w={w}: thumbnail outside tile");
        }
    }

    #[test]
    fn thumbnail_keeps_16_9_and_minimum_size() {
        for w in (40..=900).step_by(5) {
            let g = tile_geom(w as f32);
            assert!(g.thumb.width() >= MIN_THUMB_W - 1e-3, "w={w}");
            assert!((g.thumb.width() / g.thumb.height() - 16.0 / 9.0).abs() < 1e-3, "w={w}");
        }
    }

    #[test]
    fn stacks_when_narrow_and_sits_beside_when_wide() {
        let t = 2.0 * PAD + THUMB_W + GAP + MIN_SIDE_TEXT_W;
        let narrow = tile_geom(t - 1.0);
        assert!(narrow.stacked);
        assert!(narrow.rows[0].top() >= narrow.thumb.bottom(), "stacked text is under the thumbnail");
        let wide = tile_geom(t);
        assert!(!wide.stacked);
        assert!(wide.rows[0].left() >= wide.thumb.right(), "side text is right of the thumbnail");
        assert!(wide.rows[0].width() >= MIN_SIDE_TEXT_W - 1e-3);
        // the default panel minimum (~175) must use the stacked layout and still be sane
        let g = tile_geom(175.0);
        assert!(g.stacked && g.thumb.width() >= 150.0);
    }
}
