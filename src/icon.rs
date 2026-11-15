//! Window / dock icon: the Beat Clock mark (rendered by `tools/brand_assets.py appicon`).

use macroquad::miniquad::conf::Icon;

pub fn make() -> Icon {
    Icon {
        small: *include_bytes!("../assets/icon/icon16.rgba"),
        medium: *include_bytes!("../assets/icon/icon32.rgba"),
        big: *include_bytes!("../assets/icon/icon64.rgba"),
    }
}

/// macOS: miniquad sets the dock icon from the 64 px image; swap in the full-resolution one.
#[cfg(target_os = "macos")]
pub fn set_dock_icon() {
    use macroquad::miniquad::native::apple::frameworks::*;
    static PNG: &[u8] = include_bytes!("../assets/icon/toki-dock.png");
    unsafe {
        let data: ObjcId = msg_send![class!(NSData), dataWithBytes: PNG.as_ptr() as *const c_void length: PNG.len()];
        let img: ObjcId = msg_send![class!(NSImage), alloc];
        let img: ObjcId = msg_send![img, initWithData: data];
        if img.is_null() {
            return;
        }
        let app: ObjcId = msg_send![class!(NSApplication), sharedApplication];
        let () = msg_send![app, setApplicationIconImage: img];
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_dock_icon() {}
