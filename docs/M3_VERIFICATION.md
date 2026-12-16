# Milestone 3 verification - annotations

## What was built
* **Tools** (right panel, enabled when a screenshot is open in Screenshot mode): Select/move, Rectangle,
  Ellipse, Arrow, Line, Freehand, Text. Drag on the image to draw; text tool: click to place, then type in the
  panel's text box. Colour, stroke width and text size for new objects; the same properties of the selected object
  can be changed afterwards (colour, stroke, text, size, background box, visibility).
* **Select / move / resize**: click selects (outline hit-testing for hollow shapes, box for text), drag moves,
  white handles resize (rectangle/ellipse corners, line/arrow end points, text size). Objects list in the panel.
* **Delete** (Del / Backspace / button) and **undo/redo** (Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z, buttons; rapid slider/typing
  changes coalesce into one step; per-screenshot history).
* **The stamp is a normal annotation object** (`role: "stamp"`): selectable, movable, recolourable, re-typable and
  hideable (Delete hides it; "Show stamp" brings it back) - the original pristine crop on disk is never modified.
* **Saved as editable vectors** in `.framestep/shots/<id>.json` (saved ~0.4 s after the last change and on release /
  shot switch / export); reopening the video restores and lets you keep editing.
* **Export** flattens image + annotations + stamp at native resolution: single (PNG or JPG button in the header or
  tool panel), **Export all (this video)** and **Export all (whole folder)** (every screenshot of every video in
  the folder) into `.framestep/exports/`.
* The on-screen picture is rendered by the same rasteriser (tiny-skia + ab_glyph, embedded Hack font) as the
  export, so what you see is what you export. Starting any edit cancels the 20 s auto-return.

## Automated tests
| area | tests |
|---|---|
| serialization | `annotations::serde_round_trip_all_kinds`, `serde_defaults_for_missing_fields` (old/partial files load) |
| hit testing / geometry | `hit_rect_outline_only`, `hit_ellipse_line_arrow_freehand_text`, `pick_returns_topmost_visible`, `handles_resize_and_translate`, `arrow_head_*` |
| undo/redo | `history_undo_redo`, `history_coalesces_rapid_edits`; integration `add_select_move_resize_delete_with_undo_redo` (add, select, move, handle-resize, recolour, delete, undo x3, redo, undo delete) |
| rendering / export flattening | `render::tests::*` (rectangle outline pixels and hollow interior, ellipse extremes vs corner, line, arrow head wider than shaft, freehand along points, translucent blending, z-order, text/stamp glyph pixels at the stamp position, hidden stamp not drawn, untouched pixels identical, PNG/JPEG encode) and integration `export_flattens_shapes_text_and_stamp_at_expected_pixels` (exported PNG: rectangle edge = exact colour, line, ellipse extreme, text background box, stamp burned top-left, interior and far corner equal pristine; pristine file on disk unannotated) |
| persistence | `annotations_persist_and_are_still_editable_after_reopen` (all kinds, fresh app, identical vectors, then edit) |
| stamp as object | `stamp_is_an_editable_object_hide_move_retext` |
| batch export | `batch_export_this_video_and_whole_folder` (this video = 1 file, whole folder = 3 files over two videos, expected names) |
| interaction | `editing_a_shot_cancels_the_auto_return` |

All pass (46 unit tests, 6 M3 tests, everything from M1/M2 unchanged).

## Real GUI (XTest input injection under Xvfb and wine)
`scripts/gui/m3_annotate.txt`: capture, then with the real mouse/keyboard draw a rectangle, ellipse, arrow, freehand
zig-zag, place a text object and type "Whale", select + drag the rectangle, Ctrl+Z, click Export PNG.
Screenshots `m3_linux_annotated/moved/undo/exported_toast.png`, `m3_linux_exported_image.png` (the exported file) and
`m3_wine_*.png`. The saved JSON contained 6 objects (stamp + 5) and the text "Whale". Bugs found this way:
the new text box lost keyboard focus (a TextEdit surrenders focus on the *release* of the click that created the
text; focus is now requested after the mouse button is up), and the tools panel was too narrow.

## Rough / missing
* Text is edited in the side-panel box, not in place on the image.
* No rotation, no fill colours, no multi-select, no arrow-key nudging, no snapping/shift-constrain.
* Only wine (not real Windows); freehand is a polyline of sampled points (no smoothing).
* Batch export has no progress bar (fast for typical counts).
