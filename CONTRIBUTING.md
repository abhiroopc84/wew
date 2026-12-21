# Contributing to wew

Thanks for your interest in wew! Bug reports, feature ideas, documentation fixes and pull requests are all welcome.

Please read the [Code of Conduct](CODE_OF_CONDUCT.md) before participating, and report security issues privately as described in the [Security Policy](SECURITY.md) instead of opening a public issue.

## Ways to contribute

- **Bug reports:** open an issue with your OS and version, the steps to reproduce, what you expected, what happened instead, and (if relevant) a screenshot or log output.
- **Feature requests:** open an issue describing the problem you want solved. Small, focused suggestions are easiest to act on.
- **Pull requests:** fork the repo, create a topic branch, make your change, verify it, and open a PR describing what changed and how you tested it.

## Development setup

wew is written in Rust (edition 2024) using [Rune](https://github.com/anomalyco/rune), pinned to a git revision in `Cargo.toml`. Install a current stable Rust toolchain with `rustup`, then install the platform prerequisites:

### Linux (niri / Wayland)

Runtime tools: `grim`, `wl-clipboard` (`wl-copy` / `wl-paste`) and `xdg-desktop-portal` with a backend for file pickers.

Build dependencies (same set the CI installs on Ubuntu):

```sh
sudo apt-get install -y build-essential pkg-config \
  libxkbcommon-dev libwayland-dev libx11-dev libxcb1-dev \
  libxrandr-dev libxi-dev libxcursor-dev libdbus-1-dev
```

### macOS

- Xcode Command Line Tools.
- Grant **Screen Recording** permission to the binary/app you run from `target/` (System Settings → Privacy & Security → Screen Recording). Without it, captures come back black or empty and window titles may be missing.

### Windows

- MSVC build tools (Visual Studio Build Tools with the C++ workload) and the Rust `stable-x86_64-pc-windows-msvc` toolchain. Release builds are GUI-subsystem apps, so no console window is opened.

## Build, run and test

```sh
cargo check --locked
cargo build --release
cargo test --release
```

Release builds are in `target/release/` (`wew.exe` on Windows). Useful flags while developing:

| Command | What it does |
| --- | --- |
| `wew --settings` | Opens the settings window directly. |
| `wew --capture=rectangle` / `window` / `fullscreen` / `freeform` | Starts straight in that capture mode. |
| `wew --daemon` | Windows only: windowless Print Screen listener. |
| `WEW_DEMO=editor` | Demo editor with sample annotations for UI checks. |
| `WEW_AUTOTEST=select` / `save` / `saveask` / `settings` / `draw` / `close` … | Drives synthetic pointer input for local end-to-end checks. |

Cross-target source checks (on a machine with the targets installed):

```sh
cargo check --target x86_64-pc-windows-gnu
cargo check --target x86_64-apple-darwin
```

### Packaging

| Script | Output |
| --- | --- |
| `build-installer.ps1` (Windows) | `dist\wew-setup.exe` — lean compressed blueprint installer with install / update / uninstall. |
| `packaging/linux/package-linux.sh` | `dist/wew-<version>-linux-<arch>.tar.gz` and `dist/wew_<version>_<arch>.deb`. |
| `packaging/macos/package-macos.sh` | `dist/wew-<version>-macos-<arch>.dmg` and `.zip` for the current or `TARGET` target. |

The CI workflow [.github/workflows/build-installers.yml](.github/workflows/build-installers.yml) runs all three on every push and pull request. Pushing a `v*` tag publishes the built artifacts as a GitHub Release.

### Releasing

1. Bump the version in `Cargo.toml`, `installer/Cargo.toml`, `installer/src/main.rs` (`VERSION`) and `install-macos.sh`; run `cargo check` so `Cargo.lock` is updated, and update `installer/Cargo.lock` to match.
2. Add a section to [CHANGELOG.md](CHANGELOG.md).
3. Commit, push to `main`, and wait for the CI run to pass.
4. Tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`. The workflow builds Windows, Linux, macOS (arm64 + x86_64) and publishes the GitHub Release with all installers.

## Project layout

```text
wew/
  Cargo.toml                  # the wew app crate
  src/main.rs                 # app state, overlays, editor, settings, raster export, tests
  src/platform/mod.rs         # platform module selection
  src/platform/linux.rs       # niri IPC + grim + wl-copy + XDG paths
  src/platform/desktop.rs     # macOS/Windows: xcap + arboard + native paths/dialogs
  installer/                  # wew-setup blueprint Windows installer crate
  keywatch/                   # Windows Print Screen hook
  winicon/                    # Windows window/taskbar icon helper
  wintray/                    # Windows notification-area icon
  packaging/linux/            # tar.gz + .deb packaging and install.sh
  packaging/macos/            # .app + .dmg/.zip packaging (custom DMG backdrop in assets/)
  assets/                     # icons, Geist Mono (OFL), hero image, DMG backdrop
  .github/workflows/          # build-installers.yml (CI + release)
```

### How it fits together

- Captures go through one Rune overlay per display. The overlay renders the frozen screenshot, the selection UI and the editor state; on Windows, macOS and Linux a completed selection is handed to the normal editor window.
- Annotations are stored in capture pixel coordinates, drawn live with Rune shapes/canvas and rasterized into the exported PNG with `tiny-skia`.
- Settings persist in `settings.conf` (see the README for keys and platform paths).
- Window capture lists open windows (`xcap` on Windows/macOS, niri IPC on Linux). On Windows a hover picker captures the real window under the pointer. Window captures keep platform rounded corners and get a soft drop shadow when `window_shadow` is on.

## Code and UI conventions

- **Default theme is Black Grey:** sheet `#050505`, panels `#111113`, hairlines `#2a2a2c`, text `#f5f5f5`, muted `#9e9ea2`, accent `#fafafa`, danger `#ff8389`. Keep it dark; other themes live in `ThemeColors`.
- **Blueprint styling:** squared corners, technical / uppercase labels in Geist Mono, 24 pt minor / 120 pt major grid. Counts and sizes in labels use uppercase `X` (for example `FIG.01 // 800 x 600 PX`).
- **Titlebar:** the settings and editor windows use Rune's `Titlebar` (40 pt band, drag region, 1 pt hairline below). Windows draws its own squared caption buttons (`controls(false)`), macOS keeps native traffic lights and pads the title by `chrome_insets().leading`, Linux shows the band only where Rune draws the frame (GNOME Wayland) and keeps the compositor's native frame elsewhere.
- **Editor minimum size:** `editor_min_size()` in `src/main.rs` — 50% of display width × 60% of display height plus the titlebar band, floor of a 380 pt body, clamped to the work area minus 24 px. Applies on all three platforms.
- **No console windows on Windows:** release builds use the GUI subsystem and helper processes are spawned with `CREATE_NO_WINDOW`.
- **Paired settings cards** stay equal width and height (`w(0) + grow(1)`, stretch).
- **Capture overlays** never tint or dim the frozen screen; only selection outlines, handles, badges and the optional grid are drawn.
- Keep changes consistent with the surrounding code, run `cargo test --release`, and include a note on how you verified UI changes (screenshot or steps).

## Commit and pull request tips

- Keep each PR focused; separate refactors from behaviour changes where practical.
- Write commit messages in the imperative mood (for example `fix(macos): align settings titlebar with traffic lights`).
- Do not commit build output (`target/`, `dist/`), local editor state, or anything under `site/`.
- In the PR description, mention the OS you tested on and link related issues.

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
