# Building FrameStep

Build environment: container `framestep-dev` on the homeserver (compose file `/srv/framestep/docker-compose.yml`).

## Linux (native)

```
cargo build --release
```

Uses Debian 13 FFmpeg 7.1 dev libraries.

## Windows (cross-compile, x86_64-pc-windows-gnu)

```
framestep-win-build build --release
framestep-win-bundle            # copies the FFmpeg 9.1 DLLs next to the .exe
```

Output: `target/x86_64-pc-windows-gnu/release/<name>.exe`. Ship the .exe together with the DLLs.

Smoke test under wine (virtual display): `framestep-win-run target/x86_64-pc-windows-gnu/release/<name>.exe`.

The Windows FFmpeg libraries (BtbN win64 shared build, FFmpeg 9.1) are in `/opt/ffmpeg-win64`.
`framestep-win-build` points ffmpeg-sys-next at them and applies a small clang header shim
that works around a bindgen error with ffmpeg-sys-next 9.x and MinGW.

## Running / testing

```
target/release/framestep [--frame N] [video-file | folder]
scripts/make_testdata.sh                  # generate test videos into testdata/ (git-ignored)
cargo test --release                      # unit + headless frame-accuracy tests (see docs/M1_VERIFICATION.md)
scripts/screenshot_linux.sh testdata/cfr30_gop12_bframes.mp4 artifacts/screenshots/x.png 6 50
# real-GUI scenarios (XTest input injection under Xvfb; works for the Windows exe under wine too):
scripts/gui_run.sh linux scripts/gui/m2_capture.txt --frame 100 /tmp/some/video.mp4
scripts/screenshot_wine.sh  testdata/cfr30_gop12_bframes.mp4 artifacts/screenshots/y.png 15 50
```

Linux builds need the ALSA dev package (`libasound2-dev`) for audio output via cpal.

## Command line, icon, desktop file

```
framestep --help | -h        usage (exit 0)          framestep --version | -V    "framestep 0.1.0"
framestep [--frame N] [video-or-folder]               unknown -options: error + usage, exit code 2
```
On Windows `framestep.exe` is a GUI-subsystem program; `--help`/`--version`/errors attach to the parent console (cmd/PowerShell)
and write there (nothing is shown when started by double-click, which is fine). The prompt may return before the text is printed.

* Icon sources: `assets/icons/framestep.svg`, `framestep-{48,128,256}.png`, `framestep.ico` - all generated from one shape list by
  `cargo run --release --example make_icon` (no external tools).
  **Since the pygmy killer whale artwork became the app icon**, the PNGs and `framestep.ico` (16, 24, 32, 48, 64, 128, 256 px,
  PNG-compressed; 16, 24 and 32 px use a tighter crop with thicker lines; transparent rounded corners) are made from that artwork, and `framestep.svg` is the unused old vector.
  `make_icon` still draws the old whale-tail icon and refuses to run unless `--restore-old-whale-tail` is passed. The window icon is embedded in the binary (`with_icon`).
* Windows .exe icon + version info: `build.rs` compiles `assets/windows/framestep.rc` with `embed-resource` **only when the target is Windows**
  (uses MinGW `x86_64-w64-mingw32-windres`, already part of `framestep-win-build`'s toolchain). **Linux builds need no extra system packages for this.**
* `assets/framestep.desktop` is a sample launcher: copy to `~/.local/share/applications/`, install the PNGs under
  `~/.local/share/icons/hicolor/<size>x<size>/apps/framestep.png`, and put `framestep` on PATH.

## Windows installer and release assets
`scripts/fetch_nsis.sh` (once, no root), then `scripts/build_installer.sh` produces `dist/FrameStep-Setup-v<ver>.exe`, `dist/FrameStep-Windows-v<ver>.zip` and their `.sha256` files. See docs/UPDATES.md for the update mechanism and the release process.
