#!/usr/bin/env bash
# Installs the bundled prebuilt wew binary for the current user (no root needed).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"

if [ ! -x "$HERE/wew" ]; then
  echo "wew binary not found next to install.sh" >&2
  exit 1
fi

mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
install -m 755 "$HERE/wew" "$BIN_DIR/wew"
install -m 644 "$HERE/wew.svg" "$ICON_DIR/wew.svg"

cat > "$APP_DIR/wew.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=wew
Comment=Capture and annotate screenshots
Exec=$BIN_DIR/wew
Icon=wew
Terminal=false
Categories=Utility;Graphics;
Actions=Settings;
StartupWMClass=wew

[Desktop Action Settings]
Name=Settings
Exec=$BIN_DIR/wew --settings
EOF

cat > "$APP_DIR/wew-settings.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=wew Settings
Comment=Themes, capture and delivery settings for wew
Exec=$BIN_DIR/wew --settings
Icon=wew
Terminal=false
Categories=Utility;Graphics;Settings;
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi

# Optional niri binding (Super+S).
KEYBINDS="$HOME/.config/niri/cfg/keybinds.kdl"
if [ -f "$KEYBINDS" ]; then
  python3 - "$KEYBINDS" "$BIN_DIR/wew" <<'PY'
import re, sys, pathlib
path = pathlib.Path(sys.argv[1])
binary = sys.argv[2]
text = path.read_text()
pattern = re.compile(
    r'^([ \t]*)Mod\+S[ \t]+\{[ \t]*(?:screenshot;[ \t]*|spawn[ \t]+"[^"]*(?:rune-snip|argus|wew)"[ \t]*;)[ \t]*\}(?:[ \t]*//[^\n]*)?',
    re.MULTILINE,
)
new, n = pattern.subn(
    lambda m: f'{m.group(1)}Mod+S                               {{ spawn "{binary}"; }} // wew',
    text,
    count=1,
)
if n:
    path.write_text(new)
    print(f"Updated {path}: Mod+S -> {binary}")
PY
fi

echo "Installed wew to $BIN_DIR/wew"
echo "Settings: run 'wew --settings' or use the SETTINGS button in the editor."
echo "On niri/Wayland, screen capture needs 'grim' and clipboard needs 'wl-clipboard'."
