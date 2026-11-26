//! Fullscreen and bringing the window to the front.
//!
//! macOS / Linux: miniquad's own fullscreen. Windows: our own borderless fullscreen on the
//! monitor the window is on (miniquad's always covers the primary monitor and comes back as a
//! screen-sized window in the top left corner); leaving it puts the window back exactly where
//! and how big it was.

/// Fullscreen on or off (F11, Cmd+F, Settings → DISPLAY).
pub fn set_fullscreen(on: bool) {
    #[cfg(windows)]
    win::set_fullscreen(on);
    #[cfg(not(windows))]
    macroquad::window::set_fullscreen(on);
}

/// Bring the game window to the front (another Toki handed it a level, see instance.rs).
pub fn raise() {
    #[cfg(windows)]
    win::raise();
}

/// Windows: the other process may give us the foreground (call before handing over).
pub fn allow_raise() {
    #[cfg(windows)]
    win::allow_raise();
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::Mutex;

    type Hwnd = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct WindowPlacement {
        length: u32,
        flags: u32,
        show_cmd: u32,
        min_pos: Point,
        max_pos: Point,
        normal: Rect,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    const GWL_STYLE: i32 = -16;
    const WS_OVERLAPPEDWINDOW: isize = 0x00CF_0000;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const SWP_NOOWNERZORDER: u32 = 0x0200;
    const SW_RESTORE: i32 = 9;
    const ASFW_ANY: u32 = u32::MAX;

    #[link(name = "user32")]
    extern "system" {
        fn EnumThreadWindows(thread: u32, f: extern "system" fn(Hwnd, isize) -> i32, l: isize) -> i32;
        fn IsWindowVisible(h: Hwnd) -> i32;
        fn IsIconic(h: Hwnd) -> i32;
        #[cfg(target_pointer_width = "64")]
        fn GetWindowLongPtrW(h: Hwnd, index: i32) -> isize;
        #[cfg(target_pointer_width = "64")]
        fn SetWindowLongPtrW(h: Hwnd, index: i32, v: isize) -> isize;
        #[cfg(target_pointer_width = "32")]
        fn GetWindowLongW(h: Hwnd, index: i32) -> i32;
        #[cfg(target_pointer_width = "32")]
        fn SetWindowLongW(h: Hwnd, index: i32, v: i32) -> i32;
        fn GetWindowPlacement(h: Hwnd, p: *mut WindowPlacement) -> i32;
        fn SetWindowPlacement(h: Hwnd, p: *const WindowPlacement) -> i32;
        fn MonitorFromWindow(h: Hwnd, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(m: *mut c_void, info: *mut MonitorInfo) -> i32;
        fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn ShowWindow(h: Hwnd, cmd: i32) -> i32;
        fn SetForegroundWindow(h: Hwnd) -> i32;
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    unsafe fn style(h: Hwnd) -> isize {
        #[cfg(target_pointer_width = "64")]
        return GetWindowLongPtrW(h, GWL_STYLE);
        #[cfg(target_pointer_width = "32")]
        return GetWindowLongW(h, GWL_STYLE) as isize;
    }
    unsafe fn set_style(h: Hwnd, v: isize) {
        #[cfg(target_pointer_width = "64")]
        SetWindowLongPtrW(h, GWL_STYLE, v);
        #[cfg(target_pointer_width = "32")]
        SetWindowLongW(h, GWL_STYLE, v as i32);
    }

    /// The game's window: the visible top-level window of this (the main) thread.
    fn hwnd() -> Option<Hwnd> {
        extern "system" fn each(h: Hwnd, l: isize) -> i32 {
            // SAFETY: `l` points at `found` below for the duration of EnumThreadWindows.
            unsafe {
                if IsWindowVisible(h) != 0 {
                    *(l as *mut Hwnd) = h;
                    return 0;
                }
            }
            1
        }
        let mut found: Hwnd = std::ptr::null_mut();
        // SAFETY: plain Win32 calls on the window's own thread; the callback only writes `found`.
        unsafe { EnumThreadWindows(GetCurrentThreadId(), each, &mut found as *mut Hwnd as isize) };
        (!found.is_null()).then_some(found)
    }

    /// Where the window was before going fullscreen (None: it started fullscreen).
    struct Saved(WindowPlacement);
    // SAFETY: plain data (no pointers).
    unsafe impl Send for Saved {}
    static SAVED: Mutex<Option<Saved>> = Mutex::new(None);

    pub fn set_fullscreen(on: bool) {
        let Some(h) = hwnd() else { return };
        // SAFETY: Win32 calls on our own window from its thread, with properly sized structs.
        unsafe {
            let st = style(h);
            let is_full = st & WS_OVERLAPPEDWINDOW == 0;
            if on && !is_full {
                let mut wp = WindowPlacement { length: std::mem::size_of::<WindowPlacement>() as u32, ..Default::default() };
                if GetWindowPlacement(h, &mut wp) != 0 {
                    *SAVED.lock().unwrap() = Some(Saved(wp));
                }
                let mut mi = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
                if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
                    return;
                }
                set_style(h, st & !WS_OVERLAPPEDWINDOW);
                let m = mi.monitor;
                SetWindowPos(h, std::ptr::null_mut(), m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_NOOWNERZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW);
            } else if !on && is_full {
                set_style(h, st | WS_OVERLAPPEDWINDOW);
                match SAVED.lock().unwrap().take() {
                    Some(Saved(wp)) => {
                        SetWindowPlacement(h, &wp);
                        SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
                    }
                    None => {
                        // Started fullscreen: a 1280 × 720 window in the middle of its monitor.
                        let mut mi = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
                        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
                        let w = mi.work;
                        let (cw, ch) = (1280.min(w.right - w.left), 720.min(w.bottom - w.top));
                        let (x, y) = (w.left + (w.right - w.left - cw) / 2, w.top + (w.bottom - w.top - ch) / 2);
                        SetWindowPos(h, std::ptr::null_mut(), x, y, cw, ch, SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW);
                    }
                }
            }
        }
    }

    pub fn raise() {
        let Some(h) = hwnd() else { return };
        // SAFETY: Win32 calls on our own window from its thread.
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        }
    }

    pub fn allow_raise() {
        // SAFETY: no pointers; lets the running Toki take the foreground once.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }
}
