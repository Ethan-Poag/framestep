# FrameStep v0.2.0 — Test Guide for Ethan

Branch: `v0.2-projects` (branched from `main` v0.1.4; not merged or released).
Artifacts: `FrameStep-Setup-v0.2.0.exe`, `FrameStep-Windows-v0.2.0.zip`, and `framestep-linux-0.2.0`.

> **Tip:** Test on **copies** of your videos first, since opening a loose video moves it into its own `<video stem>/` folder.

## What to try

### 1. Open individual videos & per-video project folders
1. Open a loose video via **File > Open Video…** (`Ctrl+O`), by **dragging and dropping** a video onto the window, or by clicking a video in the left Folder panel.
2. Confirm the one-time move prompt (try checking/unchecking **"Don't ask again"**).
3. Verify in Explorer that `<video stem>/` was created next to the video, the video was moved inside (same-filesystem rename, instant), and `framestep.json` was created.
4. Close and reopen either the video file or the project folder (via **Open Folder…** `Ctrl+Shift+O`, drag-and-drop, or the left panel where project folders appear as their video with a `[project]` badge). Verify it reuses the project with **no nesting**.
5. Move the whole `<video stem>/` folder to another path or USB drive and reopen it — flags, video-frame annotations, and screenshots should all still load.
6. **Fallback check (optional):** Mark a test copy's parent folder read-only or hold the file open in another app on Windows, then try opening it in FrameStep. Verify it never deletes anything, explains the error, and lets you **Copy into project folder (SHA-256 verified)** leaving the original untouched.
7. **Legacy migration (optional):** Copy a folder with an old `.framestep/` directory and open one of its videos. Verify its flags and screenshots migrate into the new project while `.framestep/` is left untouched.

### 2. Video-frame annotations & auto-flags
1. Pause on any frame and draw an arrow, rectangle, or text directly on the video pane.
2. Check that **"Annotation 1"** is automatically added to the timeline and Flags panel, and the `Annotated (N)` badge appears on that frame.
3. Step one frame forward/back — the annotations should disappear on neighbouring frames and reappear on the exact annotated frame.
4. Delete all annotations on that frame (or press `Ctrl+Z` to undo them) — **"Annotation 1"** should auto-remove.
5. Add another annotation — the new auto-flag should be **"Annotation 2"** (numbers are never reused).
6. Rename **"Annotation 2"** in the Flags panel, then delete all annotations on that frame — the renamed flag should **stay**.

### 3. Inline text editing & default size 3
1. Pick the **Text** tool and click anywhere on a paused video frame or a screenshot — you should immediately get a live caret in place on the canvas (default size **3.0**).
2. Type text and press `Esc` (or click outside) to commit. Press `Ctrl+Z` to verify Undo works.
3. Double-click any existing text annotation **or the stamp** (or select it and press `Enter`) to edit it directly on the canvas. Confirm the right sidebar stays in sync.

### 4. Resolution-independent sizing
1. Open a low-res clip (e.g. 480p) and a high-res clip (1080p or 4K), and take both a small crop and a large crop.
2. Verify that new text (size 3), strokes, arrowheads, and the default stamp look the **same relative size** on screen and in exports regardless of video resolution or crop size.

### 5. Screenshots folder, Explorer renames & exports
1. Press `S` and drag a crop over an annotated video frame. Verify:
   - Your layout does **not** change (stays on current view by default).
   - The new screenshot starts **blank** (video-frame annotations are NOT carried over; only the default editable size-3 stamp is present).
   - The native-resolution un-annotated virgin PNG is immediately saved in `<project>/Screenshots/`, alongside a single `annotations.json`.
2. In Explorer, **rename** the virgin PNG (e.g. to `breach_fluke.png`). Within ~2 seconds (or on Reload), verify FrameStep still matches its annotations via its embedded PNG `FrameStep-Shot-ID` metadata.
3. Open the screenshot, add annotations, and click **Export PNG**. Verify in `<project>/Screenshots/`:
   - `<virgin stem> with notes 1.png` is written right beside the virgin.
   - If the screenshot was cropped and/or scaled by export settings, `<virgin stem> with notes 1 (clean).png` is also written with the exact same crop, dimensions, and nearest-neighbour scaling so you can flip between clean and annotated in Windows Photos with zero jump.
   - Exporting again writes `with notes 2` (never overwrites).
   - Exported files are tagged in PNG metadata and do **not** appear as duplicate tiles in FrameStep.

