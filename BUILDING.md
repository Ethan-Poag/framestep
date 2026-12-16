# Building FrameStep

Build environment: container  on the homeserver (compose file ).

## Linux (native)



Uses Debian 13 FFmpeg 7.1 dev libraries.

## Windows (cross-compile, x86_64-pc-windows-gnu)



Output: . Ship the .exe together with the DLLs.

Smoke test under wine (virtual display): .

ffmpeg-sys-next 9.x needs FFmpeg 9 headers for the Windows build; they are in .
