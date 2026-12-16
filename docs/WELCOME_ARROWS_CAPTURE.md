# Welcome dialog, arrow-key routing, stay-on-view capture (v0.1.3)

## Welcome / help dialog
* Shown on **first launch** (setting `show_welcome`, default on). Two tabs: **How to use FrameStep** (plain-language guide: open a folder or video, step frames, flag moments, crop & capture, draw, edit the stamp, where files are saved - the hidden `.framestep` folder and the exports folder -, full screen & zoom, export size / ratio modes, after-capture setting, arrow keys) and **Keyboard shortcuts** (a table of *all* actions with their **current** bindings - rebinds, unbound keys show as "not set"; the guide text uses the live bindings too).
* Bottom: **"Don't show this again"** checkbox (saved immediately with the other settings), Close. Closing without ticking it shows the dialog again next launch.
* Reopen any time: **Help menu**, the **`?` key** (action "Show the help / welcome guide", rebindable; matches with or without Shift so it works on any keyboard layout; the same key closes it), or **Settings > Welcome** (checkbox for showing it at start-up + buttons to open the guide / shortcuts). Esc closes it.
* Esc precedence is now: cancel capture > leave full screen > close the welcome dialog > close settings > deselect.

## Arrow keys follow the focused pane
* The pane the arrows control is shown with a **blue border** in the focus window. Video only -> video; Screenshot view and Tile grid -> screenshots; Video + last screenshot -> whichever half was clicked last (video by default). Full screen is always the video.
* **Video focus**: Left/Right (and Shift+ for 10) step frames as before (hold to repeat). **Screenshot focus**: the same keys (the actions "Previous/Next frame", "Back/Forward 10") flip to the previous/next screenshot (clamped, Shift = 10), and the new actions **Previous/Next screenshot** (default **Up/Down**, rebindable, listed in Settings > Hotkeys and the welcome table) do the same. Up/Down do nothing when the video has focus.
* Typing in a text field is never affected (hotkeys are suspended while a text box has keyboard focus).
* Arrow keys **do not nudge annotations** (they never did), so a selected annotation does not change anything: with screenshots focused the arrows flip screenshots (the selection is cleared by the flip because it belongs to the previous screenshot).
* The screenshot half of "video + last screenshot" now shows the *selected* screenshot (the newest one after a capture).

## After capture: stay on the current view (default)
* Taking a screenshot no longer switches the view: video view, full screen, video + screenshot all stay as they are. A toast confirms: **"Saved shot 5m32s frame25"** (also in full screen). The new screenshot becomes the selected one.
* Settings > General > **After capture**: *Stay on the current view (default)* or *Open the screenshot* (old behaviour: Screenshot view, auto-return to tiles after the timer; in full screen it is shown after leaving).

Tests: `tests/v013b_features.rs`, `tests/fs_keys.rs` (real UI passes: text-field typing, `?` key, Esc). Screenshots: `artifacts/screenshots/v013_welcome_*.png`, `v013_stay_toast.png`, `v013_shots_focus_*.png`, `v013_video_focus_stepped.png`.
