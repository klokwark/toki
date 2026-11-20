//! The balls' look: every kind's body (shading, rim light, its markings) as a sprite.
//!
//! [`paint`] is the recipe: it paints one kind on the CPU at any size, anti-aliased with signed
//! distances, straight alpha, colours bled into the transparent border (so mipmaps keep the
//! edges clean). `toki --render-balls [dir]` writes every kind at 512 px to
//! `assets/balls/<kind>.png`; the game embeds those files (`Gfx::tex_balls`) and draws its balls
//! from them with [`draw_ball`] (billboards scaled by depth), the motion trails, scene glows and
//! moment effects (prism split, comet flare, eclipse corona) live on top. UI draws them with
//! `draw::ball_icon`.
//!
//! Tintable kinds ([`tintable`]: tap, chain, slide, curve) are painted neutral grey and drawn
//! through [`SHADER`]: grey 0 is black, 0.5 the tint, 1 white, so their highlights stay white
//! whatever the colour. The others are painted in their own colours.

use super::Gfx;
use crate::chart::NoteKind;
use macroquad::prelude::*;
use std::f32::consts::{PI, TAU};

/// Side of the sprite files in pixels.
pub const SPRITE_PX: u32 = 512;

/// Every kind, in the order of [`FILES`] and `Gfx::tex_balls` (the order of [`NoteKind`]).
pub const KINDS: [NoteKind; 9] = [NoteKind::Tap, NoteKind::Smash, NoteKind::Chain, NoteKind::Spike, NoteKind::Slide, NoteKind::Curve, NoteKind::Prism, NoteKind::Comet, NoteKind::Eclipse];

/// The sprites as shipped (`toki --render-balls` makes them from [`paint`]).
pub const FILES: [(&str, &[u8]); 9] = [
    ("tap", include_bytes!("../../assets/balls/tap.png")),
    ("smash", include_bytes!("../../assets/balls/smash.png")),
    ("chain", include_bytes!("../../assets/balls/chain.png")),
    ("spike", include_bytes!("../../assets/balls/spike.png")),
    ("slide", include_bytes!("../../assets/balls/slide.png")),
    ("curve", include_bytes!("../../assets/balls/curve.png")),
    ("prism", include_bytes!("../../assets/balls/prism.png")),
    ("comet", include_bytes!("../../assets/balls/comet.png")),
    ("eclipse", include_bytes!("../../assets/balls/eclipse.png")),
];

/// Ball sprites in a colour (the vertex colour): grey 0 is black, 0.5 the colour, 1 white, so
/// shading darkens it and highlights stay white. Alpha: the sprite's times the colour's.
pub const SHADER: &str = r#"
void main() {
    vec4 s = texture2D(Texture, uv);
    vec3 lo = color.rgb * (2.0 * s.rgb);
    vec3 hi = mix(color.rgb, vec3(1.0), clamp(2.0 * s.rgb - 1.0, 0.0, 1.0));
    gl_FragColor = vec4(mix(lo, hi, step(vec3(0.5), s.rgb)), s.a * color.a);
}
"#;

/// Smash balls: hot pink (game.rs SMASH_COL); their body is a paler pink.
const SMASH: [f32; 3] = [1.0, 0.24, 0.52];
const SPIKE: [f32; 3] = [1.0, 0.16, 0.2];
const WHITE3: [f32; 3] = [1.0, 1.0, 1.0];

/// The smash body's colour: drawn as the tap sprite in this tint, so its highlight stays put
/// while the spikes turn.
fn smash_body() -> [f32; 3] {
    mix3(SMASH, WHITE3, 0.3)
}

/// Kinds drawn in the theme's colour (neutral sprites, see [`SHADER`]).
pub fn tintable(kind: NoteKind) -> bool {
    matches!(kind, NoteKind::Tap | NoteKind::Chain | NoteKind::Slide | NoteKind::Curve)
}

/// Half the sprite's side, in ball radii: a ball of radius r is drawn as a 2 r x extent square.
/// (Markings reach past the body; a chain is painted small, a droplet; a prism's glass is
/// 1.25 x the ball.)
pub fn extent(kind: NoteKind) -> f32 {
    let half = SPRITE_PX as f32 / 2.0;
    half / radius_px(kind, SPRITE_PX)
}

/// The ball's radius in a sprite `size` px wide.
fn radius_px(kind: NoteKind, size: u32) -> f32 {
    let k = size as f32 / 512.0;
    k * match kind {
        NoteKind::Tap | NoteKind::Slide | NoteKind::Curve => 236.0,
        NoteKind::Chain => 236.0 * 0.62,
        NoteKind::Smash => 256.0 / 1.97,
        NoteKind::Spike => 256.0 / 1.8,
        NoteKind::Prism => 236.0 / 1.25,
        NoteKind::Comet => 256.0 / 2.3,
        NoteKind::Eclipse => 256.0 / 1.95,
    }
}

/// How the game spins a kind's sprite for a ball's `spin` (radians; game.rs: time-driven). The
/// comet's star and the eclipse's flares turn with the live flare drawn over them.
fn turn(kind: NoteKind, spin: f32) -> f32 {
    match kind {
        NoteKind::Smash | NoteKind::Spike => spin,
        NoteKind::Comet => spin * 0.15,
        NoteKind::Eclipse => spin * 0.25,
        _ => 0.0,
    }
}

/// The body colour the game gives a tintable kind of ball colour `col`: the classic levels'
/// balls are paler, a themed level's (and the Studio's) stay closer to the colour.
pub fn body_tint(col: Color, themed: bool) -> Color {
    let k = if themed { 0.25 } else { 0.5 };
    Color::new(col.r + (1.0 - col.r) * k, col.g + (1.0 - col.g) * k, col.b + (1.0 - col.b) * k, col.a)
}

fn sprite(g: &Gfx, kind: NoteKind, c: Vec2, half: f32, color: Color, rotation: f32) {
    draw_texture_ex(&g.tex_balls[kind as usize], c.x - half, c.y - half, color, DrawTextureParams { dest_size: Some(vec2(half * 2.0, half * 2.0)), rotation, ..Default::default() });
}

/// One ball's body as the game draws it, centred on `center` with ball radius `radius`
/// (virtual units). `tint`: tintable kinds, the body colour ([`body_tint`] of the ball's
/// colour); the other kinds, a multiplier (WHITE: as painted). `tint.a` fades it. `spin` turns
/// the markings (smash and spike spikes, the comet's star, the eclipse's flares). Prisms and
/// comets are light: they are added to what is under them. Leaves the default material on.
pub fn draw_ball(g: &Gfx, kind: NoteKind, center: Vec2, radius: f32, tint: Color, spin: f32) {
    if tint.a <= 0.003 || radius <= 0.0 {
        return;
    }
    let half = radius * extent(kind);
    let rot = turn(kind, spin);
    match kind {
        _ if tintable(kind) => {
            gl_use_material(&g.mat_ball);
            sprite(g, kind, center, half, tint, 0.0);
        }
        NoteKind::Smash => {
            // The spikes turn; the body (the tap sprite in the smash pink) keeps its light.
            sprite(g, kind, center, half, tint, rot);
            gl_use_material(&g.mat_ball);
            let b = smash_body();
            sprite(g, NoteKind::Tap, center, radius * extent(NoteKind::Tap), Color::new(b[0] * tint.r, b[1] * tint.g, b[2] * tint.b, tint.a), 0.0);
        }
        NoteKind::Prism | NoteKind::Comet => {
            g.additive(true);
            sprite(g, kind, center, half, tint, rot);
        }
        _ => sprite(g, kind, center, half, tint, rot),
    }
    gl_use_default_material();
}

/// A ball for UI (icons, pickers, lists): the kind's sprite at rest filling a `size` x `size`
/// box centred on `center`. `tint`: tintable kinds, the ball colour (as the game names it, e.g.
/// the theme's accent; it gets the themed body mapping); others multiply (WHITE: as painted).
/// Plain alpha blending for every kind, so it reads on any background.
pub fn icon(g: &Gfx, kind: NoteKind, center: Vec2, size: f32, tint: Color) {
    if tint.a <= 0.003 || size <= 0.0 {
        return;
    }
    if tintable(kind) {
        gl_use_material(&g.mat_ball);
        sprite(g, kind, center, size / 2.0, body_tint(tint, true), 0.0);
        gl_use_default_material();
    } else {
        sprite(g, kind, center, size / 2.0, tint, 0.0);
    }
}

// ====================================================================== the recipe

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn scale3(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn clamp3(a: [f32; 3]) -> [f32; 3] {
    [a[0].clamp(0.0, 1.0), a[1].clamp(0.0, 1.0), a[2].clamp(0.0, 1.0)]
}

fn sat(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// One pixel being painted: straight-alpha colour.
#[derive(Clone, Copy)]
struct Px {
    c: [f32; 3],
    a: f32,
}

impl Px {
    /// Paint `col` over it with coverage / opacity `a`. A pixel nothing covers yet takes the
    /// colour anyway (the bleed that keeps mipmapped edges clean).
    fn over(&mut self, col: [f32; 3], a: f32) {
        let a = sat(a);
        let oa = a + self.a * (1.0 - a);
        if oa > 1e-6 {
            let k = self.a * (1.0 - a);
            for i in 0..3 {
                self.c[i] = (col[i] * a + self.c[i] * k) / oa;
            }
        } else {
            self.c = col;
        }
        self.a = oa;
    }

    /// Add light: `col` x `a` on top, kept as colour and opacity (alpha = the brightest channel).
    fn add(&mut self, col: [f32; 3], a: f32) {
        let pc = [self.c[0] * self.a + col[0] * a, self.c[1] * self.a + col[1] * a, self.c[2] * self.a + col[2] * a];
        let na = sat(self.a.max(pc[0].max(pc[1]).max(pc[2])));
        if na > 1e-6 {
            self.c = clamp3(scale3(pc, 1.0 / na));
        }
        self.a = na;
    }
}

/// Coverage of a shape at signed distance `d` (ball radii) for a ball `r_px` pixels wide: a
/// one-pixel ramp across the edge.
fn cov(d: f32, r_px: f32) -> f32 {
    sat(0.5 - d * r_px)
}

/// The light: up and left, toward the viewer (as gfx::sphere_image).
fn light() -> Vec3 {
    vec3(-0.45, -0.6, 0.66).normalize()
}

/// Lambert term, specular term, rim (1 - facing) and distance from the centre at (x, y).
fn sphere_terms(x: f32, y: f32) -> (f32, f32, f32, f32) {
    let r2 = x * x + y * y;
    let n = vec3(x, y, sat(1.0 - r2).sqrt());
    let l = light();
    let h = (l + vec3(0.0, 0.0, 1.0)).normalize();
    (sat(n.dot(l)), sat(n.dot(h)), 1.0 - n.z, r2.sqrt())
}

/// The neutral glossy ball: grey shading (0.5 = the tint), rim light, soft and sharp
/// specular, a cartoon highlight up left. Returns (grey, coverage).
fn sphere_grey(x: f32, y: f32, r_px: f32) -> (f32, f32) {
    let (diff, spec, rim, r) = sphere_terms(x, y);
    // Bright, gently shaded (the balls are lights in a neon world): the shadow side keeps
    // ~70 % of the colour.
    let v = sat(0.72 + 0.36 * diff + 0.2 * rim.powf(2.2)) * 0.5;
    let hs = spec.powf(30.0) * 0.72 + spec.powf(160.0) * 0.6;
    let hd = ((x + 0.34) * (x + 0.34) + (y + 0.4) * (y + 0.4)).sqrt() - 0.2;
    let hc = sat(0.5 - hd * r_px * 0.5) * 0.5;
    let rim_light = sat((r - 0.8) / 0.2).powi(2) * 0.35 * (1.0 - (x * 0.4 + y * 0.6 + 0.3)).clamp(0.2, 1.0);
    (sat(v + 0.5 * sat(hs + hc + rim_light)), cov(r - 1.0, r_px))
}

/// The tint mapping of [`SHADER`], for painting tinted parts into a sprite.
fn colorize(g: f32, t: [f32; 3]) -> [f32; 3] {
    if g < 0.5 {
        scale3(t, 2.0 * g)
    } else {
        mix3(t, WHITE3, 2.0 * g - 1.0)
    }
}

fn dot2(a: Vec2, b: Vec2) -> f32 {
    a.x * b.x + a.y * b.y
}

/// Signed distance to a triangle (negative inside).
fn tri_sdf(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> f32 {
    let (e0, e1, e2) = (b - a, c - b, a - c);
    let (v0, v1, v2) = (p - a, p - b, p - c);
    let seg = |v: Vec2, e: Vec2| {
        let q = v - e * sat(dot2(v, e) / dot2(e, e));
        dot2(q, q)
    };
    let s = (e0.x * e2.y - e0.y * e2.x).signum();
    let side = |v: Vec2, e: Vec2| s * (v.x * e.y - v.y * e.x);
    let d = seg(v0, e0).min(seg(v1, e1)).min(seg(v2, e2));
    let sd = side(v0, e0).min(side(v1, e1)).min(side(v2, e2));
    -d.sqrt() * if sd > 0.0 { 1.0 } else if sd < 0.0 { -1.0 } else { 0.0 }
}

/// A spike as a two-faceted pyramid: base at `base` radii (half width `half_w`), tip at `tip`,
/// pointing at angle `ang`; the facet facing the light lighter, the other darker.
#[allow(clippy::too_many_arguments)]
fn facet_spike(px: &mut Px, p: Vec2, r_px: f32, ang: f32, base: f32, half_w: f32, tip: f32, col: [f32; 3], light_k: f32, dark_k: f32) {
    let d = vec2(ang.cos(), ang.sin());
    let nrm = vec2(-d.y, d.x);
    let (a, b, c, m) = (d * base + nrm * half_w, d * base - nrm * half_w, d * tip, d * base);
    let l = light();
    let lxy = (l.x * l.x + l.y * l.y).sqrt();
    for (p0, p1, sgn) in [(a, m, 1.0f32), (m, b, -1.0)] {
        let sd = tri_sdf(p, p0, p1, c);
        let lean = sgn * (nrm.x * l.x + nrm.y * l.y) / lxy;
        let k = 0.5 + 0.5 * lean;
        let face = mix3(scale3(col, 1.0 - dark_k), mix3(col, WHITE3, light_k), k);
        let t = sat((dot2(p, d) - base) / (tip - base));
        px.over(clamp3(scale3(face, 0.92 + 0.12 * t)), cov(sd - 0.004, r_px));
    }
}

fn disc_sdf(p: Vec2, c: Vec2, r: f32) -> f32 {
    (p - c).length() - r
}

/// Soft falloff from `r0` (1) to `r1` (0).
fn falloff(r: f32, r0: f32, r1: f32, power: f32) -> f32 {
    sat((r1 - r) / (r1 - r0)).powf(power)
}

/// One pixel of a kind's sprite; `p` in ball radii from the centre (y down), `r_px` the ball's
/// radius in pixels.
fn paint_px(kind: NoteKind, p: Vec2, r_px: f32) -> Px {
    let (x, y) = (p.x, p.y);
    let r = p.length();
    match kind {
        NoteKind::Tap | NoteKind::Slide | NoteKind::Curve | NoteKind::Chain => {
            let mut px = Px { c: [0.5; 3], a: 0.0 };
            let (g, a) = sphere_grey(x, y, r_px);
            px.over([g; 3], a);
            px
        }
        NoteKind::Smash => {
            let mut px = Px { c: SMASH, a: 0.0 };
            for k in 0..6 {
                facet_spike(&mut px, p, r_px, k as f32 * TAU / 6.0 - PI / 2.0, 1.0, 0.32, 1.9, mix3(SMASH, WHITE3, 0.15), 0.42, 0.14);
            }
            let (g, a) = sphere_grey(x, y, r_px);
            px.over(colorize(g, smash_body()), a);
            px
        }
        NoteKind::Spike => {
            let mut px = Px { c: SPIKE, a: 0.0 };
            let (diff, spec, rim, _) = sphere_terms(x, y);
            let body = [0x22 as f32 / 255.0, 0x06 as f32 / 255.0, 0x0c as f32 / 255.0];
            let glint = [0.5 * 0.6, 0.05 * 0.6, 0.08 * 0.6];
            let s = spec.powf(40.0) * 0.35;
            let rr = rim.powi(3);
            let shade = [0usize, 1, 2].map(|i| body[i] * (0.7 + 0.6 * diff) + s + rr * glint[i]);
            px.over(clamp3(shade), cov(r - 1.0, r_px));
            for k in 0..8 {
                facet_spike(&mut px, p, r_px, k as f32 * TAU / 8.0 - PI / 2.0, 0.8, 0.35, 1.75, SPIKE, 0.2, 0.22);
            }
            // The glowing core and its glint.
            px.over(mix3(SPIKE, WHITE3, (0.35 - r / 0.36 * 0.35).clamp(0.0, 0.35)), cov(r - 0.36, r_px));
            px.over(WHITE3, cov(disc_sdf(p, vec2(-0.1, -0.12), 0.09), r_px) * 0.8);
            px
        }
        NoteKind::Prism => {
            // Painted in glass radii (the glass is 1.25 x the ball).
            let (p, r_px) = (p / 1.25, r_px * 1.25);
            let (x, y) = (p.x, p.y);
            let r = p.length();
            let mut px = Px { c: [0.75, 0.9, 1.0], a: 0.0 };
            let inside = cov(r - 1.0, r_px);
            // Faint glass with a fresnel edge.
            px.add([0.75, 0.9, 1.0], inside * (0.07 + 0.25 * sat(r).powi(4)));
            // The spectrum along the lower right rim: it is a prism.
            let h6 = (y.atan2(x) / TAU + 0.1).rem_euclid(1.0) * 6.0;
            let rgb = [sat((h6 - 3.0).abs() - 1.0), sat(2.0 - (h6 - 2.0).abs()), sat(2.0 - (h6 - 4.0).abs())];
            let band = sat(1.0 - (r - 0.9).abs() / 0.08) * sat((x * 0.6 + y * 0.8 + 0.1) / 0.9);
            px.add([0usize, 1, 2].map(|i| rgb[i] * 0.9 + 0.1), band * 0.6 * inside);
            // Rim, the window reflection's arcs, two highlights.
            px.add(WHITE3, cov((r - 0.985).abs() - 0.03, r_px) * 0.8);
            let a = y.atan2(x).rem_euclid(TAU);
            px.add(WHITE3, cov((r - 0.86).abs() - 0.055, r_px) * sat(1.0 - (a - 4.12).abs() / 0.62).powf(0.6) * 0.85);
            px.add([0.6, 0.9, 1.0], cov((r - 0.8).abs() - 0.03, r_px) * sat(1.0 - (a - 0.8).abs() / 0.5).powf(0.6) * 0.55);
            px.add(WHITE3, cov(disc_sdf(p, vec2(-0.36, -0.42), 0.17), r_px) * 0.95);
            px.add(WHITE3, cov(disc_sdf(p, vec2(0.3, 0.38), 0.07), r_px) * 0.6);
            px
        }
        NoteKind::Comet => {
            let core_col = [1.0, 0xd8 as f32 / 255.0, 0x90 as f32 / 255.0];
            let glow_col = [1.0, 0.62, 0.22];
            let mut px = Px { c: glow_col, a: 0.0 };
            px.add(glow_col, falloff(r, 0.9, 1.9, 2.2) * 0.75);
            px.add(core_col, falloff(r, 0.8, 1.45, 1.6) * 0.9);
            // The four-point star (the live flare turns with it).
            let ray = |u: f32, v: f32| {
                let k = sat(1.0 - u / 2.25);
                sat(1.0 - v / (0.11 * k + 1e-6)) * k
            };
            let (ax, ay) = (x.abs(), y.abs());
            px.add(WHITE3, ray(ax, ay).max(ray(ay, ax)) * 0.9);
            // White-hot core.
            px.over(mix3(mix3(core_col, WHITE3, 0.6), WHITE3, sat(1.0 - r) * 0.8), cov(r - 1.0, r_px));
            px
        }
        NoteKind::Eclipse => {
            let corona = [1.0, 0.93, 0.76];
            let mut px = Px { c: corona, a: 0.0 };
            px.add(corona, falloff(r, 0.95, 1.9, 2.5) * 0.85);
            px.add(WHITE3, falloff(r, 0.95, 1.35, 1.8) * 0.95);
            // Six flares (the live ones turn with them).
            for k in 0..6 {
                let a = k as f32 * TAU / 6.0;
                let d = vec2(a.cos(), a.sin());
                let (u, v) = (dot2(p, d), dot2(p, vec2(-d.y, d.x)).abs());
                let len = 1.85;
                let k_len = sat((len - u) / (len - 1.0));
                let w = 0.16 * k_len;
                if u > 0.9 {
                    px.add(corona, sat(1.0 - v / (w + 1e-6)) * k_len * 0.8);
                }
            }
            // The black disc, a faint limb sheen.
            let (_, spec, rim, _) = sphere_terms(x, y);
            let body = [4.0 / 255.0, 2.0 / 255.0, 8.0 / 255.0];
            let sheen = [0.10, 0.08, 0.06];
            let s = spec.powf(60.0) * 0.05;
            let rr = rim.powi(4);
            px.over(clamp3([0usize, 1, 2].map(|i| body[i] + rr * sheen[i] + s)), cov(r - 0.97, r_px));
            px
        }
    }
}

/// Paint one kind's sprite, `size` x `size` px, straight-alpha RGBA.
pub fn paint(kind: NoteKind, size: u32) -> Image {
    let r_px = radius_px(kind, size);
    let mut bytes = Vec::with_capacity((size * size * 4) as usize);
    let c = size as f32 / 2.0;
    let q = |v: f32| (sat(v) * 255.0 + 0.5) as u8;
    for j in 0..size {
        for i in 0..size {
            let p = vec2((i as f32 + 0.5 - c) / r_px, (j as f32 + 0.5 - c) / r_px);
            let px = paint_px(kind, p, r_px);
            bytes.extend_from_slice(&[q(px.c[0]), q(px.c[1]), q(px.c[2]), q(px.a)]);
        }
    }
    Image { bytes, width: size as u16, height: size as u16 }
}

fn encode_png(img: &Image) -> Vec<u8> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Best, FilterType::Adaptive)
        .write_image(&img.bytes, img.width as u32, img.height as u32, image::ColorType::Rgba8)
        .expect("png encode");
    out
}

/// `toki --render-balls [dir]`: paint every kind at [`SPRITE_PX`] into `dir/<kind>.png`
/// (normally assets/balls, where the build embeds them from). Needs no window.
pub fn export(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    println!("Rendering the ball sprites ({SPRITE_PX} px) into {}", dir.display());
    for (kind, (name, embedded)) in KINDS.iter().zip(FILES) {
        let img = paint(*kind, SPRITE_PX);
        let bytes = encode_png(&img);
        let back = Image::from_file_with_format(&bytes, Some(ImageFormat::Png)).expect("png decode");
        assert!(back.bytes == img.bytes, "{name}.png does not decode to the painted pixels");
        let path = dir.join(format!("{name}.png"));
        std::fs::write(&path, &bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let state = if bytes == embedded { "same as the embedded file" } else { "CHANGED - rebuild to embed it" };
        let look = if tintable(*kind) { "neutral, tinted in game" } else { "in its colours" };
        println!("  {:<28} {:>7.1} KB  {:<24} {state}", path.display().to_string(), bytes.len() as f64 / 1024.0, look);
    }
    println!("Done. Rebuild (cargo build) so the game embeds any changed file.");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// assets/balls/*.png are what the recipe paints (±2 for other platforms' float maths).
    #[test]
    fn shipped_sprites_match_the_recipe() {
        for (kind, (name, bytes)) in KINDS.iter().zip(FILES) {
            let file = Image::from_file_with_format(bytes, Some(ImageFormat::Png)).unwrap();
            let made = paint(*kind, SPRITE_PX);
            assert_eq!((file.width, file.height), (made.width, made.height), "{name} size");
            let diff = file.bytes.iter().zip(&made.bytes).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            assert!(diff <= 2, "{name}.png differs from its recipe by {diff}: re-run toki --render-balls");
        }
    }

    #[test]
    fn sprites_fit_and_tintable_ones_are_neutral() {
        for kind in KINDS {
            let img = paint(kind, 128);
            let px = |i: u32, j: u32| {
                let k = ((j * 128 + i) * 4) as usize;
                [img.bytes[k], img.bytes[k + 1], img.bytes[k + 2], img.bytes[k + 3]]
            };
            // Nothing touches the border; the centre is solid (comets and prisms are light).
            for t in 0..128 {
                for p in [px(t, 0), px(0, t), px(t, 127), px(127, t)] {
                    assert!(p[3] <= 3, "{kind:?} reaches the edge");
                }
            }
            assert!(px(64, 64)[3] > 200 || kind == NoteKind::Prism, "{kind:?} centre");
            if tintable(kind) {
                for p in img.bytes.chunks(4).filter(|p| p[3] > 0) {
                    assert!(p[0] == p[1] && p[1] == p[2], "{kind:?} must be grey");
                }
            }
        }
        // The smash body is the tap sprite in its pink (the game draws it that way).
        assert!((extent(NoteKind::Tap) - 256.0 / 236.0).abs() < 1e-5);
    }
}
