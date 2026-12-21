<div align="center">

![wew — screenshot and annotation](assets/github-hero.png)

### Wew

[Features](#features) &nbsp;&bull;&nbsp; [Install](#install) &nbsp;&bull;&nbsp; [Build](#build) &nbsp;&bull;&nbsp; [Releases & CI](#releases--ci) &nbsp;&bull;&nbsp; [Contributing](CONTRIBUTING.md) &nbsp;&bull;&nbsp; [Changelog](CHANGELOG.md)

[![CI](https://github.com/abhiroopc84/wew/actions/workflows/build-installers.yml/badge.svg?branch=main)](https://github.com/abhiroopc84/wew/actions/workflows/build-installers.yml)
[![Release](https://img.shields.io/github/v/release/abhiroopc84/wew?style=flat&logo=github)](https://github.com/abhiroopc84/wew/releases/tag/v1.0.0)
[![GitHub stars](https://img.shields.io/github/stars/abhiroopc84/wew?style=flat&logo=github)](https://github.com/abhiroopc84/wew/stargazers)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue?style=flat)](LICENSE)

</div>

wew is a fast, Snipping Tool-style screenshot and annotation app for **Windows, macOS and Linux**, built with [Rune](https://github.com/anomalyco/rune). Capture a region, window, full screen or freeform area, annotate it, then copy it to the clipboard or save it as a PNG.

## Features

- **Four capture modes:** Rectangle (drag a region, or click / press Enter for the whole display), Window, Full-screen and Freeform (draw a loop around any shape).
- **Window capture:** pick a window from the list, or on Windows hover over the real window and click it. Captures keep rounded corners and get a subtle drop shadow, just like macOS window screenshots (toggle it with the window shadow setting).
- **Annotation editor:** Pen, Marker, Rect, Arrow and Eraser, five colours, three sizes, Undo / Redo, Copy and Save — in a normal resizable editor window with a screen-aware minimum size.
- **Clipboard and saving:** copy to the clipboard with `Ctrl/Cmd+C` or save with `Ctrl/Cmd+S`. Save straight to a fixed folder or choose a location every time; copy automatically after capture or only when you press Copy.
- **Keyboard first:** `P` / `M` / `H` / `R` / `A` / `E` pick tools, `Ctrl/Cmd+Z` undoes, `Ctrl+Shift+Z` or `Ctrl+Y` redoes, `Esc` or right-click cancels / closes.
- **Settings:** six themes (Blueprint, White Grey, Black Grey, Blueprint Light, Amber, Mint), technical grid on/off, window shadow on/off, window picker mode (list or hover, Windows), save behaviour, after-capture behaviour and clipboard behaviour. Changes apply immediately and persist between launches.
- **Windows Print Screen shortcuts:** the installer registers a windowless listener at sign-in. `PrtSc` opens the capture window, `PrtSc + 1/2/3/4` opens Rectangle / Window / Full-screen / Freeform directly, and `Win + PrtSc` silently captures every display, saves the PNGs and copies the primary display — no window at all.
- **Packaged for every platform:** a Windows installer with install, update and uninstall; a Linux tarball and `.deb`; and a signed-ready macOS `.dmg` / `.zip` for Apple Silicon and Intel.

## Install

Download the installers from [Releases](https://github.com/abhiroopc84/wew/releases/latest) (latest: [**v1.0.0**](https://github.com/abhiroopc84/wew/releases/tag/v1.0.0)).

| Platform | Download | Notes |
| --- | --- | --- |
| **Windows** 10/11 (x64, ARM64) | [`wew-setup.exe`](https://github.com/abhiroopc84/wew/releases/download/v1.0.0/wew-setup.exe) | Per-user install, no admin needed; adds a Desktop shortcut, an Apps & Features entry and the Print Screen listener. `wew-setup.exe --uninstall` removes it. |
| **Linux** (niri/Wayland) | `wew-1.0.0-linux-x86_64.tar.gz` or `wew_1.0.0_amd64.deb` | Needs Wayland with layer-shell, `grim`, `wl-clipboard` and `xdg-desktop-portal` with a backend for file pickers. |
| **macOS** 11+ | `wew-1.0.0-macos-arm64.dmg` / `wew-1.0.0-macos-x86_64.dmg` (or the `.zip`) | Drag wew into Applications, launch it once and grant **Screen Recording** permission, then relaunch. Runs as a menu-bar app. |

You can also install from source with the scripts in the repo: `install-windows.ps1`, `install.sh` (Linux) and `install-macos.sh`.

## Build

```sh
cargo build --release
cargo test --release
```

The binary is `target/release/wew` (`wew.exe` on Windows, `wew.app` via `packaging/macos/package-macos.sh` on macOS). See [CONTRIBUTING.md](CONTRIBUTING.md) for platform requirements, packaging scripts and the architecture.

## Releases & CI

GitHub Actions ([build-installers.yml](https://github.com/abhiroopc84/wew/actions/workflows/build-installers.yml)) builds every installer on pushes and pull requests, and publishes them to a GitHub Release when a `v*` tag is pushed:

- **Windows** — [`wew-setup.exe`](https://github.com/abhiroopc84/wew/releases/download/v1.0.0/wew-setup.exe)
- **Linux** — `wew-1.0.0-linux-x86_64.tar.gz` and `wew_1.0.0_amd64.deb`
- **macOS** — `wew-1.0.0-macos-arm64.dmg`, `wew-1.0.0-macos-x86_64.dmg` and their `.zip` files

To publish a new release, bump the version, update [CHANGELOG.md](CHANGELOG.md), then tag and push:

```sh
git tag vX.Y.Z
git push origin vX.Y.Z
```

## Usage

1. Launch wew (shortcut / `Super+S` on niri, or the launcher on Windows/macOS). Every display freezes with the capture overlay.
2. Pick a mode in the top bar: **RECTANGLE** (drag a region, or click / Enter for the whole display), **WINDOW** (pick a window, or hover and click it on Windows), **FULL-SCREEN**, or **FREEFORM** (draw around the region).
3. Annotate in the editor with Pen, Marker, Rect, Arrow or Eraser; adjust colour and size in the toolbar.
4. Press **COPY** or **SAVE** (`Ctrl/Cmd+C` / `Ctrl/Cmd+S`). The editor stays open after saving so you can keep annotating.
5. Press `Esc`, right-click, or **CLOSE** to finish.

Open **SETTINGS** from the capture bar or editor, run `wew --settings`, or launch **wew Settings** from the app menu. Settings are stored in `settings.conf`:

```ini
theme=blueprint          # blueprint | white-grey | black-grey | blueprint-light | amber | mint
grid=on                  # technical grid in overlay and editor
window_shadow=on         # soft drop shadow around Window-mode captures
window_pick=list         # list | hover (hover is Windows-only)
save_target=fixed        # fixed | ask
save_dir=                # empty = OS default; otherwise a chosen folder
clipboard=button         # button | auto
after_capture=editor     # editor | save (save directly, no editor)
```

The config file lives at `%APPDATA%\wew\settings.conf` on Windows, `~/Library/Application Support/wew/settings.conf` on macOS, and `$XDG_CONFIG_HOME/wew/settings.conf` (or `~/.config/wew/settings.conf`) on Linux.

## Contributing

Contributions are welcome! Read [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup, build and test commands, packaging, and code conventions. Please also see our [Code of Conduct](CODE_OF_CONDUCT.md) and [Security Policy](SECURITY.md). Notable changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License

wew is released under the [MIT License](LICENSE).
