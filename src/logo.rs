//! The Toki logo (same geometry as website/assets/logo.svg).
//!
//! The art lives in assets/logo/: wordmark.png (letters, ball-O ring and paddle with their
//! shadows), ball.png and mark.png. `toki --export-assets` renders them from the vector recipe
//! at the bottom of this file. The game draws the pieces from those images, so the logo still
//! assembles on the beat and breathes with the music; the glow (song accent colour) and the
//! spinning sparkle are drawn live.
//! Variant 0 = wordmark, 1 = mark (ball + paddle) for small spots.

use crate::gfx::draw;
use crate::gfx::Gfx;
use crate::util::*;
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

const FUCHSIA: Color = Color { r: 1.0, g: 0.31, b: 0.85, a: 1.0 };
const VIOLET: Color = Color { r: 0.49, g: 0.30, b: 1.0, a: 1.0 };
const INK_TOP: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
const INK_BOT: Color = Color { r: 0.85, g: 0.81, b: 1.0, a: 1.0 };
const SHADOW: Color = Color { r: 0.14, g: 0.06, b: 0.25, a: 1.0 };
/// tan(12°): the italic slant of the lettering.
const SLANT: f32 = 0.2126;
/// Centre of the ball-O in design space.
const O_C: Vec2 = vec2(430.0, 150.0);
const BALL_R: f32 = 38.0;

fn appear(k: f32, delay: f32, dur: f32) -> f32 {
    clamp01((k - delay) / dur)
}

/// Maps logo design space (0..1064 x 0..372, y down) to the screen.
#[derive(Clone, Copy)]
struct Xf {
    c: Vec2,
    s: f32,
}

impl Xf {
    fn p(&self, x: f32, y: f32) -> Vec2 {
        let sx = x - SLANT * y;
        self.c + vec2(sx - 500.0, y - 186.0) * self.s
    }
}

/// Assembly progress of each piece for a logo progress `k` (0 = nothing, 1 = complete).
struct Reveal {
    t: f32,
    o: f32,
    k: f32,
    i: f32,
    pad: f32,
    ball: f32,
    sparkle: f32,
}

impl Reveal {
    fn at(k: f32) -> Reveal {
        Reveal {
            t: ease_out_back(appear(k, 0.0, 0.3)),
            o: appear(k, 0.12, 0.35),
            k: ease_out_back(appear(k, 0.26, 0.3)),
            i: ease_out_back(appear(k, 0.36, 0.3)),
            pad: ease_out_expo(appear(k, 0.5, 0.35)),
            ball: ease_out_back(appear(k, 0.25, 0.25)),
            sparkle: ease_out_back(appear(k, 0.75, 0.25)),
        }
    }
}

/// Pieces fall in from above.
fn drop(a: f32) -> Vec2 {
    vec2(0.0, (1.0 - a) * -140.0)
}

fn glow_color(acc: Color) -> Color {
    mix(FUCHSIA, acc, 0.3)
}

// ====================================================================== art images

/// Pixels per design unit in wordmark.png and ball.png. Every art image is a multiple of
/// 16 px on both sides, so each of its 5 mip levels is exactly half the one before.
const ART_SCALE: f32 = 2.0;
/// Pixels per mark unit (ring radius 60) in mark.png.
const MARK_SCALE: f32 = 4.0;

/// Where design space sits in one of the art images.
pub struct Sheet {
    pub file: &'static str,
    /// Design coordinates of the image's top-left corner (x already slanted for the wordmark).
    min: Vec2,
    /// Size in design units.
    size: Vec2,
    scale: f32,
    slanted: bool,
}

/// Letters, ring and paddle (no ball: it pulses on its own).
const BODY: Sheet = Sheet { file: "wordmark.png", min: vec2(-96.0, -8.0), size: vec2(1184.0, 400.0), scale: ART_SCALE, slanted: true };
/// The ball inside the O, with its highlight.
const BALL: Sheet = Sheet {
    file: "ball.png",
    min: vec2(O_C.x - SLANT * O_C.y - 48.0, O_C.y - 48.0),
    size: vec2(96.0, 96.0),
    scale: ART_SCALE,
    slanted: true,
};
/// The compact mark, in units of its ring radius at size 1 (60), centred on the ring.
const MARK: Sheet = Sheet { file: "mark.png", min: vec2(-64.0, -64.0), size: vec2(136.0, 168.0), scale: MARK_SCALE, slanted: false };

pub const SHEETS: [&Sheet; 3] = [&BODY, &BALL, &MARK];

impl Sheet {
    pub fn px_size(&self) -> (u32, u32) {
        ((self.size.x * self.scale).round() as u32, (self.size.y * self.scale).round() as u32)
    }
    /// Texture coordinate of a design point.
    fn uv(&self, p: Vec2) -> Vec2 {
        let q = if self.slanted { vec2(p.x - SLANT * p.y, p.y) } else { p };
        (q - self.min) / self.size
    }
    /// Design point at a corner of the image (for drawing the whole image).
    fn corner(&self, fx: f32, fy: f32) -> Vec2 {
        let q = self.min + self.size * vec2(fx, fy);
        if self.slanted {
            vec2(q.x + SLANT * q.y, q.y)
        } else {
            q
        }
    }
}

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

/// Decode PNGs (in SHEETS order); no GPU needed, so this can run on a worker thread.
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
fn piece(tex: &Texture2D, sheet: &Sheet, pts: [Vec2; 4], a: f32, to_screen: impl Fn(Vec2) -> Vec2) {
    if a <= 0.0 {
        return;
    }
    let col = Color::new(1.0, 1.0, 1.0, a.min(1.0));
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

/// Regions of wordmark.png, cut through the empty gaps between the pieces (shadows included).
const CUT_T: [f32; 4] = [-8.0, -8.0, 275.5, 326.0];
const CUT_O: [f32; 4] = [275.5, -8.0, 603.5, 326.0];
const CUT_K: [f32; 4] = [603.5, -8.0, 968.5, 326.0];
const CUT_I: [f32; 4] = [968.5, -8.0, 1084.0, 326.0];
const CUT_PAD: [f32; 4] = [-8.0, 326.0, 620.0, 390.0];

fn cut(c: [f32; 4]) -> [Vec2; 4] {
    rect_pts(c[0], c[1], c[2], c[3])
}

#[allow(clippy::too_many_arguments)]
pub fn draw_logo(g: &Gfx, variant: usize, c: Vec2, s: f32, k: f32, time: f32, pulse: f32, acc: Color, _acc2: Color) {
    let art = &g.logo;
    if variant % 2 == 1 {
        mark(g, art, c, s, k, pulse, acc);
        return;
    }
    let xf = Xf { c, s: s * 0.78 };
    let rv = Reveal::at(k);

    // Glow behind the ball-O.
    g.additive(true);
    draw::glow_raw(g, xf.p(O_C.x, O_C.y), 260.0 * xf.s * (1.0 + pulse * 0.15), alpha(glow_color(acc), 0.32 * rv.o));
    g.additive(false);

    let at = |off: Vec2| move |p: Vec2| xf.p(p.x + off.x, p.y + off.y);
    piece(&art.body, &BODY, cut(CUT_T), clamp01(rv.t * 1.5), at(drop(rv.t)));
    piece(&art.body, &BODY, cut(CUT_K), clamp01(rv.k * 1.5), at(drop(rv.k)));
    piece(&art.body, &BODY, cut(CUT_I), clamp01(rv.i * 1.5), at(drop(rv.i)));
    if rv.o > 0.0 {
        let sc = ease_out_back(rv.o) * (1.0 + pulse * 0.05);
        piece(&art.body, &BODY, cut(CUT_O), clamp01(rv.o * 2.0), |p| {
            let q = O_C + (p - O_C) * sc;
            xf.p(q.x, q.y)
        });
    }
    if rv.pad > 0.0 {
        piece(&art.body, &BODY, cut(CUT_PAD), 1.0, |p| xf.p(p.x * rv.pad, p.y));
    }
    // The ball inside the O.
    if rv.o > 0.0 && rv.ball > 0.0 {
        let sc = rv.ball * (1.0 + pulse * 0.2);
        let pts = [BALL.corner(0.0, 0.0), BALL.corner(1.0, 0.0), BALL.corner(1.0, 1.0), BALL.corner(0.0, 1.0)];
        piece(&art.ball, &BALL, pts, 1.0, |p| {
            let q = O_C + (p - O_C) * sc;
            xf.p(q.x, q.y)
        });
    }
    if rv.sparkle > 0.0 {
        let p = xf.p(1150.0, 4.0);
        draw::sparkle(p, (34.0 + pulse * 10.0) * xf.s * rv.sparkle, time * 0.5, WHITE);
    }
}

/// Compact mark: ball-O over a slanted paddle.
fn mark(g: &Gfx, art: &LogoArt, c: Vec2, s: f32, k: f32, pulse: f32, acc: Color) {
    let a = ease_out_back(appear(k, 0.0, 0.4));
    let r = 60.0 * s * a * (1.0 + pulse * 0.05);
    g.additive(true);
    draw::glow_raw(g, c, r * 2.6, alpha(glow_color(acc), 0.35 * a));
    g.additive(false);
    if r <= 0.0 {
        return;
    }
    let u = r / 60.0;
    piece(&art.mark, &MARK, rect_pts(-64.0, -64.0, 72.0, 70.0), 1.0, |p| c + p * u);
    let pa = ease_out_expo(appear(k, 0.3, 0.4));
    if pa > 0.0 {
        piece(&art.mark, &MARK, rect_pts(-64.0, 70.0, 72.0, 104.0), 1.0, |p| c + vec2(p.x * pa, p.y) * u);
    }
}

/// Just the ball-O ring of the mark (no paddle), centred on `c` with outer radius `r`, turned
/// by `rot` radians. The main menu's orb is built around it.
pub fn orb_ring(g: &Gfx, c: Vec2, r: f32, rot: f32, a: f32) {
    if r <= 0.0 || a <= 0.0 {
        return;
    }
    // The ring's centre and outer radius in the mark's design space.
    let (o, outer) = (vec2(0.0, 0.0), 59.75);
    let u = r / outer;
    let (sn, cs) = rot.sin_cos();
    piece(&g.logo.mark, &MARK, rect_pts(-64.0, -64.0, 72.0, 70.0), a, |p| {
        let d = (p - o) * u;
        c + vec2(d.x * cs - d.y * sn, d.x * sn + d.y * cs)
    });
}

// ====================================================================== vector recipe
// Used by `--export-assets` to render the art above (and to check the images against it).

fn vtx(p: Vec2, c: Color) -> Vertex {
    Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, c)
}

/// Convex polygon in design space, vertical ink gradient.
fn shape(xf: &Xf, pts: &[(f32, f32)], off: Vec2, fill: Option<Color>, a: f32) {
    let verts: Vec<Vertex> = pts
        .iter()
        .map(|(x, y)| {
            let col = fill.unwrap_or_else(|| mix(INK_TOP, INK_BOT, (y / 300.0).clamp(0.0, 1.0)));
            vtx(xf.p(x + off.x, y + off.y), alpha(col, a))
        })
        .collect();
    let mut idx = Vec::new();
    for i in 1..pts.len() as u16 - 1 {
        idx.extend_from_slice(&[0, i, i + 1]);
    }
    draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
}

#[allow(clippy::too_many_arguments)]
fn rect(xf: &Xf, x: f32, y: f32, w: f32, h: f32, off: Vec2, fill: Option<Color>, a: f32) {
    shape(xf, &[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], off, fill, a);
}

/// Ring (the ball-O) in design space with a diagonal gradient.
#[allow(clippy::too_many_arguments)]
fn ring(xf: &Xf, cx: f32, cy: f32, r0: f32, r1: f32, scale: f32, rot: f32, off: Vec2, fill: Option<Color>, a: f32) {
    let n = 56;
    let mut verts = Vec::with_capacity((n + 1) * 2);
    let mut idx = Vec::with_capacity(n * 6);
    for i in 0..=n {
        let ang = rot + i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(ang.cos(), ang.sin());
        for r in [r0, r1] {
            let p = vec2(cx, cy) + d * r * scale;
            let col = fill.unwrap_or_else(|| {
                let g = ((p.x - (cx - 150.0)) + (p.y - (cy - 150.0))) / 600.0;
                mix(FUCHSIA, VIOLET, g.clamp(0.0, 1.0))
            });
            verts.push(vtx(xf.p(p.x + off.x, p.y + off.y), alpha(col, a)));
        }
        if i < n {
            let k = (i * 2) as u16;
            idx.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }
    draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
}

fn disc(xf: &Xf, cx: f32, cy: f32, r: f32, col: Color) {
    let n = 32;
    let mut verts = vec![vtx(xf.p(cx, cy), col)];
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        verts.push(vtx(xf.p(cx + a.cos() * r, cy + a.sin() * r), col));
    }
    let mut idx = Vec::new();
    for i in 0..n as u16 {
        idx.extend_from_slice(&[0, 1 + i, 2 + i]);
    }
    draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
}

/// Letters, ring and paddle: shadows first, then fills.
fn vector_body(xf: &Xf, rv: &Reveal, pulse: f32) {
    let sh = vec2(9.0, 11.0);
    for pass in 0..2 {
        let (off, fill) = if pass == 0 { (sh, Some(SHADOW)) } else { (Vec2::ZERO, None) };
        if rv.t > 0.0 {
            let d = drop(rv.t) + off;
            let a = clamp01(rv.t * 1.5);
            rect(xf, 0.0, 0.0, 262.0, 84.0, d, fill, a);
            rect(xf, 89.0, 0.0, 84.0, 300.0, d, fill, a);
        }
        if rv.k > 0.0 {
            let d = drop(rv.k) + off;
            let a = clamp01(rv.k * 1.5);
            rect(xf, 618.0, 0.0, 84.0, 300.0, d, fill, a);
            shape(xf, &[(702.0, 108.0), (818.0, 0.0), (934.0, 0.0), (702.0, 218.0)], d, fill, a);
            shape(xf, &[(756.0, 166.0), (836.0, 104.0), (948.0, 300.0), (832.0, 300.0)], d, fill, a);
        }
        if rv.i > 0.0 {
            let d = drop(rv.i) + off;
            rect(xf, 980.0, 0.0, 84.0, 300.0, d, fill, clamp01(rv.i * 1.5));
        }
        if rv.o > 0.0 {
            let sc = ease_out_back(rv.o) * (1.0 + pulse * 0.05);
            let spin = (1.0 - ease_out_cubic(rv.o)) * -3.0;
            ring(xf, O_C.x, O_C.y, 66.0, 150.0, sc, spin, off, fill, clamp01(rv.o * 2.0));
        }
        if rv.pad > 0.0 {
            let w = 600.0 * rv.pad;
            if let Some(f) = fill {
                rect(xf, 0.0, 342.0, w, 30.0, off, Some(f), 1.0);
            } else {
                // Gradient paddle: fuchsia -> white.
                let pts = [(0.0, 342.0), (w, 342.0), (w, 372.0), (0.0, 372.0)];
                let end = mix(FUCHSIA, WHITE, (w / 330.0).min(1.0));
                let cols = [FUCHSIA, end, end, FUCHSIA];
                let verts: Vec<Vertex> = pts.iter().zip(cols.iter()).map(|((x, y), c)| vtx(xf.p(*x, *y), *c)).collect();
                draw_mesh(&Mesh { vertices: verts, indices: vec![0, 1, 2, 0, 2, 3], texture: None });
            }
        }
    }
}

/// The ball inside the O, with its highlight.
fn vector_ball(xf: &Xf, rv: &Reveal, pulse: f32) {
    if rv.o > 0.0 {
        let r = BALL_R * rv.ball * (1.0 + pulse * 0.2);
        disc(xf, O_C.x, O_C.y, r, WHITE);
        disc(xf, 418.0, 138.0, r * 0.34, Color::new(1.0, 0.85, 0.96, 1.0));
    }
}

/// Mark without its glow: ring of radius `r` around `c`, white centre, paddle (`pa` = width 0..1).
fn vector_mark(c: Vec2, r: f32, pa: f32, time: f32) {
    let n = 48;
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    for i in 0..=n {
        let ang = time * 0.3 + i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(ang.cos(), ang.sin());
        for rr in [r * 0.44, r] {
            let p = c + d * rr;
            let g2 = ((d.x + d.y) * 0.25 + 0.5).clamp(0.0, 1.0);
            verts.push(vtx(p, mix(FUCHSIA, VIOLET, g2)));
        }
        if i < n {
            let k2 = (i * 2) as u16;
            idx.extend_from_slice(&[k2, k2 + 1, k2 + 3, k2, k2 + 3, k2 + 2]);
        }
    }
    draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
    draw::disc(c, r * 0.27, WHITE, 24);
    if pa > 0.0 {
        let w = r * 2.0 * pa;
        draw::skew(Rect::new(c.x - w / 2.0, c.y + r * 1.35, w, r * 0.22), r * 0.12, WHITE);
    }
}

/// The logo drawn from the vector recipe, as the game did before the art images (same
/// arguments as [`draw_logo`]). Export only: renders the art and checks it.
#[allow(clippy::too_many_arguments)]
pub fn draw_logo_vector(g: &Gfx, variant: usize, c: Vec2, s: f32, k: f32, time: f32, pulse: f32, acc: Color) {
    if variant % 2 == 1 {
        let a = ease_out_back(appear(k, 0.0, 0.4));
        let r = 60.0 * s * a * (1.0 + pulse * 0.05);
        g.additive(true);
        draw::glow_raw(g, c, r * 2.6, alpha(glow_color(acc), 0.35 * a));
        g.additive(false);
        vector_mark(c, r, ease_out_expo(appear(k, 0.3, 0.4)), time);
        return;
    }
    let xf = Xf { c, s: s * 0.78 };
    let rv = Reveal::at(k);
    g.additive(true);
    draw::glow_raw(g, xf.p(O_C.x, O_C.y), 260.0 * xf.s * (1.0 + pulse * 0.15), alpha(glow_color(acc), 0.32 * rv.o));
    g.additive(false);
    vector_body(&xf, &rv, pulse);
    vector_ball(&xf, &rv, pulse);
    if rv.sparkle > 0.0 {
        let p = xf.p(1150.0, 4.0);
        draw::sparkle(p, (34.0 + pulse * 10.0) * xf.s * rv.sparkle, time * 0.5, WHITE);
    }
}

/// Render one art image from the vector recipe (export). Needs a GL context: 4x MSAA at twice
/// the size, box-filtered down, un-premultiplied, colours bled into the transparent border so
/// mipmaps don't darken the edges.
pub fn render_sheet(sheet: &Sheet) -> Image {
    const SS: u32 = 2;
    let (w, h) = sheet.px_size();
    let (bw, bh) = (w * SS, h * SS);
    let rt = render_target_ex(bw, bh, RenderTargetParams { sample_count: 4, depth: false });
    set_camera(&Camera2D {
        target: vec2(bw as f32 / 2.0, bh as f32 / 2.0),
        zoom: vec2(2.0 / bw as f32, 2.0 / bh as f32),
        render_target: Some(rt.clone()),
        ..Default::default()
    });
    clear_background(Color::new(0.0, 0.0, 0.0, 0.0));
    gl_use_default_material();
    let px = sheet.scale * SS as f32;
    let rest = Reveal::at(1.0);
    if sheet.slanted {
        let xf = Xf { c: (vec2(500.0, 186.0) - sheet.min) * px, s: px };
        if sheet.file == BALL.file {
            vector_ball(&xf, &rest, 0.0);
        } else {
            vector_body(&xf, &rest, 0.0);
        }
    } else {
        vector_mark(-sheet.min * px, 60.0 * px, 1.0, 0.0);
    }
    unsafe { get_internal_gl().flush() };
    set_default_camera();
    let big = rt.texture.get_texture_data();

    // SSxSS box filter of premultiplied samples, then straight alpha.
    let mut out = vec![0u8; (w * h * 4) as usize];
    let mut alpha_mask = vec![false; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let i = (((y * SS + sy) * bw + x * SS + sx) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += big.bytes[i + c] as f32;
                    }
                }
            }
            let n = (SS * SS) as f32;
            let a = acc[3] / n;
            let o = ((y * w + x) * 4) as usize;
            if a > 0.0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
            out[o + 3] = a.round().clamp(0.0, 255.0) as u8;
            alpha_mask[(y * w + x) as usize] = out[o + 3] > 0;
        }
    }
    bleed(&mut out, &mut alpha_mask, w as usize, h as usize, 16);
    Image { bytes: out, width: w as u16, height: h as u16 }
}

/// Give fully transparent pixels the average colour of their coloured neighbours, `passes` px deep.
fn bleed(px: &mut [u8], filled: &mut [bool], w: usize, h: usize, passes: usize) {
    for _ in 0..passes {
        let snapshot = filled.to_vec();
        let mut any = false;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if snapshot[i] {
                    continue;
                }
                let mut acc = [0u32; 3];
                let mut n = 0;
                for (dx, dy) in [(-1i32, -1i32), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if snapshot[j] {
                        for c in 0..3 {
                            acc[c] += px[j * 4 + c] as u32;
                        }
                        n += 1;
                    }
                }
                if n > 0 {
                    for c in 0..3 {
                        px[i * 4 + c] = (acc[c] / n) as u8;
                    }
                    filled[i] = true;
                    any = true;
                }
            }
        }
        if !any {
            break;
        }
    }
}
