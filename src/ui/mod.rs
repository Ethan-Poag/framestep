//! Dockable panels. Each panel is a `Tab`; `egui_dock` handles drag/drop/resizing.

pub mod about;
pub mod browser_panel;
pub mod experimental;
pub mod flags_panel;
pub mod fullscreen;
pub mod focus;
pub mod settings_window;
pub mod shot_view;
pub mod tiles;
pub mod tile_layout;
pub mod timeline;
pub mod update_dialog;
pub mod welcome;
pub mod tools;

use crate::app::AppState;
use egui_dock::{DockState, NodeIndex, TabViewer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Tab {
    Browser,
    Focus,
    Tools,
    Flags,
    Timeline,
    /// Experimental water-ripple dewarp (added in 0.1.5; old saved layouts may not have it).
    Experimental,
}

impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Tab::Browser => "Folder",
            Tab::Focus => "Focus window",
            Tab::Tools => "Annotation tools",
            Tab::Flags => "Flags",
            Tab::Timeline => "Timeline",
            Tab::Experimental => "Experimental",
        }
    }
}

/// Default Adobe-style arrangement: browser left, focus centre, tools right, timeline bottom.
pub fn default_layout() -> DockState<Tab> {
    let mut dock = DockState::new(vec![Tab::Focus]);
    let surface = dock.main_surface_mut();
    let [centre, _timeline] = surface.split_below(NodeIndex::root(), 0.80, vec![Tab::Timeline]);
    let [centre, _browser] = surface.split_left(centre, 0.22, vec![Tab::Browser]);
    let [_centre, _tools] = surface.split_right(centre, 0.76, vec![Tab::Tools, Tab::Flags, Tab::Experimental]);
    dock
}

/// Serialise a dock layout to JSON. Panels that were never laid out have NaN rectangles, which
/// serde_json writes as `null` and cannot read back, so those are replaced by 0.
pub fn layout_to_json(d: &DockState<Tab>) -> Option<serde_json::Value> {
    fn fix(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                if m.contains_key("x") && m.contains_key("y") {
                    for k in ["x", "y"] {
                        if m[k].is_null() {
                            m.insert(k.into(), serde_json::json!(0.0));
                        }
                    }
                }
                m.values_mut().for_each(fix);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(fix),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(d).ok()?;
    fix(&mut v);
    Some(v)
}

/// A saved layout is only usable if it contains each panel exactly once.
pub fn layout_is_valid(d: &DockState<Tab>) -> bool {
    let mut tabs: Vec<Tab> = d.iter_all_tabs().map(|(_, t)| *t).collect();
    tabs.sort_by_key(|t| *t as u8);
    // layouts saved before the Experimental tab existed stay valid (the View menu can add the tab)
    tabs == vec![Tab::Browser, Tab::Focus, Tab::Tools, Tab::Flags, Tab::Timeline]
        || tabs == vec![Tab::Browser, Tab::Focus, Tab::Tools, Tab::Flags, Tab::Timeline, Tab::Experimental]
}

pub struct Viewer<'a> {
    pub st: &'a mut AppState,
}

impl TabViewer for Viewer<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> egui::Id {
        egui::Id::unique(("framestep-tab", *tab))
    }

    fn title(&mut self, tab: &mut Tab) -> egui::WidgetText {
        tab.title().into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Tab) {
        match tab {
            Tab::Browser => browser_panel::show(ui, self.st),
            Tab::Focus => focus::show(ui, self.st),
            Tab::Tools => tools::show(ui, self.st),
            Tab::Flags => flags_panel::show(ui, self.st),
            Tab::Timeline => timeline::show(ui, self.st),
            Tab::Experimental => experimental::show(ui, self.st),
        }
    }

    fn is_closeable(&self, _tab: &Tab) -> bool {
        false // panels can be moved and resized but not lost; use View > Reset layout
    }

    fn scroll_bars(&self, tab: &Tab) -> [bool; 2] {
        match tab {
            Tab::Browser => [false, false], // has its own scroll area
            _ => [false, false],
        }
    }
}
