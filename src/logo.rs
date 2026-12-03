//! The Toki logo (same geometry as website/assets/logo.svg).
//!
//! The art lives in assets/logo/: wordmark.png (letters, ball-O ring and paddle with their
//! shadows), ball.png and mark.png. `toki --export-assets` renders them from the vector recipe
//! at the bottom of this file. The game draws the pieces from those images, so the logo still
//! assembles on the beat and breathes with the music; the glow (song accent colour) and the
//! spinning sparkle are drawn live.
//! Variant 0 = wordmark, 1 = mark (ball + paddle) for small spots.

//! The Euphonia logo "Hit": a pink ball above a tilted paddle; in the wordmark the ball is the o.
//!
//! The art lives in assets/logo/ (rendered from the brand vectors by tools/logo_art.py):
//! wordmark.png (the letters of "euphonia" without the o, white), ball.png (the o, brand pink)
//! and mark.png (ball + paddle). The game draws the pieces from those images, so the logo still
//! assembles on the beat (letters drop in, the ball pops in) and the ball breathes with the
//! music; the soft glow behind the ball (song accent colour) is drawn live.
//! Variant 0 = wordmark, 1 = mark for small spots.

use crate::gfx::draw;
use crate::gfx::Gfx;
use crate::util::*;
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

/// Brand pink (#E05CD5).
pub const PINK: Color = Color { r: 0.878, g: 0.361, b: 0.835, a: 1.0 };
/// Brand ink (#14102A).
pub const INK: Color = Color { r: 0.078, g: 0.063, b: 0.165, a: 1.0 };
/// Centre of the ball-o in wordmark design space (brand SVG units / 10, baseline y = 0).
const O_C: Vec2 = vec2(539.32, -52.8);
/// Centre of the wordmark's ink (letters x 5.2..876, ascender -150.6, descender 41.8).
const WORD_C: Vec2 = vec2(440.6, -54.4);
/// Screen pixels per wordmark unit at size 1 (≈ the width the old wordmark had).
const WORD_UNIT: f32 = 0.92;
/// Screen pixels per mark unit (brand SVG units) at size 1.
const MARK_UNIT: f32 = 2.4;
/// The mark's ball centre and radius, around the centre of the mark's viewBox.
const MARK_BALL: Vec2 = vec2(0.0, -13.28);
const MARK_BALL_R: f32 = 16.0;

fn appear(k: f32, delay: f32, dur: f32) -> f32 {
    clamp01((k - delay) / dur)
}

/// Letters fall in from above (design units).
fn drop(a: f32) -> Vec2 {
    vec2(0.0, (1.0 - a) * -90.0)
}

fn glow_color(acc: Color) -> Color {
    mix(PINK, acc, 0.3)
}

// ====================================================================== art images

/// Where design space sits in one of the art images (must match tools/logo_art.py).
pub struct Sheet {
    /// Design coordinates of the image's top-left corner.
    min: Vec2,
    /// Size in design units.
    size: Vec2,
}

impl Sheet {
    /// Texture coordinate of a design point.
    fn uv(&self, p: Vec2) -> Vec2 {
        (p - self.min) / self.size
    }
    fn corners(&self) -> [Vec2; 4] {
        let (a, b) = (self.min, self.min + self.size);
        rect_pts(a.x, a.y, b.x, b.y)
    }
}

/// The letters of "euphonia" without the ball-o (2.5 px per unit).
const BODY: Sheet = Sheet { min: vec2(-8.0, -166.0), size: vec2(896.0, 224.0) };
/// The ball-o (2.5 px per unit).
const BALL: Sheet = Sheet { min: vec2(O_C.x - 64.0, O_C.y - 64.0), size: vec2(128.0, 128.0) };
/// The mark, around the centre of its viewBox (8 px per unit).
const MARK: Sheet = Sheet { min: vec2(-36.0, -36.0), size: vec2(72.0, 72.0) };

/// The three logo images on the GPU (mipmapped: the logo is drawn at many sizes).
pub struct LogoArt {
    body: Texture2D,
    ball: Texture2D,
    mark: Texture2D,
}

/// The art the game ships (assets/logo, embedded like the fonts).
pub const EMBEDDED: [&[u8]; 3] = [
    include_bytes!("../assets/logo/wordmark.png"),
    include_bytes!("../assets/logo/ball.png"),
    include_bytes!("../assets/logo/mark.png"),
];

/// Decode PNGs (wordmark, ball, mark); no GPU needed, so this can run on a worker thread.
pub fn decode(files: [&[u8]; 3]) -> [Image; 3] {
    files.map(|b| Image::from_file_with_format(b, Some(ImageFormat::Png)).expect("logo art PNG"))
}

/// Mipmap levels 0..=4 (2x2 box filter; the art's transparent border carries bled colours).
/// Built on the CPU so a worker thread does it, not the GL driver on the main thread.
pub fn mip_chain(img: Image) -> Vec<Image> {
    let mut levels = vec![img];
    while levels.len() < 5 {
        let p = &levels[levels.len() - 1];
        let (w, h) = (p.width as usize, p.height as usize);
        if w < 2 || h < 2 {
            break;
        }
        let (nw, nh) = (w / 2, h / 2);
        let mut bytes = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let s = |dx: usize, dy: usize| p.bytes[((2 * y + dy) * w + 2 * x + dx) * 4 + c] as u32;
                    bytes[(y * nw + x) * 4 + c] = ((s(0, 0) + s(1, 0) + s(0, 1) + s(1, 1) + 2) / 4) as u8;
                }
            }
        }
        levels.push(Image { bytes, width: nw as u16, height: nh as u16 });
    }
    levels
}

/// Decode the embedded art and build its mipmaps on a worker thread (overlaps the shader
/// compilation and font loading at startup).
pub fn decode_embedded_async() -> std::thread::JoinHandle<[Vec<Image>; 3]> {
    std::thread::spawn(|| decode(EMBEDDED).map(mip_chain))
}

impl LogoArt {
    /// Upload mip chains from [`mip_chain`] (main thread).
    pub fn upload(chains: [Vec<Image>; 3]) -> LogoArt {
        let [body, ball, mark] = chains.map(|levels| {
            let t = Texture2D::from_image(&levels[0]);
            let id = t.raw_miniquad_id();
            unsafe {
                let gl = get_internal_gl();
                #[allow(irrefutable_let_patterns)]
                if let miniquad::RawId::OpenGl(raw) = gl.quad_context.texture_raw_id(id) {
                    upload_levels(raw, &levels);
                } else {
                    gl.quad_context.texture_generate_mipmaps(id);
                }
                gl.quad_context.texture_set_min_filter(id, FilterMode::Linear, miniquad::MipmapFilterMode::Linear);
                gl.quad_context.texture_set_mag_filter(id, FilterMode::Linear);
            }
            t
        });
        LogoArt { body, ball, mark }
    }
}

/// Put mip levels 1.. into the GL texture `raw`. The previous 2D binding is restored, so
/// miniquad's binding cache stays right.
unsafe fn upload_levels(raw: u32, levels: &[Image]) {
    use miniquad::gl::*;
    const GL_TEXTURE_BINDING_2D: GLenum = 0x8069;
    let mut prev: GLint = 0;
    glGetIntegerv(GL_TEXTURE_BINDING_2D, &mut prev);
    glBindTexture(GL_TEXTURE_2D, raw);
    for (level, img) in levels.iter().enumerate().skip(1) {
        let (w, h) = (img.width as i32, img.height as i32);
        glTexImage2D(GL_TEXTURE_2D, level as i32, GL_RGBA as i32, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, img.bytes.as_ptr() as *const _);
    }
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, levels.len() as i32 - 1);
    glBindTexture(GL_TEXTURE_2D, prev as GLuint);
}

/// Draw the part of `sheet` covered by the design-space quad `pts`, moved by `to_screen`.
fn piece(tex: &Texture2D, sheet: &Sheet, pts: [Vec2; 4], tint: Color, to_screen: impl Fn(Vec2) -> Vec2) {
    if tint.a <= 0.0 {
        return;
    }
    let col = Color::new(tint.r, tint.g, tint.b, tint.a.min(1.0));
    let vertices = pts
        .iter()
        .map(|p| {
            let s = to_screen(*p);
            let uv = sheet.uv(*p);
            Vertex::new(s.x, s.y, 0.0, uv.x, uv.y, col)
        })
        .collect();
    draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(tex.clone()) });
}

fn rect_pts(x0: f32, y0: f32, x1: f32, y1: f32) -> [Vec2; 4] {
    [vec2(x0, y0), vec2(x1, y0), vec2(x1, y1), vec2(x0, y1)]
}

/// The letters of wordmark.png, cut through the gaps between them (x ranges), in reading order;
/// the ball-o sits between h and n.
const LETTERS: [(f32, f32); 7] = [(-8.0, 118.0), (118.0, 236.5), (236.5, 361.3), (361.3, 477.7), (601.0, 718.5), (718.5, 769.5), (769.5, 888.0)];
/// When each letter starts to drop in (logo progress k), and the ball.
const LETTER_AT: [f32; 7] = [0.0, 0.07, 0.14, 0.21, 0.38, 0.45, 0.52];
const BALL_AT: f32 = 0.28;

/// The logo. `c` centre, `s` size (1 = boot screen), `k` assembly progress (0 = nothing, 1 =
/// complete), `pulse` the beat (0..1), `acc` the song's accent (tints the glow).
#[allow(clippy::too_many_arguments)]
pub fn draw_logo(g: &Gfx, variant: usize, c: Vec2, s: f32, k: f32, _time: f32, pulse: f32, acc: Color, _acc2: Color) {
    let art = &g.logo;
    if variant % 2 == 1 {
        mark(g, art, c, s, k, pulse, acc);
        return;
    }
    let u = s * WORD_UNIT;
    let at = |p: Vec2| c + (p - WORD_C) * u;
    let ball = ease_out_back(appear(k, BALL_AT, 0.3));

    // Glow behind the ball-o.
    g.additive(true);
    draw::glow_raw(g, at(O_C), 150.0 * u * (1.0 + pulse * 0.15), alpha(glow_color(acc), 0.3 * clamp01(ball)));
    g.additive(false);

    for (&(x0, x1), &delay) in LETTERS.iter().zip(LETTER_AT.iter()) {
        let a = ease_out_back(appear(k, delay, 0.3));
        if a <= 0.0 {
            continue;
        }
        let d = drop(a);
        piece(&art.body, &BODY, rect_pts(x0, BODY.min.y, x1, BODY.min.y + BODY.size.y), alpha(WHITE, clamp01(a * 1.5)), |p| at(p + d));
    }
    if ball > 0.0 {
        let sc = ball * (1.0 + pulse * 0.12);
        piece(&art.ball, &BALL, BALL.corners(), WHITE, |p| at(O_C + (p - O_C) * sc));
    }
}

/// The mark: the paddle swings in, the ball drops onto it and breathes with the beat.
fn mark(g: &Gfx, art: &LogoArt, c: Vec2, s: f32, k: f32, pulse: f32, acc: Color) {
    let u = s * MARK_UNIT;
    let pa = ease_out_expo(appear(k, 0.0, 0.4));
    let ba = ease_out_back(appear(k, 0.15, 0.4));
    g.additive(true);
    draw::glow_raw(g, c + MARK_BALL * u, MARK_BALL_R * 3.2 * u * (1.0 + pulse * 0.15), alpha(glow_color(acc), 0.35 * clamp01(ba)));
    g.additive(false);
    if pa > 0.0 {
        piece(&art.mark, &MARK, rect_pts(-36.0, 7.0, 36.0, 36.0), alpha(WHITE, clamp01(pa * 2.0)), |p| c + vec2(p.x * pa, p.y) * u);
    }
    if ba > 0.0 {
        let sc = 1.0 + pulse * 0.12;
        let fall = vec2(0.0, (1.0 - ba) * -24.0);
        piece(&art.mark, &MARK, rect_pts(-36.0, -36.0, 36.0, 7.0), alpha(WHITE, clamp01(ba * 1.5)), |p| c + (MARK_BALL + (p - MARK_BALL) * sc + fall) * u);
    }
}

/// Wordmark width in the menu bar (see [`bar_logo`]).
pub const BAR_WORD_W: f32 = 871.0 * BAR_WORD_UNIT;
const BAR_WORD_UNIT: f32 = 0.125;

/// The horizontal lockup in the menu bar: the mark centred on `c` (about 34 px tall), the
/// wordmark to its right (x-height ~14 px, starting at `c.x + 30`). `tint` colours the letters
/// (the ball stays pink); `a` fades everything.
pub fn bar_logo(g: &Gfx, c: Vec2, tint: Color, a: f32) {
    if a <= 0.0 {
        return;
    }
    let mu = 0.58;
    piece(&g.logo.mark, &MARK, MARK.corners(), alpha(WHITE, a), |p| c + p * mu);
    let base = vec2(c.x + 30.0 - 5.2 * BAR_WORD_UNIT, c.y + 54.0 * BAR_WORD_UNIT);
    let at = |p: Vec2| base + p * BAR_WORD_UNIT;
    piece(&g.logo.body, &BODY, BODY.corners(), alpha(tint, a), at);
    piece(&g.logo.ball, &BALL, BALL.corners(), alpha(WHITE, a), at);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The art images have the layout this file draws them with (tools/logo_art.py writes them).
    #[test]
    fn logo_art_has_the_expected_layout() {
        // (sheet, pixels per design unit) in EMBEDDED order.
        let sheets = [("wordmark.png", &BODY, 2.5), ("ball.png", &BALL, 2.5), ("mark.png", &MARK, 8.0)];
        for ((name, sheet, px), img) in sheets.iter().zip(decode(EMBEDDED)) {
            let want = ((sheet.size.x * px).round() as u16, (sheet.size.y * px).round() as u16);
            assert_eq!((img.width, img.height), want, "{name}");
            assert!(img.width % 16 == 0 && img.height % 16 == 0, "{name}: mip levels must halve exactly");
        }
    }
}
