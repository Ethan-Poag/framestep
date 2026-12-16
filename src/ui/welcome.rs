//! First-launch welcome / help dialog: a plain-language guide and a table of the *current* hotkeys.

use crate::app::{AppState, WelcomeTab};
use crate::hotkeys::Action;
use egui::{Color32, RichText};

/// Current binding of an action as text ("Space", "Shift+Left", ... or "not set").
pub fn key_text(st: &AppState, a: Action) -> String {
    st.settings.hotkeys.binding(a).map(|b| b.pretty()).unwrap_or_else(|| "not set".into())
}

/// The guide as (heading, paragraphs). Key names are read from the live bindings, so rebinds show up.
pub fn guide(st: &AppState) -> Vec<(&'static str, Vec<String>)> {
    let k = |a| key_text(st, a);
    vec![
        (
            "1. Open a folder or a video",
            vec![
                "Use the Folder panel on the left: type or paste a folder path, press \"Open folder...\", or click through the folders. Every video in the folder is listed with a small picture. Click a video to open it.".into(),
                "You can also start FrameStep with a video file (for example by choosing \"Open with\").".into(),
            ],
        ),
        (
            "2. Step through the video",
            vec![
                format!("{} plays and pauses. {} and {} move one single frame back or forward (hold the key to keep going); with Shift they jump 10 frames. Frame stepping is exact in both directions.", k(Action::PlayPause), k(Action::StepBack), k(Action::StepForward)),
                "Drag the line at the bottom (the timeline) to move quickly through the video. The numbers next to it show the frame, the time, and the stamp (for example \"5m32s frame25\" = 25 frames into second 5m32s).".into(),
                format!("{} makes it slower and {} faster. {} turns the sound on or off.", k(Action::SpeedDown), k(Action::SpeedUp), k(Action::ToggleAudio)),
            ],
        ),
        (
            "3. Flag a moment",
            vec![format!("Press {} to put a flag on the current frame and type a short name (for example \"breach\"). Flags appear as little markers on the timeline and are listed in the Flags tab on the right. {} jumps to the previous flag and {} to the next one. Right-click the timeline for more choices.", k(Action::AddFlag), k(Action::PrevFlag), k(Action::NextFlag))],
        ),
        (
            "4. Crop and capture a screenshot",
            vec![
                format!("Pause on the frame you want and press {} (or the Capture button). Then drag a rectangle over the part of the picture you want. The screenshot is cut from the original video picture, at its full original quality - the size of your window does not matter.", k(Action::Capture)),
                format!("Press {} to cancel. After you capture, the layout does not change: you stay on the video (even in full screen) and a small message confirms it; in the split view the new screenshot appears in the screenshot half. If you prefer to jump to the screenshot, choose \"Switch to the screenshot view\" under Settings > After capture.", k(Action::Cancel)),
                "The screenshot gets a stamp with the file name, the time and the frame number, for example \"whale01  5m32s  frame25\".".into(),
            ],
        ),
        (
            "5. Draw on a screenshot",
            vec![
                format!("Switch to the Screenshot view (press {}, or click a picture in the Tile grid). On the right, pick a tool - rectangle, ellipse, arrow, line, freehand or text - and drag on the picture. Choose \"Select / move\" to move or resize something, and press {} to remove it. {} undoes and {} redoes.", k(Action::ViewShot), k(Action::DeleteSelected), k(Action::Undo), k(Action::Redo)),
                "The stamp is also an object you can click, move, change or hide. Your drawings stay editable - open the screenshot again later and change them.".into(),
                format!("When the screenshots are the active panel (it has a blue border), {} and {} - and the Up / Down keys - flip to the previous and next screenshot. When the video is active, the same keys step through frames.", k(Action::StepBack), k(Action::StepForward)),
            ],
        ),
        (
            "6. Where your files are saved",
            vec![
                "Next to your videos FrameStep makes a hidden folder called \".framestep\". It holds your screenshots (the untouched originals), your drawings, and your flags. Copy the whole video folder and everything goes with it.".into(),
                "Pictures you export (with the drawings and stamp on them) go into \".framestep/exports\" by default. You can choose another folder in Settings > Export.".into(),
            ],
        ),
        (
            "7. Full screen and zoom",
            vec![
                format!("{} (or double-click the video) shows the video full screen; {} leaves it. Move the mouse to show the controls.", k(Action::ToggleFullscreen), k(Action::Cancel)),
                format!("Turn the mouse wheel to zoom in where the pointer is. Drag with the middle mouse button (or hold Space and drag) to move around. {} shows the whole picture again. Zooming only changes what you see - screenshots are never affected.", k(Action::ResetZoom)),
            ],
        ),
        (
            "8. Size of exported pictures (Settings > Export)",
            vec![
                "When you export a screenshot you choose how big the picture should be, for example 1920 x 1080. FrameStep enlarges the screenshot only by whole numbers (each original dot becomes an exact block of dots), so nothing is blurred or invented. Your drawings and the stamp are added afterwards, sharp, at the final size.".into(),
                "\"Integer fit\" keeps the blocks all the same size and adds a plain border if needed. \"Fill exactly\" fills the whole size, but some blocks are one dot wider than others. \"Native\" saves the picture at its original size. \"Free ratio\" lets the crop keep its own shape while one side (width or height) is set to the number you choose.".into(),
                "A screenshot that is already bigger than the chosen size is never made smaller.".into(),
            ],
        ),
        (
            "9. More",
            vec![format!("{} opens Settings (hotkeys, stamp, export, colours and more). {} opens this guide again - also under Help.", k(Action::OpenSettings), k(Action::ShowHelp))],
        ),
    ]
}

pub fn show(ctx: &egui::Context, st: &mut AppState) {
    if !st.welcome_open {
        return;
    }
    let mut open = true;
    let mut dont_show = !st.settings.show_welcome;
    let mut close = false;
    egui::Window::new("Welcome to FrameStep")
        .id(egui::Id::unique("welcome-window"))
        .open(&mut open)
        .collapsible(false)
        .default_size([720.0, 560.0])
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut st.welcome_tab, WelcomeTab::Guide, "How to use FrameStep");
                ui.selectable_value(&mut st.welcome_tab, WelcomeTab::Shortcuts, "Keyboard shortcuts");
            });
            ui.separator();
            let height = (ui.available_height() - 44.0).max(120.0);
            egui::ScrollArea::vertical().id_salt(("welcome-scroll", st.welcome_tab as u8)).max_height(height).auto_shrink([false, false]).show(ui, |ui| match st.welcome_tab {
                WelcomeTab::Guide => {
                    ui.label("FrameStep is a free, open-source video player for research and analysis. Step through a video frame by frame, flag the moments that matter, and save native-pixel screenshots that you can annotate and export with a time and frame stamp.");
                    for (title, paras) in guide(st) {
                        ui.add_space(8.0);
                        ui.label(RichText::new(title).strong().size(16.0));
                        for p in paras {
                            ui.add(egui::Label::new(p).wrap());
                        }
                    }
                }
                WelcomeTab::Shortcuts => shortcuts(ui, st),
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.checkbox(&mut dont_show, "Don't show this again");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                    ui.weak("Reopen any time: Help menu, or press the ? key");
                });
            });
        });
    if dont_show == st.settings.show_welcome {
        st.settings.show_welcome = !dont_show;
        st.mark_settings_dirty();
    }
    if !open || close {
        st.welcome_open = false;
    }
}

fn shortcuts(ui: &mut egui::Ui, st: &AppState) {
    ui.weak("These are your current keys (changes you make in Settings > Hotkeys show up here). Mouse: wheel = zoom, middle-drag or Space+drag = move the picture, double-click the video = full screen.");
    egui::Grid::new("welcome-keys").num_columns(2).spacing([24.0, 5.0]).striped(true).show(ui, |ui| {
        for group in Action::GROUPS {
            ui.label(RichText::new(group).strong().color(Color32::from_rgb(120, 190, 255)));
            ui.label("");
            ui.end_row();
            for a in Action::ALL.iter().filter(|a| a.group() == group) {
                ui.label(a.label());
                ui.label(RichText::new(key_text(st, *a)).monospace());
                ui.end_row();
            }
        }
    });
}
