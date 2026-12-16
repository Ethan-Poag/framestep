# Annotation sizes relative to the crop (M5.3)

Goal: an annotation looks the same *relative to the picture* on a 200 px crop and on a 1500 px crop - on screen (fit to view) and in the export.

## Model (format version 2)
* `Annotation.width` (stroke) and the text `size` (also the stamp's font) are stored as a **fraction of the crop's shorter side** (`annotations.rs`: `short_side`). Positions/geometry stay in image pixels.
* UI uses a **unitless size 1-20**; the mapping is linear:
  * stroke: `fraction = size x 0.0035` (`STROKE_UNIT`) -> default 4 = 1.4 %, 20 = 7 % of the shorter side
  * text / stamp font: `fraction = size x 0.01` (`TEXT_UNIT`) -> default 6 = 6 %, 20 = 20 %
  (`stroke_frac/stroke_size/text_frac/text_size_units`). Example: stroke 4 on a 200 px crop = 2.8 px, on a 1500 px crop = 21 px.
* Arrow head length = 4.5 x the stroke width in pixels (so it scales with the stroke); the renderer never draws a stroke thinner than 1 px or text below 4 px (only matters for crops < ~70 px).
* Everything that needs pixels converts with the crop's shorter side: `render::render` (stroke, arrow head, font), `Annotation::bounds/hit/handles/move_handle(short)`, `pick`, the selection overlay and `AppState::short_of(idx)`.
  Hit tolerance in screen pixels is unchanged; the clickable band follows the (relative) stroke width. The text resize handle sets the fraction from the pointer position.
* Pixel integrity (M5.2) is unaffected: relative sizes only change how annotations are *drawn*; pristine crops, 1:1 export and the byte-exact tests are unchanged (`m52_pixel_integrity` passes).

## Stamp
* Font size: automatic = **5.5 % of the shorter side** (`AUTO_STAMP_FRAC`), shrunk further if the text would be wider than 92 % of the crop. The size is stored on the stamp object as a fraction, so it stays editable like any text.
* Settings > Stamp: **Font size** is now the same unitless 1-20 text size (Automatic = 0); **Margin** is a **percentage of the shorter side** (default 2 %), so the stamp sits at the same relative place on every crop.

## Settings
* Settings > Annotations: default **stroke size** and **text size** are unitless 1-20 (defaults 4 and 6). The sliders in the tools panel use the same units (with a tooltip that sizes are relative).
* Settings file version 1 -> **2**. Version-1 files hold pixels; they are converted assuming a **300 px reference crop**: `stroke 9 px -> 9/300 = 3 % -> size 8.6`, `text 60 px -> 20 % -> size 20`, stamp `font_size 30 px -> 10`, `margin 15 px -> 5 %`; automatic stamp size (0) stays automatic; only fields present in the old file are converted, all values clamped. The old file is kept as `settings.json.v1.bak`, the new one written atomically.

## Migration of saved screenshots
* `Shot.version` 1 -> `FORMAT_VERSION` 2. On load (`Project::load_shots` -> `upgrade`) each old shot's absolute pixel `width` and text `size` are divided by the **pristine PNG's shorter side** (falls back to the recorded `crop` if the PNG is unreadable).
  Missing/zero `width` or text `size` (partial old files) get the default size. Geometry is not touched.
* Safe: the original JSON is copied once to `<id>.json.v1.bak` before anything is changed, the upgraded JSON is written atomically (temp file + rename), files already at version 2 are never rewritten, loading twice does not convert twice, unreadable files are skipped as before.
* Note: an old absolute stroke of N px on a crop of side S becomes N/S, i.e. it looks exactly as before on that crop; only *new* annotations get the cross-crop consistency.

## Tests (`tests/m53_relative_sizes.rs`, plus updated unit tests)
* `stroke_thickness_over_shorter_side_is_constant_across_crop_sizes`: line, ellipse and rectangle with the same size setting rendered on crops from 200x150 to 1500x1000 (incl. portrait); measured coverage thickness / shorter side is constant (within 3 % + 1/3 px anti-aliasing).
* `text_height_and_arrow_head_scale_with_the_crop`, `unitless_size_maps_linearly_to_fractions`, `hit_test_tolerance_scales_with_the_stroke`, `stamp_is_the_same_relative_size_on_every_crop`.
* Migration: `version1_shot_json_migrates_to_fractions_and_is_resaved_atomically` (expected fractions, missing fields, new version on disk, `.v1.bak` identical to the original, no temp files, no double conversion), `migration_uses_the_png_size_and_survives_a_missing_png`,
  `current_version_files_are_not_touched`, `old_settings_with_pixel_values_are_migrated`.
* GUI: `scripts/gui/m53_annotate.txt` run on a 480x270 video (183x122 crop) and a 1080p video (727x485 crop) with identical mouse drags; `artifacts/screenshots/m53_linux_small_crop.png` / `m53_linux_large_crop.png` show the same relative thickness. Also `m53_wine_*`.
