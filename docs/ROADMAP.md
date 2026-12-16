# FrameStep roadmap

Status legend: **done** / next / planned.

## M1 - App shell, browser, playback, exact stepping (done)

Acceptance criteria
* Dock layout: folder browser left, focus window centre (4 modes), tools right, timeline bottom;
  panels can be dragged/resized; "Reset panel layout" works.
* Folder browser: path entry, Open-folder dialog, click-through navigation (sub-folders, up);
  lists mp4/mkv/mov/avi/webm/m4v/mpg/wmv/mts/... with thumbnails generated off the UI thread;
  click opens the video.
* Playback with play/pause (button + Space), speed 0.1x-4x, audio on/off button (audio in sync at 1x).
* **Exact** single-frame step forward and backward (buttons + arrow keys), including across GOP
  boundaries, with B-frames, 29.97 fps and VFR. Verified programmatically against ffmpeg
  ground truth (docs/M1_VERIFICATION.md).
* Scrubbing by dragging the playhead; frame / time / frame-within-second readout.
* Builds: Linux `cargo build --release`; Windows via `framestep-win-build` + `framestep-win-bundle`.

## M2 - Region screenshots + stamp (done)

* Screenshot hotkey pauses; user drags a rectangle over the frame.
* Crop comes from the decoded frame at native resolution (verified: output pixel size == selected
  region in video pixels, pixels equal to the decoded frame).
* Stamp `<filename>  5m32s  frame25` burned in and used in the file name; frame is the index within
  the second (0..fps-1), same function as the readout.
* After capture the screenshot is shown for 20 s, then the focus window returns to the tile
  grid unless the user clicked/edited it.
* Focus modes 2-4 show real content (last screenshot, single screenshot, tile grid).

## M3 - Annotations (done)

* Tools: rectangle, ellipse, arrow, line, freehand, text; select/move/resize/delete; colour & width.
* Saved as editable vectors (stamp is an editable text object).
* Export flattens to PNG/JPG at native resolution, single or batch (all screenshots of a video/folder).
* Undo/redo.

## M4 - Flags + project persistence (done)

* Labeled flags on the timeline (add at current frame, rename, recolour, delete, jump to).
* `.framestep/` hidden folder in each video folder holds flags, screenshots and annotations
  (format in ARCHITECTURE.md); reopening a folder restores everything. Atomic writes; tolerant of
  moved/renamed folders (relative paths).

## M5 - Settings + polish (done)

* Settings dialog; all hotkeys rebindable (with conflict detection); audio default; cache size;
  screenshot format; theme/UI scale; panel layout persisted.
* Intuitiveness pass: tooltips, empty states, first-run hints, error messages, keyboard focus handling.
* Performance pass for 4K / long files (async indexing with progress, hardware decode optional,
  rotation metadata, pixel aspect ratio).
* Windows installer/zip packaging.

See docs/M1..M5_VERIFICATION.md for how each milestone's criteria were verified and docs/FINAL_SUMMARY.md for the overall status and known gaps.
