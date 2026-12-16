# FrameStep

A free, open-source (MIT), cross-platform, frame-accurate video player for research and analysis: step through a video frame by frame, flag the moments that matter, and capture native-pixel screenshots with annotations and a time/frame stamp.
Built in Rust (egui/eframe, egui_dock, FFmpeg). Runs on Windows (the target platform) and Linux.

## Features
* Exact frame stepping, forwards and backwards, with the frame number, time and frame-within-the-second always shown.
* Flags for moments of interest, with a timeline and jump-to-next/previous.
* Region screenshots cropped from the decoded frame at native resolution (no resampling), with a time/frame stamp.
* Editable annotations (shapes, arrows, freehand, text) and PNG/JPG export with crisp, pixel-exact scaling.

## Use cases
Wildlife and animal behavior research (whales included), sports and motion study, lab experiments, and video QA and review.

## What's new in 0.1.4
FrameStep is now presented as a general-purpose tool: reworded README, welcome guide, About dialog, installer and help text. The name and the whale-tail icon are unchanged; no functional changes.

## Using it

1. **Open a folder** (left panel: type a path, *Open folder...*, or click through folders). Videos are listed with thumbnails; click one to open it.
2. **Play / step**: `Space` plays, `Left` / `Right` step exactly one frame (also backwards, across keyframes), `Shift+Left/Right` 10 frames,
   drag the timeline to scrub, `[` / `]` change speed. The readout shows the frame number, time and the **frame within the second** (e.g. `5m32s  frame25`).
3. **Screenshot**: press `S` (or *Capture*), drag a rectangle over the frame. The crop comes from the decoded frame at its native resolution and is
   saved with a stamp (`<file>  5m32s  frame25`) in a hidden `.framestep` folder next to the videos. It is shown for 20 s, then the
   window returns to the tile grid (click the image or edit it to stay).
4. **Annotate**: in the Screenshot view use the tools on the right (rectangle, ellipse, arrow, line, freehand, text), select/move/resize,
   colour and width, undo/redo. Everything stays editable. **Export PNG / JPG** burns annotations and stamp into the image (single, all of this
   video, or the whole folder).
5. **Flags**: `F` flags the current frame (name it), `,` / `.` jump to the previous/next flag; markers show on the timeline; right-click it for a menu.
6. **Settings** (`Ctrl+,` or File > Settings): theme, UI scale, audio default, the 20 s timer, stamp text/position/size/colour, export format and folder,
   annotation defaults and **all hotkeys**. Panel layout and last folder are remembered.

**Zoom**: scroll wheel zooms toward the cursor (also in the screenshot editor), middle-drag or Space+drag pans, `0` / *Fit* resets. **Full screen**: `F11`, the *Full screen* button or double-click the video; `Esc` leaves.

The focus window has four modes (Video / Video + last screenshot / Screenshot / Tile grid; keys `1`-`4`). Drag panel titles to rearrange the layout.

## Documentation
* `BUILDING.md` - build and test commands. `docs/ARCHITECTURE.md`, `docs/ROADMAP.md` - design and plan.
* `docs/M1_VERIFICATION.md` ... `docs/M5_VERIFICATION.md` - how each milestone was verified; `docs/FINAL_SUMMARY.md` - status and known gaps.

## Build environment
Development happens in the `framestep-dev` container on the homeserver (`/srv/framestep`). Linux: `cargo build --release`;
Windows: `framestep-win-build build --release && framestep-win-bundle` (see `BUILDING.md`).

## License
FrameStep is released under the **MIT License** - Copyright (c) 2026 Ethan Poag (see `LICENSE`).

The Windows download also contains the **FFmpeg** libraries (a GPL build, shared DLLs, unchanged) and uses open-source Rust libraries. Their licenses, the FFmpeg version and where to get the FFmpeg source are in the `licenses` folder
(`THIRD_PARTY_FFMPEG.txt`, `THIRD_PARTY_CRATES.txt`, `THIRD_PARTY_LICENSE_TEXTS.txt`, `GPL-3.0.txt`, `LGPL-3.0.txt`), installed next to `framestep.exe` and shown under **Help > About**. Regenerate the Rust notices with `scripts/gen_third_party.py`.
