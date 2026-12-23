//! Opening videos and folders: the per-video project flow (confirm -> move, or copy fallback), project folders,
//! drag-and-drop and the native file dialog.

use crate::app::{AppState, FolderTarget};
use crate::project::{create_project_by_copy, create_project_by_move, detect_project_dir, detect_project_for_video, ProjectOpenResult};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

/// "FrameStep will create a project folder and move the video into it" - waiting for the user's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveConfirm {
    pub path: PathBuf,
    /// The "Don't ask again" checkbox.
    pub dont_ask: bool,
}

/// Moving the video failed; the original was NOT modified. The user picks a copy fallback or cancels.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveFailure {
    pub path: PathBuf,
    /// The OS error text.
    pub message: String,
}

fn same_dir(a: &Path, b: &Path) -> bool {
    crate::clean_canonical(a) == crate::clean_canonical(b)
}

impl AppState {
    /// Open a video the user chose (menu, drop, browser tile): a video that is already the video of a project opens
    /// directly; a loose video gets a project folder (after a confirmation unless disabled in the settings).
    pub fn request_open_video(&mut self, path: PathBuf) {
        if detect_project_for_video(&path).is_some() {
            self.open_video(path);
            return;
        }
        if self.settings.confirm_project_move {
            self.exit_fullscreen();
            self.move_failure = None;
            self.move_confirm = Some(MoveConfirm { path, dont_ask: false });
            return;
        }
        self.move_and_open(path);
    }

    /// The user pressed "Move & Open".
    pub fn accept_move_confirm(&mut self) {
        let Some(c) = self.move_confirm.take() else { return };
        if c.dont_ask {
            self.settings.confirm_project_move = false;
            self.save_settings_now();
        }
        self.move_and_open(c.path);
    }

    pub fn cancel_move_confirm(&mut self) {
        self.move_confirm = None;
    }

    /// Create `<stem>/` beside the video, move the video into it and open it. On failure show the fallback dialog.
    pub fn move_and_open(&mut self, path: PathBuf) {
        let parent = path.parent().map(|p| p.to_path_buf());
        match create_project_by_move(&path) {
            Ok(r) => self.finish_project_open(r, parent.into_iter().collect()),
            Err(e) => match e.moved_to {
                Some(moved) => {
                    // The video did move, only the project files could not be written: keep working with it.
                    self.toast(e.message);
                    self.open_video(moved);
                }
                None => {
                    self.exit_fullscreen();
                    self.move_failure = Some(MoveFailure { path, message: e.message });
                }
            },
        }
    }

    /// Fallback of the failure dialog: copy (SHA-256 verified) into a project folder under `target_parent`.
    /// The original video is never touched.
    pub fn copy_into_project(&mut self, path: PathBuf, target_parent: &Path) {
        match create_project_by_copy(&path, target_parent) {
            Ok(r) => {
                self.move_failure = None;
                let mut dirs: Vec<PathBuf> = path.parent().map(|p| p.to_path_buf()).into_iter().collect();
                dirs.push(target_parent.to_path_buf());
                self.finish_project_open(r, dirs);
            }
            Err(e) => {
                self.move_failure = Some(MoveFailure { path, message: format!("Copy failed: {e}. Nothing was changed; the original video is intact.") });
            }
        }
    }

    pub fn cancel_move_failure(&mut self) {
        self.move_failure = None;
    }

    /// "Choose folder & copy": ask for the folder; the copy happens when the dialog answers.
    pub fn pick_copy_target(&mut self) {
        self.pick_folder_for(FolderTarget::ProjectCopy);
    }

    fn finish_project_open(&mut self, r: ProjectOpenResult, refresh_dirs: Vec<PathBuf>) {
        self.move_confirm = None;
        self.move_failure = None;
        self.open_video(r.video_path.clone());
        if r.migrated_flags > 0 || r.migrated_shots > 0 {
            self.toast(format!("Imported {} flags and {} screenshots from the old .framestep folder (left untouched)", r.migrated_flags, r.migrated_shots));
        }
        // the moved video now shows up as a project tile
        if refresh_dirs.iter().any(|d| same_dir(d, &self.browser.dir)) {
            self.browser.refresh();
        }
    }

    /// A folder chosen by the user (dialog / drop): a project folder opens its video, any other folder is browsed.
    pub fn open_folder(&mut self, dir: PathBuf) {
        match detect_project_dir(&dir) {
            Some((pdir, video)) => {
                if let Some(parent) = pdir.parent().filter(|p| !p.as_os_str().is_empty() && p.is_dir()) {
                    self.browser.navigate(parent.to_path_buf());
                }
                self.open_video(video);
            }
            None => self.browser.navigate(dir),
        }
    }

    /// Something was dropped onto the window.
    pub fn handle_dropped(&mut self, path: PathBuf) {
        let path = crate::clean_canonical(&path);
        if path.is_dir() {
            self.open_folder(path);
        } else if path.is_file() && crate::is_video_path(&path) {
            self.request_open_video(path);
        } else {
            self.toast(format!("Not a video or folder: {}", path.display()));
        }
    }

    /// Native "Open video" dialog on a helper thread.
    pub fn open_video_dialog(&mut self) {
        if self.video_dialog.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let start = self.player.as_ref().and_then(|p| p.path.parent().map(|d| d.to_path_buf())).filter(|d| d.is_dir()).unwrap_or_else(|| self.browser.dir.clone());
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = rfd::FileDialog::new().set_directory(start).set_title("Open video").add_filter("Video", crate::VIDEO_EXTENSIONS).pick_file();
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.video_dialog = Some(rx);
    }
}
