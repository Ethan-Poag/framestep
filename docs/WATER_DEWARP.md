# Experimental: water-surface ripple dewarp (geometric only)

Status: **experimental** (added in 0.1.5-dev.1, branch `wp2-water-dewarp`). Tab **Experimental** (right-hand panel, next to *Annotation tools* and *Flags*; if an older saved layout lacks it: View > Show Experimental tab).

## What it does - and does not do

Waves on the water surface refract the light, so an animal under or behind the surface is seen through a time-varying, smooth geometric distortion. This tool estimates, for each frame, a smooth displacement field that registers the frame to a robust temporal reference built from nearby frames, and **moves that frame's own pixels back** along the field (a remap).

* Every output pixel is a resampled value of the **same frame's original pixels** (nearest neighbour: one original pixel; bilinear: a blend of the 4 neighbouring pixels of that frame). The reference image is only used to *estimate* the warp - it is never an output pixel source. There is no temporal averaging of output, no denoising, no super-resolution, no inpainting, no learned/generative model.
* It does **not** remove sun glint/glare, does not sharpen, does not add or remove features of the animal, and cannot undo blur, haze or occlusion.
* The original decoded frame is never modified. The Video view, the normal screenshot capture and the normal export paths are unchanged; everything produced from this tab is labelled **"Processed - experimental (geometric dewarp)"**.

## Algorithm (`geo-dewarp-1.0`, pure Rust, `src/dewarp/`)

1. For the frame `c` being processed take the window `c-N/2 .. c+N/2` (clipped at the clip ends). Frames are converted to luma, cropped to the ROI and box-downscaled so the longest side is <= *Estimation size* (default 640 px).
2. (optional, "Compensate camera motion") every window frame is globally translated onto frame `c` (pyramidal Lucas-Kanade) - estimation copies only.
3. Reference: temporal **mean**, temporal **median**, or **iterative registered mean** (default; in the spirit of Tian & Narasimhan 2009 and Oreifej et al. 2011): register all window frames to the mean with dense flow, rebuild the mean from the registered frames, repeat (*Iterations*, default 2). These registrations run at half the estimation size (ripple fields are smooth); the reference for the final step is rebuilt from the full estimation-size frames.
4. Dense flow = coarse-to-fine (pyramid) Horn-Schunck with image warping, robust (Charbonnier-type) data weight and a smoothness term (*Smoothness* sets the weight). Frame `c` is registered to the reference: `frame(x + d(x)) ~ reference(x)`.
5. The reference lives in "mean-warped" coordinates; because ripple displacement has zero mean over time, the mean displacement of all window frames is removed from `d` (iterative mode). The global (mean) translation of the region is removed as well - the tool must not stabilise or follow the camera or the animal.
6. **Moving-object protection** (iterative mode, default 3 px): per pixel, the linear time trend of the window frames' displacement is fitted. Where content drifts steadily (extent over half the window > 3 px) - a swimming animal, a camera pan, not zero-mean ripple - the correction is faded out (smooth weight). Without it, a large moving animal drags the field along (measured: a synthetic disc moving 4 px/frame was displaced by 8 px without the guard, 0 px with it).
7. The field is Gaussian-smoothed, scaled by *Strength*, soft-limited to *Max shift* (`max * tanh(|d|/max)`, never exceeds it), faded at ROI edges that lie inside the frame, upsampled (bilinear) and applied to the full-resolution frame.

Defaults: window N = 15, iterative registered mean, 2 iterations, strength 1, max shift 12 px (video pixels), smoothness 0.2, moving-object protection 3 px, estimation size 640 px, **nearest-neighbour** resampling, camera-motion compensation off, whole frame.

## Controls

Window N, reference method, iterations, strength, max shift, smoothness, moving-object protection, resampling (nearest / bilinear), estimation size, camera-motion compensation, region of interest (drag a rectangle in the comparison window; fades at its inner edges; pixels outside it are bit-identical to the original), frames: current frame / between two flags / in-out frames. Processing runs on a worker thread (frames are decoded there too), with a progress bar and **Cancel**; results are cached (700 MB LRU) so stepping through a processed range is instant. "Process automatically when the frame stops changing" is optional.

The *comparison window* shows original | processed side by side (optionally the displacement field as a third pane), a swipe divider, or a toggle; the processed pane always carries the label.

## Exports (all labelled as processed)

Button *Save processed frame + displacement files* writes into the export folder (default `<video folder>/.framestep/exports`), base name `<video>_f<frame>_dewarp-experimental`:

| file | content |
|---|---|
| `.png` | processed frame (optional burned stamp: normal frame stamp text + line `PROCESSED (dewarp, experimental)`); PNG text chunks `FrameStep.Processed`, `FrameStep.Label`, `FrameStep.DewarpParams`, ... |
| `.flow.png` | displacement visualisation: hue = direction, saturation = magnitude (white = none), colour wheel legend with the scale in px |
| `.field.npy` | raw field, NumPy 1.0, little-endian float32, shape `(H, W, 2)`, C order; `[y,x,0]=dx`, `[y,x,1]=dy` in full-resolution pixels; `processed(x,y) = original(x+dx, y+dy)` (edge-clamped). Load with `numpy.load`. |
| `.compare.png` | original \| processed \| displacement, each labelled |
| `.json` | sidecar: label, algorithm version, app version, timestamp (UTC), source file, frame, window frames, all parameters (window N, reference method, iterations, strength, ROI, interpolation, ...), mean/max displacement, processing time, file list, field format |

Existing files are never overwritten (a `-2`, `-3` ... suffix is used). Every export and processed video is also logged in `<video folder>/.framestep/dewarp/<video file>.json` (run records with algorithm version, parameters, ROI, frame range, source file, outputs, timestamp).

## Processed video copy

*Save processed video copy* renders the selected range (or the whole video) as a **new** file `<name>.dewarp-experimental.<ext>`, by default in the export folder (`.framestep/exports`; option: next to the original). H.264 (libx264, CRF 14 by default, yuv420p, BT.709 tags) in MP4 - or MKV when the source audio cannot be copied into MP4 (Vorbis, Opus, ...) - or lossless FFV1 (MKV). `libx264` and `ffv1` exist in both the Debian FFmpeg 7.1 used on Linux and the BtbN GPL FFmpeg 9.1 shipped for Windows. The audio stream is copied unchanged (the packets of the selected range, re-based to 0). Container metadata: `title` = "FrameStep experimental geometric dewarp - processed, not original", `comment` = source, frames and parameters. A small label ("FrameStep experimental dewarp - processed copy, not original") is burned into the bottom-right corner by default (option).

**The source file is only read.** The output path comes from `dewarp::pathguard::reserve_output`, which (a) canonicalises the source and the target folder (relative paths, `..`, symlinks, verbatim `\\?\` prefixes), (b) treats equal canonical paths, case-insensitively equal paths (Windows/macOS file systems) and - on Unix - the same device+inode (hard links) as "the source", (c) refuses to touch anything that already exists (including dangling symlinks) and picks `-2`, `-3`, ... instead, and (d) creates the file with `create_new`, so even a race cannot truncate an existing file. Unit tests cover all of these; integration tests check the source's SHA-256 before and after.

## Measured results (0.1.5-dev.1, defaults, 12-core Linux box)

Synthetic ground truth (640x360 textured scene with an animal-like shape, 4 travelling-wave ripple components, amplitude up to 3 px, independent per frame; mean of 3 target frames, 24 px border excluded):

| | raw rippled frame | corrected (nearest) | corrected (bilinear) |
|---|---|---|---|
| PSNR vs ground truth | 21.40 dB | 26.92 dB | 27.73 dB |
| SSIM | 0.585 | 0.838 | 0.852 |
| endpoint error of the field vs the true inverse field | 2.22 px (zero field) | 0.97 px | 0.97 px |

No structure added: strong-edge pixels more than 3 px from any ground-truth edge 1.86 % (raw) -> 0.00 % (corrected); a bright object present in one *other* window frame does not appear in the output (0 pixels); with nearest interpolation 0 output pixels have a value that does not occur in the source frame (also with garbage neighbour frames); a static, un-rippled input comes out bit-identical (max |d| 0.004 px); a synthetic object swimming 4 px/frame is displaced 8.07 px without the moving-object protection and 0.00 px with it.

Real footage has no ground truth; `examples/dewarp_eval.rs` reports proxies (consecutive-frame difference, flow magnitude, sharpness of the temporal mean of the corrected vs raw frames). With the defaults the effect on all tested clips is **nil within +-2 %** (the moving-object protection fades the correction where the content moves, and the global shift is not applied); see the release report for the table. Without the protection some clips got visibly worse (a large swimming fish dragged along, sharpness of the mean -24 %), which is why it is on by default. Honest conclusion: the method demonstrably removes simulated ripple, but none of the five test clips contains clean, dominant, time-zero-mean ripple over a quasi-static scene, so no real-footage improvement could be demonstrated.

## Limitations

* Content that changes abruptly without moving (on-screen counters, flicker, glint) is not geometric motion and can be smeared by the warp.

* It can only correct what the window can show: with a window that is too short, ripple that is correlated over time leaves residual distortion (the reference inherits it); with one that is too long, the animal moves within the window (the protection fades the correction there - which also means *no* correction on a fast-moving animal).
* Large camera motion/pans, rolling shutter, and strongly textureless water make the flow unreliable; the displacement bound and smoothness keep the result safe, but the benefit is then small or zero. See the real-footage results below.
* Quality measured only against synthetic ground truth; there is no ground truth for real footage.
* ~1.1 s per frame at 1080p and ~1.3 s at 4K on 12 cores (N = 15, 2 iterations, 640 px estimation size); cost grows linearly with N and with iterations.
* Sun glint is not handled (out of scope; no glare option is provided).
* Lucky-region selection is not implemented.

## References

* Y. Tian, S. G. Narasimhan, "Seeing through water: image restoration using model-based tracking", ICCV 2009 / IJCV 2012.
* O. Oreifej, G. Shu, T. Pace, M. Shah, "A two-stage reconstruction approach for seeing through water", CVPR 2011.
* B. K. P. Horn, B. G. Schunck, "Determining optical flow", Artificial Intelligence 1981; T. Brox et al., "High accuracy optical flow estimation based on a theory for warping", ECCV 2004 (warping scheme).

## Tests

`tests/wp2_dewarp_synth.rs` (synthetic ripple ground truth: PSNR/SSIM/EPE, no-added-structure, provenance, static input, bounds, ROI, moving object, cancel), `tests/wp2_dewarp_video.rs` (worker, cache, processed video copy, lossless round trip, cancel), unit tests in `src/dewarp/` (path guard, .npy header, dates). `examples/dewarp_eval.rs` produces the real-footage proxy metrics and comparison images.
