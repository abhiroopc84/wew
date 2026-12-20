//! Low-level Print Screen chord watcher for wew on Windows.
//!
//! Installs a WH_KEYBOARD_LL hook on a dedicated message-loop thread and swallows the Print
//! Screen key so Windows' own Snipping Tool / Win+PrtSc handling does not also fire. Emits:
//! - Print Screen alone (on release): Capture(0) — open the capture window in the default mode
//! - Print Screen + 1..4 (while held): Capture(1..=4) — open in Rectangle / Window / Full-screen / Freeform
//! - Win + Print Screen: QuickFullscreen — capture, copy and save with no window
//!
//! The crate keeps all FFI inside; callers use a safe API.

#![allow(unsafe_code)]

/// A hotkey chord recognised by the watcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// Win + PrtSc: full-screen capture, copy and save silently.
    QuickFullscreen,
    /// PrtSc alone (0) or PrtSc + 1..=4: open the capture window, optionally in a mode.
    Capture(u8),
}

#[cfg(target_os = "windows")]
mod win {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::{Mutex, OnceLock, mpsc};

    use crate::HotkeyEvent;

    type HHOOK = *mut c_void;
    type HINSTANCE = *mut c_void;
    type HWND = *mut c_void;
    type WPARAM = usize;
    type LPARAM = isize;
    type LRESULT = isize;

    #[repr(C)]
    struct KbdLlHookStruct {
        vk_code: u32,
        scan_code: u32,
        flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: HWND,
        message: u32,
        w_param: WPARAM,
        l_param: LPARAM,
        time: u32,
        pt: Point,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowsHookExW(
            idhook: i32,
            lpfn: Option<unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT>,
            hmod: HINSTANCE,
            thread_id: u32,
        ) -> HHOOK;
        fn CallNextHookEx(hhk: HHOOK, ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
        fn UnhookWindowsHookEx(hhk: HHOOK) -> i32;
        fn GetMessageW(msg: *mut Msg, hwnd: HWND, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> LRESULT;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
        fn CreateMutexW(attrs: *mut c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    const WH_KEYBOARD_LL: i32 = 13;
    const WM_KEYDOWN: usize = 0x0100;
    const WM_KEYUP: usize = 0x0101;
    const WM_SYSKEYDOWN: usize = 0x0104;
    const WM_SYSKEYUP: usize = 0x0105;

    const VK_SNAPSHOT: u32 = 0x2C;
    const VK_LWIN: u32 = 0x5B;
    const VK_RWIN: u32 = 0x5C;
    const VK_1: u32 = 0x31;

    struct HookState {
        tx: mpsc::Sender<HotkeyEvent>,
        prtsc_down: bool,
        fired: bool,
        win_down: bool,
        win_at_prtsc: bool,
        suppress_win_up: bool,
        digits_down: [bool; 4],
        suppress_digit: [bool; 4],
    }

    static STATE: OnceLock<Mutex<HookState>> = OnceLock::new();

    fn digit_index(vk: u32) -> Option<usize> {
        (VK_1..VK_1 + 4).contains(&vk).then(|| (vk - VK_1) as usize)
    }

    /// Updates the chord state for one key event and returns true when the key should be
    /// swallowed (not delivered to the rest of the system).
    fn handle_key(vk: u32, down: bool) -> bool {
        let Some(lock) = STATE.get() else { return false };
        let Ok(mut st) = lock.lock() else { return false };
        // Windows key tracking.
        if vk == VK_LWIN || vk == VK_RWIN {
            if down {
                st.win_down = true;
                return false;
            }
            st.win_down = false;
            if st.suppress_win_up {
                st.suppress_win_up = false;
                return true;
            }
            return false;
        }
        // Digit 1..4: while PrtSc is held these choose the capture mode and are swallowed.
        if let Some(k) = digit_index(vk) {
            if down {
                let was_down = st.digits_down[k];
                st.digits_down[k] = true;
                if st.prtsc_down {
                    if !was_down {
                        st.suppress_digit[k] = true;
                        if !st.fired {
                            st.fired = true;
                            let _ = st.tx.send(HotkeyEvent::Capture((k + 1) as u8));
                        }
                    }
                    return true;
                }
                return false;
            }
            st.digits_down[k] = false;
            if st.suppress_digit[k] {
                st.suppress_digit[k] = false;
                return true;
            }
            return false;
        }
        if vk != VK_SNAPSHOT {
            return false;
        }
        if down {
            if st.prtsc_down {
                return true; // auto-repeat while held
            }
            st.prtsc_down = true;
            st.fired = false;
            st.win_at_prtsc = st.win_down;
            if let Some(k) = (0..4).find(|&k| st.digits_down[k]) {
                st.fired = true;
                st.suppress_digit[k] = true;
                let _ = st.tx.send(HotkeyEvent::Capture((k + 1) as u8));
            } else if st.win_down {
                st.fired = true;
                st.suppress_win_up = true;
                let _ = st.tx.send(HotkeyEvent::QuickFullscreen);
            }
            true
        } else {
            if st.prtsc_down && !st.fired {
                st.fired = true;
                let _ = st.tx.send(HotkeyEvent::Capture(0));
                if st.win_at_prtsc {
                    st.suppress_win_up = true;
                }
            }
            st.prtsc_down = false;
            true
        }
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: Windows passes a valid KBDLLHOOKSTRUCT pointer for HC_ACTION (code >= 0).
        unsafe {
            if code >= 0 && lparam != 0 {
                let kb = &*(lparam as *const KbdLlHookStruct);
                let down = wparam == WM_KEYDOWN || wparam == WM_SYSKEYDOWN;
                let up = wparam == WM_KEYUP || wparam == WM_SYSKEYUP;
                if (down || up) && handle_key(kb.vk_code, down) {
                    return 1;
                }
            }
            CallNextHookEx(ptr::null_mut(), code, wparam, lparam)
        }
    }

    pub fn start_hook<F: Fn(HotkeyEvent) + Send + 'static>(on_event: F) -> Result<(), String> {
        let (tx, rx) = mpsc::channel::<HotkeyEvent>();
        let _ = STATE.set(Mutex::new(HookState {
            tx,
            prtsc_down: false,
            fired: false,
            win_down: false,
            win_at_prtsc: false,
            suppress_win_up: false,
            digits_down: [false; 4],
            suppress_digit: [false; 4],
        }));
        std::thread::spawn(move || {
            while let Ok(event) = rx.recv() {
                on_event(event);
            }
        });
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        std::thread::spawn(move || unsafe {
            let hmod = GetModuleHandleW(ptr::null());
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hmod, 0);
            if hook.is_null() {
                let _ = ready_tx.send(Err("SetWindowsHookExW failed; Print Screen shortcuts are not active".to_owned()));
                return;
            }
            let _ = ready_tx.send(Ok(()));
            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(hook);
        });
        match ready_rx.recv() {
            Ok(result) => result,
            Err(_) => Err("keyboard hook thread ended before installing".to_owned()),
        }
    }

    /// Creates a named mutex that lives for this process; false when another instance holds it.
    pub fn single_instance(name: &str) -> bool {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let handle = CreateMutexW(ptr::null_mut(), 0, wide.as_ptr());
            if handle.is_null() {
                return true;
            }
            GetLastError() != 183 // ERROR_ALREADY_EXISTS
        }
    }
}

#[cfg(target_os = "windows")]
pub fn start_hook<F: Fn(HotkeyEvent) + Send + 'static>(on_event: F) -> Result<(), String> {
    win::start_hook(on_event)
}

#[cfg(target_os = "windows")]
pub fn single_instance(name: &str) -> bool {
    win::single_instance(name)
}

#[cfg(not(target_os = "windows"))]
pub fn start_hook<F: Fn(HotkeyEvent) + Send + 'static>(_on_event: F) -> Result<(), String> {
    Err("global Print Screen shortcuts are Windows-only".to_owned())
}

#[cfg(not(target_os = "windows"))]
pub fn single_instance(_name: &str) -> bool {
    true
}
