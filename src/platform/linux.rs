use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use rune::Display;

use crate::{ImageBuf, WindowChoice, home_dir};

pub const LAUNCH_SHORTCUT: &str = "SUPER+S";
pub const PRIMARY_MOD: &str = "CTRL";

pub fn settings_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"));
    base.join("wew").join("settings.conf")
}

fn grim_bin() -> String {
    let p = home_dir().join(".local/bin/grim");
    if p.is_file() {
        return p.to_string_lossy().into_owned();
    }
    "grim".to_owned()
}

fn niri_output_name(display: &Display) -> Option<String> {
    let out = Command::new("niri").args(["msg", "-j", "outputs"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let obj = json.as_object()?;
    let logical_size = |info: &serde_json::Value| -> Option<(f64, f64, f64, f64)> {
        let l = info.get("logical")?;
        Some((l.get("x")?.as_f64()?, l.get("y")?.as_f64()?, l.get("width")?.as_f64()?, l.get("height")?.as_f64()?))
    };
    let want_w = display.size.0 as f64 / display.scale;
    let want_h = display.size.1 as f64 / display.scale;
    // First match the logical position winit reports on Wayland.
    for (name, info) in obj {
        if let Some((x, y, _, _)) = logical_size(info) {
            let dx = x - display.position.0 as f64;
            let dy = y - display.position.1 as f64;
            if dx.abs() <= 2.0 && dy.abs() <= 2.0 {
                return Some(name.clone());
            }
        }
    }
    // Then match by logical size.
    for (name, info) in obj {
        if let Some((_, _, w, h)) = logical_size(info) {
            if (w - want_w).abs() <= 2.0 && (h - want_h).abs() <= 2.0 {
                return Some(name.clone());
            }
        }
    }
    None
}

pub fn focused_output_name() -> Option<String> {
    let out = Command::new("niri").args(["msg", "-j", "focused-output"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    json.get("name")?.as_str().map(str::to_owned)
}

pub fn capture_display(display: &Display, _index: usize) -> Result<ImageBuf, String> {
    let grim = grim_bin();
    let mut names: Vec<String> = Vec::new();
    if let Some(name) = display.name.clone() {
        names.push(name);
    }
    if let Some(name) = niri_output_name(display) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut errors = Vec::new();
    for name in &names {
        match Command::new(&grim).args(["-o", name.as_str(), "-t", "png", "-"]).output() {
            Ok(out) if out.status.success() && !out.stdout.is_empty() => {
                match crate::decode_png(&out.stdout) {
                    Ok(img) => return Ok(img),
                    Err(e) => errors.push(format!("{name}: {e}")),
                }
            }
            Ok(out) => errors.push(format!("{name}: grim exited with {}", out.status)),
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    Err(format!("could not capture display ({}): {}", names.join(", "), errors.join("; ")))
}

pub fn copy_png_to_clipboard(png: &[u8]) -> Result<(), String> {
    let mut child = Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start wl-copy: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(png).map_err(|e| format!("could not write to wl-copy: {e}"))?;
    }
    let status = child.wait().map_err(|e| format!("wl-copy failed: {e}"))?;
    if status.success() { Ok(()) } else { Err("wl-copy exited with an error".to_owned()) }
}

pub fn screenshots_dir() -> PathBuf {
    let home = home_dir();
    if let Ok(pictures) = std::env::var("XDG_PICTURES_DIR") {
        let pictures = pictures.trim();
        if !pictures.is_empty() {
            let raw = pictures.trim_matches('"');
            let path = if let Some(p) = raw.strip_prefix("$HOME") {
                home.join(p.trim_start_matches('/'))
            } else if let Some(p) = raw.strip_prefix('~') {
                home.join(p.trim_start_matches('/'))
            } else {
                PathBuf::from(raw)
            };
            return path.join("Screenshots");
        }
    }
    if let Ok(dirs) = std::fs::read_to_string(home.join(".config/user-dirs.dirs")) {
        for line in dirs.lines() {
            if let Some(rest) = line.strip_prefix("XDG_PICTURES_DIR=") {
                let raw = rest.trim().trim_matches('"');
                let path = if let Some(p) = raw.strip_prefix("$HOME") {
                    home.join(p.trim_start_matches('/'))
                } else if let Some(p) = raw.strip_prefix('~') {
                    home.join(p.trim_start_matches('/'))
                } else {
                    PathBuf::from(raw)
                };
                return path.join("Screenshots");
            }
        }
    }
    home.join("Pictures/Screenshots")
}

fn niri_json(args: &[&str]) -> Result<serde_json::Value, String> {
    let out = Command::new("niri")
        .args(["msg", "-j"])
        .args(args)
        .output()
        .map_err(|e| format!("could not run niri: {e}"))?;
    if !out.status.success() {
        return Err(format!("niri request failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("could not parse niri response: {e}"))
}

pub fn window_choices() -> Result<Vec<WindowChoice>, String> {
    let workspaces = niri_json(&["workspaces"])?;
    let focused_ws = workspaces.as_array().and_then(|list| {
        list.iter()
            .find(|w| w.get("is_focused").and_then(|v| v.as_bool()) == Some(true))
            .and_then(|w| w.get("id").and_then(|v| v.as_u64()))
    });
    let windows = niri_json(&["windows"])?;
    let list = windows.as_array().ok_or_else(|| "unexpected niri windows response".to_owned())?;
    let mut choices: Vec<WindowChoice> = list
        .iter()
        .filter_map(|w| {
            if let Some(fw) = focused_ws {
                if w.get("workspace_id").and_then(|v| v.as_u64()) != Some(fw) {
                    return None;
                }
            }
            let id = w.get("id")?.as_u64()?;
            let app_id = w.get("app_id").and_then(|v| v.as_str()).unwrap_or("unknown").to_owned();
            let title = w
                .get("title")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("(untitled)")
                .to_owned();
            let floating = w.get("is_floating").and_then(|v| v.as_bool()).unwrap_or(false);
            Some(WindowChoice {
                id,
                app_id,
                title,
                tag: if floating { "FLOAT".to_owned() } else { "TILED".to_owned() },
                x: 0,
                y: 0,
                w: 0,
                h: 0,
            })
        })
        .collect();
    choices.truncate(8);
    Ok(choices)
}

/// Hover picking is Windows-only for now; Linux keeps the niri window list.
pub fn window_at_point(_px: i32, _py: i32) -> Result<Option<WindowChoice>, String> {
    Ok(None)
}

fn capture_window_by_id(id: u64) -> Result<ImageBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("wew-window-{}-{nanos}.png", std::process::id()));
    let path_text = path.to_string_lossy().into_owned();
    let socket_path = std::env::var("NIRI_SOCKET").map_err(|_| "NIRI_SOCKET is not set".to_owned())?;
    let mut stream = UnixStream::connect(&socket_path).map_err(|e| format!("could not connect to niri: {e}"))?;
    let request = serde_json::json!({
        "Action": {
            "ScreenshotWindow": {
                "id": id,
                "write_to_disk": true,
                "show_pointer": false,
                "send_notification": false,
                "path": path_text,
            }
        }
    });
    let mut line = serde_json::to_string(&request).map_err(|e| format!("could not encode niri request: {e}"))?;
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(|e| format!("could not write niri request: {e}"))?;
    stream.flush().ok();
    let mut response = String::new();
    BufReader::new(stream).read_line(&mut response).map_err(|e| format!("could not read niri response: {e}"))?;
    if !response.contains("\"Ok\"") {
        return Err(format!("niri screenshot-window failed: {}", response.trim()));
    }
    let mut last_err = "timed out waiting for the window capture".to_owned();
    for _ in 0..160 {
        if let Ok(bytes) = std::fs::read(&path) {
            if !bytes.is_empty() {
                match crate::decode_png(&bytes) {
                    Ok(img) => {
                        let _ = std::fs::remove_file(&path);
                        return Ok(img);
                    }
                    Err(e) => last_err = e,
                }
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = std::fs::remove_file(&path);
    Err(last_err)
}

fn collect_kdl_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_kdl_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("kdl") {
            out.push(path);
        }
    }
}

/// Reads niri's configured window corner radius (logical pixels) from the niri config tree.
fn niri_corner_radius() -> f32 {
    let mut files = Vec::new();
    collect_kdl_files(&home_dir().join(".config/niri"), &mut files);
    files.sort();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        for line in text.lines() {
            let code = line.split("//").next().unwrap_or("");
            let trimmed = code.trim();
            if let Some(rest) = trimmed.strip_prefix("geometry-corner-radius") {
                let first = rest
                    .trim()
                    .trim_start_matches('[')
                    .split(|c: char| c.is_whitespace() || c == ',' || c == ']')
                    .next()
                    .unwrap_or("");
                if let Ok(value) = first.parse::<f32>() {
                    if value.is_finite() && value > 0.0 {
                        return value;
                    }
                }
            }
        }
    }
    0.0
}

pub fn capture_window(id: u64, dpi: f32) -> Result<(ImageBuf, f32, f32), String> {
    let img = capture_window_by_id(id)?;
    Ok((img, niri_corner_radius(), dpi))
}
