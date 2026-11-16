//! Is the game window in the foreground? Used to muffle the music while it's in the background.
//!
//! Windows / Linux: miniquad's focus events (they arrive as "minimized" / "restored").
//! macOS: miniquad also sends "minimized" when the window is merely moved, with no "restored"
//! after it, so there the app asks Cocoa directly (`[NSApp isActive]`) a few times a second.

use macroquad::input::utils::{register_input_subscriber, repeat_all_miniquad_input};
use macroquad::miniquad::EventHandler;

pub struct Focus {
    sub: usize,
    pub focused: bool,
    #[allow(dead_code)]
    poll_t: f32,
}

struct Events<'a>(&'a mut bool);

impl EventHandler for Events<'_> {
    fn update(&mut self) {}
    fn draw(&mut self) {}
    fn window_minimized_event(&mut self) {
        if !cfg!(target_os = "macos") {
            *self.0 = false;
        }
    }
    fn window_restored_event(&mut self) {
        if !cfg!(target_os = "macos") {
            *self.0 = true;
        }
    }
}

impl Focus {
    pub fn new() -> Focus {
        Focus { sub: register_input_subscriber(), focused: true, poll_t: 0.0 }
    }

    /// Per frame. Returns Some(focused) when it changed.
    pub fn update(&mut self, dt: f32) -> Option<bool> {
        let before = self.focused;
        repeat_all_miniquad_input(&mut Events(&mut self.focused), self.sub);
        #[cfg(target_os = "macos")]
        {
            self.poll_t -= dt;
            if self.poll_t <= 0.0 {
                self.poll_t = 0.25;
                self.focused = app_is_active();
            }
        }
        let _ = dt;
        (self.focused != before).then_some(self.focused)
    }
}

#[cfg(target_os = "macos")]
fn app_is_active() -> bool {
    use macroquad::miniquad::native::apple::frameworks::*;
    // BOOL is a signed char on Intel Macs and a real bool on Apple silicon.
    #[cfg(target_arch = "aarch64")]
    type Bool = bool;
    #[cfg(not(target_arch = "aarch64"))]
    type Bool = i8;
    unsafe {
        let app: ObjcId = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            return true;
        }
        let active: Bool = msg_send![app, isActive];
        active != Bool::default()
    }
}
