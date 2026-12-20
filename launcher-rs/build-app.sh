#!/bin/bash
# Builds KeePassXC Launcher, installs it in ~/Applications (always) and publishes the release for updates.
# Usage: bash build-app.sh               build, install, publish to ../release, reopen the app if it was running
#        bash build-app.sh --no-install  build and publish only
#        bash build-app.sh --no-publish  build and install without publishing
# Version: the "version" field in Cargo.toml (raise it to distribute an update); notes: first section of CHANGELOG.md.
set -eu
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
# keep the build machine paths (home folder, project folder) out of the binary: they end up in panic messages
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$HOME/.rustup=/rustup --remap-path-prefix=$PWD=/src --remap-path-prefix=$HOME=/home"
INSTALL=1; PUBLISH=1
for a in "$@"; do
  case "$a" in
    --no-install) INSTALL=0 ;;
    --no-publish) PUBLISH=0 ;;
    --install) ;;   # compatibility: installing is already the default
    *) echo "Unknown option: $a"; exit 2 ;;
  esac
done
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
BUILD="$(date +%Y%m%d%H%M)"
NAME="KeePassXC Launcher"
echo "== $NAME $VERSION (build $BUILD)"

# --- release signing key (private one outside any synced folder, public one embedded in the app) ---
KEY="${KPXL_SIGN_KEY:-$HOME/.config/keepassxc-launcher/release.key}"
cargo build --release --quiet --bin kpxl-sign
SIGN=target/release/kpxl-sign
if [ ! -f release.pub ] && [ ! -f "$KEY" ]; then
  "$SIGN" keygen "$KEY" release.pub
  echo "WARNING: keep a safe copy of $KEY (outside any synced folder). Without it, future updates will not be accepted by the installed apps."
fi
[ -f "$KEY" ] || { echo "ERROR: the private key $KEY is missing: I cannot sign the releases."; exit 1; }
[ -f release.pub ] || "$SIGN" pubkey "$KEY" > release.pub
[ "$("$SIGN" pubkey "$KEY")" = "$(tr -d '[:space:]' < release.pub)" ] || { echo "ERROR: release.pub does not match $KEY."; exit 1; }

cargo test --release --quiet -- --test-threads=1   # the tests change HOME: one at a time
cargo build --release
# universal binary (Apple Silicon + Intel): the updater installs this zip on any Mac
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null 2>&1 || true
for T in aarch64-apple-darwin x86_64-apple-darwin; do cargo build --release --quiet --target "$T"; done
mkdir -p target/universal
lipo -create -output target/universal/keepassxc-launcher target/aarch64-apple-darwin/release/keepassxc-launcher target/x86_64-apple-darwin/release/keepassxc-launcher

APP="dist/$NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/universal/keepassxc-launcher "$APP/Contents/MacOS/keepassxc-launcher"
cat > "$APP/Contents/Info.plist" <<PL
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>keepassxc-launcher</string>
  <key>CFBundleIdentifier</key><string>io.github.rdargenz.keepassxc-launcher</string>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>$NAME</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppleEventsUsageDescription</key><string>Needed to open KeePassXC and to move files to the Trash through the Finder.</string>
</dict>
</plist>
PL
IB="$(mktemp -d)"; mkdir "$IB/AppIcon.iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s ../AppIcon.png --out "$IB/AppIcon.iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) ../AppIcon.png --out "$IB/AppIcon.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$IB/AppIcon.iconset" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$IB"
plutil -lint "$APP/Contents/Info.plist" >/dev/null
codesign --force --sign - "$APP" >/dev/null 2>&1 || true
[ "$(lipo -archs "$APP/Contents/MacOS/keepassxc-launcher" | tr " " "\n" | sort | tr "\n" " ")" = "arm64 x86_64 " ] || { echo "ERROR: the binary is not universal"; exit 1; }
[ "$("$APP/Contents/MacOS/keepassxc-launcher" --version)" = "$VERSION" ] || { echo "ERROR: the binary does not report version $VERSION"; exit 1; }
echo "Created: $PWD/$APP"

# --- publication for the update check ---
if [ $PUBLISH = 1 ]; then
  REL="../release"
  mkdir -p "$REL"
  ZIP="$REL/KeePassXC-Launcher.zip"
  rm -f "$ZIP.tmp"
  ditto -c -k --keepParent "$APP" "$ZIP.tmp"
  SHA="$(shasum -a 256 "$ZIP.tmp" | cut -d' ' -f1)"
  SIG="$("$SIGN" sign "$KEY" "$VERSION" "$SHA")"
  NOTES="$(awk '/^## /{n++; next} n==1 && /^- /{sub(/^- /,""); printf "%s%s", sep, $0; sep="; "}' CHANGELOG.md)"
  mv "$ZIP.tmp" "$ZIP"
  python3 - "$REL/latest.json" "$VERSION" "$BUILD" "$SHA" "$NOTES" "$SIG" <<'PY'
import json, sys, datetime
path, version, build, sha, notes, sig = sys.argv[1:]
json.dump({"version": version, "build": build, "sha256": sha, "signature": sig, "notes": notes,
           "date": datetime.date.today().isoformat(), "file": "KeePassXC-Launcher.zip"},
          open(path + ".tmp", "w"), ensure_ascii=False, indent=2)
import os; os.replace(path + ".tmp", path)
PY
  echo "Published: $(cd "$REL" && pwd)/latest.json ($VERSION)"
fi

# --- installation (always, unless --no-install) ---
if [ $INSTALL = 1 ]; then
  DEST="$HOME/Applications/$NAME.app"
  WAS_RUNNING=0
  if pgrep -f "$NAME.app/Contents/MacOS/keepassxc-launcher" >/dev/null; then
    WAS_RUNNING=1
    pkill -f "$NAME.app/Contents/MacOS/keepassxc-launcher" || true
    for _ in 1 2 3 4 5 6 7 8 9 10; do pgrep -f "$NAME.app/Contents/MacOS/keepassxc-launcher" >/dev/null || break; sleep 0.3; done
  fi
  mkdir -p "$HOME/Applications"; rm -rf "$DEST"; cp -R "$APP" "$DEST"
  xattr -cr "$DEST" 2>/dev/null || true
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DEST" >/dev/null 2>&1 || true
  echo "Installed: $DEST ($VERSION)"
  if [ $WAS_RUNNING = 1 ]; then open "$DEST"; echo "Reopened."; fi
fi
