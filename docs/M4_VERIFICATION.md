# Milestone 4 verification - flags and project persistence

## What was built
* **Flags**: labelled, coloured markers at a frame (`flags.rs`, `state_flags.rs`).
  * Add: `F`, the **+ Flag** button, the **Flags** panel, or right-click the timeline ("Add flag here" at the
    pointer's frame / "at current frame"). A small editor window opens with the label selected; typing replaces the
    default name; Enter / Done closes.
  * Edit: double-click or right-click a marker (Edit label, colour, Delete), or edit the label/colour inline in the
    Flags panel (a second tab next to the annotation tools).
  * Delete: marker context menu, editor, panel `x`.
  * Jump: click a marker, `Go` in the panel, **next / previous flag** (`.` / `,`, buttons) - jumping pauses and lands
    on the exact frame.
  * Markers are drawn on the scrubber (coloured flags, hover tooltip with label/frame/time); screenshot frames show
    as small white dots under the track.
* **Project persistence** (`.framestep` in the video's folder): `videos/<file>.json` (flags + frame count for sanity),
  `shots/*.png|json` (M2/M3). Everything is re-read when the video is opened; writes are atomic; broken or foreign
  JSON files are ignored instead of crashing. Flags are per video even when several videos share a folder; if a
  video's frame count no longer matches the saved flags a warning toast is shown.

## Automated tests
`flags::tests` (4, unit): ids never reused, default labels, sorting, rename/move/remove, next/previous navigation,
serde round trip and tolerance of missing fields.

`tests/m4_flags.rs` (6, through `AppState` with a real `Player`):
| test | checks |
|---|---|
| `add_rename_recolour_delete_flags` | frame/time of a flag added at frame 45 (=1.5 s), rename, colour, delete closes the editor |
| `jump_next_previous_move_the_player_to_exact_frames` | next/prev walk 30 -> 95 -> 140 and back, returns `None` at the ends, jumping while playing pauses and shows exactly the flag's frame |
| `flags_persist_across_reopen` | rename/colour changes saved immediately, file content, fresh app loads identical flags |
| `whole_project_round_trip_flags_screenshots_annotations` | flag + screenshot + ellipse + text; reopen in a new app: flags equal, screenshot metadata (incl. annotations) equal, pristine pixels equal; reopening and closing again leaves the files byte-identical |
| `flags_are_kept_per_video_in_a_shared_folder` | A's flags do not appear in B and vice versa; two files in `videos/` |
| `corrupt_or_foreign_json_is_ignored_not_fatal` | garbage flag file and junk shot JSON do not break opening; next save repairs |

All pass (50 unit, M1 9+3+1, M2 6, M3 6, M4 6).

## Real GUI (Xvfb + wine)
`scripts/gui/m4_flags.txt`: press `F`, type "breach", Enter, Shift+Right x2 (20 frames), `F`, type "tail slap", Enter, open the
Flags tab, Home, `.` (next flag -> frame 60), `.`, `,`, right-click a marker -> context menu; `m4_reopen.txt` starts the
app again and the flags are back. Screenshots `m4_linux_*.png`, `m4_wine_*.png`. A UX bug found here: a new flag's default label
stayed in the field so typed text was appended ("Flag 1breach"); the label is now fully selected when the editor opens.

## Rough / missing
* Flags cannot be dragged to a new frame (delete + re-add, or add at another frame); no flag colours per hotkey.
* A flag stores its frame number, so replacing the video file with a re-encode shifts flags (only the frame-count warning).
* Wine only, not real Windows.
