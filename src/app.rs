//! Application shell: eframe `App`, global state, dock layout, menu and hotkeys.

use crate::browser::{default_start_dir, FolderBrowser};
use crate::player::Player;
use crate::playback::SPEEDS;
use crate::shots::AutoReturn;
use crate::state_shots::{CaptureState, ShotEntry};
use crate::ui::{default_layout, Tab, Viewer};
use egui_dock::{DockArea, DockState};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FocusMode {
    VideoOnly,
    VideoAndShot,
    ScreenshotOnly,
    TileGrid,
}

impl FocusMode {
    pub const ALL: [FocusMode; 4] = [FocusMode::VideoOnly, FocusMode::VideoAndShot, FocusMode::ScreenshotOnly, FocusMode::TileGrid];
    pub fn label(self) -> &'static str {
        match self {
            FocusMode::VideoOnly => "Video",
            FocusMode::VideoAndShot => "Video + last screenshot",
            FocusMode::ScreenshotOnly => "Screenshot",
            FocusMode::TileGrid => "Tile grid",
        }
    }
}

pub struct AppState {
    pub ctx: egui::Context,
    pub browser: FolderBrowser,
    pub player: Option<Player>,
    pub focus_mode: FocusMode,
    folder_dialog: Option<Receiver<Option<PathBuf>>>,
    // ---- screenshots (M2) ----
    pub project: Option<crate::project::Project>,
    pub shots: Vec<ShotEntry>,
    pub selected: Option<usize>,
    pub capture: CaptureState,
    pub auto_return: AutoReturn,
    /// Seconds (egui time) of the current frame; used for timers and toasts.
    pub now: f64,
    pub toast: Option<(String, f64)>,
    /// Where the video was drawn last frame (screen coordinates) - used by tests/automation.
    pub video_rect: Option<egui::Rect>,
    pub tex_cache: std::collections::HashMap<(String, u64), (egui::TextureHandle, u64)>,
    pub tile_cache: std::collections::HashMap<(String, u64), (egui::TextureHandle, u64)>,
    pub confirm_delete: Option<usize>,
    pub editor: crate::editor::Editor,
    pub export_jpeg: bool,
    // ---- flags (M4) ----
    pub flags: crate::flags::Flags,
    pub flag_editing: Option<u32>,
    pub saved_frame_count: usize,
    /// Flag that a right-click on the timeline refers to (marker under the pointer).
    pub flag_ctx: Option<u32>,
    pub flag_ctx_frame: usize,
    pub flag_edit_focus: bool,
    pub flags_checked: bool,
    /// Region being dragged while capturing: (press, current) in screen coordinates.
    pub capture_drag: Option<(egui::Pos2, egui::Pos2)>,
}

impl AppState {
    /// Advance time-based behaviour: the auto-return to the tile grid and toast expiry.
    pub fn update_timers(&mut self, now: f64) {
        self.now = now;
        if !self.flags_checked && self.player.as_ref().map(|p| p.ready()).unwrap_or(false) {
            self.flags_checked = true;
            self.check_flags_against_video();
        }
        self.flush_dirty_if_idle(now);
        if self.auto_return.expired(now) {
            self.focus_mode = FocusMode::TileGrid;
        }
        if matches!(&self.toast, Some((_, t)) if *t < now) {
            self.toast = None;
        }
    }

    pub fn open_video(&mut self, path: PathBuf) {
        self.player = Some(Player::open(&self.ctx, path));
        self.capture = CaptureState::Idle;
        self.auto_return.cancel();
        self.load_project_for_player();
        self.load_flags();
        self.flags_checked = false;
        if self.shots.is_empty() && self.focus_mode != FocusMode::VideoOnly {
            self.focus_mode = FocusMode::VideoOnly;
        }
    }

    /// Native folder dialog on a helper thread so the UI keeps running.
    pub fn pick_folder(&mut self) {
        if self.folder_dialog.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let start = self.browser.dir.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = rfd::FileDialog::new().set_directory(start).set_title("Choose a folder of videos").pick_folder();
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.folder_dialog = Some(rx);
    }
}

pub struct FrameStepApp {
    dock: DockState<Tab>,
    pub st: AppState,
}

impl FrameStepApp {
    /// `arg` may be a video file (opens it and browses its folder) or a folder.
    pub fn new(ctx: &egui::Context, arg: Option<PathBuf>, start_frame: Option<usize>) -> Self {
        let (dir, video) = match arg {
            Some(p) if p.is_file() => (p.parent().map(|d| if d.as_os_str().is_empty() { PathBuf::from(".") } else { d.to_path_buf() }).unwrap_or_else(default_start_dir), Some(p)),
            Some(p) if p.is_dir() => (p, None),
            _ => (default_start_dir(), None),
        };
        let mut st = AppState {
            ctx: ctx.clone(),
            browser: FolderBrowser::new(ctx, dir),
            player: None,
            focus_mode: FocusMode::VideoOnly,
            folder_dialog: None,
            project: None,
            shots: vec![],
            selected: None,
            capture: CaptureState::Idle,
            auto_return: AutoReturn::default(),
            now: 0.0,
            toast: None,
            video_rect: None,
            tex_cache: Default::default(),
            tile_cache: Default::default(),
            confirm_delete: None,
            editor: Default::default(),
            export_jpeg: false,
            flags: Default::default(),
            flag_editing: None,
            saved_frame_count: 0,
            flag_ctx: None,
            flag_ctx_frame: 0,
            flag_edit_focus: false,
            flags_checked: false,
            capture_drag: None,
        };
        if let Some(v) = video {
            st.open_video(crate::clean_canonical(&v));
            if let Some(p) = st.player.as_mut() {
                p.goto_on_open = start_frame;
            }
        }
        Self { dock: default_layout(), st }
    }

    fn hotkeys(&mut self, ctx: &egui::Context) {
        use egui::Key;
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) && self.st.capture == CaptureState::Armed {
            self.st.cancel_capture();
        }
        // annotation editing shortcuts (screenshot view only)
        if self.st.focus_mode == FocusMode::ScreenshotOnly {
            if let Some(idx) = self.st.selected.filter(|&i| i < self.st.shots.len()) {
                let (undo, redo, del, esc) = ctx.input(|i| {
                    (
                        i.key_pressed(Key::Z) && i.modifiers.command && !i.modifiers.shift,
                        (i.key_pressed(Key::Y) && i.modifiers.command) || (i.key_pressed(Key::Z) && i.modifiers.command && i.modifiers.shift),
                        i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                        i.key_pressed(Key::Escape),
                    )
                });
                if undo {
                    self.st.undo(idx);
                }
                if redo {
                    self.st.redo(idx);
                }
                if del {
                    self.st.delete_selected(idx);
                }
                if esc {
                    self.st.editor.selected = None;
                    self.st.editor.tool = crate::editor::Tool::Select;
                }
            }
        }
        let (fkey, nextf, prevf) = ctx.input(|i| (i.key_pressed(Key::F) && !i.modifiers.any(), i.key_pressed(Key::Period) && !i.modifiers.any(), i.key_pressed(Key::Comma) && !i.modifiers.any()));
        if fkey {
            if let Some(id) = self.st.add_flag_here("") {
                self.st.flag_editing = Some(id);
                self.st.flag_edit_focus = true;
            }
        }
        if nextf {
            self.st.next_flag();
        }
        if prevf {
            self.st.prev_flag();
        }
        if ctx.input(|i| i.key_pressed(Key::S) && !i.modifiers.any()) {
            self.st.begin_capture();
        }
        let Some(p) = self.st.player.as_mut() else { return };
        if !p.ready() {
            return;
        }
        let (space, left, right, home, end, slower, faster, mute, shift) = ctx.input(|i| {
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                i.key_pressed(Key::OpenBracket),
                i.key_pressed(Key::CloseBracket),
                i.key_pressed(Key::M),
                i.modifiers.shift,
            )
        });
        let jump = if shift { 10 } else { 1 };
        if space {
            p.toggle_play();
        }
        if left {
            p.step(-jump);
        }
        if right {
            p.step(jump);
        }
        if home {
            p.pause();
            p.goto_frame(0);
        }
        if end {
            p.pause();
            let l = p.frame_count().saturating_sub(1);
            p.goto_frame(l);
        }
        if slower || faster {
            let cur = SPEEDS.iter().position(|s| (s - p.clock.speed).abs() < 1e-9).unwrap_or(4);
            let n = if faster { (cur + 1).min(SPEEDS.len() - 1) } else { cur.saturating_sub(1) };
            p.set_speed(SPEEDS[n]);
        }
        if mute && p.has_audio() {
            let v = !p.audio_enabled;
            p.set_audio_enabled(v);
        }
    }
}

impl eframe::App for FrameStepApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Background work
        self.st.browser.poll(&ctx);
        if let Some(rx) = &self.st.folder_dialog {
            match rx.try_recv() {
                Ok(Some(p)) => {
                    self.st.folder_dialog = None;
                    self.st.browser.navigate(p);
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => self.st.folder_dialog = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let now = ctx.input(|i| i.time);
        self.st.update_timers(now);
        if self.st.auto_return.pending() || self.st.toast.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.st.gc_textures(&ctx);
        self.hotkeys(&ctx);
        if let Some(p) = self.st.player.as_mut() {
            p.tick();
        }

        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Open folder…").clicked() {
                        self.st.pick_folder();
                        ui.close();
                    }
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("View", |ui| {
                    for m in FocusMode::ALL {
                        if ui.radio_value(&mut self.st.focus_mode, m, m.label()).clicked() {
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Reset panel layout").clicked() {
                        self.dock = default_layout();
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    ui.label("Space  play / pause");
                    ui.label("Left / Right  previous / next frame (Shift: 10 frames)");
                    ui.label("Home / End  first / last frame");
                    ui.label("[ / ]  slower / faster");
                    ui.label("M  audio on / off");
                    ui.label("F  add a flag at this frame; . / ,  next / previous flag");
                    ui.label("S  take a screenshot (drag a rectangle; Esc cancels)");
                    ui.label("Drag the panel titles to rearrange the layout.");
                });
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let style = egui_dock::Style::from_egui(ui.style().as_ref());
            DockArea::new(&mut self.dock)
                .style(style)
                .show_inside(ui, &mut Viewer { st: &mut self.st });
        });
    }
}
