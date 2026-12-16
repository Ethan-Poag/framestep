//! Executing hotkey actions. Both real key presses and tests go through `run_action`.

use crate::app::{AppState, FocusMode};
use crate::hotkeys::Action;
use crate::playback::SPEEDS;
use crate::state_shots::CaptureState;

impl AppState {
    pub fn tip(&self, text: &str, a: Action) -> String {
        self.settings.hotkeys.tip(text, a)
    }

    fn editing_shot(&self) -> Option<usize> {
        if self.focus_mode == FocusMode::ScreenshotOnly {
            self.selected.filter(|&i| i < self.shots.len())
        } else {
            None
        }
    }

    pub fn set_focus_mode(&mut self, m: FocusMode) {
        self.focus_mode = m;
        self.auto_return.cancel();
        self.cancel_capture();
    }

    /// A key press: look it up in the (user-configurable) hotkey map and run the action.
    pub fn dispatch_key(&mut self, key: egui::Key, ctrl: bool, shift: bool, alt: bool) -> Option<Action> {
        let a = self.settings.hotkeys.action_for(key, ctrl, shift, alt)?;
        self.run_action(a);
        Some(a)
    }

    pub fn run_action(&mut self, a: Action) {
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
                if self.capture == CaptureState::Armed {
                    self.cancel_capture();
                } else if self.fullscreen {
                    self.exit_fullscreen();
                } else if self.settings_open {
                    self.settings_open = false;
                } else {
                    self.editor.selected = None;
                    self.editor.tool = crate::editor::Tool::Select;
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
                if let Some(i) = self.editing_shot() {
                    self.undo(i);
                }
            }
            Action::Redo => {
                if let Some(i) = self.editing_shot() {
                    self.redo(i);
                }
            }
            Action::DeleteSelected => {
                if let Some(i) = self.editing_shot() {
                    self.delete_selected(i);
                }
            }
            Action::ViewVideo => self.set_focus_mode(FocusMode::VideoOnly),
            Action::ViewVideoShot => self.set_focus_mode(FocusMode::VideoAndShot),
            Action::ViewShot => self.set_focus_mode(FocusMode::ScreenshotOnly),
            Action::ViewTiles => self.set_focus_mode(FocusMode::TileGrid),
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
            Action::ResetZoom => self.reset_zoom(),
        }
    }

    /// Export folder for the open video according to the settings.
    pub fn export_dir(&self) -> Option<std::path::PathBuf> {
        self.project.as_ref().map(|p| self.settings.export_dir(&p.folder))
    }
}
