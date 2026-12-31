//! Annotation commands used by the right-click menu and the "copy from previous flag" action (no UI code, so they can
//! be tested headless): hit-testing without selecting, delete, duplicate, copy/paste, and copying a whole frame's
//! annotations onto the next frame.

use crate::annotations::{next_id, pick, Annotation, Pt, Role};
use crate::app::AppState;
use crate::editor::EditTarget;

impl AppState {
    /// Id of the topmost visible annotation under image point `p` of target `t` (nothing is selected or changed).
    pub fn hit_annotation(&self, t: impl Into<EditTarget>, p: Pt, tol: f32) -> Option<u32> {
        let t = t.into();
        pick(self.anns_of(t), p, tol, self.short_of(t)).map(|i| self.anns_of(t)[i].id)
    }

    /// Delete annotation `id` (one undo step). A v0.2 shot's stamp object is hidden instead of deleted.
    pub fn delete_annotation(&mut self, t: impl Into<EditTarget>, id: u32) -> bool {
        let t = t.into();
        let Some(i) = self.anns_of(t).iter().position(|a| a.id == id) else { return false };
        self.commit_inline_edit();
        let Some(i) = self.anns_of(t).iter().position(|a| a.id == id).or(Some(i)) else { return false };
        self.edit_snapshot(t);
        if self.anns_of(t)[i].role == Role::Stamp {
            self.anns_mut(t)[i].visible = false;
        } else {
            self.anns_mut(t).remove(i);
        }
        if self.editor.selected == Some(id) {
            self.editor.selected = None;
        }
        self.touch(t);
        true
    }

    /// Duplicate annotation `id`: an independent copy with a fresh id, nudged down-right by 3 % of the shorter side so
    /// it is visible, selected afterwards (one undo step). Returns the new id.
    pub fn duplicate_annotation(&mut self, t: impl Into<EditTarget>, id: u32) -> Option<u32> {
        let t = t.into();
        let src = self.anns_of(t).iter().find(|a| a.id == id)?.clone();
        self.commit_inline_edit();
        self.edit_snapshot(t);
        let short = self.short_of(t);
        let mut copy = src;
        copy.id = next_id(self.anns_of(t));
        copy.role = Role::Normal;
        copy.visible = true;
        copy.translate([short * 0.03, short * 0.03]);
        let new_id = copy.id;
        self.anns_mut(t).push(copy);
        self.editor.selected = Some(new_id);
        self.touch(t);
        Some(new_id)
    }

    /// Put annotation `id` on the internal clipboard (pasted with `paste_annotations`).
    pub fn copy_annotation(&mut self, t: impl Into<EditTarget>, id: u32) -> bool {
        let t = t.into();
        match self.anns_of(t).iter().find(|a| a.id == id) {
            Some(a) => {
                self.annotation_clipboard = vec![a.clone()];
                true
            }
            None => false,
        }
    }

    /// Paste the clipboard onto `t` (one undo step), centred on `at` (image pixels) or nudged like a duplicate when `at`
    /// is `None`. Annotations get fresh ids. Returns how many were pasted.
    pub fn paste_annotations(&mut self, t: impl Into<EditTarget>, at: Option<Pt>) -> usize {
        let t = t.into();
        if self.annotation_clipboard.is_empty() {
            return 0;
        }
        self.commit_inline_edit();
        self.edit_snapshot(t);
        let short = self.short_of(t);
        let clip = self.annotation_clipboard.clone();
        // the clipboard's bounding box centre goes to `at`
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for a in &clip {
            let b = a.bounds(short);
            (x0, y0, x1, y1) = (x0.min(b[0]), y0.min(b[1]), x1.max(b[2]), y1.max(b[3]));
        }
        let d = match at {
            Some(p) => [p[0] - (x0 + x1) / 2.0, p[1] - (y0 + y1) / 2.0],
            None => [short * 0.03, short * 0.03],
        };
        let mut id = next_id(self.anns_of(t));
        for mut a in clip {
            a.id = id;
            a.role = Role::Normal;
            a.visible = true;
            a.translate(d);
            self.anns_mut(t).push(a);
            self.editor.selected = Some(id);
            id += 1;
        }
        self.touch(t);
        self.annotation_clipboard.len()
    }

    // ---------------------------------------------------------------------------------------- copy from previous flag

    /// The frame whose annotations "copy from previous flag" would copy onto `frame`: the nearest EARLIER frame that has
    /// at least one annotation. Every annotated frame carries a flag (the automatic "Annotation N" flag, or a manual one),
    /// so this is "the nearest earlier flag that holds annotations": a flag without annotations is skipped and the search
    /// goes further back.
    pub fn prev_annotated_frame(&self, frame: usize) -> Option<usize> {
        self.frame_annotations.range(..frame).rev().find(|(_, v)| !v.is_empty()).map(|(f, _)| *f)
    }

    /// Copy EVERY annotation of the nearest earlier annotated frame (see `prev_annotated_frame`) onto the paused frame
    /// that is the annotation target, with fresh ids so each copy can be dragged and edited on its own. One undo step
    /// removes the whole batch; the frame gets its automatic "Annotation N" flag like after any annotation. Annotations
    /// that are already on the frame stay. Returns (source frame, number of annotations copied).
    pub fn copy_prev_annotations(&mut self) -> Result<(usize, usize), String> {
        let Some(EditTarget::VideoFrame(f)) = self.video_target(true) else {
            return Err("Pause the video on a frame first".into());
        };
        let Some(src) = self.prev_annotated_frame(f) else {
            return Err("No earlier frame has annotations to copy".into());
        };
        let t = EditTarget::VideoFrame(f);
        self.commit_inline_edit();
        let copies: Vec<Annotation> = self.frame_annotations.get(&src).cloned().unwrap_or_default();
        self.edit_snapshot(t);
        let mut id = next_id(self.anns_of(t));
        let n = copies.len();
        for mut a in copies {
            a.id = id;
            a.role = Role::Normal;
            self.anns_mut(t).push(a);
            id += 1;
        }
        self.editor.selected = None;
        self.touch(t);
        self.flush_dirty();
        let msg = format!("Copied {n} annotation{} from frame {src}", if n == 1 { "" } else { "s" });
        self.toast(msg);
        Ok((src, n))
    }

    /// Is "copy from previous flag" possible right now (a paused frame target and an earlier annotated frame)?
    pub fn can_copy_prev_annotations(&self) -> Option<usize> {
        match self.video_target(true) {
            Some(EditTarget::VideoFrame(f)) => self.prev_annotated_frame(f),
            _ => None,
        }
    }
}
