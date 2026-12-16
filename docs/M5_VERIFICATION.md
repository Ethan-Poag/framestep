# Milestone 5 verification - settings, rebindable hotkeys, polish

## What was built
* **Settings window** (File > Settings, `Ctrl+,` or Help > Keyboard shortcuts): tabs
  * *General*: theme (dark / light / follow system), UI scale, audio on/off when opening a video, the auto-return time (0 = never), settings file path, reset-all (with confirmation).
  * *Hotkeys*: every action (24) with its binding; click -> press the new key combination (Esc cancels); Clear / Default per action; Reset all; **conflicts are detected** and
    the user chooses "use it here (unbinds the other)" or cancel.
  * *Stamp*: text template (`{file} {filename} {time} {frame}`), position (4 corners), font size (automatic or px), margin, text colour, background box + colour, with a **live preview** rendered by the real rasteriser.
  * *Export*: default format (PNG/JPG), JPG quality, export folder (absolute, or relative to the video folder; browse dialog).
  * *Annotations*: default colour, stroke width and text size.
* **All shortcuts go through the action map** (`hotkeys.rs`): play/pause, step +-1/+-10, first/last, speed, audio, capture, cancel, flags (add/next/prev),
  undo/redo/delete, the four focus views, export, settings. Tooltips everywhere show the *current* binding (e.g. "Next flag (.)").
* **Persistence** (`settings.rs`): per-user config dir (Windows `%APPDATA%\FrameStep`, Linux `~/.config/framestep`), written atomically ~0.6 s after a change and on exit; tolerant of
  missing/unknown fields and corrupt files. Remembers **last folder**, **panel layout** (dock state), theme, hotkeys, stamp/export/annotation settings.
* Rough edges from earlier milestones fixed: index-scan **progress bar** while opening a video (M2), layout persistence, remembered folder, mode switching via menu/hotkeys, tooltips with hotkeys,
  consistent key names ("[" instead of "OpenBracket").

## Automated tests
`hotkeys::tests` (6): defaults unique and complete; **display/parse round trip for every egui key x every modifier combination**; exact modifier matching (Left vs Shift+Left vs Ctrl+Left,
Comma vs Ctrl+Comma); rebinding with free key, conflict report, replace, rebinding to the same key, unbind, per-action reset (steals back its default), reset all; serde round trip and tolerance
(unknown action, garbage binding, missing actions, duplicate bindings resolved); tooltip text.

`settings::tests` (7): defaults JSON round trip; save/load of changed settings incl. a rebound hotkey; missing file / partial file with unknown fields; corrupt file backed up to `.bad`;
out-of-range clamping; export-folder resolution (default/absolute/relative/blank); config-dir override.

`tests/m5_settings.rs` (9, through `FrameStepApp`/`AppState`):
| test | checks |
|---|---|
| `settings_persist_between_runs` | changed theme/scale/audio/timer/stamp/export/annotation/hotkey auto-saved by the debounce, identical after restart, editor defaults come from settings |
| `last_folder_is_remembered` | restart opens the last used folder; a command-line folder still wins |
| `stamp_settings_drive_new_screenshots` | custom template, bottom-right placement with margin (edge positions within 1.5 px), fixed size, colour, no background |
| `auto_return_timer_setting` | 5 s timer fires at 5 s; 0 disables it |
| `export_settings_folder_format_and_quality` | default folder, absolute and relative custom folders, JPG vs PNG via the export action, lower quality -> smaller file |
| `audio_default_applies_when_opening_a_video` | both values |
| `rebound_hotkeys_dispatch_to_the_new_actions` | defaults work, rebinding moves the action (old key dead), conflict refused then replaced (loser unbound), chord `Ctrl+Alt+K`, Esc cancels capture, `1`-`4` switch views, bindings survive restart |
| `panel_layout_persists_and_bad_layouts_fall_back` | custom arrangement restored after restart; layouts missing a panel or garbage fall back to the default |
| `corrupt_settings_file_does_not_stop_the_app` | defaults + `.bad` backup |

Bug found by these tests: a never-laid-out panel serialises NaN rectangles as `null`, which cannot be read back, so a saved layout was silently discarded; layouts are now normalised on save.

**Windows build under wine**: the cross-compiled (FFmpeg 9.1) test executables for the unit tests, m2, m3, m4, m5 and frame_accuracy suites were run under wine: all pass
(63 unit, 6 + 6 + 6 + 9 + 9).

## Real GUI (Xvfb + wine)
`scripts/gui/m5_settings.txt`: open settings with `Ctrl+,`, rebind "Take screenshot" from `S` to `C` by clicking and pressing the key, edit the stamp template by typing, close with Esc,
press `S` (nothing happens), press `C` (capture armed), drag a region -> the new screenshot carries the custom stamp "ntsc2997_opengop at 3s f10". `scripts/gui/m5_restart.txt` restarts with the same config
dir: `C` still arms capture (hotkey persisted). Screenshots `m5_linux_*.png`, `m5_wine_*.png` (settings window, hotkeys table, stamp preview). The saved `settings.json` contained the new
binding and template on both platforms.

## Rough / not verified
* Settings changes to the stamp apply to *new* screenshots only (by design); no "re-stamp all" command.
* Hotkeys are global to the window: e.g. `Space` also works while the settings window is open (typing in a text field is protected).
* Not verified: behaviour with other keyboard layouts (egui reports logical keys; `[`/`]`/`,`/`.` may need rebinding on layouts where they need AltGr), real Windows, high-DPI scaling beyond the UI-scale slider.
* Key repeat on held arrow keys relies on OS auto-repeat; not measured on real hardware.

## M5.1 - folder browser tile layout fix
Long names used to wrap and overlap the metadata. Tile geometry is now a pure function (`ui/tile_layout.rs`): thumbnail 16:9 with a minimum
width, every text row exactly one line high and elided with "…" (name, info, size/error; full name + path in the tooltip), text beside the thumbnail
only when it has >= 96 px, otherwise stacked under it. Folder rows are elided too. Panels can't be dragged narrower than 190 px
(`egui_dock` separator `extra`), where the stacked layout is used. Tests: no row/thumbnail overlap, one-line rows, 16:9 + minimum thumbnail and
stacking threshold for widths 40-900 px. Real GUI at default/wide/narrow/minimum panel widths on Linux and wine with long file names, hyphen/underscore/space names and a long folder name:
`artifacts/screenshots/m51_*.png` (`scripts/gui/m51_width.txt`).
