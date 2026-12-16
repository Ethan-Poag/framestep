use crate::app::AppState;
use crate::media::timebase::{format_clock, format_stamp_time};
use crate::playback::SPEEDS;
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};

const MARKER_HIT_PX: f32 = 7.0;

fn color32(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    if st.player.is_none() {
        ui.add_space(12.0);
        ui.vertical_centered(|ui| ui.weak("Open a video to use the timeline."));
        return;
    }
    scrubber(ui, st);
    transport_row(ui, st);
    readout_row(ui, st);
    flag_editor_window(ui.ctx(), st);
}

pub fn scrubber(ui: &mut egui::Ui, st: &mut AppState) {
    let height = 38.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click_and_drag());
    let track = Rect::from_min_max(Pos2::new(rect.left() + 8.0, rect.center().y - 4.0), Pos2::new(rect.right() - 8.0, rect.center().y + 8.0));
    let Some(p) = st.player.as_mut() else { return };
    let ready = p.ready();
    let frames = p.frame_count();
    let dur = p.duration().max(1e-9);
    let x_of_time = |t: f64| track.left() + track.width() * (t / dur).clamp(0.0, 1.0) as f32;
    let flag_xs: Vec<(u32, f32, [u8; 4])> = if ready {
        st.flags.items.iter().map(|f| (f.id, x_of_time(f.time), f.color)).collect()
    } else {
        vec![]
    };
    let marker_at = |pos: Pos2| -> Option<u32> {
        if pos.y > track.top() + 4.0 {
            return None; // only the top strip of the scrubber hits markers
        }
        flag_xs.iter().filter(|(_, x, _)| (x - pos.x).abs() <= MARKER_HIT_PX).min_by(|a, b| (a.1 - pos.x).abs().total_cmp(&(b.1 - pos.x).abs())).map(|(id, _, _)| *id)
    };
    let p = st.player.as_mut().unwrap();
    let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
    let press_origin = ui.input(|i| i.pointer.press_origin());
    let on_marker_press = press_origin.and_then(&marker_at).is_some();

    if ready && frames > 1 {
        if (resp.drag_started() || resp.is_pointer_button_down_on()) && !on_marker_press {
            p.begin_scrub();
        }
        if (resp.dragged() || resp.clicked() || resp.drag_started()) && !on_marker_press {
            if let Some(pos) = pointer {
                let f = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
                let n = p.index.as_ref().unwrap().table.frame_at_time(f * dur);
                p.goto_frame(n);
            }
        }
        if resp.drag_stopped() || (p.scrubbing() && !resp.is_pointer_button_down_on() && !resp.dragged()) {
            p.end_scrub();
        }
    }
    let cur = p.cur.min(frames.saturating_sub(1));
    let cur_time = if ready && frames > 0 { p.index.as_ref().unwrap().table.time_secs(cur) } else { 0.0 };
    let shown_frame = p.display_frame();

    // marker interactions
    if resp.clicked() {
        if let Some(id) = pointer.and_then(&marker_at) {
            st.jump_to_flag(id);
        }
    }
    if resp.double_clicked() {
        if let Some(id) = pointer.and_then(&marker_at) {
            st.flag_editing = Some(id);
            st.flag_edit_focus = true;
        }
    }
    if resp.secondary_clicked() {
        if let Some(pos) = pointer {
            st.flag_ctx = marker_at(pos);
            let f = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
            st.flag_ctx_frame = st.player.as_ref().and_then(|p| p.index.as_ref()).map(|i| i.table.frame_at_time(f * dur)).unwrap_or(0);
        }
    }
    let ctx_flag = st.flag_ctx;
    let ctx_frame = st.flag_ctx_frame;
    resp.context_menu(|ui| {
        if let Some(id) = ctx_flag {
            if let Some(fl) = st.flags.get(id).cloned() {
                ui.label(egui::RichText::new(&fl.label).strong());
                if ui.button("Edit label…").clicked() {
                    st.flag_editing = Some(id);
                    st.flag_edit_focus = true;
                    ui.close();
                }
                if ui.button("Jump to this flag").clicked() {
                    st.jump_to_flag(id);
                    ui.close();
                }
                if ui.button("Delete flag").clicked() {
                    st.delete_flag(id);
                    ui.close();
                }
            }
        } else {
            if ui.button(format!("Add flag here (frame {ctx_frame})")).clicked() {
                if let Some(id) = st.add_flag_at(ctx_frame, "") {
                    st.flag_editing = Some(id);
                    st.flag_edit_focus = true;
                }
                ui.close();
            }
            if ui.button("Add flag at current frame").clicked() {
                if let Some(id) = st.add_flag_here("") {
                    st.flag_editing = Some(id);
                    st.flag_edit_focus = true;
                }
                ui.close();
            }
        }
    });

    // ---- drawing ----
    let painter = ui.painter_at(rect);
    painter.rect_filled(track, 3.0, Color32::from_gray(40));
    let cur_frac = if ready && frames > 1 { (cur_time / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let x = track.left() + track.width() * cur_frac;
    painter.rect_filled(Rect::from_min_max(track.min, Pos2::new(x, track.max.y)), 3.0, Color32::from_rgb(40, 110, 170));
    if ready && dur < track.width() as f64 / 6.0 {
        for s in 1..(dur as i64 + 1) {
            let tx = x_of_time(s as f64);
            painter.line_segment([Pos2::new(tx, track.bottom()), Pos2::new(tx, track.bottom() + 4.0)], Stroke::new(1.0, Color32::from_gray(90)));
        }
    }
    // screenshot ticks (small white marks under the track)
    for s in &st.shots {
        if ready {
            let sx = x_of_time(st.frame_time(s.meta.frame));
            painter.circle_filled(Pos2::new(sx, track.bottom() + 6.0), 2.5, Color32::from_gray(220));
        }
    }
    // flag markers
    for (id, fx, col) in &flag_xs {
        let c = color32(*col);
        let hot = st.flag_editing == Some(*id);
        painter.line_segment([Pos2::new(*fx, track.top() - 2.0), Pos2::new(*fx, track.bottom())], Stroke::new(if hot { 3.0 } else { 2.0 }, c));
        let tri = vec![Pos2::new(*fx, rect.top() + 1.0), Pos2::new(*fx + 9.0, rect.top() + 5.0), Pos2::new(*fx, rect.top() + 9.0)];
        painter.add(egui::Shape::convex_polygon(tri, c, Stroke::new(1.0, Color32::BLACK)));
    }
    // playhead
    painter.line_segment([Pos2::new(x, rect.top() + 2.0), Pos2::new(x, rect.bottom() - 2.0)], Stroke::new(2.0, Color32::from_rgb(255, 255, 255)));
    painter.circle_filled(Pos2::new(x, rect.bottom() - 4.0), 4.0, Color32::WHITE);
    let _ = shown_frame;

    // hover tooltip
    if ready && frames > 1 {
        if let Some(h) = resp.hover_pos() {
            if let Some(id) = marker_at(h) {
                if let Some(f) = st.flags.get(id) {
                    resp.on_hover_text(format!("{}\nframe {}  ({})\nClick: jump  Double-click: edit  Right-click: menu", f.label, f.frame, format_clock(f.time)));
                }
            } else {
                let f = ((h.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
                let ix = st.player.as_ref().unwrap().index.as_ref().unwrap();
                let n = ix.table.frame_at_time(f * dur);
                resp.on_hover_text(format!("frame {n}  ({}  frame{})\nRight-click: add a flag here", format_stamp_time(ix.table.second_of(n)), ix.table.frame_in_second(n)));
            }
        }
    }
}

fn transport_row(ui: &mut egui::Ui, st: &mut AppState) {
    use crate::hotkeys::Action as A;
    let tip_first = st.tip("First frame", A::FirstFrame);
    let tip_prev = st.tip("Previous frame", A::StepBack);
    let tip_play = st.tip("Play / pause", A::PlayPause);
    let tip_next = st.tip("Next frame", A::StepForward);
    let tip_last = st.tip("Last frame", A::LastFrame);
    let tip_audio = st.tip("Toggle audio", A::ToggleAudio);
    let tip_fprev = st.tip("Previous flag", A::PrevFlag);
    let tip_fadd = st.tip("Add a flag at this frame", A::AddFlag);
    let tip_fnext = st.tip("Next flag", A::NextFlag);
    let tip_speed = format!("Playback speed ({} / {})", st.settings.hotkeys.binding(A::SpeedDown).map(|b| b.pretty()).unwrap_or_default(), st.settings.hotkeys.binding(A::SpeedUp).map(|b| b.pretty()).unwrap_or_default());
    let ready = st.player.as_ref().map(|p| p.ready()).unwrap_or(false);
    ui.horizontal(|ui| {
        ui.add_enabled_ui(ready, |ui| {
            let p = st.player.as_mut().unwrap();
            if ui.button("|<").on_hover_text(&tip_first).clicked() {
                p.pause();
                p.goto_frame(0);
            }
            if ui.button("< Frame").on_hover_text(&tip_prev).clicked() {
                p.step(-1);
            }
            let label = if p.is_playing() { "Pause" } else { "Play" };
            if ui.add_sized([84.0, 24.0], egui::Button::new(label)).on_hover_text(&tip_play).clicked() {
                p.toggle_play();
            }
            if ui.button("Frame >").on_hover_text(&tip_next).clicked() {
                p.step(1);
            }
            if ui.button(">|").on_hover_text(&tip_last).clicked() {
                p.pause();
                let last = p.frame_count().saturating_sub(1);
                p.goto_frame(last);
            }
            ui.separator();
            ui.label("Speed");
            let mut speed = p.clock.speed;
            let cb = egui::ComboBox::from_id_salt("speed").width(64.0).selected_text(format_speed(speed)).show_ui(ui, |ui| {
                ui.set_min_width(64.0);
                for s in SPEEDS {
                    ui.selectable_value(&mut speed, *s, format_speed(*s));
                }
            });
            cb.response.on_hover_text(&tip_speed);
            if (speed - p.clock.speed).abs() > 1e-9 {
                p.set_speed(speed);
            }
            ui.separator();
            let has_audio = p.has_audio();
            let on = p.audio_enabled && has_audio;
            let label = if on { "Audio: on" } else { "Audio: off" };
            let r = ui.add_enabled(has_audio, egui::Button::new(label).selected(on)).on_hover_text(if has_audio {
                format!("{tip_audio}. {} Audio plays at 1x speed only.", p.audio_status)
            } else {
                p.audio_status.clone()
            });
            if r.clicked() {
                let v = !p.audio_enabled;
                p.set_audio_enabled(v);
            }
            ui.separator();
            if ui.button("|< Flag").on_hover_text(&tip_fprev).clicked() {
                st.prev_flag();
            }
            if ui.button("+ Flag").on_hover_text(&tip_fadd).clicked() {
                if let Some(id) = st.add_flag_here("") {
                    st.flag_editing = Some(id);
                    st.flag_edit_focus = true;
                }
            }
            if ui.button("Flag >|").on_hover_text(&tip_fnext).clicked() {
                st.next_flag();
            }
        });
    });
}

fn readout_row(ui: &mut egui::Ui, st: &AppState) {
    let p = st.player.as_ref().unwrap();
    ui.horizontal(|ui| {
        let mono = |s: String| egui::RichText::new(s).monospace();
        if p.ready() {
            let n = p.display_frame();
            ui.label(mono(format!("Frame {n}  ({} total, first = 0)", p.frame_count())));
            ui.separator();
            ui.label(mono(p.time_readout()));
            ui.separator();
            ui.label(mono(p.stamp_readout())).on_hover_text("Time (whole seconds) and frame index within that second - the stamp used for screenshots");
            if let Some(i) = &p.info {
                ui.separator();
                ui.label(mono(format!("{:.3} fps  {}x{}  {}", i.fps, i.width, i.height, i.codec)));
            }
        } else if let Some(e) = &p.error {
            ui.colored_label(Color32::LIGHT_RED, e);
        } else {
            ui.add(egui::ProgressBar::new(p.index_progress).desired_width(220.0).show_percentage());
            ui.label("Opening and indexing video…");
        }
    });
}

pub fn flag_editor_window(ctx: &egui::Context, st: &mut AppState) {
    let Some(id) = st.flag_editing else { return };
    let Some(flag) = st.flags.get(id).cloned() else {
        st.flag_editing = None;
        return;
    };
    let mut open = true;
    let mut close = false;
    egui::Window::new("Flag").id(egui::Id::unique("flag-editor")).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -190.0]).show(ctx, |ui| {
        ui.label(format!("Frame {}   {}", flag.frame, format_clock(flag.time)));
        let mut label = flag.label.clone();
        let mut out = egui::TextEdit::singleline(&mut label).desired_width(260.0).hint_text("Label").show(ui);
        let r = out.response.clone();
        if st.flag_edit_focus {
            // focus the field with the whole default label selected, so typing replaces it
            r.request_focus();
            let n = label.chars().count();
            out.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
            out.state.store(ui.ctx(), r.id);
            st.flag_edit_focus = false;
        }
        if r.changed() {
            st.rename_flag(id, &label);
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            close = true;
        }
        ui.horizontal(|ui| {
            ui.label("Colour");
            let mut c = color32(flag.color);
            if ui.color_edit_button_srgba(&mut c).changed() {
                st.set_flag_color(id, c.to_srgba_unmultiplied());
            }
            if ui.button("Delete").clicked() {
                st.delete_flag(id);
                close = true;
            }
            if ui.button("Done").clicked() {
                close = true;
            }
        });
    });
    if !open || close {
        st.flag_editing = None;
    }
}

fn format_speed(s: f64) -> String {
    if (s - s.round()).abs() < 1e-9 { format!("{}x", s as i64) } else { format!("{s}x") }
}
