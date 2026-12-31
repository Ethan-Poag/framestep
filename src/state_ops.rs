//! v0.3 screenshot operations of `AppState`: tile multi-selection, rename, delete (to the Recycle Bin), batch export.

use crate::app::{AppState, FocusMode};

/// The inline rename editor (tile label or screenshot-view header).
#[derive(Clone, Debug, PartialEq)]
pub struct RenameState {
    /// `Shot::id` of the screenshot being renamed.
    pub shot_id: String,
    pub text: String,
    pub error: Option<String>,
    /// Give the text field keyboard focus (first frame).
    pub focus: bool,
    /// Started by a capture (as opposed to F2 / double-click / menu): shown in the screenshot header when there is one,
    /// else as a small bar over the video, never in the tile grid.
    pub from_capture: bool,
}

/// A delete waiting for the user's confirmation.
#[derive(Clone, Debug, PartialEq)]
pub struct DeleteRequest {
    pub ids: Vec<String>,
    pub names: Vec<String>,
    /// Exports (beside the virgins) that will go with them.
    pub export_files: usize,
    /// Second confirmation: the Recycle Bin / Trash could not take these files; `Some(reason)` offers a permanent delete.
    pub permanent_because: Option<String>,
}

/// "Recycle Bin" on Windows, "Trash" elsewhere.
pub fn trash_name() -> &'static str {
    if cfg!(windows) { "Recycle Bin" } else { "Trash" }
}

impl AppState {
    /// Shot ids in display order.
    pub fn tile_order(&self) -> Vec<String> {
        self.shots.iter().map(|s| s.meta.id.clone()).collect()
    }

    /// Name of a screenshot as the user sees and edits it: the virgin's file name without `.png` and without the
    /// trailing ` clean` of a v0.3 clean PNG. Exports are named `<name> with notes N`.
    pub fn display_name(&self, idx: usize) -> String {
        let e = &self.shots[idx];
        let stem = e.png_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| e.meta.id.clone());
        crate::export::base_of_stem(&stem, e.meta.stamp_burned_in)
    }

    /// What follows the name in the file name: ` clean.png` for a v0.3 clean PNG, `.png` for a v0.2 one.
    pub fn name_suffix(&self, idx: usize) -> &'static str {
        if self.shots[idx].meta.stamp_burned_in { " clean.png" } else { ".png" }
    }

    pub fn shot_index(&self, id: &str) -> Option<usize> {
        self.shots.iter().position(|s| s.meta.id == id)
    }

    /// Ctrl+A in the tile view.
    pub fn select_all_tiles(&mut self) {
        let order = self.tile_order();
        self.tile_sel.select_all(&order);
    }

    /// Selected screenshots as indices, in display order.
    pub fn selected_indices(&self) -> Vec<usize> {
        let order = self.tile_order();
        self.tile_sel.ordered(&order).iter().filter_map(|id| self.shot_index(id)).collect()
    }

    // ---------------------------------------------------------------------------------------- rename

    /// Renaming needs a v0.2 project folder (legacy `.framestep/shots` ids are the file names of two files).
    pub fn can_rename(&self) -> bool {
        self.project.as_ref().map(|p| p.is_project_layout()).unwrap_or(false)
    }

    /// Open the inline rename editor for screenshot `idx`, prefilled with the file name without `.png`.
    pub fn begin_rename(&mut self, idx: usize) {
        if idx >= self.shots.len() {
            return;
        }
        if !self.can_rename() {
            self.toast("Renaming needs a project folder (open the video with File > Open Video to make one)");
            return;
        }
        self.commit_inline_edit();
        self.flush_dirty();
        self.auto_return.cancel();
        let text = self.display_name(idx);
        self.rename = Some(RenameState { shot_id: self.shots[idx].meta.id.clone(), text, error: None, focus: true, from_capture: false });
    }

    /// The rename that follows a capture: same editor, flagged so the layout decides where it is drawn. Never changes the layout.
    pub fn begin_rename_after_capture(&mut self, idx: usize) {
        if !self.settings.rename_after_capture || !self.can_rename() {
            return;
        }
        self.begin_rename(idx);
        if let Some(r) = &mut self.rename {
            r.from_capture = true;
        }
    }

    /// Is the screenshot header (with its inline name field) on screen for screenshot `idx`?
    pub fn shot_header_visible(&self, idx: usize) -> bool {
        !self.fullscreen && matches!(self.focus_mode, FocusMode::ScreenshotOnly | FocusMode::VideoAndShot) && self.selected == Some(idx)
    }

    /// Validate and apply the rename in progress. On an error the editor stays open with the message in `rename.error`.
    /// Returns true when the editor was closed (renamed, or the name was unchanged).
    pub fn commit_rename(&mut self) -> bool {
        let Some(r) = self.rename.clone() else { return false };
        let Some(idx) = self.shot_index(&r.shot_id) else {
            self.rename = None;
            return false;
        };
        let stem = match crate::shot_ops::validate_stem(&r.text).map(|s| crate::export::base_of_stem(&s, self.shots[idx].meta.stamp_burned_in)).and_then(|s| crate::shot_ops::validate_stem(&s)) {
            Ok(s) => s,
            Err(e) => {
                self.set_rename_error(e);
                return false;
            }
        };
        let Some(project) = self.project.clone() else { return false };
        self.commit_inline_edit();
        self.flush_dirty();
        let cur = self.shots[idx].png_path.clone();
        let mut meta = self.shots[idx].meta.clone();
        match crate::shot_ops::rename_virgin(&project, &mut meta, &cur, &stem) {
            Ok(new_path) => {
                self.rename = None;
                if new_path == cur {
                    return true;
                }
                let new_name = new_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let old_id = self.shots[idx].meta.id.clone();
                let new_id = meta.id.clone();
                self.shots[idx].meta = meta;
                self.shots[idx].png_path = new_path;
                self.shots[idx].rev += 1;
                if old_id != new_id {
                    if let Some(h) = self.editor.histories.remove(&old_id) {
                        self.editor.histories.insert(new_id.clone(), h);
                    }
                    self.tile_sel.rename_id(&old_id, &new_id);
                }
                self.scan_sig = self.screenshots_signature();
                self.toast(format!("Renamed to {new_name}"));
                true
            }
            Err(e) => {
                self.set_rename_error(e);
                false
            }
        }
    }

    fn set_rename_error(&mut self, e: String) {
        if let Some(r) = &mut self.rename {
            r.error = Some(e);
            r.focus = true;
        }
    }

    // ---------------------------------------------------------------------------------------- delete

    /// Ask for confirmation before deleting the screenshots with these ids.
    pub fn request_delete(&mut self, ids: Vec<String>) {
        let ids: Vec<String> = ids.into_iter().filter(|i| self.shot_index(i).is_some()).collect();
        if ids.is_empty() {
            return;
        }
        let v2 = self.can_rename();
        let mut export_files = 0;
        let mut names = vec![];
        for id in &ids {
            let e = &self.shots[self.shot_index(id).unwrap()];
            names.push(e.png_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| e.meta.id.clone()));
            if let (true, Some(dir), Some(stem)) = (v2, e.png_path.parent(), e.png_path.file_stem()) {
                let base = crate::export::base_of_stem(&stem.to_string_lossy(), e.meta.stamp_burned_in);
                export_files += crate::shot_ops::collect_exports(dir, &base, &e.meta.uuid).len();
            }
        }
        self.delete_req = Some(DeleteRequest { ids, names, export_files, permanent_because: None });
    }

    /// The user confirmed: move the screenshots (and their exports) to the Recycle Bin / Trash.
    pub fn confirm_delete(&mut self) {
        let Some(req) = self.delete_req.take() else { return };
        if req.permanent_because.is_some() {
            self.delete_shots_with(&req.ids, true);
        } else {
            self.delete_shots(&req.ids);
        }
    }

    /// Move the screenshots with these ids to the Recycle Bin / Trash with their exports and drop their records.
    /// A screenshot whose virgin cannot be trashed is left completely untouched and a second confirmation
    /// (`DeleteRequest::permanent_because`) offers to delete it permanently instead.
    pub fn delete_shots(&mut self, ids: &[String]) {
        self.delete_shots_with(ids, false);
    }

    /// `permanent`: delete for good instead of moving to the Recycle Bin / Trash (only after the user agreed to it).
    pub fn delete_shots_with(&mut self, ids: &[String], permanent: bool) {
        self.commit_inline_edit();
        self.flush_dirty();
        let Some(project) = self.project.clone() else { return };
        let (mut removed, mut uuids, mut failures, mut leftovers, mut files, mut failed_ids) = (vec![], vec![], vec![], vec![], 0usize, vec![]);
        for id in ids {
            let Some(idx) = self.shot_index(id) else { continue };
            let (meta, path) = (self.shots[idx].meta.clone(), self.shots[idx].png_path.clone());
            let trasher: fn(&std::path::Path) -> Result<(), String> = if permanent { crate::shot_ops::delete_permanently } else { self.trasher };
            match crate::shot_ops::delete_shot_files(&project, &meta, &path, &trasher) {
                Ok(rep) => {
                    files += rep.trashed.len();
                    leftovers.extend(rep.export_errors);
                    removed.push(id.clone());
                    uuids.push(meta.uuid.clone());
                }
                Err(e) => {
                    failures.push(e);
                    failed_ids.push(id.clone());
                }
            }
        }
        if project.is_project_layout() {
            if let Err(e) = project.remove_manifest_shots(&uuids) {
                failures.push(format!("project file: {e}"));
            }
        }
        // drop the removed screenshots from memory, keep the current one if it survives
        let cur_id = self.selected.and_then(|i| self.shots.get(i)).map(|s| s.meta.id.clone());
        let cur_idx = self.selected;
        self.shots.retain(|s| !removed.contains(&s.meta.id));
        for id in &removed {
            self.editor.histories.remove(id);
        }
        if !removed.is_empty() {
            self.editor.selected = None;
            self.editor.draft = None;
        }
        self.selected = match cur_id.and_then(|c| self.shot_index(&c)) {
            Some(i) => Some(i),
            None if self.shots.is_empty() => None,
            None => Some(cur_idx.unwrap_or(0).min(self.shots.len() - 1)),
        };
        let order = self.tile_order();
        self.tile_sel.retain_existing(&order);
        if matches!(&self.rename, Some(r) if removed.contains(&r.shot_id)) {
            self.rename = None;
        }
        if self.shots.is_empty() && !removed.is_empty() {
            self.focus_mode = FocusMode::VideoOnly;
        }
        self.scan_sig = self.screenshots_signature();
        let what = if permanent { "deleted permanently".to_string() } else { format!("moved to the {}", trash_name()) };
        if failures.is_empty() && leftovers.is_empty() {
            self.toast(format!("{} screenshot{} ({} file{}) {what}", removed.len(), if removed.len() == 1 { "" } else { "s" }, files, if files == 1 { "" } else { "s" }));
        } else {
            let mut body = String::new();
            if !leftovers.is_empty() {
                body += &format!("These export files could not be removed and are still in Screenshots:\n");
                for f in &leftovers {
                    body += &format!("  - {f}\n");
                }
            }
            if !failures.is_empty() {
                if permanent {
                    body += "These screenshots could NOT be deleted and were left untouched:\n";
                    for f in &failures {
                        body += &format!("  - {f}\n");
                    }
                } else {
                    // second confirmation: offer to delete them for good
                    let names: Vec<String> = failed_ids.iter().filter_map(|i| self.shot_index(i)).map(|i| self.shots[i].png_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect();
                    self.delete_req = Some(DeleteRequest { ids: failed_ids.clone(), names, export_files: 0, permanent_because: Some(failures.join("; ")) });
                }
            }
            if !removed.is_empty() {
                body += &format!("\n{} screenshot{} {what}.", removed.len(), if removed.len() == 1 { "" } else { "s" });
            }
            if !body.trim().is_empty() {
                self.notice = Some(("Delete problem".into(), body));
            }
        }
    }

    /// Delete one screenshot right now (no confirmation).
    pub fn delete_shot(&mut self, idx: usize) {
        if let Some(id) = self.shots.get(idx).map(|s| s.meta.id.clone()) {
            self.delete_shots(&[id]);
        }
    }

    // ---------------------------------------------------------------------------------------- batch export

    /// Export the multi-selected screenshots with the current export settings (same files as a single export).
    /// Returns the summary text that is also shown as a toast.
    pub fn export_selected(&mut self, jpeg: bool) -> Option<String> {
        let dir = self.export_dir()?;
        let idxs = self.selected_indices();
        if idxs.is_empty() {
            return None;
        }
        let (mut ok, mut errors) = (0usize, vec![]);
        for i in idxs {
            let id = self.shots[i].meta.id.clone();
            match self.export_one(i, jpeg, &dir) {
                Ok(_) => ok += 1,
                Err(e) => errors.push(format!("{id}: {e}")),
            }
        }
        self.rescan_shots();
        let msg = if errors.is_empty() {
            format!("Exported {ok} screenshot{}", if ok == 1 { "" } else { "s" })
        } else {
            format!("Exported {ok}, {} failed: {}", errors.len(), errors[0])
        };
        self.toast(msg.clone());
        Some(msg)
    }
}
