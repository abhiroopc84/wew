//! Wew Setup - a black monochrome, blueprint-styled Windows installer for wew.
//!
//! A single self-contained exe: it embeds the release wew.exe, installs it per-user to
//! %LOCALAPPDATA%\Programs\wew, creates the Desktop shortcut, registers the background
//! Print Screen listener (wew.exe --daemon) at login, registers an Apps & Features uninstall
//! entry, copies itself to the install folder as uninstall.exe, and can uninstall everything
//! again. Install / update / uninstall run on a worker thread with a progress bar; helper
//! processes (PowerShell, reg.exe, taskkill) use CREATE_NO_WINDOW so no terminal ever flashes.
//! The UI shows only what each mode needs: full options for install, an update summary for
//! update, and a confirmation screen for uninstall. --install / --uninstall are silent modes.

#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rune::tok::type_;
use rune::{App, AppHandle, AppSpec, Color, Cx, El, LineCap, Shape, Titlebar, Tx, WindowOptions, canvas, canvas_with, col, el, row, text};

const GEIST_MONO: &[u8] = include_bytes!("../../assets/geist-mono.ttf");
/// zlib-compressed wew.exe (produced by build.rs from ../target/release/wew.exe).
const WEW_EXE_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wew.exe.zlib"));

/// Inflates the embedded installer payload back into the real wew.exe bytes.
fn unpack_wew_exe() -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut decoder = flate2::read::ZlibDecoder::new(WEW_EXE_ZLIB);
    let mut out = Vec::with_capacity(46 * 1024 * 1024);
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("could not unpack bundled wew.exe: {e}"))?;
    Ok(out)
}
const VERSION: &str = "0.1.0";
const TITLEBAR_H: f32 = 40.0;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const CLEAR: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
// Black Grey palette shared with the app and the website: #050505 sheet, #111113 panels,
// #2a2a2c hairlines, #f5f5f5 text, #9e9ea2 muted, #fafafa accent. Rune Color is LINEAR RGB
// (gamma-encoded on output), so these are the sRGB targets converted to linear.
const SHEET: Color = Color { r: 0.001518, g: 0.001518, b: 0.001518, a: 1.0 };
const PANEL: Color = Color { r: 0.005605, g: 0.005605, b: 0.006512, a: 1.0 };
const PANEL_SOLID: Color = Color { r: 0.005605, g: 0.005605, b: 0.006512, a: 1.0 };
const BORDER: Color = Color { r: 0.023153, g: 0.023153, b: 0.025187, a: 1.0 };
const BORDER_DIM: Color = Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.16 };
const TEXT: Color = Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 1.0 };
const MUTED: Color = Color { r: 0.341914, g: 0.341914, b: 0.361307, a: 1.0 };
const ACCENT: Color = Color { r: 0.955973, g: 0.955973, b: 0.955973, a: 1.0 };
const ACCENT_SOFT: Color = Color { r: 0.955973, g: 0.955973, b: 0.955973, a: 0.10 };
const HOVER: Color = Color { r: 0.955973, g: 0.955973, b: 0.955973, a: 0.06 };
const DANGER: Color = Color { r: 1.0, g: 0.226966, b: 0.250158, a: 1.0 };
const DANGER_SOFT: Color = Color { r: 1.0, g: 0.226966, b: 0.250158, a: 0.14 };
const DISABLED: Color = Color { r: 0.341914, g: 0.341914, b: 0.361307, a: 0.42 };
const GRID_MINOR: Color = Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.03 };
const GRID_MAJOR: Color = Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.06 };
const GRID_FRAME: Color = Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.20 };
const GRID_FRAME_INNER: Color = Color { r: 0.913099, g: 0.913099, b: 0.913099, a: 0.08 };

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusKind {
    Idle,
    Ok,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskKind {
    Install,
    Uninstall,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Install,
    Update,
    Uninstall,
    /// Final success screen after install / update / uninstall: message + Close only.
    Completed,
}

struct Setup {
    handle: Option<AppHandle<Setup>>,
    installed: bool,
    /// Which screen is shown: full install options, update-only summary, or uninstall confirm.
    mode: ViewMode,
    desktop_shortcut: bool,
    launch_after: bool,
    status: String,
    status_kind: StatusKind,
    task: Option<TaskKind>,
    progress: f32,
    progress_label: String,
    done_label: String,
    done_detail: String,
}

/// Runs a helper process without creating a console window.
fn hidden(program: &str) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Programs").join("wew")
}

fn ps_quote(value: &str) -> String {
    value.replace('\'', "''")
}

fn create_shortcut(exe: &Path, dir: &Path) -> Result<(), String> {
    let exe_s = ps_quote(&exe.to_string_lossy());
    let dir_s = ps_quote(&dir.to_string_lossy());
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; $d = [Environment]::GetFolderPath('Desktop'); foreach ($n in @('wew.lnk','WEW.lnk','Wew.lnk')) {{ $p = Join-Path $d $n; if (Test-Path $p) {{ Remove-Item $p -Force }} }}; $sc = $ws.CreateShortcut((Join-Path $d 'Wew.lnk')); $sc.TargetPath = '{exe_s}'; $sc.WorkingDirectory = '{dir_s}'; $sc.Description = 'Wew Screenshot and Annotation'; $sc.Hotkey = ''; $sc.Save()"
    );
    let out = hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .output()
        .map_err(|e| format!("could not run PowerShell for the shortcut: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("desktop shortcut failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

fn remove_shortcut() {
    let script = "$d = [Environment]::GetFolderPath('Desktop'); foreach ($n in @('wew.lnk','WEW.lnk','Wew.lnk')) { $p = Join-Path $d $n; if (Test-Path $p) { Remove-Item $p -Force } }";
    let _ = hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .output();
}

/// Creates the Start Menu entry (Programs\wew.lnk) so wew appears in the Windows app list.
fn create_start_menu_shortcut(exe: &Path, dir: &Path) -> Result<(), String> {
    let exe_s = ps_quote(&exe.to_string_lossy());
    let dir_s = ps_quote(&dir.to_string_lossy());
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; $d = [Environment]::GetFolderPath('Programs'); foreach ($n in @('wew.lnk','WEW.lnk','Wew.lnk')) {{ $p = Join-Path $d $n; if (Test-Path $p) {{ Remove-Item $p -Force }} }}; $sc = $ws.CreateShortcut((Join-Path $d 'Wew.lnk')); $sc.TargetPath = '{exe_s}'; $sc.WorkingDirectory = '{dir_s}'; $sc.Description = 'Wew Screenshot and Annotation'; $sc.Save()"
    );
    let out = hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .output()
        .map_err(|e| format!("could not run PowerShell for the Start Menu entry: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("Start Menu entry failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

fn remove_start_menu_shortcut() {
    let script = "$d = [Environment]::GetFolderPath('Programs'); foreach ($n in @('wew.lnk','WEW.lnk','Wew.lnk')) { $p = Join-Path $d $n; if (Test-Path $p) { Remove-Item $p -Force } }";
    let _ = hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .output();
}

fn register_uninstall(dir: &Path, exe: &Path, uninstaller: &Path) -> Result<(), String> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\wew";
    let entry = |name: &str, value: &str| -> Result<(), String> {
        let out = hidden("reg")
            .args(["add", key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"])
            .output()
            .map_err(|e| format!("could not run reg.exe: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!("registry entry {name} failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
        }
    };
    entry("DisplayName", "Wew")?;
    entry("DisplayVersion", VERSION)?;
    entry("Publisher", "Wew")?;
    entry("InstallLocation", &dir.to_string_lossy())?;
    entry("DisplayIcon", &exe.to_string_lossy())?;
    entry("UninstallString", &format!("\"{}\" --uninstall", uninstaller.to_string_lossy()))?;
    entry("QuietUninstallString", &format!("\"{}\" --uninstall", uninstaller.to_string_lossy()))?;
    entry("NoModify", "1")?;
    entry("NoRepair", "1")?;
    Ok(())
}

fn delete_registry_key() {
    let _ = hidden("reg")
        .args(["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\wew", "/f"])
        .output();
}

/// Registers the background keyboard listener (wew.exe --daemon) to start at sign-in so the
/// Print Screen shortcuts work without wew being open.
fn register_startup(exe: &Path) -> Result<(), String> {
    let value = format!("\"{}\" --daemon", exe.to_string_lossy());
    let out = hidden("reg")
        .args(["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "wew", "/t", "REG_SZ", "/d", &value, "/f"])
        .output()
        .map_err(|e| format!("could not run reg.exe: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("startup entry failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

fn unregister_startup() {
    let _ = hidden("reg")
        .args(["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "wew", "/f"])
        .output();
}

/// Stops any running wew process (background listener or editor) so wew.exe can be replaced or
/// removed. Windowless.
fn stop_running_wew() {
    let _ = hidden("taskkill").args(["/IM", "wew.exe", "/F", "/T"]).output();
    // Give Windows a moment to release the executable file locks.
    std::thread::sleep(std::time::Duration::from_millis(350));
}

fn schedule_self_delete(path: &Path, dir: &Path) {
    // A detached, windowless PowerShell removes the running uninstall.exe once this process
    // has exited, then removes the install folder if it is now empty.
    let escaped = ps_quote(&path.to_string_lossy());
    let dir_s = ps_quote(&dir.to_string_lossy());
    let script = format!(
        "Start-Sleep -Seconds 2; Remove-Item -LiteralPath '{escaped}' -Force -ErrorAction SilentlyContinue; if ((Test-Path -LiteralPath '{dir_s}') -and -not (Get-ChildItem -LiteralPath '{dir_s}' -Force)) {{ Remove-Item -LiteralPath '{dir_s}' -Force -ErrorAction SilentlyContinue }}"
    );
    let _ = hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .spawn();
}

/// Installs or updates wew, calling report(progress, label) between steps.
fn install_steps(report: &dyn Fn(f32, &str), desktop_shortcut: bool, update: bool) -> Result<(), String> {
    let dir = install_dir();
    let exe = dir.join("wew.exe");
    let uninstaller = dir.join("uninstall.exe");
    report(0.03, "STOPPING RUNNING WEW");
    stop_running_wew();
    report(0.08, "PREPARING INSTALL FOLDER");
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create install folder: {e}"))?;
    report(0.12, "UNPACKING WEW.EXE");
    let wew_bytes = unpack_wew_exe()?;
    report(0.20, "WRITING WEW.EXE");
    // Retry briefly in case a just-stopped wew process still holds the exe open.
    let mut write_error = None;
    for _ in 0..15 {
        match std::fs::write(&exe, &wew_bytes) {
            Ok(()) => {
                write_error = None;
                break;
            }
            Err(e) => {
                write_error = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        }
    }
    if let Some(e) = write_error {
        return Err(format!("could not write wew.exe: {e}"));
    }
    report(0.46, "COPYING UNINSTALLER");
    let self_exe = std::env::current_exe().map_err(|e| format!("could not locate installer: {e}"))?;
    if self_exe != uninstaller {
        std::fs::copy(&self_exe, &uninstaller).map_err(|e| format!("could not copy uninstaller: {e}"))?;
    }
    if desktop_shortcut {
        report(0.62, "CREATING DESKTOP SHORTCUT");
        create_shortcut(&exe, &dir)?;
    } else if !update {
        report(0.62, "SKIPPING DESKTOP SHORTCUT");
        remove_shortcut();
    } else {
        report(0.62, "KEEPING DESKTOP SHORTCUT");
    }
    report(0.71, "CREATING START MENU ENTRY");
    create_start_menu_shortcut(&exe, &dir)?;
    report(0.82, "REGISTERING APPS & FEATURES ENTRY");
    register_uninstall(&dir, &exe, &uninstaller)?;
    report(0.90, "REGISTERING STARTUP LISTENER");
    register_startup(&exe)?;
    report(0.97, "FINALIZING");
    Ok(())
}

/// Uninstalls wew: shortcut, startup listener, Apps & Features entry, wew.exe, uninstall.exe and
/// the empty install folder. Safe from either the setup exe or the copied uninstall.exe.
fn uninstall_steps(report: &dyn Fn(f32, &str)) -> Result<(), String> {
    let dir = install_dir();
    let exe = dir.join("wew.exe");
    let uninstaller = dir.join("uninstall.exe");
    report(0.05, "STOPPING RUNNING WEW");
    stop_running_wew();
    report(0.14, "REMOVING DESKTOP + START MENU SHORTCUTS");
    remove_shortcut();
    remove_start_menu_shortcut();
    report(0.34, "REMOVING STARTUP + APPS & FEATURES ENTRIES");
    unregister_startup();
    delete_registry_key();
    report(0.56, "REMOVING WEW.EXE");
    if exe.exists() {
        let mut remove_error = None;
        for _ in 0..15 {
            match std::fs::remove_file(&exe) {
                Ok(()) => {
                    remove_error = None;
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    remove_error = None;
                    break;
                }
                Err(e) => {
                    remove_error = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
            }
        }
        if let Some(e) = remove_error {
            return Err(format!("could not remove wew.exe: {e}"));
        }
    }
    report(0.76, "REMOVING UNINSTALLER");
    let self_exe = std::env::current_exe().ok();
    if self_exe.as_deref() != Some(uninstaller.as_path()) && uninstaller.exists() {
        let _ = std::fs::remove_file(&uninstaller);
    }
    report(0.92, "CLEANING UP INSTALL FOLDER");
    let _ = std::fs::remove_dir(&dir);
    if let Some(cur) = self_exe {
        if cur.parent() == Some(dir.as_path()) {
            schedule_self_delete(&cur, &dir);
        }
    }
    report(0.98, "FINALIZING");
    Ok(())
}

fn report_ui(handle: &AppHandle<Setup>, progress: f32, label: &str) {
    let label = label.to_owned();
    let progress = progress.clamp(0.0, 1.0);
    handle.update(move |s: &mut Setup, tx: &mut Tx| {
        s.progress = progress;
        s.progress_label = label;
        tx.instant();
    });
}

fn start_install(s: &mut Setup) {
    if s.task.is_some() {
        return;
    }
    let Some(handle) = s.handle.clone() else { return };
    let desktop_shortcut = s.desktop_shortcut;
    let launch_after = s.launch_after;
    let was_update = s.mode == ViewMode::Update;
    s.task = Some(TaskKind::Install);
    s.progress = 0.02;
    s.progress_label = "STARTING".to_owned();
    s.status_kind = StatusKind::Idle;
    std::thread::spawn(move || {
        let reporter = handle.clone();
        let report = move |p: f32, label: &str| report_ui(&reporter, p, label);
        let result = install_steps(&report, desktop_shortcut, was_update);
        if result.is_ok() && launch_after {
            let exe = install_dir().join("wew.exe");
            let _ = Command::new(exe)
                .arg("--daemon")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
        handle.update(move |s: &mut Setup, tx: &mut Tx| {
            s.task = None;
            match result {
                Ok(()) => {
                    s.installed = true;
                    s.mode = ViewMode::Completed;
                    s.progress = 1.0;
                    if was_update {
                        s.done_label = "SUCCESSFULLY UPDATED".to_owned();
                        s.done_detail = "wew was updated in place. Your settings, saved screenshots and shortcuts are kept.".to_owned();
                    } else {
                        s.done_label = "SUCCESSFULLY INSTALLED".to_owned();
                        s.done_detail = "wew is installed and the Print Screen shortcuts are active in the background.".to_owned();
                    }
                }
                Err(e) => {
                    s.status = e;
                    s.status_kind = StatusKind::Error;
                }
            }
            tx.instant();
        });
    });
}

fn start_uninstall(s: &mut Setup) {
    if s.task.is_some() {
        return;
    }
    let Some(handle) = s.handle.clone() else { return };
    s.task = Some(TaskKind::Uninstall);
    s.progress = 0.02;
    s.progress_label = "STARTING".to_owned();
    s.status_kind = StatusKind::Idle;
    std::thread::spawn(move || {
        let reporter = handle.clone();
        let report = move |p: f32, label: &str| report_ui(&reporter, p, label);
        let result = uninstall_steps(&report);
        handle.update(move |s: &mut Setup, tx: &mut Tx| {
            s.task = None;
            match result {
                Ok(()) => {
                    s.installed = false;
                    s.mode = ViewMode::Completed;
                    s.progress = 1.0;
                    s.done_label = "SUCCESSFULLY UNINSTALLED".to_owned();
                    s.done_detail = "wew was removed from this PC. Your settings and saved screenshots were kept.".to_owned();
                }
                Err(e) => {
                    s.status = e;
                    s.status_kind = StatusKind::Error;
                }
            }
            tx.instant();
        });
    });
}

fn blueprint_grid(w: f32, h: f32, strength: f32) -> Shape {
    let step = 24.0_f32;
    let minor = Color { a: GRID_MINOR.a * strength, ..GRID_MINOR };
    let major = Color { a: GRID_MAJOR.a * strength, ..GRID_MAJOR };
    let frame = Color { a: GRID_FRAME.a * strength, ..GRID_FRAME };
    let frame_inner = Color { a: GRID_FRAME_INNER.a * strength, ..GRID_FRAME_INNER };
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

fn progress_shape(w: f32, h: f32, frac: f32) -> Shape {
    let frac = frac.clamp(0.0, 1.0);
    let mut shape = Shape::new();
    if w > 4.0 && h > 4.0 {
        let fill_w = ((w - 4.0) * frac).max(0.0);
        if fill_w > 0.1 {
            shape = shape.rect([2.0, 2.0, fill_w, h - 4.0], ACCENT);
        }
    }
    shape.view_box(w.max(1.0), h.max(1.0))
}

fn caption_glyph(kind: &str, color: Color) -> Shape {
    let mut shape = Shape::new();
    match kind {
        "min" => shape = shape.line([4.0, 10.0], [14.0, 10.0], 1.3, LineCap::Butt, color),
        _ => {
            shape = shape.line([4.5, 4.5], [13.5, 13.5], 1.3, LineCap::Butt, color);
            shape = shape.line([13.5, 4.5], [4.5, 13.5], 1.3, LineCap::Butt, color);
        }
    }
    shape.view_box(18.0, 18.0)
}

fn close_window(_s: &mut Setup, tx: &mut Tx) {
    tx.close_window();
}

fn install_action(s: &mut Setup, _tx: &mut Tx) { start_install(s); }

/// In Update mode this switches to the uninstall confirmation screen; on that screen it runs
/// the uninstall.
fn uninstall_action(s: &mut Setup, _tx: &mut Tx) {
    if s.task.is_some() {
        return;
    }
    if s.mode == ViewMode::Uninstall {
        start_uninstall(s);
    } else {
        s.mode = ViewMode::Uninstall;
        s.status_kind = StatusKind::Idle;
    }
}

fn cancel_uninstall(s: &mut Setup, _tx: &mut Tx) {
    if s.task.is_none() {
        s.mode = if s.installed { ViewMode::Update } else { ViewMode::Install };
        s.status_kind = StatusKind::Idle;
        s.status = "UPDATE READY // existing install detected, settings are kept".to_owned();
    }
}

fn toggle_shortcut(s: &mut Setup) { s.desktop_shortcut = !s.desktop_shortcut; }
fn toggle_launch(s: &mut Setup) { s.launch_after = !s.launch_after; }

fn caption_close(busy: bool) -> El {
    let fg = if busy { DISABLED } else { TEXT };
    el().key("titlebar-close").hit().focusable(true).role("button").label("Close setup")
        .w(46.0).h(TITLEBAR_H).center()
        .fill(CLEAR).hover(if busy { CLEAR } else { Color { r: 0.84, g: 0.25, b: 0.25, a: 0.9 } }).cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut Setup, tx: &mut Tx| {
            if s.task.is_none() {
                close_window(s, tx);
            }
        })
        .child(canvas(caption_glyph("close", fg)).size(18.0, 18.0))
}

/// Titlebar without a solid fill, so the window's sheet and grid show through; a hairline
/// below separates it from the content.
fn titlebar(busy: bool) -> El {
    row().key("setup-titlebar").w_full().h(TITLEBAR_H).items_center().window_drag()
        .child(
            row().key("setup-titlebar-title").grow(1.0).h_full().items_center().pl(14.0).gap(10.0)
                .child(el().size(8.0, 8.0).fill(ACCENT))
                .child(text("WEW SETUP").font(type_::LABEL).color(TEXT))
                .child(el().size(1.0, 16.0).fill(BORDER_DIM))
                .child(text("BLUEPRINT INSTALLER").font(type_::LABEL).color(MUTED)),
        )
        .child(caption_close(busy))
}

fn section(label: &str, meta: &str) -> El {
    row().key(format!("section-{label}")).w_full().items_center().gap(8.0)
        .child(el().size(6.0, 6.0).fill(ACCENT))
        .child(text(label.to_owned()).font(type_::LABEL).color(ACCENT))
        .child(el().grow(1.0).h(1.0).fill(BORDER_DIM))
        .child(text(meta.to_owned()).font(type_::LABEL).color(MUTED))
}

fn info_card(title: &str, desc: &str, accent: Color) -> El {
    col().key(format!("info-{title}")).w(0.0).grow(1.0).min_w(0.0).padding(10.0).gap(4.0)
        .fill(PANEL).border(1.0, BORDER_DIM)
        .child(text(title.to_owned()).font(type_::LABEL).color(accent))
        .child(text(desc.to_owned()).font(type_::LABEL).color(MUTED).wrap())
}

fn toggle_card(key: &str, title: &str, desc: &str, on: bool, busy: bool, toggle: fn(&mut Setup)) -> El {
    let tick = if on { el().size(8.0, 8.0).fill(ACCENT) } else { el().size(0.0, 0.0) };
    let fg = if busy { DISABLED } else { TEXT };
    el().key(key).hit().focusable(true).role("switch").label(title).checked(on)
        .w(0.0).grow(1.0).min_w(0.0).padding(12.0).gap(12.0).items_center()
        .fill(PANEL)
        .border(1.0, if on { ACCENT } else { BORDER_DIM })
        .hover(if busy { CLEAR } else { HOVER }).cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut Setup, _tx: &mut Tx| {
            if s.task.is_none() {
                toggle(s);
            }
        })
        .child(el().size(18.0, 18.0).center()
            .fill(if on { ACCENT_SOFT } else { CLEAR })
            .border(1.0, if on && !busy { ACCENT } else { BORDER })
            .child(tick))
        .child(col().grow(1.0).min_w(0.0).gap(3.0)
            .child(text(title.to_owned()).font(type_::LABEL).color(fg))
            .child(text(desc.to_owned()).font(type_::LABEL).color(MUTED).wrap()))
        .child(text(if on { "ON" } else { "OFF" }).font(type_::LABEL).color(if on { ACCENT } else { MUTED }))
}

#[allow(clippy::too_many_arguments)]
fn action_button(key: &str, label: &str, fg: Color, border: Color, hover: Color, filled: bool, enabled: bool, action: fn(&mut Setup, &mut Tx)) -> El {
    let fg = if enabled { fg } else { DISABLED };
    let border = if enabled { border } else { BORDER_DIM };
    el().key(key).hit().focusable(true).role("button").label(label)
        .shrink_by(0.0).h(38.0).px(16.0).center()
        .fill(if filled && enabled { hover } else { CLEAR })
        .border(1.0, border)
        .hover(if enabled { hover } else { CLEAR })
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut Setup, tx: &mut Tx| {
            if s.task.is_none() {
                action(s, tx);
            }
        })
        .child(text(label).font(type_::LABEL).color(fg))
}

fn view(s: &Setup, cx: &mut Cx<Setup>) -> El {
    let _ = cx;
    let mut root = el().key("setup-root").w_full().h_full().fill(SHEET);
    // Final success screen: only the success message and a Close button.
    if s.mode == ViewMode::Completed {
        let inner = col().key("setup-done").w_full().h_full().items_center().justify_center().gap(16.0).padding(26.0)
            .child(
                col().key("setup-done-copy").w(540.0).items_center().gap(12.0)
                    .child(el().size(10.0, 10.0).fill(ACCENT))
                    .child(text(s.done_label.clone()).font(type_::TITLE).color(TEXT))
                    .child(text(s.done_detail.clone()).font(type_::LABEL).color(MUTED).wrap()),
            )
            .child(action_button("setup-close", "CLOSE", ACCENT, ACCENT, ACCENT_SOFT, true, true, close_window));
        let sheet = col().key("setup-sheet").w_full().grow(1.0).min_h(0.0)
            .child(
                canvas_with(move |[gw, gh], _| blueprint_grid(gw, gh, 1.0))
                    .key("setup-grid")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
            )
            .child(inner);
        return root.child(
            col().key("setup-shell").w_full().h_full()
                .child(titlebar(false))
                .child(el().w_full().h(1.0).fill(BORDER_DIM))
                .child(sheet),
        );
    }
    let dir = install_dir();
    let busy = s.task.is_some();
    let mode = s.mode;
    let state_label = if s.installed { "INSTALLED" } else { "NOT INSTALLED" };
    let (heading, subheading, action_label) = match (mode, busy) {
        (ViewMode::Install, false) => ("INSTALL WEW", "SNIPPING TOOL + ANNOTATION  //  BLACK MONOCHROME EDITION", "INSTALL"),
        (ViewMode::Install, true) => ("INSTALL WEW", "SNIPPING TOOL + ANNOTATION  //  BLACK MONOCHROME EDITION", "WORKING"),
        (ViewMode::Update, false) => ("UPDATE WEW", "REPLACE THE INSTALLED BINARY  //  KEEP YOUR SETTINGS", "UPDATE"),
        (ViewMode::Update, true) => ("UPDATE WEW", "REPLACE THE INSTALLED BINARY  //  KEEP YOUR SETTINGS", "WORKING"),
        (ViewMode::Uninstall, _) => ("UNINSTALL WEW", "REMOVE WEW FROM THIS PC  //  SETTINGS ARE KEPT", "UNINSTALL"),
        (ViewMode::Completed, _) => ("", "", ""),
    };
    let mode_label = match mode {
        ViewMode::Install => "INSTALL",
        ViewMode::Update => "UPDATE",
        ViewMode::Uninstall => "UNINSTALL",
        ViewMode::Completed => "DONE",
    };
    let header = row().key("setup-header").w_full().items_center().gap(12.0)
        .child(col().grow(1.0).gap(4.0)
            .child(text(heading).font(type_::TITLE).color(TEXT))
            .child(text(subheading).font(type_::LABEL).color(MUTED)))
        .child(col().gap(4.0)
            .child(text(format!("WEW SETUP v{VERSION} // WINDOWS x64")).font(type_::LABEL).color(ACCENT))
            .child(text("PER-USER // NO ADMIN REQUIRED").font(type_::LABEL).color(MUTED))
            .child(text(format!("MODE {mode_label} // STATE {state_label}")).font(type_::LABEL).color(MUTED)));

    // Each mode builds only its own body sections; nothing install-specific is shown for
    // update or uninstall.
    let mut content = col().key("setup-content").w_full().grow(1.0).min_h(0.0).padding(26.0).pt(16.0).gap(12.0)
        .child(header)
        .child(el().w_full().h(1.0).fill(BORDER_DIM));

    match mode {
        ViewMode::Install => {
            let package_row = row().key("package-row").w_full().gap(10.0).items_stretch()
                .child(info_card("WEW.EXE", "Screenshot overlay, editor window and settings panel.", ACCENT))
                .child(info_card("PRINT SCREEN SHORTCUTS", "PrtSc capture // Win+PrtSc quick full-screen // PrtSc+1-4 modes.", ACCENT))
                .child(info_card("UNINSTALL", "Listed in Apps & Features, or use UNINSTALL from the update screen.", ACCENT));
            let installed_pill = el().key("dest-state").shrink_by(0.0).h(26.0).px(10.0).center()
                .fill(CLEAR).border(1.0, BORDER_DIM)
                .child(text(state_label).font(type_::LABEL).color(MUTED));
            let destination = row().key("destination").w_full().padding(12.0).gap(12.0).items_center()
                .fill(PANEL).border(1.0, BORDER_DIM)
                .child(col().grow(1.0).min_w(0.0).gap(4.0)
                    .child(text("INSTALL FOLDER // CLEAN INSTALL").font(type_::LABEL).color(ACCENT))
                    .child(text(dir.to_string_lossy().into_owned()).font(type_::LABEL).color(TEXT).wrap()))
                .child(installed_pill);
            let options_row = row().key("options-row").w_full().gap(10.0).items_stretch()
                .child(toggle_card("opt-shortcut", "DESKTOP SHORTCUT", "Create Wew.lnk on the Desktop to open the capture window.", s.desktop_shortcut, busy, toggle_shortcut))
                .child(toggle_card("opt-launch", "START LISTENER NOW", "Start the background Print Screen listener as soon as install finishes.", s.launch_after, busy, toggle_launch));
            content = content
                .child(section("01 // PACKAGE", "SINGLE FILE // SELF-CONTAINED"))
                .child(package_row)
                .child(section("02 // DESTINATION", "PER-USER // LOCALAPPDATA"))
                .child(destination)
                .child(section("03 // INSTALL OPTIONS", "APPLIED ON INSTALL"))
                .child(options_row);
        }
        ViewMode::Update => {
            let update_row = row().key("update-row").w_full().gap(10.0).items_stretch()
                .child(info_card("REPLACES", "wew.exe and uninstall.exe are replaced with this build.", ACCENT))
                .child(info_card("KEEPS", "Settings, saved screenshots and your Start Menu entry stay untouched.", ACCENT))
                .child(info_card("REFRESHES", "Start Menu entry, Apps & Features entry and startup listener registration.", ACCENT));
            let installed_pill = el().key("dest-state").shrink_by(0.0).h(26.0).px(10.0).center()
                .fill(ACCENT_SOFT).border(1.0, ACCENT)
                .child(text(state_label).font(type_::LABEL).color(ACCENT));
            let destination = row().key("destination").w_full().padding(12.0).gap(12.0).items_center()
                .fill(PANEL).border(1.0, BORDER_DIM)
                .child(col().grow(1.0).min_w(0.0).gap(4.0)
                    .child(text("INSTALL FOLDER // EXISTING INSTALL").font(type_::LABEL).color(ACCENT))
                    .child(text(dir.to_string_lossy().into_owned()).font(type_::LABEL).color(TEXT).wrap()))
                .child(installed_pill);
            let update_options = row().key("update-options").w_full().items_stretch()
                .child(toggle_card("opt-shortcut-update", "DESKTOP SHORTCUT", "Create or refresh Wew.lnk on the Desktop. Off keeps the Desktop as it is.", s.desktop_shortcut, busy, toggle_shortcut));
            content = content
                .child(section("01 // UPDATE SUMMARY", "WHAT THIS UPDATE DOES"))
                .child(update_row)
                .child(section("02 // DESTINATION", "PER-USER // LOCALAPPDATA"))
                .child(destination)
                .child(section("03 // UPDATE OPTIONS", "DESKTOP SHORTCUT"))
                .child(update_options);
        }
        ViewMode::Completed => {}
        ViewMode::Uninstall => {
            let row1 = row().key("uninstall-removed").w_full().gap(10.0).items_stretch()
                .child(info_card("WEW.EXE", "The application binary is deleted.", DANGER))
                .child(info_card("SHORTCUT + LISTENER", "Wew.lnk, the startup listener entry and the running background process are removed.", DANGER))
                .child(info_card("APPS & FEATURES", "The uninstall entry and uninstall.exe are removed.", DANGER));
            content = content
                .child(section("01 // WILL BE REMOVED", "UNINSTALL SUMMARY"))
                .child(row1)
                .child(section("02 // WILL BE KEPT", "YOUR DATA"))
                .child(
                    col().key("uninstall-kept").w_full().padding(12.0).fill(PANEL).border(1.0, BORDER_DIM)
                        .child(text("Settings in %APPDATA%\\wew\\settings.conf and every screenshot you saved are kept. Nothing else is changed.").font(type_::LABEL).color(MUTED).wrap()),
                );
        }
    }

    // Status line, or the live progress panel while a task is running.
    let footer_top: El = if let Some(task) = s.task {
        let task_label = match task {
            TaskKind::Install => "INSTALLING // ",
            TaskKind::Uninstall => "UNINSTALLING // ",
        };
        let pct = (s.progress.clamp(0.0, 1.0) * 100.0).round() as u32;
        let frac = s.progress.clamp(0.0, 1.0);
        col().key("setup-progress").w_full().gap(7.0)
            .child(
                row().w_full().items_center().gap(10.0)
                    .child(text(format!("{task_label}{}", s.progress_label)).font(type_::LABEL).color(ACCENT).truncate())
                    .child(el().grow(1.0).h(1.0).fill(BORDER_DIM))
                    .child(text(format!("{pct:02}%")).font(type_::LABEL).color(ACCENT)),
            )
            .child(
                canvas_with(move |[w, h], _| progress_shape(w, h, frac))
                    .key("setup-progress-bar")
                    .w_full().h(12.0)
                    .border(1.0, BORDER)
                    .fill(PANEL_SOLID),
            )
    } else {
        let (status_accent, status_border) = match s.status_kind {
            StatusKind::Ok => (ACCENT, ACCENT),
            StatusKind::Error => (DANGER, DANGER),
            StatusKind::Idle => (MUTED, BORDER_DIM),
        };
        col().key("setup-status").w_full().py(9.0).px(12.0)
            .fill(PANEL).border(1.0, status_border)
            .child(text(format!("STATUS // {}", s.status)).font(type_::LABEL).color(status_accent).wrap())
    };

    let actions = match mode {
        ViewMode::Install => row().key("setup-actions").w_full().justify_end().items_center().gap(10.0)
            .child(action_button("setup-close", "CLOSE", TEXT, BORDER, HOVER, false, !busy, close_window))
            .child(action_button("setup-install", action_label, ACCENT, ACCENT, ACCENT_SOFT, true, !busy, install_action)),
        ViewMode::Update => row().key("setup-actions").w_full().justify_end().items_center().gap(10.0)
            .child(action_button("setup-uninstall", "UNINSTALL", DANGER, BORDER_DIM, DANGER_SOFT, false, !busy, uninstall_action))
            .child(action_button("setup-close", "CLOSE", TEXT, BORDER, HOVER, false, !busy, close_window))
            .child(action_button("setup-install", action_label, ACCENT, ACCENT, ACCENT_SOFT, true, !busy, install_action)),
        ViewMode::Uninstall => row().key("setup-actions").w_full().justify_end().items_center().gap(10.0)
            .child(action_button("setup-cancel", "CANCEL", TEXT, BORDER, HOVER, false, !busy, cancel_uninstall))
            .child(action_button("setup-uninstall", action_label, DANGER, DANGER, DANGER_SOFT, true, !busy, uninstall_action)),
        ViewMode::Completed => row().key("setup-actions").w_full(),
    };

    let footer = col().key("setup-footer").w_full().gap(10.0)
        .child(footer_top)
        .child(actions);

    content = content
        .child(el().grow(1.0))
        .child(footer);
    // The background grid lives in the sheet below the titlebar, so it starts under the
    // titlebar hairline just like the editor and settings windows.
    let sheet = col().key("setup-sheet").w_full().grow(1.0).min_h(0.0)
        .child(
            canvas_with(move |[gw, gh], _| blueprint_grid(gw, gh, 1.0))
                .key("setup-grid")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        )
        .child(content);
    root.child(
        col().key("setup-shell").w_full().h_full()
            .child(titlebar(busy))
            .child(el().w_full().h(1.0).fill(BORDER_DIM))
            .child(sheet),
    )
}

fn initial_setup() -> Setup {
    let dir = install_dir();
    let installed = dir.join("wew.exe").exists();
    Setup {
        handle: None,
        installed,
        mode: if installed { ViewMode::Update } else { ViewMode::Install },
        desktop_shortcut: true,
        launch_after: true,
        status: if installed {
            "UPDATE READY // existing install detected, settings are kept".to_owned()
        } else {
            "READY // clean install into your per-user Programs folder".to_owned()
        },
        status_kind: StatusKind::Idle,
        task: None,
        progress: 0.0,
        progress_label: String::new(),
        done_label: String::new(),
        done_detail: String::new(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--uninstall") {
        // Silent uninstall (used by the Apps & Features entry / copied uninstall.exe).
        let _ = uninstall_steps(&|_, _| {});
        return;
    }
    if args.iter().any(|a| a == "--install") {
        // Silent install/update for scripted deployment: keep the shortcut and start the
        // background Print Screen listener so the shortcuts work immediately.
        if install_steps(&|_, _| {}, true, false).is_err() {
            std::process::exit(1);
        }
        let exe = install_dir().join("wew.exe");
        let _ = hidden(&exe.to_string_lossy())
            .arg("--daemon")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        return;
    }
    rune::set_app_id("wew-setup");
    let mut spec = AppSpec::new("Wew Setup", (780.0, 600.0), initial_setup, view);
    spec.fonts = &[GEIST_MONO];
    spec.families = ("Geist Mono", "Geist Mono");
    let app = App::new(spec)
        .titlebar(Titlebar::new(TITLEBAR_H).controls(false))
        .window_options(WindowOptions::default().resizable(false).min_size((780.0, 600.0)).max_size((780.0, 600.0)));
    let handle = app.handle();
    let init_handle = handle.clone();
    // Apply the rounded W icon to the window itself (taskbar + Alt+Tab), using this exe's
    // embedded icon resource, once the native window exists.
    winicon::apply_icon_when_ready("Wew Setup");
    app.init(move || {
        let mut s = initial_setup();
        s.handle = Some(init_handle);
        s
    })
    .run();
}
