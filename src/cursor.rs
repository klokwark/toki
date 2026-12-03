//! The system cursor: hidden only while the pointer is over the game's own drawing area in the
//! focused window, where Toki draws its pointer. Outside it (the title bar, other windows, the
//! desktop) and while a native dialog is open, the normal system cursor shows.
//!
//! macOS hides the cursor for the whole app (`NSCursor hide`) and Windows keeps a global display
//! counter (`ShowCursor`), so hiding it once at start left it invisible everywhere while Toki
//! had focus (klokwark/toki#2). `update` decides it again every frame instead.

use macroquad::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

static INSIDE: AtomicBool = AtomicBool::new(true);

/// Once per frame: hide the system cursor over the game area, show it anywhere else.
pub fn update() {
    let inside = pointer_inside();
    INSIDE.store(inside, Ordering::Relaxed);
    show_mouse(!inside);
}

/// Is the pointer over the game area (as of this frame)? Toki draws its own pointer only then.
pub fn inside() -> bool {
    INSIDE.load(Ordering::Relaxed)
}

/// Before a native dialog (file picker): show the system cursor. The game loop waits while the
/// dialog is open, so `update` can't; the next frame after it closes decides again.
pub fn release() {
    INSIDE.store(false, Ordering::Relaxed);
    show_mouse(true);
}

#[cfg(target_os = "macos")]
fn pointer_inside() -> bool {
    use macroquad::miniquad::native::apple::frameworks::*;
    // SAFETY: plain AppKit getters on the main thread (the game loop's thread).
    unsafe {
        let app: ObjcId = msg_send![class!(NSApplication), sharedApplication];
        let main: ObjcId = msg_send![app, mainWindow];
        let key: ObjcId = msg_send![app, keyWindow];
        // Not focused, or another of the app's windows (a dialog) has the keyboard.
        if main.is_null() || key != main {
            return false;
        }
        let frame: NSRect = msg_send![main, frame];
        let content: NSRect = msg_send![main, contentRectForFrameRect: frame];
        let p: NSPoint = msg_send![class!(NSEvent), mouseLocation];
        p.x >= content.origin.x && p.x < content.origin.x + content.size.width && p.y >= content.origin.y && p.y < content.origin.y + content.size.height
    }
}

#[cfg(windows)]
fn pointer_inside() -> bool {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(h: *mut c_void, pid: *mut u32) -> u32;
        fn GetCursorPos(p: *mut Point) -> i32;
        fn ScreenToClient(h: *mut c_void, p: *mut Point) -> i32;
        fn GetClientRect(h: *mut c_void, r: *mut Rect) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: plain Win32 queries about the foreground window; nothing is kept.
    unsafe {
        let h = GetForegroundWindow();
        // Focused, and the foreground window is the game's (made on this, the main thread).
        if h.is_null() || GetWindowThreadProcessId(h, std::ptr::null_mut()) != GetCurrentThreadId() {
            return false;
        }
        let mut p = Point::default();
        let mut r = Rect::default();
        if GetCursorPos(&mut p) == 0 || ScreenToClient(h, &mut p) == 0 || GetClientRect(h, &mut r) == 0 {
            return true;
        }
        p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }
}

/// Elsewhere (Linux, phones): as before, hidden while the game runs.
#[cfg(not(any(target_os = "macos", windows)))]
fn pointer_inside() -> bool {
    true
}
