//! Annotation editor state and the editing commands. Commands operate on `AppState` so the GUI
//! and the headless tests use exactly the same code paths.

use crate::annotations::{next_id, pick, Annotation, History, Kind, Rgba};
use crate::app::{AppState, FocusMode};
use std::collections::HashMap;

/// What the annotation tools currently edit: a screenshot (index into `AppState::shots`) or a paused video frame
/// (its exact frame number). Both are `Vec<Annotation>` with the same tools, undo/redo and rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditTarget {
    Shot(usize),
    VideoFrame(usize),
}

impl From<usize> for EditTarget {
    fn from(i: usize) -> Self {
        EditTarget::Shot(i)
    }
}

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
    /// Undo/redo of video-frame annotations, per exact frame number.
    pub frame_histories: HashMap<usize, History>,
    pub focus_text: bool,
    /// (screenshot id, time of last change) of unsaved edits.
    pub dirty: Option<(String, f64)>,
    /// (frame, time of last change) of unsaved video-frame edits.
    pub dirty_frame: Option<(usize, f64)>,
    // ---- inline text editing on the canvas ----
    /// The text annotation being edited in place on the canvas.
    pub inline_edit: Option<u32>,
    /// It was just placed (empty): committing it empty discards it and its undo step.
    pub inline_edit_is_new: bool,
    /// Ask the in-place TextEdit for keyboard focus on the next frame it can get it.
    pub inline_edit_focus: bool,
    pub inline_target: Option<EditTarget>,
    /// Text when the edit started (an unchanged edit leaves no undo step).
    pub inline_orig: String,
    /// Screen rectangle of the in-place editor in the last frame (clicks outside it commit).
    pub inline_rect: Option<egui::Rect>,
    /// Last observed video-frame target (selection is dropped when it changes). `None` = not observed yet.
    pub last_video_frame: Option<Option<usize>>,
    /// The tool that was active before a paused video frame took over (Text is the default there); put back when the
    /// video frame is left, so screenshot annotation behaves exactly as before.
    pub saved_shot_tool: Option<Tool>,
    /// The user picked a tool while the video was still playing: keep it when the paused frame becomes the target.
    pub keep_tool_on_enter: bool,
    /// Text tool on a video frame: a press landed on this text; if it turns out to be a click (no drag) the text is edited.
    pub click_edit: Option<u32>,
    /// What the right-click menu that is open refers to (set when the right button went down on the canvas).
    pub ctx_hit: Option<CtxHit>,
}

/// The right-click menu target: the annotation under the pointer (if any) and where the pointer was, in image pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CtxHit {
    pub target: EditTarget,
    pub id: Option<u32>,
    pub at: [f32; 2],
}

impl Editor {
    /// Tool policy for video-frame annotation (see docs/V03_FEATURES.md): Text is the default tool on a paused frame and
    /// after finishing something with Esc; a tool picked explicitly stays while the same frame is annotated; the tool
    /// goes back to Text when another frame becomes the target or when the frame is left and entered again. Leaving
    /// the video frame restores the tool the screenshot editor had. `prev`/`cur` = video frame that was / is the target.
    pub fn on_video_target_change(&mut self, prev: Option<usize>, cur: Option<usize>) {
        match (prev, cur) {
            (a, b) if a == b => {}
            (None, Some(_)) => {
                if self.keep_tool_on_enter {
                    self.keep_tool_on_enter = false;
                    self.saved_shot_tool = Some(Tool::Select);
                } else {
                    self.saved_shot_tool = Some(self.tool);
                    self.tool = Tool::Text;
                }
            }
            (Some(_), Some(_)) => {
                self.keep_tool_on_enter = false;
                self.tool = Tool::Text;
            }
            (Some(_), None) => {
                if let Some(t) = self.saved_shot_tool.take() {
                    self.tool = t;
                }
            }
            (None, None) => {}
        }
    }

    /// Tool after Esc: Text on a video frame, Select on a screenshot.
    pub fn default_tool_for(target: Option<EditTarget>) -> Tool {
        if matches!(target, Some(EditTarget::VideoFrame(_))) { Tool::Text } else { Tool::Select }
    }
}

/// Name used in the design note.
pub type EditorState = Editor;

impl Default for Editor {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            color: crate::annotations::DEFAULT_COLOR,
            width: 4.0,
            text_size: 28.0,
            selected: None,
            draft: None,
            drag: None,
            drag_snapshotted: false,
            histories: HashMap::new(),
            frame_histories: HashMap::new(),
            focus_text: false,
            dirty: None,
            dirty_frame: None,
            inline_edit: None,
            inline_edit_is_new: false,
            inline_edit_focus: false,
            inline_target: None,
            inline_orig: String::new(),
            inline_rect: None,
            last_video_frame: None,
            saved_shot_tool: None,
            keep_tool_on_enter: false,
            click_edit: None,
            ctx_hit: None,
        }
    }
}

impl AppState {
    /// Pixel size of the frame currently shown.
    pub fn video_dims(&self) -> Option<(u32, u32)> {
        self.player.as_ref()?.shown.as_ref().map(|f| (f.width, f.height))
    }

    /// Exact index of the frame currently shown (what annotations attach to).
    pub fn video_frame_index(&self) -> Option<usize> {
        let p = self.player.as_ref()?;
        if !p.ready() {
            return None;
        }
        p.shown.as_ref().map(|f| f.index)
    }

    /// Video frame target; `require_paused = false` is used to enable the tool buttons while playing.
    pub fn video_target(&self, require_paused: bool) -> Option<EditTarget> {
        if self.fullscreen || self.capture != crate::state_shots::CaptureState::Idle {
            return None;
        }
        let p = self.player.as_ref()?;
        if p.error.is_some() || (require_paused && p.is_playing()) {
            return None;
        }
        self.video_frame_index().map(EditTarget::VideoFrame)
    }

    /// What the annotation tools edit right now: the open screenshot in Screenshot mode, the paused video frame in
    /// Video and Video + screenshot mode, nothing in the tile grid / while playing / while capturing.
    pub fn edit_target(&self) -> Option<EditTarget> {
        match self.focus_mode {
            FocusMode::ScreenshotOnly => self.selected.filter(|&i| i < self.shots.len()).map(EditTarget::Shot),
            FocusMode::VideoOnly | FocusMode::VideoAndShot => self.video_target(true),
            FocusMode::TileGrid => None,
        }
    }

    /// Like `edit_target`, but a playing video still counts (the tools panel stays usable; picking a tool pauses).
    pub fn tool_target(&self) -> Option<EditTarget> {
        match self.focus_mode {
            FocusMode::VideoOnly | FocusMode::VideoAndShot => self.video_target(false),
            _ => self.edit_target(),
        }
    }

    /// Pick an annotation tool. While the video plays this pauses it, so the frame can be annotated right away.
    pub fn select_tool(&mut self, tool: Tool) {
        self.editor.tool = tool;
        self.auto_return.cancel();
        if matches!(self.tool_target(), Some(EditTarget::VideoFrame(_))) {
            if let Some(p) = self.player.as_mut() {
                if p.is_playing() {
                    self.editor.keep_tool_on_enter = true; // the pick survives the pause
                }
                p.pause();
            }
        }
    }

    /// Shorter side (px) of the target - the reference length of all relative sizes.
    pub fn short_of(&self, t: impl Into<EditTarget>) -> f32 {
        match t.into() {
            EditTarget::Shot(i) => {
                let c = self.shots[i].meta.crop;
                crate::annotations::short_side(c.w, c.h)
            }
            EditTarget::VideoFrame(_) => {
                let (w, h) = self.video_dims().unwrap_or((1920, 1080));
                crate::annotations::short_side(w, h)
            }
        }
    }

    /// The annotations of a target (empty for a video frame without any).
    pub fn anns_of(&self, t: impl Into<EditTarget>) -> &[Annotation] {
        match t.into() {
            EditTarget::Shot(i) => &self.shots[i].meta.annotations,
            EditTarget::VideoFrame(f) => self.frame_annotations.get(&f).map(|v| v.as_slice()).unwrap_or(&[]),
        }
    }

    pub fn anns_mut(&mut self, t: impl Into<EditTarget>) -> &mut Vec<Annotation> {
        match t.into() {
            EditTarget::Shot(i) => &mut self.shots[i].meta.annotations,
            EditTarget::VideoFrame(f) => self.frame_annotations.entry(f).or_default(),
        }
    }

    fn history_mut(&mut self, t: EditTarget) -> &mut History {
        match t {
            EditTarget::Shot(i) => {
                let id = self.shots[i].meta.id.clone();
                self.editor.histories.entry(id).or_default()
            }
            EditTarget::VideoFrame(f) => self.editor.frame_histories.entry(f).or_default(),
        }
    }

    fn history(&self, t: EditTarget) -> Option<&History> {
        match t {
            EditTarget::Shot(i) => self.editor.histories.get(&self.shots[i].meta.id),
            EditTarget::VideoFrame(f) => self.editor.frame_histories.get(&f),
        }
    }

    /// Record the current state as an undo step (call before mutating).
    pub fn edit_snapshot(&mut self, t: impl Into<EditTarget>) {
        let t = t.into();
        let before = self.anns_of(t).to_vec();
        self.history_mut(t).record(&before);
        self.auto_return.cancel();
    }

    pub fn edit_snapshot_coalesced(&mut self, t: impl Into<EditTarget>, key: &str) {
        let t = t.into();
        let before = self.anns_of(t).to_vec();
        let now = self.now;
        self.history_mut(t).record_coalesced(key, &before, now);
        self.auto_return.cancel();
    }

    /// Annotation being created right now (shape draft / empty new text): it does not count towards a frame's
    /// auto "Annotation N" flag until it is finished.
    fn pending_id(&self) -> Option<u32> {
        self.editor.draft.or(if self.editor.inline_edit_is_new { self.editor.inline_edit } else { None })
    }

    fn mid_gesture(&self) -> bool {
        self.editor.drag.is_some() || self.editor.draft.is_some() || self.editor.inline_edit.is_some()
    }

    /// Mark the annotations of `t` changed: re-render and schedule a save. For a video frame the auto-flag follows
    /// the annotation count and `framestep.json` is written right away (deferred while a drag / typing is going on).
    pub fn touch(&mut self, t: impl Into<EditTarget>) {
        let t = t.into();
        self.auto_return.cancel();
        match t {
            EditTarget::Shot(i) => {
                self.shots[i].rev += 1;
                self.editor.dirty = Some((self.shots[i].meta.id.clone(), self.now));
            }
            EditTarget::VideoFrame(f) => {
                self.frame_rev += 1;
                if self.frame_annotations.get(&f).map(|v| v.is_empty()).unwrap_or(false) {
                    self.frame_annotations.remove(&f);
                }
                let pending = self.pending_id();
                let count = self.anns_of(t).iter().filter(|a| Some(a.id) != pending).count();
                let time = self.frame_time(f);
                self.flags.on_frame_annotations_changed(f, count, time);
                self.editor.dirty_frame = Some((f, self.now));
                if !self.mid_gesture() {
                    self.flush_dirty();
                }
            }
        }
    }

    /// Write unsaved annotation edits to disk now.
    pub fn flush_dirty(&mut self) {
        if let Some((id, _)) = self.editor.dirty.take() {
            if let Some(index) = self.shots.iter().position(|s| s.meta.id == id) {
                if let Some(pr) = &self.project {
                    let result = pr.save_shot(&self.shots[index].meta);
                    self.note_shot_write(index, result.is_ok());
                    if let Err(err) = result {
                        let m = format!("Cannot save annotations: {err}");
                        self.toast(m);
                    }
                }
            }
        }
        if self.editor.dirty_frame.take().is_some() {
            self.persist_project_data();
        }
    }

    pub fn flush_dirty_if_idle(&mut self, now: f64) {
        if self.editor.drag.is_some() || self.editor.draft.is_some() {
            return;
        }
        let due = |t: f64| now - t > 0.4;
        if matches!(&self.editor.dirty, Some((_, t)) if due(*t)) || matches!(&self.editor.dirty_frame, Some((_, t)) if due(*t)) {
            self.flush_dirty();
        }
    }

    pub fn selected_ann_index(&self, t: impl Into<EditTarget>) -> Option<usize> {
        let id = self.editor.selected?;
        self.anns_of(t).iter().position(|a| a.id == id)
    }

    /// Add a finished annotation (one undo step) and select it.
    pub fn add_annotation(&mut self, t: impl Into<EditTarget>, kind: Kind) -> u32 {
        let t = t.into();
        self.edit_snapshot(t);
        let id = next_id(self.anns_of(t));
        let ann = Annotation::new(id, kind, self.editor.color, crate::annotations::stroke_frac(self.editor.width));
        self.anns_mut(t).push(ann);
        self.editor.selected = Some(id);
        self.touch(t);
        id
    }

    /// Start a shape being drawn: like `add_annotation`, but the new annotation is a draft (excluded from a frame's
    /// auto-flag count until it is finished) from its very first `touch`.
    pub fn add_draft(&mut self, t: impl Into<EditTarget>, kind: Kind) -> u32 {
        let t = t.into();
        self.edit_snapshot(t);
        let id = next_id(self.anns_of(t));
        let ann = Annotation::new(id, kind, self.editor.color, crate::annotations::stroke_frac(self.editor.width));
        self.anns_mut(t).push(ann);
        self.editor.selected = Some(id);
        self.editor.draft = Some(id);
        self.touch(t);
        id
    }

    /// Delete the selected annotation. The stamp is hidden instead of deleted (it can be shown
    /// again from the tools panel).
    pub fn delete_selected(&mut self, t: impl Into<EditTarget>) -> bool {
        let t = t.into();
        let Some(i) = self.selected_ann_index(t) else { return false };
        self.edit_snapshot(t);
        if self.anns_of(t)[i].role == crate::annotations::Role::Stamp {
            self.anns_mut(t)[i].visible = false;
        } else {
            self.anns_mut(t).remove(i);
            self.editor.selected = None;
        }
        self.touch(t);
        true
    }

    pub fn undo(&mut self, t: impl Into<EditTarget>) -> bool {
        let t = t.into();
        let cur = self.anns_of(t).to_vec();
        let Some(prev) = self.history_mut(t).undo(&cur) else { return false };
        *self.anns_mut(t) = prev;
        self.after_history(t);
        true
    }

    pub fn redo(&mut self, t: impl Into<EditTarget>) -> bool {
        let t = t.into();
        let cur = self.anns_of(t).to_vec();
        let Some(next) = self.history_mut(t).redo(&cur) else { return false };
        *self.anns_mut(t) = next;
        self.after_history(t);
        true
    }

    fn after_history(&mut self, t: EditTarget) {
        if self.selected_ann_index(t).is_none() {
            self.editor.selected = None;
        }
        if let Some(id) = self.editor.inline_edit {
            if !self.anns_of(t).iter().any(|a| a.id == id) {
                self.cancel_inline_edit();
            }
        }
        self.touch(t);
    }

    /// Drop the undo step recorded for an edit that was abandoned (e.g. an accidental click).
    pub fn undo_discard(&mut self, t: impl Into<EditTarget>) {
        let t = t.into();
        self.history_mut(t).drop_last();
        self.touch(t);
    }

    pub fn can_undo(&self, t: impl Into<EditTarget>) -> bool {
        self.history(t.into()).map(|h| h.can_undo()).unwrap_or(false)
    }
    pub fn can_redo(&self, t: impl Into<EditTarget>) -> bool {
        self.history(t.into()).map(|h| h.can_redo()).unwrap_or(false)
    }

    /// Select the topmost annotation at image point `p`.
    pub fn select_at(&mut self, t: impl Into<EditTarget>, p: [f32; 2], tol: f32) -> Option<usize> {
        let t = t.into();
        let short = self.short_of(t);
        let i = pick(self.anns_of(t), p, tol, short);
        self.editor.selected = i.map(|i| self.anns_of(t)[i].id);
        i
    }

    /// Change the colour / width / text of the selected annotation (coalesced undo step).
    pub fn set_selected(&mut self, t: impl Into<EditTarget>, key: &str, f: impl FnOnce(&mut Annotation)) {
        let t = t.into();
        let Some(i) = self.selected_ann_index(t) else { return };
        self.edit_snapshot_coalesced(t, key);
        f(&mut self.anns_mut(t)[i]);
        self.touch(t);
    }

    // ------------------------------------------------------------------------------------------------
    // inline text editing
    // ------------------------------------------------------------------------------------------------

    fn text_of(&self, t: EditTarget, id: u32) -> Option<String> {
        self.anns_of(t).iter().find(|a| a.id == id).and_then(|a| match &a.kind {
            Kind::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
    }

    /// Re-render a target without marking it modified.
    fn bump(&mut self, t: EditTarget) {
        match t {
            EditTarget::Shot(i) => self.shots[i].rev += 1,
            EditTarget::VideoFrame(_) => self.frame_rev += 1,
        }
    }

    /// Start editing text annotation `id` in place (also the stamp). One undo step covers the whole edit.
    pub fn begin_inline_edit(&mut self, t: impl Into<EditTarget>, id: u32) -> bool {
        let t = t.into();
        let Some(text) = self.text_of(t, id) else { return false };
        if self.anns_of(t).iter().any(|a| a.id == id && !a.visible) {
            return false;
        }
        self.commit_inline_edit();
        self.edit_snapshot(t);
        let ed = &mut self.editor;
        ed.inline_edit = Some(id);
        ed.inline_edit_is_new = false;
        ed.inline_edit_focus = true;
        ed.inline_target = Some(t);
        ed.inline_orig = text;
        ed.inline_rect = None;
        ed.selected = Some(id);
        self.bump(t);
        true
    }

    /// Place a new, empty text annotation at image point `pos` and start editing it in place. Committing it
    /// empty removes it again together with its undo step.
    pub fn begin_inline_new(&mut self, t: impl Into<EditTarget>, pos: [f32; 2]) -> u32 {
        let t = t.into();
        self.commit_inline_edit();
        let size = crate::annotations::text_frac(self.editor.text_size);
        self.edit_snapshot(t);
        let id = next_id(self.anns_of(t));
        let ann = Annotation::new(id, Kind::Text { pos, text: String::new(), size, bg: None }, self.editor.color, crate::annotations::stroke_frac(self.editor.width));
        self.anns_mut(t).push(ann);
        let ed = &mut self.editor;
        ed.selected = Some(id);
        ed.inline_edit = Some(id);
        ed.inline_edit_is_new = true;
        ed.inline_edit_focus = true;
        ed.inline_target = Some(t);
        ed.inline_orig = String::new();
        ed.inline_rect = None;
        self.touch(t);
        id
    }

    /// Replace the text of the annotation being edited in place (no extra undo step).
    pub fn set_inline_text(&mut self, text: &str) {
        let (Some(id), Some(t)) = (self.editor.inline_edit, self.editor.inline_target) else { return };
        if let Some(a) = self.anns_mut(t).iter_mut().find(|a| a.id == id) {
            if let Kind::Text { text: old, .. } = &mut a.kind {
                if old != text {
                    *old = text.to_string();
                    self.touch(t);
                }
            }
        }
    }

    fn clear_inline(&mut self) {
        let ed = &mut self.editor;
        ed.inline_edit = None;
        ed.inline_edit_is_new = false;
        ed.inline_edit_focus = false;
        ed.inline_target = None;
        ed.inline_rect = None;
        ed.inline_orig.clear();
    }

    /// Finish the in-place edit. A new text that is still empty/whitespace is removed together with its undo step;
    /// an edit that changed nothing leaves no undo step. Returns true if an edit was active.
    pub fn commit_inline_edit(&mut self) -> bool {
        let (Some(id), Some(t)) = (self.editor.inline_edit, self.editor.inline_target) else {
            self.clear_inline();
            return false;
        };
        let is_new = self.editor.inline_edit_is_new;
        let orig = std::mem::take(&mut self.editor.inline_orig);
        self.clear_inline();
        let in_range = match t {
            EditTarget::Shot(i) => i < self.shots.len(),
            EditTarget::VideoFrame(_) => true,
        };
        if !in_range {
            return true;
        }
        let Some(text) = self.text_of(t, id) else {
            self.touch(t);
            return true;
        };
        if is_new && text.trim().is_empty() {
            self.anns_mut(t).retain(|a| a.id != id);
            if self.editor.selected == Some(id) {
                self.editor.selected = None;
            }
            self.undo_discard(t);
        } else {
            if !is_new && text == orig {
                self.history_mut(t).drop_last();
            }
            self.touch(t);
        }
        true
    }

    /// Abandon the in-place edit state without touching the annotations (the annotation no longer exists).
    fn cancel_inline_edit(&mut self) {
        self.clear_inline();
    }

    /// Enter on a selected text annotation (and no text widget has focus): edit it in place.
    pub fn enter_inline_on_selected(&mut self) -> bool {
        let Some(t) = self.edit_target() else { return false };
        let Some(i) = self.selected_ann_index(t) else { return false };
        let a = &self.anns_of(t)[i];
        if !matches!(a.kind, Kind::Text { .. }) {
            return false;
        }
        let id = a.id;
        self.begin_inline_edit(t, id)
    }

    /// Per-frame housekeeping of the editing target: an in-place edit ends when its target is no longer what is being
    /// edited (other frame / screenshot / mode, playback), and the selection is dropped when the video frame changes.
    pub fn sync_edit_target(&mut self) {
        let cur = self.edit_target();
        if let Some(it) = self.editor.inline_target {
            if cur != Some(it) {
                self.commit_inline_edit();
            }
        }
        let frame = match cur {
            Some(EditTarget::VideoFrame(f)) => Some(f),
            _ => None,
        };
        let prev = self.editor.last_video_frame.flatten();
        if matches!(self.editor.last_video_frame, Some(p) if p != frame) {
            self.editor.selected = None;
            self.editor.drag = None;
            self.editor.drag_snapshotted = false;
        }
        self.editor.on_video_target_change(prev, frame);
        self.editor.last_video_frame = Some(frame);
    }
}
