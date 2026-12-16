#!/bin/bash
# Build the Windows release assets in dist/:
#   FrameStep-Setup-v<ver>.exe (+ .sha256)      NSIS installer (per-user, no admin) - the main asset
#   FrameStep-Windows-v<ver>.zip (+ .sha256)    portable zip (framestep.exe + FFmpeg DLLs)
# Needs: framestep-win-build / framestep-win-bundle, and makensis (scripts/fetch_nsis.sh installs it user-locally).
set -euo pipefail
cd "$(dirname "$0")/.."
ver="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
NSIS_HOME="${NSIS_HOME:-$HOME/tools/nsis/usr}"
export NSISDIR="${NSISDIR:-$NSIS_HOME/share/nsis}"
MAKENSIS="${MAKENSIS:-$(command -v makensis || echo "$NSIS_HOME/bin/makensis")}"
[ -x "$MAKENSIS" ] || { echo "makensis not found: run scripts/fetch_nsis.sh first"; exit 1; }

framestep-win-build build --release
framestep-win-bundle
rel=target/x86_64-pc-windows-gnu/release
rm -rf dist/stage && mkdir -p dist/stage
cp "$rel/framestep.exe" "$rel"/*.dll dist/stage/

out="dist/FrameStep-Setup-v${ver}.exe"
( cd installer && "$MAKENSIS" -V2 -DVERSION="$ver" -DSTAGE="../dist/stage" -DOUTFILE="../$out" framestep.nsi )

zipname="FrameStep-Windows-v${ver}.zip"
rm -rf "dist/zip" && mkdir -p "dist/zip/FrameStep"
cp dist/stage/* "dist/zip/FrameStep/"
cat > dist/zip/FrameStep/README.txt <<TXT
FrameStep ${ver} (portable)
Unzip this folder anywhere and double-click framestep.exe. Keep the .dll files next to it.
For a normal installation use FrameStep-Setup-v${ver}.exe instead.
TXT
rm -f "dist/$zipname"
( cd dist/zip && python3 -I - "$zipname" <<'PY'
import sys, zipfile, os
with zipfile.ZipFile("../" + sys.argv[1], "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for root, _, files in os.walk("FrameStep"):
        for f in sorted(files):
            z.write(os.path.join(root, f))
PY
)
( cd dist && sha256sum "FrameStep-Setup-v${ver}.exe" > "FrameStep-Setup-v${ver}.exe.sha256" && sha256sum "$zipname" > "$zipname.sha256" )
echo
ls -la dist/*.exe dist/*.zip dist/*.sha256
cat dist/*.sha256
