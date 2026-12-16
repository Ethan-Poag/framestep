use crate::app::AppState;

const TOOLS: &[(&str, &str)] = &[
    ("Rectangle", "rectangle"),
    ("Ellipse", "ellipse"),
    ("Arrow", "arrow"),
    ("Line", "line"),
    ("Freehand", "freehand"),
    ("Text", "text"),
];

pub fn show(ui: &mut egui::Ui, _st: &mut AppState) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Annotation tools").strong());
    ui.weak("Drawing and screenshot tools are not implemented yet (milestones 2 and 3).");
    ui.separator();
    ui.add_enabled_ui(false, |ui| {
        for (label, _) in TOOLS {
            ui.add_sized([ui.available_width(), 28.0], egui::Button::new(*label));
        }
    });
}
