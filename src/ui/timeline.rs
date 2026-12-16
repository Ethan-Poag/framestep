use crate::app::AppState;
use crate::playback::SPEEDS;
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};

pub fn show(ui: &mut egui::Ui, st: &mut AppState) {
    let Some(p) = st.player.as_mut() else {
        ui.add_space(12.0);
        ui.vertical_centered(|ui| ui.weak("Open a video to use the timeline."));
        return;
    };
    let ready = p.ready();

    // --- scrubber ---
    let height = 34.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click_and_drag());
    let track = Rect::from_min_max(
        Pos2::new(rect.left() + 6.0, rect.center().y - 5.0),
        Pos2::new(rect.right() - 6.0, rect.center().y + 5.0),
    );
    let frames = p.frame_count();
    let dur = p.duration().max(1e-9);
    if ready && frames > 1 {
        if resp.drag_started() || resp.is_pointer_button_down_on() {
            p.begin_scrub();
        }
        if resp.dragged() || resp.clicked() || resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let f = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
                let n = p.index.as_ref().unwrap().table.frame_at_time(f * dur);
                p.goto_frame(n);
            }
        }
        if resp.drag_stopped() || (p.scrubbing() && !resp.is_pointer_button_down_on() && !resp.dragged()) {
            p.end_scrub();
        }
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(track, 3.0, Color32::from_gray(40));
    let cur_frac = if ready && frames > 1 {
        (p.index.as_ref().unwrap().table.time_secs(p.cur.min(frames - 1)) / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let x = track.left() + track.width() * cur_frac;
    painter.rect_filled(Rect::from_min_max(track.min, Pos2::new(x, track.max.y)), 3.0, Color32::from_rgb(40, 110, 170));
    // second ticks (only if not too dense)
    if ready && dur / 1.0 < track.width() as f64 / 6.0 {
        for s in 1..(dur as i64 + 1) {
            let tx = track.left() + track.width() * (s as f64 / dur) as f32;
            painter.line_segment([Pos2::new(tx, track.bottom()), Pos2::new(tx, track.bottom() + 4.0)], Stroke::new(1.0, Color32::from_gray(90)));
        }
    }
    // playhead
    painter.line_segment([Pos2::new(x, rect.top() + 2.0), Pos2::new(x, rect.bottom() - 2.0)], Stroke::new(2.0, Color32::from_rgb(255, 200, 60)));
    painter.circle_filled(Pos2::new(x, rect.top() + 4.0), 4.0, Color32::from_rgb(255, 200, 60));
    if ready && frames > 1 {
        if let Some(h) = resp.hover_pos() {
            let f = ((h.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
            let ix = p.index.as_ref().unwrap();
            let n = ix.table.frame_at_time(f * dur);
            resp.on_hover_text(format!(
                "frame {n}  ({}  frame{})",
                crate::media::timebase::format_stamp_time(ix.table.second_of(n)),
                ix.table.frame_in_second(n)
            ));
        }
    }

    // --- transport row ---
    ui.horizontal(|ui| {
        ui.add_enabled_ui(ready, |ui| {
            if ui.button("|<").on_hover_text("First frame (Home)").clicked() {
                p.pause();
                p.goto_frame(0);
            }
            if ui.button("< Frame").on_hover_text("Previous frame (Left)").clicked() {
                p.step(-1);
            }
            let label = if p.is_playing() { "Pause" } else { "Play" };
            if ui.add_sized([84.0, 24.0], egui::Button::new(label)).on_hover_text("Play / pause (Space)").clicked() {
                p.toggle_play();
            }
            if ui.button("Frame >").on_hover_text("Next frame (Right)").clicked() {
                p.step(1);
            }
            if ui.button(">|").on_hover_text("Last frame (End)").clicked() {
                p.pause();
                let last = p.frame_count().saturating_sub(1);
                p.goto_frame(last);
            }
            ui.separator();
            ui.label("Speed");
            let mut speed = p.clock.speed;
            egui::ComboBox::from_id_salt("speed")
                .width(64.0)
                .selected_text(format_speed(speed))
                .show_ui(ui, |ui| {
                    for s in SPEEDS {
                        ui.selectable_value(&mut speed, *s, format_speed(*s));
                    }
                });
            if (speed - p.clock.speed).abs() > 1e-9 {
                p.set_speed(speed);
            }
            ui.separator();
            let has_audio = p.has_audio();
            let on = p.audio_enabled && has_audio;
            let label = if on { "Audio: on" } else { "Audio: off" };
            let r = ui.add_enabled(has_audio, egui::Button::new(label).selected(on)).on_hover_text(if has_audio {
                format!("Toggle audio (M). {} Audio plays at 1x speed only.", p.audio_status)
            } else {
                p.audio_status.clone()
            });
            if r.clicked() {
                let v = !p.audio_enabled;
                p.set_audio_enabled(v);
            }
        });
    });

    // --- readout row ---
    ui.horizontal(|ui| {
        let mono = |s: String| egui::RichText::new(s).monospace();
        if ready {
            let n = p.display_frame();
            ui.label(mono(format!("Frame {n}  ({frames} total, first = 0)")));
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
            ui.spinner();
            ui.label("Opening and indexing video…");
        }
    });
}

fn format_speed(s: f64) -> String {
    if (s - s.round()).abs() < 1e-9 { format!("{}x", s as i64) } else { format!("{s}x") }
}
