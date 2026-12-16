# Full-screen video and scroll-wheel zoom (v0.1.2)

## Full screen
* **Enter**: *Full screen* button (focus-window toolbar), **F11** (rebindable action "Full screen video on / off"), or **double-click the video**. Needs an open video.
* **Leave**: **Esc**, F11, double-click, the overlay's *Exit full screen* button. Esc precedence: **cancel a running capture first**, then leave full screen, then close settings, otherwise deselect.
  Opening Settings (Ctrl+,) from full screen leaves full screen first (settings live in the normal window).
* The OS window goes full screen (`ViewportCommand::Fullscreen`), the video fills it (aspect kept, letterboxed); dock, browser, tools, menu are hidden.
* **Overlay** (bottom): scrubber with flag markers, `< Frame`, Play/Pause, `Frame >`, frame/time/stamp readout, Fit, Capture, Exit full screen. It appears on mouse movement/click/scroll and **hides 2 s after the last activity**
  (stays while a mouse button is down or a capture is armed; the cursor is hidden together with it).
* Everything else keeps working: frame stepping, `S` capture (drag a rectangle; a toast confirms the saved screenshot; the screenshot view is shown when you leave), `F` flags (the flag label editor appears), audio toggle, speed, flags navigation.
* **State**: full screen only *adds* a mode; the dock layout, focus mode and the windowed zoom are never modified, so leaving restores them exactly. Full screen has its **own zoom state** that always starts at fit.
  A screenshot taken in full screen switches the focus window to the Screenshot view (visible after leaving) and starts the usual auto-return timer.
* Display: fit-to-screen may upscale for viewing; the "nearest-neighbor when zoomed in past 100%" setting is respected. Captures are unaffected.

## Zoom and pan (video view and screenshot editor, normal and full screen)
* **Mouse wheel** zooms toward the cursor: the pixel under the pointer stays under it. One notch ~ 12 %. Trackpad pinch (egui zoom events) and Ctrl+wheel also zoom.
* Limits: minimum = **fit** (cannot zoom out further), maximum = **32 screen points per image pixel**. The current magnification shows in the top-right corner.
* **Pan**: middle-mouse drag, **Space + drag**, or (video only) plain left-drag when zoomed and not selecting a capture region. The image can't be dragged away: where it is larger than the view it always covers it, otherwise it stays centred.
* **Space** keeps its meaning: pressed alone it toggles play/pause. While the view is *zoomed*, the Space action is applied on key *release* and skipped if the key was used to pan. (Space is the fixed pan modifier; the action bound to the Space key is the one that is deferred.)
* In the screenshot editor, Space/middle drag pans instead of drawing/selecting; plain drag draws or moves as before. Annotation drawing, selecting, hit-testing and resize handles all map through the current zoom/pan.
* **Reset to fit**: key **0** (action "Reset zoom", rebindable), the *Fit* button in the focus toolbar / overlay. Applies to the view you are looking at (full screen's, the screenshot editor's, or the video's). Home is unchanged (first frame).
  Double-click on the video is full screen (not reset). Double-click in the screenshot view does nothing (zoom is reset with 0 / Fit). The screenshot editor opens each screenshot at fit; opening another video resets the video zoom.
* Display only: the saved/captured pixels are never touched. The capture rectangle is mapped through the on-screen image rectangle `view.image_rect(pane)` (zoom, pan, letterbox included) to native pixels and limited to the visible part of the pane.

## Verification
* Unit tests `view::tests` (8): anchor pixel invariant when zooming in and out, clamps (fit / 32x, tiny images, NaN), pan clamping so the image can't be dragged away, zoom-out recentres, portrait images, cursor in the letterbox, **screen -> native mapping under zoom/pan**, scroll factor.
  `tests/fs_zoom.rs` (6): default bindings; entering/leaving full screen restores focus mode, windowed zoom and dock layout; zoom inside full screen is separate; `0` resets the active view; Esc precedence; opening settings leaves full screen; playback/flag/capture hotkeys in full screen;
  **capture through zoomed/panned views (windowed, full screen, fit) is byte-identical to the native region and has the exact crop size**; screenshot-view zoom resets per screenshot.
* Real GUI under Xvfb with `scripts/xinject.py` (`scripts/gui/fs_zoom.txt`): wheel zoom to 7.2x, Space+drag and middle-drag pan, `0` reset, Space toggling play while zoomed, F11 full screen with overlay and after it hid itself, Esc restoring the exact layout, zoom + middle-pan + capture in full screen,
  zoom of the screenshot editor to 32x with nearest-neighbour pixels and a rectangle drawn while zoomed. The PNG captured in zoomed full screen was compared with the ffmpeg-decoded frame region: **0 differing bytes**. Screenshots `artifacts/screenshots/fs_linux_*.png`.
* Windows exe under wine (`scripts/gui/fs_wine.txt`): the OS window really fills the 1440x900 virtual screen, overlay shown/hidden, zoom, Esc restores the normal window (`fs_wine_*.png`). The Windows test executables (unit, fs_zoom, M2.. M5.3 suites) pass under wine.

## Caveats
* Xvfb has no window manager, so on the Linux/Xvfb runs the *OS* full-screen request is a no-op (the app still switches to its full-screen layout inside the 1360x820 window); real OS full screen was verified under wine (Windows path). On a normal Linux desktop the window manager handles it.
* Space as pan modifier: when zoomed, play/pause on Space happens on release (about 50-100 ms later than on press).
* Annotations are rasterised at native resolution, so at 32x they look blocky by design (same as the export).
* Zoom limits are in egui points, so on HiDPI screens the maximum is 32 points (= 32 x pixels-per-point physical pixels) per image pixel.
