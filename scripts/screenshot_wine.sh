#!/bin/bash
# Smoke-test the Windows build under wine on a virtual display and capture a screenshot.
# Usage: scripts/screenshot_wine.sh <video> <out.png> [wait-seconds] [start-frame]
set -euo pipefail
video="$(realpath "$1")"; out="$(realpath -m "$2")"; wait="${3:-12}"; frame="${4:-}"
cd "$(dirname "$0")/.."
exe=target/x86_64-pc-windows-gnu/release/framestep.exe
mkdir -p "$(dirname "$out")"
export WINEDEBUG=-all WINEPREFIX="${WINEPREFIX:-/work/.wine}"
xvfb-run -a -s "-screen 0 1440x900x24" bash -c '
  wine "$1" ${5:+--frame $5} "Z:$2" >/tmp/framestep_wine.log 2>&1 &
  pid=$!
  sleep "$3"
  if ! kill -0 $pid 2>/dev/null; then echo "APP DIED"; cat /tmp/framestep_wine.log; exit 1; fi
  ffmpeg -v error -y -f x11grab -video_size 1440x900 -i "$DISPLAY" -frames:v 1 "$4"
  echo "wine app still alive after ${3}s: yes"
  kill $pid 2>/dev/null; wait $pid 2>/dev/null || true
  wineserver -k 2>/dev/null || true
' _ "$exe" "$video" "$wait" "$out" "$frame"
