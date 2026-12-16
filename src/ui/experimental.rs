//! "Experimental" tab: geometric water-ripple dewarp controls, plus the comparison window that
//! shows original and processed frames side by side. Nothing here changes the Video view.

use crate::app::AppState;
use crate::dewarp::video::Container;
use crate::dewarp::{Interp, RefMethod};
use crate::state_dewarp::{CompareView, RangeMode, VideoRange};
use egui::{Color32, RichText};

use crate::dewarp::PROCESSED_LABEL;
const AMBER: Color32 = Color32::from_rgb(255, 196, 64);

fn banner(ui: &mut egui::Ui) {
    egui::Frame::NONE.fill(Color32::from_rgb(70, 52, 10)).stroke(egui::Stroke::new(1.0, AMBER)).inner_margin(6.0).corner_radius(4.0).show(ui, |ui| {
        ui.label(RichText::new("EXPERIMENTAL").strong().color(AMBER));
        ui.add(egui::Label::new(RichText::new("Removes water-surface ripple (refraction) distortion by geometric correction only: for each frame a smooth warp field is estimated against a robust reference built from nearby frames, and that frame's own pixels are moved back (resampled).").color(Color32::from_gray(225))).wrap());
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new("It does NOT: add or invent detail, sharpen, denoise, upscale, remove sun glint, or copy pixels from other frames. Remapping resamples pixels (interpolation below). The original video, screenshots and the Video view are never modified; everything from this tab is labelled as processed.").color(Color32::from_gray(225))).wrap());
    });
}

fn frame_label(st: &AppState) -> String {
    match st.player.as_ref().filter(|p| p.ready()) {
        Some(p) => format!("Current frame: {}", p.display_frame()),
        None => "Open a video first.".into(),
    }
}

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(4.0);
        banner(ui);
        ui.add_space(4.0);
        let ready = st.player.as_ref().map(|p| p.ready()).unwrap_or(false);
        let busy = st.dewarp.busy();
        ui.weak(frame_label(st));

        egui::CollapsingHeader::new(RichText::new("Settings").strong()).default_open(true).show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| settings_ui(ui, st));
        });
        egui::CollapsingHeader::new(RichText::new("Frames to process").strong()).default_open(true).show(ui, |ui| range_ui(ui, st));

        ui.separator();
        run_ui(ui, st, ready);
        ui.separator();
        if ui.button("Open comparison window").on_hover_text("Original and processed side by side (or swipe / toggle), region selection").clicked() {
            st.dewarp.window_open = true;
        }
        ui.add_space(4.0);
        if st.dewarp_current_result().is_some() {
            if let Some(r) = st.dewarp_current_result() {
                ui.colored_label(AMBER, format!("Frame {} processed: mean shift {:.2} px, max {:.2} px ({:.0} ms)", r.frame_index, r.mean_disp, r.max_disp, r.millis));
            }
        } else if ready {
            ui.weak("This frame has not been processed with the current settings.");
        }
        ui.separator();
        export_ui(ui, st, ready);
        if !st.dewarp.status.is_empty() {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(st.dewarp.status.clone()).small()).wrap());
        }
        let (n, bytes) = st.dewarp.cache.lock().map(|c| (c.len(), c.bytes())).unwrap_or((0, 0));
        ui.weak(format!("Cache: {n} processed frame(s), {:.0} MB", bytes as f64 / 1e6));
        if ui.small_button("Clear cache").clicked() {
            if let Ok(mut c) = st.dewarp.cache.lock() {
                c.clear();
            }
        }
    });
}

fn settings_ui(ui: &mut egui::Ui, st: &mut AppState) {
    let p = &mut st.dewarp.params;
    let mut n = p.window as u32;
    ui.horizontal(|ui| {
        ui.label("Window N");
        if ui.add(egui::Slider::new(&mut n, 3..=41).step_by(2.0)).on_hover_text("Number of frames (centred on the processed frame) used to build the reference. More frames = steadier reference but slower; the animal should not move far within the window.").changed() {
            p.window = n as usize | 1;
        }
    });
    egui::ComboBox::from_label("Reference").selected_text(p.reference.label()).show_ui(ui, |ui| {
        for m in RefMethod::ALL {
            ui.selectable_value(&mut p.reference, m, m.label());
        }
    });
    ui.add_enabled(p.reference == RefMethod::IterativeRegisteredMean, egui::Slider::new(&mut p.iterations, 1..=5).text("Iterations")).on_hover_text("Register-to-mean passes (Oreifej 2011 / Tian & Narasimhan 2009 style): register the window frames to the mean, rebuild the mean from the registered frames, repeat.");
    ui.add(egui::Slider::new(&mut p.strength, 0.0..=1.0).text("Strength")).on_hover_text("Fraction of the estimated correction that is applied (1 = full, 0 = none).");
    ui.add(egui::Slider::new(&mut p.max_disp, 0.0..=32.0).text("Max shift (px)")).on_hover_text("Hard bound on how far any pixel may be moved (in video pixels).");
    ui.add(egui::Slider::new(&mut p.smoothness, 0.0..=1.0).text("Smoothness")).on_hover_text("Higher = a stiffer, smoother warp (follows only large ripples); lower = follows finer detail (and noise).");
    ui.add(egui::Slider::new(&mut p.motion_guard_px, 0.0..=10.0).text("Protect moving objects (px)")).on_hover_text("Where the content drifts steadily over the window by more than this (a swimming animal, camera pan) - unlike zero-mean ripple - the correction is faded out so the animal is not dragged around. 0 = off. Only used by the iterative registered mean.");
    ui.horizontal(|ui| {
        ui.label("Resampling");
        ui.radio_value(&mut p.interp, Interp::Nearest, "Nearest");
        ui.radio_value(&mut p.interp, Interp::Bilinear, "Bilinear");
    });
    ui.add(egui::Label::new(RichText::new("Remapping resamples pixels. Nearest neighbour copies one original pixel per output pixel (no new values, slightly blocky); bilinear blends the 4 neighbouring pixels of the same frame (smoother, introduces in-between values).").small().weak()).wrap());
    egui::ComboBox::from_label("Estimation size").selected_text(format!("{} px", p.flow_max_dim)).show_ui(ui, |ui| {
        for v in [320u32, 480, 640, 960] {
            ui.selectable_value(&mut p.flow_max_dim, v, format!("{v} px"));
        }
    }).response.on_hover_text("Longest side of the images the warp is estimated on. Output is always remapped at full resolution.");
    ui.checkbox(&mut p.align_global, "Compensate camera motion (drone)").on_hover_text("Aligns the window frames by a global shift before building the reference. Leave off for a still camera.");
    ui.horizontal(|ui| {
        match p.roi {
            Some([x, y, w, h]) => {
                ui.label(format!("Region: {w}x{h} at {x},{y}"));
                if ui.small_button("Whole frame").clicked() {
                    p.roi = None;
                }
            }
            None => {
                ui.label("Region: whole frame");
            }
        }
    });
    if ui.button(if st.dewarp.roi_mode { "Drag a rectangle in the comparison window…" } else { "Select region (drag a rectangle)" }).clicked() {
        st.dewarp.roi_mode = !st.dewarp.roi_mode;
        st.dewarp.window_open = true;
    }
    if ui.small_button("Reset settings").clicked() {
        let roi = st.dewarp.params.roi;
        st.dewarp.params = crate::dewarp::Params { roi, ..Default::default() };
    }
}

fn range_ui(ui: &mut egui::Ui, st: &mut AppState) {
    let n = st.player.as_ref().map(|p| p.frame_count()).unwrap_or(0);
    let cur = st.player.as_ref().map(|p| p.display_frame()).unwrap_or(0);
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut st.dewarp.range_mode, RangeMode::Current, "Current frame");
        ui.radio_value(&mut st.dewarp.range_mode, RangeMode::Flags, "Between two flags");
        ui.radio_value(&mut st.dewarp.range_mode, RangeMode::Custom, "In / out frames");
    });
    match st.dewarp.range_mode {
        RangeMode::Current => {}
        RangeMode::Custom => {
            let max = n.saturating_sub(1);
            ui.horizontal(|ui| {
                ui.label("In");
                ui.add(egui::DragValue::new(&mut st.dewarp.first).range(0..=max));
                if ui.small_button("current").clicked() {
                    st.dewarp.first = cur;
                }
                ui.label("Out");
                ui.add(egui::DragValue::new(&mut st.dewarp.last).range(0..=max));
                if ui.small_button("current").clicked() {
                    st.dewarp.last = cur;
                }
            });
        }
        RangeMode::Flags => {
            if st.flags.items.len() < 2 {
                ui.weak("Add at least two flags (Flags tab) to use them as the range ends.");
            } else {
                let items: Vec<(u32, String)> = st.flags.items.iter().map(|f| (f.id, format!("#{} {}", f.frame, f.label))).collect();
                for (which, label) in [(0, "From"), (1, "To")] {
                    let sel = if which == 0 { &mut st.dewarp.flag_a } else { &mut st.dewarp.flag_b };
                    let text = items.iter().find(|(id, _)| Some(*id) == *sel).map(|(_, t)| t.clone()).unwrap_or_else(|| "choose a flag".into());
                    egui::ComboBox::from_label(label).selected_text(text).show_ui(ui, |ui| {
                        for (id, t) in &items {
                            ui.selectable_value(sel, Some(*id), t);
                        }
                    });
                }
            }
        }
    }
    if let Some((a, b)) = st.dewarp_selected_range() {
        let eta = st.dewarp.last_ms_per_frame.map(|m| format!(", about {:.0} s", m * (b - a + 1) as f64 / 1000.0)).unwrap_or_default();
        ui.weak(format!("Frames {a} - {b} ({} frame(s){eta})", b - a + 1));
    }
}

fn run_ui(ui: &mut egui::Ui, st: &mut AppState, ready: bool) {
    if let Some(j) = &st.dewarp.job {
        let f = j.fraction();
        let phase = j.progress.phase.lock().map(|s| s.clone()).unwrap_or_default();
        let done = j.progress.done.load(std::sync::atomic::Ordering::Relaxed);
        let total = j.progress.total.load(std::sync::atomic::Ordering::Relaxed);
        ui.add(egui::ProgressBar::new(f).show_percentage().text(format!("{done}/{total}  {phase}")));
        if ui.button("Cancel").clicked() {
            st.dewarp_cancel();
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    let range = st.dewarp_selected_range();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(ready, egui::Button::new("Process current frame")).clicked() {
            if let Some(p) = st.player.as_ref() {
                let c = p.display_frame();
                st.dewarp_start_frames(c, c);
            }
        }
        let many = range.map(|(a, b)| b > a).unwrap_or(false);
        if ui.add_enabled(ready && many, egui::Button::new("Process range")).on_hover_text("Processes every frame of the range on a background thread; stepping through it afterwards is instant.").clicked() {
            if let Some((a, b)) = range {
                st.dewarp_start_frames(a, b);
            }
        }
    });
    ui.checkbox(&mut st.dewarp.auto, "Process automatically when the frame stops changing");
}

fn export_ui(ui: &mut egui::Ui, st: &mut AppState, ready: bool) {
    ui.label(RichText::new("Export (always labelled as processed)").strong());
    ui.checkbox(&mut st.dewarp.export_stamp, "Burn \"PROCESSED (dewarp, experimental)\" into the exported images");
    ui.checkbox(&mut st.dewarp.export_compare, "Also save original | processed | displacement comparison");
    let has = st.dewarp_current_result().is_some();
    if ui.add_enabled(has && !st.dewarp.busy(), egui::Button::new("Save processed frame + displacement files")).on_hover_text("Processed PNG, flow-visualisation PNG, raw field (.npy float32 HxWx2), sidecar .json with all parameters; written to the export folder and logged in .framestep/dewarp/").clicked() {
        st.dewarp_export_current();
    }
    ui.add_space(4.0);
    ui.label(RichText::new("Processed video copy").strong());
    ui.add(egui::Label::new(RichText::new("Saved as a NEW file named <name>.dewarp-experimental.<ext>; the original video is never overwritten or modified (the output path is checked against the source, symlinks and spellings included).").small().weak()).wrap());
    ui.checkbox(&mut st.dewarp.ffv1, "Lossless (FFV1, large files)");
    if !st.dewarp.ffv1 {
        ui.add(egui::Slider::new(&mut st.dewarp.crf, 10..=28).text("H.264 CRF")).on_hover_text("Lower = higher quality / bigger file. 14 is visually lossless for most footage.");
        egui::ComboBox::from_label("Container").selected_text(match st.dewarp.container { Container::Auto => "Automatic", Container::Mp4 => "MP4", Container::Mkv => "MKV" }).show_ui(ui, |ui| {
            ui.selectable_value(&mut st.dewarp.container, Container::Auto, "Automatic (MP4 if the audio fits, else MKV)");
            ui.selectable_value(&mut st.dewarp.container, Container::Mp4, "MP4");
            ui.selectable_value(&mut st.dewarp.container, Container::Mkv, "MKV");
        });
    }
    ui.checkbox(&mut st.dewarp.watermark, "Burn a small \"processed\" label into the corner of the video");
    ui.checkbox(&mut st.dewarp.copy_audio, "Copy the audio stream unchanged");
    ui.horizontal(|ui| {
        ui.label("Frames");
        ui.radio_value(&mut st.dewarp.video_range, VideoRange::Selected, "Selected range");
        ui.radio_value(&mut st.dewarp.video_range, VideoRange::Whole, "Whole video");
    });
    ui.checkbox(&mut st.dewarp.video_next_to_source, "Save next to the original video (default: the export folder, .framestep/exports)");
    if ui.add_enabled(ready && !st.dewarp.busy(), egui::Button::new("Save processed video copy")).clicked() {
        st.dewarp_start_video();
    }
    if !st.dewarp.last_outputs.is_empty() {
        ui.add_space(2.0);
        ui.label(RichText::new("Last export:").small());
        for o in &st.dewarp.last_outputs {
            ui.add(egui::Label::new(RichText::new(o).small().weak()).wrap());
        }
    }
}

// ------------------------------------------------------------------ comparison window

fn upload(ctx: &egui::Context, name: &str, img: &image::RgbaImage, nearest: bool) -> egui::TextureHandle {
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    ctx.load_texture(name, ci, crate::shots::texture_options(nearest))
}

fn fit(avail: egui::Rect, w: f32, h: f32) -> egui::Rect {
    crate::shots::fit_rect(avail, w, h)
}

fn badge(ui: &egui::Ui, rect: egui::Rect, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(14.0), color);
    let r = egui::Rect::from_min_size(rect.min + egui::vec2(6.0, 6.0), galley.size() + egui::vec2(10.0, 4.0));
    ui.painter().rect_filled(r, 3.0, Color32::from_black_alpha(190));
    ui.painter().galley(r.min + egui::vec2(5.0, 2.0), galley, color);
}

pub fn show_window(ctx: &egui::Context, st: &mut AppState) {
    if !st.dewarp.window_open {
        return;
    }
    let mut open = true;
    egui::Window::new("Dewarp comparison - EXPERIMENTAL").id(egui::Id::unique("dewarp-compare")).open(&mut open).default_size([1100.0, 560.0]).resizable(true).show(ctx, |ui| {
        let t0 = std::time::Instant::now();
        compare_ui(ui, st);
        st.dewarp.max_ui_ms = st.dewarp.max_ui_ms.max(t0.elapsed().as_secs_f64() * 1000.0);
    });
    if !open {
        st.dewarp.window_open = false;
        st.dewarp.roi_mode = false;
    }
}

fn compare_ui(ui: &mut egui::Ui, st: &mut AppState) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.selectable_value(&mut st.dewarp.view, CompareView::SideBySide, "Side by side");
        ui.selectable_value(&mut st.dewarp.view, CompareView::Swipe, "Swipe");
        ui.selectable_value(&mut st.dewarp.view, CompareView::Toggle, "Toggle");
        ui.separator();
        ui.checkbox(&mut st.dewarp.show_flow, "Displacement");
        ui.separator();
        if ui.selectable_label(st.dewarp.roi_mode, "Select region").clicked() {
            st.dewarp.roi_mode = !st.dewarp.roi_mode;
        }
        if st.dewarp.params.roi.is_some() && ui.button("Whole frame").clicked() {
            st.dewarp.params.roi = None;
        }
        if st.dewarp.view == CompareView::Toggle && (ui.button("Flip original / processed").clicked()) {
            st.dewarp.show_processed_in_toggle = !st.dewarp.show_processed_in_toggle;
        }
    });
    let Some(p) = st.player.as_ref().filter(|p| p.ready()) else {
        ui.label("Open a video first.");
        return;
    };
    let (Some(orig_tex), Some(shown)) = (p.texture.clone(), p.shown.clone()) else {
        ui.label("Waiting for the frame…");
        return;
    };
    let (fw, fh) = (shown.width as f32, shown.height as f32);
    let result = st.dewarp_current_result();
    // processed + flow textures, keyed by (frame, params)
    if let Some(r) = &result {
        let key = format!("{}|{}", r.frame_index, st.dewarp.params.key());
        if st.dewarp.tex_proc.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
            let tex = upload(&ctx, "dewarp-proc", &r.corrected, st.dewarp.params.interp == Interp::Nearest);
            st.dewarp.tex_proc = Some((key.clone(), tex));
            st.dewarp.tex_flow = None;
        }
        if st.dewarp.show_flow && st.dewarp.tex_flow.is_none() {
            let viz = crate::dewarp::export::flow_viz(&r.field, r.max_disp.max(1.0));
            st.dewarp.tex_flow = Some((key, upload(&ctx, "dewarp-flow", &viz, false)));
        }
    }
    let proc_tex = result.as_ref().and_then(|_| st.dewarp.tex_proc.as_ref().map(|(_, t)| t.clone()));
    let avail = ui.available_rect_before_wrap();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(avail.width(), (avail.height() - 24.0).max(120.0)), egui::Sense::click_and_drag());
    let panes = match st.dewarp.view {
        CompareView::SideBySide => 2 + st.dewarp.show_flow as usize,
        _ => 1,
    };
    let gap = 6.0;
    let pw = (rect.width() - gap * (panes as f32 - 1.0)) / panes as f32;
    let pane = |i: usize| egui::Rect::from_min_size(rect.min + egui::vec2(i as f32 * (pw + gap), 0.0), egui::vec2(pw, rect.height()));
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let img_rect = |i: usize| fit(pane(i), fw, fh);
    let paint = |ui: &egui::Ui, r: egui::Rect, t: &egui::TextureHandle| {
        ui.painter().image(t.id(), r, uv, Color32::WHITE);
    };
    let no_proc = |ui: &egui::Ui, r: egui::Rect| {
        ui.painter().rect_filled(r, 0.0, Color32::from_gray(28));
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "Not processed yet with these settings.\nUse \"Process current frame\" in the Experimental tab.", egui::FontId::proportional(14.0), Color32::from_gray(190));
    };
    let mut main_rect = img_rect(0);
    match st.dewarp.view {
        CompareView::SideBySide => {
            let (a, b) = (img_rect(0), img_rect(1));
            paint(ui, a, &orig_tex);
            badge(ui, a, "Original", Color32::WHITE);
            match &proc_tex {
                Some(t) => paint(ui, b, t),
                None => no_proc(ui, b),
            }
            badge(ui, b, PROCESSED_LABEL, AMBER);
            if st.dewarp.show_flow {
                let c = img_rect(2);
                match st.dewarp.tex_flow.as_ref() {
                    Some((_, t)) if result.is_some() => paint(ui, c, t),
                    _ => no_proc(ui, c),
                }
                badge(ui, c, "Displacement field (hue = direction, saturation = size)", Color32::WHITE);
            }
        }
        CompareView::Swipe => {
            let r = img_rect(0);
            main_rect = r;
            let x = r.left() + r.width() * st.dewarp.swipe;
            paint(ui, r, &orig_tex);
            if let Some(t) = &proc_tex {
                let left = egui::Rect::from_min_max(r.min, egui::pos2(x, r.max.y));
                let uvl = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(st.dewarp.swipe, 1.0));
                ui.painter().image(t.id(), left, uvl, Color32::WHITE);
                badge(ui, left, PROCESSED_LABEL, AMBER);
            } else {
                no_proc(ui, egui::Rect::from_min_max(r.min, egui::pos2(x, r.max.y)));
            }
            ui.painter().line_segment([egui::pos2(x, r.top()), egui::pos2(x, r.bottom())], egui::Stroke::new(2.0, Color32::WHITE));
            let right = egui::Rect::from_min_max(egui::pos2(x, r.min.y), r.max);
            let galley = ui.painter().layout_no_wrap("Original".into(), egui::FontId::proportional(14.0), Color32::WHITE);
            let br = egui::Rect::from_min_size(egui::pos2(right.max.x - galley.size().x - 16.0, right.min.y + 6.0), galley.size() + egui::vec2(10.0, 4.0));
            ui.painter().rect_filled(br, 3.0, Color32::from_black_alpha(190));
            ui.painter().galley(br.min + egui::vec2(5.0, 2.0), galley, Color32::WHITE);
            if resp.dragged() && !st.dewarp.roi_mode {
                if let Some(pp) = resp.interact_pointer_pos() {
                    st.dewarp.swipe = ((pp.x - r.left()) / r.width()).clamp(0.0, 1.0);
                }
            }
        }
        CompareView::Toggle => {
            let r = img_rect(0);
            main_rect = r;
            if st.dewarp.show_processed_in_toggle {
                match &proc_tex {
                    Some(t) => paint(ui, r, t),
                    None => no_proc(ui, r),
                }
                badge(ui, r, PROCESSED_LABEL, AMBER);
            } else {
                paint(ui, r, &orig_tex);
                badge(ui, r, "Original", Color32::WHITE);
            }
            if resp.clicked() && !st.dewarp.roi_mode {
                st.dewarp.show_processed_in_toggle = !st.dewarp.show_processed_in_toggle;
            }
        }
    }
    // region of interest: drag on the first image
    let to_px = |pos: egui::Pos2, r: egui::Rect| ((pos.x - r.left()) / r.width() * fw, (pos.y - r.top()) / r.height() * fh);
    if st.dewarp.roi_mode {
        if resp.drag_started() {
            if let Some(pp) = resp.interact_pointer_pos() {
                st.dewarp.roi_drag = Some((pp, pp));
            }
        }
        if let (Some((a, _)), true) = (st.dewarp.roi_drag, resp.dragged()) {
            if let Some(pp) = resp.interact_pointer_pos() {
                st.dewarp.roi_drag = Some((a, pp));
            }
        }
        if resp.drag_stopped() {
            if let Some((a, b)) = st.dewarp.roi_drag.take() {
                let r = img_rect(0);
                let (ax, ay) = to_px(a, r);
                let (bx, by) = to_px(b, r);
                let (x0, x1) = (ax.min(bx).clamp(0.0, fw), ax.max(bx).clamp(0.0, fw));
                let (y0, y1) = (ay.min(by).clamp(0.0, fh), ay.max(by).clamp(0.0, fh));
                if x1 - x0 >= 32.0 && y1 - y0 >= 32.0 {
                    st.dewarp.params.roi = Some([x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32]);
                    st.dewarp.roi_mode = false;
                }
            }
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    let draw_roi = |ui: &egui::Ui, r: egui::Rect, roi: [f32; 4]| {
        let rr = egui::Rect::from_min_size(egui::pos2(r.left() + roi[0] / fw * r.width(), r.top() + roi[1] / fh * r.height()), egui::vec2(roi[2] / fw * r.width(), roi[3] / fh * r.height()));
        ui.painter().rect_stroke(rr, 0.0, egui::Stroke::new(1.5, AMBER), egui::StrokeKind::Inside);
    };
    if let Some([x, y, w, h]) = st.dewarp.params.roi {
        let n = if st.dewarp.view == CompareView::SideBySide { panes } else { 1 };
        for i in 0..n {
            draw_roi(ui, img_rect(i), [x as f32, y as f32, w as f32, h as f32]);
        }
    }
    if let Some((a, b)) = st.dewarp.roi_drag {
        ui.painter().rect_stroke(egui::Rect::from_two_pos(a, b), 0.0, egui::Stroke::new(1.5, Color32::LIGHT_GREEN), egui::StrokeKind::Inside);
    }
    let _ = main_rect;
    ui.horizontal(|ui| {
        ui.weak(match st.dewarp.params.interp {
            Interp::Nearest => "Pixels are resampled from the same frame (nearest neighbour).",
            Interp::Bilinear => "Pixels are resampled from the same frame (bilinear interpolation).",
        });
        if let Some(r) = &result {
            ui.weak(format!("| mean shift {:.2} px, max {:.2} px", r.mean_disp, r.max_disp));
        }
    });
}
