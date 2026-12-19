//! Platform-specific capture, clipboard, save-folder and config paths.
//!
//! Linux uses niri IPC + grim + wl-copy (the original Wayland pipeline). macOS and Windows
//! use xcap for display/window capture and arboard for clipboard images.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod desktop;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use desktop::*;
