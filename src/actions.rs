//! Executing hotkey actions. Both real key presses and tests go through `run_action`.

use crate::app::{AppState, FocusMode};
use crate::hotkeys::Action;
use crate::playback::SPEEDS;
use crate::state_shots::CaptureState;

impl AppState {
    pub fn tip(&self, text: &str, a: Action) -> String {
        self.settings.hotkeys.tip(text, a)
    }

    pub fn set_focus_mode(&mut self, m: FocusMode) {
        self.capture_prev_mode = None; // an explicit choice wins over restoring the old layout
        self.commit_inline_edit();
        self.rename = None;
        if m != FocusMode::TileGrid {
            self.tile_sel.clear(); // opening a screenshot ends the multi-selection
        }
        self.focus_mode = m;
        self.pane_focus = crate::app::PaneFocus::Video;
        self.auto_return.cancel();
        self.cancel_capture();
    }

    /// A key press: look it up in the (user-configurable) hotkey map and run the action.
    pub fn dispatch_key(&mut self, key: egui::Key, ctrl: bool, shift: bool, alt: bool) -> Option<Action> {
        let a = self.settings.hotkeys.action_for_lenient(key, ctrl, shift, alt)?;
        self.run_action(a);
        Some(a)
    }

    /// Which pane the arrow keys control right now: the video, or the screenshots (editor / tile grid / the
    /// screenshot half of "video + last screenshot"). Full screen is always the video.
    pub fn effective_pane_focus(&self) -> crate::app::PaneFocus {
        use crate::app::PaneFocus::*;
        if self.fullscreen {
            return Video;
        }
        match self.focus_mode {
            FocusMode::VideoOnly => Video,
            FocusMode::ScreenshotOnly | FocusMode::TileGrid => Shots,
            FocusMode::VideoAndShot => self.pane_focus,
        }
    }

    fn shots_focused(&self) -> bool {
        self.effective_pane_focus() == crate::app::PaneFocus::Shots && !self.shots.is_empty()
    }

    /// Go to the previous/next screenshot (clamped). Returns true if the selection changed.
    pub fn flip_shot(&mut self, delta: isize) -> bool {
        if self.shots.is_empty() {
            return false;
        }
        let cur = self.selected.filter(|&i| i < self.shots.len()).unwrap_or(self.shots.len() - 1);
        let new = (cur as isize + delta).clamp(0, self.shots.len() as isize - 1) as usize;
        self.select_shot(new);
        self.auto_return.cancel();
        new != cur
    }

    pub fn run_action(&mut self, a: Action) {
        // Arrow-style actions follow the focused pane: screenshots focus -> flip screenshots, video focus -> frames.
        // (Arrows do not nudge annotations, so a selected annotation does not change this.)
        let shot_delta = match a {
            Action::StepBack | Action::PrevShot => Some(-1),
            Action::StepForward | Action::NextShot => Some(1),
            Action::StepBack10 => Some(-10),
            Action::StepForward10 => Some(10),
            _ => None,
        };
        if let Some(d) = shot_delta {
            if self.shots_focused() {
                self.flip_shot(d);
                return;
            }
            if matches!(a, Action::PrevShot | Action::NextShot) {
                return; // Up/Down only mean something for screenshots
            }
        }
        let ready = self.player.as_ref().map(|p| p.ready()).unwrap_or(false);
        match a {
            Action::PlayPause | Action::StepBack | Action::StepForward | Action::StepBack10 | Action::StepForward10 | Action::FirstFrame | Action::LastFrame | Action::SpeedDown | Action::SpeedUp | Action::ToggleAudio if !ready => {}
            Action::PlayPause => self.player.as_mut().unwrap().toggle_play(),
            Action::StepBack => self.player.as_mut().unwrap().step(-1),
            Action::StepForward => self.player.as_mut().unwrap().step(1),
            Action::StepBack10 => self.player.as_mut().unwrap().step(-10),
            Action::StepForward10 => self.player.as_mut().unwrap().step(10),
            Action::FirstFrame => {
                let p = self.player.as_mut().unwrap();
                p.pause();
                p.goto_frame(0);
            }
            Action::LastFrame => {
                let p = self.player.as_mut().unwrap();
                p.pause();
                let l = p.frame_count().saturating_sub(1);
                p.goto_frame(l);
            }
            Action::SpeedDown | Action::SpeedUp => {
                let p = self.player.as_mut().unwrap();
                let cur = SPEEDS.iter().position(|s| (s - p.clock.speed).abs() < 1e-9).unwrap_or(4);
                let n = if a == Action::SpeedUp { (cur + 1).min(SPEEDS.len() - 1) } else { cur.saturating_sub(1) };
                p.set_speed(SPEEDS[n]);
            }
            Action::ToggleAudio => {
                let p = self.player.as_mut().unwrap();
                if p.has_audio() {
                    let v = !p.audio_enabled;
                    p.set_audio_enabled(v);
                }
            }
            Action::Capture => self.begin_capture(),
            Action::Cancel => {
                // Esc: cancel a running capture first, then leave full screen, then close settings, else deselect
                if self.move_confirm.is_some() {
                    self.cancel_move_confirm();
                } else if self.move_failure.is_some() {
                    self.cancel_move_failure();
                } else if self.capture == CaptureState::Armed {
                    self.cancel_capture();
                } else if self.fullscreen {
                    self.exit_fullscreen();
                } else if self.welcome_open {
                    self.welcome_open = false;
                } else if self.settings_open {
                    self.settings_open = false;
                } else {
                    if self.rename.is_some() {
                        self.rename = None;
                    } else if self.delete_req.is_some() {
                        self.delete_req = None;
                    } else if !self.tile_sel.is_empty() {
                        self.tile_sel.clear();
                    } else {
                        self.editor.selected = None;
                        self.editor.tool = crate::editor::Editor::default_tool_for(self.edit_target());
                    }
                }
            }
            Action::AddFlag => {
                if let Some(id) = self.add_flag_here("") {
                    self.flag_editing = Some(id);
                    self.flag_edit_focus = true;
                }
            }
            Action::NextFlag => {
                self.next_flag();
            }
            Action::PrevFlag => {
                self.prev_flag();
            }
            Action::Undo => {
                if let Some(t) = self.edit_target() {
                    self.undo(t);
                }
            }
            Action::Redo => {
                if let Some(t) = self.edit_target() {
                    self.redo(t);
                }
            }
            Action::DeleteSelected => {
                if self.focus_mode == FocusMode::TileGrid {
                    // tile view: Delete removes the selected screenshots (after a confirmation)
                    let ids = self.tile_sel.ordered(&self.tile_order());
                    if !ids.is_empty() {
                        self.request_delete(ids);
                    }
                } else if let Some(t) = self.edit_target() {
                    self.delete_selected(t);
                }
            }
            Action::OpenVideo => self.open_video_dialog(),
            Action::OpenFolder => self.pick_folder(),
            Action::Save => self.request_save(),
            Action::ViewVideo => self.set_focus_mode(FocusMode::VideoOnly),
            Action::ViewVideoShot => self.set_focus_mode(FocusMode::VideoAndShot),
            Action::ViewShot => self.set_focus_mode(FocusMode::ScreenshotOnly),
            Action::ViewTiles => self.set_focus_mode(FocusMode::TileGrid),
            Action::ExportShot if self.focus_mode == FocusMode::TileGrid && !self.tile_sel.is_empty() => {
                let jpeg = self.settings.export.jpeg;
                self.export_selected(jpeg);
            }
            Action::ExportShot => {
                if let Some(i) = self.selected.filter(|&i| i < self.shots.len()) {
                    let jpeg = self.settings.export.jpeg;
                    let dir = self.export_dir();
                    match dir.map(|d| self.export_shot(i, jpeg, &d)) {
                        Some(Ok(p)) => self.toast(format!("Exported {}", p.display())),
                        Some(Err(e)) => self.toast(format!("Export failed: {e}")),
                        None => {}
                    }
                }
            }
            Action::OpenSettings => {
                self.exit_fullscreen(); // settings live in the normal window
                self.settings_open = !self.settings_open;
            }
            Action::ToggleFullscreen => self.toggle_fullscreen(),
            Action::ShowHelp => {
                self.exit_fullscreen();
                self.welcome_open = !self.welcome_open;
            }
            Action::PrevShot | Action::NextShot => {}
            Action::RenameShot => {
                // tile view: the one selected tile (several selected = ambiguous); otherwise the screenshot that is open
                let ids = self.tile_sel.ordered(&self.tile_order());
                if self.focus_mode == FocusMode::TileGrid && ids.len() > 1 {
                    self.toast("Select a single screenshot to rename it");
                } else {
                    let idx = if self.focus_mode == FocusMode::TileGrid && ids.len() == 1 { self.shot_index(&ids[0]) } else { self.selected.filter(|&i| i < self.shots.len()) };
                    match idx {
                        Some(i) => self.begin_rename(i),
                        None => self.toast("No screenshot to rename"),
                    }
                }
            }
            Action::CopyAnnotationsFromPrev => {
                if let Err(e) = self.copy_prev_annotations() {
                    self.toast(e);
                }
            }
            Action::ResetZoom => self.reset_zoom(),
        }
    }

    /// Export folder for the open video according to the settings.
    pub fn export_dir(&self) -> Option<std::path::PathBuf> {
        self.project.as_ref().map(|p| {
            let custom = self.settings.export.folder.as_deref().map(str::trim).map(|f| !f.is_empty()).unwrap_or(false);
            // v0.2: beside the virgin PNGs unless the user picked another folder
            if p.is_project_layout() && !custom { p.default_export_dir() } else { self.settings.export_dir(&p.folder) }
        })
    }
}
