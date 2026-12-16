//! Annotation editor state and the editing commands. Commands operate on `AppState` so the GUI
//! and the headless tests use exactly the same code paths.

use crate::annotations::{next_id, pick, Annotation, History, Kind, Rgba};
use crate::app::AppState;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Select,
    Rect,
    Ellipse,
    Arrow,
    Line,
    Freehand,
    Text,
}

impl Tool {
    pub const ALL: [Tool; 7] = [Tool::Select, Tool::Rect, Tool::Ellipse, Tool::Arrow, Tool::Line, Tool::Freehand, Tool::Text];
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select / move",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Arrow => "Arrow",
            Tool::Line => "Line",
            Tool::Freehand => "Freehand",
            Tool::Text => "Text",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragOp {
    Move,
    Handle(usize),
}

pub struct Editor {
    pub tool: Tool,
    pub color: Rgba,
    pub width: f32,
    pub text_size: f32,
    pub selected: Option<u32>,
    /// Annotation currently being drawn with a shape tool (lives in the list while dragging).
    pub draft: Option<u32>,
    pub drag: Option<DragOp>,
    pub drag_snapshotted: bool,
    pub histories: HashMap<String, History>,
    pub focus_text: bool,
    /// (screenshot id, time of last change) of unsaved edits.
    pub dirty: Option<(String, f64)>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            color: [255, 40, 40, 255],
            width: 4.0,
            text_size: 28.0,
            selected: None,
            draft: None,
            drag: None,
            drag_snapshotted: false,
            histories: HashMap::new(),
            focus_text: false,
            dirty: None,
        }
    }
}

impl AppState {
    /// Shorter side (px) of screenshot `idx` - the reference length of all relative sizes.
    pub fn short_of(&self, idx: usize) -> f32 {
        let c = self.shots[idx].meta.crop;
        crate::annotations::short_side(c.w, c.h)
    }

    fn anns(&self, idx: usize) -> &Vec<Annotation> {
        &self.shots[idx].meta.annotations
    }

    /// Record the current state as an undo step (call before mutating).
    pub fn edit_snapshot(&mut self, idx: usize) {
        let id = self.shots[idx].meta.id.clone();
        let before = self.shots[idx].meta.annotations.clone();
        self.editor.histories.entry(id).or_default().record(&before);
        self.auto_return.cancel();
    }

    pub fn edit_snapshot_coalesced(&mut self, idx: usize, key: &str) {
        let id = self.shots[idx].meta.id.clone();
        let before = self.shots[idx].meta.annotations.clone();
        let now = self.now;
        self.editor.histories.entry(id).or_default().record_coalesced(key, &before, now);
        self.auto_return.cancel();
    }

    /// Mark the annotations of `idx` changed: re-render and schedule a save.
    pub fn touch(&mut self, idx: usize) {
        self.shots[idx].rev += 1;
        self.editor.dirty = Some((self.shots[idx].meta.id.clone(), self.now));
        self.auto_return.cancel();
    }

    /// Write unsaved annotation edits to `.framestep` now.
    pub fn flush_dirty(&mut self) {
        if let Some((id, _)) = self.editor.dirty.take() {
            if let (Some(pr), Some(e)) = (&self.project, self.shots.iter().find(|s| s.meta.id == id)) {
                if let Err(err) = pr.save_shot_meta(&e.meta) {
                    let m = format!("Cannot save annotations: {err}");
                    self.toast(m);
                }
            }
        }
    }

    pub fn flush_dirty_if_idle(&mut self, now: f64) {
        if matches!(&self.editor.dirty, Some((_, t)) if now - *t > 0.4) && self.editor.drag.is_none() && self.editor.draft.is_none() {
            self.flush_dirty();
        }
    }

    pub fn selected_ann_index(&self, idx: usize) -> Option<usize> {
        let id = self.editor.selected?;
        self.anns(idx).iter().position(|a| a.id == id)
    }

    /// Add a finished annotation (one undo step) and select it.
    pub fn add_annotation(&mut self, idx: usize, kind: Kind) -> u32 {
        self.edit_snapshot(idx);
        let id = next_id(self.anns(idx));
        let ann = Annotation::new(id, kind, self.editor.color, crate::annotations::stroke_frac(self.editor.width));
        self.shots[idx].meta.annotations.push(ann);
        self.editor.selected = Some(id);
        self.touch(idx);
        id
    }

    /// Delete the selected annotation. The stamp is hidden instead of deleted (it can be shown
    /// again from the tools panel).
    pub fn delete_selected(&mut self, idx: usize) -> bool {
        let Some(i) = self.selected_ann_index(idx) else { return false };
        self.edit_snapshot(idx);
        if self.shots[idx].meta.annotations[i].role == crate::annotations::Role::Stamp {
            self.shots[idx].meta.annotations[i].visible = false;
        } else {
            self.shots[idx].meta.annotations.remove(i);
            self.editor.selected = None;
        }
        self.touch(idx);
        true
    }

    pub fn undo(&mut self, idx: usize) -> bool {
        let id = self.shots[idx].meta.id.clone();
        let cur = self.shots[idx].meta.annotations.clone();
        let Some(prev) = self.editor.histories.get_mut(&id).and_then(|h| h.undo(&cur)) else { return false };
        self.shots[idx].meta.annotations = prev;
        self.after_history(idx);
        true
    }

    pub fn redo(&mut self, idx: usize) -> bool {
        let id = self.shots[idx].meta.id.clone();
        let cur = self.shots[idx].meta.annotations.clone();
        let Some(next) = self.editor.histories.get_mut(&id).and_then(|h| h.redo(&cur)) else { return false };
        self.shots[idx].meta.annotations = next;
        self.after_history(idx);
        true
    }

    fn after_history(&mut self, idx: usize) {
        if self.selected_ann_index(idx).is_none() {
            self.editor.selected = None;
        }
        self.touch(idx);
    }

    /// Drop the undo step recorded for an edit that was abandoned (e.g. an accidental click).
    pub fn undo_discard(&mut self, idx: usize) {
        let id = self.shots[idx].meta.id.clone();
        if let Some(h) = self.editor.histories.get_mut(&id) {
            h.drop_last();
        }
        self.touch(idx);
    }

    pub fn can_undo(&self, idx: usize) -> bool {
        self.editor.histories.get(&self.shots[idx].meta.id).map(|h| h.can_undo()).unwrap_or(false)
    }
    pub fn can_redo(&self, idx: usize) -> bool {
        self.editor.histories.get(&self.shots[idx].meta.id).map(|h| h.can_redo()).unwrap_or(false)
    }

    /// Select the topmost annotation at image point `p`.
    pub fn select_at(&mut self, idx: usize, p: [f32; 2], tol: f32) -> Option<usize> {
        let short = self.short_of(idx);
        let i = pick(self.anns(idx), p, tol, short);
        self.editor.selected = i.map(|i| self.anns(idx)[i].id);
        i
    }

    /// Change the colour / width / text of the selected annotation (coalesced undo step).
    pub fn set_selected(&mut self, idx: usize, key: &str, f: impl FnOnce(&mut Annotation)) {
        let Some(i) = self.selected_ann_index(idx) else { return };
        self.edit_snapshot_coalesced(idx, key);
        f(&mut self.shots[idx].meta.annotations[i]);
        self.touch(idx);
    }
}
