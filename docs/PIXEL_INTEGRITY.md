# Pixel integrity audit (M5.2) - updated for v0.1.3

> **v0.1.3 policy change (read first):** annotated *exports* are now scaled by **pixel replication only** (nearest neighbour; every output pixel is an exact copy of one native pixel) and the annotations/stamp are drawn as **antialiased vectors at the output resolution**. The saved native crop is never changed. Item 3 below describes the *native (1x)* mode, which is unchanged; see the section at the end for the new modes. Display of annotated screenshots also changed (vector overlay at screen resolution, item 5).

Requirement: screenshots are never upscaled, resampled or smoothed. Findings per item; "already" = true before this audit, "changed" = fixed/added now.
Tests: `tests/m52_pixel_integrity.rs`, `render::tests::pixels_outside_annotations_are_bit_exact_even_for_noise`, `shots::tests::zoom_filter_selection`.

## 1. Decode -> crop is native, 1:1
* **Already**: `media/decoder.rs::FrameDecoder::convert` builds the swscale context as `scaling::Context::get(fmt, w, h, RGBA, w, h, ...)` with source and destination **both the frame's own width/height**, so
  swscale does a pure format conversion, no resize. `pack_rgba` only strips line padding. `shots::crop_frame` copies rows with `extend_from_slice` (no filtering) and asserts the crop lies inside the frame.
* What the conversion *does* change (inherent to any YUV -> RGB step, same as the ffmpeg CLI): chroma planes are upsampled to full resolution (bicubic chroma interpolation, luma untouched), limited -> full range and BT.601/709 matrix are applied, and
  content deeper than 8 bit (10-bit HEVC etc.) is reduced to 8 bit. Frames are compared with ffmpeg's own RGBA output in `tests/frame_accuracy.rs` (<1 LSB).
* **Non-square pixels (SAR) and rotation metadata**: **not applied** (documented limitation). The decoder returns the *stored* pixel grid; the viewer displays it unscaled for SAR/rotation, so such videos look stretched / unrotated on screen,
  but crops are exact native stored pixels (never corrected by resampling). Test `non_square_pixels_and_rotation_metadata_do_not_change_the_native_grid` makes `setsar=4/3` and `-display_rotation 90` variants and asserts a 480x270 frame and a 1:1 crop.
* **Changed (tests)**: `captured_crop_is_byte_identical_to_the_decoded_frame_region` runs the full pipeline through `AppState::capture_crop` and compares the *reloaded PNG bytes* with the region extracted from the decoded RGBA frame, for the whole frame,
  1x1 pixels in two corners, odd sizes, and crops touching the right/bottom edges. Alpha is always 255 (swscale writes opaque alpha for YUV sources; a hypothetical source with real alpha would be kept as decoded in the stored PNG).

## 2. Pristine crop stored losslessly
* **Already**: `project.rs::save_new_shot` writes the crop with `render::encode(img, false, ..)` = `image` crate `write_to(.., ImageFormat::Png)`: 8-bit RGBA, default (lossless) deflate, adaptive filtering, **no palette / quantisation**.
  The file is written once and never rewritten; annotations live in the JSON.
* **Changed (test)**: the same test checks the IHDR (bit depth 8, colour type 6 = RGBA) and that dimensions equal the crop.

## 3. Export has no resize
* **Already**: `render::render` allocates a pixmap of exactly the image's width/height, draws shapes/text at native coordinates and converts back; there is no scale transform anywhere (`Transform::identity()`), and `encode` neither resizes nor re-samples.
  Premultiplied-alpha round trip is exact for opaque pixels.
* **Changed**: `render::render` now returns the input untouched when no annotation is visible (no round trip at all), and a noise-image test proves pixels outside annotations stay bit-exact.
  Tests: `png_export_without_annotations_is_byte_identical_and_same_size` (stamp hidden -> exported PNG bytes == crop; with stamp + rectangle -> same dimensions and untouched pixels exact; JPG keeps dimensions).
* Display-only resampling that exists and does **not** touch stored/exported data: tile-grid thumbnails of screenshots longer than 480 px are downsampled (`state_shots.rs::tile_tex`), and video thumbnails in the folder list are downsampled (`media/thumbnail.rs`).

## 4. PNG default, JPG marked lossy
* **Already**: default export format is PNG (`settings.rs::ExportSettings::jpeg = false`).
* **Changed**: every JPG control is labelled **"JPG (lossy)"**: Settings > Export (plus a tooltip "pixels change, use PNG for scientific work"), the tools panel export selector (`ui/tools.rs`) and the screenshot header button "Export JPG (lossy)" (`ui/shot_view.rs`).

## 5. Magnified display uses nearest-neighbour
* **Before**: every texture was uploaded with linear filtering, so screenshots shown larger than their size (e.g. a 200 px crop fit to an 800 px pane) were blurred. There is no free zoom control; the effective zoom is the fit-to-pane scale.
* **Changed**: new setting **"Nearest-neighbor when zoomed in past 100%"** (Settings > General, `settings.rs::nearest_when_zoomed`, default **ON**, persisted).
  `shots::display_scale` (physical screen px per image px, HiDPI aware) and `shots::use_nearest(scale, setting)` (`scale > 1.0 && setting`) decide; `shots::texture_options` maps to egui `NEAREST` / `LINEAR`.
  Applied to: the screenshot view and "video + last screenshot" pane (`ui/shot_view.rs`), tile-grid tiles (`ui/tiles.rs`), and the video frame itself (`ui/focus.rs` -> `Player::set_nearest`).
  egui textures carry their filter from upload, so the switch is real: screenshot textures are cached **per (id, revision, filter)** (`AppState::composite_tex/tile_tex`), i.e. crossing 100% simply selects/creates the texture with the other filter;
  the video texture is re-uploaded with the new options on the next tick (`Player::set_nearest` resets `texture_frame`).
* **Evidence**: `artifacts/screenshots/m52_linux_nearest_on.png` vs `m52_linux_nearest_off.png` (a ~23x14 px crop magnified ~35x: crisp squares vs blur) and `m52_linux_video_on/off.png` (the video at 1.7x, stair-stepped vs smooth).
  Tests: `zoom_filter_selection` (100% exactly -> linear, 101% -> nearest, HiDPI, setting off), `zoom_filter_setting_defaults_on_and_persists`, `texture_cache_switches_filter_when_crossing_100_percent`, `player_video_filter_follows_the_flag`.

## Residual caveats
* 10-bit / HDR sources are converted to 8-bit RGB; non-square-pixel and rotated videos are displayed uncorrected (crops stay native).
* The nearest/linear decision uses the displayed size; the GPU may still use linear filtering when *minifying* (fine for fit-to-window below 100%).
* Windows + wine: build and smoke test pass; the nearest-neighbour look was verified on Linux/Xvfb only (same egui_glow code path).

---

# v0.1.3: crisp annotations - replicated pixels + vector overlays

Problem: annotations were rasterised at the crop's native resolution, so on a small crop the stamp/annotations were blocky when the image was enlarged. Rule kept: **image pixels are never interpolated or smoothed.** Only the annotation layer is rendered at a higher resolution.

## Policy
* `.framestep/shots/<id>.png` (the clean crop) is written once at native resolution and **never upscaled or modified** (test: byte-identical to the decoded frame region, unchanged after exporting).
* **Export** (`export.rs`, `render::render_export`), Settings > Export:
  * **Integer fit** (default): output canvas exactly W x H (presets 1920x1080 default, 2560x1440, 3840x2160, or custom); the crop is replicated by the largest **whole-number factor** that fits both dimensions, centred, border colour configurable (default #181818).
    File name `<id>_x{factor}_{W}x{H}.png|jpg`.
  * **Fill exactly (uneven pixel blocks)**: non-integer nearest-neighbour scale so the crop fills W x H (aspect kept; border only where aspect ratios differ). Every output pixel is still an exact native pixel (`export::source_index`), no new colours, but blocks differ by one pixel. File name `<id>_fill{scale}_{W}x{H}`.
  * **Native (1x)**: exactly as before (native size, annotations rasterised at native resolution; byte-identical to the old behaviour - test `native_mode_is_identical_to_the_old_native_render`).
  * A crop larger than the output (in either dimension) is **never downscaled**: exported at native size (no suffix; UI note "crop larger than output size: exported at native size", PNG ScaleMode records it).
  * Annotations and the stamp are rendered as antialiased vectors (tiny-skia, Hack font via ab_glyph) through the layout `x' = ox + x*sx`; stroke width and font size are the stored *fractions of the crop's shorter side* multiplied by the scale, so they look identical at every factor (M5.3 rule). The stamp keeps its position inside the crop (top-left by default).
* **PNG text chunks** (tEXt, ASCII): `Software`, `FrameStep.Scale` (factor, `1` for native, 4-decimals for fill), `FrameStep.ScaleMode` (`native` | `native (crop larger than output size)` | `integer-fit` | `fill-exactly`), `FrameStep.Resampling`
  (`nearest neighbour (pixel replication, no interpolation)` or `none (native pixels)`), `FrameStep.OutputSize`, `FrameStep.NativeCropSize`, `FrameStep.CanvasOffset` (x,y of the image area), `FrameStep.ImageArea`, `FrameStep.Border`, `FrameStep.Annotations`, `FrameStep.Source` (video file), `FrameStep.Frame`, `FrameStep.SecondAndFrame`, `FrameStep.CropRect`.
  JPG carries only the file-name suffix (the `image` encoder cannot write comments).
* **Display** (`ui/shot_view.rs::paint_shot`, `AppState::overlay_tex`): the screenshot editor and the "video + last screenshot" pane draw the *untouched* crop as a texture (nearest-neighbour when magnified, per the M5.2 setting) and the annotations as a transparent overlay rasterised with the **same code** at *physical screen resolution* for the visible area, re-rendered when zoom/pan/edits change - crisp at any zoom, same relative sizes/positions as the export.
  Tile-grid thumbnails still show the flattened native render downscaled for display only (annotations there are tiny anyway). Selection outlines/handles are egui shapes as before.

## What changed / did not change
* Changed: default export is now integer-fit 1920x1080 (switch to Native in Settings > Export for the old behaviour); display of annotations; arrow head minimum length removed (heads are 4.5 x stroke width at every scale).
* Not changed: decode/crop/native PNG pipeline, JPG is lossy, nearest-neighbour display of the image, relative sizes.
* Tests (`tests/v013_export.rs`, `export::tests`): integer factor selection (portrait, equal, large crops), canvas exactly W x H and centred, image area is **byte-exact NxN replication** for 7 odd crop sizes x 3 output sizes, border plain; annotated export byte-exact outside the annotations (+margin) on >1M checked pixels; fill-exactly pixels all equal the mapped native pixel and use no new colours, block widths differ by at most 1;
  stroke thickness and stamp height / output shorter side constant across factors; PNG chunks present and correct; filename suffixes; native fallback; batch export. Before/after: `artifacts/screenshots/v013_stamp_before.png` (old behaviour: native export enlarged nearest-neighbour), `v013_stamp_after.png` (new 1920x1080 integer-fit), `v013_stamp_compare.png`, `v013_editor_zoomed.png`.

## Ratio modes (v0.1.3, second refinement)
Settings > Export has **Shape**: *Fixed ratio* (the W x H output size above, default 1920x1080) or *Free ratio* (the crop keeps its own shape; one side is locked: **Height** (default) or **Width**, with a pixel value, default 1080).
* **Free + Integer fit**: largest whole factor `f = floor(locked / crop_side)`; the crop is replicated `f` times. The output's locked side is exactly the chosen number of pixels; the leftover (`locked - f*crop_side`, always smaller than one block) is a plain border split on both ends **of that axis only** - the other side is exactly `f x crop`, no padding. Example: 83x51 crop, height 1080 -> x21, output 1743x1080 (4 px border top and bottom); width 1000 -> x12, output 1000x612 (2 px border left and right).
* **Free + Fill exactly (uneven pixel blocks)**: non-integer nearest-neighbour scale `locked / crop_side`; the locked side is exact, no padding, the other side is `round(crop_other x scale)`; every output pixel is still the mapped native pixel (no new colours).
* **Never downscale**: if the crop's locked side is already larger than the chosen number, it is exported at native size (UI note "crop larger than output size: exported at native size").
* Native (1x) is unaffected by the shape setting.
* **File names**: fixed `<id>_x4_1920x1080`, `<id>_fill4.27_1920x1080`; free `<id>_free-h1080_x21_1743x1080`, `<id>_free-w1000_fill12.04_1000x614` (`free-h`/`free-w` = locked side + pixels, then scaling mode + factor, then the output size). **PNG tEXt** additionally has `FrameStep.RatioMode` (`fixed`, `free (height locked to 1080)`, ...), next to `ScaleMode`, `Scale`, `OutputSize`, `CanvasOffset`, ...
* **Capture snap (fixed ratio only)**: hold **Shift** while dragging the capture rectangle to snap it to the output aspect ratio (it only grows to the nearest valid shape; direction kept). Not offered for free ratio or native.
* Tests (`tests/v013b_features.rs`): free-ratio locked width and height, integer and fill exactly, padding only on the locked axis (checked pixel by pixel), exact output dimensions, byte-exact replication, fill-exactly pixels are mapped native pixels, native fallback (never downscaled), file names and metadata, export through the app (PNG and JPG); `shots::tests::snap_rectangle_to_the_output_aspect`.
