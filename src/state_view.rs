//! Full-screen video mode and zoom state of `AppState`.

use crate::app::{AppState, FocusMode};
use crate::view::ViewTransform;

/// Which zoom/pan state a video pane uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewSlot {
    Windowed,
    Fullscreen,
}

impl AppState {
    pub fn view(&self, slot: ViewSlot) -> ViewTransform {
        match slot {
            ViewSlot::Windowed => self.video_view,
            ViewSlot::Fullscreen => self.fs_view,
        }
    }

    pub fn set_view(&mut self, slot: ViewSlot, v: ViewTransform) {
        match slot {
            ViewSlot::Windowed => self.video_view = v,
            ViewSlot::Fullscreen => self.fs_view = v,
        }
    }

    /// Zoom state of whatever the user is currently looking at.
    pub fn active_view(&self) -> ViewTransform {
        if self.fullscreen {
            return self.fs_view;
        }
        match self.focus_mode {
            FocusMode::ScreenshotOnly => self.shot_view,
            FocusMode::VideoOnly | FocusMode::VideoAndShot => self.video_view,
            FocusMode::TileGrid => ViewTransform::default(),
        }
    }

    pub fn active_view_zoomed(&self) -> bool {
        self.active_view().is_zoomed()
    }

    /// Fit-to-view for the view being looked at.
    pub fn reset_zoom(&mut self) {
        if self.fullscreen {
            self.fs_view.reset();
        } else {
            match self.focus_mode {
                FocusMode::ScreenshotOnly => self.shot_view.reset(),
                FocusMode::VideoOnly | FocusMode::VideoAndShot => self.video_view.reset(),
                FocusMode::TileGrid => {}
            }
        }
    }

    /// Show only the video, filling the screen. The normal window state (dock layout, focus mode,
    /// the windowed zoom) is left completely untouched, so leaving restores it exactly; full screen has its own
    /// zoom state that starts at fit.
    pub fn enter_fullscreen(&mut self) {
        if self.fullscreen || self.player.is_none() {
            return;
        }
        self.fullscreen = true;
        self.fs_view.reset();
        self.fs_last_activity = self.now;
        self.space_pending = None;
    }

    pub fn exit_fullscreen(&mut self) {
        if self.fullscreen {
            self.fullscreen = false;
            self.space_pending = None;
        }
    }

    pub fn toggle_fullscreen(&mut self) {
        if self.fullscreen {
            self.exit_fullscreen();
        } else {
            self.enter_fullscreen();
        }
    }
}
