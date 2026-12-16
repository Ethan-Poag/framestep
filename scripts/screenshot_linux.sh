#!/bin/bash
# Run the Linux app under xvfb with a video, wait, and capture the virtual screen to a PNG.
# Usage: scripts/screenshot_linux.sh <video> <out.png> [wait-seconds] [extra-args]
set -euo pipefail
video="$1"; out="$2"; wait="${3:-6}"
cd "$(dirname "$0")/.."
mkdir -p "$(dirname "$out")"
xvfb-run -a -s "-screen 0 1440x900x24" bash -c '
  target/release/framestep ${4:+--frame $4} "$1" >/tmp/framestep_xvfb.log 2>&1 &
  pid=$!
  sleep "$2"
  if ! kill -0 $pid 2>/dev/null; then echo "APP DIED"; cat /tmp/framestep_xvfb.log; exit 1; fi
  ffmpeg -v error -y -f x11grab -video_size 1440x900 -i "$DISPLAY" -frames:v 1 "$3"
  echo "app still alive after ${2}s: yes"
  kill $pid; wait $pid 2>/dev/null || true
' _ "$video" "$wait" "$out" "${4:-}"
