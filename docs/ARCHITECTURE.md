# FrameStep architecture

FrameStep is a free, open-source, cross-platform desktop video player for research and analysis
(wildlife and animal behavior, sports and motion study, lab experiments, video QA and review). The hard requirements that
shape the design:

* **Frame accuracy.** Stepping one frame forward *or backward* must show exactly the adjacent
  frame, also across GOP boundaries, with B-frames, with 29.97 fps material and with VFR.
* **Native-resolution screenshots** cropped from the *decoded* frame (not from the screen).
* **Stamp** `<filename>  5m32s  frame25`: where `frame25` is the frame index *within* that second.
* **Dockable (Adobe-style) layout** and rebindable hotkeys; project data stored next to the videos.
* Builds natively on Linux (FFmpeg 7.1) and cross-compiles to Windows (FFmpeg 9.1) from the same
  sources. Only the safe `ffmpeg-next` API plus a handful of `ffi` calls that are stable
  across 7.x-9.x are used (`av_seek_frame`, `sws_setColorspaceDetails`, `sws_getCoefficients`).

Stack: Rust, `eframe`/`egui` 0.38 (glow/OpenGL backend - works in wine/VMs, no Vulkan needed),
`egui_dock` 0.23, `ffmpeg-next` 9.1, `cpal` 0.18 (audio out), `rfd` (native folder dialog).

## Crate layout

One crate, library + thin binary (`src/main.rs`), so the headless tests in `tests/` drive the very
same code as the GUI.

```
src/
  main.rs            CLI (framestep [--frame N] [video|folder]), eframe bootstrap
  lib.rs             module tree, supported video extensions
  media/             -- everything that touches FFmpeg; no egui types in here --
    timebase.rs        pure time/frame-index math (FrameTable, frame-within-second)  [M1]
    index.rs           packet scan -> VideoIndex (frame count, keyframes)            [M1]
    decoder.rs         FrameDecoder: exact frame(n), seek, GOP decode, LRU cache      [M1]
    worker.rs          decode thread + coalescing request channel                    [M1]
    audio.rs           audio decode thread + cpal output + audio clock               [M1]
    thumbnail.rs       one-shot thumbnail/probe for the browser                      [M1]
  playback.rs        PlaybackClock (wall clock x speed, slaves to audio)             [M1]
  player.rs          Player: the open video (worker, clock, texture, transport)      [M1]
  browser.rs         folder listing + background thumbnail pool                      [M1]
  app.rs             eframe App, AppState, menu, hotkeys                              [M1]
  ui/                dock tabs: browser_panel, focus, tools, timeline               [M1]
  -- planned --
  screenshot/        region capture from a decoded Frame, stamp text, file naming   [M2]
  annotations/       vector model (Rect, Ellipse, Arrow, Line, Freehand, Text),
                     editing tools, rasteriser for export (PNG/JPG, batch)           [M3]
  flags.rs           timeline flags (label, frame, colour)                           [M4]
  project/           .framestep/ folder read/write, atomic save, schema versions     [M4]
  settings/          Settings struct, hotkey map (Action -> KeyCombo), settings UI    [M5]
tests/               frame_accuracy.rs, player_logic.rs, audio_path.rs
scripts/             make_testdata.sh, screenshot_linux.sh
```

`Action` (planned in M5, `settings/`) is the single enum all hotkeys dispatch through. In M1 the
hotkeys are hard-coded in `app.rs::hotkeys`; M5 replaces that function body with a lookup in the
user's key map, so no other code changes.

## Threading model

| thread | owns | talks to |
|---|---|---|
| UI (egui) | `AppState`, `Player`, textures, the cpal `Stream` (it is `!Send`) | everything below via channels / atomics |
| `framestep-decode` (1 per open video) | `FrameDecoder` (Input, decoder, scaler, cache) | UI: `Event::{Opened,Frame,Error}` over mpsc; wakes UI with `ctx.request_repaint()` |
| `framestep-audio` (1 per open video) | audio `Input`, decoder, resampler | shared ring buffer (`Mutex<State>`) drained by the cpal callback |
| cpal callback (OS audio thread) | nothing | pops samples, counts `played_frames` (audio clock) |
| `framestep-thumb-*` (1-3) | their own FFmpeg contexts | UI: `ThumbResult` over mpsc; stale results dropped via a generation counter |
| folder dialog (short-lived) | `rfd` dialog | UI via mpsc |

Rules: FFmpeg contexts are never shared between threads. The UI never blocks on decoding: it
sends "I want frame n" and keeps showing the last frame it has. The decode thread **coalesces**
requests (it always jumps to the newest), which is what makes scrubbing and 4x playback
degrade gracefully (dropped frames) instead of lagging. Dropping a `Player` signals its worker
to exit.

## Decoder design (exact frame seeking)

### Frame numbers

A *frame number* `n` is the rank of a frame in **presentation (PTS) order**, starting at 0. Frame 0
defines time 0. This is a property of the file, not of an fps estimate, so it is right for
B-frames, 29.97 fps and VFR alike.

### 1. Index scan (open time)

`scan_packets` demuxes the whole video stream **without decoding**, recording for every packet
`pts` (falling back to `dts`), `dts`, and the keyframe flag. From this `VideoIndex::build` produces:

* `table.pts`: all PTS sorted ascending (de-duplicated). `len()` = exact frame count, `pts[n]` =
  timestamp of frame `n`. Any time <-> frame conversion is a binary search in this table.
* `keys`: keyframes sorted by PTS, each with the frame number it displays and a `seek_ts`
  (its DTS, the value to hand the demuxer).
* `pts_reliable`: false if some packets had no PTS (happens in some AVI files). See below.

Cost: reads the file once (no decode); a few hundred ms for typical clips, seconds for hour-long
4K files. It runs on the decode thread; the UI shows "Opening and indexing...".

### 2. Producing frame `n`

```
frame(n):
  if n in cache -> return                                   # stepping back inside a window, replays
  keep = 32 if this is a miss right below the previous request else 1   # "stepping backwards"
  keep_from = n - keep + 1
  K = last keyframe with pts <= pts[keep_from]              # open-GOP leading B-frames resolve to the
                                                            # *previous* keyframe, which is correct
  if decoder cursor c is in the same GOP and c <= keep_from -> just keep decoding forward
  else  av_seek_frame(stream, K.dts, BACKWARD); decoder.flush()
  loop: feed packets, drain frames
        m = index_of_pts(frame.pts)                         # exact integer match against table.pts
        cursor = m + 1
        if keep_from <= m <= n: convert to RGBA, put in cache
        if m == n: done
        if m > n:  # demuxer landed *after* K -> retry from the previous keyframe
```

Properties:

* **Forward step / playback**: the cursor is `n`, the next frame is simply the next decoder output
  (no seek, one decode per frame).
* **Backward step**: frame `n-1` is not decodable "backwards". On the first miss we seek to the
  keyframe before it and decode forward, but *convert and cache the last 32 frames* before the
  target (bounded by a 384 MB cache budget at the stream's resolution). The next 31 backward steps
  are cache hits. Cost is one GOP decode per 32 steps, with no keyframe-snapping.
* **Across GOP boundaries**: `n-1` lies in the previous GOP; `key_index_for(n-1)` selects that GOP's
  keyframe, so the decode is simply started earlier.
* **B-frames / reordering**: decoder output is in presentation order; we identify frames by PTS
  equality, not by counting packets. Frame threading is on (output delay only affects latency).
* **Open GOP**: leading B-frames (PTS < keyframe PTS, decoded after it) are never mistaken for
  members of the new GOP; they map to the previous keyframe (see above). Verified with x264
  `open-gop=1`.
* **Seek landing early**: demuxers may land on an earlier keyframe than asked. That is harmless:
  frames before `keep_from` are decoded and dropped. Landing *late* is detected (`m > n`
  without seeing `n`) and retried from the previous keyframe.
* **VFR**: nothing assumes a frame rate; `table.pts` is the truth. Frame `n` stays "the n-th frame
  shown". (Gaps in time are visible on the timeline because it is time-based.)
* **No PTS (`pts_reliable == false`)**: the decoder's output order is still presentation order, so
  it counts outputs starting from the keyframe it actually landed on (found by matching the first
  packet's DTS to the keyframe table). Verified with an MPEG-4 AVI whose packets have no PTS.
* **Colour**: swscale YUV->RGBA, BT.709 coefficients for HD or 709-tagged content, BT.601
  otherwise. Output is the *native* resolution; scaling to the window happens on the GPU.

Known limits (documented, not hidden): streams with broken/absent timestamps in *all* packets and
exotic reordering (e.g. some raw `.h264` / `.mpg` PS with discontinuities) may mis-number frames;
display rotation metadata (phone footage) and non-square pixel aspect are not applied yet;
a file being written while open is not supported (index is built once).

### 3. Frame-within-second (the screenshot stamp)

For frame `n`: `sec = floor((pts[n] - pts[0]) * tb)` computed with **exact integer arithmetic**
(`i128`, no float rounding at second boundaries), then

```
frame_in_second(n) = n - first_frame_with_second(sec)      # a rank, found by binary search
```

i.e. "how many frames were shown earlier in this same whole second". For 30 fps this is `n % 30`;
for 30000/1001 fps it restarts at 0 on the first frame whose presentation time reaches the next
whole second (so values are 0..29, never an invalid 30), and for VFR it is simply the rank.
Stamp text = `"<file stem>  " + format_stamp_time(sec) + "  frame" + frame_in_second`.
`timebase.rs` has unit tests for 30, 29.97, 25 (exact boundaries), VFR, non-zero origin,
negative start; `tests/frame_accuracy.rs` cross-checks the 29.97 file against `ffprobe` times.

## Playback and sync

`PlaybackClock` maps wall time x speed to media time. Each UI frame: `t = clock.now()`,
`target = table.frame_at_time(t)`, request it from the decoder. If audio is playing (1x speed only), the
clock is *slaved* to the audio device clock (`base + frames consumed / rate`), re-based only when
the drift exceeds 60 ms so small jitter never stutters the picture. Pause snaps the clock to the
exact frame on screen so subsequent steps are relative to it. At other speeds, audio is muted
(no time-stretching in M1).

## UI structure

`egui_dock::DockState<Tab>` with `Tab = Browser | Focus | Tools | Timeline`; default layout built
by `default_layout()`, user can drag/re-dock/resize panels, "View > Reset panel layout" restores
it. M5 will persist the dock state in the user settings file (egui_dock supports serde).
The focus window has four modes (`FocusMode`): video only, video + last screenshot, screenshot
only, tile grid; the three screenshot modes show a "No screenshots yet" empty state until M2.

## Planned modules (M2-M5)

* **Screenshot (M2).** Hotkey pauses; the focus window overlays a drag-rectangle in *video
  pixel* coordinates (inverse of the fit transform). The crop is taken from the cached
  `Frame.rgba` for the exact displayed frame (native resolution; never from the screen).
  Frame identity = `(video path, frame number n)`, stamp from section 3. Files:
  `<stem>_<5m32s>_f25.png` plus a screenshot record in the project. After capture the focus window
  shows it for 20 s, then falls back to the tile grid unless the user clicked/edited it (a timer in
  `AppState`, cancelled by any interaction).
* **Annotations (M3).** Vector model per screenshot, in image pixel coordinates:
  `Shape { id, kind, stroke, fill, ... }` with `kind` in `Rect | Ellipse | Arrow | Line | Freehand(points) |
  Text{ string, font_size }`. The stamp is just a `Text` object flagged `role: "stamp"`, so it is
  editable/movable. Export flattens by software rasterisation of the model onto the native-resolution
  crop (no screen capture involved), PNG/JPG, single or batch.
* **Flags (M4).** `{ id, frame, time_secs, label, color }` stored per video, drawn on the scrubber.
* **Project persistence (M4).** See below. Writes are atomic (temp file + rename).
* **Settings (M5).** `Settings` struct (serde), `Action -> KeyCombo` map with a rebind UI
  (capture next key press), audio default, thumbnail size, cache budget, screenshot format/quality.

## Project file format (`.framestep/`)

Hidden folder inside each video folder (the browser already hides dot-folders). All JSON, UTF-8,
every file has `"version": 1` for migrations. Paths are relative to the video folder so folders can be moved.

```
<video folder>/
  clip1.mp4
  .framestep/
    project.json                 # folder-level index + settings overrides
    videos/<video-id>.json       # flags + screenshot list for one video
    shots/<shot-id>.png          # native-resolution crop, WITHOUT annotations (source of truth)
    shots/<shot-id>.json         # annotation vectors for that screenshot
    exports/                     # flattened PNG/JPG output (user can also choose elsewhere)
    thumbs/                      # optional thumbnail cache (M5)
```

`video-id` = file name + size + mtime hash, so a renamed copy is detected as the same video when possible
(fallback: file name).

```jsonc
// project.json
{ "version": 1,
  "videos": [ { "id": "a1b2c3", "file": "clip1.mp4", "size": 123456789, "mtime": 1734300000 } ],
  "settings": { "tile_size": 220, "export_format": "png" } }

// videos/a1b2c3.json
{ "version": 1, "file": "clip1.mp4",
  "fps_num": 30000, "fps_den": 1001, "frame_count": 5400,   // sanity check for stale indexes
  "flags": [ { "id": "f1", "frame": 1234, "time": 41.14, "label": "breach", "color": "#ff9900" } ],
  "screenshots": [ "s_0001", "s_0002" ] }

// shots/s_0001.json
{ "version": 1, "id": "s_0001", "video": "a1b2c3", "frame": 9948,
  "second": 332, "frame_in_second": 25,
  "crop": { "x": 640, "y": 220, "w": 800, "h": 450 },        // in decoded-frame pixels
  "created": "2026-12-15T21:04:11Z", "image": "shots/s_0001.png",
  "annotations": [
    { "id": "a1", "type": "text", "role": "stamp", "text": "clip1  5m32s  frame25",
      "pos": [12, 12], "size": 20, "color": "#ffffff", "bg": "#000000aa" },
    { "id": "a2", "type": "rect", "rect": [100, 80, 300, 200], "stroke": "#ff0000", "width": 3, "fill": null },
    { "id": "a3", "type": "arrow", "from": [50, 50], "to": [180, 120], "stroke": "#ffff00", "width": 3 },
    { "id": "a4", "type": "freehand", "points": [[1,2],[3,5]], "stroke": "#00ff00", "width": 2 } ] }
```

Settings (M5) live in the OS config dir (`%APPDATA%\FrameStep\settings.json` / `~/.config/framestep/settings.json`):
`{ "version": 1, "hotkeys": { "play_pause": "Space", "step_back": "ArrowLeft", ... }, "audio_default": true, "layout": <egui_dock state> }`.


---

# As built (milestones 2-5)

The plan above was followed with these differences / additions. Where this section and the sections above
disagree, **this section is current**.

## Module layout (final)

```
src/
  main.rs, lib.rs
  media/            timebase, index, decoder, worker, audio, thumbnail           (M1, unchanged)
  playback.rs  player.rs  browser.rs                                            (M1)
  app.rs            AppState (all UI state), FrameStepApp (eframe), menu, settings dispatch
  actions.rs        Action execution (`run_action`, `dispatch_key`) - used by hotkeys, UI and tests
  hotkeys.rs        Action enum, KeyBinding, Hotkeys map: conflicts, rebinding, tolerant serde  (M5)
  settings.rs       Settings (+ stamp/export/annotation defaults), config dir, atomic save    (M5)
  shots.rs          crop mapping (screen rect -> native pixels), stamp text/file names, AutoReturn (M2)
  state_shots.rs    capture / save / load / export / texture cache (AppState methods)      (M2)
  annotations.rs    vector model, hit testing, handles, undo/redo History                   (M3)
  render.rs         tiny-skia + ab_glyph rasteriser shared by the editor and the export     (M3)
  editor.rs         tool state + editing commands (AppState methods)                        (M3)
  flags.rs, state_flags.rs   flag model + commands                                          (M4)
  project.rs        `.framestep` folder I/O, atomic writes, batch export                    (M2-M4)
  ui/               browser_panel, focus, shot_view, tiles, tools, flags_panel, timeline, settings_window
tests/              frame_accuracy, player_logic, audio_path, m2_screenshots, m3_annotations, m4_flags, m5_settings
scripts/            make_testdata.sh, xinject.py (XTest input injection), gui_run.sh, gui/*.txt scenarios, screenshot_*.sh
```

All behaviour lives in `AppState` methods (not in widget code) so the headless tests drive exactly what the GUI calls.

## Capture and crop (M2)
`shots::crop_from_screen_rect(video_rect, frame_w, frame_h, selection)` maps through the on-screen video rectangle
(letterboxing/scaling irrelevant), clamps, rounds outward; `crop_frame` copies pixels from `Player::shown` (the exact
decoded native frame on screen). The pristine PNG is written once and never changed.

## `.framestep` format as built
```
<video folder>/.framestep/
    shots/<stem>_<5m32s>_frame<N>[_2].png      pristine native-resolution crop
    shots/<same>.json     { version, id, video, frame, second, frame_in_second, crop{x,y,w,h}, frame_size[w,h], created,
                            annotations:[ {id, role:"normal"|"stamp", visible, color:[r,g,b,a], width, type:"rect"|"ellipse"|
                            "arrow"|"line"|"freehand"|"text", ...geometry...} ] }
    videos/<video file name>.json   { version, file, frame_count, flags:[{id, frame, time, label, color}] }
    exports/              default export folder (configurable)
```
(The sketched hash-based `video-id` and `project.json` were not needed: the video file name keys the data, shots carry their video name.)
Geometry fields: `rect/ellipse {a:[x,y], b:[x,y]}`, `arrow/line {from,to}`, `freehand {points:[[x,y],...]}`,
`text {pos, text, size, bg:[r,g,b,a]|null}`; coordinates are image pixels.

## Settings file (M5)
`%APPDATA%\FrameStep\settings.json` (Windows) / `$XDG_CONFIG_HOME|~/.config/framestep/settings.json` (Linux), override
`FRAMESTEP_CONFIG_DIR`. Fields: theme, ui_scale, audio_default, auto_return_secs, last_folder, stamp{template,corner,font_size,margin,color,
background,bg_color}, export{jpeg,jpeg_quality,folder}, annotation{color,width,text_size}, hotkeys{Action:"Ctrl+Shift+Z"|null}, layout (egui_dock
state, NaN rectangles normalised). Unknown fields are ignored, missing ones default, out-of-range values are clamped, a corrupt
file is kept as `settings.json.bad`. Saved ~0.6 s after a change and on exit.

## Threading additions
Folder dialogs run on a helper thread; everything added in M2-M5 runs on the UI thread (rasterising a screenshot is milliseconds).

**M5.3 note:** annotation `width` and text `size` in the shot JSON (version 2) are fractions of the crop's shorter side, not pixels; see docs/RELATIVE_SIZES.md.

**v0.1.3 note:** annotated exports are replicated-pixel (nearest neighbour) canvases with vector annotations at output resolution (`export.rs`, `render::render_export`); the editor draws annotations as a screen-resolution vector overlay (`render::render_overlay`, `AppState::overlay_tex`). See docs/PIXEL_INTEGRITY.md.
