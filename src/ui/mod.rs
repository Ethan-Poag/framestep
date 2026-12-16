//! Dockable panels. Each panel is a `Tab`; `egui_dock` handles drag/drop/resizing.

pub mod browser_panel;
pub mod flags_panel;
pub mod focus;
pub mod shot_view;
pub mod tiles;
pub mod timeline;
pub mod tools;

use crate::app::AppState;
use egui_dock::{DockState, NodeIndex, TabViewer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Browser,
    Focus,
    Tools,
    Flags,
    Timeline,
}

impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Tab::Browser => "Folder",
            Tab::Focus => "Focus window",
            Tab::Tools => "Annotation tools",
            Tab::Flags => "Flags",
            Tab::Timeline => "Timeline",
        }
    }
}

/// Default Adobe-style arrangement: browser left, focus centre, tools right, timeline bottom.
pub fn default_layout() -> DockState<Tab> {
    let mut dock = DockState::new(vec![Tab::Focus]);
    let surface = dock.main_surface_mut();
    let [centre, _timeline] = surface.split_below(NodeIndex::root(), 0.80, vec![Tab::Timeline]);
    let [centre, _browser] = surface.split_left(centre, 0.22, vec![Tab::Browser]);
    let [_centre, _tools] = surface.split_right(centre, 0.76, vec![Tab::Tools, Tab::Flags]);
    dock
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
