#!/usr/bin/env bash
# Builds wew and installs a minimal menu-bar-style .app bundle into ~/Applications.
set -euo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "install-macos.sh must be run on macOS" >&2
  exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$ROOT"
cargo build --release

APP="$HOME/Applications/wew.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m 755 target/release/wew "$APP/Contents/MacOS/wew"
install -m 644 assets/geist-OFL.txt "$APP/Contents/Resources/geist-OFL.txt"

cat > "$APP/Contents/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>wew</string>
  <key>CFBundleDisplayName</key><string>wew</string>
  <key>CFBundleIdentifier</key><string>dev.wew.app</string>
  <key>CFBundleVersion</key><string>1.0.0</string>
  <key>CFBundleShortVersionString</key><string>1.0.0</string>
  <key>CFBundleExecutable</key><string>wew</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

echo "Installed wew to $APP"
echo "Open it once, then grant Screen Recording permission in System Settings > Privacy & Security > Screen Recording."
echo "Bind a shortcut to 'open -a wew' (for example with Shortcuts, Raycast, skhd or Keyboard Maestro)."
echo "Settings: '$APP/Contents/MacOS/wew --settings' or the SETTINGS button in the editor."
