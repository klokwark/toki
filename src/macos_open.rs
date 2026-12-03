//! macOS: open `.toki` files from Finder (double-click, Open With, dropping on the Dock icon), and
//! `euphonia://` links (links.rs).
//!
//! AppKit hands those to the app delegate's `application:openURLs:`. miniquad's delegate doesn't
//! have one, so AppKit falls back to its document system and says "Toki cannot open files of
//! this type" (and links would do nothing). The delegate class only exists once miniquad's run loop has started, and the
//! files a launch was asked to open are handed over inside `finishLaunching`, before the game's
//! first frame. So `install` puts the method on NSObject (which the delegate inherits) before
//! the window is created; NSApplication only ever asks its delegate for it. The paths wait here
//! until the game takes them (`App::take_dropped_levels`).
//!
//! The `.toki` file type and the `euphonia` URL scheme are declared in Info.plist
//! (scripts/bundle_macos.sh).

use std::path::PathBuf;
use std::sync::Mutex;

static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Files Finder asked the game to open since the last call.
pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *OPENED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Call once, before the window is created.
#[cfg(target_os = "macos")]
pub fn install() {
    use macroquad::miniquad::native::apple::frameworks::*;
    use std::ffi::{c_char, CStr};

    #[link(name = "objc")]
    extern "C" {
        fn class_addMethod(cls: *const Class, name: Sel, imp: *const c_void, types: *const c_char) -> BOOL;
    }

    // - (void)application:(NSApplication *)app openURLs:(NSArray<NSURL *> *)urls
    extern "C" fn open_urls(_this: &Object, _sel: Sel, _app: ObjcId, urls: ObjcId) {
        if urls.is_null() {
            return;
        }
        // SAFETY: AppKit passes an NSArray of NSURL on the main thread; this only reads it.
        unsafe {
            let n: usize = msg_send![urls, count];
            let mut q = OPENED.lock().unwrap_or_else(|e| e.into_inner());
            for i in 0..n {
                let url: ObjcId = msg_send![urls, objectAtIndex: i];
                if url.is_null() {
                    continue;
                }
                let abs: ObjcId = msg_send![url, absoluteString];
                if !abs.is_null() {
                    let s: *const c_char = msg_send![abs, UTF8String];
                    if !s.is_null() {
                        let s = CStr::from_ptr(s).to_string_lossy();
                        if crate::links::is_link(&s) {
                            // AppKit brings the app to the front itself.
                            crate::links::queue(&s);
                            continue;
                        }
                    }
                }
                let path: ObjcId = msg_send![url, path];
                if path.is_null() {
                    continue;
                }
                let s: *const c_char = msg_send![path, UTF8String];
                if !s.is_null() {
                    q.push(PathBuf::from(CStr::from_ptr(s).to_string_lossy().into_owned()));
                }
            }
        }
    }

    let imp = open_urls as extern "C" fn(&Object, Sel, ObjcId, ObjcId) as *const c_void;
    // SAFETY: adds one method with a matching type encoding (void, self, _cmd, id, id) to
    // NSObject; class_addMethod leaves an existing implementation alone.
    unsafe {
        class_addMethod(class!(NSObject) as *const Class, sel!(application:openURLs:), imp, b"v@:@@\0".as_ptr() as *const c_char);
    }
}
