<div align="center">

![wew — screenshot and annotation](assets/github-hero.png)

### Wew

[Features](#features) &nbsp;&bull;&nbsp; [Requirements](#requirements) &nbsp;&bull;&nbsp; [Build](#build) &nbsp;&bull;&nbsp; [Install](#build) &nbsp;&bull;&nbsp; [Contributing](CONTRIBUTING.md)

[![CI](https://github.com/abhiroopc84/wew/actions/workflows/build-installers.yml/badge.svg?branch=main)](https://github.com/abhiroopc84/wew/actions/workflows/build-installers.yml)
[![Release](https://img.shields.io/github/v/release/abhiroopc84/wew?style=flat&logo=github)](https://github.com/abhiroopc84/wew/releases/tag/v1.0.0)
[![GitHub stars](https://img.shields.io/github/stars/abhiroopc84/wew?style=flat&logo=github)](https://github.com/abhiroopc84/wew/stargazers)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue?style=flat)](LICENSE)

</div>

A small, Snipping Tool–style screenshot and annotation app for **Linux (niri/Wayland), macOS and Windows**, built with [**Rune**](https://github.com/anomalyco/rune) (Anomaly's Rust UI framework). The interface is a fully squared-off, dark blueprint sheet with a technical grid, registration marks and **Geist Mono** as the only font.

Launch wew to freeze every display, drag out a region (or click / press Enter for the whole display), annotate it, then copy it to the clipboard or save it as a PNG.



## Features

- Dark blueprint UI: squared corners everywhere, navy sheet, cyan linework, 24 pt grid, frame ticks and technical figure/status labels, all set in embedded **Geist Mono**.
- Full-screen frozen-screenshot overlay on every connected display with no tint over the capture, so the real screen stays clearly visible, plus a live size badge while dragging.
- Four capture modes in the snip overlay top bar:
  - **Rectangle:** drag a rectangular region, or click / press Enter for the whole display.
  - **Window:** picker listing on-screen windows, or on Windows an optional hover picker that highlights the real window under the pointer and captures it on click. Captures the chosen window, applies platform window rounding (niri `geometry-corner-radius`, standard macOS window rounding, or Windows 11 rounding), then optionally bakes a soft alpha-aware drop shadow around it.
  - **Full-screen:** click anywhere (or press Enter) to capture that entire display.
  - **Freeform:** draw a loop around the region. While drawing, everything outside the loop is dimmed live and the inside stays bright; pixels outside the loop become transparent in the editor and exported PNG.
- Editor with **Pen**, **Marker** (highlighter), **Rect**, **Arrow** and **Eraser** tools, five colours and three sizes. On Windows, macOS and Linux captures open in a normal resizable window with wew's blueprint titlebar band (own squared caption buttons on Windows, native traffic lights on macOS, Rune's frame on GNOME Wayland or the compositor's native frame on X11/niri) and a screen-aware minimum size (50% of the display width × 60% of its height, clamped to the work area).
- Undo / Redo, **Copy** to clipboard and **Save** as PNG. Keyboard shortcuts: `Ctrl+C` / `Cmd+C` copy, `Ctrl+S` / `Cmd+S` save, `Ctrl+Z` / `Cmd+Z` undo, `Ctrl+Shift+Z` or `Ctrl+Y` redo, `Esc` close, and `P` / `M` or `H` / `R` / `A` / `E` for tools.
- **Settings window** (`SETTINGS` in the overlay/editor top bar, `wew --settings`, or the **wew Settings** launcher entry):
  - **Theme switcher:** Blueprint (dark navy/cyan), White Grey (monochrome light, matched to the ansa light palette: #ffffff / #f4f4f4 / #161616 / #525252), Black Grey (deep monochrome dark, near-black #050505 sheet with dark grey #111111 surfaces — the default), Blueprint Light (light blue), Amber (dark warm), Mint (light cool green).
  - **24 pt technical grid toggle:** shows or hides the blueprint grid in the snip overlay, editor and settings preview.
  - **Window capture shadow:** enabled by default; bakes a visible soft alpha-aware drop shadow around **Window mode** captures only, following the rounded-corner alpha. Exported PNG keeps the transparent padding.
  - **Window picker (Windows):** choose **Pick from list** to select a window from a list, or **Pick by hover** to point at the actual window on screen and click to capture it.
  - **Custom titlebar:** the settings window (like the editor) shows wew's 40 pt blueprint titlebar band: its own squared caption buttons on Windows, the native traffic lights inside the band on macOS, and the desktop's own buttons (or native frame) on Linux. The band is a drag region; resize, Aero Snap and double-click maximize still work.
  - **Save button behavior:**
    - **Fixed folder** — Save writes straight to a folder every time. Choose a custom folder with the native folder picker, or reset to the OS default.
    - **Ask every time** — Save opens a native file picker so you choose the filename and location each time.
  - **After capture:** **Open editor** (default) or **Save directly (no editor)**. Direct save writes to the custom fixed folder when Fixed folder is selected, otherwise to the OS default screenshots folder (see below). It never opens a file picker. If the direct save fails, wew falls back to the editor instead of losing the capture.
  - **Clipboard:** **Auto copy on capture** copies every finished capture automatically, or **Copy button only** (default) waits for COPY / `Ctrl+C` / `Cmd+C`.
  - Changes apply immediately and persist in the platform config file (see **Settings** below). Opening settings from the editor hides the overlay without discarding the unsaved snip and annotations; closing settings (`CLOSE`, `Esc`, or the window close button) restores the editor.
- Cancel while selecting with **Esc**, **right-click**, or **CANCEL**. Close the editor with **Esc**, **right-click**, or **CLOSE**.
- The overlay top bar also has **SETTINGS** and **CANCEL** buttons.

### Platform behavior

| Feature | Linux (niri/Wayland) | macOS | Windows |
| --- | --- | --- | --- |
| Display capture | `grim -o <output>` | `xcap` (CoreGraphics) | `xcap` (GDI) |
| Window list + capture | niri IPC on the active workspace | `xcap` on-screen windows | `xcap` top-level windows |
| Window rounding | niri `geometry-corner-radius` | 10 pt standard window rounding | 8 pt on Windows 11, square on Windows 10 |
| Clipboard image | `wl-copy` | `arboard` (NSPasteboard) | `arboard` (Win32 clipboard) |
| Native dialogs | XDG desktop portal + backend | AppKit NSOpenPanel/NSSavePanel | Win32 `IFileDialog` |
| Default save folder | XDG pictures dir + `Screenshots` (usually `~/Pictures/Screenshots`) | Configured `com.apple.screencapture location`, else `~/Desktop` | `OneDrive\Pictures\Screenshots` if present, else `%USERPROFILE%\Pictures\Screenshots` |
| Config file | `$XDG_CONFIG_HOME/wew/settings.conf` or `~/.config/wew/settings.conf` | `~/Library/Application Support/wew/settings.conf` | `%APPDATA%\wew\settings.conf` |

## Requirements

### Linux

- Wayland with layer-shell (developed on niri).
- `grim` for screen capture. Install it system-wide (`sudo pacman -S grim`) or drop a build at `~/.local/bin/grim`.
- `wl-copy` / `wl-paste` from `wl-clipboard` for image clipboard support.
- For native save/folder pickers: `xdg-desktop-portal` plus a backend such as `xdg-desktop-portal-gnome`.

### macOS

- macOS with Rune's Metal backend (Apple silicon or Intel).
- **Grant Screen Recording permission** in **System Settings → Privacy & Security → Screen Recording** for the wew app/binary, then relaunch. Without it macOS returns black or empty captures and window titles may be missing.
- Native file/folder pickers use AppKit. wew runs as an accessory app (no Dock icon).
- Bind a launcher shortcut of your choice (Shortcuts, Raycast, skhd, Keyboard Maestro, etc.) to run `wew`. You can build a minimal `.app` or run the binary directly.

### Windows

- Windows 10 or 11 (x64 or ARM64).
- Native file/folder pickers use the Win32 common item dialog; clipboard uses Win32.
- Launch `wew.exe` or use the Print Screen shortcuts. The installer registers a windowless background listener (`wew.exe --daemon`) at sign-in, so no wew window or terminal is needed:
  - **PrtSc** — open the capture window (Rectangle mode).
  - **PrtSc + 1 / 2 / 3 / 4** — open the capture window directly in Rectangle / Window / Full-screen / Freeform.
  - **Win + PrtSc** — silent quick capture: grabs every display, saves PNGs to the configured folder and copies the primary display to the clipboard, with no capture window or editor.
  - The listener swallows Print Screen itself, so the Windows Snipping Tool does not also open.

Geist Mono is embedded in the binary from `assets/geist-mono.ttf` (SIL Open Font License, see `assets/geist-OFL.txt`), so there is no system font to install.

On Linux, wew calls `grim` directly for each niri output and never waits on the desktop portal for capture. On macOS and Windows, display and window capture go through `xcap`.

## Build

```sh
cargo build --release
cargo test --release
```

The release binary is `target/release/wew` (or `wew.exe` / `wew.app` layout depending on platform).

Cross-target source checks:

```sh
cargo check --target x86_64-pc-windows-gnu
cargo check --target x86_64-apple-darwin
```

## Install

### Linux (niri)

```sh
./install.sh
```

The script installs:

- `~/.local/bin/wew`
- `~/.local/share/applications/wew.desktop`
- `~/.local/share/applications/wew-settings.desktop`
- `~/.local/share/icons/hicolor/scalable/apps/wew.svg`
- On niri, it replaces the first `Mod+S { screenshot; }` (or legacy Rune Snip) binding in `~/.config/niri/cfg/keybinds.kdl` with `spawn "~/.local/bin/wew"`.

### macOS

```sh
./install-macos.sh
```

This builds the release binary and installs a menu-bar-style `~/Applications/wew.app` bundle (no Dock icon). Launch it once and grant **Screen Recording** permission, then bind a shortcut to `open -a wew` (Shortcuts, Raycast, skhd, Keyboard Maestro, etc.). You can also run `target/release/wew --settings` directly.

### Windows

```powershell
.\install-windows.ps1
```

This builds `wew.exe`, installs it to `%LOCALAPPDATA%\Programs\wew\wew.exe`, creates a Desktop shortcut (no assigned hotkey) and registers the background Print Screen listener (`wew.exe --daemon`) under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Release builds are GUI-subsystem apps, so no terminal window ever opens. The installer manages the same setup interactively; uninstalling removes the startup entry again.

#### Blueprint installer

```powershell
.\build-installer.ps1
```

Builds `wew.exe` and embeds it into `dist\wew-setup.exe`, a single self-contained installer with the same blueprint UI as the app. It installs per-user (no admin), creates the Desktop shortcut, registers an Apps & Features uninstall entry, and can uninstall or update an existing install. The copied `uninstall.exe` (or `wew-setup.exe --uninstall`) removes everything again.

## Releases and CI

GitHub Actions ([build-installers.yml](https://github.com/abhiroopc84/wew/actions/workflows/build-installers.yml)) builds every installer on pushes and pull requests, and publishes them to a GitHub Release when a `v*` tag is pushed. The latest release is [**v1.0.0**](https://github.com/abhiroopc84/wew/releases/tag/v1.0.0):

- **Windows** — lean compressed blueprint installer [`wew-setup.exe`](https://github.com/abhiroopc84/wew/releases/download/v1.0.0/wew-setup.exe) (Wew Setup, ~40 MB).
- **Linux** — portable `wew-1.0.0-linux-x86_64.tar.gz` with bundled `install.sh`, plus a `.deb` package (`wew_1.0.0_amd64.deb`).
- **macOS** — ad-hoc signed `wew.app` packaged as `.dmg` and `.zip` for both Apple Silicon (`arm64`) and Intel (`x86_64`): `wew-1.0.0-macos-arm64.dmg`, `wew-1.0.0-macos-x86_64.dmg` (with the custom drag-to-Applications backdrop) and their `.zip` counterparts.

To publish a release:

```sh
git tag v1.0.0
git push origin v1.0.0
```

Packaging scripts live in `packaging/linux/` and `packaging/macos/` and can also be run locally on those platforms.

## Usage

1. Launch wew (`Super+S` on niri after running `install.sh`; your bound shortcut on macOS/Windows).
2. In the top bar, press **SETTINGS** to open settings or **CANCEL** to dismiss the overlay. Drag a rectangle, or click once / press **Enter** for the whole display. **Esc** or **right-click** also cancels while selecting.
3. Pick a capture mode from the **MODE** dropdown:
   - **RECTANGLE** — drag a rectangle
   - **WINDOW** — click a window in the list; it is captured with rounded corners and the optional shadow
   - **FULL-SCREEN** — click or press Enter
   - **FREEFORM** — draw a loop around the region
4. Annotate in the editor. Click **COPY** (or `Ctrl+C` / `Cmd+C`) to put the PNG on the clipboard, or **SAVE** (`Ctrl+S` / `Cmd+S`) to save under the configured behavior.
5. Press `Esc`, right-click, or **CLOSE** to close.

The editor stays open after Copy/Save so you can keep annotating; the footer shows the result of the last action. On Windows, macOS and Linux captures open in a normal resizable `Wew Editor` window with a screen-aware minimum width/height (50% of the display width × 60% of its height plus the titlebar band, never below a 380 pt editor body and never larger than the usable work area). Click **SETTINGS** to switch theme, toggle the grid/shadow, or change save/clipboard/after-capture behavior.

## Settings

- Run `wew --settings` or launch **wew Settings** from the app menu.
- Or click **SETTINGS** in the editor/overlay; the snip overlay is hidden while settings is open and restored when you close settings.
- Settings are saved automatically in `settings.conf` at the platform config path shown at the bottom of the settings window:

```ini
theme=blueprint
grid=on
window_shadow=on
window_pick=list       # list | hover (hover is Windows-only)
save_target=fixed      # fixed | ask
save_dir=              # empty = OS default; otherwise a selected folder
clipboard=button       # button | auto
after_capture=editor   # editor | save
```

Themes: `blueprint`, `white-grey`, `black-grey`, `blueprint-light`, `amber`, `mint`.
`grid=off` hides the technical grid while keeping the sheet frame, labels and registration marks.
`window_shadow=off` disables the shadow baked around Window mode captures.
`save_target=ask` opens a native file picker on every Save; `after_capture=save` skips the editor and writes to the configured fixed folder (or the OS default folder when picker mode is selected).
`clipboard=auto` copies every finished capture automatically.

## How it works

- `main()` calls `rune::run_windows_with` and captures every Rune `Display` in parallel.
  - **Linux:** `platform/linux.rs` maps each display to a niri output and runs `grim -o <output> -t png -`, uses niri IPC for window capture and `wl-copy` for clipboard images.
  - **macOS / Windows:** `platform/desktop.rs` matches each Rune display to an `xcap` monitor, captures displays/windows with `xcap`, and writes clipboard images with `arboard`.
- Each display gets one Rune `OverlaySpec` fullscreen overlay at the Overlay level. The overlay renders the frozen capture and all UI; no separate editor window is needed.
- Selection coordinates are converted from overlay points to capture pixels using the output scale.
- Annotations are stored in capture pixel coordinates and drawn on screen with Rune `Shape`/`canvas`; Copy/Save rasterize the same geometry into the cropped PNG with `tiny-skia` and encode it with `image`.
- Native file/folder pickers come from Rune's `native-file-dialog` support, which uses the XDG portal on Linux and native dialogs on macOS/Windows.
- `WEW_DEMO=editor` opens a demo editor with sample annotations for UI checks. `WEW_AUTOTEST=select|save|saveask|settings|...` drives synthetic pointer input for local end-to-end checks.

## Layout

```text
wew/
  Cargo.toml
  install.sh
  install-macos.sh
  install-windows.ps1
  assets/wew.svg      # squared blueprint app icon
  assets/geist-mono.ttf # UI font (OFL)
  assets/geist-OFL.txt
  src/main.rs           # overlays, blueprint UI, editor, raster export, tests
  src/platform/mod.rs
  src/platform/linux.rs   # niri + grim + wl-copy + XDG paths
  src/platform/desktop.rs # macOS/Windows: xcap + arboard + native paths/dialogs
```
