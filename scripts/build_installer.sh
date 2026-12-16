#!/bin/bash
# Build the Windows release assets in dist/:
#   FrameStep-Setup-v<ver>.exe (+ .sha256)      NSIS installer (per-user, no admin) - the main asset (what the updater downloads)
#   FrameStep-Setup.exe (+ .sha256)             identical copy under a stable name for the website's "latest" download link
#   FrameStep-Windows-v<ver>.zip (+ .sha256)    portable zip (framestep.exe + FFmpeg DLLs)
# Needs: framestep-win-build / framestep-win-bundle, and makensis (scripts/fetch_nsis.sh installs it user-locally).
set -euo pipefail
cd "$(dirname "$0")/.."
ver="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
numver="${ver%%[-+]*}"      # numeric part for the Windows version resource (0.1.5-dev.1 -> 0.1.5)
case "$ver" in *-*) prerelease=1 ;; *) prerelease=0 ;; esac
NSIS_HOME="${NSIS_HOME:-$HOME/tools/nsis/usr}"
export NSISDIR="${NSISDIR:-$NSIS_HOME/share/nsis}"
MAKENSIS="${MAKENSIS:-$(command -v makensis || echo "$NSIS_HOME/bin/makensis")}"
[ -x "$MAKENSIS" ] || { echo "makensis not found: run scripts/fetch_nsis.sh first"; exit 1; }

framestep-win-build build --release
framestep-win-bundle
rel=target/x86_64-pc-windows-gnu/release
rm -rf dist/stage && mkdir -p dist/stage
cp "$rel/framestep.exe" "$rel"/*.dll dist/stage/
# licence texts and third-party notices (MIT licence of FrameStep, FFmpeg GPL build notice, Rust crates)
python3 -I scripts/gen_third_party.py >/dev/null
mkdir -p dist/stage/licenses && cp licenses/* dist/stage/licenses/
cp LICENSE dist/stage/LICENSE.txt

out="dist/FrameStep-Setup-v${ver}.exe"
( cd installer && "$MAKENSIS" -V2 -DVERSION="$ver" -DVERSION_NUM="${numver}.0" -DSTAGE="../dist/stage" -DOUTFILE="../$out" framestep.nsi )

# stable, unversioned name for the website's "latest download" button (identical copy of the installer)
# (pre-releases such as 0.1.5-dev.1 never replace the stable "latest" copy)
if [ "$prerelease" = 0 ]; then cp "$out" dist/FrameStep-Setup.exe; fi

zipname="FrameStep-Windows-v${ver}.zip"
rm -rf "dist/zip" && mkdir -p "dist/zip/FrameStep"
cp -r dist/stage/* "dist/zip/FrameStep/"
cat > dist/zip/FrameStep/README.txt <<TXT
FrameStep ${ver} (portable)
Unzip this folder anywhere and double-click framestep.exe. Keep the .dll files next to it.
For a normal installation use FrameStep-Setup-v${ver}.exe instead.
License: MIT (LICENSE.txt). Third-party notices (FFmpeg, Rust libraries): the licenses folder.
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
( cd dist && sha256sum "FrameStep-Setup-v${ver}.exe" > "FrameStep-Setup-v${ver}.exe.sha256" && { [ "$prerelease" = 1 ] || sha256sum "FrameStep-Setup.exe" > "FrameStep-Setup.exe.sha256"; } && sha256sum "$zipname" > "$zipname.sha256" )
echo
ls -la dist/*.exe dist/*.zip dist/*.sha256
if [ "$prerelease" = 0 ]; then cmp dist/FrameStep-Setup.exe "dist/FrameStep-Setup-v${ver}.exe" && echo "FrameStep-Setup.exe is identical to the versioned installer"; fi
cat "dist/FrameStep-Setup-v${ver}.exe.sha256" "dist/$zipname.sha256"
