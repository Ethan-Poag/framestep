#!/bin/bash
# Install NSIS (makensis) into a user-local prefix (no root needed): downloads the Debian packages and unpacks them.
# Usage: scripts/fetch_nsis.sh [prefix]   (default $HOME/tools/nsis)
set -euo pipefail
prefix="${1:-$HOME/tools/nsis}"
ver="3.11-1"
base="https://deb.debian.org/debian/pool/main/n/nsis"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
mkdir -p "$prefix"
for f in "nsis_${ver}_amd64.deb" "nsis-common_${ver}_all.deb"; do
  curl -fsSL -o "$tmp/$f" "$base/$f"
  dpkg -x "$tmp/$f" "$prefix"
done
echo "makensis: $prefix/usr/bin/makensis   (NSISDIR=$prefix/usr/share/nsis)"
"$prefix/usr/bin/makensis" -VERSION
