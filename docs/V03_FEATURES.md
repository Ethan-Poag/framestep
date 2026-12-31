# FrameStep 0.3.0 - what changed and why

## 1. Starting tool on a video frame
On a paused video frame the annotation tool starts as **Text**. A tool picked explicitly (Arrow, Circle, Freehand, Select, ...)
stays active while that same frame is annotated and goes back to Text when another frame becomes the target (stepping, seeking,
playing and pausing). Picking a tool while the video plays pauses it and keeps the pick for that frame. Esc after finishing something
also returns to Text. Screenshots keep Select as their starting tool; leaving a video frame restores the screenshot editor's tool.
With Text active, pressing on an existing annotation still selects and drags it (handles resize it); a plain click on a text edits it;
only empty canvas starts a new text.

## 2 + 4. Colours
New annotations start **neon green `#39FF14`** (the old default was red `255,40,40`). Swatch row in the tools panel: green, white,
black, yellow, red, orange, cyan, magenta (also for the selected object). Default text size stays 3. The frame stamp keeps its
white-on-translucent-dark pill: its job is to be readable on any frame, which a coloured stamp is not.
Settings version 4 migrates the colour (and the export default, see 11) **only if still the old default**; `settings.json.v3.bak` is written first.

## 3 + 8. Tile view
Ctrl-click toggles, Shift-click selects a range, Ctrl+A selects all, Esc clears. A bar at the bottom of the tiles offers *Export selected (PNG/JPG)*,
*Delete selected*, *Clear*; right-click gives the same (and *Rename* for one tile). **Delete** key / menu asks first, then moves the clean PNG, its
exports (`<name> clean N`, `<name> with notes N [(clean)]`, matched by the `FrameStep-Source-Shot-ID` chunk) and the annotation records to the
Recycle Bin / Trash (`trash` crate). If the bin cannot take a file nothing is deleted and a second dialog offers *Delete permanently*. The video is never touched.

## 5. Right-click an annotation
Right-click directly on any annotation (video frame or screenshot, any tool) -> **Delete**, **Duplicate**, **Copy**; **Paste here** places the copy
at the pointer. Everything is one undo step. Right-click on empty video offers *Copy annotations from previous flag*.

## 6. Copy annotations from the previous flag
`Ctrl+Shift+V`, the tools-panel button, or the right-click menu copies **every** annotation of the nearest *earlier* annotated frame onto the current
paused frame (fresh ids, independent). A flag without annotations is skipped: the search goes back to the nearest earlier frame that has annotations.
One undo removes the whole batch; the frame gets its automatic "Annotation N" flag. Repeating it on the next frame carries the set forward.

## 7. Rename
Right after a capture the new screenshot's name field is ready (focused, text selected; Enter = rename, Esc = keep): inline in the screenshot header,
in the slim name strip of the split view, or - when no header is on screen (video only, full screen, tiles) - as a compact bar at the top of the window.
The layout never changes. F2, double-click on the name and right-click -> Rename work everywhere. Windows-invalid characters, reserved names, trailing dots,
and clashes (case-insensitive, also with the screenshot's exports) are refused with a message and nothing is renamed. The uuid never changes; the exports follow the new name.
Settings -> *Name the screenshot* turns the after-capture field off.

## 9. Clean PNG with the stamp burned in
A capture is saved as `<video>_<time>_frame<N> clean.png` (tEXt: `FrameStep-Shot-ID`, `FrameStep-Role=virgin`, `FrameStep-Stamp-Burned=1`; record
`stamp_burned_in: true`). The stamp is drawn once, at native resolution, over the cropped pixels; every pixel outside its box is bit-identical to the
decoded frame. Annotations are exported as `<name> with notes 1.png`, `... 2.png` (sorts right after the clean file); an export without notes is `<name> clean 1.png`.
A scaled/bordered annotated export also writes `<name> with notes N (clean).png`. v0.2 shots (`stamp_burned_in` false) are never rewritten or renamed; their stamp is
still a vector object drawn at render time.

## 10. Screenshot quality
Playback converts YUV -> RGBA with the fast swscale settings. At rest the shown frame is re-converted with `accurate_rnd + full_chroma_int + full_chroma_inp + lanczos`
(the ffmpeg reference settings) and screenshots are always cut from that exact frame. Matrix: frame tag, then stream tag, then HD=709/SD=601 (BT.2020/240M/FCC supported);
range: frame tag, stream tag, `yuvj*`. Export default is **Native**.

## 11. Black borders
Root cause: the old default was *Integer fit onto a fixed 1920x1080 canvas with a dark border*. Any crop smaller than 1920x1080 was enlarged and centred on that canvas
(borders unless the shape happened to fit); a crop of a 1080p/4K frame was not smaller, fell back to native and got none - hence "sometimes". The default is now Native (no canvas, no border);
Fixed-size letterboxing is still available when asked for in Settings.
