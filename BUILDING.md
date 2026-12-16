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
