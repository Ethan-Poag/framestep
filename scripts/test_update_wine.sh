#!/bin/bash
# End-to-end test of the Windows updater under wine with a fake local release feed:
# framestep.exe pretends to be 0.1.2-test, finds "v0.1.3", downloads the real installer (sha256-verified), runs it silently,
# closes, and the installer installs 0.1.3 and starts it. Screenshots go to artifacts/screenshots/v013_update_*.png
set -uo pipefail
cd "$(dirname "$0")/.."
ver="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
setup="dist/FrameStep-Setup-v$ver.exe"; sha="$setup.sha256"
[ -f "$setup" ] || { echo "build the installer first (scripts/build_installer.sh)"; exit 1; }
export WINEDEBUG=-all WINEPREFIX="${WINEPREFIX:-/work/.wine}"
user="$(ls "$WINEPREFIX/drive_c/users" | grep -v -E '^(Public|crossover)$' | head -1)"
inst="$WINEPREFIX/drive_c/users/$user/AppData/Local/Programs/FrameStep"
tmpdl="$WINEPREFIX/drive_c/users/$user/AppData/Local/Temp/FrameStep-update"
rm -rf "$inst" "$tmpdl"

feed=/tmp/fs_feed; rm -rf $feed; mkdir -p $feed
cp "$setup" "$sha" $feed/
port=$((20000 + RANDOM % 20000))
cat > $feed/latest <<JSON
{"tag_name":"v$ver","name":"FrameStep $ver","html_url":"http://127.0.0.1:$port/page",
 "body":"What's new in $ver\n\n- Crisp annotations: screenshots are enlarged by whole pixels only, annotations stay sharp\n- Free-ratio and fixed-size exports\n- Welcome guide and keyboard shortcut list\n- Arrow keys flip through screenshots\n- Screenshots no longer change your layout\n- Updates and a real installer",
 "assets":[{"name":"FrameStep-Setup-v$ver.exe","browser_download_url":"http://127.0.0.1:$port/FrameStep-Setup-v$ver.exe","size":$(stat -c %s "$setup")},
           {"name":"FrameStep-Setup-v$ver.exe.sha256","browser_download_url":"http://127.0.0.1:$port/FrameStep-Setup-v$ver.exe.sha256","size":100}]}
JSON
( cd $feed && exec python3 -m http.server $port --bind 127.0.0.1 >/tmp/fs_feed.log 2>&1 ) &
srv=$!
sleep 1
cfg=/tmp/cfg_update_wine; rm -rf $cfg; mkdir -p $cfg
echo '{"show_welcome": false, "last_update_check": 0}' > $cfg/settings.json
steps=${1:-scripts/gui/v013_update_wine.txt}
video="Z:/work/framestep/testdata/ntsc2997_opengop.mp4"
FRAMESTEP_UPDATE_FEED="http://127.0.0.1:$port/latest" FRAMESTEP_CURRENT_VERSION="0.1.2-test" FRAMESTEP_CONFIG_DIR=$cfg OUT=artifacts/screenshots/v013_update \
  xvfb-run -a -s "-screen 0 1440x900x24" bash -c '
    python3 -I scripts/xinject.py "'$steps'" -- env FRAMESTEP_UPDATE_FEED="$FRAMESTEP_UPDATE_FEED" FRAMESTEP_CURRENT_VERSION="$FRAMESTEP_CURRENT_VERSION" FRAMESTEP_CONFIG_DIR="$FRAMESTEP_CONFIG_DIR" wine target/x86_64-pc-windows-gnu/release/framestep.exe "'$video'"
    echo "--- after the updater:"
    ls -la "'"$inst"'" 2>&1 | head -20
    echo "installed version: $(wine "'"$inst"'/framestep.exe" --version 2>/dev/null | tr -d "\r")"
    echo "running processes of the installed app:"; ps -eo args | grep -i 'Programs.FrameStep.framestep' | grep -v grep | cut -c1-120 | head -3
  '
kill $srv 2>/dev/null
echo "--- feed server log:"; cat /tmp/fs_feed.log | grep -E "GET" | sed 's/^[^"]*"//' | head
wineserver -k 2>/dev/null
