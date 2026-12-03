//! Phones: the Android test build (scripts/build_apk.sh) and its desktop stand-in.
//!
//! The game on a phone is this same Rust code. What differs lives here:
//!   * touch in menus: a tap is a click, a vertical drag scrolls (`TouchMenu`, used by ui.rs);
//!   * touch in a song: the slider at the bottom moves the paddle, a tap anywhere above it
//!     smashes (`Controls`, used by the game scene), several fingers at once;
//!   * the level folder people can drop `.toki` files into (`scan_folder`), plus files handed
//!     over by other apps ("Open with Euphonia", the Java side in scripts/android/);
//!   * no file pickers (`pick_file`).
//!
//! The Java side keeps the game out of the notch and the system gesture strip at the bottom
//! (the surface is padded by those insets), so a finger on the slider can't start the "swipe up
//! to go home" gesture.
//!
//! Desktop stand-in for layout checks: `TOKI_MOBILE=1` (debug builds) turns the phone paths on
//! with the mouse as one finger.

use crate::util::{alpha, damp, mix};
use macroquad::prelude::*;
use std::path::PathBuf;

/// Phone code paths on?
pub fn active() -> bool {
    if cfg!(target_os = "android") {
        return true;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("TOKI_MOBILE").is_ok_and(|v| v == "1"))
}

static APP_PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WAS_PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Phones: the app went to the background (another app, the home screen, the screen off).
/// Called by the activity (src/android.rs); the audio goes silent at once, even though no
/// frames run until it comes back.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn set_app_paused(on: bool) {
    use std::sync::atomic::Ordering::SeqCst;
    APP_PAUSED.store(on, SeqCst);
    if on {
        WAS_PAUSED.store(true, SeqCst);
    }
}

pub fn app_paused() -> bool {
    APP_PAUSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Back from the background since the last call? (The song then waits in its pause menu.)
pub fn take_was_paused() -> bool {
    WAS_PAUSED.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// Portrait screen (taller than wide)?
pub fn portrait() -> bool {
    screen_height() > screen_width()
}

/// A native "open file" dialog where there is one (desktop); None on phones.
pub fn pick_file(title: &str, filter: &str, exts: &[&str]) -> Option<PathBuf> {
    #[cfg(not(target_os = "android"))]
    {
        crate::cursor::release();
        rfd::FileDialog::new().add_filter(filter, exts).set_title(title).pick_file()
    }
    #[cfg(target_os = "android")]
    {
        let _ = (title, filter, exts);
        None
    }
}

// ------------------------------------------------------------------ upright menus

/// Menus are laid out for a landscape screen in two columns. On an upright phone the game
/// draws the landscape menu offscreen and stacks its columns (Gfx::set_split): the part left
/// of `.0` (a fraction of the width) on top, the part from `.0` to `.1` below, each as wide as
/// the phone. Screens made of one centred column (intro, loading, credits) and the song itself
/// use the upright layout instead (None).
pub fn split_for(scene: &str) -> Option<(f32, f32)> {
    match scene {
        "select" => Some((0.43, 1.0)),
        "title" => Some((0.40, 1.0)),
        "login" | "friends" | "builder" | "editor" => Some((0.5, 1.0)),
        "settings" => Some((0.29, 0.86)),
        "results" => Some((0.52, 1.0)),
        _ => None,
    }
}

// ------------------------------------------------------------------ level folder

/// The folder people put `.toki` files in. Android: `Android/media/com.klokwark.toki/Levels`
/// in the phone's storage (the Java side passes it as TOKI_FOLDER; file managers and USB can
/// reach it, no storage permission needed).
pub fn folder() -> Option<PathBuf> {
    std::env::var_os("TOKI_FOLDER").map(PathBuf::from).filter(|p| p.is_dir())
}

/// Queue new or changed `.toki` files in the level folder for import (checked every couple of
/// seconds; the import itself skips a package it already has).
pub fn scan_folder(dt: f32) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static STATE: Mutex<(f32, Option<HashMap<PathBuf, (u64, std::time::SystemTime)>>)> = Mutex::new((0.0, None));
    let Some(dir) = folder() else { return };
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.0 -= dt;
    if st.0 > 0.0 {
        return;
    }
    st.0 = 2.5;
    let seen = st.1.get_or_insert_with(HashMap::new);
    for p in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()) {
        if !crate::level::is_package_path(&p) {
            continue;
        }
        let Ok(m) = std::fs::metadata(&p) else { continue };
        let stamp = (m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH));
        if seen.get(&p) != Some(&stamp) {
            seen.insert(p.clone(), stamp);
            crate::level::queue_open(p);
        }
    }
}

/// Where the level folder is, for messages ("Android/media/…/Levels").
pub fn folder_label() -> Option<String> {
    let p = folder()?;
    let s = p.to_string_lossy().to_string();
    Some(s.find("Android/").map(|i| s[i..].to_string()).unwrap_or(s))
}

// ------------------------------------------------------------------ touch in menus

/// Turns the (single, mouse-emulated) finger into menu input: a tap clicks where it lifted,
/// a mostly vertical drag scrolls like the mouse wheel and clicks nothing, a mostly horizontal
/// drag presses where it started (sliders follow the finger).
#[derive(Default)]
pub struct TouchMenu {
    start: Option<Vec2>,
    last: Vec2,
    mode: Mode,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Undecided,
    Scroll,
    Drag,
}

/// This frame's pointer state after `TouchMenu::filter`.
pub struct Pointer {
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    /// Mouse-wheel units (one unit scrolls about 40 virtual pixels).
    pub wheel: f32,
}

/// Movement before a touch counts as a drag (virtual pixels).
const SLOP: f32 = 14.0;

impl TouchMenu {
    /// `mouse` in virtual units; `down` / `pressed` / `released` as the mouse reports them.
    pub fn filter(&mut self, mouse: Vec2, down: bool, pressed: bool, released: bool) -> Pointer {
        let mut out = Pointer { down: false, pressed: false, released: false, wheel: 0.0 };
        if pressed || (down && self.start.is_none()) {
            self.start = Some(mouse);
            self.last = mouse;
            self.mode = Mode::Undecided;
        }
        let Some(start) = self.start else { return out };
        if down {
            let d = mouse - start;
            if self.mode == Mode::Undecided && d.length() > SLOP {
                if d.y.abs() > d.x.abs() {
                    self.mode = Mode::Scroll;
                } else {
                    self.mode = Mode::Drag;
                    out.pressed = true;
                }
            }
            match self.mode {
                Mode::Scroll => out.wheel = (mouse.y - self.last.y) / 40.0,
                Mode::Drag => out.down = true,
                Mode::Undecided => {}
            }
            self.last = mouse;
        }
        if released || !down {
            match self.mode {
                Mode::Undecided => {
                    // A tap: press and release in the same frame, where the finger lifted.
                    out.pressed = true;
                    out.released = true;
                }
                Mode::Drag => out.released = true,
                Mode::Scroll => {}
            }
            self.start = None;
            self.mode = Mode::Undecided;
        }
        out
    }
}

// ------------------------------------------------------------------ touch in a song

/// One finger, in virtual units.
#[derive(Clone, Copy)]
struct Finger {
    id: u64,
    pos: Vec2,
    phase: TouchPhase,
}

fn fingers(g: &crate::gfx::Gfx) -> Vec<Finger> {
    // Touches arrive in physical pixels (the mouse in logical ones): divide by the DPI scale.
    let dpi = screen_dpi_scale().max(0.01);
    let to_v = |p: Vec2| vec2(p.x / dpi / screen_width() * g.vw, p.y / dpi / screen_height() * g.vh);
    if cfg!(target_os = "android") {
        return touches().into_iter().map(|t| Finger { id: t.id, pos: to_v(t.position), phase: t.phase }).collect();
    }
    // Desktop stand-in: the mouse is one finger (already logical: undo the division).
    let pos = to_v(Vec2::from(mouse_position()) * dpi);
    let phase = if is_mouse_button_pressed(MouseButton::Left) {
        TouchPhase::Started
    } else if is_mouse_button_released(MouseButton::Left) {
        TouchPhase::Ended
    } else if is_mouse_button_down(MouseButton::Left) {
        TouchPhase::Moved
    } else {
        return Vec::new();
    };
    vec![Finger { id: 0, pos, phase }]
}

/// The paddle slider and tap-to-smash.
#[derive(Default)]
pub struct Controls {
    /// The finger on the slider, if any.
    slider_finger: Option<u64>,
    /// Paddle position the slider asks for (-1 … 1), while a finger is on it.
    pub paddle: Option<f32>,
    /// A smash tap this frame.
    pub smash: bool,
    /// The pause button was tapped this frame.
    pub pause: bool,
    /// 0 … 1, how lit the slider is (finger on it).
    lit: f32,
    /// 0 … 1, the BOUNCE button's flash after a tap.
    flash: f32,
}

/// Slider geometry: (track, the area where a finger takes the slider). Upright: along the
/// bottom, the full width (a tap above it smashes). Sideways: the left or right half of the
/// screen (`right`, Settings → CONTROLS), the other half is the BOUNCE button.
pub fn slider_rect(vw: f32, vh: f32, right: bool) -> (Rect, Rect) {
    if vh > vw {
        let h = 132.0;
        let r = Rect::new(60.0, vh - 70.0 - h, vw - 120.0, h);
        // Fingers that land a little above the track still count as the slider.
        let top = r.y - 120.0;
        return (r, Rect::new(0.0, top, vw, vh - top));
    }
    let half = vw / 2.0;
    let x0 = if right { half } else { 0.0 };
    let h = 112.0;
    let r = Rect::new(x0 + 60.0, vh - 40.0 - h, half - 120.0, h);
    (r, Rect::new(x0, 0.0, half, vh))
}

/// Sideways: the BOUNCE button, centred in the half without the slider.
pub fn bounce_button(vw: f32, vh: f32, right: bool) -> (Vec2, f32) {
    let half = vw / 2.0;
    let x0 = if right { 0.0 } else { half };
    (vec2(x0 + half / 2.0, vh - 230.0), 150.0)
}

/// Pause button (top left; the phone HUD has the score in the middle, the combo right).
pub fn pause_rect(_vw: f32) -> Rect {
    Rect::new(30.0, 30.0, 108.0, 108.0)
}

/// How far the bottom HUD (timing bar, life, drive) moves up: upright just above the slider,
/// sideways (slider and BOUNCE take the bottom) to the top, under the pause button.
pub fn hud_lift(vw: f32, vh: f32) -> f32 {
    if !active() {
        return 0.0;
    }
    if vw > vh {
        return vh - 232.0;
    }
    let (track, _) = slider_rect(vw, vh, false);
    vh - track.y + 6.0
}

impl Controls {
    /// Per frame while a song runs. `paddle` is where the paddle is now (for a finger that
    /// lands on the slider: it starts there, then follows the finger 1:1).
    pub fn update(&mut self, g: &crate::gfx::Gfx, dt: f32, right: bool) {
        self.smash = false;
        self.pause = false;
        let (track, zone) = slider_rect(g.vw, g.vh, right);
        let to_paddle = |x: f32| ((x - track.x) / track.w * 2.0 - 1.0).clamp(-1.0, 1.0);
        let mut still_on = false;
        for f in fingers(g) {
            match f.phase {
                TouchPhase::Started => {
                    if pause_rect(g.vw).contains(f.pos) {
                        self.pause = true;
                    } else if zone.contains(f.pos) {
                        // A second finger on the slider's side doesn't smash.
                        if self.slider_finger.is_none() {
                            self.slider_finger = Some(f.id);
                            self.paddle = Some(to_paddle(f.pos.x));
                            still_on = true;
                        }
                    } else {
                        self.smash = true;
                        self.flash = 1.0;
                    }
                }
                TouchPhase::Moved | TouchPhase::Stationary if self.slider_finger == Some(f.id) => {
                    self.paddle = Some(to_paddle(f.pos.x));
                    still_on = true;
                }
                TouchPhase::Ended | TouchPhase::Cancelled if self.slider_finger == Some(f.id) => {
                    self.slider_finger = None;
                }
                _ => {}
            }
        }
        if !still_on && self.slider_finger.is_none() {
            self.paddle = None;
        }
        self.lit = damp(self.lit, if self.slider_finger.is_some() { 1.0 } else { 0.0 }, 14.0, dt);
        self.flash = (self.flash - dt * 5.0).max(0.0);
    }

    /// The slider, BOUNCE (sideways) and the pause button. `paddle`: where the paddle is.
    pub fn draw(&self, g: &crate::gfx::Gfx, paddle: f32, acc: Color, k: f32, right: bool) {
        use crate::gfx::draw::{self, Align, F};
        use crate::ui::theme::*;
        let (track, _) = slider_rect(g.vw, g.vh, right);
        let lit = self.lit;

        // BOUNCE (sideways): a big round button; it dips and rings when tapped.
        if g.vw > g.vh {
            let (c, rad) = bounce_button(g.vw, g.vh, right);
            let f = self.flash;
            let r = rad * (1.0 - 0.06 * f);
            g.additive(true);
            draw::glow_ellipse_raw(g, c, rad * 2.4, rad * 2.4, alpha(acc, (0.10 + 0.4 * f) * k));
            g.additive(false);
            draw_circle(c.x, c.y + 8.0, r, alpha(BLACK, 0.35 * k));
            draw_circle(c.x, c.y, r, alpha(mix(BG0, acc, 0.12 + 0.45 * f), 0.72 * k));
            draw_circle(c.x, c.y - r * 0.18, r * 0.78, alpha(WHITE, (0.04 + 0.08 * f) * k));
            draw_circle_lines(c.x, c.y, r, 5.0, alpha(mix(acc, WHITE, 0.35 * f), (0.8 + 0.2 * f) * k));
            draw_circle_lines(c.x, c.y, r * 0.86, 1.5, alpha(acc, 0.35 * k));
            if f > 0.0 {
                let ring = r * (1.0 + (1.0 - f) * 0.5);
                draw_circle_lines(c.x, c.y, ring, 3.0, alpha(acc, f * 0.8 * k));
            }
            // An up chevron over the word.
            let cy = c.y - 34.0;
            draw::poly(&[vec2(c.x - 30.0, cy + 12.0), vec2(c.x, cy - 16.0), vec2(c.x + 30.0, cy + 12.0), vec2(c.x + 30.0, cy + 24.0), vec2(c.x, cy - 4.0), vec2(c.x - 30.0, cy + 24.0)], alpha(WHITE, 0.9 * k));
            draw::text_t(g, F::Hero, "BOUNCE", c.x, c.y + 34.0, 40.0, 0.04, alpha(WHITE, k), Align::Center);
        }

        // Slider: a glass pill with ticks; the thumb is a glowing knob that sits where the
        // paddle is and grows under the thumb.
        let cy = track.y + track.h / 2.0;
        let rad = track.h / 2.0;
        let pill = |r: Rect, col: Color| {
            let rr = r.h / 2.0;
            draw_rectangle(r.x + rr, r.y, r.w - 2.0 * rr, r.h, col);
            draw_circle(r.x + rr, r.y + rr, rr, col);
            draw_circle(r.x + r.w - rr, r.y + rr, rr, col);
        };
        pill(Rect::new(track.x, track.y + 6.0, track.w, track.h), alpha(BLACK, 0.3 * k));
        pill(track, alpha(BG0, (0.55 + 0.15 * lit) * k));
        pill(Rect::new(track.x + 3.0, track.y + 3.0, track.w - 6.0, track.h * 0.45), alpha(WHITE, 0.04 * k));
        let x0 = track.x + rad;
        let x1 = track.x + track.w - rad;
        draw_rectangle(x0, cy - 2.0, x1 - x0, 4.0, alpha(WHITE, 0.12 * k));
        for i in 0..=8 {
            let x = x0 + (x1 - x0) * i as f32 / 8.0;
            let h = if i == 4 { 30.0 } else if i % 2 == 0 { 18.0 } else { 10.0 };
            draw_rectangle(x - 1.5, cy - h / 2.0, 3.0, h, alpha(WHITE, (if i == 4 { 0.32 } else { 0.16 }) * k));
        }
        // Arrows at the ends.
        for (side, x) in [(-1.0f32, track.x + 30.0), (1.0, track.x + track.w - 30.0)] {
            draw::poly(&[vec2(x + side * 10.0, cy), vec2(x - side * 6.0, cy - 12.0), vec2(x - side * 6.0, cy + 12.0)], alpha(WHITE, (0.25 + 0.2 * lit) * k));
        }
        let x = track.x + (paddle.clamp(-1.0, 1.0) + 1.0) / 2.0 * track.w;
        let x = x.clamp(x0, x1);
        // Lit part of the track up to the knob, from the centre.
        let (a, b) = if x > (x0 + x1) / 2.0 { ((x0 + x1) / 2.0, x) } else { (x, (x0 + x1) / 2.0) };
        draw_rectangle(a, cy - 3.0, b - a, 6.0, alpha(acc, (0.35 + 0.4 * lit) * k));
        let kr = rad * (0.78 + 0.12 * lit);
        g.additive(true);
        draw::glow_ellipse_raw(g, vec2(x, cy), kr * 4.0, kr * 3.0, alpha(acc, (0.18 + 0.4 * lit) * k));
        g.additive(false);
        draw_circle(x, cy + 4.0, kr, alpha(BLACK, 0.3 * k));
        draw_circle(x, cy, kr, alpha(mix(acc, WHITE, 0.15 + 0.25 * lit), k));
        draw_circle(x, cy - kr * 0.25, kr * 0.62, alpha(WHITE, 0.22 * k));
        draw_circle_lines(x, cy, kr, 3.0, alpha(WHITE, (0.6 + 0.4 * lit) * k));
        for dx in [-12.0f32, 0.0, 12.0] {
            draw_rectangle(x + dx - 2.0, cy - kr * 0.32, 4.0, kr * 0.64, alpha(BG0, 0.6 * k));
        }

        // Pause: a round glass button, top left.
        let p = pause_rect(g.vw);
        let pc = p.center();
        draw_circle(pc.x, pc.y, p.w / 2.0, alpha(BG0, 0.55 * k));
        draw_circle_lines(pc.x, pc.y, p.w / 2.0, 3.0, alpha(WHITE, 0.4 * k));
        for dx in [-11.0f32, 11.0] {
            draw_rectangle(pc.x + dx - 5.5, pc.y - 20.0, 11.0, 40.0, alpha(WHITE, 0.9 * k));
        }
    }
}
