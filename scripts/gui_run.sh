#!/bin/bash
# Run the real GUI (Linux binary, or the Windows exe under wine) on a virtual display and drive it
# with scripts/xinject.py.  Usage: scripts/gui_run.sh <linux|wine> <steps-file> <app args...>
set -euo pipefail
plat="$1"; steps="$2"; shift 2
cd "$(dirname "$0")/.."
export WINEDEBUG=-all WINEPREFIX="${WINEPREFIX:-/work/.wine}"
if [ "$plat" = wine ]; then cmd=(wine target/x86_64-pc-windows-gnu/release/framestep.exe); else cmd=(target/release/framestep); fi
exec xvfb-run -a -s "-screen 0 1440x900x24" python3 -I scripts/xinject.py "$steps" -- "${cmd[@]}" "$@"
