# FrameStep - final summary (milestones 1-5)

Deliverables: Linux binary `target/release/framestep`; Windows `target/x86_64-pc-windows-gnu/release/` = `framestep.exe` + 7 FFmpeg 9.1 DLLs
(copy the whole folder). User guide: `README.md`. Per-milestone verification: `docs/M1..M5_VERIFICATION.md`. Design: `docs/ARCHITECTURE.md`.

## Per milestone

### M1 - shell, browser, playback, exact stepping (`16f1b2d`, `7f120a8`, summary `1e383ec`)
* **Works**: dock layout, folder browser with background thumbnails, play/pause/speed 0.1-4x, audio toggle (cpal, audio-master clock at 1x), exact frame stepping forward/back across GOPs (packet index + keyframe decode + windowed cache),
  scrubbing, frame / time / frame-within-second readout.
* **Verified**: pixel comparison against ffmpeg CLI ground truth on 7 generated videos (B-frames, open GOP, 29.97 fps, VFR, HEVC/VP9/MPEG-4, mkv/webm/avi): all pass on Linux (FFmpeg 7.1) and the Windows build under wine (FFmpeg 9.1).
* **Rough**: audio only at 1x and tested only against a null sink; whole-file packet scan on open (now with a progress bar); long-GOP scrubbing is slow; no display rotation / pixel aspect handling.

### M2 - region screenshots + stamp (`7793eb2`, test fix `a442a42`)
* **Works**: `S`/Capture pauses, drag a rectangle, crop from the decoded native frame (clamped, letterbox-independent), stamp `<file>  5m32s  frame25` as an editable annotation object and in the file name, persisted in `.framestep/shots` (pristine PNG + JSON), 20 s auto-return to tiles unless clicked/edited, all four focus modes working (tile click opens), single export PNG/JPG, delete.
* **Verified**: crop mapping tests (several window sizes, letterboxing, clamping), crop pixels == region of ffmpeg-decoded frame, stamp/file names at 30 and 29.97 fps, save/reload, timer with/without interaction; real mouse/keyboard GUI runs (XTest) on Linux and wine.
* **Rough**: auto stamp sizing is heuristic (configurable in M5).

### M3 - annotations (`40e775f`)
* **Works**: rectangle, ellipse, arrow, line, freehand, text; colour, stroke width; select/move/resize handles; delete; undo/redo; stamp is an editable/hideable object; vectors saved and re-editable; export flattens (single, all of this video, whole folder) with the same rasteriser as the editor.
* **Verified**: serialization round trip, hit-testing, handles, history coalescing, rendering at expected pixels (shapes, text, stamp, z-order, alpha), persistence after reopen, batch export file sets; real GUI drawing/typing/moving/undo/export.
* **Rough**: text is typed in the side panel (not in place); no rotation, fill, multi-select or snapping; freehand is an unsmoothed polyline.

### M4 - flags + persistence (`3708525`)
* **Works**: labelled coloured flags (add with `F`/button/right-click, edit label & colour, delete, jump, next/previous), markers on the timeline, Flags panel, per-video JSON in `.framestep/videos`; flags, screenshots and annotations all come back on reopen.
* **Verified**: add/rename/delete/jump/next/prev tests incl. exact landing frames, persistence round trip of the whole project (byte-identical on re-save), per-video isolation, corrupt-file tolerance; GUI runs.
* **Rough**: flags cannot be dragged; they are tied to frame numbers (only a frame-count warning protects against a replaced video).

### M5 - settings + polish (`46cc412`)
* **Works**: settings window (general, hotkeys, stamp with live preview, export, annotation defaults), 24 rebindable actions with conflict handling, tooltips showing current bindings, persistent settings/layout/last folder in the per-user config dir, theme + UI scale, audio default, auto-return time, index progress bar, README.
* **Verified**: hotkey logic (every key x modifier round trip, conflicts, serde tolerance), settings persistence/corruption/clamping, stamp/export/timer/audio settings effects, layout persistence incl. bad layouts, dispatch of rebound keys; GUI rebinding + restart on Linux and wine.
* **Rough**: stamp settings affect new screenshots only; hotkeys are layout-dependent (logical keys).

## Verification overview
* `cargo test --release`: **103 tests** pass on Linux (63 unit, 9 frame accuracy, 3 player, 1 audio, 6 M2, 6 M3, 6 M4, 9 M5).
* The cross-compiled (FFmpeg 9.1) Windows test executables pass under wine: unit (63), frame_accuracy (9), M2-M5 suites (6/6/6/9).
* GUI: scripted real-input scenarios (`scripts/xinject.py`, XTest) drive the Linux binary and `framestep.exe` under wine; screenshots in `artifacts/screenshots/m1..m5_*.png` (git-ignored; regenerate with `scripts/gui_run.sh`).
* Both release builds succeed (`cargo build --release`; `framestep-win-build build --release` + `framestep-win-bundle`).

## Not verified / known gaps (please read)
* **No real Windows machine, sound card, or GPU was available**: the Windows build was exercised only under wine (it starts, renders, passes the test suites, and was driven with real input events), audio only against an ALSA null sink (decode/seek/clock logic, not audible output or lip-sync drift).
  First thing to check on the real PC: audio playback and sync, and mouse feel of the capture drag.
* Display rotation metadata (phone footage) and non-square pixel aspect are not applied; very long/4K files will take a while to index and scrub slowly in long-GOP footage (no proxies, no hardware decode).
* Hotkeys use egui's logical keys; non-US layouts may need rebinding (`[`, `]`, `,`, `.`).
* Text annotations are edited in the side panel; no rotation/fill/multi-select; flags cannot be dragged.
* A decode warning `mmco: unref short failure` from FFmpeg may appear on stderr when seeking in some H.264 streams (output verified frame-accurate by the tests).
