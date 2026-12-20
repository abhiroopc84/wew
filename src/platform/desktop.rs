use std::borrow::Cow;
use std::path::PathBuf;

use rune::{Display, NativeDisplayId};

use crate::{ImageBuf, WindowChoice, home_dir};

pub const LAUNCH_SHORTCUT: &str = if cfg!(target_os = "macos") { "BIND A SHORTCUT" } else { "PRTSC // WIN+PRTSC" };
pub const PRIMARY_MOD: &str = if cfg!(target_os = "macos") { "CMD" } else { "CTRL" };

pub fn focused_output_name() -> Option<String> {
    None
}

pub fn settings_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/wew/settings.conf")
    }
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData/Roaming"));
        base.join("wew").join("settings.conf")
    }
}

pub fn screenshots_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        // Honor System Settings > Screenshots > Other location if the user changed it.
        if let Ok(out) = std::process::Command::new("defaults")
            .args(["read", "com.apple.screencapture", "location"])
            .output()
        {
            if out.status.success() {
                let raw = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                if !raw.is_empty() {
                    if let Some(rest) = raw.strip_prefix("~/") {
                        return home_dir().join(rest);
                    }
                    if raw == "~" {
                        return home_dir();
                    }
                    if raw.starts_with('/') {
                        return PathBuf::from(raw);
                    }
                }
            }
        }
        home_dir().join("Desktop")
    }
    #[cfg(target_os = "windows")]
    {
        // Prefer OneDrive's Pictures/Screenshots when Explorer has redirected it there.
        if let Ok(one_drive) = std::env::var("OneDrive") {
            let candidate = PathBuf::from(one_drive).join("Pictures").join("Screenshots");
            if candidate.exists() {
                return candidate;
            }
        }
        home_dir().join("Pictures").join("Screenshots")
    }
}

fn native_display_matches(monitor: &xcap::Monitor, display: &Display) -> bool {
    let Some(native) = display.native_id() else { return false };
    let Ok(id) = monitor.id() else { return false };
    match native {
        #[cfg(target_os = "macos")]
        NativeDisplayId::MacOS(native_id) => native_id == id,
        #[cfg(target_os = "windows")]
        NativeDisplayId::Windows(hmonitor) => (hmonitor as usize & 0xffff_ffff) as u32 == id,
        _ => false,
    }
}

fn model_digits(name: &str) -> Option<String> {
    let idx = name.rfind('#')?;
    let digits: String = name[idx + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() { None } else { Some(digits) }
}

fn monitor_name_matches(monitor: &xcap::Monitor, display: &Display) -> bool {
    let Some(wanted) = display.name.as_deref() else { return false };
    let Ok(name) = monitor.name() else { return false };
    if wanted.eq_ignore_ascii_case(&name) {
        return true;
    }
    // Rune names macOS displays "Monitor #<model>" and xcap names them "Display #<model>".
    match (model_digits(wanted), model_digits(&name)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn monitor_geometry_matches(monitor: &xcap::Monitor, display: &Display) -> bool {
    #[cfg(target_os = "windows")]
    {
        let (Ok(x), Ok(y), Ok(w), Ok(h)) = (monitor.x(), monitor.y(), monitor.width(), monitor.height()) else {
            return false;
        };
        (x - display.position.0).abs() <= 2
            && (y - display.position.1).abs() <= 2
            && w.abs_diff(display.size.0) <= 2
            && h.abs_diff(display.size.1) <= 2
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (monitor, display);
        false
    }
}

fn capture_error_message(err: impl std::fmt::Display) -> String {
    #[cfg(target_os = "macos")]
    {
        format!(
            "could not capture display: {err} (grant Screen Recording permission in System Settings > Privacy & Security > Screen Recording, then relaunch wew)"
        )
    }
    #[cfg(target_os = "windows")]
    {
        format!("could not capture display: {err}")
    }
}

fn image_from_xcap(img: image::RgbaImage) -> Result<ImageBuf, String> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err("capture returned an empty image".to_owned());
    }
    let rgba = img.into_raw();
    #[cfg(target_os = "windows")]
    let rgba = {
        // GDI/PrintWindow bitmaps are opaque; some drivers leave the unused alpha byte at 0.
        // Window rounding is applied explicitly afterwards by apply_rounded_window_corners.
        let mut rgba = rgba;
        for p in rgba.chunks_exact_mut(4) {
            p[3] = 255;
        }
        rgba
    };
    #[cfg(target_os = "macos")]
    {
        // CoreGraphics window captures can already carry rounded-corner alpha; if every pixel
        // is transparent the capture failed (usually missing Screen Recording permission).
        if rgba.chunks_exact(4).all(|p| p[3] == 0) {
            return Err("capture returned an empty transparent image (check Screen Recording permission)".to_owned());
        }
    }
    Ok(ImageBuf { w, h, rgba })
}

pub fn capture_display(display: &Display, index: usize) -> Result<ImageBuf, String> {
    let monitors = xcap::Monitor::all().map_err(capture_error_message)?;
    if monitors.is_empty() {
        return Err("no displays found".to_owned());
    }
    let chosen = monitors
        .iter()
        .find(|m| native_display_matches(m, display))
        .or_else(|| monitors.iter().find(|m| monitor_name_matches(m, display)))
        .or_else(|| monitors.iter().find(|m| monitor_geometry_matches(m, display)))
        .or_else(|| monitors.get(index))
        .ok_or_else(|| "display is no longer available".to_owned())?;
    let img = chosen.capture_image().map_err(capture_error_message)?;
    image_from_xcap(img)
}

pub fn copy_png_to_clipboard(png: &[u8]) -> Result<(), String> {
    let img = crate::decode_png(png)?;
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("clipboard unavailable: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: img.w as usize,
            height: img.h as usize,
            bytes: Cow::Owned(img.rgba),
        })
        .map_err(|e| format!("clipboard write failed: {e}"))
}

/// Describes one capturable top-level window, skipping wew's own windows, minimized and
/// tiny helper windows. The bounds are in physical desktop pixels.
fn window_choice(w: &xcap::Window) -> Option<WindowChoice> {
    let pid = w.pid().ok()?;
    if pid == std::process::id() {
        return None;
    }
    if w.is_minimized().unwrap_or(false) {
        return None;
    }
    let (Ok(x), Ok(y), Ok(width), Ok(height)) = (w.x(), w.y(), w.width(), w.height()) else { return None };
    if width < 80 || height < 50 {
        return None;
    }
    let title = w.title().unwrap_or_default().trim().to_owned();
    let app = w.app_name().unwrap_or_default().trim().to_owned();
    if title.is_empty() && app.is_empty() {
        return None;
    }
    let id = w.id().ok()?;
    let title_display = if title.is_empty() { "(untitled)".to_owned() } else { title };
    let app_id = if app.is_empty() { "unknown".to_owned() } else { app };
    Some(WindowChoice { id: id as u64, app_id, title: title_display, tag: "WINDOW".to_owned(), x, y, w: width, h: height })
}

pub fn window_choices() -> Result<Vec<WindowChoice>, String> {
    let windows = xcap::Window::all().map_err(|e| format!("could not list windows: {e}"))?;
    let mut out = Vec::new();
    for w in windows {
        if out.len() >= 8 {
            break;
        }
        if let Some(choice) = window_choice(&w) {
            out.push(choice);
        }
    }
    if out.is_empty() {
        return Err("no capturable windows found (on macOS, grant Screen Recording permission)".to_owned());
    }
    Ok(out)
}

/// Returns the topmost capturable window under a physical desktop pixel, or None when the
/// point is over the desktop or one of wew's own windows. xcap lists top-level windows in
/// z-order, so the first window whose bounds contain the point is the one the user sees there.
pub fn window_at_point(px: i32, py: i32) -> Result<Option<WindowChoice>, String> {
    let windows = xcap::Window::all().map_err(|e| format!("could not list windows: {e}"))?;
    for w in windows {
        let Some(choice) = window_choice(&w) else { continue };
        let x0 = choice.x;
        let y0 = choice.y;
        let x1 = choice.x.saturating_add(choice.w as i32);
        let y1 = choice.y.saturating_add(choice.h as i32);
        if px >= x0 && px < x1 && py >= y0 && py < y1 {
            return Ok(Some(choice));
        }
    }
    Ok(None)
}

fn window_corner_radius() -> f32 {
    #[cfg(target_os = "macos")]
    {
        10.0
    }
    #[cfg(target_os = "windows")]
    {
        // Windows 11 rounds standard top-level windows (8 logical px); Windows 10 does not.
        if windows_version::OsVersion::current().build >= 22000 { 8.0 } else { 0.0 }
    }
}

pub fn capture_window(id: u64, fallback_dpi: f32) -> Result<(ImageBuf, f32, f32), String> {
    let windows = xcap::Window::all().map_err(|e| format!("could not list windows: {e}"))?;
    let window = windows
        .into_iter()
        .find(|w| w.id().ok() == Some(id as u32))
        .ok_or_else(|| "window is no longer available".to_owned())?;
    let monitor = window.current_monitor().ok();
    let window_dpi = monitor
        .as_ref()
        .and_then(|m| m.scale_factor().ok())
        .filter(|s| s.is_finite() && *s > 0.1)
        .unwrap_or(if fallback_dpi > 0.1 { fallback_dpi } else { 1.0 });
    let maximized = window.is_maximized().unwrap_or(false);
    let covers_monitor = monitor
        .as_ref()
        .map(|m| {
            let mw = m.width().unwrap_or(u32::MAX);
            let mh = m.height().unwrap_or(u32::MAX);
            window.width().unwrap_or(0) >= mw && window.height().unwrap_or(0) >= mh
        })
        .unwrap_or(false);
    let img = window.capture_image().map_err(|e| format!("could not capture window: {e}"))?;
    let img = image_from_xcap(img)?;
    let radius = if maximized || covers_monitor { 0.0 } else { window_corner_radius() };
    Ok((img, radius, window_dpi))
}
