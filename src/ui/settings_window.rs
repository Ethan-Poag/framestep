use crate::app::{AppState, FolderTarget, SettingsTab};
use crate::annotations::{SIZE_MAX, SIZE_MIN};
use crate::hotkeys::{Action, KeyBinding};
use crate::settings::{Corner, ExportMode, LockAxis, OutputPreset, RatioMode, Settings, Theme};
use egui::Color32;

fn c32(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn color_edit(ui: &mut egui::Ui, c: &mut [u8; 4]) {
    let mut col = c32(*c);
    if ui.color_edit_button_srgba(&mut col).changed() {
        *c = col.to_srgba_unmultiplied();
    }
}

pub fn show(ctx: &egui::Context, st: &mut AppState) {
    if !st.settings_open {
        st.rebinding = None;
        return;
    }
    let before = st.settings.clone();
    let mut open = true;
    egui::Window::new("Settings").id(egui::Id::unique("settings-window")).open(&mut open).default_pos([380.0, 70.0]).default_size([620.0, 560.0]).collapsible(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (t, l) in [
                (SettingsTab::General, "General"),
                (SettingsTab::Welcome, "Welcome"),
                (SettingsTab::Hotkeys, "Hotkeys"),
                (SettingsTab::Stamp, "Stamp"),
                (SettingsTab::Export, "Export"),
                (SettingsTab::Annotations, "Annotations"),
            ] {
                if ui.selectable_label(st.settings_tab == t, l).clicked() {
                    st.settings_tab = t;
                    st.rebinding = None;
                    st.rebind_conflict = None;
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match st.settings_tab {
            SettingsTab::General => general(ui, st),
            SettingsTab::Welcome => welcome_tab(ui, st),
            SettingsTab::Hotkeys => hotkeys(ui, st, ctx),
            SettingsTab::Stamp => stamp(ui, st, ctx),
            SettingsTab::Export => export(ui, st),
            SettingsTab::Annotations => annotations(ui, st),
        });
    });
    if !open {
        st.settings_open = false;
        st.rebinding = None;
        st.rebind_conflict = None;
    }
    if st.settings != before {
        if st.settings.theme != before.theme {
            crate::app::apply_theme(ctx, st.settings.theme);
        }
        if st.settings.ui_scale != before.ui_scale {
            ctx.set_zoom_factor(st.settings.ui_scale);
        }
        if st.settings.annotation != before.annotation {
            st.sync_editor_from_settings();
        }
        st.settings.sanitize();
        st.mark_settings_dirty();
    }
}

fn welcome_tab(ui: &mut egui::Ui, st: &mut AppState) {
    ui.checkbox(&mut st.settings.show_welcome, "Show the welcome guide when FrameStep starts");
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button("Open the guide now").clicked() {
            st.welcome_open = true;
            st.welcome_tab = crate::app::WelcomeTab::Guide;
        }
        if ui.button("Show the keyboard shortcuts").clicked() {
            st.welcome_open = true;
            st.welcome_tab = crate::app::WelcomeTab::Shortcuts;
        }
    });
    ui.add_space(6.0);
    ui.weak("The guide explains opening videos, stepping frames, flags, screenshots, drawing, where files are saved, full screen, zoom and the export size. It is also under Help, or press the ? key.");
}

fn general(ui: &mut egui::Ui, st: &mut AppState) {
    let s = &mut st.settings;
    egui::Grid::new("general").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        ui.label("Theme");
        ui.horizontal(|ui| {
            for (t, l) in [(Theme::Dark, "Dark"), (Theme::Light, "Light"), (Theme::System, "Follow system")] {
                ui.selectable_value(&mut s.theme, t, l);
            }
        });
        ui.end_row();
        ui.label("UI scale");
        ui.add(egui::Slider::new(&mut s.ui_scale, 0.75..=2.0).step_by(0.05).fixed_decimals(2));
        ui.end_row();
        ui.label("Audio when opening a video");
        ui.checkbox(&mut s.audio_default, "On").on_hover_text("Audio can always be toggled with the Audio button during playback");
        ui.end_row();
        ui.label("Updates");
        ui.checkbox(&mut s.auto_update_check, "Check for a new version automatically (at most once a day)");
        ui.end_row();
        ui.label("After capture");
        ui.vertical(|ui| {
            ui.radio_value(&mut s.after_capture, crate::settings::AfterCapture::Stay, "Keep the current layout (default)");
            ui.radio_value(&mut s.after_capture, crate::settings::AfterCapture::OpenScreenshot, "Switch to the screenshot view");
        });
        ui.end_row();
        ui.label("Name the screenshot");
        ui.checkbox(&mut s.rename_after_capture, "Right after a capture, put the cursor in the name field (Enter keeps what you typed, Esc keeps the automatic name)");
        ui.end_row();
        ui.label("Magnified pixels");
        ui.checkbox(&mut s.nearest_when_zoomed, "Nearest-neighbor when zoomed in past 100%").on_hover_text("Screenshots and video frames that are shown larger than their real size keep sharp, square pixels instead of being smoothed. At or below 100% smooth scaling is used. Never changes the saved pixels.");
        ui.end_row();
        ui.label("Screenshot view returns to tiles after");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut s.auto_return_secs).range(0.0..=600.0).speed(0.5).suffix(" s"));
            ui.weak("0 = stay on the screenshot");
        });
        ui.end_row();
    });
    ui.add_space(10.0);
    ui.separator();
    ui.weak(format!("Settings file: {}", Settings::path_in(&st.settings_dir).display()));
    ui.weak("Settings are saved automatically. The panel layout and last folder are remembered.");
    ui.add_space(6.0);
    if st.confirm_reset_settings {
        ui.horizontal(|ui| {
            ui.colored_label(Color32::LIGHT_RED, "Reset every setting (including hotkeys) to defaults?");
            if ui.button("Yes, reset").clicked() {
                let last = st.settings.last_folder.clone();
                st.settings = Settings::default();
                st.settings.last_folder = last;
                st.confirm_reset_settings = false;
            }
            if ui.button("Cancel").clicked() {
                st.confirm_reset_settings = false;
            }
        });
    } else if ui.button("Reset all settings…").clicked() {
        st.confirm_reset_settings = true;
    }
}

fn hotkeys(ui: &mut egui::Ui, st: &mut AppState, ctx: &egui::Context) {
    // capture a new binding
    if let Some(action) = st.rebinding {
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, repeat: false, .. } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        if let Some((key, m)) = pressed {
            if key == egui::Key::Escape && !m.any() {
                st.rebinding = None; // Esc cancels capturing
            } else {
                let b = KeyBinding { key, ctrl: m.command, shift: m.shift, alt: m.alt };
                match st.settings.hotkeys.bind(action, b, false) {
                    Ok(()) => st.rebinding = None,
                    Err(c) => {
                        st.rebind_conflict = Some((action, b, c.with));
                        st.rebinding = None;
                    }
                }
            }
        }
    }
    if let Some((action, b, other)) = st.rebind_conflict {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(Color32::from_rgb(255, 200, 80), format!("{} is already used by \"{}\".", b.pretty(), other.label()));
            if ui.button(format!("Use it for \"{}\" (unbinds the other)", action.label())).clicked() {
                let _ = st.settings.hotkeys.bind(action, b, true);
                st.rebind_conflict = None;
            }
            if ui.button("Cancel").clicked() {
                st.rebind_conflict = None;
            }
        });
        ui.separator();
    }
    ui.horizontal(|ui| {
        ui.weak("Click a key to change it, then press the new key combination (Esc cancels).");
        if ui.button("Reset all hotkeys").clicked() {
            st.settings.hotkeys.reset_all();
            st.rebind_conflict = None;
            st.rebinding = None;
        }
    });
    egui::Grid::new("hotkeys").num_columns(4).spacing([12.0, 5.0]).striped(true).show(ui, |ui| {
        for a in Action::GROUPS.iter().flat_map(|g| Action::ALL.iter().filter(move |a| a.group() == *g)).copied() {
            if Action::ALL.iter().find(|x| x.group() == a.group()) == Some(&a) {
                ui.label(egui::RichText::new(a.group()).strong());
                ui.end_row();
            }
            ui.label(a.label());
            let capturing = st.rebinding == Some(a);
            let text = if capturing { "Press a key…".to_string() } else { st.settings.hotkeys.binding(a).map(|b| b.pretty()).unwrap_or_else(|| "(none)".into()) };
            if ui.add_sized([130.0, 22.0], egui::Button::new(text).selected(capturing)).on_hover_text("Click, then press the new key").clicked() {
                st.rebinding = if capturing { None } else { Some(a) };
                st.rebind_conflict = None;
            }
            if ui.small_button("Clear").clicked() {
                st.settings.hotkeys.unbind(a);
            }
            let is_default = st.settings.hotkeys.binding(a) == a.default_binding();
            if ui.add_enabled(!is_default, egui::Button::new("Default").small()).clicked() {
                st.settings.hotkeys.reset(a);
            }
            ui.end_row();
        }
    });
}

fn stamp(ui: &mut egui::Ui, st: &mut AppState, ctx: &egui::Context) {
    let s = &mut st.settings.stamp;
    egui::Grid::new("stamp").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        ui.label("Stamp text");
        ui.add(egui::TextEdit::singleline(&mut s.template).desired_width(300.0));
        ui.end_row();
        ui.label("");
        ui.weak("Placeholders: {file} {filename} {time} {frame}").on_hover_text("{file} name without extension, {filename} with extension,\n{time} e.g. 5m32s, {frame} index of the frame within that second");
        ui.end_row();
        ui.label("Position");
        egui::ComboBox::from_id_salt("corner").selected_text(s.corner.label()).show_ui(ui, |ui| {
            for c in Corner::ALL {
                ui.selectable_value(&mut s.corner, c, c.label());
            }
        });
        ui.end_row();
        ui.label("Font size");
        ui.horizontal(|ui| {
            let mut auto = s.font_size <= 0.0;
            if ui.checkbox(&mut auto, "Automatic").changed() {
                s.font_size = if auto { 0.0 } else { 6.0 };
            }
            if !auto {
                ui.add(egui::Slider::new(&mut s.font_size, SIZE_MIN..=SIZE_MAX)).on_hover_text("Relative to the screenshot size (same scale as the Text size slider)");
            }
        });
        ui.end_row();
        ui.label("Margin");
        ui.add(egui::Slider::new(&mut s.margin, 0.0..=10.0).suffix(" %")).on_hover_text("Percent of the screenshot's shorter side");
        ui.end_row();
        ui.label("Text colour");
        color_edit(ui, &mut s.color);
        ui.end_row();
        ui.label("Background box");
        ui.horizontal(|ui| {
            ui.checkbox(&mut s.background, "");
            if s.background {
                color_edit(ui, &mut s.bg_color);
            }
        });
        ui.end_row();
    });
    ui.add_space(8.0);
    ui.weak("Applies to new screenshots. The stamp of existing screenshots stays an editable object.");
    // live preview rendered with the same rasteriser as the export
    let (w, h) = (360u32, 150u32);
    let mut img = image::RgbaImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels_mut() {
        *p = image::Rgba([(40 + x * 120 / w) as u8, (90 + y * 100 / h) as u8, 170, 255]);
    }
    let text = crate::shots::stamp_text(&st.settings.stamp.template, "whale_01.mp4", 332, 25);
    let ann = crate::state_shots::default_stamp(1, text, w, h, &st.settings.stamp);
    let out = crate::render::render(&img, &[ann]);
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], out.as_raw());
    match &mut st.settings_preview {
        Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
        None => st.settings_preview = Some(ctx.load_texture("stamp-preview", ci, egui::TextureOptions::LINEAR)),
    }
    if let Some(t) = &st.settings_preview {
        ui.label("Preview (example 5m32s, frame 25):");
        ui.image((t.id(), egui::vec2(w as f32, h as f32)));
    }
}

fn export(ui: &mut egui::Ui, st: &mut AppState) {
    let mut pick = false;
    {
        let e = &mut st.settings.export;
        egui::Grid::new("export").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            ui.label("Default format");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut e.jpeg, false, "PNG (lossless)");
                ui.selectable_value(&mut e.jpeg, true, "JPG (lossy)");
            });
            ui.end_row();
            ui.label("JPG quality");
            ui.add_enabled(e.jpeg, egui::Slider::new(&mut e.jpeg_quality, 40..=100)).on_hover_text("JPG is lossy: pixels change. Use PNG for scientific work.");
            ui.end_row();
            ui.label("Export size");
            ui.vertical(|ui| {
                for m in ExportMode::ALL {
                    ui.radio_value(&mut e.mode, m, m.label());
                }
            });
            ui.end_row();
            ui.add_enabled_ui(e.mode != ExportMode::Native, |ui| ui.label("Shape"));
            ui.add_enabled_ui(e.mode != ExportMode::Native, |ui| {
                ui.vertical(|ui| {
                    ui.radio_value(&mut e.ratio, RatioMode::Fixed, "Fixed ratio: exactly the output size below");
                    ui.radio_value(&mut e.ratio, RatioMode::Free, "Free ratio: the crop keeps its shape, one side is locked");
                });
            });
            ui.end_row();
            ui.add_enabled_ui(e.mode != ExportMode::Native && e.ratio == RatioMode::Free, |ui| ui.label("Locked side"));
            ui.add_enabled_ui(e.mode != ExportMode::Native && e.ratio == RatioMode::Free, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut e.free_lock, LockAxis::Height, "Height");
                    ui.selectable_value(&mut e.free_lock, LockAxis::Width, "Width");
                    ui.add(egui::DragValue::new(&mut e.free_px).range(16..=16384).suffix(" px"));
                });
            });
            ui.end_row();
            ui.add_enabled_ui(e.mode != ExportMode::Native && e.ratio == RatioMode::Fixed, |ui| ui.label("Output size"));
            ui.add_enabled_ui(e.mode != ExportMode::Native && e.ratio == RatioMode::Fixed, |ui| {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("preset").selected_text(e.preset.label()).show_ui(ui, |ui| {
                        for p in OutputPreset::ALL {
                            ui.selectable_value(&mut e.preset, p, p.label());
                        }
                    });
                    if e.preset == OutputPreset::Custom {
                        ui.add(egui::DragValue::new(&mut e.custom_w).range(16..=16384).suffix(" px"));
                        ui.label("x");
                        ui.add(egui::DragValue::new(&mut e.custom_h).range(16..=16384).suffix(" px"));
                    }
                });
            });
            ui.end_row();
            ui.add_enabled_ui(e.mode != ExportMode::Native, |ui| ui.label("Border colour"));
            ui.add_enabled_ui(e.mode != ExportMode::Native, |ui| color_edit(ui, &mut e.border));
            ui.end_row();
            ui.label("Export folder");
            ui.horizontal(|ui| {
                let mut text = e.folder.clone().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut text).hint_text("default: .framestep/exports next to the videos").desired_width(260.0)).changed() {
                    e.folder = if text.trim().is_empty() { None } else { Some(text) };
                }
                if ui.button("Browse…").clicked() {
                    pick = true;
                }
                if ui.button("Default").clicked() {
                    e.folder = None;
                }
            });
            ui.end_row();
        });
    }
    if pick {
        st.pick_folder_for(FolderTarget::ExportFolder);
    }
    ui.add_space(6.0);
    ui.weak("A relative folder is relative to the video's folder. The format is the one used by the export buttons and hotkey.");
    ui.add_space(4.0);
    ui.weak("Native (the default) exports exactly the crop's own pixels: no canvas, no border. The two other choices put the crop on a canvas of the output size, and a border fills whatever the enlarged crop does not cover - pick them only when you want that.");
    ui.add_space(4.0);
    ui.weak("Image pixels are only ever replicated (nearest neighbour), never smoothed. Integer fit uses the largest whole-number factor that fits the crop inside the output size and centres it on a canvas of exactly that size; fill exactly scales by a non-integer factor, so some pixel blocks are one pixel wider than others. Annotations and the stamp are drawn as crisp vectors at the output resolution. Free ratio keeps the crop's own shape: the locked side comes out at exactly the number of pixels you set (integer fit pads only along that side). A crop larger than the target is exported at native size. The untouched native crop is always kept in the .framestep folder.");
}

fn annotations(ui: &mut egui::Ui, st: &mut AppState) {
    let a = &mut st.settings.annotation;
    egui::Grid::new("ann").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        ui.label("Default colour");
        color_edit(ui, &mut a.color);
        ui.end_row();
        ui.label("Default stroke size");
        ui.add(egui::Slider::new(&mut a.width, SIZE_MIN..=SIZE_MAX)).on_hover_text("Relative to the screenshot size, 1-20");
        ui.end_row();
        ui.label("Default text size");
        ui.add(egui::Slider::new(&mut a.text_size, SIZE_MIN..=SIZE_MAX)).on_hover_text("Relative to the screenshot size, 1-20");
        ui.end_row();
    });
    ui.add_space(6.0);
    ui.weak("These are the starting values for new objects (also changed by the controls in the tools panel).");
}
