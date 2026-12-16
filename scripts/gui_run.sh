#!/bin/bash
# Run the real GUI (Linux binary, or the Windows exe under wine) on a virtual display and drive it
# with scripts/xinject.py.  Usage: scripts/gui_run.sh <linux|wine> <steps-file> <app args...>
set -euo pipefail
plat="$1"; steps="$2"; shift 2
cd "$(dirname "$0")/.."
# fresh settings per run unless the caller pins FRAMESTEP_CONFIG_DIR (to test persistence)
export FRAMESTEP_CONFIG_DIR="${FRAMESTEP_CONFIG_DIR:-$(mktemp -d /tmp/fs_cfg.XXXXXX)}"
# the welcome dialog and the stay-on-view default would get in the way of the older scripted scenarios
if [ ! -e "$FRAMESTEP_CONFIG_DIR/settings.json" ]; then mkdir -p "$FRAMESTEP_CONFIG_DIR"; echo '{"show_welcome": false, "after_capture": "OpenScreenshot"}' > "$FRAMESTEP_CONFIG_DIR/settings.json"; fi
export WINEDEBUG=-all WINEPREFIX="${WINEPREFIX:-/work/.wine}"
if [ "$plat" = wine ]; then cmd=(wine target/x86_64-pc-windows-gnu/release/framestep.exe); else cmd=(target/release/framestep); fi
exec xvfb-run -a -s "-screen 0 ${FS_SCREEN:-1440x900x24}" python3 -I scripts/xinject.py "$steps" -- "${cmd[@]}" "$@"
