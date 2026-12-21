#!/usr/bin/env python3
"""Generates assets/dmg-background.png: the blueprint (Black Grey) DMG backdrop.

Usage: python packaging/macos/make-dmg-background.py
Requires Pillow. The image is 2x (1440x960) for a 720x480 Finder window.
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[2]
FONT = ROOT / "assets" / "geist-mono.ttf"
OUT = ROOT / "assets" / "dmg-background.png"

W, H = 1440, 960  # 2x of 720x480 points
S = 2  # scale

# Black Grey palette (sRGB, as the app renders it)
SHEET = (5, 5, 5)
PANEL = (17, 17, 19)
BORDER = (42, 42, 44)
TEXT = (245, 245, 245)
MUTED = (158, 158, 162)
ACCENT = (250, 250, 250)
GRID_MINOR = (245, 245, 245, 10)
GRID_MAJOR = (245, 245, 245, 20)
FRAME = (245, 245, 245, 70)
FRAME_INNER = (245, 245, 245, 28)


def font(size_pt: float) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(FONT), int(round(size_pt * S)))


def text(draw: ImageDraw.ImageDraw, xy, s, size, fill, anchor="la"):
    draw.text((int(round(xy[0] * S)), int(round(xy[1] * S))), s, font=font(size), fill=fill, anchor=anchor)


img = Image.new("RGB", (W, H), SHEET)
overlay = Image.new("RGBA", (W, H), (0, 0, 0, 0))
g = ImageDraw.Draw(overlay)

# 24 pt grid (48 px at 2x), major every 120 pt (240 px)
for x in range(0, W + 1, 24 * S):
    major = (x // (120 * S)) * (120 * S) == x
    g.line([(x, 0), (x, H)], fill=GRID_MAJOR if major else GRID_MINOR, width=1)
for y in range(0, H + 1, 24 * S):
    major = (y // (120 * S)) * (120 * S) == y
    g.line([(0, y), (W, y)], fill=GRID_MAJOR if major else GRID_MINOR, width=1)

# Blueprint double frame + registration marks
m1, m2 = 12 * S, 17 * S
g.rectangle([m1, m1, W - m1 - 1, H - m1 - 1], outline=FRAME, width=S)
g.rectangle([m2, m2, W - m2 - 1, H - m2 - 1], outline=FRAME_INNER, width=1)

img = Image.alpha_composite(img.convert("RGBA"), overlay).convert("RGB")
d = ImageDraw.Draw(img)

# Header
d.rectangle([44 * S, 38 * S, 54 * S, 48 * S], fill=ACCENT)
text(d, (64, 34), "WEW // INSTALL", 17, TEXT)
text(d, (64, 58), "BLUEPRINT INSTALLER  //  MACOS", 10, MUTED)
text(d, (676, 34), "PACKAGE v0.1.0 // DMG", 11, ACCENT, anchor="ra")
text(d, (676, 52), "DRAG TO APPLICATIONS", 10, MUTED, anchor="ra")
d.line([(44 * S, 86 * S), (676 * S, 86 * S)], fill=BORDER, width=S)

# Thin technical crosshair ticks at the sides
for x in (44, 676):
    d.line([(x * S, 86 * S), (x * S, 94 * S)], fill=FRAME, width=S)

# Blueprint arrow between the app icon (x=180) and Applications (x=540), both at y=225
ay = 222
d.line([(300 * S, ay * S), (424 * S, ay * S)], fill=ACCENT, width=2 * S)
d.line([(424 * S, ay * S), (408 * S, (ay - 9) * S)], fill=ACCENT, width=2 * S)
d.line([(424 * S, ay * S), (408 * S, (ay + 9) * S)], fill=ACCENT, width=2 * S)
for tx in (300, 326, 352, 378):
    d.line([(tx * S, (ay - 4) * S), (tx * S, (ay + 4) * S)], fill=MUTED, width=S)
text(d, (362, ay - 24), "DRAG", 10, MUTED, anchor="ma")

# Faint squared placeholders behind where Finder draws the two icons
for cx in (180, 540):
    d.rectangle([(cx - 74) * S, (225 - 74) * S, (cx + 74) * S, (225 + 74) * S], outline=(42, 42, 44), width=S)
    # corner ticks
    for dx, dy in ((-1, -1), (1, -1), (-1, 1), (1, 1)):
        ox, oy = cx + dx * 70, 225 + dy * 70
        d.line([(ox * S, oy * S), ((ox - dx * 10) * S, oy * S)], fill=FRAME, width=S)
        d.line([(ox * S, oy * S), (ox * S, (oy - dy * 10) * S)], fill=FRAME, width=S)

# Footer bar
fy0, fy1 = 408, 442
d.rectangle([44 * S, fy0 * S, 676 * S, fy1 * S], fill=PANEL, outline=BORDER, width=S)
d.rectangle([56 * S, (fy0 + 12) * S, 62 * S, (fy0 + 18) * S], fill=ACCENT)
text(d, (72, fy0 + 9), "DRAG WEW.APP INTO APPLICATIONS  //  THEN OPEN IT FROM APPLICATIONS", 10, TEXT)
text(d, (44, 456), "MACOS 11+  //  APPLE SILICON + INTEL", 9, MUTED)
text(d, (676, 456), "SCREENSHOT + ANNOTATION  //  MIT", 9, MUTED, anchor="ra")

# Tag the 1440x960 image as 144 dpi so macOS treats it as 720x480 points:
# Finder draws a background picture at its native point size, and the layout in
# package-macos.sh places the icons in that 720x480 coordinate space. Retina
# displays still get the full 2x pixels; 1x displays downsample it.
img.save(OUT, optimize=True, dpi=(144, 144))
print("wrote", OUT, img.size)
