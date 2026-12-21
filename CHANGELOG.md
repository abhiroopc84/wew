# Changelog

All notable changes to wew are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Nothing yet.

## [1.0.0] - 2026-12-21

First public release.

### Added

- **Capture modes:** Rectangle, Window, Full-screen and Freeform (lasso) on Windows, macOS and Linux (niri/Wayland), with a frozen-screen overlay and live size badge.
- **Window capture:** window list picker, plus a hover picker on Windows that highlights the real window under the pointer. Window captures keep rounded corners and get a subtle drop shadow (toggleable in settings).
- **Editor:** Pen, Marker, Rect, Arrow and Eraser tools, five colours, three sizes, Undo / Redo, Copy to clipboard and Save as PNG, in a normal resizable editor window with a screen-aware minimum size.
- **Settings window:** six themes (Blueprint, White Grey, Black Grey default, Blueprint Light, Amber, Mint), technical grid toggle, window shadow toggle, window picker mode, fixed-folder or ask-every-time saving, open-editor or save-directly after capture, and auto-copy or copy-button clipboard behaviour. Settings persist in `settings.conf` and apply immediately.
- **Windows integration:** Print Screen listener (`PrtSc`, `PrtSc + 1/2/3/4`, `Win + PrtSc` silent quick capture), notification-area icon, window/taskbar icons, and a blueprint installer (`wew-setup.exe`) with install, update and uninstall.
- **Linux packaging:** portable `wew-<version>-linux-x86_64.tar.gz` with `install.sh`, plus a `.deb` package.
- **macOS packaging:** ad-hoc signed `wew.app` in `.dmg` and `.zip` for arm64 and x86_64, with a custom drag-to-Applications DMG window and backdrop.
- **CI/CD:** `build-installers.yml` builds Windows, Linux and macOS (arm64 + x86_64) installers on every push and pull request, and publishes a GitHub Release with all artifacts when a `v*` tag is pushed.

[Unreleased]: https://github.com/abhiroopc84/wew/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/abhiroopc84/wew/releases/tag/v1.0.0
