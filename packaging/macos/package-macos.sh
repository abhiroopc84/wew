#!/usr/bin/env bash
# Builds wew for a macOS target and packages a wew.app bundle plus dmg and zip.
# Env: TARGET (default host triple), ARCH (arm64/x86_64, default derived from TARGET).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}"
TARGET="${TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"
if [ -z "${ARCH:-}" ]; then
  case "$TARGET" in
    aarch64-*) ARCH="arm64" ;;
    x86_64-*) ARCH="x86_64" ;;
    *) ARCH="$TARGET" ;;
  esac
fi

echo "Building wew ${VERSION} for macOS (${ARCH}, ${TARGET})"
if [ "$TARGET" != "$(rustc -vV | sed -n 's/^host: //p')" ]; then
  rustup target add "$TARGET" >/dev/null
fi
cargo build --release --locked --target "$TARGET"
BIN="target/${TARGET}/release/wew"
test -x "$BIN"

mkdir -p dist
APP="dist/wew.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m 755 "$BIN" "$APP/Contents/MacOS/wew"
install -m 644 assets/geist-OFL.txt "$APP/Contents/Resources/geist-OFL.txt"

# Build the app icon from the rounded dark icon.
ICONSET="dist/AppIcon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" assets/icon-dark-rounded.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  sips -z "$((size * 2))" "$((size * 2))" assets/icon-dark-rounded.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
if iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns" >/dev/null 2>&1; then
  ICON_KEY="  <key>CFBundleIconFile</key><string>AppIcon</string>"
else
  ICON_KEY=""
fi
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>wew</string>
  <key>CFBundleDisplayName</key><string>wew</string>
  <key>CFBundleIdentifier</key><string>dev.wew.app</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleExecutable</key><string>wew</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
${ICON_KEY}
</dict>
</plist>
EOF

# Ad-hoc sign so Apple Silicon can launch the bundle without a developer certificate.
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true

# --- dmg with blueprint UI -------------------------------------------------
# The disk image uses the app's Black Grey blueprint design: grid sheet, squared
# frame, Geist Mono labels and a technical "WEW // INSTALL" header. Finder window
# layout (background picture, icon positions, hidden toolbar) is written into the
# image through AppleScript before converting the read/write image to UDZO.
if [ ! -f assets/dmg-background.png ]; then
  python3 packaging/macos/make-dmg-background.py
fi
DMG_STAGE="dist/dmg-stage"
rm -rf "$DMG_STAGE"
mkdir -p "$DMG_STAGE/.background"
cp -R "$APP" "$DMG_STAGE/wew.app"
ln -s /Applications "$DMG_STAGE/Applications"
cp assets/dmg-background.png "$DMG_STAGE/.background/background.png"

RW_DMG="dist/wew-${VERSION}-macos-${ARCH}-rw.dmg"
DMG="dist/wew-${VERSION}-macos-${ARCH}.dmg"
VOLUME="wew ${VERSION}"
hdiutil create -volname "$VOLUME" -srcfolder "$DMG_STAGE" -ov -format UDRW "$RW_DMG" >/dev/null
rm -rf "$DMG_STAGE"

MOUNT_DIR="$(mktemp -d)"
hdiutil attach "$RW_DMG" -mountpoint "$MOUNT_DIR" -nobrowse -readwrite -noautoopen >/dev/null

if osascript <<APPLESCRIPT
tell application "Finder"
  tell disk "${VOLUME}"
    open
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set the bounds of container window to {200, 160, 920, 640}
    set viewOptions to the icon view options of container window
    set arrangement of viewOptions to not arranged
    set icon size of viewOptions to 128
    set background picture of viewOptions to file ".background:background.png"
    set position of item "wew.app" of container window to {180, 225}
    set position of item "Applications" of container window to {540, 225}
    update without registering applications
    delay 1
    close
  end tell
end tell
APPLESCRIPT
then
  echo "Applied blueprint Finder layout to the DMG"
else
  echo "warning: could not apply Finder layout to the DMG" >&2
fi

sync
hdiutil detach "$MOUNT_DIR" >/dev/null 2>&1 || { sleep 2; hdiutil detach "$MOUNT_DIR" -force >/dev/null 2>&1 || true; }
rmdir "$MOUNT_DIR" 2>/dev/null || true

hdiutil convert "$RW_DMG" -format UDZO -imagekey zlib-level=9 -o "$DMG" >/dev/null
rm -f "$RW_DMG"
echo "Built ${DMG}"

# --- zip -------------------------------------------------------------------
ZIP="dist/wew-${VERSION}-macos-${ARCH}.zip"
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
echo "Built ${ZIP}"
