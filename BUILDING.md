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
