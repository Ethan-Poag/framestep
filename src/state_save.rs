//! The Save button / File > Save / Ctrl+S: flush everything that is pending to disk and say so.
//!
//! FrameStep autosaves; this is the "make sure it is on disk right now" command. It never changes the layout, the
//! view, the selection or any video. Every file is attempted even if an earlier one failed, and the confirmation is
//! only set when all of them were written.

use crate::app::AppState;
use crate::state_flags::file_label;
use std::path::PathBuf;

/// How long the checkmark stays on the button (seconds).
pub const SAVE_FLASH_SECS: f64 = 2.0;
/// How long the green "Saved" toast stays up.
pub const SAVE_TOAST_SECS: f64 = 3.0;
/// How long the red failure message stays up.
pub const SAVE_ERROR_SECS: f64 = 12.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveFailure {
    pub file: PathBuf,
    pub error: String,
}

impl SaveFailure {
    /// "framestep.json: Permission denied (os error 13)"
    pub fn describe(&self) -> String {
        format!("{}: {}", file_label(&self.file), self.error)
    }
}

/// State of the last explicit save.
#[derive(Clone, Debug, Default)]
pub struct SaveUi {
    /// Save was asked for (button, menu, Ctrl+S); the app does it at the end of the frame (it also needs the dock layout).
    pub requested: bool,
    /// (egui time, wall-clock "14:32:07") of the last fully successful save.
    pub ok: Option<(f64, String)>,
    /// Files of the last save that could not be written (empty = the last save worked). Cleared by the next success.
    pub failures: Vec<SaveFailure>,
    pub failed_at: f64,
    /// How many saves were done (tests).
    pub count: u64,
    /// Every file the last save wrote or synced (tests, report).
    pub last_files: Vec<PathBuf>,
    /// Screenshot writes that failed earlier: (project folder, screenshot id, uuid).
    pub(crate) failed_shots: Vec<(PathBuf, String, String)>,
}

impl SaveUi {
    /// The checkmark on the button / green toast are showing.
    pub fn flash_active(&self, now: f64) -> bool {
        matches!(&self.ok, Some((t, _)) if now - t < SAVE_FLASH_SECS)
    }
    pub fn toast_active(&self, now: f64) -> bool {
        matches!(&self.ok, Some((t, _)) if now - t < SAVE_TOAST_SECS)
    }
    pub fn error_active(&self, now: f64) -> bool {
        !self.failures.is_empty() && now - self.failed_at < SAVE_ERROR_SECS
    }
    /// Red message: names every file that failed.
    pub fn error_text(&self) -> String {
        let list: Vec<String> = self.failures.iter().map(|f| f.describe()).collect();
        format!("NOT saved - could not write {}", list.join("; "))
    }
    pub fn toast_text(&self) -> Option<String> {
        self.ok.as_ref().map(|(_, c)| format!("Saved \u{2713} {c}"))
    }
}

impl AppState {
    pub(crate) fn note_shot_write(&mut self, index: usize, ok: bool) {
        let Some(project) = self.project.as_ref() else { return };
        let shot = &self.shots[index].meta;
        let f = (project.folder.clone(), shot.id.clone(), shot.uuid.clone());
        self.save.failed_shots.retain(|x| x != &f);
        if !ok {
            self.save.failed_shots.push(f);
        }
    }

    /// Anything waiting for the autosave timer (or being typed) right now?
    pub fn has_unsaved_changes(&self) -> bool {
        let e = &self.editor;
        e.dirty.is_some() || e.dirty_frame.is_some() || e.inline_edit.is_some() || e.draft.is_some() || e.drag.is_some() || self.settings_dirty_since.is_some()
    }

    /// Short status for the quiet indicator next to the Save button.
    pub fn save_status_text(&self) -> &'static str {
        let failed_shot = self.project.as_ref().map(|p| {
            self.save.failed_shots.iter().any(|f| {
                f.0 == p.folder && self.shots.iter().any(|e| e.meta.id == f.1 && e.meta.uuid == f.2)
            })
        }).unwrap_or(false);
        if self.save.error_active(self.now) || failed_shot {
            "Not saved"
        } else if self.has_unsaved_changes() {
            "Saving\u{2026}"
        } else {
            "All changes saved"
        }
    }

    /// Ask for a save; done at the end of the current frame by `FrameStepApp`.
    pub fn request_save(&mut self) {
        self.save.requested = true;
        self.ctx.request_repaint();
    }

    /// Flush everything pending to disk now. Returns the files that failed (empty = all good) and sets the
    /// confirmation (`save.ok`) or the error (`save.failures`). Does not touch the layout, view or selection.
    pub fn save_now(&mut self) -> Vec<SaveFailure> {
        self.save.requested = false;
        // 1. Pending edits: finish an in-place text edit so what was typed becomes part of the annotations.
        self.commit_inline_edit();
        let mut failures: Vec<SaveFailure> = vec![];
        let mut files: Vec<PathBuf> = vec![];
        let mut failure_files: Vec<PathBuf> = vec![];
        let mut fail = |file: PathBuf, e: &dyn std::fmt::Display| failures.push(SaveFailure { file, error: e.to_string() });

        // 2. Screenshot annotations: the record that is waiting for the debounce, then fsync every record file.
        if let Some(project) = self.project.clone() {
            if let Some((id, t)) = self.editor.dirty.take() {
                if let Some(e) = self.shots.iter().find(|s| s.meta.id == id) {
                    let path = if project.is_project_layout() { project.manifest_path() } else { project.shot_json(&id) };
                    match project.save_shot(&e.meta) {
                        Ok(()) => files.push(path),
                        Err(err) => {
                            failure_files.push(path.clone());
                            fail(path, &err);
                            self.editor.dirty = Some((id, t)); // still unsaved: keep it queued for the autosave
                        }
                    }
                }
            }
            // Retry earlier failed writes too: never confirm while an older file is missing the latest edits.
            let previous = std::mem::take(&mut self.save.failed_shots);
            for f in previous {
                if f.0 != project.folder {
                    self.save.failed_shots.push(f);
                    continue;
                }
                let Some(e) = self.shots.iter().find(|e| e.meta.id == f.1 && e.meta.uuid == f.2) else {
                    continue; // the screenshot was deleted
                };
                let path = if project.is_project_layout() { project.manifest_path() } else { project.shot_json(&e.meta.id) };
                if failure_files.contains(&path) {
                    self.save.failed_shots.push(f);
                    continue;
                }
                match project.save_shot(&e.meta) {
                    Ok(()) => {
                        if !files.contains(&path) {
                            files.push(path);
                        }
                    }
                    Err(err) => {
                        failure_files.push(path.clone());
                        fail(path, &err);
                        self.save.failed_shots.push(f);
                    }
                }
            }
            let mut records: Vec<PathBuf> = vec![];
            if project.is_project_layout() {
                records.push(project.manifest_path());
            } else {
                records.extend(self.shots.iter().map(|s| project.shot_json(&s.meta.id)));
            }
            for path in records {
                if files.contains(&path) || !path.exists() {
                    continue;
                }
                match crate::project::sync_existing(&path) {
                    Ok(()) => files.push(path),
                    Err(err) => fail(path, &err),
                }
            }
        }

        // 3. framestep.json (flags + video-frame annotations) of a project, or the per-video flags file of a plain folder:
        //    always rewritten from the in-memory state, so a write that failed earlier is retried.
        if let Some((path, r)) = self.write_flags() {
            match r {
                Ok(()) => {
                    self.editor.dirty_frame = None;
                    files.push(path);
                }
                Err(err) => fail(path, &err),
            }
        }

        // 4. Settings (including the panel layout, which `FrameStepApp::save` stores first).
        let spath = crate::settings::Settings::path_in(&self.settings_dir);
        match self.settings.save_to(&self.settings_dir) {
            Ok(()) => {
                self.settings_dirty_since = None;
                files.push(spath);
            }
            Err(err) => fail(spath, &err),
        }

        // 5. Report.
        self.save.count += 1;
        self.save.last_files = files;
        if failures.is_empty() {
            self.save.failures.clear();
            self.save.ok = Some((self.now, local_clock()));
        } else {
            self.save.ok = None;
            self.save.failures = failures.clone();
            self.save.failed_at = self.now;
        }
        self.ctx.request_repaint_after(std::time::Duration::from_millis(250));
        failures
    }
}

/// Local wall-clock time "HH:MM:SS" (no time-zone crate: asks the OS).
pub fn local_clock() -> String {
    let (h, m, s) = local_hms();
    format!("{h:02}:{m:02}:{s:02}")
}

#[cfg(unix)]
fn local_hms() -> (u32, u32, u32) {
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        gmtoff: std::os::raw::c_long,
        zone: *const std::os::raw::c_char,
    }
    extern "C" {
        fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let mut tm = Tm { sec: 0, min: 0, hour: 0, mday: 0, mon: 0, year: 0, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: `tm` is a correctly laid-out `struct tm` and `secs` outlives the call; localtime_r is thread-safe.
    let ok = unsafe { !localtime_r(&secs, &mut tm).is_null() };
    if ok {
        (tm.hour as u32, tm.min as u32, tm.sec as u32)
    } else {
        utc_hms(secs as u64)
    }
}

#[cfg(windows)]
fn local_hms() -> (u32, u32, u32) {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        dow: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    extern "system" {
        fn GetLocalTime(t: *mut SystemTime);
    }
    let mut t = SystemTime::default();
    // SAFETY: `t` is a valid SYSTEMTIME.
    unsafe { GetLocalTime(&mut t) };
    (t.hour as u32, t.minute as u32, t.second as u32)
}

#[cfg(not(any(unix, windows)))]
fn local_hms() -> (u32, u32, u32) {
    utc_hms(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

#[allow(dead_code)]
fn utc_hms(secs: u64) -> (u32, u32, u32) {
    let d = secs % 86_400;
    ((d / 3600) as u32, (d % 3600 / 60) as u32, (d % 60) as u32)
}
