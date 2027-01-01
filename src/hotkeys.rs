//! Rebindable hotkeys: actions, key bindings, conflict handling and (de)serialisation.
//! Pure logic (no window needed) so it can be unit-tested.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Action {
    PlayPause,
    StepBack,
    StepForward,
    StepBack10,
    StepForward10,
    FirstFrame,
    LastFrame,
    SpeedDown,
    SpeedUp,
    ToggleAudio,
    Capture,
    Cancel,
    AddFlag,
    NextFlag,
    PrevFlag,
    Undo,
    Redo,
    DeleteSelected,
    ViewVideo,
    ViewVideoShot,
    ViewShot,
    ViewTiles,
    ExportShot,
    OpenSettings,
    ToggleFullscreen,
    ResetZoom,
    ShowHelp,
    PrevShot,
    NextShot,
    OpenVideo,
    OpenFolder,
    RenameShot,
    CopyAnnotationsFromPrev,
    Save,
}

impl Action {
    pub const ALL: [Action; 34] = [
        Action::PlayPause,
        Action::StepBack,
        Action::StepForward,
        Action::StepBack10,
        Action::StepForward10,
        Action::FirstFrame,
        Action::LastFrame,
        Action::SpeedDown,
        Action::SpeedUp,
        Action::ToggleAudio,
        Action::Capture,
        Action::Cancel,
        Action::AddFlag,
        Action::NextFlag,
        Action::PrevFlag,
        Action::Undo,
        Action::Redo,
        Action::DeleteSelected,
        Action::ViewVideo,
        Action::ViewVideoShot,
        Action::ViewShot,
        Action::ViewTiles,
        Action::ExportShot,
        Action::OpenSettings,
        Action::ToggleFullscreen,
        Action::ResetZoom,
        Action::ShowHelp,
        Action::PrevShot,
        Action::NextShot,
        Action::OpenVideo,
        Action::OpenFolder,
        Action::RenameShot,
        Action::CopyAnnotationsFromPrev,
        Action::Save,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Action::PlayPause => "Play / pause",
            Action::StepBack => "Previous frame",
            Action::StepForward => "Next frame",
            Action::StepBack10 => "Back 10 frames",
            Action::StepForward10 => "Forward 10 frames",
            Action::FirstFrame => "First frame",
            Action::LastFrame => "Last frame",
            Action::SpeedDown => "Slower",
            Action::SpeedUp => "Faster",
            Action::ToggleAudio => "Audio on / off",
            Action::Capture => "Take screenshot (then drag a rectangle)",
            Action::Cancel => "Cancel capture / deselect",
            Action::AddFlag => "Add flag at this frame",
            Action::NextFlag => "Next flag",
            Action::PrevFlag => "Previous flag",
            Action::Undo => "Undo annotation edit",
            Action::Redo => "Redo annotation edit",
            Action::DeleteSelected => "Delete selected annotation",
            Action::ViewVideo => "Focus: video only",
            Action::ViewVideoShot => "Focus: video + last screenshot",
            Action::ViewShot => "Focus: screenshot only",
            Action::ViewTiles => "Focus: tile grid",
            Action::ExportShot => "Export current screenshot",
            Action::OpenSettings => "Open settings",
            Action::ToggleFullscreen => "Full screen video on / off",
            Action::ResetZoom => "Reset zoom (fit to view)",
            Action::ShowHelp => "Show the help / welcome guide",
            Action::PrevShot => "Previous screenshot (when the screenshots have focus)",
            Action::NextShot => "Next screenshot (when the screenshots have focus)",
            Action::OpenVideo => "Open a video file",
            Action::OpenFolder => "Open a folder",
            Action::RenameShot => "Rename the current / selected screenshot",
            Action::CopyAnnotationsFromPrev => "Copy all annotations from the previous annotated frame onto this frame",
            Action::Save => "Save everything now (project, annotations, settings)",
        }
    }

    /// Group names in display order.
    pub const GROUPS: [&'static str; 5] = ["Playback", "Screenshots", "Flags", "Annotations", "Window"];

    pub fn group(self) -> &'static str {
        match self {
            Action::PlayPause | Action::StepBack | Action::StepForward | Action::StepBack10 | Action::StepForward10 | Action::FirstFrame | Action::LastFrame | Action::SpeedDown | Action::SpeedUp | Action::ToggleAudio => "Playback",
            Action::Capture | Action::Cancel | Action::ExportShot => "Screenshots",
            Action::AddFlag | Action::NextFlag | Action::PrevFlag => "Flags",
            Action::Undo | Action::Redo | Action::DeleteSelected | Action::CopyAnnotationsFromPrev => "Annotations",
            Action::ViewVideo | Action::ViewVideoShot | Action::ViewShot | Action::ViewTiles | Action::OpenSettings | Action::ToggleFullscreen | Action::ResetZoom | Action::ShowHelp | Action::OpenVideo | Action::OpenFolder | Action::Save => "Window",
            Action::PrevShot | Action::NextShot | Action::RenameShot => "Screenshots",
        }
    }

    pub fn default_binding(self) -> Option<KeyBinding> {
        use egui::Key::*;
        let k = |key| Some(KeyBinding::new(key));
        let ks = |key| Some(KeyBinding { shift: true, ..KeyBinding::new(key) });
        let kc = |key| Some(KeyBinding { ctrl: true, ..KeyBinding::new(key) });
        match self {
            Action::PlayPause => k(Space),
            Action::StepBack => k(ArrowLeft),
            Action::StepForward => k(ArrowRight),
            Action::StepBack10 => ks(ArrowLeft),
            Action::StepForward10 => ks(ArrowRight),
            Action::FirstFrame => k(Home),
            Action::LastFrame => k(End),
            Action::SpeedDown => k(OpenBracket),
            Action::SpeedUp => k(CloseBracket),
            Action::ToggleAudio => k(M),
            Action::Capture => k(S),
            Action::Cancel => k(Escape),
            Action::AddFlag => k(F),
            Action::NextFlag => k(Period),
            Action::PrevFlag => k(Comma),
            Action::Undo => kc(Z),
            Action::Redo => kc(Y),
            Action::DeleteSelected => k(Delete),
            Action::ViewVideo => k(Num1),
            Action::ViewVideoShot => k(Num2),
            Action::ViewShot => k(Num3),
            Action::ViewTiles => k(Num4),
            Action::ExportShot => kc(E),
            Action::OpenSettings => kc(Comma),
            Action::ToggleFullscreen => k(F11),
            Action::ResetZoom => k(Num0),
            Action::ShowHelp => k(Questionmark),
            Action::PrevShot => k(ArrowUp),
            Action::NextShot => k(ArrowDown),
            Action::OpenVideo => kc(O),
            Action::OpenFolder => Some(KeyBinding { ctrl: true, shift: true, ..KeyBinding::new(O) }),
            Action::RenameShot => k(F2),
            Action::CopyAnnotationsFromPrev => Some(KeyBinding { ctrl: true, shift: true, ..KeyBinding::new(V) }),
            Action::Save => kc(S),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyBinding {
    pub key: egui::Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyBinding {
    pub fn new(key: egui::Key) -> Self {
        Self { key, ctrl: false, shift: false, alt: false }
    }

    /// "Ctrl+Shift+Z", "Space", "Left"...
    pub fn display(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s += "Ctrl+";
        }
        if self.alt {
            s += "Alt+";
        }
        if self.shift {
            s += "Shift+";
        }
        s + self.key.name()
    }

    /// Friendlier text for the UI and tooltips: punctuation keys as symbols ("[", "."), arrows as
    /// "Left"... (the stored form, `display`, always uses egui's key names so it round-trips).
    pub fn pretty(&self) -> String {
        use egui::Key::*;
        let key = match self.key {
            Comma => ",",
            Period => ".",
            OpenBracket => "[",
            CloseBracket => "]",
            Semicolon => ";",
            Colon => ":",
            Slash => "/",
            Backslash => "\\",
            Minus => "-",
            Equals => "=",
            Plus => "+",
            Backtick => "`",
            Questionmark => "?",
            Exclamationmark => "!",
            Pipe => "|",
            k => k.name(),
        };
        let mut s = String::new();
        if self.ctrl {
            s += "Ctrl+";
        }
        if self.alt {
            s += "Alt+";
        }
        if self.shift {
            s += "Shift+";
        }
        s + key
    }

    pub fn parse(text: &str) -> Option<KeyBinding> {
        let mut b = KeyBinding::new(egui::Key::A);
        let parts: Vec<&str> = text.split('+').collect();
        // the key itself may be "+" (Plus) - egui names it "Plus", so a plain split is fine
        let (key_name, mods) = parts.split_last()?;
        for m in mods {
            match m.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "cmd" | "command" => b.ctrl = true,
                "shift" => b.shift = true,
                "alt" => b.alt = true,
                _ => return None,
            }
        }
        b.key = egui::Key::from_name(key_name.trim())?;
        Some(b)
    }

    pub fn matches(&self, key: egui::Key, ctrl: bool, shift: bool, alt: bool) -> bool {
        self.key == key && self.ctrl == ctrl && self.shift == shift && self.alt == alt
    }
}

impl Serialize for KeyBinding {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.display())
    }
}

impl<'de> Deserialize<'de> for KeyBinding {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        KeyBinding::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("unknown key binding '{s}'")))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub with: Action,
}

/// All action -> key bindings (`None` = unbound).
#[derive(Debug, Clone, PartialEq)]
pub struct Hotkeys {
    map: BTreeMap<Action, Option<KeyBinding>>,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self { map: Action::ALL.iter().map(|a| (*a, a.default_binding())).collect() }
    }
}

impl Hotkeys {
    pub fn binding(&self, a: Action) -> Option<KeyBinding> {
        self.map.get(&a).copied().flatten()
    }

    /// Which other action already uses `b`?
    pub fn conflict(&self, action: Action, b: &KeyBinding) -> Option<Action> {
        self.map.iter().find(|(a, kb)| **a != action && **kb == Some(*b)).map(|(a, _)| *a)
    }

    /// Bind `action` to `b`. If another action uses it: with `replace == false` nothing changes and
    /// the conflict is returned; with `replace == true` the other action becomes unbound.
    pub fn bind(&mut self, action: Action, b: KeyBinding, replace: bool) -> Result<(), Conflict> {
        if let Some(other) = self.conflict(action, &b) {
            if !replace {
                return Err(Conflict { with: other });
            }
            self.map.insert(other, None);
        }
        self.map.insert(action, Some(b));
        Ok(())
    }

    pub fn unbind(&mut self, action: Action) {
        self.map.insert(action, None);
    }

    /// Restore one action's default. If that default is used by another action, the other is unbound
    /// (so the result never contains duplicates).
    pub fn reset(&mut self, action: Action) {
        match action.default_binding() {
            Some(b) => {
                let _ = self.bind(action, b, true);
            }
            None => self.unbind(action),
        }
    }

    pub fn reset_all(&mut self) {
        *self = Hotkeys::default();
    }

    /// Like `action_for`, but symbol keys that are typed with Shift on many keyboards (`?` ...) also match
    /// when the binding was stored without Shift (and the other way round), so "?" works on any layout.
    pub fn action_for_lenient(&self, key: egui::Key, ctrl: bool, shift: bool, alt: bool) -> Option<Action> {
        use egui::Key::*;
        self.action_for(key, ctrl, shift, alt).or_else(|| {
            if matches!(key, Questionmark | Colon | Plus | Exclamationmark | Pipe | OpenCurlyBracket | CloseCurlyBracket) {
                self.action_for(key, ctrl, !shift, alt)
            } else {
                None
            }
        })
    }

    /// The action triggered by this key press (exact modifier match).
    pub fn action_for(&self, key: egui::Key, ctrl: bool, shift: bool, alt: bool) -> Option<Action> {
        self.map.iter().find(|(_, kb)| matches!(kb, Some(b) if b.matches(key, ctrl, shift, alt))).map(|(a, _)| *a)
    }

    pub fn is_default(&self) -> bool {
        *self == Hotkeys::default()
    }

    /// "Play / pause (Space)" for tooltips.
    pub fn tip(&self, text: &str, a: Action) -> String {
        match self.binding(a) {
            Some(b) => format!("{text} ({})", b.pretty()),
            None => text.to_string(),
        }
    }
}

impl Serialize for Hotkeys {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.map.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Hotkeys {
    /// Tolerant: unknown actions or unparsable bindings in the file are ignored (defaults used),
    /// actions missing from the file get their default, and duplicates are resolved in favour of
    /// the first action in declaration order.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw: BTreeMap<String, Option<String>> = BTreeMap::deserialize(d)?;
        let mut hk = Hotkeys::default();
        for a in Action::ALL {
            let name = serde_json::to_value(a).ok().and_then(|v| v.as_str().map(|s| s.to_string())).unwrap_or_default();
            match raw.get(&name) {
                Some(None) => {
                    hk.map.insert(a, None);
                }
                Some(Some(text)) => {
                    if let Some(b) = KeyBinding::parse(text) {
                        hk.map.insert(a, Some(b));
                    }
                }
                None => {}
            }
        }
        // resolve duplicates
        let mut seen: Vec<(KeyBinding, Action)> = vec![];
        for a in Action::ALL {
            if let Some(b) = hk.binding(a) {
                if seen.iter().any(|(sb, _)| *sb == b) {
                    hk.map.insert(a, None);
                } else {
                    seen.push((b, a));
                }
            }
        }
        Ok(hk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;

    #[test]
    fn defaults_are_unique_and_complete() {
        let hk = Hotkeys::default();
        let mut seen = std::collections::HashSet::new();
        for a in Action::ALL {
            let b = hk.binding(a).unwrap_or_else(|| panic!("{a:?} has no default"));
            assert!(seen.insert(b), "duplicate default binding {b:?}");
        }
        assert_eq!(Action::ALL.len(), 34);
    }

    #[test]
    fn display_parse_round_trip_for_every_key_and_modifier_combination() {
        for &key in Key::ALL {
            for bits in 0..8u8 {
                let b = KeyBinding { key, ctrl: bits & 1 != 0, shift: bits & 2 != 0, alt: bits & 4 != 0 };
                let text = b.display();
                assert_eq!(KeyBinding::parse(&text), Some(b), "{text}");
            }
        }
        assert_eq!(KeyBinding::parse("ctrl+shift+z"), Some(KeyBinding { key: Key::Z, ctrl: true, shift: true, alt: false }));
        assert_eq!(KeyBinding::parse("Nonsense"), None);
        assert_eq!(KeyBinding::parse("Hyper+A"), None);
    }

    #[test]
    fn exact_modifier_matching() {
        let hk = Hotkeys::default();
        assert_eq!(hk.action_for(Key::ArrowLeft, false, false, false), Some(Action::StepBack));
        assert_eq!(hk.action_for(Key::ArrowLeft, false, true, false), Some(Action::StepBack10));
        assert_eq!(hk.action_for(Key::ArrowLeft, true, false, false), None);
        assert_eq!(hk.action_for(Key::Z, true, false, false), Some(Action::Undo));
        assert_eq!(hk.action_for(Key::Z, false, false, false), None);
        assert_eq!(hk.action_for(Key::Comma, false, false, false), Some(Action::PrevFlag));
        assert_eq!(hk.action_for(Key::Comma, true, false, false), Some(Action::OpenSettings));
    }

    #[test]
    fn rebinding_and_conflict_handling() {
        let mut hk = Hotkeys::default();
        // free key: just works, old key no longer triggers
        hk.bind(Action::Capture, KeyBinding::new(Key::C), false).unwrap();
        assert_eq!(hk.action_for(Key::C, false, false, false), Some(Action::Capture));
        assert_eq!(hk.action_for(Key::S, false, false, false), None);
        // conflict is reported and nothing changes
        let err = hk.bind(Action::AddFlag, KeyBinding::new(Key::Space), false).unwrap_err();
        assert_eq!(err.with, Action::PlayPause);
        assert_eq!(hk.binding(Action::AddFlag), Some(KeyBinding::new(Key::F)));
        assert_eq!(hk.binding(Action::PlayPause), Some(KeyBinding::new(Key::Space)));
        // replacing steals the key and unbinds the loser
        hk.bind(Action::AddFlag, KeyBinding::new(Key::Space), true).unwrap();
        assert_eq!(hk.binding(Action::AddFlag), Some(KeyBinding::new(Key::Space)));
        assert_eq!(hk.binding(Action::PlayPause), None);
        assert_eq!(hk.action_for(Key::Space, false, false, false), Some(Action::AddFlag));
        // rebinding an action to its own current key is not a conflict
        assert!(hk.bind(Action::AddFlag, KeyBinding::new(Key::Space), false).is_ok());
        // unbind / reset
        hk.unbind(Action::Capture);
        assert_eq!(hk.binding(Action::Capture), None);
        hk.reset(Action::PlayPause); // default is Space, currently owned by AddFlag -> AddFlag loses it
        assert_eq!(hk.binding(Action::PlayPause), Some(KeyBinding::new(Key::Space)));
        assert_eq!(hk.binding(Action::AddFlag), None);
        hk.reset_all();
        assert!(hk.is_default());
    }

    #[test]
    fn serde_round_trip_and_tolerance() {
        let mut hk = Hotkeys::default();
        hk.bind(Action::Capture, KeyBinding { key: Key::K, ctrl: true, shift: false, alt: true }, false).unwrap();
        hk.unbind(Action::SpeedUp);
        let json = serde_json::to_string_pretty(&hk).unwrap();
        assert!(json.contains("\"Capture\": \"Ctrl+Alt+K\"") && json.contains("\"SpeedUp\": null"), "{json}");
        let back: Hotkeys = serde_json::from_str(&json).unwrap();
        assert_eq!(hk, back);
        // unknown action, garbage binding, missing actions, duplicate binding
        let messy = r#"{"FlyToMoon":"F9","Capture":"Wibble","PlayPause":"F","AddFlag":"F"}"#;
        let m: Hotkeys = serde_json::from_str(messy).unwrap();
        assert_eq!(m.binding(Action::Capture), Some(KeyBinding::new(Key::S)), "garbage -> default");
        assert_eq!(m.binding(Action::StepForward), Some(KeyBinding::new(Key::ArrowRight)), "missing -> default");
        // PlayPause (declared first) wins the duplicate F; AddFlag is unbound
        assert_eq!(m.binding(Action::PlayPause), Some(KeyBinding::new(Key::F)));
        assert_eq!(m.binding(Action::AddFlag), None);
        let mut seen = std::collections::HashSet::new();
        for a in Action::ALL {
            if let Some(b) = m.binding(a) {
                assert!(seen.insert(b));
            }
        }
    }

    #[test]
    fn tooltips_show_current_binding() {
        let mut hk = Hotkeys::default();
        assert_eq!(hk.tip("Play / pause", Action::PlayPause), "Play / pause (Space)");
        hk.unbind(Action::PlayPause);
        assert_eq!(hk.tip("Play / pause", Action::PlayPause), "Play / pause");
        hk.bind(Action::PlayPause, KeyBinding { key: Key::P, ctrl: true, shift: true, alt: false }, false).unwrap();
        assert_eq!(hk.tip("Play / pause", Action::PlayPause), "Play / pause (Ctrl+Shift+P)");
        assert_eq!(hk.tip("Next flag", Action::NextFlag), "Next flag (.)");
        assert_eq!(hk.tip("Slower", Action::SpeedDown), "Slower ([)");
        assert_eq!(hk.tip("Previous frame", Action::StepBack), "Previous frame (Left)");
    }
}
