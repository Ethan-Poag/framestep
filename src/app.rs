//! Application shell: eframe `App`, global state, dock layout, menu, hotkey dispatch, settings.

use crate::browser::{default_start_dir, FolderBrowser};
use crate::hotkeys::{Action, KeyBinding};
use crate::player::Player;
use crate::settings::{Settings, Theme};
use crate::shots::AutoReturn;
use crate::state_shots::{CaptureState, ShotEntry};
use crate::ui::{default_layout, layout_is_valid, Tab, Viewer};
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
    pub fn action(self) -> Action {
        match self {
            FocusMode::VideoOnly => Action::ViewVideo,
            FocusMode::VideoAndShot => Action::ViewVideoShot,
            FocusMode::ScreenshotOnly => Action::ViewShot,
            FocusMode::TileGrid => Action::ViewTiles,
        }
    }
}

/// Which pane the arrow keys control.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PaneFocus {
    #[default]
    Video,
    Shots,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WelcomeTab {
    #[default]
    Guide,
    Shortcuts,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Welcome,
    Hotkeys,
    Stamp,
    Export,
    Annotations,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FolderTarget {
    Browser,
    ExportFolder,
    /// Where to copy the video into a new project folder (after moving it failed).
    ProjectCopy,
}

pub struct AppState {
    pub ctx: egui::Context,
    pub browser: FolderBrowser,
    pub player: Option<Player>,
    pub focus_mode: FocusMode,
    pub folder_dialog: Option<(FolderTarget, Receiver<Option<PathBuf>>)>,
    // ---- settings (M5) ----
    pub settings: Settings,
    pub settings_dir: PathBuf,
    pub settings_dirty_since: Option<f64>,
    pub settings_open: bool,
    pub settings_tab: SettingsTab,
    pub rebinding: Option<Action>,
    /// (action being bound, new binding, action that already uses it)
    pub rebind_conflict: Option<(Action, KeyBinding, Action)>,
    pub settings_preview: Option<egui::TextureHandle>,
    pub confirm_reset_settings: bool,
    last_browser_dir: PathBuf,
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
    pub tex_cache: std::collections::HashMap<(String, u64, bool), (egui::TextureHandle, u64)>,
    pub tile_cache: std::collections::HashMap<(String, u64, bool), (egui::TextureHandle, u64)>,
    // ---- v0.3: tile multi-selection, rename, delete ----
    pub tile_sel: crate::tile_select::TileSelection,
    pub rename: Option<crate::state_ops::RenameState>,
    pub delete_req: Option<crate::state_ops::DeleteRequest>,
    /// A message the user must acknowledge (e.g. files that could not be moved to the Recycle Bin).
    pub notice: Option<(String, String)>,
    /// Annotations put on the clipboard by the right-click menu ("Copy").
    pub annotation_clipboard: Vec<crate::annotations::Annotation>,
    /// Moves one file to the Recycle Bin / Trash (replaceable in tests).
    pub trasher: fn(&std::path::Path) -> Result<(), String>,
    /// Last annotation overlay texture (vectors rendered at screen resolution) and the parameters it was rendered for.
    pub overlay_cache: Option<(OverlayKey, egui::TextureHandle)>,
    pub editor: crate::editor::Editor,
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
    // ---- zoom / full screen (v0.1.2) ----
    /// Display-only zoom/pan of the video in the normal layout, of the screenshot editor, and of the full-screen video.
    pub video_view: crate::view::ViewTransform,
    pub shot_view: crate::view::ViewTransform,
    pub fs_view: crate::view::ViewTransform,
    pub fullscreen: bool,
    /// Time of the last mouse activity in full screen (the overlay hides ~2 s after it).
    pub fs_last_activity: f64,
    /// Which pane the arrow keys control when both the video and the screenshots are visible.
    pub pane_focus: PaneFocus,
    /// Layout to restore after a capture that had to switch to the split view.
    pub capture_prev_mode: Option<FocusMode>,
    pub welcome_open: bool,
    pub about_open: bool,
    pub about_tab: crate::ui::about::AboutTab,
    pub update_state: crate::state_update::UpdateState,
    pub update_dialog_open: bool,
    pub update_rt: crate::state_update::UpdateRuntime,
    pub welcome_tab: WelcomeTab,
    /// Space was pressed while zoomed: Some(false) = waiting (play/pause fires on release), Some(true) = used for panning.
    pub space_pending: Option<bool>,
    // ---- v0.2 projects ----
    /// Annotations drawn on paused video frames of the open project, by exact frame number.
    pub frame_annotations: std::collections::BTreeMap<usize, Vec<crate::annotations::Annotation>>,
    /// Bumped whenever any video-frame annotation changes (invalidates the video overlay texture).
    pub frame_rev: u64,
    pub video_overlay_cache: Option<(OverlayKey, egui::TextureHandle)>,
    /// Time of the last `Screenshots/` rescan.
    pub last_rescan: f64,
    /// (name, size, mtime) of the PNGs in `Screenshots/` at the last scan: the periodic rescan is skipped while it is unchanged.
    pub scan_sig: Vec<(String, u64, u128)>,
    /// "Create a project folder and move the video into it?" waiting for an answer.
    pub move_confirm: Option<crate::state_open::MoveConfirm>,
    /// Moving failed (nothing was changed): offer the verified copy instead.
    pub move_failure: Option<crate::state_open::MoveFailure>,
    pub video_dialog: Option<Receiver<Option<PathBuf>>>,
    /// The Save button / Ctrl+S: request flag, confirmation and failures.
    pub save: crate::state_save::SaveUi,
}

/// (shot id, revision, canvas w, h, scale x, scale y, offset x, offset y) in hundredths.
pub type OverlayKey = (String, u64, u32, u32, i64, i64, i64, i64);

pub fn apply_theme(ctx: &egui::Context, t: Theme) {
    ctx.set_theme(match t {
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
        Theme::System => egui::ThemePreference::System,
    });
}

impl AppState {
    /// Advance time-based behaviour: the auto-return to the tile grid, toasts, deferred saves.
    pub fn update_timers(&mut self, now: f64) {
        self.now = now;
        if !self.flags_checked && self.player.as_ref().map(|p| p.ready()).unwrap_or(false) {
            self.flags_checked = true;
            self.check_flags_against_video();
        }
        self.flush_dirty_if_idle(now);
        self.sync_edit_target();
        self.rescan_if_due(now);
        if self.auto_return.expired(now) {
            self.focus_mode = FocusMode::TileGrid;
        }
        if matches!(&self.toast, Some((_, t)) if *t < now) {
            self.toast = None;
        }
        // remember the last folder
        if self.browser.dir != self.last_browser_dir {
            self.last_browser_dir = self.browser.dir.clone();
            self.settings.last_folder = Some(self.browser.dir.display().to_string());
            self.mark_settings_dirty();
        }
        self.save_settings_if_due(now);
    }

    /// How often `Screenshots/` is re-read while the app is idle (seconds).
    pub const RESCAN_INTERVAL: f64 = 2.0;

    /// Periodic rescan of `Screenshots/` (renames, deletions and files added outside FrameStep), only while nothing
    /// is being dragged, drawn or typed.
    fn rescan_if_due(&mut self, now: f64) {
        if now - self.last_rescan < Self::RESCAN_INTERVAL || !self.project.as_ref().map(|p| p.is_project_layout()).unwrap_or(false) {
            return;
        }
        let ed = &self.editor;
        if ed.drag.is_some() || ed.draft.is_some() || ed.inline_edit.is_some() || self.capture_drag.is_some() {
            return;
        }
        self.last_rescan = now;
        if self.screenshots_signature() != self.scan_sig {
            self.rescan_shots();
        }
    }

    pub fn mark_settings_dirty(&mut self) {
        if self.settings_dirty_since.is_none() {
            self.settings_dirty_since = Some(self.now);
        }
    }

    fn save_settings_if_due(&mut self, now: f64) {
        if matches!(self.settings_dirty_since, Some(t) if now - t > 0.6) {
            self.save_settings_now();
        }
    }

    pub fn save_settings_now(&mut self) {
        self.settings_dirty_since = None;
        if let Err(e) = self.settings.save_to(&self.settings_dir) {
            let m = format!("Cannot save settings: {e}");
            self.toast(m);
        }
    }

    /// Editor defaults (new-object colour/width/size) <-> settings.
    pub fn sync_editor_from_settings(&mut self) {
        self.editor.color = self.settings.annotation.color;
        self.editor.width = self.settings.annotation.width;
        self.editor.text_size = self.settings.annotation.text_size;
    }

    pub fn sync_settings_from_editor(&mut self) {
        let a = &mut self.settings.annotation;
        if a.color != self.editor.color || a.width != self.editor.width || a.text_size != self.editor.text_size {
            a.color = self.editor.color;
            a.width = self.editor.width;
            a.text_size = self.editor.text_size;
            self.mark_settings_dirty();
        }
    }

    pub fn open_video(&mut self, path: PathBuf) {
        self.player = Some(Player::open(&self.ctx, path));
        if let Some(p) = self.player.as_mut() {
            p.audio_enabled = self.settings.audio_default;
        }
        self.capture = CaptureState::Idle;
        self.video_view.reset();
        self.auto_return.cancel();
        self.commit_inline_edit();
        self.flush_dirty();
        self.load_project_for_player();
        self.load_flags();
        self.flags_checked = false;
        if self.shots.is_empty() && self.focus_mode != FocusMode::VideoOnly {
            self.focus_mode = FocusMode::VideoOnly;
        }
    }

    /// Native folder dialog on a helper thread so the UI keeps running.
    pub fn pick_folder(&mut self) {
        self.pick_folder_for(FolderTarget::Browser);
    }

    pub fn pick_folder_for(&mut self, target: FolderTarget) {
        if self.folder_dialog.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let start = match target {
            FolderTarget::Browser => self.browser.dir.clone(),
            FolderTarget::ExportFolder => self.export_dir().unwrap_or_else(|| self.browser.dir.clone()),
            FolderTarget::ProjectCopy => self.move_failure.as_ref().and_then(|f| f.path.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| self.browser.dir.clone()),
        };
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = rfd::FileDialog::new().set_directory(start).set_title("Choose a folder").pick_folder();
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.folder_dialog = Some((target, rx));
    }
}

pub struct FrameStepApp {
    dock: DockState<Tab>,
    pub st: AppState,
    last_layout_check: f64,
    fs_applied: bool,
    popup_open_prev: bool,
}

impl FrameStepApp {
    /// `arg` may be a video file (opens it and browses its folder) or a folder.
    pub fn new(ctx: &egui::Context, arg: Option<PathBuf>, start_frame: Option<usize>) -> Self {
        // the real program: a video given on the command line goes through the project flow (confirm, create project)
        Self::build(ctx, arg, start_frame, crate::settings::config_dir(), true)
    }

    /// Like `new`, but with settings in a throw-away folder (used by tests).
    pub fn new_for_test(ctx: &egui::Context, arg: Option<PathBuf>, start_frame: Option<usize>) -> Self {
        // a fresh, unique folder per call (process ids repeat, e.g. under wine, and tests save settings)
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("framestep-test-config-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = Self::new_with_settings_dir(ctx, arg, start_frame, dir);
        // tests must not fill the real Recycle Bin / Trash
        app.st.trasher = crate::shot_ops::delete_permanently;
        app
    }

    /// Opens the video directly (no project folder is created for a loose video; a video inside a v0.2 project
    /// still loads that project). Use `request_open_video` for the full user flow.
    pub fn new_with_settings_dir(ctx: &egui::Context, arg: Option<PathBuf>, start_frame: Option<usize>, settings_dir: PathBuf) -> Self {
        Self::build(ctx, arg, start_frame, settings_dir, false)
    }

    fn build(ctx: &egui::Context, arg: Option<PathBuf>, start_frame: Option<usize>, settings_dir: PathBuf, via_project: bool) -> Self {
        let settings = Settings::load_from(&settings_dir);
        let remembered = settings.last_folder.as_ref().map(PathBuf::from).filter(|p| p.is_dir());
        let (dir, video) = match arg {
            Some(p) if p.is_file() => (p.parent().map(|d| if d.as_os_str().is_empty() { PathBuf::from(".") } else { d.to_path_buf() }).unwrap_or_else(default_start_dir), Some(p)),
            Some(p) if p.is_dir() => (p, None),
            _ => (remembered.unwrap_or_else(default_start_dir), None),
        };
        apply_theme(ctx, settings.theme);
        ctx.set_zoom_factor(settings.ui_scale);
        let browser = FolderBrowser::new(ctx, dir);
        let dock = settings
            .layout
            .as_ref()
            .and_then(|v| serde_json::from_value::<DockState<Tab>>(v.clone()).ok())
            .filter(layout_is_valid)
            .unwrap_or_else(default_layout);
        let mut st = AppState {
            ctx: ctx.clone(),
            last_browser_dir: browser.dir.clone(),
            browser,
            player: None,
            focus_mode: FocusMode::VideoOnly,
            folder_dialog: None,
            settings,
            settings_dir,
            settings_dirty_since: None,
            settings_open: false,
            settings_tab: SettingsTab::General,
            rebinding: None,
            rebind_conflict: None,
            settings_preview: None,
            confirm_reset_settings: false,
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
            tile_sel: Default::default(),
            rename: None,
            delete_req: None,
            notice: None,
            annotation_clipboard: vec![],
            trasher: crate::shot_ops::trash_file,
            overlay_cache: None,
            editor: Default::default(),
            flags: Default::default(),
            flag_editing: None,
            saved_frame_count: 0,
            flag_ctx: None,
            flag_ctx_frame: 0,
            flag_edit_focus: false,
            flags_checked: false,
            capture_drag: None,
            video_view: Default::default(),
            shot_view: Default::default(),
            fs_view: Default::default(),
            fullscreen: false,
            fs_last_activity: 0.0,
            pane_focus: PaneFocus::Video,
            capture_prev_mode: None,
            welcome_open: false,
            about_open: false,
            about_tab: Default::default(),
            update_state: Default::default(),
            update_dialog_open: false,
            update_rt: Default::default(),
            welcome_tab: WelcomeTab::Guide,
            space_pending: None,
            frame_annotations: Default::default(),
            frame_rev: 0,
            video_overlay_cache: None,
            last_rescan: 0.0,
            scan_sig: vec![],
            move_confirm: None,
            move_failure: None,
            video_dialog: None,
            save: Default::default(),
        };
        st.sync_editor_from_settings();
        st.welcome_open = st.settings.show_welcome;
        if let Some(v) = video {
            let v = crate::clean_canonical(&v);
            if via_project {
                st.request_open_video(v);
            } else {
                st.open_video(v);
            }
            if let Some(p) = st.player.as_mut() {
                p.goto_on_open = start_frame;
            }
        }
        Self { dock, st, last_layout_check: 0.0, fs_applied: false, popup_open_prev: false }
    }

    /// Dispatch key presses through the rebindable hotkey map.
    fn hotkeys(&mut self, ctx: &egui::Context) {
        // Save is the one shortcut that also works while typing (a text field or the in-place editor has focus): the
        // text being typed is committed first. It uses the rebindable binding, so only a Ctrl/Alt/Shift combination that
        // the user chose can fire it - a plain letter bound to Save would type instead.
        if self.st.rebinding.is_none() {
            if let Some(b) = self.st.settings.hotkeys.binding(Action::Save) {
                let typing = ctx.egui_wants_keyboard_input() || self.st.editor.inline_edit.is_some();
                let hit = ctx.input(|i| {
                    i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                        if b.matches(*key, modifiers.command, modifiers.shift, modifiers.alt)))
                });
                if hit && typing && (b.ctrl || b.alt) {
                    self.st.request_save();
                }
            }
        }
        // typing (also in the in-place canvas editor) must never trigger single-key hotkeys
        if self.st.rebinding.is_some() || ctx.egui_wants_keyboard_input() || self.st.editor.inline_edit.is_some() {
            return;
        }
        let events: Vec<(egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed, repeat, modifiers, .. } => Some((*key, *pressed, *repeat, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, pressed, repeat, m) in events {
            // Space doubles as the "pan" modifier (Space + drag) when the view is zoomed in: then its
            // normal action (play/pause) is held back until release and skipped if a pan happened.
            if key == egui::Key::Space && !m.any() {
                if pressed && !repeat && self.st.active_view_zoomed() {
                    self.st.space_pending = Some(false);
                    continue;
                }
                if pressed && repeat && self.st.space_pending.is_some() {
                    continue;
                }
                if !pressed {
                    if let Some(panned) = self.st.space_pending.take() {
                        if !panned {
                            self.st.dispatch_key(key, false, false, false);
                        }
                    }
                    continue;
                }
            }
            // Esc that closes an open menu (right-click menus) belongs to the menu, not to "cancel / deselect"
            if key == egui::Key::Escape && (self.popup_open_prev || egui::Popup::is_any_open(ctx)) {
                continue;
            }
            // Ctrl+A in the tile view selects every screenshot (this function is skipped while a text field has focus)
            if key == egui::Key::A && pressed && !repeat && m.command && !m.shift && !m.alt && self.st.focus_mode == FocusMode::TileGrid {
                self.st.select_all_tiles();
                continue;
            }
            if key == egui::Key::Enter && pressed && !repeat && !m.any() {
                // Enter on a selected text annotation edits it in place (the key must not also reach the new TextEdit)
                if self.st.enter_inline_on_selected() {
                    ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                }
                continue;
            }
            if pressed {
                // OS key auto-repeat only makes sense for frame stepping; toggles (F11, Esc, Space, ...) must fire once
                if repeat {
                    let a = self.st.settings.hotkeys.action_for(key, m.command, m.shift, m.alt);
                    if !matches!(a, Some(Action::StepBack | Action::StepForward | Action::StepBack10 | Action::StepForward10)) {
                        continue;
                    }
                }
                self.st.dispatch_key(key, m.command, m.shift, m.alt);
            }
        }
    }

    /// Only the real program (not tests) asks GitHub for updates at start-up.
    pub fn enable_startup_update_check(&mut self) {
        self.st.update_rt.startup_check_enabled = true;
    }

    pub fn dock_state(&self) -> &DockState<Tab> {
        &self.dock
    }

    pub fn set_dock(&mut self, d: DockState<Tab>) {
        self.dock = d;
    }

    /// The Save button: the same flush as `on_exit` (layout included), then the confirmation / error state is set.
    /// Nothing about the window layout, view mode or full-screen state changes.
    pub fn save_now(&mut self) -> Vec<crate::state_save::SaveFailure> {
        if let Some(v) = crate::ui::layout_to_json(&self.dock) {
            self.st.settings.layout = Some(v);
        }
        self.st.save_now()
    }

    /// Everything `on_exit` does: save pending edits, the layout and the settings.
    pub fn save_all(&mut self) {
        self.st.flush_dirty();
        if let Some(v) = crate::ui::layout_to_json(&self.dock) {
            self.st.settings.layout = Some(v);
        }
        self.st.save_settings_now();
    }

    fn persist_layout(&mut self, now: f64) {
        if now - self.last_layout_check < 1.5 {
            return;
        }
        self.last_layout_check = now;
        if let Some(v) = crate::ui::layout_to_json(&self.dock) {
            if self.st.settings.layout.as_ref() != Some(&v) {
                self.st.settings.layout = Some(v);
                self.st.mark_settings_dirty();
            }
        }
    }
}

impl eframe::App for FrameStepApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.run_ui(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_all();
    }
}

impl FrameStepApp {
    /// One UI pass (what `eframe::App::ui` does; separate so tests can drive it with synthetic input).
    pub fn run_ui(&mut self, ui: &mut egui::Ui) {
        self.run_ui_inner(ui);
        if self.st.save.requested {
            self.save_now();
        }
        // egui closes a menu on Esc before our hotkeys run: remember whether one was open at the end of the last pass
        self.popup_open_prev = egui::Popup::is_any_open(ui.ctx());
    }

    fn run_ui_inner(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Background work
        self.st.browser.poll(&ctx);
        if let Some((target, rx)) = &self.st.folder_dialog {
            let target = *target;
            match rx.try_recv() {
                Ok(Some(p)) => {
                    self.st.folder_dialog = None;
                    match target {
                        FolderTarget::Browser => self.st.open_folder(p),
                        FolderTarget::ProjectCopy => {
                            if let Some(f) = self.st.move_failure.clone() {
                                self.st.copy_into_project(f.path, &p);
                            }
                        }
                        FolderTarget::ExportFolder => {
                            self.st.settings.export.folder = Some(p.display().to_string());
                            self.st.mark_settings_dirty();
                        }
                    }
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => self.st.folder_dialog = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.st.video_dialog {
            match rx.try_recv() {
                Ok(Some(p)) => {
                    self.st.video_dialog = None;
                    self.st.request_open_video(p);
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => self.st.video_dialog = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        // files dropped onto the window: a video opens (project flow), a folder opens its project or is browsed
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(first) = dropped.first() {
            if dropped.len() > 1 {
                self.st.toast(format!("{} files dropped - opening the first one", dropped.len()));
            }
            self.st.handle_dropped(first.clone());
        }
        let now = ctx.input(|i| i.time);
        self.st.update_timers(now);
        self.persist_layout(now);
        if self.st.project.as_ref().map(|p| p.is_project_layout()).unwrap_or(false) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(AppState::RESCAN_INTERVAL));
        }
        if self.st.auto_return.pending() || self.st.toast.is_some() || self.st.settings_dirty_since.is_some() || self.st.save.flash_active(now) || self.st.save.toast_active(now) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.st.poll_update();
        if self.st.update_rt.close_requested {
            self.save_all();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.st.gc_textures(&ctx);
        self.hotkeys(&ctx);
        if let Some(p) = self.st.player.as_mut() {
            p.tick();
        }

        // the OS window follows the full-screen state
        if self.st.fullscreen != self.fs_applied {
            self.fs_applied = self.st.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.st.fullscreen));
        }
        if self.st.fullscreen {
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(egui::Color32::BLACK)).show(ui, |ui| crate::ui::fullscreen::show(ui, &mut self.st));
            return;
        }

        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    let tip = self.st.tip("Open Video…", Action::OpenVideo);
                    if ui.button(tip).clicked() {
                        self.st.open_video_dialog();
                        ui.close();
                    }
                    let tip = self.st.tip("Open Folder…", Action::OpenFolder);
                    if ui.button(tip).clicked() {
                        self.st.pick_folder();
                        ui.close();
                    }
                    let tip = self.st.tip("Save", Action::Save);
                    if ui.button(tip).clicked() {
                        self.st.request_save();
                        ui.close();
                    }
                    let tip = self.st.tip("Settings…", Action::OpenSettings);
                    if ui.button(tip).clicked() {
                        self.st.settings_open = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("View", |ui| {
                    for m in FocusMode::ALL {
                        let label = self.st.tip(m.label(), m.action());
                        if ui.radio(self.st.focus_mode == m, label).clicked() {
                            self.st.set_focus_mode(m);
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
                    let tip = self.st.tip("How to use FrameStep (welcome guide)…", Action::ShowHelp);
                    if ui.button(tip).clicked() {
                        self.st.welcome_open = true;
                        self.st.welcome_tab = WelcomeTab::Guide;
                        ui.close();
                    }
                    if ui.button("Check for updates…").clicked() {
                        self.st.check_for_updates(true);
                        ui.close();
                    }
                    if ui.button("Keyboard shortcuts…").clicked() {
                        self.st.settings_open = true;
                        self.st.settings_tab = SettingsTab::Hotkeys;
                        ui.close();
                    }
                    ui.label("Drag panel titles to rearrange the layout.");
                    ui.label("Settings are stored in:");
                    ui.weak(self.st.settings_dir.display().to_string());
                    ui.separator();
                    if ui.button(format!("About FrameStep {}…", env!("CARGO_PKG_VERSION"))).clicked() {
                        self.st.about_open = true;
                        ui.close();
                    }
                });
                // always visible, right-aligned: it takes no room from the panels below
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::ui::save_button::button(ui, &self.st) {
                        self.st.request_save();
                    }
                    crate::ui::save_button::status_label(ui, &self.st);
                });
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let mut style = egui_dock::Style::from_egui(ui.style().as_ref());
            // a panel can't be dragged narrower than this (px); the browser tiles stack below ~230 px
            style.separator.extra = 190.0;
            DockArea::new(&mut self.dock).style(style).show_inside(ui, &mut Viewer { st: &mut self.st });
        });
        crate::ui::settings_window::show(&ctx, &mut self.st);
        crate::ui::welcome::show(&ctx, &mut self.st);
        crate::ui::update_dialog::show(&ctx, &mut self.st);
        crate::ui::about::show(&ctx, &mut self.st);
        crate::ui::project_dialogs::show(&ctx, &mut self.st);
        crate::ui::shot_dialogs::show(&ctx, &mut self.st);
        crate::ui::project_dialogs::drop_overlay(&ctx);
    }
}
