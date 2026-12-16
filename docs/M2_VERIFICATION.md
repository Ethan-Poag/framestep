# Milestone 2 verification - region screenshots + stamp

## What was built
* `S` (or the **Capture** button) pauses playback and arms capture; the cursor becomes a crosshair,
  the user drags a rectangle over the video (live size readout in native pixels, area outside dimmed).
  `Esc` cancels. Too-small selections are rejected with a message.
* The crop is taken from the **decoded native frame that is on screen** (`Player::shown`), not from the
  screen: `shots::crop_from_screen_rect` maps the dragged rectangle through the video's on-screen
  rectangle (letterboxing / scaling / panel size are irrelevant), clamps to the frame and rounds outward
  to whole pixels; `shots::crop_frame` copies the pixels.
* Stamp `"<file stem>  5m32s  frame25"` (frame = index within that second, same function as the
  readout) is created as a **text annotation object with `role: "stamp"`** (editable in M3), and the
  file name is `<stem>_5m32s_frame25` (`_2`, `_3` ... if the same frame is captured again).
* Persistence in `<video folder>/.framestep/shots/<id>.png` (pristine crop, never modified) and
  `<id>.json` (metadata + annotation vectors incl. stamp). Shots of the open video reload when it is opened again.
* After a capture the focus window shows the screenshot; after 20 s it returns to the tile grid unless the
  user clicked the image / selected something / changed mode (timer is a pure `AutoReturn` struct).
* Focus modes all work now: video only; video + last screenshot (click the screenshot to open it);
  screenshot only (prev/next, export, delete); tile grid (click a tile to open).
* Export (single): "Export PNG" / "Export JPG" flatten the annotations + stamp onto the native-resolution
  crop and write `.framestep/exports/<id>.png|jpg`. (Batch export arrives with M3.)
* Also fixed from M1 rough edges: index-scan progress percentage while a file is being opened.

## Automated tests (`cargo test --release`)
| test | what it checks |
|---|---|
| `shots::tests::crop_*`, `fit_rect_letterboxes` (unit) | screen rect -> native crop through scaling and offsets, up-scaled display, outward rounding, edge-exact selections, clamping into letterbox bars, degenerate/outside selections, reversed drag |
| `screen_rect_to_native_crop_for_several_window_sizes` | the same relative selection gives the same native crop for three very different video-area sizes/aspect ratios |
| `crop_pixels_equal_region_of_decoded_native_frame` | crops of frames 5, 47, 100 equal the same region of the ffmpeg CLI ground-truth decode (<= 1 LSB) |
| `stamp_and_filename_30fps`, `stamp_and_filename_2997` (unit) | text and file name for known frames; 29.97 fps second boundaries recomputed independently |
| `capture_saves_stamped_native_crop_and_reloads` | full pipeline through `AppState::capture_crop`: id `..._3s_frame10`, stamp annotation text, pristine PNG == decoded region at native size, duplicate id suffix, flattened export differs from pristine only where the stamp is, export PNG round-trips, JPG written, **reopen in a fresh app restores identical metadata** |
| `capture_stamp_for_2997_fps` | frame 100 -> `3s_frame10`, frame 30 -> `1s_frame0`, frame 29 -> `0s_frame29` on the real 29.97 fps file |
| `auto_return_to_tiles_after_20s_unless_interacted` | stays on the shot before 20 s, returns to tiles after 20 s; with interaction (cancel) it stays; `AutoReturn` unit test covers restart |
| `delete_removes_files` | deleting removes png + json and updates state |

Result: all pass (27 unit, 6 M2 tests, plus all M1 suites unchanged).

## Real GUI under Xvfb and wine (input injection)
`scripts/xinject.py` injects real X11 input with XTest through ctypes (no extra packages), `scripts/gui_run.sh`
runs the Linux binary or the Windows exe under wine, and `scripts/gui/m2_*.txt` are the scenarios:
press `S`, drag a rectangle with the mouse, screenshot, wait 22 s, click the tile, switch modes, restart.
* Linux: capture -> screenshot view with countdown (`m2_linux_capture.png`); after 22 s the tile grid
  (`m2_linux_autoreturn.png`); click on the tile opens it with no countdown (`m2_linux_opened_tile.png`);
  video + last screenshot (`m2_linux_video_and_last.png`); second app start restores the tile
  (`m2_linux_reopened_tiles.png`). The drag (500,200)-(900,450) on a 836x470 px video of a 480x270 frame produced
  crop x=111 y=43 w=231 h=145, matching the hand computation.
* Windows exe under wine: same flow, `m2_wine_*.png`; files appear in the `.framestep` folder.
* Bug found by the GUI run: on the release frame egui has already forgotten the press origin, so the first
  implementation never completed a drag; the drag rectangle is now remembered while dragging.

## Rough / not verified
* Only wine, not real Windows. Mouse feel (drag smoothness, cursor) not judged on real hardware.
* The stamp's size is automatic (scaled to the crop); position/format/colour settings arrive in M5.
* Capture needs a decoded frame on screen; while a frame is still decoding after a very fast seek the capture is refused with a message.
* The Windows-side `m2_screenshots` test binary is not run under wine (it shells out to `ffmpeg`).
