#!/bin/bash
# Installs (or updates) KeePassXC Launcher without compiling.
# It uses the release in ./release if present, otherwise it downloads the latest GitHub release.
# Usage: bash install.sh [destination folder, default ~/Applications]
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
DEST="${1:-$HOME/Applications}"
NAME="KeePassXC Launcher"
ZIPNAME="KeePassXC-Launcher.zip"
APP="${DEST%/}/$NAME.app"
BASE="https://github.com/rdargenz/KeePassXC-Launcher/releases/latest/download"
[ "$(uname -s)" = "Darwin" ] || { echo "macOS is required."; exit 1; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
if [ -f "$HERE/release/latest.json" ] && [ -f "$HERE/release/$ZIPNAME" ]; then
  SRC="$HERE/release"
else
  echo "Downloading the latest release from GitHub..."
  curl -fsSL "$BASE/latest.json" -o "$TMP/latest.json" && curl -fsSL "$BASE/$ZIPNAME" -o "$TMP/$ZIPNAME" \
    || { echo "ERROR: download failed."; exit 1; }
  SRC="$TMP"
fi

VERSION="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$SRC/latest.json")"
WANT="$(sed -n 's/.*"sha256": *"\([^"]*\)".*/\1/p' "$SRC/latest.json")"
GOT="$(shasum -a 256 "$SRC/$ZIPNAME" | cut -d' ' -f1)"
[ "$GOT" = "$WANT" ] || { echo "ERROR: the zip does not match latest.json (modified or only partly synced). Installation cancelled."; exit 1; }
echo "Release: $VERSION  OK"

mkdir "$TMP/x"
ditto -x -k "$SRC/$ZIPNAME" "$TMP/x"
[ -x "$TMP/x/$NAME.app/Contents/MacOS/keepassxc-launcher" ] || { echo "ERROR: the zip does not contain the app."; exit 1; }

# quits the running app
pkill -f "$NAME.app/Contents/MacOS/keepassxc-launcher" >/dev/null 2>&1 || true
sleep 1

mkdir -p "$DEST"
rm -rf "$APP"
mv "$TMP/x/$NAME.app" "$APP"
xattr -cr "$APP" 2>/dev/null || true
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$APP" >/dev/null 2>&1 || true
if [ ! -d "/Applications/KeePassXC.app" ] && [ ! -d "$HOME/Applications/KeePassXC.app" ]; then
  echo "Warning: KeePassXC not found in Applications. Install it from keepassxc.org."
fi
echo "Installed: $APP ($VERSION)"
open "$APP"
