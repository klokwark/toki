//! Toki level scripts: what the game gives a script and what it can draw.
//!
//! A script is a `cdylib` built for `wasm32-unknown-unknown` that exports any of:
//! `init()` (once), `update()` (every frame), `draw_back()` (over the level's world, behind
//! the court), `draw_lane()` (on the court, in its camera: it rolls and flips with the lane;
//! place things with [`proj`]), `draw_front()` (over the court, under the balls and the HUD) and
//! `draw_ball(x, y, r, kind, fade, spin, rgba) -> i32` (one ball, drawn where the game draws it;
//! return 1 to replace the game's ball, 0 to draw under it). Shapes are in the game's virtual
//! screen (`width()` × `height()`, y down). Colours are 0xRRGGBBAA.
//!
//! `draw_lane`, `draw_over`, `draw_ball`, [`proj`], [`paddle`], [`quad_grad`], [`text_rot`] and [`measure`] need Euphonia 0.4.5 or newer (an older
//! game plays the level without the script).
//!
//! The game only runs a script both Toki keys signed (`toki --sign-script`).

#[link(wasm_import_module = "toki")]
extern "C" {
    #[link_name = "time"] fn t_time() -> f64;
    #[link_name = "dt"] fn t_dt() -> f32;
    #[link_name = "beat"] fn t_beat() -> f64;
    #[link_name = "bpm"] fn t_bpm() -> f32;
    #[link_name = "kick"] fn t_kick() -> f32;
    #[link_name = "snare"] fn t_snare() -> f32;
    #[link_name = "energy"] fn t_energy() -> f32;
    #[link_name = "bands"] fn t_bands() -> i32;
    #[link_name = "band"] fn t_band(i: i32) -> f32;
    #[link_name = "width"] fn t_width() -> f32;
    #[link_name = "height"] fn t_height() -> f32;
    #[link_name = "combo"] fn t_combo() -> i32;
    #[link_name = "hit"] fn t_hit() -> f32;
    #[link_name = "difficulty"] fn t_difficulty() -> i32;
    #[link_name = "calm"] fn t_calm() -> i32;
    #[link_name = "paddle"] fn t_paddle() -> f32;
    #[link_name = "proj_x"] fn t_proj_x(x: f32, y: f32, z: f32) -> f32;
    #[link_name = "proj_y"] fn t_proj_y(x: f32, y: f32, z: f32) -> f32;
    #[link_name = "proj_s"] fn t_proj_s(x: f32, y: f32, z: f32) -> f32;
    #[link_name = "additive"] fn t_additive(on: i32);
    #[link_name = "rect"] fn t_rect(x: f32, y: f32, w: f32, h: f32, c: u32);
    #[link_name = "circle"] fn t_circle(x: f32, y: f32, r: f32, c: u32);
    #[link_name = "ring"] fn t_ring(x: f32, y: f32, r: f32, w: f32, c: u32);
    #[link_name = "line"] fn t_line(x1: f32, y1: f32, x2: f32, y2: f32, w: f32, c: u32);
    #[link_name = "glow"] fn t_glow(x: f32, y: f32, r: f32, c: u32);
    #[link_name = "quad"] fn t_quad(x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, x4: f32, y4: f32, c: u32);
    #[link_name = "quad_grad"] fn t_quad_grad(x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, x4: f32, y4: f32, c1: u32, c2: u32, c3: u32, c4: u32);
    #[link_name = "text"] fn t_text(ptr: *const u8, len: i32, x: f32, y: f32, size: f32, c: u32, align: i32, font: i32);
    #[link_name = "text_rot"] fn t_text_rot(p: *const u8, l: i32, x: f32, y: f32, size: f32, rot: f32, c: u32, font: i32);
    #[link_name = "measure"] fn t_measure(p: *const u8, l: i32, size: f32, font: i32) -> f32;
    #[link_name = "log"] fn t_log(ptr: *const u8, len: i32);
}

/// Song time in seconds.
pub fn time() -> f64 { unsafe { t_time() } }
/// Seconds since the last frame.
pub fn dt() -> f32 { unsafe { t_dt() } }
/// Beats since the song's first beat (fraction = where in the beat).
pub fn beat() -> f64 { unsafe { t_beat() } }
pub fn bpm() -> f32 { unsafe { t_bpm() } }
/// Drum hits, 1 on the hit falling to 0.
pub fn kick() -> f32 { unsafe { t_kick() } }
pub fn snare() -> f32 { unsafe { t_snare() } }
/// How loud the song is right now (0..1).
pub fn energy() -> f32 { unsafe { t_energy() } }
/// The spectrum: `bands()` bands, low to high, each 0..1.
pub fn bands() -> i32 { unsafe { t_bands() } }
pub fn band(i: i32) -> f32 { unsafe { t_band(i) } }
pub fn width() -> f32 { unsafe { t_width() } }
pub fn height() -> f32 { unsafe { t_height() } }
pub fn combo() -> i32 { unsafe { t_combo() } }
/// A catch just happened (1, falling off).
pub fn hit() -> f32 { unsafe { t_hit() } }
/// 0 easy, 1 normal, 2 hard, 3 expert, 4 ultra.
pub fn difficulty() -> i32 { unsafe { t_difficulty() } }
/// REDUCE FLASHING is on: keep flashes small.
pub fn calm() -> bool { unsafe { t_calm() != 0 } }
/// Where the paddle is: lane x, -1 (left rail) .. 1 (right rail).
pub fn paddle() -> f32 { unsafe { t_paddle() } }
/// A point on the court (x across the lane -1..1, y up, z away from the paddle line; balls
/// launch at z 3.3) on the screen: (x, y, scale). Sizes at that depth are `scale` × world units.
/// For `draw_lane` and `draw_ball` (the court's camera).
pub fn proj(x: f32, y: f32, z: f32) -> (f32, f32, f32) { unsafe { (t_proj_x(x, y, z), t_proj_y(x, y, z), t_proj_s(x, y, z)) } }

/// `draw_ball`'s `kind`.
pub const TAP: i32 = 0;
pub const SMASH: i32 = 1;
pub const CHAIN: i32 = 2;
pub const SPIKE: i32 = 3;
pub const SLIDE: i32 = 4;
pub const CURVE: i32 = 5;
pub const PRISM: i32 = 6;
pub const COMET: i32 = 7;
pub const ECLIPSE: i32 = 8;

/// Light adds up (glows, beams) until switched off again.
pub fn additive(on: bool) { unsafe { t_additive(on as i32) } }
pub fn rect(x: f32, y: f32, w: f32, h: f32, c: u32) { unsafe { t_rect(x, y, w, h, c) } }
pub fn circle(x: f32, y: f32, r: f32, c: u32) { unsafe { t_circle(x, y, r, c) } }
pub fn ring(x: f32, y: f32, r: f32, w: f32, c: u32) { unsafe { t_ring(x, y, r, w, c) } }
pub fn line(x1: f32, y1: f32, x2: f32, y2: f32, w: f32, c: u32) { unsafe { t_line(x1, y1, x2, y2, w, c) } }
/// A soft round glow (best with `additive(true)`).
pub fn glow(x: f32, y: f32, r: f32, c: u32) { unsafe { t_glow(x, y, r, c) } }
pub fn quad(p: [(f32, f32); 4], c: u32) { unsafe { t_quad(p[0].0, p[0].1, p[1].0, p[1].1, p[2].0, p[2].1, p[3].0, p[3].1, c) } }

/// A quad with a colour per corner: gradients, light beams, soft edges (Euphonia 0.4.5+).
pub fn quad_grad(p: [(f32, f32); 4], c: [u32; 4]) {
    unsafe { t_quad_grad(p[0].0, p[0].1, p[1].0, p[1].1, p[2].0, p[2].1, p[3].0, p[3].1, c[0], c[1], c[2], c[3]) }
}

pub enum Align { Left = 0, Center = 1, Right = 2 }

/// Text; `font` 0 is the game's UI face, 1.. the display faces.
pub fn text(s: &str, x: f32, y: f32, size: f32, c: u32, align: Align, font: i32) {
    unsafe { t_text(s.as_ptr(), s.len() as i32, x, y, size, c, align as i32, font) }
}

/// Text centred on (x, y), turned by `rot` radians (Euphonia 0.4.5+).
pub fn text_rot(s: &str, x: f32, y: f32, size: f32, rot: f32, c: u32, font: i32) {
    unsafe { t_text_rot(s.as_ptr(), s.len() as i32, x, y, size, rot, c, font) }
}

/// How wide `s` is at `size` in `font` (virtual units), to lay out words and letters yourself
/// (Euphonia 0.4.5+; 0 during `init`).
pub fn measure(s: &str, size: f32, font: i32) -> f32 {
    unsafe { t_measure(s.as_ptr(), s.len() as i32, size, font) }
}

/// A line in the game's log (the first 50 per level).
pub fn log(s: &str) { unsafe { t_log(s.as_ptr(), s.len() as i32) } }

/// 0xRRGGBB with an alpha 0..1.
pub fn rgba(rgb: u32, a: f32) -> u32 { (rgb << 8) | ((a.clamp(0.0, 1.0) * 255.0) as u32) }

/// Sine / cosine without std's libm calls missing on bare wasm.
pub fn sin(x: f32) -> f32 {
    let mut x = x % core::f32::consts::TAU;
    if x > core::f32::consts::PI { x -= core::f32::consts::TAU; }
    if x < -core::f32::consts::PI { x += core::f32::consts::TAU; }
    let b = 4.0 / core::f32::consts::PI;
    let c = -4.0 / (core::f32::consts::PI * core::f32::consts::PI);
    let y = b * x + c * x * if x < 0.0 { -x } else { x };
    0.225 * (y * if y < 0.0 { -y } else { y } - y) + y
}
pub fn cos(x: f32) -> f32 { sin(x + core::f32::consts::FRAC_PI_2) }
