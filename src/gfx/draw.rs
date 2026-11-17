//! Immediate-mode drawing helpers in virtual coordinates.

use super::Gfx;
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum F {
    /// Kanit Black Italic
    Hero,
    /// Kanit ExtraBold Italic
    HeroB,
    /// Kanit SemiBold Italic
    Sub,
    Ui,
    UiSemi,
    UiBold,
    UiItalic,
    Mono,
    /// One of the display faces (index wraps).
    Disp(u8),
    Arabic,
    /// One of the gothic faces (gothic visualizer).
    Goth(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

fn font(g: &Gfx, f: F) -> &Font {
    match f {
        F::Hero => &g.fonts.hero,
        F::HeroB => &g.fonts.hero_b,
        F::Sub => &g.fonts.sub,
        F::Ui => &g.fonts.ui,
        F::UiSemi => &g.fonts.ui_semi,
        F::UiBold => &g.fonts.ui_bold,
        F::UiItalic => &g.fonts.ui_italic,
        F::Mono => &g.fonts.mono,
        F::Disp(i) => &g.fonts.display[i as usize % g.fonts.display.len()],
        F::Arabic => &g.fonts.arabic,
        F::Goth(i) => &g.fonts.gothic[i as usize % g.fonts.gothic.len()],
    }
}

/// Number of display faces.
pub fn display_count(g: &Gfx) -> usize {
    g.fonts.display.len()
}

/// Width of [`grade`]'s sprite drawn `h` tall.
pub fn grade_width(g: &Gfx, grade: &str, h: f32) -> f32 {
    g.tex_grades.iter().find(|(k, _)| *k == grade).map(|(_, t)| t.width() * h * 1.12 / t.height()).unwrap_or(h * 0.8)
}

/// A grade letter (SS, S, A, B, C, D, F) as its sprite, centred on `c`, `h` tall (virtual
/// units, the letter's cap height; the outline and shadow add a little). Unknown grades fall
/// back to text.
pub fn grade(g: &Gfx, grade: &str, c: Vec2, h: f32, a: f32) {
    if let Some((_, t)) = g.tex_grades.iter().find(|(k, _)| *k == grade) {
        let sz = vec2(t.width(), t.height());
        let k = h * 1.12 / sz.y;
        let d = sz * k;
        draw_texture_ex(t, c.x - d.x / 2.0, c.y - d.y / 2.0, Color::new(1.0, 1.0, 1.0, a), DrawTextureParams { dest_size: Some(d), ..Default::default() });
    } else {
        text(g, F::Hero, grade, c.x, c.y, h, Color::new(1.0, 1.0, 1.0, a), Align::Center);
    }
}

/// Text centred on (x, y), rotated by `rot` radians (for tilted lyric words).
pub fn text_rot(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, rot: f32, color: Color) {
    if s.is_empty() || color.a <= 0.003 {
        return;
    }
    let (fs, sc) = px_size_coarse(g, size);
    let fnt = font(g, f);
    let w = measure_text(s, Some(fnt), fs, sc).width;
    let (sn, cs) = rot.sin_cos();
    // Rotate the baseline-left anchor around the centre.
    let ox = -w / 2.0;
    let oy = size * 0.36;
    let px = x + ox * cs - oy * sn;
    let py = y + ox * sn + oy * cs;
    draw_text_ex(s, px, py, TextParams { font: Some(fnt), font_size: fs, font_scale: sc, color, rotation: rot, ..Default::default() });
}

/// Glyphs are rasterized at a fixed ladder of pixel sizes (8% steps) and scaled to the
/// exact size: animated text (popups, countdowns, title cards) would otherwise rasterize a
/// new glyph set every frame, growing the font atlas (stutters + garbled frames on rebuild).
fn px_size(g: &Gfx, size: f32) -> (u16, f32) {
    let want = (size * g.scale).clamp(4.0, 400.0);
    let fs = if want <= 10.0 {
        want.round()
    } else {
        let step = (want / 10.0).ln() / 1.08f32.ln();
        (10.0 * 1.08f32.powf(step.ceil())).round()
    };
    let fs = fs.clamp(4.0, 420.0) as u16;
    (fs, size / fs as f32)
}

/// Raster sizes for the display/Arabic faces and for flying (perspective-scaled) text:
/// a handful of fixed sizes, scaled smoothly on the GPU. Text that changes size every
/// frame would otherwise rasterize new glyphs (and re-upload a font atlas) every frame.
const COARSE: [f32; 6] = [18.0, 32.0, 56.0, 96.0, 150.0, 220.0];

/// Glyph warm-up for flying text: rasterize `chars` of `f` at raster size number `k`
/// (0..COARSE_N) — or, for k == COARSE_N, upload the font's atlas now. Done ahead of time so a
/// new word never stalls a frame rasterizing glyphs and re-uploading the whole atlas.
pub const COARSE_N: usize = COARSE.len();
pub fn warm(g: &Gfx, f: F, chars: &[char], k: usize) {
    let fnt = font(g, f);
    if k < COARSE_N {
        fnt.populate_font_cache(chars, COARSE[k] as u16);
    } else if let Some(c) = chars.first() {
        // Any draw with the font flushes its dirty atlas to the GPU.
        draw_text_ex(&c.to_string(), -4000.0, -4000.0, TextParams { font: Some(fnt), font_size: COARSE[0] as u16, color: Color::new(0.0, 0.0, 0.0, 0.0), ..Default::default() });
    }
}

fn px_size_coarse(g: &Gfx, size: f32) -> (u16, f32) {
    let want = size * g.scale;
    let fs = COARSE.iter().copied().find(|c| *c >= want * 0.85).unwrap_or(COARSE[COARSE.len() - 1]);
    (fs as u16, size / fs)
}

fn px_size_for(g: &Gfx, f: F, size: f32) -> (u16, f32) {
    if matches!(f, F::Disp(_) | F::Arabic | F::Goth(_)) {
        px_size_coarse(g, size)
    } else {
        px_size(g, size)
    }
}

/// Width of `s` at `size` (virtual units) with extra `tracking` (em) between letters.
pub fn measure(g: &Gfx, f: F, s: &str, size: f32, tracking: f32) -> f32 {
    let (fs, sc) = px_size_for(g, f, size);
    if tracking == 0.0 {
        return measure_text(s, Some(font(g, f)), fs, sc).width;
    }
    let n = s.chars().count();
    let mut w = 0.0;
    let mut buf = [0u8; 4];
    for ch in s.chars() {
        w += measure_text(ch.encode_utf8(&mut buf), Some(font(g, f)), fs, sc).width;
    }
    w + tracking * size * (n.saturating_sub(1)) as f32
}

/// Draw text with its cap-height vertically centred on `y`.
pub fn text(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, color: Color, align: Align) {
    text_t(g, f, s, x, y, size, 0.0, color, align);
}

/// Text with letter-spacing (`tracking` in em).
#[allow(clippy::too_many_arguments)]
pub fn text_t(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, color: Color, align: Align) {
    if s.is_empty() || color.a <= 0.003 {
        return;
    }
    let (fs, sc) = px_size_for(g, f, size);
    let fnt = font(g, f);
    let w = measure(g, f, s, size, tracking);
    let mut cx = match align {
        Align::Left => x,
        Align::Center => x - w / 2.0,
        Align::Right => x - w,
    };
    let baseline = y + size * 0.36;
    let params = TextParams { font: Some(fnt), font_size: fs, font_scale: sc, color, ..Default::default() };
    if tracking == 0.0 {
        draw_text_ex(s, cx, baseline, params);
        return;
    }
    let mut buf = [0u8; 4];
    for ch in s.chars() {
        let cs: &str = ch.encode_utf8(&mut buf);
        draw_text_ex(cs, cx, baseline, params.clone());
        cx += measure_text(cs, Some(fnt), fs, sc).width + tracking * size;
    }
}

/// Text with a soft glow halo (drawn twice, offset copies at low alpha).
#[allow(clippy::too_many_arguments)]
pub fn text_glow(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, color: Color, align: Align) {
    let halo = Color { a: color.a * 0.18, ..color };
    let o = size * 0.035;
    for (dx, dy) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o)] {
        text_t(g, f, s, x + dx, y + dy, size, tracking, halo, align);
    }
    text_t(g, f, s, x, y, size, tracking, color, align);
}

/// Filled text with a solid outline (stroke drawn as 8 offset copies).
#[allow(clippy::too_many_arguments)]
pub fn text_stroke(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, fill: Color, stroke: Color, width: f32, align: Align) {
    for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        text_t(g, f, s, x + dx * width * 0.8, y + dy * width * 0.8, size, tracking, stroke, align);
    }
    text_t(g, f, s, x, y, size, tracking, fill, align);
}

/// Text filled with a vertical gradient (top -> bottom). `rainbow` > 0 adds a hue sweep.
#[allow(clippy::too_many_arguments)]
pub fn text_grad(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, top: Color, bottom: Color, rainbow: f32, align: Align) {
    let w = measure(g, f, s, size, tracking);
    let x0 = match align {
        Align::Left => x,
        Align::Center => x - w / 2.0,
        Align::Right => x - w,
    };
    let m = &g.mat_text_grad;
    gl_use_material(m);
    m.set_uniform("c_top", vec4(top.r, top.g, top.b, top.a));
    m.set_uniform("c_bot", vec4(bottom.r, bottom.g, bottom.b, bottom.a));
    m.set_uniform("yrange", vec2(g.frag_y(y - size * 0.42), g.frag_y(y + size * 0.42)));
    m.set_uniform("xrange", vec2(g.frag_x(x0), g.frag_x(x0 + w)));
    m.set_uniform("rainbow", rainbow);
    text_t(g, f, s, x, y, size, tracking, WHITE, align);
    gl_use_default_material();
}

/// Gradient text with an outline - the signature judgement / title look.
#[allow(clippy::too_many_arguments)]
pub fn text_fancy(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, top: Color, bottom: Color, stroke: Color, rainbow: f32, align: Align) {
    let w = (size * 0.06).max(1.5);
    for (dx, dy) in [(-0.8f32, -0.5f32), (0.8, -0.5), (0.8, 1.3), (-0.8, 1.3)] {
        text_t(g, f, s, x + dx * w, y + dy * w, size, tracking, stroke, align);
    }
    text_grad(g, f, s, x, y, size, tracking, top, bottom, rainbow, align);
}

/// Truncate with an ellipsis to fit `max_w`.
pub fn fit(g: &Gfx, f: F, s: &str, size: f32, tracking: f32, max_w: f32) -> String {
    if measure(g, f, s, size, tracking) <= max_w {
        return s.to_string();
    }
    let mut chars: Vec<char> = s.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let t: String = chars.iter().collect::<String>() + "…";
        if measure(g, f, &t, size, tracking) <= max_w {
            return t;
        }
    }
    String::new()
}

// ---------------------------------------------------------------- glows

/// Soft additive glow sprite. Caller must have additive mode enabled.
pub fn glow_raw(g: &Gfx, pos: Vec2, radius: f32, color: Color) {
    if color.a <= 0.003 || radius <= 0.0 {
        return;
    }
    draw_texture_ex(
        &g.tex_glow,
        pos.x - radius,
        pos.y - radius,
        color,
        DrawTextureParams { dest_size: Some(vec2(radius * 2.0, radius * 2.0)), ..Default::default() },
    );
}

/// Stretched glow (ellipse).
pub fn glow_ellipse_raw(g: &Gfx, pos: Vec2, rx: f32, ry: f32, color: Color) {
    if color.a <= 0.003 {
        return;
    }
    draw_texture_ex(
        &g.tex_glow,
        pos.x - rx,
        pos.y - ry,
        color,
        DrawTextureParams { dest_size: Some(vec2(rx * 2.0, ry * 2.0)), ..Default::default() },
    );
}

pub fn glow(g: &Gfx, pos: Vec2, radius: f32, color: Color) {
    g.additive(true);
    glow_raw(g, pos, radius, color);
    g.additive(false);
}

// ---------------------------------------------------------------- meshes

fn v(p: Vec2, c: Color) -> Vertex {
    Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, c)
}

/// Convex polygon fill (triangle fan).
pub fn poly(points: &[Vec2], color: Color) {
    if points.len() < 3 || color.a <= 0.003 {
        return;
    }
    let vertices: Vec<Vertex> = points.iter().map(|p| v(*p, color)).collect();
    let mut indices = Vec::with_capacity((points.len() - 2) * 3);
    for i in 1..points.len() as u16 - 1 {
        indices.extend_from_slice(&[0, i, i + 1]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

/// Quad with per-corner colors (p0..p3 clockwise).
pub fn quad(p: [Vec2; 4], c: [Color; 4]) {
    let vertices = vec![v(p[0], c[0]), v(p[1], c[1]), v(p[2], c[2]), v(p[3], c[3])];
    draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: None });
}

pub fn grad_v(r: Rect, top: Color, bottom: Color) {
    quad(
        [vec2(r.x, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h), vec2(r.x, r.y + r.h)],
        [top, top, bottom, bottom],
    );
}

pub fn grad_h(r: Rect, left: Color, right: Color) {
    quad(
        [vec2(r.x, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h), vec2(r.x, r.y + r.h)],
        [left, right, right, left],
    );
}

/// Thick polyline as a closed or open outline.
pub fn outline(points: &[Vec2], thick: f32, color: Color, closed: bool) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let a = points[i];
        let b = points[(i + 1) % n];
        draw_line(a.x, a.y, b.x, b.y, thick, color);
    }
}

pub fn ring(c: Vec2, r: f32, thick: f32, color: Color, segs: usize) {
    arc(c, r, thick, 0.0, std::f32::consts::TAU, color, segs);
}

#[allow(clippy::too_many_arguments)]
pub fn arc(c: Vec2, r: f32, thick: f32, a0: f32, a1: f32, color: Color, segs: usize) {
    if color.a <= 0.003 || r <= 0.0 {
        return;
    }
    let segs = segs.max(3);
    let mut vertices = Vec::with_capacity((segs + 1) * 2);
    let mut indices = Vec::with_capacity(segs * 6);
    let (ri, ro) = ((r - thick / 2.0).max(0.0), r + thick / 2.0);
    for i in 0..=segs {
        let a = a0 + (a1 - a0) * i as f32 / segs as f32;
        let d = vec2(a.cos(), a.sin());
        vertices.push(v(c + d * ri, color));
        vertices.push(v(c + d * ro, color));
        if i < segs {
            let k = (i * 2) as u16;
            indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

pub fn disc(c: Vec2, r: f32, color: Color, segs: usize) {
    if color.a <= 0.003 || r <= 0.0 {
        return;
    }
    let pts: Vec<Vec2> = (0..segs.max(3))
        .map(|i| {
            let a = i as f32 / segs as f32 * std::f32::consts::TAU;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    poly(&pts, color);
}

/// Many filled circles in one mesh (halftone fields).
pub fn discs(items: &[(Vec2, f32, Color)], segs: usize) {
    let segs = segs.max(3);
    let mut vertices: Vec<Vertex> = Vec::with_capacity(items.len() * (segs + 1));
    let mut indices: Vec<u16> = Vec::with_capacity(items.len() * segs * 3);
    let ring: Vec<Vec2> = (0..segs).map(|i| Vec2::from_angle(i as f32 / segs as f32 * std::f32::consts::TAU)).collect();
    for (c, r, col) in items {
        // macroquad's batch holds 10 000 vertices / 5 000 indices per draw call.
        if vertices.len() + segs + 1 > 9_800 || indices.len() + segs * 3 > 4_900 {
            draw_mesh(&Mesh { vertices: std::mem::take(&mut vertices), indices: std::mem::take(&mut indices), texture: None });
        }
        let base = vertices.len() as u16;
        vertices.push(v(*c, *col));
        for d in &ring {
            vertices.push(v(*c + *d * *r, *col));
        }
        for i in 0..segs as u16 {
            indices.extend_from_slice(&[base, base + 1 + i, base + 1 + (i + 1) % segs as u16]);
        }
    }
    if !indices.is_empty() {
        draw_mesh(&Mesh { vertices, indices, texture: None });
    }
}

/// Ribbon through `points` with per-point half widths and colors (trails).
pub fn ribbon(points: &[Vec2], half_widths: &[f32], colors: &[Color]) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let mut vertices = Vec::with_capacity(n * 2);
    let mut indices = Vec::with_capacity((n - 1) * 6);
    for i in 0..n {
        let dir = if i + 1 < n { points[i + 1] - points[i] } else { points[i] - points[i - 1] };
        let nrm = vec2(-dir.y, dir.x).normalize_or_zero() * half_widths[i];
        vertices.push(v(points[i] + nrm, colors[i]));
        vertices.push(v(points[i] - nrm, colors[i]));
        if i + 1 < n {
            let k = (i * 2) as u16;
            indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

// ---------------------------------------------------------------- UI shapes

/// Rectangle with the top-left and bottom-right corners cut.
pub fn chamfer_pts(r: Rect, cut: f32) -> [Vec2; 6] {
    let c = cut.min(r.w / 2.0).min(r.h / 2.0);
    [
        vec2(r.x + c, r.y),
        vec2(r.x + r.w, r.y),
        vec2(r.x + r.w, r.y + r.h - c),
        vec2(r.x + r.w - c, r.y + r.h),
        vec2(r.x, r.y + r.h),
        vec2(r.x, r.y + c),
    ]
}

pub fn chamfer(r: Rect, cut: f32, fill: Color) {
    poly(&chamfer_pts(r, cut), fill);
}

pub fn chamfer_line(r: Rect, cut: f32, thick: f32, color: Color) {
    outline(&chamfer_pts(r, cut), thick, color, true);
}

/// Parallelogram leaning right by `skew` (horizontal offset of the top edge).
pub fn skew_pts(r: Rect, skew: f32) -> [Vec2; 4] {
    [
        vec2(r.x + skew, r.y),
        vec2(r.x + r.w + skew, r.y),
        vec2(r.x + r.w, r.y + r.h),
        vec2(r.x, r.y + r.h),
    ]
}

pub fn skew(r: Rect, sk: f32, fill: Color) {
    poly(&skew_pts(r, sk), fill);
}

pub fn skew_grad(r: Rect, sk: f32, left: Color, right: Color) {
    let p = skew_pts(r, sk);
    quad(p, [left, right, right, left]);
}

pub fn skew_line(r: Rect, sk: f32, thick: f32, color: Color) {
    outline(&skew_pts(r, sk), thick, color, true);
}

/// Corner brackets around a rect (HUD-style focus marker).
pub fn brackets(r: Rect, len: f32, thick: f32, color: Color) {
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    for (cx, cy, sx, sy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x1, y1, -1.0, -1.0), (x0, y1, 1.0, -1.0)] {
        draw_line(cx, cy, cx + len * sx, cy, thick, color);
        draw_line(cx, cy, cx, cy + len * sy, thick, color);
    }
}

/// Small diamond.
pub fn diamond(c: Vec2, r: f32, color: Color) {
    poly(&[vec2(c.x, c.y - r), vec2(c.x + r, c.y), vec2(c.x, c.y + r), vec2(c.x - r, c.y)], color);
}

pub fn diamond_line(c: Vec2, r: f32, thick: f32, color: Color) {
    outline(&[vec2(c.x, c.y - r), vec2(c.x + r, c.y), vec2(c.x, c.y + r), vec2(c.x - r, c.y)], thick, color, true);
}

/// Dashed horizontal tick ruler used as decoration.
pub fn ticks(x: f32, y: f32, w: f32, n: usize, h: f32, color: Color) {
    for i in 0..=n {
        let xx = x + w * i as f32 / n as f32;
        let hh = if i % 5 == 0 { h } else { h * 0.45 };
        draw_line(xx, y, xx, y + hh, 1.5, color);
    }
}

/// Four-point sparkle star.
pub fn sparkle(c: Vec2, r: f32, rot: f32, color: Color) {
    if color.a <= 0.003 || r <= 0.0 {
        return;
    }
    let thin = r * 0.22;
    let mut pts = Vec::with_capacity(8);
    for i in 0..8 {
        let a = rot + i as f32 * std::f32::consts::FRAC_PI_4;
        let rr = if i % 2 == 0 { r } else { thin };
        pts.push(c + vec2(a.cos(), a.sin()) * rr);
    }
    // Star is concave: fan from the centre.
    let mut vertices = vec![v(c, color)];
    vertices.extend(pts.iter().map(|p| v(*p, color)));
    let mut indices = Vec::with_capacity(24);
    for i in 0..8u16 {
        indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % 8]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

/// 45-degree hatch lines clipped to a rect.
pub fn hatch(r: Rect, spacing: f32, thick: f32, color: Color) {
    if color.a <= 0.003 {
        return;
    }
    // Lines x - y = k
    let mut k = r.x - (r.y + r.h);
    let kmax = r.x + r.w - r.y;
    while k <= kmax {
        // Intersections of x = y + k with the rect.
        let y0 = (r.x - k).max(r.y);
        let y1 = (r.x + r.w - k).min(r.y + r.h);
        if y1 > y0 {
            draw_line(y0 + k, y0, y1 + k, y1, thick, color);
        }
        k += spacing;
    }
}

/// Rounded-corner key cap outline with label (ESC, ENTER...).
/// The controller buttons for a keycap's key while a controller is in use (else none).
fn pad_glyphs(label: &str) -> Vec<crate::prompts::Glyph> {
    if crate::prompts::active() {
        crate::prompts::for_keys(label)
    } else {
        Vec::new()
    }
}

/// Width of [`keycap`] for `label` at text size `size`.
pub fn keycap_width(g: &Gfx, label: &str, size: f32) -> f32 {
    let pad = pad_glyphs(label);
    if !pad.is_empty() {
        return crate::prompts::width_all(&pad, size);
    }
    if crate::prompts::key_sprite(label).is_some() {
        size * 1.75
    } else {
        measure(g, F::UiBold, label, size, 0.04) + size * 1.1
    }
}

/// A key: Kenney's key glyph (Input Prompts, CC0) tinted `color`, or for long labels with no
/// readable glyph (PGUP …) a drawn keycap. Left edge at `x`, centred on `y`; returns the width.
pub fn keycap(g: &Gfx, x: f32, y: f32, label: &str, size: f32, color: Color) -> f32 {
    // With a controller in hand: its button instead (keys it has no button for stay keys).
    let pad = pad_glyphs(label);
    if !pad.is_empty() {
        return crate::prompts::draw_all(g, &pad, x, y, size, color.a);
    }
    if let Some(w) = crate::prompts::key_sprite(label).and_then(|n| crate::prompts::draw_sprite(n, x, y, size * 1.75, color)) {
        return w;
    }
    let w = measure(g, F::UiBold, label, size, 0.04) + size * 1.1;
    let h = size * 1.7;
    let r = Rect::new(x, y - h / 2.0, w, h);
    chamfer(r, size * 0.3, Color { a: color.a * 0.12, ..color });
    chamfer_line(r, size * 0.3, 1.6, color);
    text_t(g, F::UiBold, label, x + w / 2.0, y, size, 0.04, color, Align::Center);
    w
}

/// Textured quad with per-corner tint (for soft-faded image backdrops).
/// Corners: top-left, top-right, bottom-right, bottom-left.
pub fn tex_quad(tex: &Texture2D, r: Rect, c: [Color; 4]) {
    let vertices = vec![
        Vertex::new(r.x, r.y, 0.0, 0.0, 0.0, c[0]),
        Vertex::new(r.x + r.w, r.y, 0.0, 1.0, 0.0, c[1]),
        Vertex::new(r.x + r.w, r.y + r.h, 0.0, 1.0, 1.0, c[2]),
        Vertex::new(r.x, r.y + r.h, 0.0, 0.0, 1.0, c[3]),
    ];
    draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(tex.clone()) });
}
