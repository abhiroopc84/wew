#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"

export PATH="$HOME/.cargo/bin:$PATH"
cd "$ROOT"
cargo build --release

mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
install -m 755 target/release/wew "$BIN_DIR/wew"
install -m 644 assets/wew.svg "$ICON_DIR/wew.svg"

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

# Clean up artifacts from the app's previous names (Rune Snip and Argus).
rm -f "$BIN_DIR/rune-snip" "$BIN_DIR/argus" \
  "$APP_DIR/rune-snip.desktop" "$APP_DIR/rune-snip-settings.desktop" "$APP_DIR/argus.desktop" "$APP_DIR/argus-settings.desktop" \
  "$ICON_DIR/rune-snip.svg" "$ICON_DIR/argus.svg"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi

# niri: bind Super+S to wew (replaces niri's built-in screenshot binding or the legacy
# Rune Snip/Argus binding, but leaves any unrelated custom Mod+S binding alone).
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
else:
    if f'spawn "{binary}"' in text:
        print(f"{path}: Mod+S already points to {binary}")
    else:
        print(f"No niri screenshot/legacy Mod+S binding found in {path}; bind wew manually if desired")
PY
  if command -v niri >/dev/null 2>&1; then
    niri validate >/dev/null 2>&1 || echo "warning: niri config validation failed" >&2
  fi
fi

echo "Installed wew to $BIN_DIR/wew"
echo "Press Super+S to snip. Settings: run 'wew --settings' or use the SETTINGS button in the editor."
