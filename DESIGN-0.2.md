# FrameStep v0.2.0 Design Note

Branch: `v0.2-projects` (branched from `main` `32f429a`, v0.1.4).

## 1. Per-video project folders
Opening a video that is not already inside a FrameStep project creates a project folder `<video stem>/` beside the video and moves the video into it using a same-filesystem rename (`std::fs::rename`; video bytes are never rewritten).

### On-disk layout
```text
<video stem>/
    <video file>                  # moved via rename (or verified copy on fallback)
    framestep.json                # project marker + flags + video-frame annotations
    Screenshots/
        annotations.json          # metadata + vector annotations for all screenshots
        <stem>_<time>_frame<k>.png
        <stem>_<time>_frame<k> with notes 1.png
        <stem>_<time>_frame<k> with notes 1 (clean).png
```

All paths stored inside `framestep.json` and `Screenshots/annotations.json` are relative (filenames only), so moving or copying the whole `<video stem>/` folder to a USB drive or another PC preserves everything.

### Project detection & non-nesting
- Opening a video checks whether its parent folder contains `framestep.json` whose `video` field matches the video filename. If so, reuse that project without nesting or moving.
- Opening a folder checks whether it contains `framestep.json` whose `video` file exists inside it. If so, open that video's project directly.
- If `<video stem>/` already exists next to a loose video and is not this video's project, pick the first unused name: `<video stem> (2)/`, `<video stem> (3)/`, etc.

### Confirmation & failure fallback
- First time a loose video is opened, show a confirmation dialog explaining that FrameStep will create `<stem>/` and move the video into it (same-filesystem rename, no bytes rewritten), with a **"Don't ask again"** checkbox (`Settings::confirm_project_move`, default `true`).
- If `std::fs::rename` fails (cross-device, read-only, permissions, file in use on Windows):
  - Never delete or modify the original file.
  - Show an error dialog explaining the exact OS reason and offering **"Copy into project folder (SHA-256 verified)"**, leaving the original untouched. (If the parent directory itself is not writable, also offer choosing another folder for the project.)
  - Copy streams bytes to the destination, computes SHA-256 of source and destination, and only creates `framestep.json` if the digests match; on mismatch or I/O error, remove the partial copy and report the failure.

### Browser behaviour & legacy migration
- Browsing a folder never bulk-moves videos. A project is created only when a video is opened.
- In the left browser, any subdirectory containing a valid `framestep.json` whose video exists is shown in the video list as that video (with a subtle project indicator) rather than as a plain subfolder. Clicking it opens the existing project directly.
- When creating a new project for `<dir>/<video>`, if `<dir>/.framestep/` exists:
  - Migrate flags from `<dir>/.framestep/videos/<sanitized>.json` into `framestep.json`.
  - Migrate matching screenshots (`shot.video == video`) from `<dir>/.framestep/shots/`: copy each pristine PNG into `Screenshots/` with a freshly embedded `FrameStep-Shot-ID` PNG `tEXt` chunk (pixel data untouched) and add its upgraded v2+ annotations into `Screenshots/annotations.json`.
  - Leave `<dir>/.framestep/` completely untouched (never deleted).

## 2. Open individual video files
- Add `File > Open Video…` (`Ctrl+O`), keeping `File > Open Folder…` (`Ctrl+Shift+O`).
- Support drag-and-drop onto the window (`dropped_files`): dropping a video opens it (via the project flow); dropping a project folder opens its video; dropping a normal folder navigates the browser to it.
- Support all common video extensions (`mp4, mov, mkv, avi, webm, m4v, mts, m2ts, ts, wmv, flv, mpg, mpeg, 3gp, ogv`).

## 3. Screenshots folder, PNG metadata IDs & rescanning
- On capture, immediately save the untouched native-resolution virgin PNG into `<project>/Screenshots/<base>.png` (unique suffix `_2`, `_3` if needed) with PNG `tEXt` chunks:
  - `FrameStep-Shot-ID`: unique 128-bit UUID string
  - `FrameStep-Role`: `virgin`
- Screenshots start blank: video-frame annotations are NOT copied over; only the default editable stamp is added.
- `Screenshots/annotations.json` holds all screenshot records keyed by `uuid`, plus `pixel_hash` (SHA-256 of raw RGBA pixels) and `last_filename`.
- Rescanning `Screenshots/` (on open, on reload, and periodically):
  1. Skip PNGs whose `FrameStep-Role` is `export` or `export-clean`.
  2. Match by `FrameStep-Shot-ID` `tEXt`/`iTXt` chunk first (survives Explorer renames).
  3. Fall back to `pixel_hash` if another program stripped PNG metadata.
  4. Treat remaining unknown PNGs as externally added screenshots (full-image crop, no fake stamp).
  5. Hide entries whose PNG was deleted from `Screenshots/` without crashing (keep orphaned metadata in `annotations.json` unless deleted in-app).

## 4. Export beside virgin
- Default export destination for a project is `<project>/Screenshots/` (beside the virgin).
- Annotated export name: `<virgin stem> with notes N.png` (or `.jpg`), where `N = 1, 2, 3, …` is the smallest integer with no existing annotated or clean file (no overwrite). Uses the virgin's current filename stem so it sorts adjacent even after Explorer renames.
- If the screenshot is cropped (`crop != full frame`) and/or scaled (`plan.mode != Native` or output dimensions differ from crop dimensions), also write a matching un-annotated clean file with the exact same crop, dimensions, border, and nearest-neighbour replication:
  - `<virgin stem> with notes N (clean).png`
  - Sorts directly beside `<virgin stem> with notes N.png` and the virgin `<virgin stem>.png`.
- Original full-frame/native virgin PNG is never modified.
- PNG exports carry `FrameStep-Role: export` (or `export-clean`) and `FrameStep-Source-Shot-ID: <uuid>` so rescanning ignores them.

## 5. Video-frame annotations & auto-flag lifecycle
- Paused video frames support the exact same annotation tools, selection, handles, undo/redo, and vector overlay rendering (`render_overlay`) as screenshots, keyed by exact `frame: usize` in `framestep.json`.
- Annotations render only on their exact frame. A badge on the video/readout indicates when the current frame has annotations.
- When the first annotation is added to frame `f`:
  - Allocate `N = next_annotation_flag`, increment `next_annotation_flag` (persisted in `framestep.json`, never reused).
  - Create a flag at frame `f` titled `"Annotation N"` with `auto_annotation: true, auto_renamed: false`.
- Renaming the flag sets `auto_renamed: true`.
- If all annotations on frame `f` are removed (Delete or Undo) and the auto-flag on frame `f` has `auto_annotation && !auto_renamed`, remove that auto-flag automatically.
- Video pixels are never modified.

## 6. Inline text editing
- Double-clicking any text annotation (including the stamp) on a screenshot or paused video frame, or selecting it and pressing `Enter`, opens an in-place `TextEdit` directly on the canvas at the annotation's position with a live caret and font size `size * short * scale`.
- Placing a new text annotation enters inline edit immediately (starting empty; committing empty discards it and its undo step).
- `Esc`, `Ctrl+Enter`, or clicking outside commits. Undo/redo reverts the edit cleanly.
- While editing inline, the rasterised overlay skips that annotation to avoid double-drawing, and global single-key hotkeys are suppressed.
- Sidebar text editing stays in sync with the same `Annotation` state.

## 7. Default text size 3 & resolution independence
- `DEFAULT_TEXT_SIZE = 3.0` (unitless 1–20 scale = 3% of shorter side; was 6.0).
- `AUTO_STAMP_FRAC = 0.03` (3% of shorter side, shrunk to fit 92% width; was 0.055).
- Existing saved annotations store fractions and keep their saved sizes.
- Audit of relative sizing: strokes, arrowheads, text, text background padding (`TEXT_PAD`), and stamp font/margin already scale with `short_side(w, h)` in `annotations.rs`, `render.rs`, `export.rs`, and `state_shots.rs`. In v0.2.0 we extend the exact same `short_side(frame_w, frame_h)` scaling to video-frame annotations and inline text editor font sizing, and add automated tests across 480p, 1080p, and 4K frames plus small and large crops (on-screen overlay and exports).

