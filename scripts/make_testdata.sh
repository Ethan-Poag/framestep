#!/bin/bash
# Generate test videos with a burned-in frame counter into testdata/ (gitignored).
# Usage: scripts/make_testdata.sh [outdir]
set -euo pipefail
out="${1:-$(dirname "$0")/../testdata}"
mkdir -p "$out"
FONT=/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf
SIZE=480x270
DUR=6

# $1 = output file, $2 = fps (rational ok), $3.. = encoder args
gen() {
  local file="$1" fps="$2"; shift 2
  [ -e "$out/$file" ] && return 0
  echo "generating $file"
  ffmpeg -hide_banner -loglevel error -y \
    -f lavfi -i "testsrc2=size=$SIZE:rate=$fps:duration=$DUR" \
    -f lavfi -i "sine=frequency=440:sample_rate=48000:duration=$DUR" \
    -vf "drawtext=fontfile=$FONT:text='%{frame_num}':start_number=0:x=(w-tw)/2:y=h-th-12:fontsize=64:fontcolor=white:box=1:boxcolor=black@0.8:boxborderw=8,format=yuv420p" \
    -shortest "$@" "$out/$file"
}

# 30 fps, short GOP (12) with B-frames: many GOP boundaries
gen cfr30_gop12_bframes.mp4 30 -c:v libx264 -preset fast -g 12 -bf 2 -c:a aac
# 29.97 fps (30000/1001), GOP 30, open GOP, 3 B-frames
gen ntsc2997_opengop.mp4 30000/1001 -c:v libx264 -preset fast -g 30 -bf 3 -x264-params open-gop=1 -c:a aac
# 30 fps, one GOP of 250 (x264 default) -> backward stepping decodes a long GOP
gen cfr30_longgop.mp4 30 -c:v libx264 -preset fast -g 250 -bf 2 -c:a aac
# Matroska + HEVC
gen cfr25_hevc.mkv 25 -c:v libx265 -preset fast -x265-params keyint=20:bframes=3:log-level=error -c:a libopus
# WebM + VP9
gen cfr24_vp9.webm 24 -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 15 -c:a libopus
# AVI + MPEG-4 part 2 with B-frames
gen cfr30_mpeg4.avi 30 -c:v mpeg4 -q:v 3 -g 15 -bf 2 -c:a libvorbis -strict -2 2>/dev/null || true

# Variable frame rate: counter shows the ORIGINAL frame number, some frames dropped
if [ ! -e "$out/vfr_gaps.mkv" ]; then
  echo "generating vfr_gaps.mkv"
  ffmpeg -hide_banner -loglevel error -y \
    -f lavfi -i "testsrc2=size=$SIZE:rate=30:duration=$DUR" \
    -f lavfi -i "sine=frequency=660:sample_rate=48000:duration=$DUR" \
    -vf "drawtext=fontfile=$FONT:text='%{frame_num}':start_number=0:x=(w-tw)/2:y=h-th-12:fontsize=64:fontcolor=white:box=1:boxcolor=black@0.8:boxborderw=8,select='not(between(n\,40\,70))*not(between(n\,100\,104))*gt(mod(n\,5)\,0)',format=yuv420p" \
    -fps_mode vfr -shortest -c:v libx264 -preset fast -g 20 -bf 2 -c:a aac "$out/vfr_gaps.mkv"
fi
ls -la "$out"
