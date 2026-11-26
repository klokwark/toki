//! Test builds (`--features testbuild`; the release workflow turns it on for versions like
//! `0.3.7-test.1`, published as GitHub pre-releases):
//!
//!   * songs we have no licence or written permission for are gone from what Toki ships and
//!     offers: never listed, downloaded or played from the songs folder (`EXCLUDED_SONGS`). A
//!     `.toki` package the player imports always goes in, whatever song it is;
//!   * a watermark on every screen (version + the logged-in player), bottom right;
//!   * no capture: the recorder, `--shot` screenshots and the results screen's SAVE CARD are off,
//!     and the window asks the OS to keep it out of screenshots and screen recordings (Windows
//!     10 2004+: excluded from capture; macOS: NSWindowSharingNone). Best effort: the OS decides,
//!     and nothing stops a phone camera;
//!   * updates only from the pre-release channel (see update.rs);
//!   * no dev console.
//!
//! Debug builds keep `--shot` / `--record` so the build itself can be checked.

use crate::app::Ctx;

pub const ACTIVE: bool = cfg!(feature = "testbuild");

#[cfg(all(feature = "testbuild", feature = "playtest"))]
compile_error!("a test build must not embed playtest songs (features `testbuild` and `playtest` together)");

/// Songs a test build never shows, downloads or plays.
pub const EXCLUDED_SONGS: [&str; 3] = ["south-arcade-splitscreen", "like-that-loveshy", "she-likes-a-boy-nxdia"];

/// Songs no build ships until their licences are sorted out (the non-NCS songs).
pub const UNLICENSED_SONGS: [&str; 2] = ["like-that-loveshy", "she-likes-a-boy-nxdia"];

/// Is `id` one of the songs this build leaves out? (Every build: the unlicensed songs; test
/// builds also SplitScreen.)
pub fn excluded(id: &str) -> bool {
    UNLICENSED_SONGS.contains(&id) || (ACTIVE && EXCLUDED_SONGS.contains(&id))
}

/// The game's own capture tools (recorder, `--shot`): off in a test build's release binary.
pub fn capture_allowed() -> bool {
    !ACTIVE || cfg!(debug_assertions)
}

/// Ask the OS to keep the window out of screenshots / screen recordings. Called every frame
/// until it worked once (the native window appears after the first frame on some platforms).
pub fn protect_window(done: &mut bool) {
    if !ACTIVE || *done || cfg!(debug_assertions) {
        return;
    }
    *done = protect();
}

#[cfg(target_os = "windows")]
fn protect() -> bool {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn EnumThreadWindows(thread: u32, f: extern "system" fn(Hwnd, isize) -> i32, l: isize) -> i32;
        fn SetWindowDisplayAffinity(h: Hwnd, affinity: u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // WDA_EXCLUDEFROMCAPTURE (0x11): left out of captures (Windows 10 2004+). Older systems
    // only know WDA_MONITOR (0x01): the window is black in captures.
    extern "system" fn each(h: Hwnd, l: isize) -> i32 {
        // SAFETY: `l` points at the counter below for the duration of EnumThreadWindows.
        unsafe {
            if SetWindowDisplayAffinity(h, 0x11) != 0 || SetWindowDisplayAffinity(h, 0x01) != 0 {
                *(l as *mut u32) += 1;
            }
        }
        1
    }
    let mut n: u32 = 0;
    // SAFETY: plain Win32 calls on this (the window's) thread; the callback only touches `n`.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), each, &mut n as *mut u32 as isize) };
    n > 0
}

#[cfg(target_os = "macos")]
fn protect() -> bool {
    use macroquad::miniquad::native::apple::frameworks::*;
    // SAFETY: Objective-C messages to the app's own window on the main thread.
    unsafe {
        let view: ObjcId = macroquad::miniquad::window::apple_view();
        if view.is_null() {
            return false;
        }
        let win: ObjcId = msg_send![view, window];
        if win.is_null() {
            return false;
        }
        // NSWindowSharingNone: the window's contents are left out of screenshots and recordings.
        let () = msg_send![win, setSharingType: 0u64];
        true
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn protect() -> bool {
    true
}

/// Bottom right on every screen, under the cursor: who this copy belongs to and that it's a test.
pub fn draw_watermark(ctx: &Ctx) {
    if !ACTIVE {
        return;
    }
    use crate::gfx::draw::{self, Align, F};
    use macroquad::prelude::*;
    let g = &ctx.gfx;
    let who = ctx.account.user.as_ref().map(|u| format!("@{}", u.username)).unwrap_or_else(|| t!("core.testbuild.not_logged_in").into());
    let text = t!("core.testbuild.watermark", version = crate::update::current_version(), who = crate::i18n::upper(&who));
    let (x, y) = (g.vw - 22.0, g.vh - 11.0);
    draw::text_t(g, F::Mono, &text, x + 1.5, y + 1.5, 15.0, 0.06, Color::new(0.0, 0.0, 0.0, 0.55), Align::Right);
    draw::text_t(g, F::Mono, &text, x, y, 15.0, 0.06, Color::new(1.0, 1.0, 1.0, 0.5), Align::Right);
}
