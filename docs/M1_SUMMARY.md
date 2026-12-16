# Milestone 1 summary

## What works

* **Dock layout** (egui_dock): folder browser left, focus window centre, annotation tools right,
  timeline bottom. Panels can be dragged/re-docked/resized; View > Reset panel layout.
* **Folder browser**: path entry, "Open folder..." dialog (native, on a helper thread), Up, Reload,
  click-through into sub-folders, hidden (dot) folders skipped. Lists mp4, m4v, mkv, mov, avi, webm,
  mpg/mpeg, wmv/asf, mts/m2ts/ts, flv, 3gp, ogv, vob, mxf, ... with thumbnails (frame at ~10 % of the
  duration, decoded on 1-3 background threads), duration, resolution, codec and size. Click a file to open it.
  `framestep <video>` opens a video directly.
* **Focus window** with the four modes (Video / Video + last screenshot / Screenshot / Tile grid).
  The three screenshot modes only show an honest "No screenshots yet" empty state (screenshots are M2).
* **Playback**: play/pause (button, Space), speed 0.1x-4x (combo, `[` `]`), end-of-video handling.
* **Exact frame stepping** forward and backward (buttons, Left/Right, Shift = 10 frames, Home/End),
  frame-accurate across GOP boundaries; verified (below).
* **Scrubbing** by dragging the playhead; decode requests are coalesced so the newest position wins.
* **Readouts**: frame number, time, and the screenshot stamp form `5m32s  frame25`
  (frame index within the second), plus fps / size / codec.
* **Audio** via cpal + FFmpeg with an audio-master clock at 1x; "Audio: on/off" button (also `M`).
  The button is disabled with an explanation when the file has no audio or no output device exists.
* Annotation tools are listed but **disabled** (M3) and labelled as such.
* Both builds succeed; Linux binary `target/release/framestep`, Windows
  `target/x86_64-pc-windows-gnu/release/` = `framestep.exe` + 7 FFmpeg 9.1 DLLs.

## What is rough / not done (honest list)

* **Not exercised by hand on real hardware**: no real Windows machine, no sound card, no GPU here.
  Windows was tested under wine (starts, renders, runs the test suite); audio was tested only against
  an ALSA null sink (decode/seek/clock bookkeeping, not audible output or A/V drift).
* Mouse-driven GUI interaction (clicking buttons, dragging the scrubber) was not driven automatically
  (no input injection tool); the code paths behind them are tested through `Player`.
* Audio is only played at 1.0x (no time stretching); the clock can jump a few tens of ms when audio starts.
* The whole file is scanned for packets when opened (fast for normal clips; hour-long 4K files will
  show "Opening and indexing..." for a while - no progress bar yet).
* Scrubbing in long-GOP footage decodes from the previous keyframe for every new position
  (a 250-frame GOP at 4K will feel slow); there is no low-res proxy or hardware decode.
* Display rotation metadata (phone video) and non-square pixel aspect ratios are not applied.
* Icons are plain text because egui's default font has no glyphs for the usual transport symbols.
* Hotkeys are hard-coded (rebinding is M5); the last-used folder is not remembered; panel layout is not persisted (M5).
* Memory: up to ~384 MB of decoded RGBA frames are cached per open video.

## Verification

Method and numbers are in `docs/M1_VERIFICATION.md`. In short: 7 generated test videos with burned-in
frame counters (H.264 with B-frames and short GOPs, 29.97 fps open-GOP, one 250-frame GOP, HEVC/mkv,
VP9/webm, MPEG-4/avi without PTS, VFR/mkv). The app's `FrameDecoder` is compared pixel-wise with
ground-truth frames decoded by the `ffmpeg` CLI: forward, backward, around every keyframe, random
access; each returned frame must match frame `n` and be a strictly better match than `n-1`/`n+1`.
**All pass** (about 5,300 frame checks) on Linux/FFmpeg 7.1 and, as a cross-compiled test binary
under wine, on FFmpeg 9.1. Also passing: 17 unit tests (time math, frame-within-second incl. 29.97 and VFR,
index, clock), 3 `Player` tests (stepping, clamping, scrubbing, real-time playback), the audio path test (null sink).
The Linux app and the Windows .exe (wine) were started on virtual displays with a test video,
stayed alive and rendered correctly; screenshots in `artifacts/screenshots/` (git-ignored).

## Commits

* `d2d0204` Add architecture and roadmap docs
* `16f1b2d` Add frame-accurate decoder, audio engine, playback clock and test-data generator
* `7f120a8` Add egui_dock UI: folder browser, focus window, tools panel, timeline
* the commit that adds this file (docs: BUILDING.md usage notes, M1 summary) is the last one on `main`
