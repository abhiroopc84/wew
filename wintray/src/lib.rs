//! Windows notification-area (system tray) icon for the wew background listener.
//!
//! The hidden tray window owns a Shell_NotifyIconW icon (rounded W from this process's icon
//! resource) with tooltip "Wew". Left-click opens Settings. Right-click shows a real Win32
//! popup menu (so the taskbar's hidden-icons flyout stays open exactly like any other app's
//! tray menu) whose items are owner-drawn in the squared Black Grey blueprint style with the
//! embedded Geist Mono font: SETTINGS and EXIT.

#![allow(unsafe_code)]

#[cfg(target_os = "windows")]
mod win {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Mutex, OnceLock, mpsc};

    type HWND = *mut c_void;
    type HINSTANCE = *mut c_void;
    type HANDLE = *mut c_void;
    type HICON = *mut c_void;
    type HBRUSH = *mut c_void;
    type HMENU = *mut c_void;
    type HGDIOBJ = *mut c_void;
    type HFONT = *mut c_void;
    type HDC = *mut c_void;
    type HHOOK = *mut c_void;
    type WPARAM = usize;
    type LPARAM = isize;
    type LRESULT = isize;
    type BOOL = i32;
    type BoxedCallback = Box<dyn Fn() + Send>;

    const GEIST_MONO: &[u8] = include_bytes!("../../assets/geist-mono.ttf");

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: HINSTANCE,
        h_icon: HICON,
        h_cursor: HANDLE,
        hbr_background: HBRUSH,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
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

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct NotifyIconDataW {
        cb_size: u32,
        h_wnd: HWND,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: HICON,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        u_version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: Guid,
        h_balloon_icon: HICON,
    }

    #[repr(C)]
    struct MenuInfo {
        cb_size: u32,
        f_mask: u32,
        dw_style: u32,
        cy_max: u32,
        hbr_back: HBRUSH,
        dw_context_help_id: u32,
        dw_menu_data: usize,
    }

    #[repr(C)]
    struct MeasureItemStruct {
        ctl_type: u32,
        ctl_id: u32,
        item_id: u32,
        item_width: u32,
        item_height: u32,
        item_data: usize,
    }

    #[repr(C)]
    struct DrawItemStruct {
        ctl_type: u32,
        ctl_id: u32,
        item_id: u32,
        item_action: u32,
        item_state: u32,
        hwnd_item: HWND,
        h_dc: HDC,
        rc_item: Rect,
        item_data: usize,
    }

    #[repr(C)]
    struct CbtCreateWnd {
        create_params: *mut c_void,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: HWND,
            menu: HMENU,
            instance: HINSTANCE,
            param: *mut c_void,
        ) -> HWND;
        fn DefWindowProcW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
        fn GetMessageW(msg: *mut Msg, hwnd: HWND, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> BOOL;
        fn DispatchMessageW(msg: *const Msg) -> LRESULT;
        fn RegisterWindowMessageW(name: *const u16) -> u32;
        fn LoadImageW(instance: HINSTANCE, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> HANDLE;
        fn GetSystemMetrics(index: i32) -> i32;
        fn PostQuitMessage(code: i32);
        fn GetCursorPos(point: *mut Point) -> BOOL;
        fn SetForegroundWindow(hwnd: HWND) -> BOOL;
        fn PostMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> BOOL;
        fn FillRect(hdc: HDC, rect: *const Rect, brush: HBRUSH) -> i32;
        fn DrawTextW(hdc: HDC, text: *const u16, len: i32, rect: *mut Rect, format: u32) -> i32;
        fn SetBkMode(hdc: HDC, mode: i32) -> i32;
        fn SetTextColor(hdc: HDC, color: u32) -> u32;
        fn CreatePopupMenu() -> HMENU;
        fn AppendMenuW(menu: HMENU, flags: u32, id: usize, text: *const u16) -> BOOL;
        fn SetMenuInfo(menu: HMENU, info: *const MenuInfo) -> BOOL;
        fn TrackPopupMenu(menu: HMENU, flags: u32, x: i32, y: i32, reserved: i32, hwnd: HWND, rect: *const c_void) -> BOOL;
        fn DestroyMenu(menu: HMENU) -> BOOL;
        fn SetWindowsHookExW(idhook: i32, proc_: Option<unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT>, instance: HINSTANCE, thread_id: u32) -> HHOOK;
        fn UnhookWindowsHookEx(hook: HHOOK) -> BOOL;
        fn CallNextHookEx(hook: HHOOK, code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
        fn GetClassNameW(hwnd: HWND, class: *mut u16, max_count: i32) -> i32;
        fn GetDpiForSystem() -> u32;
        fn SetProcessDpiAwarenessContext(value: *mut c_void) -> BOOL;
        fn LoadCursorW(instance: HINSTANCE, name: *const u16) -> HANDLE;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateSolidBrush(color: u32) -> HBRUSH;
        fn CreateFontW(
            height: i32,
            width: i32,
            escapement: i32,
            orientation: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike_out: u32,
            charset: u32,
            out_precision: u32,
            clip_precision: u32,
            quality: u32,
            pitch_and_family: u32,
            face: *const u16,
        ) -> HFONT;
        fn SelectObject(hdc: HDC, object: HGDIOBJ) -> HGDIOBJ;
        fn DeleteObject(object: HGDIOBJ) -> BOOL;
        fn AddFontMemResourceEx(data: *mut c_void, size: u32, reserved: *mut c_void, count: *mut u32) -> HANDLE;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn Shell_NotifyIconW(message: u32, data: *mut NotifyIconDataW) -> BOOL;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
        fn GetCurrentThreadId() -> u32;
        fn LoadLibraryW(name: *const u16) -> HINSTANCE;
        fn GetProcAddress(module: HINSTANCE, name: *const i8) -> *mut c_void;
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: HWND, attribute: u32, value: *const c_void, size: u32) -> i32;
    }

    const NIM_ADD: u32 = 0x0;
    const NIM_DELETE: u32 = 0x2;
    const NIF_MESSAGE: u32 = 0x1;
    const NIF_ICON: u32 = 0x2;
    const NIF_TIP: u32 = 0x4;
    const CALLBACK_MESSAGE: u32 = 0x8001; // WM_APP + 1
    const WM_DESTROY: u32 = 0x0002;
    const WM_COMMAND: u32 = 0x0111;
    const WM_MEASUREITEM: u32 = 0x002C;
    const WM_DRAWITEM: u32 = 0x002B;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_CONTEXTMENU: u32 = 0x007B;
    const WM_NULL: u32 = 0x0000;
    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTCOLOR: u32 = 0;
    const SM_CXSMICON: i32 = 49;
    const SM_CYSMICON: i32 = 50;
    const ICON_RESOURCE_ID: usize = 1;
    const MF_OWNERDRAW: u32 = 0x0100;
    const MIM_BACKGROUND: u32 = 0x2;
    const MIM_STYLE: u32 = 0x10;
    const MNS_NOCHECK: u32 = 0x8000_0000;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const TPM_BOTTOMALIGN: u32 = 0x0020;
    const TPM_LEFTALIGN: u32 = 0x0000;
    const DT_LEFT: u32 = 0x0000;
    const DT_VCENTER: u32 = 0x0004;
    const DT_SINGLELINE: u32 = 0x0020;
    const TRANSPARENT: i32 = 1;
    const ODS_SELECTED: u32 = 0x0001;
    const WH_CBT: i32 = 5;
    const HCBT_CREATEWND: i32 = 3;
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_DONOTROUND: i32 = 1;
    const MENU_SETTINGS: usize = 1;
    const MENU_EXIT: usize = 2;

    const fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }
    // Shared Black Grey palette: #111113 panel, #2a2a2c border, #f5f5f5 text, #9e9ea2 muted,
    // #fafafa accent, #ff8389 danger.
    const COL_PANEL: u32 = rgb(17, 17, 19);
    const COL_BORDER: u32 = rgb(42, 42, 44);
    const COL_TEXT: u32 = rgb(245, 245, 245);
    const COL_MUTED: u32 = rgb(158, 158, 162);
    const COL_ACCENT: u32 = rgb(250, 250, 250);
    const COL_HOVER: u32 = rgb(38, 38, 41);
    const COL_DANGER: u32 = rgb(255, 131, 137);
    const COL_DANGER_HOVER: u32 = rgb(52, 34, 37);

    static ON_SETTINGS: OnceLock<Mutex<Option<BoxedCallback>>> = OnceLock::new();
    static ON_EXIT: OnceLock<Mutex<Option<BoxedCallback>>> = OnceLock::new();
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
    static MENU_BRUSH: Mutex<Option<usize>> = Mutex::new(None);
    static MENU_FONT: Mutex<Option<usize>> = Mutex::new(None);
    static FONT_FAMILY: OnceLock<String> = OnceLock::new();
    static TRAY_ICON_DATA: Mutex<Option<usize>> = Mutex::new(None);

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn call(static_slot: &'static OnceLock<Mutex<Option<BoxedCallback>>>) {
        if let Some(lock) = static_slot.get() {
            if let Ok(callback) = lock.lock() {
                if let Some(callback) = callback.as_ref() {
                    callback();
                }
            }
        }
    }

    fn menu_scale() -> f32 {
        (unsafe { GetDpiForSystem() } as f32 / 96.0).max(1.0)
    }

    fn ensure_menu_resources() {
        unsafe {
            if let Ok(mut brush) = MENU_BRUSH.lock() {
                if brush.is_none() {
                    let handle = CreateSolidBrush(COL_PANEL);
                    if !handle.is_null() {
                        *brush = Some(handle as usize);
                    }
                }
            }
            if let Ok(mut font_guard) = MENU_FONT.lock() {
                if font_guard.is_none() {
                    let family = FONT_FAMILY.get().map(|s| s.as_str()).unwrap_or("Consolas");
                    let face = wide(family);
                    let scale = menu_scale();
                    let height = -((13.0 * scale).round() as i32).max(10);
                    let font = CreateFontW(height, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
                    if !font.is_null() {
                        *font_guard = Some(font as usize);
                    }
                }
            }
        }
    }

    fn register_embedded_font() {
        unsafe {
            let mut count = 0u32;
            let handle = AddFontMemResourceEx(GEIST_MONO.as_ptr() as *mut c_void, GEIST_MONO.len() as u32, ptr::null_mut(), &mut count);
            let _ = FONT_FAMILY.set(if handle.is_null() { "Consolas".to_owned() } else { "Geist Mono".to_owned() });
        }
    }

    unsafe fn fill(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32, color: u32) {
        // SAFETY: plain GDI rectangle fill with a temporary solid brush.
        unsafe {
            if right <= left || bottom <= top {
                return;
            }
            let brush = CreateSolidBrush(color);
            let rect = Rect { left, top, right, bottom };
            FillRect(hdc, &rect, brush);
            DeleteObject(brush);
        }
    }

    unsafe fn outline(hdc: HDC, r: Rect, thickness: i32, color: u32) {
        // SAFETY: four GDI fills forming a square border.
        unsafe {
            fill(hdc, r.left, r.top, r.right, r.top + thickness, color);
            fill(hdc, r.left, r.bottom - thickness, r.right, r.bottom, color);
            fill(hdc, r.left, r.top, r.left + thickness, r.bottom, color);
            fill(hdc, r.right - thickness, r.top, r.right, r.bottom, color);
        }
    }

    unsafe fn draw_menu_item(draw: &DrawItemStruct) {
        // SAFETY: draw points to a valid DRAWITEMSTRUCT supplied by the menu; GDI calls only.
        unsafe {
            let scale = menu_scale();
            let r = draw.rc_item;
            let is_exit = draw.item_id as usize == MENU_EXIT || draw.item_data == MENU_EXIT;
            let selected = (draw.item_state & ODS_SELECTED) != 0;
            let hdc = draw.h_dc;
            fill(hdc, r.left, r.top, r.right, r.bottom, if selected { if is_exit { COL_DANGER_HOVER } else { COL_HOVER } } else { COL_PANEL });
            let border = (scale.round() as i32).max(1);
            if selected {
                outline(hdc, r, border, if is_exit { COL_DANGER } else { COL_ACCENT });
            }
            let sq = (5.0 * scale).round() as i32;
            let sq_x = r.left + (12.0 * scale).round() as i32;
            let sq_y = (r.top + r.bottom - sq) / 2;
            let sq_color = if selected { if is_exit { COL_DANGER } else { COL_ACCENT } } else { COL_MUTED };
            fill(hdc, sq_x, sq_y, sq_x + sq, sq_y + sq, sq_color);
            let old_font = match MENU_FONT.lock().ok().and_then(|f| *f) {
                Some(font) => SelectObject(hdc, font as HFONT),
                None => ptr::null_mut(),
            };
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, if selected { if is_exit { COL_DANGER } else { COL_ACCENT } } else { COL_TEXT });
            let label = wide(if is_exit { "EXIT" } else { "SETTINGS" });
            let text_x = sq_x + sq + (9.0 * scale).round() as i32;
            let mut text_rect = Rect { left: text_x, top: r.top, right: r.right - (6.0 * scale).round() as i32, bottom: r.bottom };
            DrawTextW(hdc, label.as_ptr(), -1, &mut text_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            if !old_font.is_null() {
                SelectObject(hdc, old_font);
            }
        }
    }

    /// Applies dark, square corners to the native menu window as the system creates it.
    unsafe extern "system" fn cbt_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: standard WH_CBT hook callback; only inspects new menu windows.
        unsafe {
            if code == HCBT_CREATEWND {
                let hwnd = wparam as HWND;
                let mut class = [0u16; 32];
                let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
                if len > 0 && String::from_utf16_lossy(&class[..len as usize]) == "#32768" {
                    let dark: i32 = 1;
                    let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const i32).cast(), 4);
                    let round: i32 = DWMWCP_DONOTROUND;
                    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&round as *const i32).cast(), 4);
                }
                let _ = lparam as *const CbtCreateWnd;
            }
            CallNextHookEx(ptr::null_mut(), code, wparam, lparam)
        }
    }

    fn force_dark_menus() {
        // uxtheme ordinal 135 SetPreferredAppMode(ForceDark), 136 FlushMenuThemes.
        unsafe {
            let name = wide("uxtheme.dll");
            let module = LoadLibraryW(name.as_ptr());
            if module.is_null() {
                return;
            }
            let set_mode = GetProcAddress(module, 135 as *const i8);
            if !set_mode.is_null() {
                let f: extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
                let _ = f(2);
            }
            let flush = GetProcAddress(module, 136 as *const i8);
            if !flush.is_null() {
                let f: extern "system" fn() = std::mem::transmute(flush);
                f();
            }
        }
    }

    unsafe fn show_menu(hwnd: HWND) {
        // SAFETY: creates and tracks a real Win32 popup menu owned by the hidden tray window.
        unsafe {
            ensure_menu_resources();
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            AppendMenuW(menu, MF_OWNERDRAW, MENU_SETTINGS, MENU_SETTINGS as *const u16);
            AppendMenuW(menu, MF_OWNERDRAW, MENU_EXIT, MENU_EXIT as *const u16);
            let brush = MENU_BRUSH.lock().ok().and_then(|b| *b).unwrap_or(0);
            if brush != 0 {
                let info = MenuInfo {
                    cb_size: std::mem::size_of::<MenuInfo>() as u32,
                    f_mask: MIM_BACKGROUND | MIM_STYLE,
                    dw_style: MNS_NOCHECK,
                    cy_max: 0,
                    hbr_back: brush as HBRUSH,
                    dw_context_help_id: 0,
                    dw_menu_data: 0,
                };
                SetMenuInfo(menu, &info);
            }
            let mut cursor = Point { x: 0, y: 0 };
            GetCursorPos(&mut cursor);
            SetForegroundWindow(hwnd);
            let hook = SetWindowsHookExW(WH_CBT, Some(cbt_proc), ptr::null_mut(), GetCurrentThreadId());
            let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN, cursor.x, cursor.y, 0, hwnd, ptr::null());
            if !hook.is_null() {
                let _ = UnhookWindowsHookEx(hook);
            }
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
        }
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: standard Win32 window procedure; static state is initialized before the window.
        unsafe {
            let taskbar = TASKBAR_CREATED.load(Ordering::Relaxed);
            if taskbar != 0 && msg == taskbar {
                if let Some(ptr) = TRAY_ICON_DATA.lock().ok().and_then(|d| *d) {
                    Shell_NotifyIconW(NIM_ADD, ptr as *mut NotifyIconDataW);
                }
                return 0;
            }
            if msg == CALLBACK_MESSAGE {
                let event = (lparam as usize) & 0xFFFF;
                if event == WM_LBUTTONUP as usize || event == WM_LBUTTONDBLCLK as usize {
                    call(&ON_SETTINGS);
                } else if event == WM_RBUTTONUP as usize || event == WM_CONTEXTMENU as usize {
                    show_menu(hwnd);
                }
                return 0;
            }
            if msg == WM_MEASUREITEM {
                let item = &mut *(lparam as *mut MeasureItemStruct);
                if item.ctl_type == 1 {
                    let scale = menu_scale();
                    item.item_width = (200.0 * scale).round() as u32;
                    item.item_height = (34.0 * scale).round() as u32;
                    return 1;
                }
                return 0;
            }
            if msg == WM_DRAWITEM {
                let draw = &*(lparam as *const DrawItemStruct);
                if draw.ctl_type == 1 {
                    draw_menu_item(draw);
                    return 1;
                }
                return 0;
            }
            if msg == WM_COMMAND {
                let id = wparam & 0xFFFF;
                if id == MENU_SETTINGS {
                    call(&ON_SETTINGS);
                    return 0;
                }
                if id == MENU_EXIT {
                    if let Some(ptr) = TRAY_ICON_DATA.lock().ok().and_then(|d| *d) {
                        Shell_NotifyIconW(NIM_DELETE, ptr as *mut NotifyIconDataW);
                    }
                    call(&ON_EXIT);
                    return 0;
                }
            }
            if msg == WM_DESTROY {
                if let Some(ptr) = TRAY_ICON_DATA.lock().ok().and_then(|d| *d) {
                    Shell_NotifyIconW(NIM_DELETE, ptr as *mut NotifyIconDataW);
                }
                PostQuitMessage(0);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }

    pub fn add_tray_icon(
        tooltip: &str,
        on_settings: impl Fn() + Send + 'static,
        on_exit: impl Fn() + Send + 'static,
    ) -> Result<(), String> {
        let _ = ON_SETTINGS.set(Mutex::new(Some(Box::new(on_settings))));
        let _ = ON_EXIT.set(Mutex::new(Some(Box::new(on_exit))));
        register_embedded_font();
        force_dark_menus();
        let tooltip = tooltip.to_owned();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        std::thread::spawn(move || unsafe {
            let _ = SetProcessDpiAwarenessContext((-4isize) as *mut c_void);
            let instance = GetModuleHandleW(ptr::null());
            let class_name = wide("WewTrayIcon");
            let window_name = wide("Wew");
            let arrow = LoadCursorW(ptr::null_mut(), 32512 as *const u16);
            let class = WndClassW {
                style: 0,
                lpfn_wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: instance,
                h_icon: ptr::null_mut(),
                h_cursor: arrow,
                hbr_background: ptr::null_mut(),
                lpsz_menu_name: ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                window_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null_mut(),
            );
            if hwnd.is_null() {
                let _ = ready_tx.send(Err("CreateWindowExW failed for tray icon".to_owned()));
                return;
            }
            let cx = GetSystemMetrics(SM_CXSMICON).max(16);
            let cy = GetSystemMetrics(SM_CYSMICON).max(16);
            let hicon = LoadImageW(instance, ICON_RESOURCE_ID as *const u16, IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR);
            let mut data = NotifyIconDataW {
                cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
                h_wnd: hwnd,
                u_id: 1,
                u_flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                u_callback_message: CALLBACK_MESSAGE,
                h_icon: hicon as HICON,
                sz_tip: [0; 128],
                dw_state: 0,
                dw_state_mask: 0,
                sz_info: [0; 256],
                u_version: 0,
                sz_info_title: [0; 64],
                dw_info_flags: 0,
                guid_item: Guid { data1: 0, data2: 0, data3: 0, data4: [0; 8] },
                h_balloon_icon: ptr::null_mut(),
            };
            for (slot, ch) in data.sz_tip.iter_mut().zip(tooltip.encode_utf16().take(127)) {
                *slot = ch;
            }
            let boxed = Box::into_raw(Box::new(data));
            if let Ok(mut slot) = TRAY_ICON_DATA.lock() {
                *slot = Some(boxed as usize);
            }
            let taskbar_name = wide("TaskbarCreated");
            TASKBAR_CREATED.store(RegisterWindowMessageW(taskbar_name.as_ptr()), Ordering::Relaxed);
            let added = Shell_NotifyIconW(NIM_ADD, boxed) != 0;
            if !added {
                let _ = ready_tx.send(Err("Shell_NotifyIconW failed to add the tray icon".to_owned()));
                return;
            }
            let _ = ready_tx.send(Ok(()));
            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
        match ready_rx.recv() {
            Ok(result) => result,
            Err(_) => Err("tray icon thread ended before adding the icon".to_owned()),
        }
    }
}

#[cfg(target_os = "windows")]
pub fn add_tray_icon(
    tooltip: &str,
    on_settings: impl Fn() + Send + 'static,
    on_exit: impl Fn() + Send + 'static,
) -> Result<(), String> {
    win::add_tray_icon(tooltip, on_settings, on_exit)
}

#[cfg(not(target_os = "windows"))]
pub fn add_tray_icon(
    _tooltip: &str,
    _on_settings: impl Fn() + Send + 'static,
    _on_exit: impl Fn() + Send + 'static,
) -> Result<(), String> {
    Err("tray icon is Windows-only".to_owned())
}
