//! Update checking / installing state of `AppState` (see `update.rs`).

use crate::app::AppState;
use crate::project::unix_now;
use crate::update::{self, CheckOutcome, DownloadError, Progress, UpdateInfo};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    Available(UpdateInfo),
    UpToDate,
    /// A manual check failed (offline, rate limited ...).
    CheckFailed(String),
    Downloading,
    /// Download verified, installer started; the app is closing.
    Installing,
    DownloadFailed(String),
}

pub struct UpdateRuntime {
    pub check_rx: Option<Receiver<(bool, Result<CheckOutcome, String>)>>,
    pub dl_rx: Option<Receiver<Result<PathBuf, DownloadError>>>,
    pub progress: Arc<Progress>,
    /// Set by `main`: only the real app checks at start-up (tests never touch the network).
    pub startup_check_enabled: bool,
    pub startup_check_done: bool,
    /// The app should close now (installer is taking over).
    pub close_requested: bool,
}

impl Default for UpdateRuntime {
    fn default() -> Self {
        Self { check_rx: None, dl_rx: None, progress: Arc::new(Progress::default()), startup_check_enabled: false, startup_check_done: false, close_requested: false }
    }
}

impl AppState {
    /// Look for a newer release in the background. `manual` = user asked (shows "up to date"/errors, ignores "skip").
    pub fn check_for_updates(&mut self, manual: bool) {
        if self.update_rt.check_rx.is_some() {
            return;
        }
        if manual {
            self.update_state = UpdateState::Checking;
            self.update_dialog_open = true;
        }
        self.settings.last_update_check = unix_now();
        self.mark_settings_dirty();
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        let (url, current) = (update::feed_url(), update::current_version());
        std::thread::Builder::new()
            .name("framestep-update-check".into())
            .spawn(move || {
                let r = update::check(&url, &current);
                let _ = tx.send((manual, r));
                ctx.request_repaint();
            })
            .ok();
        self.update_rt.check_rx = Some(rx);
    }

    /// Called every frame: start-up check (once, at most daily) and collecting results.
    pub fn poll_update(&mut self) {
        if self.update_rt.startup_check_enabled && !self.update_rt.startup_check_done {
            self.update_rt.startup_check_done = true;
            if update::check_due(unix_now(), self.settings.last_update_check, self.settings.auto_update_check) {
                self.check_for_updates(false);
            }
        }
        if let Some(rx) = &self.update_rt.check_rx {
            if let Ok((manual, result)) = rx.try_recv() {
                self.update_rt.check_rx = None;
                match result {
                    Ok(CheckOutcome::Newer(info)) => {
                        let skipped = self.settings.skipped_version.as_deref() == Some(info.version.as_str());
                        if manual || !skipped {
                            self.update_state = UpdateState::Available(info);
                            self.update_dialog_open = true;
                        } else {
                            self.update_state = UpdateState::Idle;
                        }
                    }
                    Ok(CheckOutcome::UpToDate) => {
                        self.update_state = if manual { UpdateState::UpToDate } else { UpdateState::Idle };
                        self.update_dialog_open = manual;
                    }
                    Err(e) => {
                        // automatic checks fail silently (offline, rate limited, ...)
                        if manual {
                            self.update_state = UpdateState::CheckFailed(e);
                            self.update_dialog_open = true;
                        } else {
                            self.update_state = UpdateState::Idle;
                        }
                    }
                }
            }
        }
        if let Some(rx) = &self.update_rt.dl_rx {
            if let Ok(result) = rx.try_recv() {
                self.update_rt.dl_rx = None;
                match result {
                    Ok(path) => match update::apply_installer(&path) {
                        Ok(()) => {
                            self.update_state = UpdateState::Installing;
                            self.update_rt.close_requested = true;
                        }
                        Err(e) => self.update_state = UpdateState::DownloadFailed(e),
                    },
                    Err(e) => self.update_state = UpdateState::DownloadFailed(e.to_string()),
                }
            }
        }
    }

    /// Windows "Update now": download the installer (sha256-verified), then run it silently and close.
    pub fn start_update_download(&mut self) {
        let UpdateState::Available(info) = self.update_state.clone() else { return };
        let Some(installer) = info.installer.clone() else {
            self.update_state = UpdateState::DownloadFailed("This release has no Windows installer attached.".into());
            return;
        };
        self.flush_dirty();
        self.save_settings_now();
        self.update_rt.progress = Arc::new(Progress::default());
        let progress = self.update_rt.progress.clone();
        let sha = info.installer_sha.clone();
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("framestep-update-download".into())
            .spawn(move || {
                let r = update::download_verified(&installer, sha.as_ref(), &update::staging_dir(), progress);
                let _ = tx.send(r);
                ctx.request_repaint();
            })
            .ok();
        self.update_rt.dl_rx = Some(rx);
        self.update_state = UpdateState::Downloading;
    }

    /// "Skip this version": no automatic prompt for it any more (a manual check still shows it).
    pub fn skip_update_version(&mut self) {
        if let UpdateState::Available(info) = &self.update_state {
            self.settings.skipped_version = Some(info.version.clone());
            self.mark_settings_dirty();
        }
        self.close_update_dialog();
    }

    pub fn close_update_dialog(&mut self) {
        self.update_dialog_open = false;
        if !matches!(self.update_state, UpdateState::Downloading | UpdateState::Installing) {
            self.update_state = UpdateState::Idle;
        }
    }
}
