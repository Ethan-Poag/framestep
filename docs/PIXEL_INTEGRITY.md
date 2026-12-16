# Pixel integrity audit (M5.2)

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
