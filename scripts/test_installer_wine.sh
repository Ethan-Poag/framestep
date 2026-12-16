#!/bin/bash
# Install, launch and uninstall the installer under wine and verify files, shortcuts, registry and that user data survives.
# Usage: scripts/test_installer_wine.sh [Setup.exe]
set -uo pipefail
cd "$(dirname "$0")/.."
setup="$(realpath "${1:-dist/FrameStep-Setup-v$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1).exe}")"
export WINEDEBUG=-all WINEPREFIX="${WINEPREFIX:-/work/.wine}"
user="$(ls "$WINEPREFIX/drive_c/users" | grep -v -E '^(Public|crossover)$' | head -1)"
home="$WINEPREFIX/drive_c/users/$user"
inst="$home/AppData/Local/Programs/FrameStep"
fail=0
ok()   { echo "  PASS: $*"; }
bad()  { echo "  FAIL: $*"; fail=1; }
run()  { xvfb-run -a wine "$@" >/dev/null 2>&1; }

echo "== user data that must survive (dummy project + export + settings)"
data=/tmp/fs_installer_data; rm -rf "$data"; mkdir -p "$data/.framestep/shots" "$data/.framestep/exports"
echo '{}' > "$data/.framestep/shots/a.json"; echo png > "$data/.framestep/exports/a.png"; echo vid > "$data/clip.mp4"
mkdir -p "$home/AppData/Roaming/FrameStep"; echo '{"show_welcome": false}' > "$home/AppData/Roaming/FrameStep/settings.json"
rm -rf "$inst"; rm -f "$home/Desktop/FrameStep.lnk"

echo "== install (silent, per user)"
run "$setup" /S; sleep 3
for i in $(seq 1 30); do [ -f "$inst/uninstall.exe" ] && break; sleep 1; done
[ -f "$inst/framestep.exe" ] && ok "framestep.exe in $inst" || bad "framestep.exe missing"
n=$(ls "$inst"/*.dll 2>/dev/null | wc -l); [ "$n" -ge 7 ] && ok "$n FFmpeg DLLs installed" || bad "DLLs missing ($n)"
[ -f "$inst/uninstall.exe" ] && ok "uninstall.exe" || bad "uninstall.exe missing"
[ -f "$inst/LICENSE.txt" ] && [ -f "$inst/licenses/THIRD_PARTY_FFMPEG.txt" ] && [ -f "$inst/licenses/THIRD_PARTY_LICENSE_TEXTS.txt" ] && ok "LICENSE.txt and licenses\\ installed" || bad "license files missing"
ls "$home/Desktop/FrameStep.lnk" >/dev/null 2>&1 && ok "desktop shortcut" || bad "desktop shortcut missing"
sm="$(find "$home" -iname 'FrameStep.lnk' -path '*Programs*' 2>/dev/null | head -1)"; [ -n "$sm" ] && ok "Start Menu shortcut ($sm)" || bad "Start Menu shortcut missing"
reg="$(xvfb-run -a wine reg query 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\FrameStep' 2>/dev/null | tr -d '\r')"
echo "$reg" | grep -q "DisplayName.*FrameStep" && ok "Add/Remove Programs entry (HKCU)" || bad "uninstall registry entry missing"
echo "$reg" | grep -q "DisplayVersion.*$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" && ok "DisplayVersion recorded" || bad "DisplayVersion"
echo "$reg" | grep -q "UninstallString" && ok "UninstallString recorded" || bad "UninstallString"
v="$(xvfb-run -a wine "$inst/framestep.exe" --version 2>/dev/null | tr -d '\r')"; echo "  installed exe says: $v"; echo "$v" | grep -q "^framestep " && ok "installed exe runs" || bad "installed exe does not run"

echo "== reinstall over the existing version (update path keeps a backup)"
run "$setup" /S; sleep 3; for i in $(seq 1 20); do sleep 1; done
[ -f "$inst/previous/framestep.exe" ] && ok "previous version backed up in previous\\" || bad "no backup of the previous version"

echo "== uninstall (silent)"
run "$inst/uninstall.exe" /S
for i in $(seq 1 40); do [ -f "$inst/framestep.exe" ] || break; sleep 1; done
sleep 2
[ -f "$inst/framestep.exe" ] && bad "framestep.exe still installed" || ok "program files removed"
ls "$inst"/*.dll >/dev/null 2>&1 && bad "DLLs left" || ok "DLLs removed"
ls "$home/Desktop/FrameStep.lnk" >/dev/null 2>&1 && bad "desktop shortcut left" || ok "desktop shortcut removed"
[ -z "$(find "$home" -iname 'FrameStep.lnk' -path '*Programs*' 2>/dev/null | head -1)" ] && ok "Start Menu shortcut removed" || bad "Start Menu shortcut left"
xvfb-run -a wine reg query 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\FrameStep' >/dev/null 2>&1 && bad "registry entry left" || ok "registry entry removed"
[ -f "$data/.framestep/shots/a.json" ] && [ -f "$data/.framestep/exports/a.png" ] && [ -f "$data/clip.mp4" ] && ok ".framestep project data, exports and videos survive" || bad "USER DATA WAS DELETED"
[ ! -d "$inst/licenses" ] && ok "license folder removed with the program" || bad "licenses left"
[ -f "$home/AppData/Roaming/FrameStep/settings.json" ] && ok "settings kept" || bad "settings deleted"
echo; [ $fail = 0 ] && echo "INSTALLER TEST PASSED" || { echo "INSTALLER TEST FAILED"; exit 1; }
