//! Multi-selection of screenshot tiles (pure logic, keyed by shot id so it survives rescans and re-ordering).
//!
//! Plain click opens the screenshot (and becomes the anchor), Ctrl-click toggles one tile without opening,
//! Shift-click selects the range from the anchor without opening, Ctrl+A selects everything.

use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TileSelection {
    set: BTreeSet<String>,
    anchor: Option<String>,
}

/// What a click on a tile means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileClick {
    /// Plain click: open the screenshot (the multi-selection is cleared).
    Open,
    /// Ctrl- or Shift-click: only the selection changed.
    Selected,
}

impl TileSelection {
    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }
    pub fn len(&self) -> usize {
        self.set.len()
    }
    pub fn contains(&self, id: &str) -> bool {
        self.set.contains(id)
    }
    pub fn anchor(&self) -> Option<&str> {
        self.anchor.as_deref()
    }
    /// Clears the selection (the anchor is kept: Shift-click after Esc still has a starting point).
    pub fn clear(&mut self) {
        self.set.clear();
    }

    /// Selected ids in display order (`order` = ids of all tiles as shown); ids that are no longer shown are dropped.
    pub fn ordered(&self, order: &[String]) -> Vec<String> {
        order.iter().filter(|id| self.set.contains(*id)).cloned().collect()
    }

    /// Apply a click on tile `id`. `order` = ids of all tiles in display order.
    pub fn click(&mut self, order: &[String], id: &str, ctrl: bool, shift: bool) -> TileClick {
        if shift {
            let anchor = self.anchor.clone().filter(|a| order.contains(a)).unwrap_or_else(|| id.to_string());
            let (a, b) = (order.iter().position(|x| *x == anchor), order.iter().position(|x| x == id));
            if let (Some(a), Some(b)) = (a, b) {
                let (lo, hi) = (a.min(b), a.max(b));
                if !ctrl {
                    self.set.clear();
                }
                self.set.extend(order[lo..=hi].iter().cloned());
                self.anchor = Some(anchor);
            }
            return TileClick::Selected;
        }
        if ctrl {
            if !self.set.remove(id) {
                self.set.insert(id.to_string());
            }
            self.anchor = Some(id.to_string());
            return TileClick::Selected;
        }
        self.set.clear();
        self.anchor = Some(id.to_string());
        TileClick::Open
    }

    /// Right-click: a tile outside the selection becomes the selection (nothing opens); one inside keeps it.
    pub fn right_click(&mut self, id: &str) {
        if !self.set.contains(id) {
            self.set.clear();
            self.set.insert(id.to_string());
            self.anchor = Some(id.to_string());
        }
    }

    pub fn select_all(&mut self, order: &[String]) {
        self.set = order.iter().cloned().collect();
        if self.anchor.is_none() {
            self.anchor = order.first().cloned();
        }
    }

    /// Forget ids that no longer exist.
    pub fn retain_existing(&mut self, order: &[String]) {
        self.set.retain(|id| order.contains(id));
        if matches!(&self.anchor, Some(a) if !order.contains(a)) {
            self.anchor = None;
        }
    }

    /// A shot was renamed (its id changed).
    pub fn rename_id(&mut self, old: &str, new: &str) {
        if self.set.remove(old) {
            self.set.insert(new.to_string());
        }
        if self.anchor.as_deref() == Some(old) {
            self.anchor = Some(new.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("s{i}")).collect()
    }

    #[test]
    fn plain_click_opens_and_sets_anchor() {
        let o = ids(5);
        let mut t = TileSelection::default();
        t.select_all(&o);
        assert_eq!(t.click(&o, "s2", false, false), TileClick::Open);
        assert!(t.is_empty());
        assert_eq!(t.anchor(), Some("s2"));
    }

    #[test]
    fn ctrl_click_toggles_without_opening() {
        let o = ids(5);
        let mut t = TileSelection::default();
        assert_eq!(t.click(&o, "s1", true, false), TileClick::Selected);
        assert_eq!(t.click(&o, "s3", true, false), TileClick::Selected);
        assert_eq!(t.ordered(&o), vec!["s1", "s3"]);
        t.click(&o, "s1", true, false);
        assert_eq!(t.ordered(&o), vec!["s3"]);
        assert_eq!(t.anchor(), Some("s1"));
    }

    #[test]
    fn shift_click_selects_range_from_anchor_in_either_direction() {
        let o = ids(6);
        let mut t = TileSelection::default();
        t.click(&o, "s1", false, false); // anchor (opens)
        assert_eq!(t.click(&o, "s4", false, true), TileClick::Selected);
        assert_eq!(t.ordered(&o), vec!["s1", "s2", "s3", "s4"]);
        // a new shift-click replaces the range, anchor stays
        t.click(&o, "s0", false, true);
        assert_eq!(t.ordered(&o), vec!["s0", "s1"]);
        // ctrl+shift extends
        t.click(&o, "s5", true, true);
        assert_eq!(t.ordered(&o), vec!["s0", "s1", "s2", "s3", "s4", "s5"]);
    }

    #[test]
    fn shift_click_without_anchor_selects_just_that_tile() {
        let o = ids(4);
        let mut t = TileSelection::default();
        t.click(&o, "s2", false, true);
        assert_eq!(t.ordered(&o), vec!["s2"]);
    }

    #[test]
    fn select_all_clear_and_cleanup() {
        let o = ids(4);
        let mut t = TileSelection::default();
        t.select_all(&o);
        assert_eq!(t.len(), 4);
        t.clear();
        assert!(t.is_empty());
        t.select_all(&o);
        t.retain_existing(&o[..2].to_vec());
        assert_eq!(t.len(), 2);
        t.rename_id("s0", "new name");
        assert!(t.contains("new name") && !t.contains("s0"));
    }

    #[test]
    fn right_click_keeps_a_selection_it_is_part_of() {
        let o = ids(4);
        let mut t = TileSelection::default();
        t.click(&o, "s0", true, false);
        t.click(&o, "s1", true, false);
        t.right_click("s1");
        assert_eq!(t.len(), 2);
        t.right_click("s3");
        assert_eq!(t.ordered(&o), vec!["s3"]);
    }
}
