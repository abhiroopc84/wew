//! wew — a cross-platform, Snipping Tool-style screenshot and annotation app built with Rune.
//!
//! Launch wew (for example via Super+S on niri, a shortcut on macOS/Windows, or directly): it
//! freezes every display, shows a full-screen selection overlay, and after a drag (or a click for
//! the whole display) opens an annotation editor with pen, highlighter, rectangle and arrow tools,
//! undo/redo, clipboard copy and PNG save. Linux uses niri + grim + wl-copy; macOS and Windows use
//! xcap + arboard through the same overlay, editor, settings and export pipeline.

#![forbid(unsafe_code)]
// Release builds are GUI apps: without this Windows opens a conhost terminal window whenever
// wew.exe is launched from a shortcut or Explorer. Debug builds keep the console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod platform;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use image::ImageEncoder;
use rune::tok::type_;
use rune::{
    App, AppHandle, AppSpec, ChromeInsets, CloseResponse, Color, Cursor, Cx, Display, DisplayTarget, El,
    FileDialogOptions, Icon, Key, KeyEvent, LineCap, LiveShape, OverlayHandle, OverlayInput,
    OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec, Phase, Pixels, PointerButton,
    RunOptions, ScrollSpec, SharedWindowSpec, Shape, Titlebar, Tx, WindowHandle, WindowOptions, WindowSpec,
    canvas, canvas_live, col, el, icon, row, text,
};

const GEIST_MONO: &[u8] = include_bytes!("../assets/geist-mono.ttf");

/// Height of the app-drawn settings titlebar band in logical points.
const SETTINGS_TITLEBAR_HEIGHT: f32 = 40.0;
/// Height of the app-drawn editor titlebar band in logical points.
const EDITOR_TITLEBAR_HEIGHT: f32 = 40.0;
/// Whether wew draws its own squared caption buttons over the titlebar (Windows). macOS keeps
/// its native traffic lights at the leading edge of the band, and Linux shows the caption
/// buttons of the desktop's own layout when Rune replaces the frame (GNOME Wayland).
const OWN_CAPTION_BUTTONS: bool = cfg!(target_os = "windows");
/// Windows and macOS always show wew's titlebar band. Linux shows it only when Rune draws the
/// window frame (GNOME Wayland); where the compositor keeps its native frame (niri, KDE, X11)
/// the view sees a zero-height chrome inset and omits the band, since that frame already has a
/// titlebar above the view.
const ALWAYS_APP_TITLEBAR: bool = cfg!(any(target_os = "windows", target_os = "macos"));
/// Minimum editor size as a share of the display: 50% of the display width and 60% of the
/// display height, plus the titlebar band for the height. Clamped to the monitor's usable work
/// area on small screens and shared by the Windows, macOS and Linux editor windows.
const EDITOR_MIN_WIDTH_FRAC: f32 = 0.5;
const EDITOR_MIN_HEIGHT_FRAC: f32 = 0.6;
/// Absolute floor for the editor body; below this the image area would collide with the chrome.
const EDITOR_HARD_MIN_BODY_HEIGHT: f32 = 380.0;
/// Whether captured snips open in a normal resizable editor window instead of the
/// full-screen overlay (Windows, macOS and Linux).
const WINDOWED_EDITOR: bool = cfg!(any(target_os = "windows", target_os = "macos", target_os = "linux"));
/// Marker stored in Host::suspended while the settings window is open over the editor window.
const EDITOR_SUSPEND_KEY: &str = "__editor__";

/// Filled downward chevron for the capture-mode dropdown button.
const ICON_CHEVRON_DOWN: Icon = Icon {
    name: "chevron-down",
    view: 16.0,
    body: r#"<path d="M2.5 5 L13.5 5 L8 11.5 Z" fill="currentColor"/>"#,
};

const CLEAR: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

const PALETTE: [([u8; 3], &str); 5] = [
    ([255, 255, 255], "White"),
    ([255, 92, 92], "Red"),
    ([255, 209, 102], "Amber"),
    ([74, 222, 128], "Green"),
    ([56, 189, 248], "Cyan"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ThemeId {
    Blueprint,
    WhiteGrey,
    BlackGrey,
    BlueprintLight,
    Amber,
    Mint,
}

#[derive(Clone, Copy)]
struct ThemeColors {
    dark: bool,
    sheet: Color,
    panel: Color,
    panel_solid: Color,
    border: Color,
    border_dim: Color,
    text: Color,
    muted: Color,
    accent: Color,
    accent_soft: Color,
    hover: Color,
    disabled: Color,
    dim: Color,
    rim: Color,
    grid_minor: Color,
    grid_major: Color,
    grid_frame: Color,
    grid_frame_inner: Color,
    swatch_outline: Color,
}

impl ThemeId {
    const ALL: [ThemeId; 6] = [
        ThemeId::Blueprint,
        ThemeId::WhiteGrey,
        ThemeId::BlackGrey,
        ThemeId::BlueprintLight,
        ThemeId::Amber,
        ThemeId::Mint,
    ];

    fn id(self) -> &'static str {
        match self {
            ThemeId::Blueprint => "blueprint",
            ThemeId::WhiteGrey => "white-grey",
            ThemeId::BlackGrey => "black-grey",
            ThemeId::BlueprintLight => "blueprint-light",
            ThemeId::Amber => "amber",
            ThemeId::Mint => "mint",
        }
    }

    fn from_id(id: &str) -> ThemeId {
        ThemeId::ALL.into_iter().find(|t| t.id() == id.trim()).unwrap_or(ThemeId::BlackGrey)
    }

    fn label(self) -> &'static str {
        match self {
            ThemeId::Blueprint => "BLUEPRINT",
            ThemeId::WhiteGrey => "WHITE GREY",
            ThemeId::BlackGrey => "BLACK GREY",
            ThemeId::BlueprintLight => "BLUEPRINT LIGHT",
            ThemeId::Amber => "AMBER",
            ThemeId::Mint => "MINT",
        }
    }

    fn mode(self) -> &'static str {
        if self.colors().dark { "DARK" } else { "LIGHT" }
    }

    fn colors(self) -> ThemeColors {
        match self {
            ThemeId::Blueprint => ThemeColors {
                dark: true,
                sheet: Color { r: 0.025, g: 0.068, b: 0.114, a: 1.0 },
                panel: Color { r: 0.035, g: 0.092, b: 0.148, a: 0.97 },
                panel_solid: Color { r: 0.035, g: 0.092, b: 0.148, a: 1.0 },
                border: Color { r: 0.30, g: 0.62, b: 0.83, a: 0.80 },
                border_dim: Color { r: 0.30, g: 0.62, b: 0.83, a: 0.38 },
                text: Color { r: 0.91, g: 0.96, b: 1.0, a: 1.0 },
                muted: Color { r: 0.50, g: 0.68, b: 0.83, a: 1.0 },
                accent: Color { r: 0.35, g: 0.82, b: 1.0, a: 1.0 },
                accent_soft: Color { r: 0.35, g: 0.82, b: 1.0, a: 0.16 },
                hover: Color { r: 0.35, g: 0.82, b: 1.0, a: 0.10 },
                disabled: Color { r: 0.50, g: 0.68, b: 0.83, a: 0.42 },
                dim: Color { r: 0.010, g: 0.032, b: 0.058, a: 0.68 },
                rim: Color { r: 0.35, g: 0.82, b: 1.0, a: 0.85 },
                grid_minor: Color { r: 0.33, g: 0.62, b: 0.84, a: 0.10 },
                grid_major: Color { r: 0.40, g: 0.73, b: 0.94, a: 0.24 },
                grid_frame: Color { r: 0.45, g: 0.84, b: 1.0, a: 0.42 },
                grid_frame_inner: Color { r: 0.45, g: 0.84, b: 1.0, a: 0.20 },
                swatch_outline: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.35 },
            },
            // White Grey mirrors the ansa light theme: #ffffff sheet, #f4f4f4 surface,
            // #161616 text/accent, #525252 muted, #e0e0e0 hairline, #161616 selection wash.
            ThemeId::WhiteGrey => ThemeColors {
                dark: false,
                sheet: Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                panel: Color { r: 0.9569, g: 0.9569, b: 0.9569, a: 0.97 },
                panel_solid: Color { r: 0.9569, g: 0.9569, b: 0.9569, a: 1.0 },
                border: Color { r: 0.8784, g: 0.8784, b: 0.8784, a: 1.0 },
                border_dim: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 0.16 },
                text: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 1.0 },
                muted: Color { r: 0.3216, g: 0.3216, b: 0.3216, a: 1.0 },
                accent: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 1.0 },
                accent_soft: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 0.12 },
                hover: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 0.07 },
                disabled: Color { r: 0.3216, g: 0.3216, b: 0.3216, a: 0.38 },
                dim: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.66 },
                rim: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 0.85 },
                grid_minor: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 0.06 },
                grid_major: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 0.14 },
                grid_frame: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 0.32 },
                grid_frame_inner: Color { r: 0.0863, g: 0.0863, b: 0.0863, a: 0.14 },
                swatch_outline: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.30 },
            },
            // Black Grey: the canonical black monochrome palette shared with the website and
            // installer. Rune colors are LINEAR RGB and get gamma-encoded on output, so these
            // are the sRGB targets converted to linear:
            //   #050505 sheet, #111113 panels, #2a2a2c hairlines, #f5f5f5 text,
            //   #9e9ea2 muted, #fafafa accent, #ff8389 danger.
            ThemeId::BlackGrey => ThemeColors {
                dark: true,
                sheet: Color { r: 0.001518, g: 0.001518, b: 0.001518, a: 1.0 },
                panel: Color { r: 0.005605, g: 0.005605, b: 0.006512, a: 1.0 },
                panel_solid: Color { r: 0.005605, g: 0.005605, b: 0.006512, a: 1.0 },
                border: Color { r: 0.023153, g: 0.023153, b: 0.025187, a: 1.0 },
                border_dim: Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.16 },
                text: Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 1.0 },
                muted: Color { r: 0.341914, g: 0.341914, b: 0.361307, a: 1.0 },
                accent: Color { r: 0.955973, g: 0.955973, b: 0.955973, a: 1.0 },
                accent_soft: Color { r: 0.955973, g: 0.955973, b: 0.955973, a: 0.10 },
                hover: Color { r: 0.955973, g: 0.955973, b: 0.955973, a: 0.06 },
                disabled: Color { r: 0.341914, g: 0.341914, b: 0.361307, a: 0.38 },
                dim: Color { r: 0.001518, g: 0.001518, b: 0.001518, a: 0.70 },
                rim: Color { r: 0.955973, g: 0.955973, b: 0.955973, a: 0.85 },
                grid_minor: Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.03 },
                grid_major: Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.06 },
                grid_frame: Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.20 },
                grid_frame_inner: Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.08 },
                swatch_outline: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.35 },
            },
            ThemeId::BlueprintLight => ThemeColors {
                dark: false,
                sheet: Color { r: 0.91, g: 0.95, b: 0.99, a: 1.0 },
                panel: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.97 },
                panel_solid: Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                border: Color { r: 0.16, g: 0.44, b: 0.72, a: 0.75 },
                border_dim: Color { r: 0.16, g: 0.44, b: 0.72, a: 0.30 },
                text: Color { r: 0.04, g: 0.16, b: 0.30, a: 1.0 },
                muted: Color { r: 0.26, g: 0.45, b: 0.65, a: 1.0 },
                accent: Color { r: 0.02, g: 0.48, b: 0.85, a: 1.0 },
                accent_soft: Color { r: 0.02, g: 0.48, b: 0.85, a: 0.12 },
                hover: Color { r: 0.02, g: 0.48, b: 0.85, a: 0.07 },
                disabled: Color { r: 0.26, g: 0.45, b: 0.65, a: 0.38 },
                dim: Color { r: 0.88, g: 0.94, b: 0.99, a: 0.64 },
                rim: Color { r: 0.02, g: 0.48, b: 0.85, a: 0.85 },
                grid_minor: Color { r: 0.10, g: 0.40, b: 0.70, a: 0.11 },
                grid_major: Color { r: 0.10, g: 0.40, b: 0.70, a: 0.25 },
                grid_frame: Color { r: 0.08, g: 0.36, b: 0.62, a: 0.44 },
                grid_frame_inner: Color { r: 0.08, g: 0.36, b: 0.62, a: 0.20 },
                swatch_outline: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.32 },
            },
            ThemeId::Amber => ThemeColors {
                dark: true,
                sheet: Color { r: 0.055, g: 0.046, b: 0.036, a: 1.0 },
                panel: Color { r: 0.105, g: 0.088, b: 0.070, a: 0.97 },
                panel_solid: Color { r: 0.105, g: 0.088, b: 0.070, a: 1.0 },
                border: Color { r: 0.62, g: 0.46, b: 0.26, a: 0.78 },
                border_dim: Color { r: 0.62, g: 0.46, b: 0.26, a: 0.32 },
                text: Color { r: 0.97, g: 0.93, b: 0.85, a: 1.0 },
                muted: Color { r: 0.72, g: 0.62, b: 0.47, a: 1.0 },
                accent: Color { r: 1.0, g: 0.72, b: 0.28, a: 1.0 },
                accent_soft: Color { r: 1.0, g: 0.72, b: 0.28, a: 0.16 },
                hover: Color { r: 1.0, g: 0.72, b: 0.28, a: 0.09 },
                disabled: Color { r: 0.72, g: 0.62, b: 0.47, a: 0.38 },
                dim: Color { r: 0.025, g: 0.020, b: 0.015, a: 0.70 },
                rim: Color { r: 1.0, g: 0.72, b: 0.28, a: 0.85 },
                grid_minor: Color { r: 0.85, g: 0.64, b: 0.35, a: 0.08 },
                grid_major: Color { r: 0.90, g: 0.70, b: 0.40, a: 0.19 },
                grid_frame: Color { r: 0.95, g: 0.75, b: 0.45, a: 0.38 },
                grid_frame_inner: Color { r: 0.95, g: 0.75, b: 0.45, a: 0.17 },
                swatch_outline: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.38 },
            },
            ThemeId::Mint => ThemeColors {
                dark: false,
                sheet: Color { r: 0.915, g: 0.965, b: 0.940, a: 1.0 },
                panel: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.97 },
                panel_solid: Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                border: Color { r: 0.24, g: 0.48, b: 0.40, a: 0.72 },
                border_dim: Color { r: 0.24, g: 0.48, b: 0.40, a: 0.28 },
                text: Color { r: 0.05, g: 0.17, b: 0.14, a: 1.0 },
                muted: Color { r: 0.32, g: 0.49, b: 0.43, a: 1.0 },
                accent: Color { r: 0.02, g: 0.55, b: 0.42, a: 1.0 },
                accent_soft: Color { r: 0.02, g: 0.55, b: 0.42, a: 0.13 },
                hover: Color { r: 0.02, g: 0.55, b: 0.42, a: 0.08 },
                disabled: Color { r: 0.32, g: 0.49, b: 0.43, a: 0.38 },
                dim: Color { r: 0.88, g: 0.95, b: 0.92, a: 0.64 },
                rim: Color { r: 0.02, g: 0.55, b: 0.42, a: 0.85 },
                grid_minor: Color { r: 0.10, g: 0.45, b: 0.36, a: 0.10 },
                grid_major: Color { r: 0.10, g: 0.45, b: 0.36, a: 0.22 },
                grid_frame: Color { r: 0.10, g: 0.42, b: 0.34, a: 0.42 },
                grid_frame_inner: Color { r: 0.10, g: 0.42, b: 0.34, a: 0.19 },
                swatch_outline: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.32 },
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SaveTargetMode {
    FixedFolder,
    AskEveryTime,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ClipboardMode {
    AutoCopy,
    ButtonOnly,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AfterCaptureMode {
    OpenEditor,
    SaveDirectly,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WindowPickMode {
    List,
    Hover,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Settings {
    theme: ThemeId,
    grid: bool,
    window_shadow: bool,
    window_pick: WindowPickMode,
    save_target: SaveTargetMode,
    save_dir: Option<PathBuf>,
    clipboard: ClipboardMode,
    after_capture: AfterCaptureMode,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeId::BlackGrey,
            grid: true,
            window_shadow: true,
            window_pick: WindowPickMode::List,
            save_target: SaveTargetMode::FixedFolder,
            save_dir: None,
            clipboard: ClipboardMode::ButtonOnly,
            after_capture: AfterCaptureMode::OpenEditor,
        }
    }
}

fn home_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(home) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return PathBuf::from(home);
        }
        if let (Some(drive), Some(path)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH")) {
            let mut out = drive;
            out.push(path);
            return PathBuf::from(out);
        }
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn settings_path() -> PathBuf {
    platform::settings_path()
}

fn load_settings() -> Settings {
    let mut out = Settings::default();
    if let Ok(text) = std::fs::read_to_string(settings_path()) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "theme" => out.theme = ThemeId::from_id(v.trim()),
                    "grid" => out.grid = !matches!(v.trim(), "off" | "false" | "0"),
                    "window_shadow" => out.window_shadow = !matches!(v.trim(), "off" | "false" | "0"),
                    "window_pick" => {
                        out.window_pick = match v.trim() {
                            "hover" => WindowPickMode::Hover,
                            _ => WindowPickMode::List,
                        };
                    }
                    "save_target" => {
                        out.save_target = match v.trim() {
                            "ask" | "picker" => SaveTargetMode::AskEveryTime,
                            _ => SaveTargetMode::FixedFolder,
                        };
                    }
                    "save_dir" => {
                        let value = v.trim();
                        out.save_dir = if value.is_empty() { None } else { Some(PathBuf::from(value)) };
                    }
                    "clipboard" => {
                        out.clipboard = match v.trim() {
                            "auto" => ClipboardMode::AutoCopy,
                            _ => ClipboardMode::ButtonOnly,
                        };
                    }
                    "after_capture" => {
                        out.after_capture = match v.trim() {
                            "save" | "direct" => AfterCaptureMode::SaveDirectly,
                            _ => AfterCaptureMode::OpenEditor,
                        };
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

fn save_settings(settings: &Settings) {
    let path = settings_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = format!(
        "theme={}\ngrid={}\nwindow_shadow={}\nwindow_pick={}\nsave_target={}\nsave_dir={}\nclipboard={}\nafter_capture={}\n",
        settings.theme.id(),
        if settings.grid { "on" } else { "off" },
        if settings.window_shadow { "on" } else { "off" },
        match settings.window_pick {
            WindowPickMode::List => "list",
            WindowPickMode::Hover => "hover",
        },
        match settings.save_target {
            SaveTargetMode::FixedFolder => "fixed",
            SaveTargetMode::AskEveryTime => "ask",
        },
        settings.save_dir.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        match settings.clipboard {
            ClipboardMode::AutoCopy => "auto",
            ClipboardMode::ButtonOnly => "button",
        },
        match settings.after_capture {
            AfterCaptureMode::OpenEditor => "editor",
            AfterCaptureMode::SaveDirectly => "save",
        },
    );
    let _ = std::fs::write(path, text);
}

fn effective_save_dir(settings: &Settings) -> PathBuf {
    if settings.save_target == SaveTargetMode::FixedFolder {
        if let Some(dir) = &settings.save_dir {
            return dir.clone();
        }
    }
    screenshots_dir()
}

#[derive(Clone, Default)]
struct ImageBuf {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Pen,
    Marker,
    Rect,
    Arrow,
    Eraser,
}

#[derive(Clone)]
struct Annotation {
    tool: Tool,
    rgb: [u8; 3],
    width_px: f32,
    points: Vec<[f32; 2]>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Selecting,
    Editing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CaptureMode {
    Rectangle,
    Window,
    Fullscreen,
    Freeform,
}

impl CaptureMode {
    const ALL: [CaptureMode; 4] = [CaptureMode::Rectangle, CaptureMode::Window, CaptureMode::Fullscreen, CaptureMode::Freeform];

    fn id(self) -> &'static str {
        match self {
            CaptureMode::Rectangle => "rectangle",
            CaptureMode::Window => "window",
            CaptureMode::Fullscreen => "fullscreen",
            CaptureMode::Freeform => "freeform",
        }
    }

    fn label(self) -> &'static str {
        match self {
            CaptureMode::Rectangle => "RECTANGLE",
            CaptureMode::Window => "WINDOW",
            CaptureMode::Fullscreen => "FULL-SCREEN",
            CaptureMode::Freeform => "FREEFORM",
        }
    }
}

#[derive(Clone)]
struct WindowChoice {
    id: u64,
    app_id: String,
    title: String,
    tag: String,
    /// Physical desktop pixel bounds of the window.
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

struct Crop {
    img: ImageBuf,
    pixels: Pixels,
}

#[derive(Clone, Copy, Debug)]
struct EditorGeom {
    ox: f32,
    oy: f32,
    fit: f32,
    dw: f32,
    dh: f32,
}

type Handles = Arc<Mutex<Vec<(String, OverlayHandle<State>)>>>;
type OpenSettings = Arc<dyn Fn(&str) + Send + Sync>;
/// Hands a finished capture to the normal editor window (Windows/macOS): image + display DPI.
type EditorHandoff = Arc<dyn Fn(ImageBuf, f32) + Send + Sync>;

struct State {
    display_key: String,
    logical: (f32, f32),
    dpi: f32,
    /// Physical desktop pixel origin of this display (top-left).
    origin: (i32, i32),
    screen: ImageBuf,
    screen_pixels: Pixels,
    mode: Mode,
    sel_start: Option<[f32; 2]>,
    sel_rect: Option<[f32; 4]>,
    crop: Option<Crop>,
    annotations: Vec<Annotation>,
    redo: Vec<Annotation>,
    active: Option<usize>,
    tool: Tool,
    color_idx: usize,
    size_idx: usize,
    status: Option<String>,
    handles: Handles,
    quit: Arc<dyn Fn() + Send + Sync>,
    theme: ThemeColors,
    show_grid: bool,
    window_shadow: bool,
    window_pick: WindowPickMode,
    hover_window: Option<WindowChoice>,
    hover_cursor: Option<(i32, i32)>,
    save_mode: SaveTargetMode,
    save_dir: Option<PathBuf>,
    auto_copy: bool,
    direct_save: bool,
    open_settings: OpenSettings,
    capture_mode: CaptureMode,
    menu_open: bool,
    lasso: Vec<[f32; 2]>,
    lasso_live: LiveShape,
    lasso_dim: Pixels,
    lasso_dim_size: (u32, u32),
    window_choices: Vec<WindowChoice>,
    window_error: Option<String>,
    /// Present on Windows/macOS overlays: hands the capture to the normal editor window.
    open_editor: Option<EditorHandoff>,
}

impl State {
    #[allow(clippy::too_many_arguments)]
    fn new(
        display_key: String,
        origin: (i32, i32),
        dpi: f32,
        screen: ImageBuf,
        handles: Handles,
        quit: Arc<dyn Fn() + Send + Sync>,
        settings: Settings,
        open_settings: OpenSettings,
        open_editor: Option<EditorHandoff>,
        initial_mode: CaptureMode,
    ) -> Self {
        let dpi = if dpi > 0.1 { dpi } else { 1.0 };
        let logical = (screen.w as f32 / dpi, screen.h as f32 / dpi);
        let screen_pixels = Pixels::from_rgba(screen.w, screen.h, screen.rgba.clone());
        let theme = settings.theme.colors();
        let mask_w = ((logical.0 * 0.25).ceil() as u32).max(1);
        let mask_h = ((logical.1 * 0.25).ceil() as u32).max(1);
        let dim_rgba = lasso_dim_rgba(mask_w, mask_h, &[], logical.0, logical.1, theme.dim);
        let lasso_dim = Pixels::from_rgba(mask_w, mask_h, dim_rgba);
        let show_grid = settings.grid;
        let window_shadow = settings.window_shadow;
        let window_pick = settings.window_pick;
        let save_mode = settings.save_target;
        let save_dir = settings.save_dir.clone();
        let auto_copy = settings.clipboard == ClipboardMode::AutoCopy;
        let direct_save = settings.after_capture == AfterCaptureMode::SaveDirectly;
        let mut state = State {
            display_key,
            logical,
            dpi,
            origin,
            screen,
            screen_pixels,
            mode: Mode::Selecting,
            sel_start: None,
            sel_rect: None,
            crop: None,
            annotations: Vec::new(),
            redo: Vec::new(),
            active: None,
            tool: Tool::Pen,
            color_idx: 1,
            size_idx: 1,
            status: None,
            handles,
            quit,
            theme,
            show_grid,
            window_shadow,
            window_pick,
            hover_window: None,
            hover_cursor: None,
            save_mode,
            save_dir,
            auto_copy,
            direct_save,
            open_settings,
            capture_mode: initial_mode,
            menu_open: false,
            lasso: Vec::new(),
            lasso_live: LiveShape::new(Shape::new()),
            lasso_dim,
            lasso_dim_size: (mask_w, mask_h),
            window_choices: Vec::new(),
            window_error: None,
            open_editor,
        };
        if initial_mode == CaptureMode::Window {
            refresh_window_choices(&mut state);
        }
        state
    }
}

fn rgba(rgb: [u8; 3], a: f32) -> Color {
    Color { r: rgb[0] as f32 / 255.0, g: rgb[1] as f32 / 255.0, b: rgb[2] as f32 / 255.0, a }
}

fn width_for(tool: Tool, size_idx: usize, dpi: f32) -> f32 {
    let base = match tool {
        Tool::Pen => 3.2,
        Tool::Marker => 18.0,
        Tool::Rect | Tool::Arrow => 3.6,
        Tool::Eraser => 12.0,
    };
    let mult = [0.75_f32, 1.0, 1.5][size_idx.min(2)];
    (base * mult * dpi).max(1.5)
}

fn editor_geom(w: u32, h: u32, logical: (f32, f32)) -> EditorGeom {
    let (lw, lh) = logical;
    // Top band holds the toolbar (10..54), the meta line (60..74) and the figure tag (84..104),
    // so the preview always starts at 112 — none of the chrome can overlap the image.
    let top = 112.0_f32;
    let bottom = 56.0_f32;
    let side = 44.0_f32;
    let avail_w = (lw - side * 2.0).max(60.0);
    let avail_h = (lh - top - bottom).max(60.0);
    let fit = (avail_w / w as f32).min(avail_h / h as f32).min(1.0).max(0.01);
    let dw = w as f32 * fit;
    let dh = h as f32 * fit;
    let ox = ((lw - dw) * 0.5).max(0.0);
    let oy = top + ((avail_h - dh) * 0.5).max(0.0);
    EditorGeom { ox, oy, fit, dw, dh }
}

fn crop_image(img: &ImageBuf, x0: u32, y0: u32, x1: u32, y1: u32) -> ImageBuf {
    let x0 = x0.min(img.w.saturating_sub(1));
    let y0 = y0.min(img.h.saturating_sub(1));
    let x1 = x1.clamp(x0 + 1, img.w);
    let y1 = y1.clamp(y0 + 1, img.h);
    let w = x1 - x0;
    let h = y1 - y0;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in y0..y1 {
        let start = ((y * img.w + x0) * 4) as usize;
        let end = start + (w * 4) as usize;
        rgba.extend_from_slice(&img.rgba[start..end]);
    }
    ImageBuf { w, h, rgba }
}

fn decode_png(bytes: &[u8]) -> Result<ImageBuf, String> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|e| format!("PNG decode failed: {e}"))?;
    let rgba = image.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(ImageBuf { w, h, rgba: rgba.into_raw() })
}

fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

fn screenshots_dir() -> PathBuf {
    platform::screenshots_dir()
}

/// Converts Unix seconds to a UTC Snip_YYYY-MM-DD_HH-MM-SS.png filename without shelling out.
fn timestamp_name_from_unix(secs: i64) -> String {
    let secs = secs.max(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("Snip_{year:04}-{month:02}-{day:02}_{hour:02}-{minute:02}-{second:02}.png")
}

fn timestamp_name() -> String {
    if let Ok(now) = time::OffsetDateTime::now_local() {
        return format!(
            "Snip_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}.png",
            now.year(),
            u8::from(now.month()),
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        );
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    timestamp_name_from_unix(secs)
}

fn display_path(path: &std::path::Path) -> String {
    let home = home_dir().to_string_lossy().replace('\\', "/");
    let text = path.to_string_lossy().replace('\\', "/");
    if !home.is_empty() && text == home {
        return "~".to_owned();
    }
    let prefix = format!("{home}/");
    if text.starts_with(&prefix) { text.replacen(&prefix, "~/", 1) } else { text }
}

fn save_png_to_exact(s: &mut State, path: &std::path::Path, png: &[u8]) {
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            s.status = Some(format!("Could not create {}: {e}", display_path(parent)));
            return;
        }
    }
    match std::fs::write(path, png) {
        Ok(()) => s.status = Some(format!("Saved · {}", display_path(path))),
        Err(e) => s.status = Some(format!("Save failed: {e}")),
    }
}

fn save_png_to_folder(s: &mut State, dir: &std::path::Path, png: &[u8]) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        s.status = Some(format!("Could not create {}: {e}", display_path(dir)));
        return;
    }
    let stamp = timestamp_name();
    let mut path = dir.join(&stamp);
    let mut n = 2;
    while path.exists() {
        let stem = stamp.trim_end_matches(".png");
        path = dir.join(format!("{stem}_{n}.png"));
        n += 1;
    }
    save_png_to_exact(s, &path, png);
}

/// Fixed-folder save used by direct-save mode (and the default Save action). Uses the custom
/// folder only when save_target is FixedFolder; otherwise falls back to the OS default folder.
fn state_direct_save_dir(s: &State) -> PathBuf {
    if s.save_mode == SaveTargetMode::FixedFolder {
        if let Some(dir) = &s.save_dir {
            return dir.clone();
        }
    }
    screenshots_dir()
}

fn save_png(s: &mut State, png: &[u8]) {
    let dir = state_direct_save_dir(s);
    save_png_to_folder(s, &dir, png);
}

fn copy_action(s: &mut State) {
    match render_png(s) {
        Ok(png) => match platform::copy_png_to_clipboard(&png) {
            Ok(()) => s.status = Some("Copied to clipboard".to_owned()),
            Err(e) => s.status = Some(format!("Copy failed: {e}")),
        },
        Err(e) => s.status = Some(format!("Copy failed: {e}")),
    }
}

fn save_action_tx(s: &mut State, tx: &mut Tx) {
    if s.save_mode == SaveTargetMode::AskEveryTime {
        let mut options = FileDialogOptions::default();
        options.title = "Save screenshot".into();
        let preferred = s.save_dir.clone().filter(|_| s.save_mode == SaveTargetMode::FixedFolder).unwrap_or_else(screenshots_dir);
        options.directory = preferred.is_dir().then_some(preferred);
        options.file_name = Some(timestamp_name());
        options = options.filter("PNG image", &["png"]);
        tx.save_file(options, |s: &mut State, result, _tx| match result {
            Ok(Some(mut path)) => {
                if path.extension().and_then(|e| e.to_str()).is_none() {
                    path.set_extension("png");
                }
                match render_png(s) {
                    Ok(png) => save_png_to_exact(s, &path, &png),
                    Err(e) => s.status = Some(format!("Save failed: {e}")),
                }
            }
            Ok(None) => s.status = Some("Save canceled".to_owned()),
            Err(e) => s.status = Some(format!("Save dialog unavailable: {e}")),
        });
    } else {
        match render_png(s) {
            Ok(png) => save_png(s, &png),
            Err(e) => s.status = Some(format!("Save failed: {e}")),
        }
    }
}

fn direct_save(s: &mut State) -> bool {
    match render_png(s) {
        Ok(png) => {
            save_png(s, &png);
            s.status.as_deref().is_some_and(|status| status.starts_with("Saved"))
        }
        Err(e) => {
            s.status = Some(format!("Save failed: {e}"));
            false
        }
    }
}

fn undo_action(s: &mut State) {
    if let Some(a) = s.annotations.pop() {
        s.redo.push(a);
        s.status = None;
    }
}

fn redo_action(s: &mut State) {
    if let Some(a) = s.redo.pop() {
        s.annotations.push(a);
        s.status = None;
    }
}

fn tool_pen(s: &mut State) { choose_tool(s, Tool::Pen); }
fn tool_marker(s: &mut State) { choose_tool(s, Tool::Marker); }
fn tool_rect(s: &mut State) { choose_tool(s, Tool::Rect); }
fn tool_arrow(s: &mut State) { choose_tool(s, Tool::Arrow); }
fn tool_eraser(s: &mut State) { choose_tool(s, Tool::Eraser); }

fn choose_tool(s: &mut State, tool: Tool) {
    if tool == Tool::Marker && s.color_idx == 1 {
        s.color_idx = 2;
    } else if tool != Tool::Marker && s.tool == Tool::Marker && s.color_idx == 2 {
        s.color_idx = 1;
    }
    s.tool = tool;
    s.status = None;
}

fn arrow_geometry(a: &Annotation) -> Option<([f32; 2], [[f32; 2]; 3])> {
    let start = *a.points.first()?;
    let end = *a.points.last()?;
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.5 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let head = (a.width_px * 4.8).max(16.0).min(len * 0.8);
    let half = head * 0.58;
    let bx = end[0] - ux * head;
    let by = end[1] - uy * head;
    let line_end = [end[0] - ux * head * 0.55, end[1] - uy * head * 0.55];
    let tri = [
        end,
        [bx - uy * half, by + ux * half],
        [bx + uy * half, by - ux * half],
    ];
    Some((line_end, tri))
}

fn dist_point_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len2 = abx * abx + aby * aby;
    if len2 <= 0.0001 {
        return ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
    }
    let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len2).clamp(0.0, 1.0);
    let cx = a[0] + abx * t;
    let cy = a[1] + aby * t;
    ((p[0] - cx).powi(2) + (p[1] - cy).powi(2)).sqrt()
}

/// True when an eraser circle at capture-pixel point p touches the annotation's stroke.
fn annotation_hit(a: &Annotation, p: [f32; 2], radius: f32) -> bool {
    let pad = a.width_px * 0.5 + radius;
    match a.tool {
        Tool::Pen | Tool::Marker => {
            if a.points.len() == 1 {
                dist_point_segment(p, a.points[0], a.points[0]) <= pad
            } else {
                a.points.windows(2).any(|w| dist_point_segment(p, w[0], w[1]) <= pad)
            }
        }
        Tool::Rect => {
            if a.points.len() < 2 {
                return false;
            }
            let p0 = a.points[0];
            let p1 = *a.points.last().unwrap();
            let corners = [[p0[0], p0[1]], [p1[0], p0[1]], [p1[0], p1[1]], [p0[0], p1[1]]];
            (0..4).any(|i| dist_point_segment(p, corners[i], corners[(i + 1) % 4]) <= pad)
        }
        Tool::Arrow => {
            if let Some((line_end, tri)) = arrow_geometry(a) {
                dist_point_segment(p, a.points[0], line_end) <= pad
                    || (0..3).any(|i| dist_point_segment(p, tri[i], tri[(i + 1) % 3]) <= pad)
            } else {
                false
            }
        }
        Tool::Eraser => false,
    }
}

fn erase_annotations_at(s: &mut State, p: [f32; 2], radius: f32) {
    let mut kept = Vec::with_capacity(s.annotations.len());
    let mut removed = Vec::new();
    for a in s.annotations.drain(..) {
        if annotation_hit(&a, p, radius) {
            removed.push(a);
        } else {
            kept.push(a);
        }
    }
    s.annotations = kept;
    for a in removed {
        s.redo.push(a);
    }
    s.active = None;
}

fn annotations_shape(s: &State) -> Shape {
    annotations_shape_at(s, s.logical)
}

/// Builds the live ink overlay for a given editor body size. The windowed editor passes its
/// actual body size here so annotations line up with the scaled preview while drawing.
fn annotations_shape_at(s: &State, logical: (f32, f32)) -> Shape {
    let Some(crop) = &s.crop else { return Shape::new() };
    let g = editor_geom(crop.img.w, crop.img.h, logical);
    let mut shape = Shape::new();
    for a in &s.annotations {
        let alpha = if a.tool == Tool::Marker { 0.36 } else { 1.0 };
        let color = rgba(a.rgb, alpha);
        let w = a.width_px * g.fit;
        match a.tool {
            Tool::Pen | Tool::Marker => {
                if a.points.len() == 1 {
                    let p = a.points[0];
                    shape = shape.line(p, p, w, LineCap::Round, color);
                } else {
                    shape = shape.stroke(a.points.clone(), w, color);
                }
            }
            Tool::Rect => {
                if a.points.len() >= 2 {
                    let p0 = a.points[0];
                    let p1 = *a.points.last().unwrap();
                    let quad = [[p0[0], p0[1]], [p1[0], p0[1]], [p1[0], p1[1]], [p0[0], p1[1]]];
                    shape = shape.stroke_with(quad.to_vec(), true, w, LineCap::Round, color);
                }
            }
            Tool::Arrow => {
                if let Some((line_end, tri)) = arrow_geometry(a) {
                    let start = a.points[0];
                    shape = shape.line(start, line_end, w, LineCap::Round, color);
                    shape = shape.fill(tri.to_vec(), color);
                }
            }
            Tool::Eraser => {}
        }
    }
    shape.view_box(crop.img.w as f32, crop.img.h as f32)
}

fn render_png(s: &State) -> Result<Vec<u8>, String> {
    let crop = s.crop.as_ref().ok_or_else(|| "nothing captured yet".to_owned())?;
    let size = tiny_skia::IntSize::from_wh(crop.img.w, crop.img.h).ok_or_else(|| "invalid crop size".to_owned())?;
    let mut source = crop.img.rgba.clone();
    straight_to_premul(&mut source);
    let mut pixmap = tiny_skia::Pixmap::from_vec(source, size).ok_or_else(|| "could not create raster canvas".to_owned())?;
    for a in &s.annotations {
        let alpha: f32 = if a.tool == Tool::Marker { 0.36 } else { 1.0 };
        let mut paint = tiny_skia::Paint::default();
        paint.anti_alias = true;
        paint.set_color(tiny_skia::Color::from_rgba8(a.rgb[0], a.rgb[1], a.rgb[2], (alpha * 255.0).round() as u8));
        let stroke = tiny_skia::Stroke { width: a.width_px.max(0.5), line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        match a.tool {
            Tool::Pen | Tool::Marker => {
                let mut pb = tiny_skia::PathBuilder::new();
                if let Some(first) = a.points.first() {
                    pb.move_to(first[0], first[1]);
                    if a.points.len() == 1 {
                        pb.line_to(first[0] + 0.01, first[1]);
                    } else {
                        for p in a.points.iter().skip(1) {
                            pb.line_to(p[0], p[1]);
                        }
                    }
                    if let Some(path) = pb.finish() {
                        pixmap.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
                    }
                }
            }
            Tool::Rect => {
                if a.points.len() >= 2 {
                    let p0 = a.points[0];
                    let p1 = *a.points.last().unwrap();
                    let mut pb = tiny_skia::PathBuilder::new();
                    pb.move_to(p0[0], p0[1]);
                    pb.line_to(p1[0], p0[1]);
                    pb.line_to(p1[0], p1[1]);
                    pb.line_to(p0[0], p1[1]);
                    pb.close();
                    if let Some(path) = pb.finish() {
                        pixmap.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
                    }
                }
            }
            Tool::Eraser => {}
            Tool::Arrow => {
                if let Some((line_end, tri)) = arrow_geometry(a) {
                    let mut pb = tiny_skia::PathBuilder::new();
                    pb.move_to(a.points[0][0], a.points[0][1]);
                    pb.line_to(line_end[0], line_end[1]);
                    if let Some(path) = pb.finish() {
                        pixmap.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
                    }
                    let mut tb = tiny_skia::PathBuilder::new();
                    tb.move_to(tri[0][0], tri[0][1]);
                    tb.line_to(tri[1][0], tri[1][1]);
                    tb.line_to(tri[2][0], tri[2][1]);
                    tb.close();
                    if let Some(path) = tb.finish() {
                        pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                    }
                }
            }
        }
    }
    let mut rgba = pixmap.take();
    premul_to_straight(&mut rgba);
    encode_png(crop.img.w, crop.img.h, &rgba)
}

fn hide_peers_and_focus(s: &State) {
    if let Ok(handles) = s.handles.lock() {
        for (key, handle) in handles.iter() {
            if key != &s.display_key {
                handle.hide();
            }
        }
        for (key, handle) in handles.iter() {
            if key == &s.display_key {
                handle.request_keys();
            }
        }
    }
}

fn refresh_window_choices(s: &mut State) {
    match platform::window_choices() {
        Ok(list) => {
            s.window_choices = list;
            s.window_error = None;
        }
        Err(e) => {
            s.window_choices.clear();
            s.window_error = Some(e);
        }
    }
}

fn straight_to_premul(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a == 255 {
            continue;
        }
        px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
        px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
        px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
    }
}

fn premul_to_straight(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a == 255 {
            continue;
        }
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
            continue;
        }
        px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
        px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
        px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
    }
}

fn box_blur(src: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    if w == 0 || h == 0 || radius == 0 {
        return src.to_vec();
    }
    let win = (2 * radius + 1) as u32;
    let mut tmp = vec![0u8; w * h];
    for y in 0..h {
        let row = y * w;
        let mut sum = 0u32;
        for i in 0..=radius.min(w - 1) {
            sum += src[row + i] as u32;
        }
        for x in 0..w {
            tmp[row + x] = (sum / win) as u8;
            if x >= radius {
                sum -= src[row + x - radius] as u32;
            }
            let add = x + radius + 1;
            if add < w {
                sum += src[row + add] as u32;
            }
        }
    }
    let mut dst = vec![0u8; w * h];
    for x in 0..w {
        let mut sum = 0u32;
        for i in 0..=radius.min(h - 1) {
            sum += tmp[i * w + x] as u32;
        }
        for y in 0..h {
            dst[y * w + x] = (sum / win) as u8;
            if y >= radius {
                sum -= tmp[(y - radius) * w + x] as u32;
            }
            let add = y + radius + 1;
            if add < h {
                sum += tmp[add * w + x] as u32;
            }
        }
    }
    dst
}

/// Clips a window capture to the platform's rounded window geometry (niri's configured
/// geometry-corner-radius on Linux, standard window rounding on macOS and Windows 11). The
/// mask is antialiased and applied in physical pixels to the capture's alpha channel.
fn apply_rounded_window_corners(img: &mut ImageBuf, radius_logical: f32, dpi: f32) {
    let (w, h) = (img.w, img.h);
    if radius_logical <= 0.0 || w == 0 || h == 0 {
        return;
    }
    let scale = if dpi.is_finite() && dpi > 0.5 { dpi } else { 1.0 };
    let r = (radius_logical * scale).min(w as f32 / 2.0).min(h as f32 / 2.0);
    if r < 0.5 {
        return;
    }
    let ru = r.ceil() as u32;
    for cy in 0..ru {
        for cx in 0..ru {
            let dx = (r - (cx as f32 + 0.5)).max(0.0);
            let dy = (r - (cy as f32 + 0.5)).max(0.0);
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (r - dist + 0.5).clamp(0.0, 1.0);
            if cov >= 1.0 {
                continue;
            }
            let coords = [
                (cx, cy),
                (w - 1 - cx, cy),
                (cx, h - 1 - cy),
                (w - 1 - cx, h - 1 - cy),
            ];
            for (x, y) in coords {
                let idx = ((y * w + x) * 4 + 3) as usize;
                img.rgba[idx] = (img.rgba[idx] as f32 * cov).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Adds a soft drop shadow around a window capture (alpha-aware, so rounded corners cast a
/// rounded shadow instead of a square one). Returns a new RGBA image with transparent padding.
fn add_window_shadow(img: &ImageBuf, dpi: f32) -> ImageBuf {
    let (w, h) = (img.w as usize, img.h as usize);
    if w == 0 || h == 0 {
        return img.clone();
    }
    let scale = if dpi.is_finite() && dpi > 0.5 { dpi } else { 1.0 };
    let pad = (42.0 * scale).round().max(18.0) as usize;
    let offset = ((pad as f32) * 0.36).round().max(4.0) as usize;
    let out_w = w + pad * 2;
    let out_h = h + pad * 2 + offset;
    let mut mask = vec![0u8; out_w * out_h];
    for y in 0..h {
        for x in 0..w {
            mask[(y + pad + offset) * out_w + (x + pad)] = img.rgba[(y * w + x) * 4 + 3];
        }
    }
    let radius = (pad / 2).max(3);
    let blurred = box_blur(&box_blur(&mask, out_w, out_h, radius), out_w, out_h, radius);
    let strength = 0.72_f32;
    let mut out = vec![0u8; out_w * out_h * 4];
    for i in 0..out_w * out_h {
        let sx = i % out_w;
        let sy = i / out_w;
        let sa = ((blurred[i] as f32) * strength).round().clamp(0.0, 255.0) as u32;
        let (wr, wg, wb, wa) = if sx >= pad && sx < pad + w && sy >= pad && sy < pad + h {
            let wi = ((sy - pad) * w + (sx - pad)) * 4;
            (img.rgba[wi] as u32, img.rgba[wi + 1] as u32, img.rgba[wi + 2] as u32, img.rgba[wi + 3] as u32)
        } else {
            (0, 0, 0, 0)
        };
        let oa = wa + (sa * (255 - wa) + 127) / 255;
        if oa == 0 {
            continue;
        }
        let o = i * 4;
        out[o] = ((wr * wa + oa / 2) / oa).min(255) as u8;
        out[o + 1] = ((wg * wa + oa / 2) / oa).min(255) as u8;
        out[o + 2] = ((wb * wa + oa / 2) / oa).min(255) as u8;
        out[o + 3] = oa as u8;
    }
    ImageBuf { w: out_w as u32, h: out_h as u32, rgba: out }
}

fn freeform_crop(screen: &ImageBuf, lasso_view: &[[f32; 2]], logical: (f32, f32)) -> Option<ImageBuf> {
    if lasso_view.len() < 3 {
        return None;
    }
    let sx = screen.w as f32 / logical.0.max(1.0);
    let sy = screen.h as f32 / logical.1.max(1.0);
    let pts: Vec<[f32; 2]> = lasso_view.iter().map(|p| [p[0] * sx, p[1] * sy]).collect();
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in &pts {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    if !(max_x - min_x >= 2.0 && max_y - min_y >= 2.0) {
        return None;
    }
    let x0 = min_x.floor().clamp(0.0, screen.w as f32 - 1.0) as u32;
    let y0 = min_y.floor().clamp(0.0, screen.h as f32 - 1.0) as u32;
    let x1 = max_x.ceil().clamp((x0 + 1) as f32, screen.w as f32) as u32;
    let y1 = max_y.ceil().clamp((y0 + 1) as f32, screen.h as f32) as u32;
    let w = x1 - x0;
    let h = y1 - y0;
    let mut img = crop_image(screen, x0, y0, x1, y1);
    let mut pb = tiny_skia::PathBuilder::new();
    for (i, p) in pts.iter().enumerate() {
        let lx = p[0] - x0 as f32;
        let ly = p[1] - y0 as f32;
        if i == 0 {
            pb.move_to(lx, ly);
        } else {
            pb.line_to(lx, ly);
        }
    }
    pb.close();
    let path = pb.finish()?;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    paint.set_color(tiny_skia::Color::from_rgba8(255, 255, 255, 255));
    pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    let mask = pixmap.take();
    for i in 0..(w * h) as usize {
        img.rgba[i * 4 + 3] = mask[i * 4 + 3];
    }
    Some(img)
}

fn begin_editor_with_image(s: &mut State, img: ImageBuf, tx: &mut Tx) {
    let pixels = Pixels::from_rgba(img.w, img.h, img.rgba.clone());
    s.crop = Some(Crop { img, pixels });
    s.annotations.clear();
    s.redo.clear();
    s.active = None;
    s.sel_start = None;
    s.sel_rect = None;
    s.lasso.clear();
    s.lasso_live.set(Shape::new());
    update_lasso_dim(s);
    s.window_error = None;
    s.hover_window = None;
    s.hover_cursor = None;
    s.menu_open = false;
    s.mode = Mode::Editing;
    s.status = None;
    if s.direct_save {
        if s.auto_copy {
            copy_action(s);
        }
        if direct_save(s) {
            (s.quit)();
            return;
        }
        // Direct save failed: fall back to the editor instead of losing the capture.
    } else if s.auto_copy {
        copy_action(s);
    }
    // Windows/macOS: hand the capture to a normal resizable editor window and hide the overlays.
    if let Some(open) = s.open_editor.clone() {
        if let Some(crop) = &s.crop {
            open(crop.img.clone(), s.dpi);
            tx.instant();
            return;
        }
    }
    hide_peers_and_focus(s);
    tx.instant();
}

fn select_capture_mode(s: &mut State, mode: CaptureMode) {
    s.menu_open = false;
    s.capture_mode = mode;
    s.sel_start = None;
    s.sel_rect = None;
    s.lasso.clear();
    s.lasso_live.set(Shape::new());
    update_lasso_dim(s);
    s.window_error = None;
    s.hover_window = None;
    s.hover_cursor = None;
    if mode == CaptureMode::Window && s.window_pick == WindowPickMode::List {
        refresh_window_choices(s);
    }
}

/// While Window mode uses the hover picker, follows the pointer: maps the overlay point to a
/// physical desktop pixel and highlights the topmost real window underneath, if any.
fn update_window_hover(s: &mut State, x: f32, y: f32, tx: &mut Tx) {
    if s.mode != Mode::Selecting || s.capture_mode != CaptureMode::Window || s.window_pick != WindowPickMode::Hover {
        return;
    }
    // The top bar, its open mode menu and the hover hint are wew's own chrome, not targets.
    if s.menu_open || y < 96.0 {
        if s.hover_window.take().is_some() || s.hover_cursor.take().is_some() {
            tx.instant();
        }
        return;
    }
    let px = s.origin.0 + (x * s.dpi).round() as i32;
    let py = s.origin.1 + (y * s.dpi).round() as i32;
    if s.hover_cursor == Some((px, py)) {
        return;
    }
    s.hover_cursor = Some((px, py));
    match platform::window_at_point(px, py) {
        Ok(found) => {
            let changed = s.hover_window.as_ref().map(|w| w.id) != found.as_ref().map(|w| w.id);
            let had_error = s.window_error.take().is_some();
            s.hover_window = found;
            if changed || had_error {
                tx.instant();
            }
        }
        Err(e) => {
            let changed = s.hover_window.take().is_some() || s.window_error.as_deref() != Some(e.as_str());
            s.window_error = Some(e);
            if changed {
                tx.instant();
            }
        }
    }
}

/// Maps a hovered window's physical desktop bounds into this overlay's logical points, clipped
/// to the overlay. Returns None when the window is entirely on another display.
fn window_overlay_rect(choice: &WindowChoice, origin: (i32, i32), dpi: f32, logical: (f32, f32)) -> Option<[f32; 4]> {
    let dpi = if dpi > 0.1 { dpi } else { 1.0 };
    let x0 = (choice.x - origin.0) as f32 / dpi;
    let y0 = (choice.y - origin.1) as f32 / dpi;
    let x1 = x0 + choice.w as f32 / dpi;
    let y1 = y0 + choice.h as f32 / dpi;
    let cx0 = x0.max(0.0).min(logical.0);
    let cy0 = y0.max(0.0).min(logical.1);
    let cx1 = x1.max(0.0).min(logical.0);
    let cy1 = y1.max(0.0).min(logical.1);
    if cx1 - cx0 < 2.0 || cy1 - cy0 < 2.0 {
        return None;
    }
    Some([cx0, cy0, cx1 - cx0, cy1 - cy0])
}

fn begin_editor(s: &mut State, rect_view: Option<[f32; 4]>, tx: &mut Tx) {
    if s.mode == Mode::Editing {
        return;
    }
    let lw = s.logical.0.max(1.0);
    let lh = s.logical.1.max(1.0);
    let sx = s.screen.w as f32 / lw;
    let sy = s.screen.h as f32 / lh;
    let (x0, y0, x1, y1) = if let Some([x, y, w, h]) = rect_view {
        let a = (x * sx).floor().clamp(0.0, s.screen.w as f32 - 1.0) as u32;
        let b = (y * sy).floor().clamp(0.0, s.screen.h as f32 - 1.0) as u32;
        let c = ((x + w) * sx).ceil().clamp((a + 1) as f32, s.screen.w as f32) as u32;
        let d = ((y + h) * sy).ceil().clamp((b + 1) as f32, s.screen.h as f32) as u32;
        (a, b, c, d)
    } else {
        (0, 0, s.screen.w, s.screen.h)
    };
    let img = crop_image(&s.screen, x0, y0, x1, y1);
    begin_editor_with_image(s, img, tx);
}

/// Rasterizes the live freeform dim mask: everything is dimmed except the polygon interior.
fn lasso_dim_rgba(w: u32, h: u32, lasso: &[[f32; 2]], lw: f32, lh: f32, dim: Color) -> Vec<u8> {
    let r = (dim.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (dim.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (dim.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (dim.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    let Some(mut pixmap) = tiny_skia::Pixmap::new(w, h) else {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            out.extend_from_slice(&[r, g, b, a]);
        }
        return out;
    };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(tiny_skia::Color::from_rgba8(r, g, b, a));
    if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, w as f32, h as f32) {
        pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
    }
    if lasso.len() >= 3 && lw > 0.0 && lh > 0.0 {
        let mut pb = tiny_skia::PathBuilder::new();
        for (i, p) in lasso.iter().enumerate() {
            let x = p[0] / lw * w as f32;
            let y = p[1] / lh * h as f32;
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let mut clear = tiny_skia::Paint::default();
            clear.anti_alias = true;
            clear.blend_mode = tiny_skia::BlendMode::Clear;
            clear.set_color(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
            pixmap.fill_path(&path, &clear, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
    }
    let mut rgba = pixmap.take();
    premul_to_straight(&mut rgba);
    rgba
}

fn update_lasso_dim(s: &State) {
    let (mw, mh) = s.lasso_dim_size;
    let rgba = lasso_dim_rgba(mw, mh, &s.lasso, s.logical.0, s.logical.1, s.theme.dim);
    s.lasso_dim.set(mw, mh, rgba);
}

fn lasso_shape(lasso: &[[f32; 2]], th: ThemeColors, lw: f32, lh: f32) -> Shape {
    if lasso.is_empty() {
        return Shape::new();
    }
    let mut shape = Shape::new();
    if lasso.len() >= 2 {
        // Stroke only while drawing: filling a self-intersecting polygon live can flip regions
        // as the loop crosses itself, causing visible flicker. The filled mask is built once on
        // release with tiny-skia.
        shape = shape.stroke(lasso.to_vec(), 2.0, th.accent);
    } else {
        let p = lasso[0];
        shape = shape.line(p, p, 2.0, LineCap::Round, th.accent);
    }
    shape.view_box(lw, lh)
}

fn update_lasso_live(s: &State) {
    s.lasso_live.set(lasso_shape(&s.lasso, s.theme, s.logical.0, s.logical.1));
}

fn request_self_keys(s: &State) {
    if let Ok(handles) = s.handles.lock() {
        for (key, handle) in handles.iter() {
            if key == &s.display_key {
                handle.request_keys();
            }
        }
    }
}

fn on_select_drag(s: &mut State, d: &mut rune::Drag, tx: &mut Tx) {
    let lw = s.logical.0;
    let lh = s.logical.1;
    let clamp_pt = |x: f32, y: f32| [x.clamp(0.0, lw), y.clamp(0.0, lh)];
    let mode = s.capture_mode;
    if mode == CaptureMode::Window {
        if s.window_pick != WindowPickMode::Hover {
            return;
        }
        match d.phase {
            Phase::Down => request_self_keys(s),
            Phase::Move => update_window_hover(s, d.x, d.y, tx),
            Phase::Up => {
                let p = clamp_pt(d.x, d.y);
                update_window_hover(s, p[0], p[1], tx);
                if let Some(choice) = s.hover_window.clone() {
                    pick_window_choice(s, choice.id, tx);
                }
            }
        }
        return;
    }
    match d.phase {
        Phase::Down => {
            request_self_keys(s);
            let p = clamp_pt(d.x, d.y);
            match mode {
                CaptureMode::Rectangle => {
                    s.sel_start = Some(p);
                    s.sel_rect = Some([p[0], p[1], 0.0, 0.0]);
                }
                CaptureMode::Fullscreen => {}
                CaptureMode::Freeform => {
                    s.lasso.clear();
                    s.lasso.push(p);
                    update_lasso_live(s);
                    update_lasso_dim(s);
                    tx.live_only();
                    return;
                }
                CaptureMode::Window => {}
            }
        }
        Phase::Move => {
            let p = clamp_pt(d.x, d.y);
            match mode {
                CaptureMode::Rectangle => {
                    if let Some(start) = s.sel_start {
                        let x = start[0].min(p[0]);
                        let y = start[1].min(p[1]);
                        s.sel_rect = Some([x, y, (p[0] - start[0]).abs(), (p[1] - start[1]).abs()]);
                    }
                }
                CaptureMode::Freeform => {
                    if let Some(last) = s.lasso.last() {
                        let dx = p[0] - last[0];
                        let dy = p[1] - last[1];
                        if dx * dx + dy * dy >= 3.0 * 3.0 {
                            s.lasso.push(p);
                            update_lasso_live(s);
                            update_lasso_dim(s);
                        }
                    } else {
                        s.lasso.push(p);
                        update_lasso_live(s);
                        update_lasso_dim(s);
                    }
                    tx.live_only();
                    return;
                }
                CaptureMode::Fullscreen => {}
                CaptureMode::Window => {}
            }
        }
        Phase::Up => {
            let p = clamp_pt(d.x, d.y);
            match mode {
                CaptureMode::Rectangle => {
                    if let Some(start) = s.sel_start {
                        let x = start[0].min(p[0]);
                        let y = start[1].min(p[1]);
                        let w = (p[0] - start[0]).abs();
                        let h = (p[1] - start[1]).abs();
                        // Any real drag (width > 0 and height > 0) is a valid snip, even a
                        // 1-pixel slice. Only a click with no movement clears the selection.
                        if w > 0.0 && h > 0.0 {
                            begin_editor(s, Some([x, y, w, h]), tx);
                        } else {
                            // A single click in Rectangle mode just clears the selection; it
                            // must not capture the whole display. Use Enter for full screen.
                            s.sel_start = None;
                            s.sel_rect = None;
                            tx.instant();
                        }
                    }
                }
                CaptureMode::Fullscreen => {
                    begin_editor(s, None, tx);
                }
                CaptureMode::Freeform => {
                    if s.lasso.last().is_some_and(|last| {
                        let dx = p[0] - last[0];
                        let dy = p[1] - last[1];
                        dx * dx + dy * dy >= 1.0
                    }) {
                        s.lasso.push(p);
                    }
                    if let Some(img) = freeform_crop(&s.screen, &s.lasso, s.logical) {
                        begin_editor_with_image(s, img, tx);
                    } else {
                        s.lasso.clear();
                        s.lasso_live.set(Shape::new());
                        update_lasso_dim(s);
                        tx.instant();
                    }
                }
                CaptureMode::Window => {}
            }
        }
    }
}

fn on_editor_drag(s: &mut State, d: &mut rune::Drag, tx: &mut Tx) {
    on_editor_drag_at(s, d, tx, s.logical);
}

fn on_editor_drag_at(s: &mut State, d: &mut rune::Drag, tx: &mut Tx, logical: (f32, f32)) {
    let Some((cw, ch, g)) = s.crop.as_ref().map(|c| (c.img.w, c.img.h, editor_geom(c.img.w, c.img.h, logical))) else { return };
    let point = |x: f32, y: f32| -> [f32; 2] {
        [
            (x / g.fit).clamp(0.0, (cw.saturating_sub(1)) as f32),
            (y / g.fit).clamp(0.0, (ch.saturating_sub(1)) as f32),
        ]
    };
    // The eraser removes whole annotations that the pointer touches; erased items go onto the
    // redo stack so Undo brings them back.
    if s.tool == Tool::Eraser {
        if matches!(d.phase, Phase::Down | Phase::Move) {
            let p = point(d.x, d.y);
            let radius = width_for(Tool::Eraser, s.size_idx, s.dpi) * 0.75 + 3.0 * s.dpi;
            erase_annotations_at(s, p, radius);
            s.status = None;
            tx.instant();
        }
        return;
    }
    match d.phase {
        Phase::Down => {
            let p = point(d.x, d.y);
            let width = width_for(s.tool, s.size_idx, s.dpi);
            s.redo.clear();
            s.status = None;
            s.annotations.push(Annotation {
                tool: s.tool,
                rgb: PALETTE[s.color_idx.min(PALETTE.len() - 1)].0,
                width_px: width,
                points: vec![p, p],
            });
            s.active = Some(s.annotations.len() - 1);
        }
        Phase::Move | Phase::Up => {
            let Some(idx) = s.active else { return };
            let Some(a) = s.annotations.get_mut(idx) else { return };
            let p = point(d.x, d.y);
            match a.tool {
                Tool::Pen | Tool::Marker => {
                    if let Some(last) = a.points.last() {
                        let dx = p[0] - last[0];
                        let dy = p[1] - last[1];
                        if dx * dx + dy * dy >= 1.2 * 1.2 {
                            a.points.push(p);
                        }
                    } else {
                        a.points.push(p);
                    }
                }
                Tool::Rect | Tool::Arrow => {
                    if a.points.len() < 2 {
                        a.points.push(p);
                    } else {
                        let last = a.points.len() - 1;
                        a.points[last] = p;
                    }
                }
                Tool::Eraser => {}
            }
            if d.phase == Phase::Up {
                let remove = if d.cancelled() {
                    true
                } else if let Some(a) = s.annotations.get(idx) {
                    match a.tool {
                        Tool::Rect | Tool::Arrow => {
                            if a.points.len() < 2 {
                                true
                            } else {
                                let p0 = a.points[0];
                                let p1 = *a.points.last().unwrap();
                                let dx = p1[0] - p0[0];
                                let dy = p1[1] - p0[1];
                                dx * dx + dy * dy < 2.5 * 2.5
                            }
                        }
                        _ => false,
                    }
                } else {
                    true
                };
                if remove {
                    s.annotations.remove(idx);
                }
                s.active = None;
                tx.instant();
            }
        }
    }
}

fn tint(c: Color, scale: f32) -> Color {
    Color { a: c.a * scale, ..c }
}

fn blueprint_grid(w: f32, h: f32, strength: f32, th: ThemeColors) -> Shape {
    let step = 24.0_f32;
    let minor = tint(th.grid_minor, strength);
    let major = tint(th.grid_major, strength);
    let frame = tint(th.grid_frame, strength);
    let frame_inner = tint(th.grid_frame_inner, strength);
    let mut shape = Shape::new();
    let mut i = 0usize;
    let mut x = 0.0_f32;
    while x <= w + 0.01 {
        let (color, width) = if i % 5 == 0 { (major, 1.0_f32) } else { (minor, 0.6_f32) };
        shape = shape.line([x, 0.0], [x, h], width, LineCap::Butt, color);
        x += step;
        i += 1;
    }
    i = 0;
    let mut y = 0.0_f32;
    while y <= h + 0.01 {
        let (color, width) = if i % 5 == 0 { (major, 1.0_f32) } else { (minor, 0.6_f32) };
        shape = shape.line([0.0, y], [w, y], width, LineCap::Butt, color);
        y += step;
        i += 1;
    }
    let inset = 12.0_f32;
    shape = shape.stroke_with(
        vec![[inset, inset], [w - inset, inset], [w - inset, h - inset], [inset, h - inset]],
        true,
        1.0,
        LineCap::Butt,
        frame,
    );
    let inset2 = 17.0_f32;
    shape = shape.stroke_with(
        vec![[inset2, inset2], [w - inset2, inset2], [w - inset2, h - inset2], [inset2, h - inset2]],
        true,
        0.7,
        LineCap::Butt,
        frame_inner,
    );
    shape.view_box(w, h)
}

fn mode_hint(mode: CaptureMode) -> &'static str {
    match mode {
        CaptureMode::Rectangle => "DRAG TO SNIP  //  ENTER: FULL SCREEN  //  ESC / RIGHT-CLICK: CANCEL",
        CaptureMode::Window => "PICK A WINDOW  //  CAPTURE BY WINDOW  //  ESC / RIGHT-CLICK: CANCEL",
        CaptureMode::Fullscreen => "CLICK OR ENTER: CAPTURE THIS DISPLAY  //  ESC / RIGHT-CLICK: CANCEL",
        CaptureMode::Freeform => "DRAW A LOOP AROUND THE AREA  //  ESC / RIGHT-CLICK: CANCEL",
    }
}

fn mode_menu(s: &State) -> El {
    let th = s.theme;
    let mut menu = col().key("mode-menu").w(236.0).padding(4.0).gap(2.0).fill(th.panel_solid).border(1.0, th.border);
    for mode in CaptureMode::ALL {
        let selected = mode == s.capture_mode;
        menu = menu.child(
            el().key(format!("mode-{}", mode.id())).hit().focusable(true).role("menuitemradio")
                .label(format!("{} capture mode", mode.label())).checked(selected)
                .w_full().h(30.0).px(9.0).items_center()
                .fill(if selected { th.accent_soft } else { CLEAR })
                .border(1.0, if selected { th.accent } else { CLEAR })
                .hover(th.hover).cursor(Cursor::Pointer)
                .on_press(move |s: &mut State, _tx: &mut Tx| select_capture_mode(s, mode))
                .child(row().gap(8.0).items_center()
                    .child(el().size(5.0, 5.0).fill(if selected { th.accent } else { th.muted }))
                    .child(text(mode.label()).font(type_::LABEL).color(if selected { th.accent } else { th.text }))),
        );
    }
    menu
}

fn selection_top_bar(s: &State) -> El {
    let th = s.theme;
    let mode_label = format!("MODE: {}", s.capture_mode.label());
    let mode_btn = el().key("mode-button").hit().focusable(true).role("button").label("Capture mode")
        .h(28.0).px(9.0).center()
        .fill(if s.menu_open { th.accent_soft } else { CLEAR })
        .border(1.0, if s.menu_open { th.accent } else { th.border })
        .hover(th.hover).cursor(Cursor::Pointer)
        .on_press(|s: &mut State, _tx: &mut Tx| s.menu_open = !s.menu_open)
        .child(row().items_center().gap(7.0)
            .child(text(mode_label).font(type_::LABEL).color(if s.menu_open { th.accent } else { th.text }))
            .child(icon(&ICON_CHEVRON_DOWN, 10.0).color(if s.menu_open { th.accent } else { th.text })));
    let bar = row().key("snip-topbar").hit().items_center().gap(8.0).h(40.0).px(8.0)
        .fill(th.panel).border(1.0, th.border)
        .child(mode_btn)
        .child(el().size(1.0, 20.0).fill(th.border_dim))
        .child(text(mode_hint(s.capture_mode)).font(type_::LABEL).color(th.text))
        .child(el().size(1.0, 20.0).fill(th.border_dim))
        .child(
            el().key("overlay-settings").hit().focusable(true).role("button").label("Settings")
                .h(28.0).px(9.0).center().fill(CLEAR).border(1.0, th.border)
                .hover(th.hover).cursor(Cursor::Pointer)
                .on_press(|s: &mut State, _tx: &mut Tx| (s.open_settings)(&s.display_key))
                .child(text("SETTINGS").font(type_::LABEL).color(th.text)),
        )
        .child(
            el().key("overlay-cancel").hit().focusable(true).role("button").label("Cancel snip")
                .h(28.0).px(9.0).center().fill(CLEAR).border(1.0, th.border)
                .hover(th.accent_soft).cursor(Cursor::Pointer)
                .on_press(|s: &mut State, _tx: &mut Tx| (s.quit)())
                .child(text("CANCEL").font(type_::LABEL).color(th.text)),
        );
    let mut stack = col().key("snip-topbar-stack").gap(4.0).items_start().child(bar);
    if s.menu_open {
        stack = stack.child(mode_menu(s));
    }
    row().key("snip-topbar-wrap").pin(Some(0.0), Some(18.0), None, None).w(s.logical.0).justify_center().items_start().child(stack)
}

fn size_badge_at(x: f32, y: f32, w: f32, h: f32, lw: f32, lh: f32, sx: f32, sy: f32, th: ThemeColors) -> El {
    let pw = (w * sx).round().max(1.0) as u32;
    let ph = (h * sy).round().max(1.0) as u32;
    let badge_w = 132.0_f32;
    let badge_h = 28.0_f32;
    let bx = (x + 10.0).clamp(8.0, (lw - badge_w - 8.0).max(8.0));
    let by = if y + h + 36.0 <= lh { y + h + 10.0 }
        else if y >= 38.0 { y - badge_h - 10.0 }
        else { y + 10.0 };
    el().key("size-badge").pin(Some(bx), Some(by), None, None).h(badge_h).px(10.0).center()
        .fill(th.panel_solid).border(1.0, th.border)
        .child(text(format!("{pw} x {ph} PX")).font(type_::LABEL).color(th.accent))
}

fn pick_window_choice(s: &mut State, id: u64, tx: &mut Tx) {
    match platform::capture_window(id, s.dpi) {
        Ok((mut img, radius, window_dpi)) => {
            apply_rounded_window_corners(&mut img, radius, window_dpi);
            if s.window_shadow {
                img = add_window_shadow(&img, window_dpi);
            }
            begin_editor_with_image(s, img, tx);
        }
        Err(e) => {
            s.window_error = Some(e);
        }
    }
}

fn window_panel(s: &State) -> El {
    let th = s.theme;
    let width = (s.logical.0 - 80.0).clamp(360.0, 680.0);
    let mut panel = col().key("window-panel").w(width).padding(12.0).gap(8.0).fill(th.panel).border(1.0, th.border);
    panel = panel.child(
        row().w_full().items_center().gap(8.0)
            .child(el().size(6.0, 6.0).fill(th.accent))
            .child(text("WINDOW CAPTURE // SELECT A TARGET").font(type_::LABEL).color(th.accent))
            .child(el().grow(1.0).h(1.0).fill(th.border_dim))
            .child(text(format!("{} FOUND", s.window_choices.len())).font(type_::LABEL).color(th.muted)),
    );
    if let Some(err) = &s.window_error {
        panel = panel.child(
            el().w_full().padding(8.0).fill(th.accent_soft).border(1.0, th.border)
                .child(text(err.clone()).font(type_::LABEL).color(th.text).wrap()),
        );
    } else if s.window_choices.is_empty() {
        panel = panel.child(text("NO CAPTURABLE WINDOWS ON THIS WORKSPACE").font(type_::LABEL).color(th.muted));
    } else {
        for (i, choice) in s.window_choices.iter().enumerate() {
            let id = choice.id;
            let tag = choice.tag.clone();
            let app = choice.app_id.to_uppercase();
            let title = choice.title.clone();
            panel = panel.child(
                el().key(format!("window-choice-{id}")).hit().focusable(true).role("button")
                    .label(format!("Capture {title}"))
                    .w_full().padding(9.0).gap(8.0).items_center()
                    .fill(CLEAR).border(1.0, th.border_dim).hover(th.hover).cursor(Cursor::Pointer)
                    .on_press(move |s: &mut State, tx: &mut Tx| pick_window_choice(s, id, tx))
                    .child(el().size(22.0, 22.0).center().border(1.0, th.border_dim)
                        .child(text(format!("{:02}", i + 1)).font(type_::LABEL).color(th.muted)))
                    .child(col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(format!("{app}  //  {tag}")).font(type_::LABEL).color(th.accent))
                        .child(text(title).font(type_::LABEL).color(th.text).truncate()))
                    .child(text("CAPTURE").font(type_::LABEL).color(th.muted)),
            );
        }
    }
    row().key("window-panel-wrap").pin(Some(0.0), Some(88.0), None, None).w(s.logical.0).justify_center().items_start().child(panel)
}

fn selection_view(s: &State) -> El {
    let lw = s.logical.0;
    let lh = s.logical.1;
    let th = s.theme;
    let hover_picking = s.capture_mode == CaptureMode::Window && s.window_pick == WindowPickMode::Hover;
    let mut stage = el().key("stage").w_full().h_full().hit()
        .cursor(if hover_picking { Cursor::Pointer } else { Cursor::Crosshair })
        .on_drag(on_select_drag)
        .on_pointer_move_local(|s: &mut State, p, tx| update_window_hover(s, p.window_x, p.window_y, tx))
        .on_secondary_press(|s: &mut State, _p, _tx| (s.quit)())
        .child(el().key("screen").pin(Some(0.0), Some(0.0), None, None).size(lw, lh).pixels(&s.screen_pixels));
    let grid = || canvas(blueprint_grid(lw, lh, 0.85, th)).key("bp-grid").pin(Some(0.0), Some(0.0), None, None).size(lw, lh);
    let sx = s.screen.w as f32 / lw.max(1.0);
    let sy = s.screen.h as f32 / lh.max(1.0);
    let mut dragging = false;
    match s.capture_mode {
        CaptureMode::Rectangle => {
            // No tint over the frozen screenshot: the user must see the real screen colours
            // while choosing a region. Only the outline, handles and size badge are drawn.
            if s.show_grid {
                stage = stage.child(grid());
            }
            if let Some([x, y, w, h]) = s.sel_rect {
                if w > 1.0 && h > 1.0 {
                    dragging = true;
                    stage = stage.child(el().key("selection").pin(Some(x), Some(y), None, None).size(w, h).border(2.0, th.accent));
                    // Corner handles are hidden on very thin selections so they do not pile
                    // up on top of each other (and on top of the size badge).
                    if w >= 24.0 && h >= 24.0 {
                        for (i, (hx, hy)) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].into_iter().enumerate() {
                            stage = stage.child(
                                el().key(format!("handle-{i}")).pin(Some(hx - 4.5), Some(hy - 4.5), None, None)
                                    .size(9.0, 9.0).fill(th.sheet).border(1.5, th.accent),
                            );
                        }
                    }
                    stage = stage.child(size_badge_at(x, y, w, h, lw, lh, sx, sy, th));
                }
            }
        }
        CaptureMode::Fullscreen => {
            if s.show_grid {
                stage = stage.child(grid());
            }
        }
        CaptureMode::Window => {
            if s.show_grid {
                stage = stage.child(grid());
            }
            if s.window_pick == WindowPickMode::Hover {
                if let Some(choice) = &s.hover_window {
                    if let Some([x, y, w, h]) = window_overlay_rect(choice, s.origin, s.dpi, s.logical) {
                        stage = stage.child(
                            el().key("hover-window").pin(Some(x), Some(y), None, None).size(w, h).border(2.0, th.accent),
                        );
                        let label = format!("{}  //  CLICK TO CAPTURE", choice.app_id.to_uppercase());
                        let badge_w = (label.chars().count() as f32 * 7.4 + 24.0).clamp(140.0, 460.0);
                        let by = if y >= 40.0 {
                            y - 34.0
                        } else if y + h + 40.0 <= lh {
                            y + h + 6.0
                        } else {
                            y + 6.0
                        };
                        let bx = x.min((lw - badge_w - 8.0).max(8.0)).max(8.0);
                        stage = stage.child(
                            el().key("hover-window-label").pin(Some(bx), Some(by), None, None).h(28.0).px(10.0).center()
                                .fill(th.panel_solid).border(1.0, th.accent)
                                .child(text(label).font(type_::LABEL).color(th.accent)),
                        );
                    }
                }
            }
        }
        CaptureMode::Freeform => {
            // Only the live loop outline: no dim mask, so the frozen screenshot keeps its
            // true colours while drawing.
            if s.show_grid {
                stage = stage.child(grid());
            }
            stage = stage.child(canvas_live(&s.lasso_live).key("lasso-live").pin(Some(0.0), Some(0.0), None, None).size(lw, lh));
        }
    }
    let grid_label = if s.show_grid { "GRID 24 PT // FROZEN" } else { "GRID OFF // FROZEN" };
    let hide_bar = dragging && matches!(s.capture_mode, CaptureMode::Rectangle);
    let mut root = el().key("select-root").w_full().h_full().child(stage);
    if s.capture_mode == CaptureMode::Window {
        if s.window_pick == WindowPickMode::List {
            root = root.child(window_panel(s));
        } else if !s.menu_open {
            root = root.child(
                row().key("hover-hint-wrap").pin(Some(0.0), Some(66.0), None, None).w(lw).justify_center().items_start()
                    .child(el().key("hover-hint").h(28.0).px(10.0).center().fill(th.panel_solid).border(1.0, th.border)
                        .child(text("HOVER OVER A WINDOW  //  CLICK TO CAPTURE  //  ESC: CANCEL").font(type_::LABEL).color(th.text))),
            );
        }
    }
    if !hide_bar {
        root = root.child(selection_top_bar(s));
    }
    root.child(
        row().key("selection-meta").pin(Some(0.0), Some(30.0), None, None).w(lw).px(26.0).items_center().justify_between()
            .child(text("WEW // SELECT").font(type_::LABEL).color(th.muted))
            .child(text(grid_label.to_owned()).font(type_::LABEL).color(th.muted)),
    )
}

fn toolbar_button(key: &str, label: &str, selected: bool, enabled: bool, th: ThemeColors, action: fn(&mut State)) -> El {
    let fg = if !enabled { th.disabled } else if selected { th.accent } else { th.text };
    el().key(key.to_owned()).hit().focusable(true).role("button").label(label.to_owned())
        .h(32.0).px(9.0).center()
        .fill(if selected { th.accent_soft } else { CLEAR })
        .border(1.0, if selected { th.accent } else { CLEAR })
        .hover(if selected { th.accent_soft } else { th.hover })
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State| {
            if enabled {
                action(s);
            }
        })
        .child(text(label.to_owned()).font(type_::LABEL).color(fg))
}

fn color_dot(i: usize, selected: bool, th: ThemeColors) -> El {
    let (rgb, name) = PALETTE[i];
    el().key(format!("color-{i}")).hit().role("button").label(name.to_owned())
        .size(28.0, 28.0).center()
        .fill(if selected { th.accent_soft } else { CLEAR })
        .border(1.0, if selected { th.accent } else { CLEAR })
        .hover(th.hover).cursor(Cursor::Pointer)
        .on_press(move |s: &mut State| {
            s.color_idx = i;
            s.status = None;
        })
        .child(el().size(14.0, 14.0).fill(rgba(rgb, 1.0)).border(1.0, th.swatch_outline))
}

fn size_dot(i: usize, selected: bool, th: ThemeColors) -> El {
    let d = [6.0_f32, 10.0, 14.0][i.min(2)];
    let name = ["Small", "Medium", "Large"][i.min(2)];
    el().key(format!("size-{i}")).hit().role("button").label(name.to_owned())
        .size(28.0, 28.0).center()
        .fill(if selected { th.accent_soft } else { CLEAR })
        .border(1.0, if selected { th.accent } else { CLEAR })
        .hover(th.hover).cursor(Cursor::Pointer)
        .on_press(move |s: &mut State| {
            s.size_idx = i.min(2);
            s.status = None;
        })
        .child(el().size(d, d).fill(if selected { th.accent } else { th.text }))
}

fn sep(th: ThemeColors) -> El {
    el().size(1.0, 20.0).fill(th.border_dim)
}

fn toolbar(s: &State) -> El {
    let th = s.theme;
    let mut bar = row().key("toolbar").items_center().gap(4.0).padding(6.0)
        .fill(th.panel).border(1.0, th.border);
    bar = bar
        .child(toolbar_button("tool-pen", "PEN", s.tool == Tool::Pen, true, th, tool_pen))
        .child(toolbar_button("tool-marker", "MARKER", s.tool == Tool::Marker, true, th, tool_marker))
        .child(toolbar_button("tool-rect", "RECT", s.tool == Tool::Rect, true, th, tool_rect))
        .child(toolbar_button("tool-arrow", "ARROW", s.tool == Tool::Arrow, true, th, tool_arrow))
        .child(toolbar_button("tool-eraser", "ERASER", s.tool == Tool::Eraser, true, th, tool_eraser))
        .child(sep(th));
    for i in 0..PALETTE.len() {
        bar = bar.child(color_dot(i, s.color_idx == i, th));
    }
    bar = bar.child(sep(th));
    for i in 0..3 {
        bar = bar.child(size_dot(i, s.size_idx == i, th));
    }
    bar = bar.child(sep(th))
        .child(toolbar_button("undo", "UNDO", false, !s.annotations.is_empty(), th, undo_action))
        .child(toolbar_button("redo", "REDO", false, !s.redo.is_empty(), th, redo_action))
        .child(sep(th))
        .child(toolbar_button("copy", "COPY", true, true, th, copy_action))
        .child(
            el().key("save").hit().focusable(true).role("button").label("Save")
                .h(32.0).px(9.0).center().fill(th.accent_soft).border(1.0, th.accent)
                .hover(th.accent_soft).cursor(Cursor::Pointer)
                .on_press(|s: &mut State, tx: &mut Tx| save_action_tx(s, tx))
                .child(text("SAVE").font(type_::LABEL).color(th.accent)),
        )
        .child(
            el().key("settings").hit().focusable(true).role("button").label("Settings")
                .h(32.0).px(9.0).center().fill(CLEAR).border(1.0, th.border)
                .hover(th.hover).cursor(Cursor::Pointer)
                .on_press(|s: &mut State, _tx: &mut Tx| (s.open_settings)(&s.display_key))
                .child(text("SETTINGS").font(type_::LABEL).color(th.text)),
        )
        .child(
            el().key("close").hit().focusable(true).role("button").label("Close")
                .h(32.0).px(9.0).center().fill(CLEAR).border(1.0, th.border)
                .hover(th.accent_soft).cursor(Cursor::Pointer)
                .on_press(|s: &mut State, _tx: &mut Tx| (s.quit)())
                .child(text("CLOSE").font(type_::LABEL).color(th.text)),
        );
    bar
}

fn corner_mark(key: &str, x: f32, y: f32, th: ThemeColors) -> El {
    el().key(key.to_owned()).pin(Some(x), Some(y), None, None).size(5.0, 5.0).fill(th.accent)
}

fn editor_view(s: &State) -> El {
    let lw = s.logical.0;
    let lh = s.logical.1;
    let th = s.theme;
    let Some(crop) = &s.crop else {
        return el().key("editor-root").w_full().h_full().fill(th.sheet);
    };
    let g = editor_geom(crop.img.w, crop.img.h, s.logical);
    let ink = annotations_shape(s);
    let image = el().key("editor-image").pin(Some(g.ox), Some(g.oy), None, None)
        .size(g.dw, g.dh).hit().clip_soft(0.0).cursor(Cursor::Crosshair)
        .on_drag(on_editor_drag)
        .on_secondary_press(|s: &mut State, _p, _tx| (s.quit)())
        .child(el().key("editor-pixels").pin(Some(0.0), Some(0.0), None, None).size(g.dw, g.dh).pixels(&crop.pixels))
        .child(canvas(ink).key("editor-ink").pin(Some(0.0), Some(0.0), None, None).size(g.dw, g.dh));
    let fig = format!("FIG.01 // {} x {} PX // {} OPS", crop.img.w, crop.img.h, s.annotations.len());
    let fig_y = (g.oy - 26.0).max(84.0);
    let footer = if let Some(status) = &s.status {
        format!("STATUS // {status}")
    } else {
        format!(
            "SRC {} x {} PX  //  {}+C COPY  //  {}+S SAVE  //  {}+Z UNDO  //  ESC / RIGHT-CLICK CLOSE",
            crop.img.w, crop.img.h, platform::PRIMARY_MOD, platform::PRIMARY_MOD, platform::PRIMARY_MOD
        )
    };
    let footer_el = el().key("footer-bar").h(30.0).px(12.0).center()
        .fill(th.panel)
        .border(1.0, if s.status.is_some() { th.accent } else { th.border_dim })
        .child(text(footer).font(type_::LABEL).color(if s.status.is_some() { th.accent } else { th.muted }));
    let mode = if th.dark { "DARK" } else { "LIGHT" };
    let grid_label = if s.show_grid { format!("GRID 24 PT // {mode}") } else { format!("GRID OFF // {mode}") };
    let mut root = el().key("editor-root").w_full().h_full().fill(th.sheet)
        .on_secondary_press(|s: &mut State, _p, _tx| (s.quit)());
    if s.show_grid {
        root = root.child(canvas(blueprint_grid(lw, lh, 0.9, th)).key("bp-grid").pin(Some(0.0), Some(0.0), None, None).size(lw, lh));
    }
    root = root
        .child(
            row().key("editor-grid-meta").pin(None, Some(10.0), Some(26.0), None).h(44.0).items_center()
                .child(text(grid_label).font(type_::LABEL).color(th.muted)),
        )
        .child(el().key("fig-tag").pin(Some(g.ox), Some(fig_y), None, None).h(20.0).px(6.0).center()
            .fill(th.panel_solid).border(1.0, th.border_dim)
            .child(text(fig).font(type_::LABEL).color(th.muted)))
        .child(el().key("image-frame-outer").pin(Some(g.ox - 6.0), Some(g.oy - 6.0), None, None)
            .size(g.dw + 12.0, g.dh + 12.0).border(1.0, th.border_dim))
        .child(el().key("image-rim").pin(Some(g.ox), Some(g.oy), None, None).size(g.dw, g.dh).border(1.0, th.rim))
        .child(image)
        .child(corner_mark("mark-tl", g.ox - 8.5, g.oy - 8.5, th))
        .child(corner_mark("mark-tr", g.ox + g.dw + 3.5, g.oy - 8.5, th))
        .child(corner_mark("mark-bl", g.ox - 8.5, g.oy + g.dh + 3.5, th))
        .child(corner_mark("mark-br", g.ox + g.dw + 3.5, g.oy + g.dh + 3.5, th))
        .child(row().key("toolbar-wrap").pin(Some(0.0), Some(10.0), None, None).w(lw).justify_center().items_center().child(toolbar(s)));
    root = root.child(row().key("footer-wrap").pin(Some(0.0), Some(lh - 42.0), None, None).w(lw).justify_center().items_center().child(footer_el));
    root
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    match s.mode {
        Mode::Selecting => selection_view(s),
        Mode::Editing => editor_view(s),
    }
}

fn is_shortcut(ev: &KeyEvent, c: char) -> bool {
    if ev.is_command(c) {
        return true;
    }
    if matches!(&ev.key, Key::Text(t) if t.chars().next().is_some_and(|k| k.eq_ignore_ascii_case(&c))) {
        return ev.mods.cmd || ev.mods.ctrl;
    }
    false
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if std::env::var_os("WEW_DEBUG_KEYS").is_some() {
        eprintln!("wew key: {:?} mods={:?}", ev.key, ev.mods);
    }
    match s.mode {
        Mode::Selecting => match &ev.key {
            Key::Escape => {
                if s.menu_open {
                    s.menu_open = false;
                } else {
                    (s.quit)();
                }
                true
            }
            Key::Enter => {
                if s.menu_open {
                    s.menu_open = false;
                    true
                } else if matches!(s.capture_mode, CaptureMode::Fullscreen | CaptureMode::Rectangle) {
                    begin_editor(s, None, tx);
                    true
                } else {
                    false
                }
            }
            _ => false,
        },
        Mode::Editing => {
            if is_shortcut(ev, 'c') {
                copy_action(s);
                true
            } else if is_shortcut(ev, 's') {
                save_action_tx(s, tx);
                true
            } else if is_shortcut(ev, 'z') {
                if ev.mods.shift { redo_action(s); } else { undo_action(s); }
                true
            } else if is_shortcut(ev, 'y') {
                redo_action(s);
                true
            } else if ev.key == Key::Escape {
                (s.quit)();
                true
            } else if let Key::Text(t) = &ev.key {
                if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
                    return false;
                }
                let lower = t.to_ascii_lowercase();
                match lower.as_str() {
                    "p" => { choose_tool(s, Tool::Pen); true }
                    "m" | "h" => { choose_tool(s, Tool::Marker); true }
                    "r" => { choose_tool(s, Tool::Rect); true }
                    "a" => { choose_tool(s, Tool::Arrow); true }
                    "e" => { choose_tool(s, Tool::Eraser); true }
                    _ => false,
                }
            } else {
                false
            }
        }
    }
}

struct Host {
    settings: Arc<Mutex<Settings>>,
    overlays: Handles,
    app: AppHandle<Host>,
    window: Arc<Mutex<Option<WindowHandle>>>,
    suspended: Arc<Mutex<Option<String>>>,
    /// State of the normal editor window (Windows/macOS), when a capture is being edited.
    editor: Arc<Mutex<Option<Box<State>>>>,
    editor_window: Arc<Mutex<Option<WindowHandle>>>,
}

impl Host {
    fn set_theme(&mut self, theme: ThemeId) {
        let mut current = self.settings.lock().unwrap().clone();
        current.theme = theme;
        self.apply_settings(current);
    }

    fn toggle_grid(&mut self) {
        let mut settings = self.settings.lock().unwrap().clone();
        settings.grid = !settings.grid;
        self.apply_settings(settings);
    }

    fn toggle_window_shadow(&mut self) {
        let mut settings = self.settings.lock().unwrap().clone();
        settings.window_shadow = !settings.window_shadow;
        self.apply_settings(settings);
    }

    fn set_window_pick(&mut self, mode: WindowPickMode) {
        let mut settings = self.settings.lock().unwrap().clone();
        settings.window_pick = mode;
        self.apply_settings(settings);
    }

    fn set_save_target(&mut self, mode: SaveTargetMode) {
        let mut settings = self.settings.lock().unwrap().clone();
        settings.save_target = mode;
        self.apply_settings(settings);
    }

    fn set_clipboard_mode(&mut self, mode: ClipboardMode) {
        let mut settings = self.settings.lock().unwrap().clone();
        settings.clipboard = mode;
        self.apply_settings(settings);
    }

    fn set_after_capture(&mut self, mode: AfterCaptureMode) {
        let mut settings = self.settings.lock().unwrap().clone();
        settings.after_capture = mode;
        self.apply_settings(settings);
    }

    fn reset_save_dir(&mut self) {
        let mut settings = self.settings.lock().unwrap().clone();
        settings.save_dir = None;
        self.apply_settings(settings);
    }

    fn choose_save_folder(&mut self, tx: &mut Tx) {
        let current = effective_save_dir(&self.settings.lock().unwrap());
        let mut options = FileDialogOptions::default();
        options.title = "Choose wew save folder".into();
        options.directory = current.is_dir().then_some(current);
        tx.open_folder(options, |host: &mut Host, result, _tx| match result {
            Ok(Some(path)) => {
                let mut settings = host.settings.lock().unwrap().clone();
                settings.save_dir = Some(path);
                settings.save_target = SaveTargetMode::FixedFolder;
                host.apply_settings(settings);
            }
            Ok(None) => {}
            Err(e) => eprintln!("wew: folder dialog error: {e}"),
        });
    }

    fn apply_settings(&mut self, settings: Settings) {
        save_settings(&settings);
        if let Ok(mut current) = self.settings.lock() {
            *current = settings.clone();
        }
        let theme = settings.theme.colors();
        let show_grid = settings.grid;
        let window_shadow = settings.window_shadow;
        let window_pick = settings.window_pick;
        let save_mode = settings.save_target;
        let save_dir = settings.save_dir.clone();
        let auto_copy = settings.clipboard == ClipboardMode::AutoCopy;
        let direct_save = settings.after_capture == AfterCaptureMode::SaveDirectly;
        if let Ok(handles) = self.overlays.lock() {
            for (_, handle) in handles.iter() {
                let save_dir = save_dir.clone();
                handle.update(move |s, tx| {
                    s.theme = theme;
                    s.show_grid = show_grid;
                    s.window_shadow = window_shadow;
                    if s.window_pick != window_pick {
                        s.hover_window = None;
                        s.hover_cursor = None;
                        s.window_pick = window_pick;
                        if s.mode == Mode::Selecting && s.capture_mode == CaptureMode::Window && window_pick == WindowPickMode::List {
                            refresh_window_choices(s);
                        }
                    }
                    s.save_mode = save_mode;
                    s.save_dir = save_dir.clone();
                    s.auto_copy = auto_copy;
                    s.direct_save = direct_save;
                    update_lasso_dim(s);
                    tx.instant();
                });
            }
        }
        if let Ok(mut slot) = self.editor.lock() {
            if let Some(s) = slot.as_mut() {
                s.theme = theme;
                s.show_grid = show_grid;
                s.window_shadow = window_shadow;
                s.save_mode = save_mode;
                s.save_dir = save_dir;
                s.auto_copy = auto_copy;
                s.direct_save = direct_save;
                update_lasso_dim(s);
            }
        }
    }

    /// Runs a mutation on the editor window state and schedules a repaint.
    fn editor_update(&mut self, tx: &mut Tx, f: impl FnOnce(&mut State, &mut Tx)) {
        let mut changed = false;
        if let Ok(mut slot) = self.editor.lock() {
            if let Some(s) = slot.as_mut() {
                f(s, tx);
                changed = true;
            }
        }
        if changed {
            tx.instant();
        }
    }

    /// Opens the normal editor window with a freshly captured image and hides the overlays.
    fn open_editor(&mut self, img: ImageBuf, dpi: f32) {
        let settings = self.settings.lock().unwrap().clone();
        let quit_handle = self.app.clone();
        let quit: Arc<dyn Fn() + Send + Sync> = Arc::new(move || quit_handle.quit());
        let noop_settings: OpenSettings = Arc::new(|_| {});
        let mut state = State::new(
            "editor".to_owned(),
            (0, 0),
            dpi,
            img.clone(),
            Arc::new(Mutex::new(Vec::new())),
            quit,
            settings,
            noop_settings,
            None,
            CaptureMode::Rectangle,
        );
        state.crop = Some(Crop { pixels: Pixels::from_rgba(img.w, img.h, img.rgba.clone()), img: img.clone() });
        state.mode = Mode::Editing;
        if let Ok(mut slot) = self.editor.lock() {
            *slot = Some(Box::new(state));
        }
        if let Ok(handles) = self.overlays.lock() {
            for (_, handle) in handles.iter() {
                handle.hide();
            }
        }
        let scale = if dpi > 0.1 { dpi } else { 1.0 };
        let img_w = img.w as f32 / scale;
        let img_h = img.h as f32 / scale;
        // The titlebar band is part of the window content wherever Rune draws it (all three
        // desktop platforms when it replaces the frame), so the minimum height includes it.
        let titlebar = EDITOR_TITLEBAR_HEIGHT;
        let window = self.editor_window.lock().ok().and_then(|w| w.clone());
        if let Some(window) = window {
            // Editor minimum = 50% of the display width and 60% of the display height (logical
            // points), clamped to the monitor's usable work area so it always fits the screen.
            let (disp_w, disp_h, avail_w, avail_h) = window
                .display()
                .map(|d| {
                    let s = if d.scale > 0.1 { d.scale as f32 } else { 1.0 };
                    let ((_, _), (w, h)) = d.work_area();
                    (
                        d.size.0 as f32 / s,
                        d.size.1 as f32 / s,
                        (w as f32 / s - 24.0).max(320.0),
                        (h as f32 / s - 24.0).max(240.0),
                    )
                })
                .unwrap_or((1920.0, 1080.0, 1872.0, 1000.0));
            let (min_w, min_h) = editor_min_size(disp_w, disp_h, avail_w, avail_h, titlebar);
            window.set_size_limits(Some((min_w, min_h)), None);
            // Open at the capture's natural size (plus chrome), between the minimum and a
            // comfortable share of the display; large captures are scaled down by the editor.
            let max_w = (disp_w * 0.75).max(min_w).min(avail_w);
            let max_h = (disp_h * 0.85).max(min_h).min(avail_h);
            let width = (img_w + 200.0).clamp(min_w, max_w);
            let height = (img_h + 190.0 + titlebar).clamp(min_h, max_h);
            window.resize_instant((width, height));
            window.center();
            window.open();
            window.focus();
        }
    }

    /// Closes the editor window and exits wew (the overlays are already hidden).
    fn close_editor(&mut self) {
        if let Ok(mut slot) = self.editor.lock() {
            *slot = None;
        }
        self.app.quit();
    }

    /// Opens the settings window from the editor window, suspending the editor until it closes.
    fn open_settings_from_editor(&mut self) {
        if let Some(window) = self.editor_window.lock().ok().and_then(|w| w.clone()) {
            window.hide();
        }
        if let Ok(mut slot) = self.suspended.lock() {
            *slot = Some(EDITOR_SUSPEND_KEY.to_owned());
        }
        if let Some(window) = self.window.lock().ok().and_then(|w| w.clone()) {
            window.open();
            window.focus();
        }
    }

    /// Restores the suspended editor window or snip overlay, or quits when settings was opened
    /// standalone.
    fn dismiss_settings(&mut self) {
        let has_overlays = self.overlays.lock().map(|h| !h.is_empty()).unwrap_or(false);
        let has_editor = self.editor.lock().map(|e| e.is_some()).unwrap_or(false);
        if has_overlays || has_editor {
            let suspended = self.suspended.lock().ok().and_then(|mut slot| slot.take());
            if let Some(key) = suspended {
                if key == EDITOR_SUSPEND_KEY {
                    if let Some(window) = self.editor_window.lock().ok().and_then(|w| w.clone()) {
                        window.open();
                        window.focus();
                    }
                } else if let Ok(handles) = self.overlays.lock() {
                    for (k, handle) in handles.iter() {
                        if k == &key {
                            handle.show();
                            handle.request_keys();
                        }
                    }
                }
            }
        } else {
            self.app.quit();
        }
    }

    /// In-app CLOSE button / Esc path: WindowHandle::close() skips on_close_request, so restore
    /// the overlay/editor here and hide the retained settings window ourselves.
    fn close_window(&mut self) {
        let has_overlays = self.overlays.lock().map(|h| !h.is_empty()).unwrap_or(false);
        let has_editor = self.editor.lock().map(|e| e.is_some()).unwrap_or(false);
        self.dismiss_settings();
        if has_overlays || has_editor {
            let window = self.window.lock().ok().and_then(|w| w.clone());
            if let Some(window) = window {
                window.hide();
            }
        }
    }
}

fn settings_on_key(s: &mut Host, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        s.close_window();
        true
    } else {
        false
    }
}

fn settings_on_close_request(s: &mut Host, _tx: &mut Tx) -> CloseResponse {
    s.dismiss_settings();
    CloseResponse::Close
}

fn host_view(_: &Host, _: &mut Cx<Host>) -> El {
    el()
}

fn host_spec() -> AppSpec<Host> {
    let mut spec = AppSpec::new("Wew", (1.0, 1.0), || unreachable!(), host_view);
    spec.fonts = &[GEIST_MONO];
    spec.families = ("Geist Mono", "Geist Mono");
    spec
}

fn tie(c: Color) -> Color {
    Color { a: if c.a >= 0.0 { c.a } else { 0.0 }, ..c }
}

fn theme_preview_shape(colors: ThemeColors, show_grid: bool) -> Shape {
    let mut shape = Shape::new();
    shape = shape.rect([0.0, 0.0, 64.0, 46.0], colors.sheet);
    if show_grid {
        for i in 1..8 {
            let p = i as f32 * 8.0;
            let color = if i % 2 == 0 { colors.grid_major } else { colors.grid_minor };
            shape = shape.line([p, 0.0], [p, 46.0], 0.5, LineCap::Butt, tie(color));
            let y = if i <= 5 { p } else { 46.0 - (8.0 - p) };
            if i <= 5 {
                shape = shape.line([0.0, y], [64.0, y], 0.5, LineCap::Butt, tie(color));
            }
        }
    }
    shape = shape.stroke_with(
        vec![[0.5, 0.5], [63.5, 0.5], [63.5, 45.5], [0.5, 45.5]],
        true,
        1.0,
        LineCap::Butt,
        colors.border,
    );
    shape = shape.rect([8.0, 9.0, 24.0, 5.0], colors.accent);
    shape = shape.rect([8.0, 18.0, 38.0, 3.0], colors.text);
    shape = shape.rect([8.0, 24.0, 26.0, 3.0], colors.muted);
    shape = shape.rect([42.0, 29.0, 14.0, 10.0], colors.panel_solid);
    shape = shape.stroke_with(
        vec![[42.0, 29.0], [56.0, 29.0], [56.0, 39.0], [42.0, 39.0]],
        true,
        0.8,
        LineCap::Butt,
        colors.accent,
    );
    shape.view_box(64.0, 46.0)
}

fn theme_card(theme: ThemeId, current: ThemeId, show_grid: bool) -> El {
    let colors = theme.colors();
    let selected = theme == current;
    el().key(format!("theme-{}", theme.id())).hit().focusable(true).role("radio")
        .label(format!("{} theme", theme.label())).checked(selected)
        .w(0.0).grow(1.0).min_w(0.0).h(92.0).padding(10.0).gap(10.0).items_center()
        .fill(if selected { colors.accent_soft } else { colors.panel })
        .border(if selected { 2.0 } else { 1.0 }, if selected { colors.accent } else { colors.border_dim })
        .hover(if selected { colors.accent_soft } else { colors.hover })
        .cursor(Cursor::Pointer)
        .on_press(move |h: &mut Host, _tx: &mut Tx| h.set_theme(theme))
        .child(canvas(theme_preview_shape(colors, show_grid)).size(64.0, 46.0))
        .child(col().grow(1.0).min_w(0.0).gap(4.0)
            .child(text(theme.label().to_owned()).font(type_::LABEL).color(if selected { colors.accent } else { colors.text }))
            .child(row().gap(6.0).items_center()
                .child(el().size(5.0, 5.0).fill(if selected { colors.accent } else { colors.muted }))
                .child(text(format!("{} // {}", theme.mode(), if selected { "ACTIVE" } else { "SELECT" }))
                    .font(type_::LABEL).color(if selected { colors.accent } else { colors.muted }))))
}

fn settings_section(label: &str, meta: &str, th: ThemeColors) -> El {
    row().key(format!("section-{}", label.to_owned())).w_full().items_center().gap(8.0)
        .child(el().size(6.0, 6.0).fill(th.accent))
        .child(text(label.to_owned()).font(type_::LABEL).color(th.accent))
        .child(el().grow(1.0).h(1.0).fill(th.border_dim))
        .child(text(meta.to_owned()).font(type_::LABEL).color(th.muted))
}

fn opt_save_fixed(h: &mut Host) { h.set_save_target(SaveTargetMode::FixedFolder); }
fn opt_save_ask(h: &mut Host) { h.set_save_target(SaveTargetMode::AskEveryTime); }
fn opt_after_editor(h: &mut Host) { h.set_after_capture(AfterCaptureMode::OpenEditor); }
fn opt_after_save(h: &mut Host) { h.set_after_capture(AfterCaptureMode::SaveDirectly); }
fn opt_clip_auto(h: &mut Host) { h.set_clipboard_mode(ClipboardMode::AutoCopy); }
fn opt_clip_button(h: &mut Host) { h.set_clipboard_mode(ClipboardMode::ButtonOnly); }
fn opt_pick_list(h: &mut Host) { h.set_window_pick(WindowPickMode::List); }
fn opt_pick_hover(h: &mut Host) { h.set_window_pick(WindowPickMode::Hover); }

fn option_card(key: &str, title: &str, desc: &str, selected: bool, th: ThemeColors, action: fn(&mut Host)) -> El {
    col().key(key.to_owned()).hit().focusable(true).role("radio")
        .label(format!("{title}: {desc}")).checked(selected)
        .w(0.0).grow(1.0).min_w(0.0).padding(10.0).gap(4.0)
        .fill(if selected { th.accent_soft } else { th.panel })
        .border(if selected { 2.0 } else { 1.0 }, if selected { th.accent } else { th.border_dim })
        .hover(if selected { th.accent_soft } else { th.hover })
        .cursor(Cursor::Pointer)
        .on_press(move |h: &mut Host, _tx: &mut Tx| action(h))
        .child(row().items_center().gap(7.0)
            .child(el().size(7.0, 7.0).fill(if selected { th.accent } else { th.muted }))
            .child(text(title.to_owned()).font(type_::LABEL).color(if selected { th.accent } else { th.text })))
        .child(text(desc.to_owned()).font(type_::LABEL).color(th.muted).wrap())
}


fn editor_window_on_key(h: &mut Host, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Ok(mut slot) = h.editor.lock() {
        if let Some(s) = slot.as_mut() {
            return on_key(s, ev, tx);
        }
    }
    false
}

fn editor_window_on_close_request(h: &mut Host, _tx: &mut Tx) -> CloseResponse {
    h.close_editor();
    CloseResponse::Close
}

/// Saves the editor-window capture. The ask-every-time path registers a Host-typed file dialog
/// callback because the dialog belongs to the editor window, not the overlay.
fn host_save_action(h: &mut Host, tx: &mut Tx) {
    let (save_mode, save_dir) = match h.editor.lock() {
        Ok(g) => match g.as_ref() {
            Some(s) => (s.save_mode, s.save_dir.clone()),
            None => return,
        },
        Err(_) => return,
    };
    if save_mode == SaveTargetMode::AskEveryTime {
        let mut options = FileDialogOptions::default();
        options.title = "Save screenshot".into();
        let preferred = save_dir.filter(|_| save_mode == SaveTargetMode::FixedFolder).unwrap_or_else(screenshots_dir);
        options.directory = preferred.is_dir().then_some(preferred);
        options.file_name = Some(timestamp_name());
        options = options.filter("PNG image", &["png"]);
        tx.save_file(options, |host: &mut Host, result, _tx| {
            if let Ok(mut slot) = host.editor.lock() {
                if let Some(s) = slot.as_mut() {
                    match result {
                        Ok(Some(mut path)) => {
                            if path.extension().and_then(|e| e.to_str()).is_none() {
                                path.set_extension("png");
                            }
                            match render_png(s) {
                                Ok(png) => save_png_to_exact(s, &path, &png),
                                Err(e) => s.status = Some(format!("Save failed: {e}")),
                            }
                        }
                        Ok(None) => s.status = Some("Save canceled".to_owned()),
                        Err(e) => s.status = Some(format!("Save dialog unavailable: {e}")),
                    }
                }
            }
        });
    } else {
        h.editor_update(tx, save_action_tx);
    }
}

fn host_toolbar_button(
    key: &str,
    label: &str,
    selected: bool,
    enabled: bool,
    th: ThemeColors,
    action: impl Fn(&mut Host, &mut Tx) + 'static,
) -> El {
    let fg = if !enabled { th.disabled } else if selected { th.accent } else { th.text };
    el().key(key.to_owned()).hit().focusable(true).role("button").label(label.to_owned())
        .h(32.0).px(9.0).center()
        .fill(if selected { th.accent_soft } else { CLEAR })
        .border(1.0, if selected { th.accent } else { CLEAR })
        .hover(if selected { th.accent_soft } else { th.hover })
        .cursor(Cursor::Pointer)
        .on_press(move |h: &mut Host, tx: &mut Tx| {
            if enabled {
                action(h, tx);
            }
        })
        .child(text(label.to_owned()).font(type_::LABEL).color(fg))
}

/// Editor toolbar for the normal editor window; its handlers live on Host.
fn host_toolbar(s: &State, th: ThemeColors) -> El {
    let mut bar = row().key("toolbar").items_center().gap(4.0).padding(6.0)
        .fill(th.panel).border(1.0, th.border);
    let pick_tool = |tool: Tool| move |h: &mut Host, tx: &mut Tx| {
        h.editor_update(tx, move |s, _| choose_tool(s, tool));
    };
    bar = bar
        .child(host_toolbar_button("tool-pen", "PEN", s.tool == Tool::Pen, true, th, pick_tool(Tool::Pen)))
        .child(host_toolbar_button("tool-marker", "MARKER", s.tool == Tool::Marker, true, th, pick_tool(Tool::Marker)))
        .child(host_toolbar_button("tool-rect", "RECT", s.tool == Tool::Rect, true, th, pick_tool(Tool::Rect)))
        .child(host_toolbar_button("tool-arrow", "ARROW", s.tool == Tool::Arrow, true, th, pick_tool(Tool::Arrow)))
        .child(host_toolbar_button("tool-eraser", "ERASER", s.tool == Tool::Eraser, true, th, pick_tool(Tool::Eraser)))
        .child(sep(th));
    for i in 0..PALETTE.len() {
        let (rgb, name) = PALETTE[i];
        let selected = s.color_idx == i;
        bar = bar.child(
            el().key(format!("color-{i}")).hit().role("button").label(name.to_owned())
                .size(28.0, 28.0).center()
                .fill(if selected { th.accent_soft } else { CLEAR })
                .border(1.0, if selected { th.accent } else { CLEAR })
                .hover(th.hover).cursor(Cursor::Pointer)
                .on_press(move |h: &mut Host, tx: &mut Tx| {
                    h.editor_update(tx, move |s, _| {
                        s.color_idx = i;
                        s.status = None;
                    });
                })
                .child(el().size(14.0, 14.0).fill(rgba(rgb, 1.0)).border(1.0, th.swatch_outline)),
        );
    }
    bar = bar.child(sep(th));
    for i in 0..3 {
        let selected = s.size_idx == i;
        let d = [6.0_f32, 10.0, 14.0][i.min(2)];
        let name = ["Small", "Medium", "Large"][i.min(2)];
        bar = bar.child(
            el().key(format!("size-{i}")).hit().role("button").label(name.to_owned())
                .size(28.0, 28.0).center()
                .fill(if selected { th.accent_soft } else { CLEAR })
                .border(1.0, if selected { th.accent } else { CLEAR })
                .hover(th.hover).cursor(Cursor::Pointer)
                .on_press(move |h: &mut Host, tx: &mut Tx| {
                    h.editor_update(tx, move |s, _| {
                        s.size_idx = i.min(2);
                        s.status = None;
                    });
                })
                .child(el().size(d, d).fill(if selected { th.accent } else { th.text })),
        );
    }
    bar = bar.child(sep(th))
        .child(host_toolbar_button("undo", "UNDO", false, !s.annotations.is_empty(), th, |h, tx| {
            h.editor_update(tx, |s, _| undo_action(s));
        }))
        .child(host_toolbar_button("redo", "REDO", false, !s.redo.is_empty(), th, |h, tx| {
            h.editor_update(tx, |s, _| redo_action(s));
        }))
        .child(sep(th))
        .child(host_toolbar_button("copy", "COPY", true, true, th, |h, tx| {
            h.editor_update(tx, |s, _| copy_action(s));
        }))
        .child(
            el().key("save").hit().focusable(true).role("button").label("Save")
                .h(32.0).px(9.0).center().fill(th.accent_soft).border(1.0, th.accent)
                .hover(th.accent_soft).cursor(Cursor::Pointer)
                .on_press(|h: &mut Host, tx: &mut Tx| host_save_action(h, tx))
                .child(text("SAVE").font(type_::LABEL).color(th.accent)),
        )
        .child(host_toolbar_button("settings", "SETTINGS", false, true, th, |h, _tx| h.open_settings_from_editor()))
        .child(host_toolbar_button("close", "CLOSE", false, true, th, |h, _tx| h.close_editor()));
    bar
}

/// Editor window minimum size in logical points: EDITOR_MIN_WIDTH_FRAC of the display width and
/// EDITOR_MIN_HEIGHT_FRAC of the display height plus the titlebar band, clamped to the usable
/// work area and never below a body of EDITOR_HARD_MIN_BODY_HEIGHT. Shared by every platform's
/// editor window (Windows, macOS, Linux).
fn editor_min_size(disp_w: f32, disp_h: f32, avail_w: f32, avail_h: f32, titlebar: f32) -> (f32, f32) {
    let min_w = (disp_w * EDITOR_MIN_WIDTH_FRAC).min(avail_w).max(avail_w.min(480.0));
    let hard_h = (EDITOR_HARD_MIN_BODY_HEIGHT + titlebar).min(avail_h);
    let min_h = (disp_h * EDITOR_MIN_HEIGHT_FRAC + titlebar).min(avail_h).max(hard_h);
    (min_w, min_h)
}

/// The titlebar spec the shared settings/editor windows ask Rune for. Windows hides Rune's own
/// caption buttons because the blueprint titlebar draws wew's squared ones; macOS keeps the
/// native traffic lights centred in the band, and Linux gets the desktop's caption buttons in
/// Rune's frame (or the compositor's native frame where it has one).
fn titlebar_spec(height: f32) -> Titlebar {
    if OWN_CAPTION_BUTTONS { Titlebar::new(height).controls(false) } else { Titlebar::new(height) }
}

/// App-drawn editor titlebar band: drag region, blueprint label after whatever controls the
/// platform puts at the leading edge (macOS traffic lights, Linux layout buttons), and wew's
/// own squared caption buttons on Windows.
fn editor_titlebar(th: ThemeColors, maximized: bool, insets: ChromeInsets) -> El {
    let max_label = if maximized { "Restore" } else { "Maximize" };
    let close_hover = rgba([214, 64, 64], 0.9);
    let mut bar = row().key("editor-titlebar").w_full().h(EDITOR_TITLEBAR_HEIGHT).items_center().window_drag()
        .child(
            row().key("editor-titlebar-title").grow(1.0).h_full().items_center()
                .pl(insets.leading + 14.0).pr(insets.trailing + 14.0).gap(10.0)
                .child(el().size(8.0, 8.0).fill(th.accent))
                .child(text("WEW EDITOR").font(type_::LABEL).color(th.text)),
        );
    if OWN_CAPTION_BUTTONS {
        bar = bar
            .child(titlebar_button("editor-titlebar-minimize", "Minimize", caption_glyph("min", false, th.text), th.hover, titlebar_minimize))
            .child(titlebar_button("editor-titlebar-maximize", max_label, caption_glyph("max", maximized, th.text), th.hover, titlebar_maximize))
            .child(titlebar_button("editor-titlebar-close", "Close editor", caption_glyph("close", false, th.text), close_hover, editor_titlebar_close));
    }
    bar
}

fn editor_titlebar_close(h: &mut Host, _tx: &mut Tx) { h.close_editor(); }

/// The normal resizable editor window (Windows/macOS/Linux): the blueprint titlebar band above
/// the editor body, with native traffic lights on macOS, wew's squared buttons on Windows and
/// the desktop's own buttons (or native frame) on Linux, and the same blueprint editor tools,
/// shortcuts and rendering as before.
fn editor_window_view(h: &Host, cx: &mut Cx<Host>) -> El {
    let th = h.settings.lock().unwrap().theme.colors();
    let empty = || el().key("editor-empty").w_full().h_full().fill(th.sheet);
    let guard = match h.editor.lock() {
        Ok(g) => g,
        Err(_) => return empty(),
    };
    let Some(state) = guard.as_ref() else { return empty() };
    let s: &State = state.as_ref();
    let Some(crop) = &s.crop else { return empty() };
    let th = s.theme;
    // Rune colours the caption buttons it draws itself (Linux own-frame desktops) with the
    // theme's ink; macOS draws its traffic lights and Windows gets wew's own buttons below.
    cx.caption_color(th.text);
    let insets = cx.chrome_insets();
    let show_titlebar = ALWAYS_APP_TITLEBAR || insets.height > 0.0;
    let (lw, full_h) = cx.window_size();
    let tb_h = if show_titlebar { EDITOR_TITLEBAR_HEIGHT } else { 0.0 };
    let body_h = (full_h - tb_h).max(1.0);
    let editor_logical = (lw, body_h);
    let g = editor_geom(crop.img.w, crop.img.h, editor_logical);
    let ink = annotations_shape_at(s, editor_logical);
    let image = el().key("editor-image").pin(Some(g.ox), Some(g.oy), None, None)
        .size(g.dw, g.dh).hit().clip_soft(0.0).cursor(Cursor::Crosshair)
        .on_drag(move |h: &mut Host, d, tx| {
            if let Ok(mut slot) = h.editor.lock() {
                if let Some(s) = slot.as_mut() {
                    on_editor_drag_at(s, d, tx, editor_logical);
                }
            }
            tx.instant();
        })
        .on_secondary_press(|h: &mut Host, _p, _tx| h.close_editor())
        .child(el().key("editor-pixels").pin(Some(0.0), Some(0.0), None, None).size(g.dw, g.dh).pixels(&crop.pixels))
        .child(canvas(ink).key("editor-ink").pin(Some(0.0), Some(0.0), None, None).size(g.dw, g.dh));
    let fig = format!("FIG.01 // {} x {} PX // {} OPS", crop.img.w, crop.img.h, s.annotations.len());
    let fig_y = (g.oy - 26.0).max(84.0);
    let footer = if let Some(status) = &s.status {
        format!("STATUS // {status}")
    } else {
        format!(
            "SRC {} x {} PX  //  {}+C COPY  //  {}+S SAVE  //  {}+Z UNDO  //  ESC / RIGHT-CLICK CLOSE",
            crop.img.w, crop.img.h, platform::PRIMARY_MOD, platform::PRIMARY_MOD, platform::PRIMARY_MOD
        )
    };
    let footer_el = el().key("footer-bar").h(30.0).px(12.0).center()
        .fill(th.panel)
        .border(1.0, if s.status.is_some() { th.accent } else { th.border_dim })
        .child(text(footer).font(type_::LABEL).color(if s.status.is_some() { th.accent } else { th.muted }));
    let mode = if th.dark { "DARK" } else { "LIGHT" };
    let grid_label = if s.show_grid { format!("GRID 24 PT // {mode}") } else { format!("GRID OFF // {mode}") };
    let mut body = el().key("editor-body").w_full().grow(1.0).min_h(0.0).fill(th.sheet)
        .on_secondary_press(|h: &mut Host, _p, _tx| h.close_editor());
    if s.show_grid {
        body = body.child(canvas(blueprint_grid(lw, body_h, 0.9, th)).key("bp-grid").pin(Some(0.0), Some(0.0), None, None).size(lw, body_h));
    }
    body = body
        .child(
            row().key("editor-grid-meta").pin(None, Some(10.0), Some(26.0), None).h(44.0).items_center()
                .child(text(grid_label).font(type_::LABEL).color(th.muted)),
        )
        .child(el().key("fig-tag").pin(Some(g.ox), Some(fig_y), None, None).h(20.0).px(6.0).center()
            .fill(th.panel_solid).border(1.0, th.border_dim)
            .child(text(fig).font(type_::LABEL).color(th.muted)))
        .child(el().key("image-frame-outer").pin(Some(g.ox - 6.0), Some(g.oy - 6.0), None, None)
            .size(g.dw + 12.0, g.dh + 12.0).border(1.0, th.border_dim))
        .child(el().key("image-rim").pin(Some(g.ox), Some(g.oy), None, None).size(g.dw, g.dh).border(1.0, th.rim))
        .child(image)
        .child(corner_mark("mark-tl", g.ox - 8.5, g.oy - 8.5, th))
        .child(corner_mark("mark-tr", g.ox + g.dw + 3.5, g.oy - 8.5, th))
        .child(corner_mark("mark-bl", g.ox - 8.5, g.oy + g.dh + 3.5, th))
        .child(corner_mark("mark-br", g.ox + g.dw + 3.5, g.oy + g.dh + 3.5, th))
        .child(row().key("toolbar-wrap").pin(Some(0.0), Some(10.0), None, None).w(lw).justify_center().items_center().child(host_toolbar(s, th)))
        .child(row().key("footer-wrap").pin(Some(0.0), Some(body_h - 42.0), None, None).w(lw).justify_center().items_center().child(footer_el));
    let mut root = col().key("editor-root").w_full().h_full().fill(th.sheet);
    if show_titlebar {
        root = root
            .child(editor_titlebar(th, cx.is_maximized(), insets))
            .child(el().key("editor-titlebar-rule").w_full().h(1.0).fill(th.border_dim))
            .child(body);
    } else {
        root = root.child(body);
    }
    root
}

fn caption_glyph(kind: &str, maximized: bool, color: Color) -> Shape {
    let mut shape = Shape::new();
    match kind {
        "min" => shape = shape.line([4.0, 10.0], [14.0, 10.0], 1.3, LineCap::Butt, color),
        "max" => {
            if maximized {
                shape = shape.stroke_with(vec![[6.0, 3.5], [14.0, 3.5], [14.0, 11.5], [11.5, 11.5]], false, 1.3, LineCap::Butt, color);
                shape = shape.stroke_with(vec![[3.5, 6.5], [11.5, 6.5], [11.5, 14.5], [3.5, 14.5]], true, 1.3, LineCap::Butt, color);
            } else {
                shape = shape.stroke_with(vec![[4.5, 4.5], [13.5, 4.5], [13.5, 13.5], [4.5, 13.5]], true, 1.3, LineCap::Butt, color);
            }
        }
        _ => {
            shape = shape.line([4.5, 4.5], [13.5, 13.5], 1.3, LineCap::Butt, color);
            shape = shape.line([13.5, 4.5], [4.5, 13.5], 1.3, LineCap::Butt, color);
        }
    }
    shape.view_box(18.0, 18.0)
}

fn titlebar_button(
    key: &'static str,
    label: &'static str,
    glyph: Shape,
    hover: Color,
    action: fn(&mut Host, &mut Tx),
) -> El {
    el().key(key).hit().focusable(true).role("button").label(label)
        .w(46.0).h(SETTINGS_TITLEBAR_HEIGHT).center()
        .fill(CLEAR).hover(hover).cursor(Cursor::Pointer)
        .on_press(action)
        .child(canvas(glyph).size(18.0, 18.0))
}

fn titlebar_minimize(_h: &mut Host, tx: &mut Tx) { tx.minimize(); }
fn titlebar_maximize(_h: &mut Host, tx: &mut Tx) { tx.toggle_maximized(); }
fn titlebar_close(h: &mut Host, _tx: &mut Tx) { h.close_window(); }

/// App-drawn settings titlebar band: a drag region with the blueprint frame label after the
/// platform's leading controls (macOS traffic lights, Linux layout buttons) and wew's own
/// squared caption buttons on Windows.
fn settings_titlebar(th: ThemeColors, maximized: bool, insets: ChromeInsets) -> El {
    let max_label = if maximized { "Restore" } else { "Maximize" };
    let close_hover = rgba([214, 64, 64], 0.9);
    let mut bar = row().key("settings-titlebar").w_full().h(SETTINGS_TITLEBAR_HEIGHT).items_center().window_drag()
        .child(
            row().key("settings-titlebar-title").grow(1.0).h_full().items_center()
                .pl(insets.leading + 14.0).pr(insets.trailing + 14.0).gap(10.0)
                .child(el().size(8.0, 8.0).fill(th.accent))
                .child(text("WEW // SETTINGS").font(type_::LABEL).color(th.text))
                .child(el().size(1.0, 16.0).fill(th.border_dim))
                .child(text("BLUEPRINT CONTROL PANEL").font(type_::LABEL).color(th.muted)),
        );
    if OWN_CAPTION_BUTTONS {
        bar = bar
            .child(titlebar_button("titlebar-minimize", "Minimize", caption_glyph("min", false, th.text), th.hover, titlebar_minimize))
            .child(titlebar_button("titlebar-maximize", max_label, caption_glyph("max", maximized, th.text), th.hover, titlebar_maximize))
            .child(titlebar_button("titlebar-close", "Close settings", caption_glyph("close", false, th.text), close_hover, titlebar_close));
    }
    bar
}

fn settings_view(s: &Host, cx: &mut Cx<Host>) -> El {
    let settings = s.settings.lock().unwrap().clone();
    let th = settings.theme.colors();
    let mode = if th.dark { "DARK" } else { "LIGHT" };
    // Rune colours caption buttons it draws itself (Linux own-frame desktops) with the theme's
    // ink; macOS keeps its native traffic lights and Windows gets wew's own squared buttons.
    cx.caption_color(th.text);
    let insets = cx.chrome_insets();
    let show_titlebar = ALWAYS_APP_TITLEBAR || insets.height > 0.0;
    let root = el().key("settings-root").w_full().h_full().fill(th.sheet);
    let save_mode_label = match settings.save_target {
        SaveTargetMode::FixedFolder => "FIXED",
        SaveTargetMode::AskEveryTime => "PICKER",
    };
    let clip_label = match settings.clipboard {
        ClipboardMode::AutoCopy => "AUTO",
        ClipboardMode::ButtonOnly => "BUTTON",
    };
    let after_label = match settings.after_capture {
        AfterCaptureMode::OpenEditor => "EDITOR",
        AfterCaptureMode::SaveDirectly => "DIRECT",
    };
    let pick_label = match settings.window_pick {
        WindowPickMode::List => "LIST",
        WindowPickMode::Hover => "HOVER",
    };
    let header = row().key("settings-header").w_full().items_center().gap(12.0)
        .child(col().grow(1.0).gap(4.0)
            .child(text("BLUEPRINT CONTROL PANEL").font(type_::TITLE).color(th.text))
            .child(text("APPEARANCE + CAPTURE + DELIVERY").font(type_::LABEL).color(th.muted)))
        .child(col().gap(4.0)
            .child(text("CONFIG v3 // GEIST MONO").font(type_::LABEL).color(th.muted))
            .child(text(format!(
                "THEME {} // GRID {} // SHADOW {}",
                mode,
                if settings.grid { "ON" } else { "OFF" },
                if settings.window_shadow { "ON" } else { "OFF" },
            )).font(type_::LABEL).color(th.accent))
            .child(text(format!("SAVE {} // COPY {} // AFTER {} // PICK {}", save_mode_label, clip_label, after_label, pick_label))
                .font(type_::LABEL).color(th.muted)));

    let ids = ThemeId::ALL;
    let cards_a = row().key("theme-row-a").w_full().gap(10.0).items_stretch()
        .child(theme_card(ids[0], settings.theme, settings.grid))
        .child(theme_card(ids[1], settings.theme, settings.grid))
        .child(theme_card(ids[2], settings.theme, settings.grid));
    let cards_b = row().key("theme-row-b").w_full().gap(10.0).items_stretch()
        .child(theme_card(ids[3], settings.theme, settings.grid))
        .child(theme_card(ids[4], settings.theme, settings.grid))
        .child(theme_card(ids[5], settings.theme, settings.grid));

    let on = settings.grid;
    let tick = if on { el().size(8.0, 8.0).fill(th.accent) } else { el().size(0.0, 0.0) };
    let toggle = el().key("grid-toggle").hit().focusable(true).role("switch")
        .label("24 pt technical grid").checked(on)
        .w_full().padding(12.0).gap(12.0).items_center()
        .fill(th.panel)
        .border(1.0, if on { th.accent } else { th.border_dim })
        .hover(th.hover).cursor(Cursor::Pointer)
        .on_press(|h: &mut Host, _tx: &mut Tx| h.toggle_grid())
        .child(el().size(18.0, 18.0).center()
            .fill(if on { th.accent_soft } else { CLEAR })
            .border(1.0, if on { th.accent } else { th.border })
            .child(tick))
        .child(col().grow(1.0).gap(3.0)
            .child(text("24 PT TECHNICAL GRID").font(type_::LABEL).color(th.text))
            .child(text("Blueprint grid lines in the snip overlay and editor // 24 pt minor, 120 pt major").font(type_::LABEL).color(th.muted)))
        .child(text(if on { "VISIBLE" } else { "HIDDEN" }).font(type_::LABEL).color(if on { th.accent } else { th.muted }));

    let shadow_on = settings.window_shadow;
    let shadow_tick = if shadow_on { el().size(8.0, 8.0).fill(th.accent) } else { el().size(0.0, 0.0) };
    let shadow_toggle = el().key("shadow-toggle").hit().focusable(true).role("switch")
        .label("Window capture shadow").checked(shadow_on)
        .w_full().padding(12.0).gap(12.0).items_center()
        .fill(th.panel)
        .border(1.0, if shadow_on { th.accent } else { th.border_dim })
        .hover(th.hover).cursor(Cursor::Pointer)
        .on_press(|h: &mut Host, _tx: &mut Tx| h.toggle_window_shadow())
        .child(el().size(18.0, 18.0).center()
            .fill(if shadow_on { th.accent_soft } else { CLEAR })
            .border(1.0, if shadow_on { th.accent } else { th.border })
            .child(shadow_tick))
        .child(col().grow(1.0).gap(3.0)
            .child(text("WINDOW CAPTURE SHADOW").font(type_::LABEL).color(th.text))
            .child(text("Soft drop shadow baked around window captures // Window mode only // follows rounded corners").font(type_::LABEL).color(th.muted)))
        .child(text(if shadow_on { "ENABLED" } else { "DISABLED" }).font(type_::LABEL).color(if shadow_on { th.accent } else { th.muted }));

    let picker_row = if cfg!(target_os = "windows") {
        let picking_hover = settings.window_pick == WindowPickMode::Hover;
        Some(
            row().key("window-pick-modes").w_full().gap(10.0).items_stretch()
                .child(option_card("pick-list", "PICK FROM LIST", "Choose the window from a list of open windows.", !picking_hover, th, opt_pick_list))
                .child(option_card("pick-hover", "PICK BY HOVER", "Hover over the actual window on screen and click to capture it.", picking_hover, th, opt_pick_hover)),
        )
    } else {
        None
    };

    let fixed = settings.save_target == SaveTargetMode::FixedFolder;
    let save_modes = row().key("save-modes").w_full().gap(10.0).items_stretch()
        .child(option_card("save-fixed", "FIXED FOLDER", "Save directly to one folder every time.", fixed, th, opt_save_fixed))
        .child(option_card("save-ask", "ASK EVERY TIME", "Open a file picker on every Save click.", !fixed, th, opt_save_ask));
    let folder_row = if fixed {
        let effective = effective_save_dir(&settings);
        let custom = settings.save_dir.is_some();
        let mut row_el = row().key("save-folder-row").w_full().padding(10.0).gap(10.0).items_center()
            .fill(th.panel).border(1.0, th.border_dim)
            .child(col().grow(1.0).min_w(0.0).gap(3.0)
                .child(text(if custom { "SAVE FOLDER // CUSTOM LOCATION" } else { "SAVE FOLDER // OS DEFAULT" })
                    .font(type_::LABEL).color(th.accent))
                .child(text(display_path(&effective)).font(type_::LABEL).color(th.text).truncate()))
            .child(el().key("choose-save-folder").hit().focusable(true).role("button").label("Choose save folder")
                .h(30.0).px(10.0).center().fill(CLEAR).border(1.0, th.border).hover(th.hover).cursor(Cursor::Pointer)
                .on_press(|h: &mut Host, tx: &mut Tx| h.choose_save_folder(tx))
                .child(text("CHOOSE FOLDER").font(type_::LABEL).color(th.text)));
        if custom {
            row_el = row_el.child(
                el().key("reset-save-folder").hit().focusable(true).role("button").label("Reset save folder to OS default")
                    .h(30.0).px(10.0).center().fill(CLEAR).border(1.0, th.border_dim).hover(th.hover).cursor(Cursor::Pointer)
                    .on_press(|h: &mut Host, _tx: &mut Tx| h.reset_save_dir())
                    .child(text("DEFAULT").font(type_::LABEL).color(th.muted)),
            );
        }
        Some(row_el)
    } else {
        None
    };
    let editor_after = settings.after_capture == AfterCaptureMode::OpenEditor;
    let after_row = row().key("after-capture-modes").w_full().gap(10.0).items_stretch()
        .child(option_card("after-editor", "OPEN EDITOR", "Annotate every capture before saving or copying.", editor_after, th, opt_after_editor))
        .child(option_card("after-save", "SAVE DIRECTLY (NO EDITOR)", "Save immediately to the fixed folder, or OS default when picker/ask is selected.", !editor_after, th, opt_after_save));
    let auto_clip = settings.clipboard == ClipboardMode::AutoCopy;
    let clip_modes = row().key("clipboard-modes").w_full().gap(10.0).items_stretch()
        .child(option_card("clip-auto", "AUTO COPY ON CAPTURE", "Copy the finished screenshot to the clipboard automatically every time.", auto_clip, th, opt_clip_auto))
        .child(option_card("clip-button", "COPY BUTTON ONLY", "Only copy when COPY is clicked in the editor toolbar.", !auto_clip, th, opt_clip_button));

    let reference = row().key("shortcut-reference").w_full().gap(8.0).items_center()
        .child(el().w(0.0).grow(1.0).min_w(0.0).padding(8.0).fill(th.panel).border(1.0, th.border_dim)
            .child(col().gap(3.0)
                .child(text(platform::LAUNCH_SHORTCUT).font(type_::LABEL).color(th.accent))
                .child(text("CAPTURE / QUICK SAVE").font(type_::LABEL).color(th.muted))))
        .child(el().w(0.0).grow(1.0).min_w(0.0).padding(8.0).fill(th.panel).border(1.0, th.border_dim)
            .child(col().gap(3.0)
                .child(text(format!("{}+C / {}+S", platform::PRIMARY_MOD, platform::PRIMARY_MOD)).font(type_::LABEL).color(th.accent))
                .child(text("COPY / SAVE").font(type_::LABEL).color(th.muted))))
        .child(el().w(0.0).grow(1.0).min_w(0.0).padding(8.0).fill(th.panel).border(1.0, th.border_dim)
            .child(col().gap(3.0)
                .child(text(format!("{}+Z / {}+Y", platform::PRIMARY_MOD, platform::PRIMARY_MOD)).font(type_::LABEL).color(th.accent))
                .child(text("UNDO / REDO").font(type_::LABEL).color(th.muted))))
        .child(el().w(0.0).grow(1.0).min_w(0.0).padding(8.0).fill(th.panel).border(1.0, th.border_dim)
            .child(col().gap(3.0)
                .child(text("ESC / RIGHT-CLICK").font(type_::LABEL).color(th.accent))
                .child(text("CLOSE").font(type_::LABEL).color(th.muted))));

    let footer = row().key("settings-footer").w_full().items_center().gap(12.0)
        .child(col().grow(1.0).gap(3.0)
            .child(text("CHANGES APPLY IMMEDIATELY + SAVE AUTOMATICALLY").font(type_::LABEL).color(th.muted))
            .child(text(display_path(&settings_path())).font(type_::LABEL).color(th.muted)))
        .child(el().key("settings-close").hit().focusable(true).role("button").label("Close settings")
            .h(34.0).px(14.0).center().fill(th.accent_soft).border(1.0, th.accent)
            .hover(th.accent_soft).cursor(Cursor::Pointer)
            .on_press(|h: &mut Host, _tx: &mut Tx| h.close_window())
            .child(text("CLOSE").font(type_::LABEL).color(th.accent)));

    let mut content = col().key("settings-content").w_full().padding(26.0).gap(12.0)
        .child(header)
        .child(el().w_full().h(1.0).fill(th.border_dim))
        .child(settings_section("01 // THEME", "DARK + LIGHT PALETTES", th))
        .child(cards_a)
        .child(cards_b)
        .child(settings_section("02 // TECHNICAL GRID", "24 PT // 120 PT MAJOR", th))
        .child(toggle)
        .child(settings_section("03 // WINDOW CAPTURE", "WINDOW MODE ONLY", th))
        .child(shadow_toggle);
    if let Some(row_el) = picker_row {
        content = content.child(row_el);
    }
    content = content
        .child(settings_section("04 // SAVE", "TOOLBAR SAVE + DIRECT SAVE", th))
        .child(save_modes);
    if let Some(row_el) = folder_row {
        content = content.child(row_el);
    }
    content = content
        .child(after_row)
        .child(settings_section("05 // CLIPBOARD", "CAPTURE DELIVERY", th))
        .child(clip_modes)
        .child(settings_section("06 // REFERENCE", "KEYBOARD + POINTER", th))
        .child(reference)
        .child(el().h(8.0))
        .child(footer);
    // Settings uses a plain sheet (no grid background); the grid setting still applies to the
    // capture overlay and editor.
    let sheet = col().key("settings-sheet").w_full().child(content);
    let scroll = col().key("settings-scroll").w_full().grow(1.0).min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false }).child(sheet);
    if show_titlebar {
        root.child(
            col().key("settings-shell").w_full().h_full()
                .child(settings_titlebar(th, cx.is_maximized(), insets))
                .child(el().key("settings-titlebar-rule").w_full().h(1.0).fill(th.border_dim))
                .child(scroll),
        )
    } else {
        root.child(scroll.h_full())
    }
}

fn fill_demo_annotations(s: &mut State) {
    let Some(crop) = &s.crop else { return };
    let w = crop.img.w as f32;
    let h = crop.img.h as f32;
    s.annotations.push(Annotation {
        tool: Tool::Marker,
        rgb: PALETTE[2].0,
        width_px: width_for(Tool::Marker, 1, s.dpi),
        points: vec![[w * 0.12, h * 0.3], [w * 0.45, h * 0.31], [w * 0.86, h * 0.3]],
    });
    let mut pen = Vec::new();
    for i in 0..=40 {
        let t = i as f32 / 40.0;
        pen.push([w * (0.15 + 0.32 * t), h * (0.62 + 0.055 * (t * std::f32::consts::TAU * 1.5).sin())]);
    }
    s.annotations.push(Annotation { tool: Tool::Pen, rgb: PALETTE[1].0, width_px: width_for(Tool::Pen, 1, s.dpi), points: pen });
    s.annotations.push(Annotation {
        tool: Tool::Rect,
        rgb: PALETTE[4].0,
        width_px: width_for(Tool::Rect, 1, s.dpi),
        points: vec![[w * 0.56, h * 0.5], [w * 0.87, h * 0.82]],
    });
    s.annotations.push(Annotation {
        tool: Tool::Arrow,
        rgb: PALETTE[3].0,
        width_px: width_for(Tool::Arrow, 1, s.dpi),
        points: vec![[w * 0.13, h * 0.82], [w * 0.5, h * 0.48]],
    });
}

/// Background Print Screen listener (wew.exe --daemon). Started at sign-in by the installer.
/// PrtSc opens the capture window, PrtSc+1..4 open it in Rectangle / Window / Full-screen /
/// Freeform, and Win+PrtSc captures, copies and saves every display with no window.
#[cfg(target_os = "windows")]
fn run_daemon() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if !keywatch::single_instance("Local\\wew-printscreen-listener") {
        return;
    }
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(_) => return,
    };
    let launch_exe = exe.clone();
    let launch = move |arg: &'static str| {
        let mut cmd = std::process::Command::new(&launch_exe);
        cmd.arg(arg)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let _ = cmd.spawn();
    };
    let hook = keywatch::start_hook(move |event| match event {
        keywatch::HotkeyEvent::QuickFullscreen => launch("--quick-fullscreen"),
        keywatch::HotkeyEvent::Capture(2) => launch("--capture=window"),
        keywatch::HotkeyEvent::Capture(3) => launch("--capture=fullscreen"),
        keywatch::HotkeyEvent::Capture(4) => launch("--capture=freeform"),
        keywatch::HotkeyEvent::Capture(_) => launch("--capture=rectangle"),
    });
    if hook.is_ok() {
        // Notification-area icon (hidden-icons overflow), tooltip "Wew". Left-click opens wew
        // Settings; right-click shows a Settings / Exit menu. Exit terminates every wew process.
        let tray_exe = exe;
        let _ = wintray::add_tray_icon(
            "Wew",
            move || {
                let mut cmd = std::process::Command::new(&tray_exe);
                cmd.arg("--settings")
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                let _ = cmd.spawn();
            },
            || {
                let mut cmd = std::process::Command::new("taskkill");
                cmd.args(["/IM", "wew.exe", "/F", "/T"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                let _ = cmd.spawn();
                std::process::exit(0);
            },
        );
        loop {
            std::thread::park();
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    #[cfg(target_os = "windows")]
    if args.iter().any(|a| a == "--daemon") {
        run_daemon();
        return;
    }
    let quick_fullscreen = args.iter().any(|a| a == "--quick-fullscreen");
    let initial_capture_mode: Option<CaptureMode> = args.iter().find_map(|a| match a.strip_prefix("--capture=") {
        Some("window") => Some(CaptureMode::Window),
        Some("fullscreen") => Some(CaptureMode::Fullscreen),
        Some("freeform") => Some(CaptureMode::Freeform),
        Some("rectangle") => Some(CaptureMode::Rectangle),
        _ => None,
    });
    // Make sure the background Print Screen listener is running whenever wew is launched
    // normally (shortcut, --settings, capture, etc.), so PrtSc never falls through to the
    // Windows Snipping Tool. Single-instance: an existing daemon just stays as it is.
    #[cfg(target_os = "windows")]
    if !quick_fullscreen {
        use std::os::windows::process::CommandExt;
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .arg("--daemon")
                .creation_flags(0x0800_0000)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
    let demo = std::env::var("WEW_DEMO").unwrap_or_default();
    let autotest = std::env::var("WEW_AUTOTEST").unwrap_or_default();
    let settings_only = args.iter().any(|a| a == "--settings");
    rune::set_app_id("wew");
    rune::run_windows_with(RunOptions { accessory: true }, move |displays: &[Display]| {
        let captures: Vec<Result<ImageBuf, String>> = if settings_only {
            Vec::new()
        } else {
            std::thread::scope(|scope| {
                let jobs: Vec<_> = displays
                    .iter()
                    .enumerate()
                    .map(|(i, d)| scope.spawn(move || platform::capture_display(d, i)))
                    .collect();
                jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err("capture worker panicked".to_owned()))).collect()
            })
        };
        let loaded = load_settings();
        if quick_fullscreen {
            // Win+PrtSc: capture every display, save each PNG to the configured folder and copy
            // the primary display to the clipboard, with no window or editor ever shown.
            let dir = effective_save_dir(&loaded);
            let _ = std::fs::create_dir_all(&dir);
            let stamp = timestamp_name();
            let stem = stamp.trim_end_matches(".png").to_owned();
            let primary_index = displays.iter().position(|d| d.primary).unwrap_or(0);
            let mut pngs: Vec<Option<Vec<u8>>> = Vec::new();
            for (i, captured) in captures.into_iter().enumerate() {
                let png = match captured {
                    Ok(img) => encode_png(img.w, img.h, &img.rgba).ok(),
                    Err(_) => None,
                };
                if let Some(bytes) = &png {
                    let name = if i == 0 { format!("{stem}.png") } else { format!("{stem}_{}.png", i + 1) };
                    let _ = std::fs::write(dir.join(name), bytes);
                }
                pngs.push(png);
            }
            if let Some(Some(png)) = pngs.get(primary_index).or_else(|| pngs.iter().find(|p| p.is_some())) {
                let _ = platform::copy_png_to_clipboard(png);
            }
            std::process::exit(0);
        }
        let shared_settings = Arc::new(Mutex::new(loaded.clone()));
        let handles: Handles = Arc::new(Mutex::new(Vec::new()));
        let suspended: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let window_slot: Arc<Mutex<Option<WindowHandle>>> = Arc::new(Mutex::new(None));
        let editor_slot: Arc<Mutex<Option<WindowHandle>>> = Arc::new(Mutex::new(None));
        let app = App::new(host_spec()).windowless();
        let app_handle = app.handle();
        let quit_handle = app_handle.clone();
        let quit: Arc<dyn Fn() + Send + Sync> = Arc::new(move || quit_handle.quit());
        let host_state = Host {
            settings: shared_settings.clone(),
            overlays: handles.clone(),
            app: app_handle.clone(),
            window: window_slot.clone(),
            suspended: suspended.clone(),
            editor: Arc::new(Mutex::new(None)),
            editor_window: editor_slot.clone(),
        };
        let mut app = app.init(move || host_state);
        let open_settings: OpenSettings = {
            let handles = handles.clone();
            let suspended = suspended.clone();
            let window_slot = window_slot.clone();
            Arc::new(move |key: &str| {
                if let Ok(entries) = handles.lock() {
                    for (_, handle) in entries.iter() {
                        handle.hide();
                    }
                }
                if let Ok(mut slot) = suspended.lock() {
                    *slot = Some(key.to_owned());
                }
                if let Some(window) = window_slot.lock().ok().and_then(|w| w.clone()) {
                    window.open();
                    window.focus();
                }
            })
        };
        // Windows/macOS: captures are handed to the normal editor window instead of staying in
        // the full-screen overlay.
        let open_editor_handoff: Option<EditorHandoff> = if WINDOWED_EDITOR {
            let handle = app_handle.clone();
            Some(Arc::new(move |img: ImageBuf, dpi: f32| {
                let handle = handle.clone();
                handle.update(move |host: &mut Host, tx: &mut Tx| {
                    host.open_editor(img, dpi);
                    tx.instant();
                });
            }))
        } else {
            None
        };
        let mut primary_handle: Option<OverlayHandle<State>> = None;
        let mut count = 0usize;
        for (display, captured) in displays.iter().zip(captures.into_iter()) {
            let screen = match captured {
                Ok(img) => img,
                Err(e) => {
                    eprintln!("wew: {e}");
                    continue;
                }
            };
            let key = display.name.clone().unwrap_or_else(|| format!("display-{count}"));
            if std::env::var_os("WEW_DEBUG").is_some() {
                eprintln!("wew: display key={key:?} name={:?} pos={:?} size={:?} scale={} captured={}x{}", display.name, display.position, display.size, display.scale, screen.w, screen.h);
            }
            let state = State::new(key.clone(), display.position, display.scale as f32, screen, handles.clone(), quit.clone(), loaded.clone(), open_settings.clone(), open_editor_handoff.clone(), initial_capture_mode.unwrap_or(CaptureMode::Rectangle));
            let target = display.id.clone().map_or(DisplayTarget::Primary, DisplayTarget::Id);
            let (lw, lh) = state.logical;
            let spec = OverlaySpec::new("WEW", (lw, lh), view)
                .options(OverlayOptions {
                    display: target,
                    placement: Some(OverlayPlacement::FullScreen),
                    level: OverlayLevel::AboveStatus,
                    input: OverlayInput::All,
                    keys: rune::KeyPolicy::Exclusive,
                    inhibit_shortcuts: true,
                    ..Default::default()
                })
                .on_key(on_key)
                .suspend_during_file_dialog(true);
            let handle = app.overlay(spec, state);
            handles.lock().unwrap().push((key, handle.clone()));
            if primary_handle.is_none() {
                primary_handle = Some(handle);
            }
            count += 1;
        }
        let _ = count;
        let entries: Vec<(String, OverlayHandle<State>)> = handles.lock().unwrap().clone();
        for (_, h) in entries.iter() {
            h.show();
        }
        // Give keyboard focus to the overlay on niri's focused output; otherwise exclusive
        // keyboard interactivity can land on a different monitor and Escape goes nowhere.
        let focused = platform::focused_output_name();
        if let Some((_, h)) = focused.as_deref().and_then(|name| entries.iter().find(|(key, _)| key == name)) {
            h.request_keys();
        } else {
            for (_, h) in entries.iter() {
                h.request_keys();
            }
        }
        let all_handles: Vec<OverlayHandle<State>> = entries.iter().map(|(_, h)| h.clone()).collect();
        // Both shared windows use wew's blueprint titlebar band on every desktop platform: on
        // Windows with its own squared caption buttons (controls(false); Rune keeps the resize
        // edges, Aero Snap, double-click maximize and the window menu), on macOS with the
        // native traffic lights centred in the band, and on Linux through Rune's frame where
        // the compositor has none (GNOME Wayland) or the native frame everywhere else.
        let settings_spec = SharedWindowSpec::new("settings", "Wew Settings", (860.0, 790.0), settings_view)
            .options(WindowOptions::default().visible(false).resizable(true).min_size((760.0, 680.0)))
            .titlebar(titlebar_spec(SETTINGS_TITLEBAR_HEIGHT))
            .centered()
            .keep_running()
            .on_key(settings_on_key)
            .on_close_request(settings_on_close_request);
        let settings_window = app_handle.open_shared_window(settings_spec);
        if let Ok(mut slot) = window_slot.lock() {
            *slot = Some(settings_window.clone());
        }
        let editor_spec = SharedWindowSpec::new("editor", "Wew Editor", (1100.0, 760.0), editor_window_view)
            .options(WindowOptions::default().visible(false).resizable(true).min_size((640.0, 480.0)))
            .titlebar(titlebar_spec(EDITOR_TITLEBAR_HEIGHT))
            .centered()
            .keep_running()
            .on_key(editor_window_on_key)
            .on_close_request(editor_window_on_close_request);
        let editor_window = app_handle.open_shared_window(editor_spec);
        if let Ok(mut slot) = editor_slot.lock() {
            *slot = Some(editor_window);
        }
        // Give the shared windows the rounded W taskbar icon from wew.exe's embedded resource.
        #[cfg(target_os = "windows")]
        {
            winicon::apply_icon_when_ready("Wew Settings");
            winicon::apply_icon_when_ready("Wew Editor");
        }
        if settings_only {
            settings_window.open();
        }
        let autotest_wanted = std::env::var("WEW_AUTOTEST_DISPLAY").unwrap_or_default();
        if !autotest.is_empty() {
            let keys: Vec<String> = handles.lock().map(|h| h.iter().map(|(k, _)| k.clone()).collect()).unwrap_or_default();
            eprintln!("wew autotest={autotest} wanted={autotest_wanted:?} keys={keys:?}");
        }
        let autotest_index: usize = autotest_wanted.parse().ok().unwrap_or(0);
        let autotest_handle = handles.lock().ok()
            .and_then(|h| h.iter().find(|(key, _)| key == &autotest_wanted).map(|(_, handle)| handle.clone()))
            .or_else(|| all_handles.get(autotest_index).cloned())
            .or_else(|| primary_handle.clone());
        if let Some(handle) = autotest_handle {
            if demo == "editor" {
                handle.update(|s, tx| {
                    begin_editor(s, None, tx);
                    fill_demo_annotations(s);
                    s.status = None;
                });
            }
            if demo == "menu" {
                handle.update(|s, tx| {
                    s.menu_open = true;
                    tx.instant();
                });
            }
            if demo == "window-panel" {
                handle.update(|s, tx| {
                    select_capture_mode(s, CaptureMode::Window);
                    tx.instant();
                });
            }
            if autotest == "barcancel" || autotest == "barsettings" || autotest == "fullscreen" || autotest == "freeform" || autotest == "window" || autotest == "lasso" {
                let mode_test = autotest.clone();
                let handle_for_select = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(4500));
                    let click = |x: f32, y: f32| {
                        handle_for_select.send_pointer(rune::PointerInput::move_to(x, y));
                        std::thread::sleep(Duration::from_millis(70));
                        handle_for_select.send_pointer(rune::PointerInput::down(x, y, PointerButton::Primary));
                        std::thread::sleep(Duration::from_millis(50));
                        handle_for_select.send_pointer(rune::PointerInput::up(x, y, PointerButton::Primary));
                    };
                    let open_mode = |item_y: f32| {
                        click(626.0, 39.0);
                        std::thread::sleep(Duration::from_millis(250));
                        click(664.0, item_y);
                        std::thread::sleep(Duration::from_millis(350));
                    };
                    match mode_test.as_str() {
                        "barcancel" | "barsettings" => {
                            let x = if mode_test == "barcancel" { 1330.0 } else { 1247.0 };
                            click(x, 39.0);
                        }
                        "fullscreen" => {
                            open_mode(145.0);
                            click(700.0, 500.0);
                        }
                        "freeform" => {
                            open_mode(177.0);
                            let pts = [(500.0_f32, 300.0_f32), (900.0, 280.0), (1100.0, 500.0), (950.0, 800.0), (550.0, 750.0), (420.0, 500.0), (500.0, 300.0)];
                            handle_for_select.send_pointer(rune::PointerInput::move_to(pts[0].0, pts[0].1));
                            std::thread::sleep(Duration::from_millis(60));
                            handle_for_select.send_pointer(rune::PointerInput::down(pts[0].0, pts[0].1, PointerButton::Primary));
                            for pair in pts.windows(2) {
                                for step in 1..=10 {
                                    let t = step as f32 / 10.0;
                                    let x = pair[0].0 + (pair[1].0 - pair[0].0) * t;
                                    let y = pair[0].1 + (pair[1].1 - pair[0].1) * t;
                                    handle_for_select.send_pointer(rune::PointerInput::move_to(x, y));
                                    std::thread::sleep(Duration::from_millis(12));
                                }
                            }
                            handle_for_select.send_pointer(rune::PointerInput::up(500.0, 300.0, PointerButton::Primary));
                        }
                        "window" => {
                            open_mode(113.0);
                            std::thread::sleep(Duration::from_millis(500));
                            click(820.0, 148.0);
                        }
                        "lasso" => {
                            open_mode(177.0);
                            let pts = [
                                (500.0_f32, 300.0_f32), (1000.0, 280.0), (1150.0, 700.0), (500.0, 800.0),
                                (450.0, 450.0), (1050.0, 500.0), (800.0, 850.0), (600.0, 350.0), (1100.0, 750.0),
                            ];
                            handle_for_select.send_pointer(rune::PointerInput::move_to(pts[0].0, pts[0].1));
                            std::thread::sleep(Duration::from_millis(60));
                            handle_for_select.send_pointer(rune::PointerInput::down(pts[0].0, pts[0].1, PointerButton::Primary));
                            for pair in pts.windows(2) {
                                for step in 1..=18 {
                                    let t = step as f32 / 18.0;
                                    let x = pair[0].0 + (pair[1].0 - pair[0].0) * t;
                                    let y = pair[0].1 + (pair[1].1 - pair[0].1) * t;
                                    handle_for_select.send_pointer(rune::PointerInput::move_to(x, y));
                                    std::thread::sleep(Duration::from_millis(8));
                                }
                            }
                        }
                        _ => {}
                    }
                });
            }
            if autotest == "select" || autotest == "save" || autotest == "saveask" || autotest == "click" || autotest == "draw" || autotest == "close" || autotest == "rightclick" || autotest == "settings" || autotest == "settingsui" {
                let test_settings = autotest == "settings" || autotest == "settingsui";
                let test_saveask = autotest == "saveask";
                let test_save = autotest == "save";
                let test_click = autotest == "click";
                let test_draw = autotest == "draw";
                let test_close = autotest == "close";
                let test_rightclick = autotest == "rightclick";
                let handle_for_select = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(4500));
                    let click = |x: f32, y: f32| {
                        handle_for_select.send_pointer(rune::PointerInput::move_to(x, y));
                        std::thread::sleep(Duration::from_millis(70));
                        handle_for_select.send_pointer(rune::PointerInput::down(x, y, PointerButton::Primary));
                        std::thread::sleep(Duration::from_millis(50));
                        handle_for_select.send_pointer(rune::PointerInput::up(x, y, PointerButton::Primary));
                    };
                    let drag = |x0: f32, y0: f32, x1: f32, y1: f32| {
                        handle_for_select.send_pointer(rune::PointerInput::move_to(x0, y0));
                        std::thread::sleep(Duration::from_millis(60));
                        handle_for_select.send_pointer(rune::PointerInput::down(x0, y0, PointerButton::Primary));
                        for i in 1..=18 {
                            let t = i as f32 / 18.0;
                            let x = x0 + (x1 - x0) * t;
                            let y = y0 + (y1 - y0) * t + (t * std::f32::consts::TAU).sin() * 8.0 * (1.0 - t) * t * 4.0;
                            handle_for_select.send_pointer(rune::PointerInput::move_to(x, y));
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        handle_for_select.send_pointer(rune::PointerInput::up(x1, y1, PointerButton::Primary));
                    };
                    if test_click {
                        click(600.0, 420.0);
                        std::thread::sleep(Duration::from_millis(1800));
                        click(1228.0, 44.0);
                        return;
                    }
                    let start = (360.0_f32, 260.0_f32);
                    let end = (1500.0_f32, 980.0_f32);
                    handle_for_select.send_pointer(rune::PointerInput::move_to(start.0, start.1));
                    std::thread::sleep(Duration::from_millis(80));
                    handle_for_select.send_pointer(rune::PointerInput::down(start.0, start.1, PointerButton::Primary));
                    for i in 1..=14 {
                        let t = i as f32 / 14.0;
                        let x = start.0 + (end.0 - start.0) * t;
                        let y = start.1 + (end.1 - start.1) * t;
                        handle_for_select.send_pointer(rune::PointerInput::move_to(x, y));
                        std::thread::sleep(Duration::from_millis(18));
                    }
                    handle_for_select.send_pointer(rune::PointerInput::up(end.0, end.1, PointerButton::Primary));
                    if test_settings {
                        std::thread::sleep(Duration::from_millis(1800));
                        handle_for_select.update(|s, _tx| {
                            (s.open_settings)(&s.display_key);
                        });
                        return;
                    }
                    if test_close {
                        std::thread::sleep(Duration::from_millis(1600));
                        click(1330.0, 44.0);
                        return;
                    }
                    if test_rightclick {
                        std::thread::sleep(Duration::from_millis(1600));
                        handle_for_select.send_pointer(rune::PointerInput::move_to(600.0, 420.0));
                        std::thread::sleep(Duration::from_millis(60));
                        handle_for_select.send_pointer(rune::PointerInput::down(600.0, 420.0, PointerButton::Secondary));
                        std::thread::sleep(Duration::from_millis(40));
                        handle_for_select.send_pointer(rune::PointerInput::up(600.0, 420.0, PointerButton::Secondary));
                        return;
                    }
                    if test_draw {
                        std::thread::sleep(Duration::from_millis(1600));
                        drag(600.0, 400.0, 1000.0, 600.0);
                        std::thread::sleep(Duration::from_millis(400));
                        click(754.0, 44.0);
                        std::thread::sleep(Duration::from_millis(250));
                        drag(700.0, 480.0, 1180.0, 780.0);
                        std::thread::sleep(Duration::from_millis(500));
                        click(1281.0, 44.0);
                        return;
                    }
                    if test_save || test_saveask {
                        std::thread::sleep(Duration::from_millis(1600));
                        if test_saveask {
                            handle_for_select.update(|s, tx| {
                                save_action_tx(s, tx);
                            });
                            return;
                        }
                        handle_for_select.update(|s, _| {
                            // Draw one demo stroke so the saved file proves annotation export.
                            if let Some(crop) = s.crop.as_ref() {
                                let w = crop.img.w as f32;
                                let h = crop.img.h as f32;
                                s.annotations.push(Annotation {
                                    tool: Tool::Arrow,
                                    rgb: PALETTE[1].0,
                                    width_px: width_for(Tool::Arrow, 1, s.dpi),
                                    points: vec![[w * 0.12, h * 0.18], [w * 0.62, h * 0.72]],
                                });
                                s.status = Some("Autotest annotations added".to_owned());
                            }
                        });
                        std::thread::sleep(Duration::from_millis(700));
                        handle_for_select.update(|s, tx| {
                            save_action_tx(s, tx);
                            copy_action(s);
                        });
                    }
                });
            }
        }
        if autotest == "settings" || autotest == "settingsui" {
            let close_ui = autotest == "settingsui";
            let host_handle = app_handle.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(10500));
                host_handle.update(|host: &mut Host, _tx| {
                    host.set_theme(ThemeId::WhiteGrey);
                    host.toggle_grid();
                });
                if close_ui {
                    std::thread::sleep(Duration::from_millis(900));
                    host_handle.update(|host: &mut Host, _tx| host.close_window());
                }
            });
        }
        if all_handles.is_empty() && !settings_only {
            eprintln!("wew: no display could be captured");
            app_handle.quit();
        }
        vec![WindowSpec::from_app("snip", app).options(WindowOptions::default().visible(false).transparent(true))]
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(w: u32, h: u32) -> ImageBuf {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, 40, 255]);
            }
        }
        ImageBuf { w, h, rgba }
    }

    #[test]
    fn crop_copies_the_requested_region() {
        let img = sample(10, 8);
        let c = crop_image(&img, 2, 1, 6, 5);
        assert_eq!((c.w, c.h), (4, 4));
        assert_eq!(&c.rgba[0..4], &[2, 1, 40, 255]);
        assert_eq!(&c.rgba[((3 * 4 + 3) * 4)..((3 * 4 + 3) * 4 + 4)], &[5, 4, 40, 255]);
    }

    #[test]
    fn editor_geometry_fits_inside_the_screen() {
        let g = editor_geom(3840, 2160, (3072.0, 1728.0));
        assert!(g.ox >= 0.0 && g.oy >= 96.0);
        assert!(g.ox + g.dw <= 3072.0 + 0.01);
        assert!(g.oy + g.dh <= 1728.0 - 56.0 + 0.01);
        let small = editor_geom(200, 100, (1920.0, 1080.0));
        assert!((small.dw - 200.0).abs() < 0.01 && (small.fit - 1.0).abs() < 0.001);
    }

    #[test]
    fn png_roundtrip_preserves_pixels() {
        let img = sample(16, 12);
        let png = encode_png(img.w, img.h, &img.rgba).unwrap();
        let back = decode_png(&png).unwrap();
        assert_eq!((back.w, back.h), (img.w, img.h));
        assert_eq!(back.rgba, img.rgba);
    }

    #[test]
    fn window_shadow_respects_alpha_and_adds_padding() {
        let (w, h) = (24_u32, 20_u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                // Opaque blue center with transparent rounded-off corners.
                let corner = (x < 3 || x >= w - 3) && (y < 3 || y >= h - 3);
                if !corner {
                    rgba[i] = 20;
                    rgba[i + 1] = 80;
                    rgba[i + 2] = 200;
                    rgba[i + 3] = 255;
                }
            }
        }
        let src = ImageBuf { w, h, rgba };
        let out = add_window_shadow(&src, 1.0);
        assert!(out.w > w && out.h > h);
        let ow = out.w as usize;
        let oh = out.h as usize;
        let cx = ow / 2;
        let cy = oh / 2;
        let ci = (cy * ow + cx) * 4;
        assert_eq!(&out.rgba[ci..ci + 4], &[20, 80, 200, 255]);
        // The top-left corner of the padded image stays largely transparent.
        assert!(out.rgba[3] < 80, "corner alpha {}", out.rgba[3]);
        // Some shadow exists just outside the window's bottom edge (semi-transparent dark).
        let pad = (ow - w as usize) / 2;
        let by = pad + h as usize + 4;
        let bx = ow / 2;
        let bi = (by * ow + bx) * 4;
        assert!(out.rgba[bi + 3] > 0 && out.rgba[bi + 3] < 255, "shadow alpha {}", out.rgba[bi + 3]);
    }

    #[test]
    fn rounded_window_mask_clips_only_the_corners() {
        let mut img = ImageBuf { w: 40, h: 40, rgba: [40_u8, 80, 120, 255].repeat(40 * 40) };
        apply_rounded_window_corners(&mut img, 12.0, 1.0);
        assert_eq!(img.rgba[3], 0, "top-left corner should be clipped transparent");
        let center = ((20 * 40 + 20) * 4) as usize;
        assert_eq!(img.rgba[center + 3], 255, "center stays opaque");
        let edge = ((20 * 40) * 4) as usize;
        assert_eq!(img.rgba[edge + 3], 255, "edge midpoints stay opaque");
        // Scale is applied to the corner radius (1.25x makes a slightly larger transparent corner).
        let mut scaled = ImageBuf { w: 40, h: 40, rgba: [40_u8, 80, 120, 255].repeat(40 * 40) };
        apply_rounded_window_corners(&mut scaled, 12.0, 1.25);
        let px = ((3 * 40 + 3) * 4 + 3) as usize;
        assert!(scaled.rgba[px] < img.rgba[px], "scaled radius should reach further into the corner");
    }

    #[test]
    fn export_preserves_transparent_window_corners() {
        let (w, h) = (8_u32, 8_u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 2..6 {
            for x in 2..6 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i] = 220;
                rgba[i + 1] = 40;
                rgba[i + 2] = 30;
                rgba[i + 3] = 255;
            }
        }
        let img = ImageBuf { w, h, rgba };
        let pixels = Pixels::from_rgba(img.w, img.h, img.rgba.clone());
        let handles: Handles = Arc::new(Mutex::new(Vec::new()));
        let mut s = State::new("test".into(), 1.0, sample(8, 8), handles, Arc::new(|| {}), Settings::default(), Arc::new(|_| {}));
        s.crop = Some(Crop { img, pixels });
        s.mode = Mode::Editing;
        let png = render_png(&s).unwrap();
        let out = decode_png(&png).unwrap();
        assert_eq!(out.rgba[3], 0, "transparent corner should stay transparent");
        let ci = ((4 * 8 + 4) * 4) as usize;
        assert_eq!(&out.rgba[ci..ci + 4], &[220, 40, 30, 255]);
    }

    #[test]
    fn freeform_crop_masks_outside_the_loop() {
        let screen = sample(100, 100);
        let lasso = [[50.0_f32, 10.0], [90.0, 50.0], [50.0, 90.0], [10.0, 50.0], [50.0, 10.0]];
        let img = freeform_crop(&screen, &lasso, (100.0, 100.0)).unwrap();
        assert_eq!((img.w, img.h), (80, 80));
        assert_eq!(img.rgba[3], 0, "outside the diamond is transparent");
        let ci = ((40 * 80 + 40) * 4) as usize;
        assert_eq!(img.rgba[ci + 3], 255, "inside the loop is opaque");
    }

    #[test]
    fn export_draws_annotations_over_the_crop() {
        let img = sample(120, 80);
        let pixels = Pixels::from_rgba(img.w, img.h, img.rgba.clone());
        let handles: Handles = Arc::new(Mutex::new(Vec::new()));
        let mut s = State::new("test".into(), 1.0, img.clone(), handles, Arc::new(|| {}), Settings::default(), Arc::new(|_| {}));
        s.crop = Some(Crop { img, pixels });
        s.mode = Mode::Editing;
        s.annotations.push(Annotation { tool: Tool::Rect, rgb: [255, 0, 0], width_px: 6.0, points: vec![[10.0, 10.0], [80.0, 60.0]] });
        let png = render_png(&s).unwrap();
        let out = decode_png(&png).unwrap();
        assert_eq!((out.w, out.h), (120, 80));
        // A pixel on the rectangle's top edge becomes red-dominant.
        let idx = ((10 * 120) + 40) * 4;
        assert!(out.rgba[idx] > 180 && out.rgba[idx + 1] < 100, "pixel was {:?}", &out.rgba[idx..idx + 4]);
        // A pixel far outside the rectangle is unchanged.
        let idx2 = ((70 * 120) + 110) * 4;
        assert_eq!(&out.rgba[idx2..idx2 + 4], &[110, 70, 40, 255]);
    }
    #[test]
    fn timestamp_name_is_cross_platform_and_utc() {
        assert_eq!(timestamp_name_from_unix(0), "Snip_1970-01-01_00-00-00.png");
        assert_eq!(timestamp_name_from_unix(1_709_164_800), "Snip_2024-02-29_00-00-00.png");
        assert_eq!(timestamp_name_from_unix(1_700_000_000), "Snip_2023-11-14_22-13-20.png");
    }

}
