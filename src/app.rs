//! Application shell: eframe `App`, global state, dock layout, menu and hotkeys.

use crate::browser::{default_start_dir, FolderBrowser};
use crate::player::Player;
use crate::playback::SPEEDS;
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
}

impl AppState {
    pub fn open_video(&mut self, path: PathBuf) {
        self.player = Some(Player::open(&self.ctx, path));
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
    st: AppState,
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
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        use egui::Key;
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
