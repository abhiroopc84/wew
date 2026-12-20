//! Sets a Rune window's taskbar icon (WM_SETICON small + big) from THIS process's embedded
//! Icon resource (ID 1), so every wew window (including multiple editor windows from separate
//! capture processes) shows the rounded W icon in the Windows taskbar.

#![allow(unsafe_code)]

#[cfg(target_os = "windows")]
mod win {
    use std::ffi::c_void;
    use std::ptr;

    type HWND = *mut c_void;
    type HINSTANCE = *mut c_void;
    type HANDLE = *mut c_void;
    type WPARAM = usize;
    type LPARAM = isize;
    type LRESULT = isize;
    type BOOL = i32;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(callback: Option<unsafe extern "system" fn(HWND, LPARAM) -> BOOL>, lparam: LPARAM) -> BOOL;
        fn GetWindowTextW(hwnd: HWND, text: *mut u16, max_count: i32) -> i32;
        fn LoadImageW(instance: HINSTANCE, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> HANDLE;
        fn SendMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
        fn GetCurrentProcessId() -> u32;
    }

    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTCOLOR: u32 = 0;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;
    const SM_CXSMICON: i32 = 49;
    const SM_CYSMICON: i32 = 50;
    const ICON_RESOURCE_ID: usize = 1;

    struct Search {
        pid: u32,
        target: Vec<u16>,
        small: HANDLE,
        big: HANDLE,
        matched: bool,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam is the live &mut Search passed to EnumWindows below.
        unsafe {
            let search = &mut *(lparam as *mut Search);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != search.pid {
                return 1;
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len <= 0 {
                return 1;
            }
            let title = &buf[..len as usize];
            if title == search.target.as_slice() {
                if !search.small.is_null() {
                    SendMessageW(hwnd, WM_SETICON, ICON_SMALL, search.small as LPARAM);
                }
                if !search.big.is_null() {
                    SendMessageW(hwnd, WM_SETICON, ICON_BIG, search.big as LPARAM);
                }
                search.matched = true;
                return 0; // stop enumeration
            }
            1
        }
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
    }

    pub fn set_icon_by_title(title: &str) -> bool {
        let target: Vec<u16> = title.encode_utf16().collect();
        unsafe {
            let instance = GetModuleHandleW(ptr::null());
            let cx_small = GetSystemMetrics(SM_CXSMICON).max(16);
            let cy_small = GetSystemMetrics(SM_CYSMICON).max(16);
            let cx_big = GetSystemMetrics(SM_CXICON).max(32);
            let cy_big = GetSystemMetrics(SM_CYICON).max(32);
            let resource = ICON_RESOURCE_ID as *const u16;
            let small = LoadImageW(instance, resource, IMAGE_ICON, cx_small, cy_small, LR_DEFAULTCOLOR);
            let big = LoadImageW(instance, resource, IMAGE_ICON, cx_big, cy_big, LR_DEFAULTCOLOR);
            if small.is_null() && big.is_null() {
                return false;
            }
            let mut search = Search {
                pid: GetCurrentProcessId(),
                target,
                small,
                big,
                matched: false,
            };
            EnumWindows(Some(enum_proc), (&mut search as *mut Search) as LPARAM);
            search.matched
        }
    }
}

#[cfg(target_os = "windows")]
pub fn set_icon_by_title(title: &str) -> bool {
    win::set_icon_by_title(title)
}

#[cfg(not(target_os = "windows"))]
pub fn set_icon_by_title(_title: &str) -> bool {
    false
}

/// Retries for a short while until a window with this title exists in the CURRENT process and
/// its icon has been applied. Safe to call from several wew processes at once.
#[cfg(target_os = "windows")]
pub fn apply_icon_when_ready(title: &'static str) {
    std::thread::spawn(move || {
        for _ in 0..40 {
            if set_icon_by_title(title) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
}

#[cfg(not(target_os = "windows"))]
pub fn apply_icon_when_ready(_title: &'static str) {}
