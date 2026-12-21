#!/bin/sh
# Builds "Gen Z.app" and "Gen Z.dmg" in dist/.
#   scripts/package.sh            build the app and the DMG
#   scripts/package.sh --install  also copy the app into /Applications
#
# What each step is:
# - A Mac app is a folder named *.app with a fixed layout: Contents/Info.plist (name,
#   version, icon), Contents/MacOS/<program>, Contents/Resources/<icon>.icns.
# - The program is "universal": one file holding both the Apple Silicon and the Intel
#   build (joined with `lipo`), so the DMG runs on any Mac.
# - It is signed with "Gen Z Signing", a self-made certificate kept in its own keychain
#   at ~/.genz-signing (never in the repo). The Keychain trusts an app by its signature,
#   and this one stays the same from version to version, so saved passwords keep working
#   after an update without macOS asking again. It isn't an Apple Developer identity, so
#   other Macs still warn the first time (see README). Without that keychain (someone
#   else building), it falls back to an "ad hoc" signature, which Apple Silicon needs.
# - The DMG is a compressed disk image holding the app and a shortcut to Applications,
#   so the person you share it with drags one onto the other.
set -eu

cd "$(dirname "$0")/.."
NAME="Gen Z"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
DIST=dist
APP="$DIST/$NAME.app"

echo "Building for Apple Silicon and Intel…"
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

echo "Assembling $APP…"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create \
  target/aarch64-apple-darwin/release/genz \
  target/x86_64-apple-darwin/release/genz \
  -output "$APP/Contents/MacOS/genz"

# The icon: every size macOS asks for, from the 1024 px master, packed into one .icns.
ICONSET="$DIST/AppIcon.iconset"
rm -rf "$ICONSET" && mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon/AppIcon.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) assets/icon/AppIcon.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$ICONSET"

# uBlock Origin Lite, the built-in ad blocker: its official Safari build from GitHub,
# pinned to one release and checked against that file's SHA-256, so a build always ships
# exactly this file. It's GPL-3.0 and ships unchanged as a separate program next to
# Gen Z (MIT). Gen Z itself downloads newer releases weekly (src/extensions.rs).
UBOL_VERSION=2026.1218.1630
UBOL_SHA256=9d61f8c101a7f51cdaf2935d579fa047b9467f030924703d5f561a75406fb5dd
UBOL_ZIP="$DIST/cache/ubol-$UBOL_VERSION.zip"
if [ ! -f "$UBOL_ZIP" ]; then
  echo "Downloading uBlock Origin Lite $UBOL_VERSION…"
  mkdir -p "$DIST/cache"
  curl -fsSL -o "$UBOL_ZIP.part" \
    "https://github.com/uBlockOrigin/uBOL-home/releases/download/$UBOL_VERSION/uBOLite_$UBOL_VERSION.safari.zip"
  mv "$UBOL_ZIP.part" "$UBOL_ZIP"
fi
if [ "$(shasum -a 256 "$UBOL_ZIP" | cut -d' ' -f1)" != "$UBOL_SHA256" ]; then
  echo "uBlock Origin Lite download doesn't match its checksum; delete $UBOL_ZIP and retry" >&2
  exit 1
fi
cp "$UBOL_ZIP" "$APP/Contents/Resources/"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>$NAME</string>
  <key>CFBundleIdentifier</key><string>local.genz.browser</string>
  <key>CFBundleExecutable</key><string>genz</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <!-- macOS shows these when a site (a video call) first asks for the camera or microphone. -->
  <key>NSCameraUsageDescription</key>
  <string>Websites you allow, such as video calls, can use your camera.</string>
  <key>NSMicrophoneUsageDescription</key>
  <string>Websites you allow, such as video calls, can use your microphone.</string>
</dict>
</plist>
PLIST

SIGNING="$HOME/.genz-signing"
if [ -f "$SIGNING/signing.keychain-db" ] && [ -f "$SIGNING/password" ]; then
  security unlock-keychain -p "$(cat "$SIGNING/password")" "$SIGNING/signing.keychain-db"
  IDENTITY=$(security find-identity -p codesigning "$SIGNING/signing.keychain-db" | awk '/Gen Z Signing/ {print $2; exit}')
  codesign --force --deep --keychain "$SIGNING/signing.keychain-db" --sign "$IDENTITY" "$APP"
else
  echo "No Gen Z Signing keychain: signing ad hoc"
  codesign --force --deep --sign - "$APP"
fi

echo "Making $DIST/$NAME.dmg…"
STAGE="$DIST/dmg"
rm -rf "$STAGE" "$DIST/$NAME.dmg"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "$NAME" -srcfolder "$STAGE" -ov -format UDZO "$DIST/$NAME.dmg" >/dev/null
rm -rf "$STAGE"

if [ "${1:-}" = "--install" ]; then
  echo "Installing to /Applications…"
  rm -rf "/Applications/$NAME.app"
  cp -R "$APP" "/Applications/"
fi

echo "Done: $APP and $DIST/$NAME.dmg"
