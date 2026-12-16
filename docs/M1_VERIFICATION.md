# Milestone 1 verification

How frame accuracy (and the rest of M1) was verified, and the results. Everything below is
reproducible: `scripts/make_testdata.sh` generates the inputs, `cargo test --release` runs the checks.

## Test material (`testdata/`, generated, git-ignored)

Every video is 480x270, ~6 s, testsrc2 with the **frame number burned into the pixels**
(`drawtext=%{frame_num}`, DejaVu Sans Bold) plus a sine audio track.

| file | codec / container | fps | structure | what it stresses |
|---|---|---|---|---|
| `cfr30_gop12_bframes.mp4` | H.264 / MP4 | 30 | GOP 12, 2 B-frames | many GOP boundaries, reordering |
| `ntsc2997_opengop.mp4` | H.264 / MP4 | 30000/1001 | GOP 30, 3 B-frames, **open GOP** | non-integer fps, leading B-frames before keyframes |
| `cfr30_longgop.mp4` | H.264 / MP4 | 30 | one 250-frame GOP | backward stepping from the end must decode a long GOP |
| `cfr25_hevc.mkv` | HEVC / Matroska | 25 | keyint 20, 3 B-frames | other codec + container |
| `cfr24_vp9.webm` | VP9 / WebM | 24 | GOP 15 | WebM |
| `cfr30_mpeg4.avi` | MPEG-4 part 2 / AVI | 30 | GOP 15, B-frames, **packets without PTS** | the no-PTS path |
| `vfr_gaps.mkv` | H.264 / Matroska | variable | frames dropped (gaps, every 5th missing) | VFR; counter shows the *original* frame number so gaps are visible |

## 1. Frame accuracy - `tests/frame_accuracy.rs`

Ground truth: the full sequential decode by the **`ffmpeg` CLI** (`-fps_mode passthrough`, RGBA
raw output), cached in `testdata/refs/`. The test calls the app's own `FrameDecoder::frame(n)`
(the same object the GUI's decode thread uses) and, for every frame it requests:

1. `index == n`,
2. mean absolute RGB difference to ground-truth frame `n` is < 1.0 (in practice ~0),
3. that difference is strictly smaller than to frame `n-1` and `n+1` (so an off-by-one cannot pass;
   `comparison_detects_off_by_one` proves frames differ by > 3.0 from their neighbours).

It also asserts that the frame count from the packet index equals the number of frames ffmpeg decodes.

Access patterns per file: full forward sequence; full backward sequence from the last frame to the
first (every GOP boundary crossed backwards); around every keyframe (k-2..k+2 forward, then
backward, then cold jump to k-1 -> k -> k+1); 250 pseudo-random jumps (scrubbing); alternating
+1/-1 jitter in the middle; first/last frame.

Results (Linux, FFmpeg 7.1):

```
cfr30_gop12_bframes.mp4: 180 frames, 15 keyframes, 880 frame checks passed
ntsc2997_opengop.mp4:    179 frames,  6 keyframes, 761 frame checks passed
cfr30_longgop.mp4:       180 frames,  1 keyframes, 698 frame checks passed
cfr25_hevc.mkv:          150 frames,  8 keyframes, 729 frame checks passed
cfr24_vp9.webm:          144 frames, 10 keyframes, 743 frame checks passed
cfr30_mpeg4.avi:         180 frames, 13 keyframes, 852 frame checks passed
vfr_gaps.mkv:            116 frames,  7 keyframes, 648 frame checks passed
test result: ok. 9 passed; 0 failed
```

The **same test binary, cross-compiled for Windows against FFmpeg 9.1 and run under wine**, also
passes all of them (ground truth frames are the cached ones from FFmpeg 7.1, so this additionally
checks 7.1 vs 9.1 decoder agreement):

```
test result: ok. 9 passed; 0 failed   (frame_accuracy.exe under wine)
test result: ok. 3 passed; 0 failed   (player_logic.exe under wine)
test result: ok. 17 passed; 0 failed  (unit tests under wine)
```

Bug found and fixed while verifying: the AVI file initially failed ("could not reach frame 0")
because its packets lack PTS and FFmpeg's best-effort timestamps for the delayed first frames are
wrong. The decoder now detects streams without reliable PTS and counts output frames from the keyframe
it landed on (see ARCHITECTURE.md).

## 2. Frame-within-second / time math

Unit tests in `src/media/timebase.rs` (30 fps, 29.97 fps second boundaries, exact boundaries at
25 fps / 1-90000 time base, non-zero origin, unsorted decode-order input with duplicates, VFR rank,
negative start timestamp, `frame_at_time` round trip for every frame, formatting) and
`src/media/index.rs` (display-order numbering for IBBP decode order, keyframe lookup, DTS seek
timestamps, missing leading keyframe). `frame_in_second_matches_ground_truth_2997` compares the
decoder's `second_of` / `frame_in_second` for all 179 frames of the 29.97 file against times from `ffprobe`.
Result: all pass.

## 3. UI-level behaviour (headless) - `tests/player_logic.rs`

Drives the `Player` (what the buttons/hotkeys call) with an `egui::Context` but no window:
step forward 30 frames across the GOP boundary, step back 30, clamping at both ends, -10 step and
stamp readout (`5s  frame19` for frame 169), scrubbing through jumps in both directions with
`begin_scrub/end_scrub`, and real-time playback at 2x (6 s clip finishes in 2.4-4.5 s of wall time,
frame number never goes backwards, stops on the last frame). All pass on Linux and under wine.

## 4. Audio - `tests/audio_path.rs`

Opens the real cpal stream and the FFmpeg audio decode thread, starts at 2.0 s, checks the first
consumed sample is at >= 2.0 s (seek + trim), the clock never passes the clip end and does not lag, then
stop / restart at 0.5 s. This container has no sound card, so it was run against an ALSA **null sink**
(`ALSA_CONFIG_PATH=/tmp/asound_null.conf` containing `pcm.!default { type null }` / `ctl.!default { type null }`).
The null sink is not paced in real time, so the test verifies decode+seek+buffering+clock bookkeeping
(final position 6.016 s = end of the clip) - **not** audible output or A/V drift on a real
device. Without any device the test prints `SKIPPED`. Under wine there is no device, so skipped.

## 5. Smoke tests of the running app

* Linux under `xvfb-run`: `scripts/screenshot_linux.sh <video> <png> [wait] [frame]` starts the
  release binary with a video, confirms it is alive after 6 s and grabs the virtual screen
  (`artifacts/screenshots/linux_frame100_ntsc2997.png`: frame counter in the picture reads 100, the
  readout says `Frame 100`, `3s  frame10` - 29.97 fps: frame 100 is 3.337 s).
* Windows build under wine: `scripts/screenshot_wine.sh` runs `framestep.exe` (FFmpeg 9.1 DLLs) on a
  virtual display, alive after 15 s, screenshot `artifacts/screenshots/wine_frame50_cfr30.png`
  (counter 50, readout `Frame 50`, `1s  frame20`). VFR file under wine: readout `Frame 60` at 3.667 s shows burned-in
  counter 111 (111/30 = 3.7 s, consistent with the dropped frames).
* Not verified: mouse interaction in the real GUI (dragging the scrubber, clicking buttons) - there
  is no input injection tool here; the logic behind those controls is covered by `player_logic.rs`.
  Real audio hardware, real Windows (only wine), large/4K files, hardware with a GPU.

## Reproduce

```
scripts/make_testdata.sh
ALSA_CONFIG_PATH=/tmp/asound_null.conf cargo test --release      # Linux
framestep-win-build test --release --no-run                      # Windows test exes
WINEPATH='Z:\opt\ffmpeg-win64\bin' xvfb-run -a wine <test exe>   # run under wine
```
