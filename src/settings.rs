//! Persistent user settings (JSON in the per-user config dir).
//!
//! * Windows: `%APPDATA%\FrameStep\settings.json`
//! * Linux:   `$XDG_CONFIG_HOME/framestep/settings.json` or `~/.config/framestep/settings.json`
//! * Override with the `FRAMESTEP_CONFIG_DIR` environment variable (used by tests).
//!
//! Every field has a default, unknown fields are ignored, and a corrupt file is moved to
//! `settings.json.bad` instead of breaking start-up.

use crate::annotations::Rgba;
use crate::hotkeys::Hotkeys;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];
    pub fn label(self) -> &'static str {
        match self {
            Corner::TopLeft => "Top left",
            Corner::TopRight => "Top right",
            Corner::BottomLeft => "Bottom left",
            Corner::BottomRight => "Bottom right",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StampSettings {
    /// Placeholders: {file} {filename} {time} {frame}
    pub template: String,
    pub corner: Corner,
    /// Font size as a unitless text size (1-20, same scale as annotation text; a fraction of the
    /// crop's shorter side); 0 = automatic (5.5 % of the shorter side, shrunk to fit the width).
    pub font_size: f32,
    /// Distance from the corner, in percent of the crop's shorter side.
    pub margin: f32,
    pub color: Rgba,
    pub background: bool,
    pub bg_color: Rgba,
}

impl Default for StampSettings {
    fn default() -> Self {
        Self {
            template: crate::shots::DEFAULT_STAMP_TEMPLATE.to_string(),
            corner: Corner::TopLeft,
            font_size: 0.0,
            margin: 2.0,
            color: [255, 255, 255, 255],
            background: true,
            bg_color: [0, 0, 0, 170],
        }
    }
}

/// Fixed output size, or a free shape with one side locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RatioMode {
    #[default]
    Fixed,
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LockAxis {
    Width,
    #[default]
    Height,
}

/// What happens to the focus window after a screenshot is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AfterCapture {
    #[default]
    Stay,
    OpenScreenshot,
}

/// How annotated exports are scaled. Image pixels are only ever *replicated* (nearest neighbour), never interpolated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ExportMode {
    /// Native resolution, exactly the crop's pixels (annotations drawn at native resolution).
    #[default]
    Native,
    /// Largest whole-number replication factor at which the crop fits the output size; centred on a W x H canvas
    /// (a border fills what the enlarged crop does not cover - only used when the user picks it).
    IntegerFit,
    /// Non-integer nearest-neighbour scale so the crop fills the output size (uneven pixel blocks).
    FillExactly,
}

impl ExportMode {
    pub const ALL: [ExportMode; 3] = [ExportMode::Native, ExportMode::IntegerFit, ExportMode::FillExactly];
    pub fn label(self) -> &'static str {
        match self {
            ExportMode::Native => "Native (1x, exact crop pixels)",
            ExportMode::IntegerFit => "Integer fit (whole-number pixel blocks)",
            ExportMode::FillExactly => "Fill exactly (uneven pixel blocks)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OutputPreset {
    #[default]
    Hd1080,
    Qhd1440,
    Uhd2160,
    Custom,
}

impl OutputPreset {
    pub const ALL: [OutputPreset; 4] = [OutputPreset::Hd1080, OutputPreset::Qhd1440, OutputPreset::Uhd2160, OutputPreset::Custom];
    pub fn label(self) -> &'static str {
        match self {
            OutputPreset::Hd1080 => "1920 x 1080",
            OutputPreset::Qhd1440 => "2560 x 1440",
            OutputPreset::Uhd2160 => "3840 x 2160",
            OutputPreset::Custom => "Custom",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    pub jpeg: bool,
    pub jpeg_quality: u8,
    /// Export folder; `None` = `<video folder>/.framestep/exports`. A relative path is relative to the video folder.
    pub folder: Option<String>,
    pub mode: ExportMode,
    /// Fixed W x H output (presets) or free shape with one locked side.
    pub ratio: RatioMode,
    pub preset: OutputPreset,
    /// Free ratio: which side is locked and its length in pixels.
    pub free_lock: LockAxis,
    pub free_px: u32,
    pub custom_w: u32,
    pub custom_h: u32,
    /// Colour of the border around the scaled crop on the output canvas.
    pub border: Rgba,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self { jpeg: false, jpeg_quality: 92, folder: None, mode: ExportMode::Native, ratio: RatioMode::Fixed, free_lock: LockAxis::Height, free_px: 1080, preset: OutputPreset::Hd1080, custom_w: 1920, custom_h: 1080, border: [24, 24, 24, 255] }
    }
}

impl ExportSettings {
    /// Output canvas size (W, H) for the non-native modes.
    pub fn output_size(&self) -> (u32, u32) {
        match self.preset {
            OutputPreset::Hd1080 => (1920, 1080),
            OutputPreset::Qhd1440 => (2560, 1440),
            OutputPreset::Uhd2160 => (3840, 2160),
            OutputPreset::Custom => (self.custom_w.clamp(16, 16384), self.custom_h.clamp(16, 16384)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnnotationDefaults {
    pub color: Rgba,
    /// Unitless stroke size (1-20; fraction of the crop's shorter side = size x 0.35 %).
    pub width: f32,
    /// Unitless text size (1-20; fraction of the shorter side = size x 1 %).
    pub text_size: f32,
}

impl Default for AnnotationDefaults {
    fn default() -> Self {
        Self { color: crate::annotations::DEFAULT_COLOR, width: crate::annotations::DEFAULT_STROKE_SIZE, text_size: crate::annotations::DEFAULT_TEXT_SIZE }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub theme: Theme,
    /// egui zoom factor (UI scale).
    pub ui_scale: f32,
    /// Audio on/off when a video is opened.
    pub audio_default: bool,
    /// Sample screenshots (and the video frame) with nearest-neighbour filtering when they are
    /// magnified past 100%, so on-screen pixels stay crisp squares instead of being interpolated.
    pub nearest_when_zoomed: bool,
    /// Show the welcome / how-to dialog when FrameStep starts (the dialog has a "Don't show this again" box).
    pub show_welcome: bool,
    /// Ask before moving a loose video into its own project folder (the dialog has a "Don't ask again" box).
    pub confirm_project_move: bool,
    /// Check GitHub for a newer release at start-up (at most once a day).
    pub auto_update_check: bool,
    /// Unix time of the last update check, and a version the user chose to skip.
    pub last_update_check: u64,
    pub skipped_version: Option<String>,
    /// After taking a screenshot: stay on the current view (default) or open the screenshot.
    pub after_capture: AfterCapture,
    /// v0.3: right after a capture the new screenshot's name is ready to type (inline field in the screenshot header, or a
    /// small bar over the video when no header is visible). Esc keeps the automatic name.
    pub rename_after_capture: bool,
    /// Seconds before the screenshot view returns to the tile grid after a capture (0 = never).
    pub auto_return_secs: f64,
    pub last_folder: Option<String>,
    pub stamp: StampSettings,
    pub export: ExportSettings,
    pub annotation: AnnotationDefaults,
    pub hotkeys: Hotkeys,
    /// Serialised egui_dock layout.
    pub layout: Option<serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            theme: Theme::Dark,
            ui_scale: 1.0,
            audio_default: true,
            nearest_when_zoomed: true,
            show_welcome: true,
            confirm_project_move: true,
            auto_update_check: true,
            last_update_check: 0,
            skipped_version: None,
            after_capture: AfterCapture::Stay,
            rename_after_capture: true,
            auto_return_secs: 20.0,
            last_folder: None,
            stamp: StampSettings::default(),
            export: ExportSettings::default(),
            annotation: AnnotationDefaults::default(),
            hotkeys: Hotkeys::default(),
            layout: None,
        }
    }
}

/// Settings format version. 4 = v0.3.0 green default annotation colour (one-time migration of the old default colour);
/// 3 = v0.2.0 size-3 text defaults (one-time migration of the old
/// default text size 6.0 -> 3.0); 2 = relative sizes (see docs/RELATIVE_SIZES.md); 1 stored pixels.
/// A file without a `version` field deserializes as the current version (struct-level
/// `#[serde(default)]`) and is therefore never migrated; v0.1.x always wrote `version`.
pub const SETTINGS_VERSION: u32 = 4;

/// The annotation colour of settings versions <= 3 (red). v0.3 replaces it with green only if the file still has it.
pub const V3_DEFAULT_COLOR: crate::annotations::Rgba = [255, 40, 40, 255];

/// Default `annotation.text_size` of settings format version 2 (v0.1.x).
pub const V2_DEFAULT_TEXT_SIZE: f32 = 6.0;

/// Reference crop shorter side (px) used to convert old pixel values in version-1 settings files.
pub const V1_REFERENCE_SHORT: f32 = 300.0;

/// Per-user configuration directory for FrameStep.
pub fn config_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("FRAMESTEP_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    #[cfg(windows)]
    {
        if let Some(a) = std::env::var_os("APPDATA") {
            return PathBuf::from(a).join("FrameStep");
        }
    }
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(x).join("framestep");
    }
    if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        return PathBuf::from(h).join(".config").join("framestep");
    }
    PathBuf::from(".framestep-config")
}

impl Settings {
    pub fn path_in(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    /// Load from `dir`. Missing file -> defaults. Corrupt file -> defaults, old file kept as `.bad`.
    pub fn load_from(dir: &Path) -> Settings {
        let path = Self::path_in(dir);
        let Ok(bytes) = std::fs::read(&path) else { return Settings::default() };
        match serde_json::from_slice::<Settings>(&bytes) {
            Ok(mut s) => {
                if s.version < SETTINGS_VERSION {
                    let from = s.version;
                    if s.version < 2 {
                        let raw: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
                        let _ = std::fs::copy(&path, path.with_extension("json.v1.bak"));
                        s.migrate_v1(&raw);
                    } else if from == 2 {
                        let bak = path.with_extension("json.v2.bak");
                        if !bak.exists() {
                            let _ = std::fs::copy(&path, bak);
                        }
                    }
                    if from < 3 {
                        s.migrate_v2_to_v3();
                    }
                    if from == 3 {
                        let bak = path.with_extension("json.v3.bak");
                        if !bak.exists() {
                            let _ = std::fs::copy(&path, bak);
                        }
                    }
                    s.migrate_v3_to_v4();
                    let _ = s.save_to(dir);
                }
                s.sanitize();
                s
            }
            Err(e) => {
                eprintln!("settings: {} is not valid ({e}); using defaults", path.display());
                let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                Settings::default()
            }
        }
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = Self::path_in(dir);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, path)
    }

    pub fn load() -> Settings {
        Self::load_from(&config_dir())
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&config_dir())
    }

    /// Convert pixel values of a version-1 file (only the fields that were present) to the
    /// relative units, assuming a 300 px reference crop. Defaults of absent fields are already new units.
    pub fn migrate_v1(&mut self, raw: &serde_json::Value) {
        use crate::annotations::{stroke_size, text_size_units, SIZE_MAX, SIZE_MIN};
        let r = V1_REFERENCE_SHORT;
        if let Some(px) = raw.pointer("/annotation/width").and_then(|v| v.as_f64()) {
            self.annotation.width = stroke_size(px as f32 / r).clamp(SIZE_MIN, SIZE_MAX);
        }
        if let Some(px) = raw.pointer("/annotation/text_size").and_then(|v| v.as_f64()) {
            self.annotation.text_size = text_size_units(px as f32 / r).clamp(SIZE_MIN, SIZE_MAX);
        }
        if let Some(px) = raw.pointer("/stamp/font_size").and_then(|v| v.as_f64()) {
            self.stamp.font_size = if px > 0.0 { text_size_units(px as f32 / r).clamp(SIZE_MIN, SIZE_MAX) } else { 0.0 };
        }
        if let Some(px) = raw.pointer("/stamp/margin").and_then(|v| v.as_f64()) {
            self.stamp.margin = (px as f32 / r * 100.0).clamp(0.0, 20.0);
        }
        self.version = SETTINGS_VERSION;
    }

    /// v2 -> v3: the old default text size 6.0 becomes the new default 3.0; any other value was a
    /// deliberate choice. `stamp.font_size` 0.0 (automatic) needs no change: automatic is now 3 %.
    /// Also applied to the converted values of version-1 files.
    pub fn migrate_v2_to_v3(&mut self) {
        if (self.annotation.text_size - V2_DEFAULT_TEXT_SIZE).abs() < 1e-4 {
            self.annotation.text_size = crate::annotations::DEFAULT_TEXT_SIZE;
        }
        self.version = SETTINGS_VERSION;
    }

    /// v3 -> v4 (v0.3.0), two one-time changes that only touch values the user never changed:
    /// * the annotation colour becomes the new green default if it still is the old default red `[255, 40, 40]`
    ///   (any other colour was a deliberate choice and stays);
    /// * the export settings become `Native` (exact crop pixels, no canvas, no border) if ALL of them still are the
    ///   old defaults (integer fit onto a fixed 1920 x 1080 canvas, dark border); a user who touched any of them keeps
    ///   their choices. Why: see docs/V03_FEATURES.md, "intermittent black borders".
    pub fn migrate_v3_to_v4(&mut self) {
        if self.annotation.color == V3_DEFAULT_COLOR {
            self.annotation.color = crate::annotations::DEFAULT_COLOR;
        }
        let old = ExportSettings { mode: ExportMode::IntegerFit, ..ExportSettings::default() };
        if self.export == old {
            self.export.mode = ExportMode::Native;
        }
        self.version = SETTINGS_VERSION;
    }

    /// Clamp values to sane ranges (hand-edited files).
    pub fn sanitize(&mut self) {
        self.ui_scale = if self.ui_scale.is_finite() { self.ui_scale.clamp(0.5, 3.0) } else { 1.0 };
        self.auto_return_secs = if self.auto_return_secs.is_finite() { self.auto_return_secs.clamp(0.0, 3600.0) } else { 20.0 };
        self.export.jpeg_quality = self.export.jpeg_quality.clamp(1, 100);
        self.export.free_px = self.export.free_px.clamp(16, 16384);
        self.export.custom_w = self.export.custom_w.clamp(16, 16384);
        self.export.custom_h = self.export.custom_h.clamp(16, 16384);
        self.annotation.width = self.annotation.width.clamp(crate::annotations::SIZE_MIN, crate::annotations::SIZE_MAX);
        self.annotation.text_size = self.annotation.text_size.clamp(crate::annotations::SIZE_MIN, crate::annotations::SIZE_MAX);
        self.stamp.font_size = self.stamp.font_size.clamp(0.0, crate::annotations::SIZE_MAX);
        self.stamp.margin = self.stamp.margin.clamp(0.0, 20.0);
    }

    /// Folder for exports of a video that lives in `video_folder`.
    pub fn export_dir(&self, video_folder: &Path) -> PathBuf {
        match self.export.folder.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(f) => {
                let p = PathBuf::from(f);
                if p.is_absolute() { p } else { video_folder.join(p) }
            }
            None => video_folder.join(crate::project::DIR_NAME).join("exports"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("framestep-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn defaults_round_trip_through_json() {
        let s = Settings::default();
        let json = serde_json::to_string_pretty(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn save_and_load_changed_settings() {
        let dir = tmp("save");
        let mut s = Settings::default();
        s.theme = Theme::Light;
        s.ui_scale = 1.25;
        s.audio_default = false;
        s.auto_return_secs = 7.5;
        s.last_folder = Some("/data/whales".into());
        s.stamp.template = "{file} | {time} | f{frame}".into();
        s.stamp.corner = Corner::BottomRight;
        s.stamp.font_size = 9.0;
        s.stamp.color = [255, 255, 0, 255];
        s.export.jpeg = true;
        s.export.jpeg_quality = 70;
        s.export.folder = Some("out".into());
        s.annotation.color = [0, 0, 255, 255];
        s.annotation.width = 9.0;
        s.hotkeys.bind(crate::hotkeys::Action::Capture, crate::hotkeys::KeyBinding::new(egui::Key::C), false).unwrap();
        s.save_to(&dir).unwrap();
        let back = Settings::load_from(&dir);
        assert_eq!(s, back);
        assert!(!dir.join("settings.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_gives_defaults_and_partial_file_fills_in() {
        let dir = tmp("partial");
        assert_eq!(Settings::load_from(&dir), Settings::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(Settings::path_in(&dir), r#"{"theme":"Light","stamp":{"corner":"TopRight"},"future_field":123}"#).unwrap();
        let s = Settings::load_from(&dir);
        assert_eq!(s.theme, Theme::Light);
        assert_eq!(s.stamp.corner, Corner::TopRight);
        assert_eq!(s.stamp.template, crate::shots::DEFAULT_STAMP_TEMPLATE);
        assert_eq!(s.auto_return_secs, 20.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_used() {
        let dir = tmp("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(Settings::path_in(&dir), "{ not json").unwrap();
        assert_eq!(Settings::load_from(&dir), Settings::default());
        assert!(dir.join("settings.json.bad").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let dir = tmp("clamp");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(Settings::path_in(&dir), r#"{"ui_scale":50,"auto_return_secs":-3,"export":{"jpeg_quality":0}}"#).unwrap();
        let s = Settings::load_from(&dir);
        assert_eq!(s.ui_scale, 3.0);
        assert_eq!(s.auto_return_secs, 0.0);
        assert_eq!(s.export.jpeg_quality, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_dir_resolution() {
        let mut s = Settings::default();
        let vf = Path::new("/videos/whales");
        assert_eq!(s.export_dir(vf), vf.join(".framestep/exports"));
        s.export.folder = Some("/abs/out".into());
        assert_eq!(s.export_dir(vf), PathBuf::from("/abs/out"));
        s.export.folder = Some("rel/out".into());
        assert_eq!(s.export_dir(vf), vf.join("rel/out"));
        s.export.folder = Some("  ".into());
        assert_eq!(s.export_dir(vf), vf.join(".framestep/exports"));
    }

    #[test]
    fn config_dir_honours_override() {
        // (only checks the pure resolution order; env is process-global so use a unique value)
        std::env::set_var("FRAMESTEP_CONFIG_DIR", "/tmp/fs-config-override-test");
        assert_eq!(config_dir(), PathBuf::from("/tmp/fs-config-override-test"));
        std::env::remove_var("FRAMESTEP_CONFIG_DIR");
    }
}
