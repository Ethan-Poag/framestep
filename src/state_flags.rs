//! Flag behaviour of `AppState`: add / edit / delete / navigate, persisted in `.framestep`.

use crate::app::AppState;
use crate::flags::{Flags, VideoData};

impl AppState {
    /// Load the flags of the open video (called when a video is opened).
    pub fn load_flags(&mut self) {
        self.flags = Flags::default();
        self.flag_editing = None;
        let (Some(p), Some(pr)) = (self.player.as_ref(), self.project.as_ref()) else { return };
        if pr.is_project_layout() {
            if let Some(d) = pr.load_project_data() {
                self.flags = Flags::from_vec_with_counter(d.flags, d.next_annotation_flag);
                self.saved_frame_count = d.frame_count;
            }
        } else if let Some(vd) = pr.load_video_data(&p.file_name) {
            self.flags = Flags::from_vec(vd.flags);
            self.saved_frame_count = vd.frame_count;
        } else {
            self.saved_frame_count = 0;
        }
    }

    /// Once the index is known: warn if the video differs from when the flags were saved.
    pub fn check_flags_against_video(&mut self) {
        let n = self.player.as_ref().map(|p| p.frame_count()).unwrap_or(0);
        if n > 0 && self.saved_frame_count > 0 && self.saved_frame_count != n && !self.flags.items.is_empty() {
            self.toast(format!("This video has {n} frames but its flags were saved for {} - flags may be misplaced", self.saved_frame_count));
        }
        self.saved_frame_count = if n > 0 { n } else { self.saved_frame_count };
    }

    /// Write the flags of the open video (legacy folders: `.framestep/videos/<file>.json`; projects: `framestep.json`).
    /// `None` when there is nothing to write to (no video / no project), else the file written and the outcome.
    pub(crate) fn write_flags(&self) -> Option<(std::path::PathBuf, std::io::Result<()>)> {
        let (p, pr) = (self.player.as_ref()?, self.project.as_ref()?);
        if pr.is_project_layout() {
            return self.write_project_data();
        }
        let vd = VideoData { version: 1, file: p.file_name.clone(), frame_count: p.frame_count().max(self.saved_frame_count), flags: self.flags.items.clone() };
        Some((pr.video_json(&vd.file), pr.save_video_data(&vd)))
    }

    fn save_flags(&mut self) {
        if let Some((path, Err(e))) = self.write_flags() {
            let m = format!("Cannot save {}: {e}", file_label(&path));
            self.toast(m);
        }
    }

    /// Write `framestep.json` of a v0.2 project: flags, the auto-flag counter and all video-frame annotations
    /// (an annotation still being created - empty new text / shape draft - is left out). No-op for legacy folders.
    pub fn persist_project_data(&mut self) {
        if let Some((path, Err(e))) = self.write_project_data() {
            let m = format!("Cannot save {}: {e}", file_label(&path));
            self.toast(m);
        }
    }

    /// The writing half of `persist_project_data`: `None` for legacy folders / no video, else the file and the outcome.
    pub(crate) fn write_project_data(&self) -> Option<(std::path::PathBuf, std::io::Result<()>)> {
        let (p, pr) = (self.player.as_ref()?, self.project.as_ref()?);
        if !pr.is_project_layout() {
            return None;
        }
        let mut d = pr.load_project_data().unwrap_or_else(|| crate::project::ProjectData::new(&p.file_name));
        d.frame_count = p.frame_count().max(self.saved_frame_count);
        d.flags = self.flags.items.clone();
        d.next_annotation_flag = self.flags.next_annotation_flag;
        let pending = self.editor.draft.or(if self.editor.inline_edit_is_new { self.editor.inline_edit } else { None });
        d.frame_annotations = self
            .frame_annotations
            .iter()
            .map(|(f, v)| (*f, v.iter().filter(|a| Some(a.id) != pending).cloned().collect::<Vec<_>>()))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        Some((pr.project_file(), pr.save_project_data(&d)))
    }

    pub fn frame_time(&self, frame: usize) -> f64 {
        self.player.as_ref().and_then(|p| p.index.as_ref()).map(|i| i.table.time_secs(frame.min(i.frame_count().saturating_sub(1)))).unwrap_or(0.0)
    }

    /// Add a flag at the frame currently shown. Returns its id.
    pub fn add_flag_here(&mut self, label: &str) -> Option<u32> {
        let p = self.player.as_ref()?;
        if !p.ready() {
            return None;
        }
        let frame = p.display_frame();
        self.add_flag_at(frame, label)
    }

    pub fn add_flag_at(&mut self, frame: usize, label: &str) -> Option<u32> {
        let time = self.frame_time(frame);
        let id = self.flags.add(frame, time, label);
        self.save_flags();
        Some(id)
    }

    pub fn rename_flag(&mut self, id: u32, label: &str) {
        if self.flags.rename(id, label) {
            self.save_flags();
        }
    }

    pub fn set_flag_color(&mut self, id: u32, color: [u8; 4]) {
        if let Some(f) = self.flags.get_mut(id) {
            f.color = color;
            self.save_flags();
        }
    }

    pub fn delete_flag(&mut self, id: u32) {
        if self.flags.remove(id).is_some() {
            if self.flag_editing == Some(id) {
                self.flag_editing = None;
            }
            self.save_flags();
        }
    }

    /// Pause and show the flag's frame.
    pub fn jump_to_flag(&mut self, id: u32) {
        let Some(frame) = self.flags.get(id).map(|f| f.frame) else { return };
        if let Some(p) = self.player.as_mut() {
            p.pause();
            p.goto_frame(frame);
        }
    }

    pub fn next_flag(&mut self) -> Option<u32> {
        let cur = self.player.as_ref()?.display_frame();
        let id = self.flags.next_after(cur)?.id;
        self.jump_to_flag(id);
        Some(id)
    }

    pub fn prev_flag(&mut self) -> Option<u32> {
        let cur = self.player.as_ref()?.display_frame();
        let id = self.flags.prev_before(cur)?.id;
        self.jump_to_flag(id);
        Some(id)
    }

    /// Store the annotations of video frame `frame` (empty removes the entry) in memory and in `framestep.json`, and
    /// keep the frame's auto "Annotation N" flag in step. Not persisted outside a v0.2 project.
    pub fn set_frame_annotations(&mut self, frame: usize, anns: Vec<crate::annotations::Annotation>) {
        let time = self.frame_time(frame);
        self.flags.on_frame_annotations_changed(frame, anns.len(), time);
        if anns.is_empty() {
            self.frame_annotations.remove(&frame);
        } else {
            self.frame_annotations.insert(frame, anns);
        }
        self.frame_rev += 1;
        self.persist_project_data();
    }

    /// Number of annotations on a video frame.
    pub fn flag_frame_has_annotations(&self, frame: usize) -> usize {
        self.frame_annotations.get(&frame).map(|v| v.len()).unwrap_or(0)
    }
}

/// "framestep.json" / "annotations.json": the name of a file for messages.
pub fn file_label(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}
