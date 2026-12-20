#!/usr/bin/env bash
# Builds the release binary and packages Linux installers:
#   dist/wew-<version>-linux-<arch>.tar.gz  (binary + install.sh + desktop entries + icon)
#   dist/wew_<version>_<debarch>.deb        (Debian/Ubuntu package)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}"
MACHINE="${ARCH:-$(uname -m)}"
case "$MACHINE" in
  x86_64|amd64) TAR_ARCH="x86_64"; DEB_ARCH="amd64" ;;
  aarch64|arm64) TAR_ARCH="aarch64"; DEB_ARCH="arm64" ;;
  *) TAR_ARCH="$MACHINE"; DEB_ARCH="$MACHINE" ;;
esac

echo "Building wew ${VERSION} for Linux (${TAR_ARCH})"
cargo build --release --locked
BIN="target/release/wew"
test -x "$BIN"

mkdir -p dist

# --- Portable tarball with bundled installer -------------------------------
STAGE="$(mktemp -d)"
PKG="wew-${VERSION}-linux-${TAR_ARCH}"
mkdir -p "$STAGE/$PKG"
install -m 755 "$BIN" "$STAGE/$PKG/wew"
install -m 644 assets/wew.svg "$STAGE/$PKG/wew.svg"
install -m 755 packaging/linux/install.sh "$STAGE/$PKG/install.sh"
cp README.md "$STAGE/$PKG/README.md"
tar -C "$STAGE" -czf "dist/${PKG}.tar.gz" "$PKG"
rm -rf "$STAGE"
echo "Built dist/${PKG}.tar.gz"

# --- .deb package ----------------------------------------------------------
DEB_STAGE="$(mktemp -d)"
mkdir -p "$DEB_STAGE/DEBIAN" \
         "$DEB_STAGE/usr/bin" \
         "$DEB_STAGE/usr/share/applications" \
         "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps"
install -m 755 "$BIN" "$DEB_STAGE/usr/bin/wew"
install -m 644 assets/wew.svg "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/wew.svg"

cat > "$DEB_STAGE/usr/share/applications/wew.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=wew
Comment=Capture and annotate screenshots
Exec=/usr/bin/wew
Icon=wew
Terminal=false
Categories=Utility;Graphics;
Actions=Settings;
StartupWMClass=wew

[Desktop Action Settings]
Name=Settings
Exec=/usr/bin/wew --settings
EOF

cat > "$DEB_STAGE/usr/share/applications/wew-settings.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=wew Settings
Comment=Themes, capture and delivery settings for wew
Exec=/usr/bin/wew --settings
Icon=wew
Terminal=false
Categories=Utility;Graphics;Settings;
EOF

cat > "$DEB_STAGE/DEBIAN/control" <<EOF
Package: wew
Version: ${VERSION}
Section: graphics
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: abhiroopc84 <94951868+abhiroopc84@users.noreply.github.com>
Installed-Size: $(du -sk "$DEB_STAGE/usr" | cut -f1)
Depends: libc6, libxkbcommon0, libwayland-client0, libx11-6
Recommends: grim, wl-clipboard
Description: Snipping Tool-style screenshot and annotation app
 wew freezes every display, lets you snip a region, window, full screen or
 freeform loop, annotate it, then copy it to the clipboard or save a PNG.
 Built with Rust and Rune.
Homepage: https://github.com/abhiroopc84/wew
EOF

DEB_FILE="dist/wew_${VERSION}_${DEB_ARCH}.deb"
dpkg-deb --root-owner-group --build "$DEB_STAGE" "$DEB_FILE" >/dev/null
rm -rf "$DEB_STAGE"
echo "Built ${DEB_FILE}"
