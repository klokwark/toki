//! Definite (song mode `"definite"`, made for Nasko's "Definite", CC BY 3.0).
//!
//! The cover's world, in 3D: a blade of two dark metal slabs standing in a lake of liquid red,
//! a light burst behind it pouring through the cut between the slabs, and drops of liquid in
//! the air. The story is "indefinite → definite": the intro hangs in the dark, the drops float
//! frozen; the builds pull everything into a vortex around the blade; the bar before each drop
//! stops time; the drop explodes it all outward while the camera cuts hard on the bars. The
//! breakdown is bullet time, the second half raises a ring of shards out of the liquid and the
//! last drop fires lasers from them. At the end the blade sinks back into the red.
//!
//! GPU side (sky, liquid, metal): defgl.rs. Everything that glows (edges, the light through
//! the cut, drops, lasers) goes on top through macroquad batches, depth-tested.

use crate::analysis::BANDS;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::show::Show;
use crate::song::{LoadedSong, SongEntry};
use crate::util::*;
use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Comparison, Equation, PipelineParams};
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;
use macroquad::texture::RenderPass;
use std::f32::consts::{PI, TAU};

use super::defgl::{self, Piece};

// ---------------------------------------------------------------- palette

/// The burst's red (the cover's core).
pub const HOT: Color = hex(0xff3b2f);
const BLOOD: Color = hex(0x8e1a22);
const DEEP: Color = hex(0x2c0a12);
const INK: Color = hex(0x090205);
const EMBER: Color = hex(0xff7a45);
const CORAL: Color = hex(0xf9ac96);
const PEACH: Color = hex(0xfde9e1);
/// Balls: crimson on the left half, ember on the right.
pub const LEFT: Color = hex(0xff3d3d);
pub const RIGHT: Color = hex(0xff9a5c);
/// Smash balls stay pink-magenta (players know them by colour).
const SMASH: Color = hex(0xff4fd2);
/// Comet: glow, core, trail head, trail end — a molten one.
pub const COMET_COLS: [Color; 4] = [hex(0xff7a45), hex(0xfff2ea), hex(0xffd2bd), hex(0xc0141c)];

// Display faces (gfx::Fonts::display).
const AUDIOWIDE: u8 = 0;
const BUNGEE: u8 = 2;
const KRONA: u8 = 5;
const RUBIK_MONO: u8 = 13;

// ---------------------------------------------------------------- song map (bars)

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    /// Dark, the drops hang still, the title sharpens.
    Intro,
    /// Two bars of swell into the first theme.
    Rise,
    /// The full beat before the first build.
    Theme,
    /// Eighths: the vortex starts.
    Build,
    /// The snare roll: the vortex tightens, the light strobes.
    Roll,
    /// The bar before a drop: time stops.
    Hold,
    Drop,
    /// The breakdown: bullet time, drained colour, letterbox.
    Break,
    /// The second half wakes up: the shards rise.
    Wake,
    /// One quiet bar.
    Dip,
    Theme2,
    Build2,
    Roll2,
    Hold2,
    Drop2,
    Outro,
}

/// 150 BPM, from the rhythm map (`toki --dump nasko-definite`): (from bar, to bar, part).
const PARTS: [(f32, f32, Part); 16] = [
    (-12.0, 6.0, Part::Intro),
    (6.0, 8.0, Part::Rise),
    (8.0, 24.0, Part::Theme),
    (24.0, 28.0, Part::Build),
    (28.0, 31.0, Part::Roll),
    (31.0, 32.0, Part::Hold),
    (32.0, 64.0, Part::Drop),
    (64.0, 71.0, Part::Break),
    (71.0, 79.0, Part::Wake),
    (79.0, 80.0, Part::Dip),
    (80.0, 88.0, Part::Theme2),
    (88.0, 92.0, Part::Build2),
    (92.0, 95.0, Part::Roll2),
    (95.0, 96.0, Part::Hold2),
    (96.0, 128.0, Part::Drop2),
    (128.0, 400.0, Part::Outro),
];

/// The two drops (bars).
const DROPS: [f32; 2] = [32.0, 96.0];
/// Inside the drops, a new phrase every 8 bars: a smaller impact.
const PHRASES: [f32; 6] = [40.0, 48.0, 56.0, 104.0, 112.0, 120.0];
/// ULTRA: the lane turns upside down for these bars.
const FLIPS: [(f32, f32); 1] = [(112.0, 114.0)];

fn part_at(bar: f32) -> (Part, f32, f32, f32) {
    for (a, b, p) in PARTS {
        if bar < b {
            return (p, a, b, clamp01((bar - a) / (b - a)));
        }
    }
    (Part::Outro, 128.0, 400.0, 1.0)
}

fn is_drop(p: Part) -> bool {
    matches!(p, Part::Drop | Part::Drop2)
}

fn is_hold(p: Part) -> bool {
    matches!(p, Part::Hold | Part::Hold2)
}

// ---------------------------------------------------------------- geometry

/// The blade: the long slab and the short one in front of it, a narrow cut between them
/// (corners counter-clockwise in the x-y plane, y up from the liquid).
const SLAB_A: [Vec2; 4] = [vec2(1.2, 0.0), vec2(3.6, 0.0), vec2(0.6, 15.0), vec2(-1.8, 15.0)];
const SLAB_B: [Vec2; 4] = [vec2(-2.1, 0.0), vec2(0.3, 0.0), vec2(-1.3, 8.0), vec2(-3.7, 8.0)];
const SHARD: [Vec2; 4] = [vec2(-0.35, 0.0), vec2(0.35, 0.0), vec2(-0.25, 4.4), vec2(-0.95, 4.4)];
const DEPTH_A: f32 = 1.1;
const DEPTH_B: f32 = 1.1;
const DEPTH_SHARD: f32 = 0.34;
const Z_B: f32 = 1.2;
/// The slabs are drawn this much bigger than SLAB_A / SLAB_B.
const BLADE_SCALE: f32 = 1.6;
/// Where the burst sits: behind the blade, a little above its middle.
const BURST_POS: Vec3 = vec3(-1.0, 13.0, -46.0);
const N_SHARDS: usize = 16;
const MAX_DROPS: usize = 1500;

fn mat3(blend: BlendState, depth_write: bool) -> Material {
    const VERT: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying lowp vec4 color;
varying lowp vec2 uv;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    color = color0 / 255.0;
    uv = texcoord;
}
"#;
    const FRAG: &str = r#"#version 100
precision mediump float;
varying lowp vec4 color;
varying lowp vec2 uv;
uniform sampler2D Texture;
void main() {
    gl_FragColor = texture2D(Texture, uv) * color;
}
"#;
    load_material(
        ShaderSource::Glsl { vertex: VERT, fragment: FRAG },
        MaterialParams {
            pipeline_params: PipelineParams { depth_test: Comparison::LessOrEqual, depth_write, color_blend: Some(blend), ..Default::default() },
            uniforms: vec![],
            textures: vec![],
        },
    )
    .unwrap_or_else(|e| panic!("definite shader failed: {e:?}"))
}

fn vx(p: Vec3, c: Color, uv: Vec2) -> Vertex {
    Vertex {
        position: p,
        uv,
        color: [(c.r.clamp(0.0, 1.0) * 255.0) as u8, (c.g.clamp(0.0, 1.0) * 255.0) as u8, (c.b.clamp(0.0, 1.0) * 255.0) as u8, (c.a.clamp(0.0, 1.0) * 255.0) as u8],
        normal: Vec4::ZERO,
    }
}

/// Triangle soup that flushes before macroquad's per-draw-call limits.
struct Batch {
    v: Vec<Vertex>,
    i: Vec<u16>,
    tex: Option<Texture2D>,
}

impl Batch {
    fn new(tex: Option<Texture2D>) -> Batch {
        Batch { v: Vec::with_capacity(4096), i: Vec::with_capacity(6144), tex }
    }
    fn room(&mut self, nv: usize, ni: usize) {
        if self.v.len() + nv > 3800 || self.i.len() + ni > 4800 {
            self.flush();
        }
    }
    fn flush(&mut self) {
        if !self.i.is_empty() {
            draw_mesh(&Mesh { vertices: std::mem::take(&mut self.v), indices: std::mem::take(&mut self.i), texture: self.tex.clone() });
        }
        self.v.clear();
        self.i.clear();
    }
    fn quad_uv(&mut self, p: [Vec3; 4], c: [Color; 4], uv: [Vec2; 4]) {
        self.room(4, 6);
        let k = self.v.len() as u16;
        for j in 0..4 {
            self.v.push(vx(p[j], c[j], uv[j]));
        }
        self.i.extend_from_slice(&[k, k + 1, k + 2, k, k + 2, k + 3]);
    }
    fn quad(&mut self, p: [Vec3; 4], c: [Color; 4]) {
        self.quad_uv(p, c, [vec2(0.5, 0.5); 4]);
    }
    /// Camera-facing strip from `a` (half-width `wa`) to `b` (`wb`).
    fn beam(&mut self, a: Vec3, b: Vec3, wa: f32, wb: f32, ca: Color, cb: Color, eye: Vec3) {
        let d = b - a;
        let v = ((a + b) * 0.5 - eye).normalize_or_zero();
        let s = d.cross(v).normalize_or_zero();
        self.quad([a - s * wa, a + s * wa, b + s * wb, b - s * wb], [ca, ca, cb, cb]);
    }
    fn line(&mut self, a: Vec3, b: Vec3, w: f32, ca: Color, cb: Color, eye: Vec3) {
        self.beam(a, b, w * 0.5, w * 0.5, ca, cb, eye);
    }
    /// Camera-facing textured sprite, stretched `stretch` times along screen direction `axis`.
    fn sprite(&mut self, c: Vec3, r: f32, col: Color, axis: Vec3, perp: Vec3, stretch: f32) {
        let (x, y) = (axis * r * stretch, perp * r);
        self.quad_uv([c - x + y, c + x + y, c + x - y, c - x - y], [col; 4], [vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0)]);
    }
}

/// Perspective camera (same conventions as splitscreen.rs).
#[derive(Clone, Copy)]
struct Rig {
    pos: Vec3,
    target: Vec3,
    roll: f32,
    fov: f32,
}

impl Rig {
    fn up(&self) -> Vec3 {
        let f = (self.target - self.pos).normalize_or_zero();
        let r = f.cross(Vec3::Y).normalize_or_zero();
        let u = r.cross(f);
        (u * self.roll.cos() + r * self.roll.sin()).normalize_or_zero()
    }
    fn proj_view(&self, aspect: f32) -> Mat4 {
        Mat4::from_scale(vec3(-1.0, 1.0, 1.0)) * Mat4::perspective_rh_gl(self.fov, aspect, 0.1, 500.0) * Mat4::look_at_rh(self.pos, self.target, self.up())
    }
    /// Screen-aligned right / up vectors in world space.
    fn basis(&self) -> (Vec3, Vec3) {
        let f = (self.target - self.pos).normalize_or_zero();
        let r = f.cross(self.up()).normalize_or_zero();
        (r, r.cross(f).normalize_or_zero() * -1.0)
    }
    fn mix(a: Rig, b: Rig, k: f32) -> Rig {
        Rig { pos: a.pos.lerp(b.pos, k), target: a.target.lerp(b.target, k), roll: lerp(a.roll, b.roll, k), fov: lerp(a.fov, b.fov, k) }
    }
}

struct Cam {
    m: Mat4,
    pass: Option<RenderPass>,
}

impl macroquad::camera::Camera for Cam {
    fn matrix(&self) -> Mat4 {
        self.m
    }
    fn depth_enabled(&self) -> bool {
        true
    }
    fn render_pass(&self) -> Option<RenderPass> {
        self.pass.clone()
    }
    fn viewport(&self) -> Option<(i32, i32, i32, i32)> {
        None
    }
}

// ---------------------------------------------------------------- liquid

/// A drop of the red liquid. Field drops hover and swirl around the blade; free ones fly
/// (gravity) until they fall back into the lake.
struct Drop {
    pos: Vec3,
    vel: Vec3,
    r: f32,
    life: f32,
    max: f32,
    free: bool,
    seed: f32,
}

/// A spark off the cut (snares in the drops).
struct Spark {
    pos: Vec3,
    vel: Vec3,
    life: f32,
    max: f32,
}

pub struct DefLayer {
    t: f64,
    off: f64,
    beat: f64,
    spectrum: [f32; BANDS],
    bass: f32,
    kick: f32,
    kick_i: usize,
    kick_t: f64,
    kick_s: f32,
    /// The two newest kicks, for the rings on the liquid: (time, strength).
    rings: [(f64, f32); 2],
    snare: f32,
    snare_i: usize,
    hat: f32,
    energy: f32,
    hit: f32,
    hit_x: f32,
    calm: bool,
    // ---- the look, smoothed
    burst: f32,
    drain: f32,
    flash: f32,
    aberr: f32,
    letterbox: f32,
    /// 1 in the drops (colour, shake, rain of light).
    color_amt: f32,
    // ---- the liquid
    drops: Vec<Drop>,
    sparks: Vec<Spark>,
    rng: Rng,
    last_bar: f32,
    // ---- GPU
    gpu: Option<defgl::Gpu>,
    rt: Option<RenderTarget>,
    rt_size: (u32, u32),
    mat_add: Material,
    mat_alpha: Material,
    warm: Vec<(F, Vec<char>, usize)>,
    note_ts: Vec<f64>,
    /// show.json's quick flips (kept clear of balls by the chart script).
    flips: Vec<f64>,
    title: String,
    artist: String,
}

impl DefLayer {
    pub fn new(entry: &SongEntry, _g: &Gfx) -> DefLayer {
        let add_b = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::One);
        let alpha_b = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
        let mut chars: Vec<char> = "DEFINITENASKOCCBY3.0 MUSIC BY—·0123456789".chars().collect();
        chars.extend(entry.meta.title.to_uppercase().chars());
        chars.extend(entry.meta.artist.to_uppercase().chars());
        chars.sort_unstable();
        chars.dedup();
        let mut warm = Vec::new();
        for f in [F::Disp(KRONA), F::Disp(AUDIOWIDE), F::Disp(BUNGEE), F::Disp(RUBIK_MONO)] {
            for k in 0..=draw::COARSE_N {
                warm.push((f, chars.clone(), k));
            }
        }
        let meshes = vec![defgl::slab_mesh(SLAB_A, DEPTH_A), defgl::slab_mesh(SLAB_B, DEPTH_B), defgl::slab_mesh(SHARD, DEPTH_SHARD)];
        let gpu = match defgl::Gpu::new(&meshes) {
            Ok(g) => Some(g),
            Err(e) => {
                elog!("[definite] 3D world off: {e}");
                None
            }
        };
        DefLayer {
            t: 0.0,
            off: entry.meta.offset,
            beat: 60.0 / entry.meta.bpm.max(1.0),
            spectrum: [0.0; BANDS],
            bass: 0.0,
            kick: 0.0,
            kick_i: 0,
            kick_t: -100.0,
            kick_s: 0.0,
            rings: [(-100.0, 0.0); 2],
            snare: 0.0,
            snare_i: 0,
            hat: 0.0,
            energy: 0.0,
            hit: 0.0,
            hit_x: 0.0,
            calm: false,
            burst: 0.2,
            drain: 0.0,
            flash: 0.0,
            aberr: 0.0,
            letterbox: 0.0,
            color_amt: 0.0,
            drops: Vec::with_capacity(MAX_DROPS),
            sparks: Vec::new(),
            rng: Rng::new(0xDEF1_17E),
            last_bar: f32::NEG_INFINITY,
            gpu,
            rt: None,
            rt_size: (0, 0),
            mat_add: mat3(add_b, false),
            mat_alpha: mat3(alpha_b, false),
            warm,
            note_ts: Vec::new(),
            flips: Vec::new(),
            title: entry.meta.title.clone(),
            artist: entry.meta.artist.clone(),
        }
    }

    fn bar_f(&self, t: f64) -> f32 {
        ((t - self.off) / (self.beat * 4.0)) as f32
    }

    fn time_of_bar(&self, b: f32) -> f64 {
        self.off + b as f64 * self.beat * 4.0
    }

    pub fn accent(&self, _t: f64) -> Color {
        mix(HOT, EMBER, 0.3 * self.color_amt)
    }

    pub fn accent2(&self) -> Color {
        CORAL
    }

    pub fn chase(&self, k: f32) -> Color {
        let k = k.rem_euclid(1.0);
        if k < 0.5 {
            mix(HOT, PEACH, k * 2.0)
        } else {
            mix(PEACH, HOT, (k - 0.5) * 2.0)
        }
    }

    // ------------------------------------------------------------ update

    pub fn update(&mut self, dt: f32, t: f64, song: &LoadedSong, show: &Show, beat_len: f64, offset: f64) {
        let t = t.max(-20.0);
        let jumped = (t - self.t).abs() > 1.0;
        self.t = t;
        self.beat = beat_len;
        self.off = offset;
        if self.flips != show.flips {
            self.flips = show.flips.clone();
        }
        let a = &song.analysis;
        let mut sp = [0.0f32; BANDS];
        a.spectrum_at(t.max(0.0), &mut sp);
        for (o, v) in self.spectrum.iter_mut().zip(sp.iter()) {
            *o = if *v > *o { damp(*o, *v, 40.0, dt) } else { damp(*o, *v, 8.0, dt) };
        }
        // Pulses lock to the drum hits on the beat grid (show.json).
        let mut kick_new = false;
        if show.kicks.is_empty() {
            let k = a.low_max(t.max(0.0), 0.03);
            self.kick = if k > self.kick { k } else { damp(self.kick, 0.0, 7.0, dt) };
            self.bass = damp(self.bass, k, 10.0, dt);
        } else {
            let i = show.kicks.partition_point(|k| k.0 <= t);
            if i != self.kick_i {
                kick_new = !jumped && i > self.kick_i;
                self.kick_i = i;
                if i > 0 {
                    let (kt, ks) = show.kicks[i - 1];
                    self.rings = [(kt, ks), if i > 1 { show.kicks[i - 2] } else { (-100.0, 0.0) }];
                }
            }
            if i > 0 {
                let (kt, ks) = show.kicks[i - 1];
                self.kick_t = kt;
                self.kick_s = ks;
                let d = (t - kt) as f32;
                self.bass = ks.powf(0.6) * (-d * 3.0).exp();
                self.kick = ks.powf(0.6) * (-d * 7.0).exp();
            } else {
                self.kick = 0.0;
            }
        }
        let mut snare_new = false;
        self.snare = if show.snares.is_empty() {
            let s = a.onset_max(t.max(0.0), 0.03);
            if s > self.snare {
                s
            } else {
                damp(self.snare, 0.0, 8.0, dt)
            }
        } else {
            let i = show.snares.partition_point(|k| k.0 <= t);
            if i != self.snare_i {
                snare_new = !jumped && i > self.snare_i;
                self.snare_i = i;
            }
            if i == 0 {
                0.0
            } else {
                let (st, ss) = show.snares[i - 1];
                ss.powf(0.6) * (-(t - st) as f32 * 8.0).exp()
            }
        };
        let hat = a.high_max(t.max(0.0), 0.03);
        self.hat = if hat > self.hat { hat } else { damp(self.hat, 0.0, 12.0, dt) };
        self.energy = damp(self.energy, a.intensity_at(t.max(0.0)), 3.0, dt);
        self.hit = (self.hit - dt * 3.0).max(0.0);

        let bar = self.bar_f(t);
        let (part, pa, _pb, k) = part_at(bar);
        // ---- the look
        let drop = is_drop(part);
        let burst = match part {
            Part::Intro => 0.12 + 0.18 * clamp01((bar + 2.0) / 8.0),
            Part::Rise => 0.3 + 0.25 * k,
            Part::Theme | Part::Theme2 => 0.55 + 0.25 * self.kick,
            Part::Build | Part::Build2 => 0.6 + 0.3 * k,
            Part::Roll | Part::Roll2 => 0.9 + 0.3 * k + 0.25 * self.hat,
            Part::Hold | Part::Hold2 => 0.02,
            Part::Drop | Part::Drop2 => 0.72 + 0.3 * self.kick + 0.45 * (1.0 - clamp01((bar - pa) / 1.5)),
            Part::Break => 0.1,
            Part::Wake => 0.25 + 0.3 * k,
            Part::Dip => 0.3,
            Part::Outro => 0.8 * (1.0 - ease_in_out_cubic(clamp01((bar - 128.0) / 6.0))),
        };
        // Holds cut the light at once; everything else eases.
        self.burst = if is_hold(part) { damp(self.burst, burst, 30.0, dt) } else if burst > self.burst { damp(self.burst, burst, 14.0, dt) } else { damp(self.burst, burst, 3.0, dt) };
        self.drain = damp(self.drain, if part == Part::Break { 1.0 } else { 0.0 }, 2.0, dt);
        self.letterbox = damp(self.letterbox, if matches!(part, Part::Break | Part::Hold | Part::Hold2) { 1.0 } else { 0.0 }, if is_hold(part) { 12.0 } else { 3.0 }, dt);
        self.color_amt = damp(self.color_amt, if drop { 1.0 } else { 0.0 }, 4.0, dt);
        self.flash = (self.flash - dt * 2.4).max(0.0);
        self.aberr = (self.aberr - dt * 2.0).max(0.0);
        // ---- impacts: bar lines crossed this frame
        if !jumped && bar > self.last_bar {
            let lb = self.last_bar;
            let crossed = |b: f32| lb < b && bar >= b;
            for b in DROPS {
                if crossed(b) {
                    self.flash = 1.0;
                    self.aberr = 1.0;
                    self.explode(b >= 90.0);
                }
            }
            for b in PHRASES {
                if crossed(b) {
                    self.flash = self.flash.max(0.45);
                    self.aberr = self.aberr.max(0.5);
                    self.spray(60, 1.4);
                }
            }
            // Hard cuts in the drops: a white frame on each cut.
            if drop {
                let step = self.cut_len(part, bar);
                let n0 = ((self.last_bar - pa) / step).floor();
                let n1 = ((bar - pa) / step).floor();
                if n1 > n0 && bar - pa > 0.5 {
                    self.flash = self.flash.max(0.22);
                }
            }
            // The roll strobes on its 16ths.
            if matches!(part, Part::Roll | Part::Roll2) && !self.calm {
                let s0 = (self.last_bar * 16.0).floor();
                let s1 = (bar * 16.0).floor();
                if s1 > s0 && (s1 as i64) % 2 == 0 {
                    self.flash = self.flash.max(0.1 + 0.18 * k);
                }
            }
        }
        if jumped {
            // Scrubbed: start the liquid over for this moment.
            self.drops.clear();
            self.sparks.clear();
        }
        self.last_bar = bar;
        // ---- the liquid
        let ts = match part {
            Part::Hold | Part::Hold2 => 0.0,
            Part::Break => 0.07 + 0.3 * ease_in_cubic(clamp01((bar - 70.0) / 1.0)),
            _ => 1.0,
        };
        let sdt = dt * ts;
        if drop && kick_new {
            self.spray(if part == Part::Drop2 { 16 } else { 10 }, 1.0);
        }
        if drop && snare_new {
            for _ in 0..8 {
                let y = self.rng.range(0.5, 7.5);
                let p = self.cut_point(y);
                let dir = vec3(self.rng.range(-1.0, 1.0), self.rng.range(-0.2, 1.0), self.rng.range(0.2, 1.0)).normalize_or_zero();
                self.sparks.push(Spark { pos: p, vel: dir * self.rng.range(14.0, 30.0), life: 0.0, max: self.rng.range(0.25, 0.5) });
            }
        }
        // Field drops: how many, how they swirl.
        let want = match part {
            Part::Intro | Part::Rise => 240,
            Part::Theme | Part::Theme2 | Part::Wake | Part::Dip => 260,
            Part::Build | Part::Build2 | Part::Roll | Part::Roll2 => 340,
            Part::Hold | Part::Hold2 => 0,
            Part::Drop | Part::Drop2 => 150,
            Part::Break => 420,
            Part::Outro => 80,
        };
        let field = self.drops.iter().filter(|d| !d.free).count();
        if field < want && self.drops.len() < MAX_DROPS && ts > 0.0 {
            let n = ((want - field) as f32 * dt * 2.0).ceil() as usize;
            for _ in 0..n.min(12) {
                let ang = self.rng.range(0.0, TAU);
                let r = self.rng.range(5.0, 36.0);
                let pos = vec3(ang.cos() * r, self.rng.range(0.6, 22.0), ang.sin() * r - 4.0);
                let rr = self.rng.range(0.05, 0.22) * if self.rng.chance(0.05) { 1.8 } else { 1.0 };
                let max = self.rng.range(18.0, 40.0);
                let seed = self.rng.f32();
                self.drops.push(Drop { pos, vel: Vec3::ZERO, r: rr, life: 0.0, max, free: false, seed });
            }
        }
        let (omega, pull) = match part {
            Part::Intro | Part::Break => (0.025, 0.0),
            Part::Rise => (0.05, 0.0),
            Part::Theme | Part::Theme2 | Part::Wake | Part::Dip => (0.11, 0.0),
            Part::Build | Part::Build2 => (0.18 + 0.5 * k, 0.6 + 1.4 * k),
            Part::Roll | Part::Roll2 => (0.7 + 1.3 * k, 2.0 + 3.0 * k),
            Part::Drop | Part::Drop2 => (0.3, 0.0),
            _ => (0.05, 0.0),
        };
        let tt = t as f32;
        let mut splashes = 0usize;
        for d in self.drops.iter_mut() {
            d.life += sdt;
            if d.free {
                d.vel.y -= 15.0 * sdt;
                d.vel *= 1.0 - 0.25 * sdt;
                d.pos += d.vel * sdt;
                if d.pos.y < 0.0 {
                    if d.vel.y < -6.0 && d.r > 0.12 {
                        splashes += 1;
                    }
                    d.life = d.max;
                }
            } else {
                let rel = vec3(d.pos.x, 0.0, d.pos.z + 4.0);
                let r = rel.length().max(0.5);
                let tan = vec3(-rel.z, 0.0, rel.x) / r;
                let inward = -rel / r * if r > 4.5 { pull } else { -1.0 };
                let bob = vec3(0.0, (tt * 0.6 + d.seed * 20.0).sin() * 0.25, 0.0);
                let lift = vec3(0.0, (7.0 - d.pos.y) * 0.05 * pull, 0.0);
                let want = tan * omega * r.min(30.0) + inward + bob + lift;
                d.vel = d.vel.lerp(want, 1.0 - (-dt * 2.5).exp());
                d.pos += d.vel * sdt;
            }
        }
        self.drops.retain(|d| d.life < d.max);
        // Drops that hit the lake hard throw up a little crown.
        for _ in 0..splashes.min(40) {
            if self.drops.len() >= MAX_DROPS {
                break;
            }
            let ang = self.rng.range(0.0, TAU);
            let r = self.rng.range(3.0, 26.0);
            let base = vec3(ang.cos() * r, 0.02, ang.sin() * r);
            for _ in 0..3 {
                let v = vec3(self.rng.range(-1.5, 1.5), self.rng.range(3.0, 6.0), self.rng.range(-1.5, 1.5));
                let seed = self.rng.f32();
                self.drops.push(Drop { pos: base, vel: v, r: self.rng.range(0.04, 0.09), life: 0.0, max: 2.0, free: true, seed });
            }
        }
        for s in self.sparks.iter_mut() {
            s.life += sdt;
            s.vel.y -= 9.0 * sdt;
            s.pos += s.vel * sdt;
        }
        self.sparks.retain(|s| s.life < s.max);
    }

    /// The drop: every hovering drop is thrown out from the blade, and the cut bleeds hundreds more.
    fn explode(&mut self, big: bool) {
        let c = vec3(0.0, 6.0, -4.0);
        for d in self.drops.iter_mut() {
            let dir = (d.pos - c).normalize_or_zero();
            let sp = self.rng.range(10.0, 26.0);
            d.vel = dir * sp + vec3(0.0, self.rng.range(4.0, 12.0), 0.0);
            d.free = true;
            d.max = d.life + self.rng.range(1.5, 4.0);
        }
        self.spray(if big { 520 } else { 380 }, 2.2);
    }

    /// Liquid thrown out of the cut: `n` drops at `power` (1 = a kick).
    fn spray(&mut self, n: usize, power: f32) {
        for _ in 0..n {
            if self.drops.len() >= MAX_DROPS {
                break;
            }
            let y = self.rng.range(0.3, 8.0);
            let p = self.cut_point(y) + vec3(self.rng.range(-0.3, 0.3), 0.0, self.rng.range(-0.6, 0.6));
            let ang = self.rng.range(0.0, TAU);
            let up = self.rng.range(-0.1, 0.9);
            let dir = vec3(ang.cos(), up, ang.sin() * 0.7 + 0.35).normalize_or_zero();
            let sp = self.rng.range(6.0, 18.0) * power;
            let r = self.rng.range(0.05, 0.24) * if self.rng.chance(0.05) { 1.8 } else { 1.0 };
            let seed = self.rng.f32();
            self.drops.push(Drop { pos: p, vel: dir * sp + vec3(0.0, 4.0 * power, 0.0), r, life: 0.0, max: self.rng.range(2.0, 5.0), free: true, seed });
        }
    }

    /// The middle of the cut between the slabs at height `y` (0..8), in the world.
    fn cut_point(&self, y: f32) -> Vec3 {
        let (ma, mb) = self.blade_models();
        let on = |p: [Vec2; 4], i: usize, j: usize, y: f32| {
            let (a, b) = (p[i], p[j]);
            let k = clamp01((y - a.y) / (b.y - a.y).max(0.01));
            a.lerp(b, k)
        };
        // A's left edge (p0 → p3) and B's right edge (p1 → p2).
        let pa = on(SLAB_A, 0, 3, y);
        let pb = on(SLAB_B, 1, 2, y);
        let wa = ma.transform_point3(vec3(pa.x, pa.y, 0.0));
        let wb = mb.transform_point3(vec3(pb.x, pb.y, 0.0));
        (wa + wb) * 0.5
    }

    /// How far the halves are pushed apart now (the bass shoves them).
    fn separation(&self) -> f32 {
        let bar = self.bar_f(self.t);
        let (part, pa, _, k) = part_at(bar);
        match part {
            Part::Drop => 0.12 + 0.45 * self.bass,
            Part::Drop2 => 0.3 + 0.6 * self.bass + 0.5 * ease_out_cubic(clamp01((bar - pa) / 2.0)),
            Part::Roll | Part::Roll2 => 0.08 * k + 0.08 * self.hat,
            Part::Hold | Part::Hold2 => 0.25,
            _ => 0.04 * self.kick,
        }
    }

    /// Model matrices of the two slabs.
    fn blade_models(&self) -> (Mat4, Mat4) {
        let bar = self.bar_f(self.t);
        let (part, _, _, _) = part_at(bar);
        let sep = self.separation();
        // The outro sinks the blade back into the lake.
        let sink = -26.0 * ease_in_out_cubic(clamp01((bar - 129.0) / 7.0));
        let (ra, rb) = if part == Part::Drop2 {
            let w = (bar * PI * 0.5).sin() * 0.03 + 0.04 * self.bass;
            (w, -w)
        } else {
            (0.0, 0.0)
        };
        let sc = Mat4::from_scale(Vec3::splat(BLADE_SCALE));
        let ma = Mat4::from_translation(vec3(sep * 0.6, sink, 0.0)) * Mat4::from_rotation_z(-ra) * sc;
        let mb = Mat4::from_translation(vec3(-sep, sink, Z_B)) * Mat4::from_rotation_z(-rb) * sc;
        (ma, mb)
    }

    /// Shard i: where it stands and how far it has risen (0 under the lake .. 1 up).
    fn shard(&self, i: usize) -> (Mat4, f32) {
        let bar = self.bar_f(self.t);
        let (part, pa, _, k) = part_at(bar);
        let rise_at = 71.0 + i as f32 * 0.5;
        let up = ease_out_back(clamp01((bar - rise_at) / 1.5).min(1.0)).min(1.08) * (1.0 - ease_in_cubic(clamp01((bar - 128.5 - i as f32 * 0.15) / 3.0)));
        let base_ang = i as f32 / N_SHARDS as f32 * TAU;
        // They turn slowly; in the second drop they race.
        let spin = match part {
            Part::Drop2 => 0.25 * (bar - 96.0) + 0.1 * ((bar - pa) * 0.5).sin(),
            _ => 0.02 * bar,
        };
        let ang = base_ang + spin;
        let r = 16.0 + if i % 2 == 0 { 0.0 } else { 3.5 };
        let pos = vec3(ang.cos() * r, -6.0 + 6.0 * up, ang.sin() * r - 4.0);
        // In the builds they lean in toward the blade, like they're about to fall on it.
        let lean = match part {
            Part::Build2 => 0.25 * k,
            Part::Roll2 => 0.25 + 0.25 * k,
            Part::Hold2 => 0.5,
            Part::Drop2 => 0.5 * (1.0 - ease_out_cubic(clamp01((bar - 96.0) / 1.0))),
            _ => 0.0,
        };
        let m = Mat4::from_translation(pos) * Mat4::from_rotation_y(-ang + PI * 0.5) * Mat4::from_rotation_z(lean) * Mat4::from_scale(Vec3::splat(1.0 + 0.35 * ((i * 7) % 3) as f32));
        (m, up)
    }

    // ------------------------------------------------------------ the camera

    /// Shot length in the drops (bars): two, one in the last half of the second drop.
    fn cut_len(&self, part: Part, bar: f32) -> f32 {
        if part == Part::Drop2 && bar >= 112.0 {
            1.0
        } else {
            2.0
        }
    }

    /// Orbit around the blade. The court covers the lower half of the screen, so the camera
    /// aims low (the blade's foot sits on the court's far end) and stands far enough back for
    /// the whole blade to rise above it.
    fn orbit(ang: f32, dist: f32, h: f32, ty: f32, fov: f32, roll: f32) -> Rig {
        let dist = dist * 1.35;
        Rig { pos: vec3(ang.sin() * dist, h, ang.cos() * dist - 4.0), target: vec3(0.0, (ty - 4.0).max(0.6), -4.0), roll, fov }
    }

    /// The camera at bar `bar` (song time `t` for drifts).
    fn rig_at(&self, bar: f32, t: f32) -> Rig {
        let (part, a, _b, k) = part_at(bar);
        let kick = self.kick * self.color_amt;
        let mut r = match part {
            Part::Intro => {
                // Far out over the lake, the blade a silhouette; drifting in.
                let k = ease_in_out_cubic(clamp01((bar + 2.0) / 8.0));
                Self::orbit(-0.18 + 0.05 * (t * 0.1).sin(), lerp(78.0, 50.0, k), lerp(1.3, 2.6, k), lerp(9.5, 7.5, k), 0.62, 0.0)
            }
            Part::Rise => {
                let k = ease_in_out_cubic(k);
                Self::orbit(-0.16 - 0.2 * k, lerp(50.0, 36.0, k), lerp(2.6, 5.0, k), 7.0, lerp(0.62, 0.8, k), 0.0)
            }
            Part::Theme | Part::Theme2 => {
                // A slow orbit; each four-bar phrase swings it a little further.
                let base = if part == Part::Theme { -0.36 } else { 2.6 };
                let ang = base + (bar - a) * 0.075 + 0.05 * (t * 0.31).sin();
                let dist = if part == Part::Theme { 34.0 } else { 42.0 } + 2.0 * (t * 0.17).sin();
                let h = if part == Part::Theme { 4.8 } else { 9.0 } + 1.5 * (t * 0.13).sin();
                Self::orbit(ang, dist, h, 6.5, 0.82, 0.02 * (t * 0.2).sin())
            }
            Part::Build | Part::Roll | Part::Build2 | Part::Roll2 => {
                // Spiral in, faster and lower, looking up at the blade.
                let first = matches!(part, Part::Build | Part::Roll);
                let (s0, s1) = if first { (24.0, 31.0) } else { (88.0, 95.0) };
                let kk = clamp01((bar - s0) / (s1 - s0));
                let e = kk * kk;
                let ang = (if first { 0.84 } else { 3.2 }) + 1.8 * e + 0.6 * kk;
                let dist = lerp(if first { 34.0 } else { 42.0 }, 15.0, ease_in_cubic(kk));
                let h = lerp(if first { 4.8 } else { 9.0 }, 1.4, ease_in_out_cubic(kk));
                let mut r = Self::orbit(ang, dist, h, lerp(6.5, 9.5, kk), lerp(0.82, 1.08, kk), 0.0);
                // The roll shakes it.
                if matches!(part, Part::Roll | Part::Roll2) {
                    let s = 0.12 * k * k;
                    r.pos += vec3((t * 47.0).sin(), (t * 39.0).cos(), (t * 31.0).sin()) * s;
                    r.roll = 0.05 * k * (t * 3.0).sin();
                }
                r
            }
            Part::Hold | Part::Hold2 => {
                // Time stops where the spiral ended; only a slow push toward the cut.
                let end = if part == Part::Hold { 30.999 } else { 94.999 };
                let mut r = self.rig_at(end, (self.time_of_bar(end)) as f32);
                let push = ease_in_out_cubic(k);
                r.pos = r.pos.lerp(r.target, 0.12 * push);
                r.roll = 0.0;
                r
            }
            Part::Drop | Part::Drop2 => self.drop_shot(part, bar, a, t),
            Part::Break => {
                // Bullet time: a slow glide through the hanging drops.
                let k = ease_in_out_cubic(k);
                let pos = vec3(lerp(-26.0, -9.0, k), lerp(2.0, 4.5, k), lerp(22.0, 9.0, k));
                Rig { pos: pos * 1.3, target: vec3(lerp(-3.0, 0.0, k), lerp(1.5, 3.0, k), -4.0), roll: lerp(-0.08, 0.04, k), fov: lerp(0.7, 0.86, k) }
            }
            Part::Wake | Part::Dip => {
                // Back the other way, rising, so the shards come up in frame.
                let kk = clamp01((bar - 71.0) / 9.0);
                Self::orbit(1.2 + 1.4 * ease_in_out_cubic(kk), lerp(30.0, 42.0, kk), lerp(3.0, 9.0, kk), 6.0, 0.86, 0.0)
            }
            Part::Outro => {
                // Pull back and up while the blade goes under.
                let kk = ease_in_out_cubic(clamp01((bar - 128.0) / 8.0));
                Self::orbit(-0.4 + 0.25 * kk, lerp(34.0, 70.0, kk), lerp(6.0, 22.0, kk), lerp(6.0, -2.0, kk), 0.8, 0.0)
            }
        };
        // Kick shake in the drops.
        r.pos += vec3((t * 41.0).sin(), (t * 37.0).cos(), 0.0) * 0.16 * kick;
        r.fov *= 1.0 - 0.04 * kick;
        r
    }

    /// The drops: hard cuts between fixed angles, each with its own slow move. The first shot
    /// of a drop is the blast pushing the camera back.
    fn drop_shot(&self, part: Part, bar: f32, a: f32, t: f32) -> Rig {
        let step = self.cut_len(part, bar);
        let since = bar - a;
        let n = (since / step).floor() as i64;
        let k = (since / step).fract();
        if n == 0 && step == 2.0 {
            // Blown back from the cut.
            let e = ease_out_expo(clamp01(since / 1.2));
            return Self::orbit(0.4 + 0.25 * since, lerp(14.0, 40.0, e), lerp(1.6, 3.2, e), lerp(9.0, 7.5, e), lerp(1.1, 0.9, e), 0.04 * (1.0 - e));
        }
        let second = part == Part::Drop2;
        let shots = if second { 6 } else { 4 };
        let s = (n + if second { 3 } else { 0 }).rem_euclid(shots);
        match s {
            // Hero: low over the lake, looking up, pushing in.
            0 => Self::orbit(0.55 - 0.1 * k, lerp(30.0, 24.0, k), 0.9, 8.0, 0.98, 0.0),
            // Profile: the blade side-on, the camera tracking along the lake.
            1 => Rig { pos: vec3(48.0, 4.0, lerp(-18.0, 8.0, k)), target: vec3(0.0, 3.0, -4.0), roll: -0.03, fov: 0.8 },
            // Behind the blade: lit straight on by the burst, the lake mirror behind.
            2 => Rig { pos: vec3(lerp(14.0, 6.0, k), 3.5, -48.0), target: vec3(0.0, 3.0, -2.0), roll: 0.02, fov: 0.85 },
            // Top-down, turning.
            3 => Rig { pos: vec3(0.01, 44.0 - 6.0 * k, 10.0), target: vec3(0.0, 2.0, -4.0), roll: 0.4 + 0.5 * k + 0.05 * t.sin(), fov: 0.9 },
            // Through the shard ring, racing round.
            4 => Self::orbit(-1.0 + 0.9 * k, 26.0, 2.2, 7.0, 1.0, 0.06 * (k * PI).sin()),
            // Close on the cut, the light pouring at the lens.
            _ => Self::orbit(0.12 + 0.05 * k, lerp(16.0, 12.0, k), lerp(5.0, 3.0, k), 5.0, 1.05, 0.0),
        }
    }

    fn rig(&self) -> Rig {
        let bar = self.bar_f(self.t);
        let (part, a, b, _) = part_at(bar);
        let r = self.rig_at(bar, self.t as f32);
        // Part changes outside the drops and holds glide over half a bar instead of cutting.
        let hard = is_drop(part) || is_hold(part) || matches!(part_at(a - 0.01).0, Part::Hold | Part::Hold2);
        if !hard && bar - a < 0.5 && a > -12.0 {
            let from = self.rig_at(a - 0.001, self.time_of_bar(a - 0.001) as f32);
            return Rig::mix(from, r, ease_in_out_cubic((bar - a) / 0.5));
        }
        let _ = b;
        r
    }

    // ------------------------------------------------------------ drawing the world

    pub fn warm_step(&mut self, g: &Gfx, budget_ms: f32) {
        let (w, h) = g.scene_size();
        let want = (((w * 0.8) as u32).max(64), ((h * 0.8) as u32).max(64));
        if want != self.rt_size {
            self.rt_size = want;
            let rt = render_target_ex(want.0, want.1, RenderTargetParams { sample_count: 4, depth: true });
            rt.texture.set_filter(FilterMode::Linear);
            self.rt = Some(rt);
        }
        let t0 = get_time();
        while let Some((f, chars, k)) = self.warm.pop() {
            draw::warm(g, f, &chars, k);
            if ((get_time() - t0) * 1000.0) as f32 > budget_ms {
                break;
            }
        }
    }

    fn render(&self, g: &Gfx, rt: &RenderTarget, rig: &Rig) {
        let aspect = g.vw / g.vh;
        let vp = Mat4::from_scale(vec3(1.0, -1.0, 1.0)) * rig.proj_view(aspect);
        let eye = rig.pos;
        let bar = self.bar_f(self.t);
        let (part, pa, _, _) = part_at(bar);
        let (ma, mb) = self.blade_models();
        let edge = 0.35 + 0.9 * self.kick * self.color_amt + 0.6 * self.hit + if is_hold(part) { 0.9 } else { 0.0 };
        let mut pieces = vec![
            Piece { mesh: 0, model: ma, edge, rim: 0.25 + 0.5 * self.burst, alpha: 1.0 },
            Piece { mesh: 1, model: mb, edge, rim: 0.25 + 0.5 * self.burst, alpha: 1.0 },
        ];
        let mut shard_tops = Vec::new();
        for i in 0..N_SHARDS {
            let (m, up) = self.shard(i);
            if up > 0.01 {
                pieces.push(Piece { mesh: 2, model: m, edge: 0.3 + 0.8 * self.kick * self.color_amt, rim: 0.4, alpha: 1.0 });
                shard_tops.push((m.transform_point3(vec3(-0.6, 4.4, 0.0)), up));
            }
        }
        let ring = |(kt, ks): (f64, f32)| {
            let d = (self.t - kt) as f32;
            if d < 0.0 || d > 6.0 {
                (0.0, 0.0)
            } else {
                (1.5 + d * 15.0, ks * (-d * 0.9).exp() * (0.35 + 0.65 * self.color_amt + 0.3 * self.energy))
            }
        };
        let frame = defgl::Frame {
            view_proj: vp,
            eye,
            time: self.t as f32,
            burst_pos: BURST_POS,
            burst: self.burst,
            energy: self.energy,
            drain: self.drain,
            flash: 0.0,
            hot: HOT,
            deep: DEEP,
            ray_turn: self.t as f32 * 0.05,
            rings: [ring(self.rings[0]), ring(self.rings[1])],
            pool: 0.12 + 0.3 * self.burst + 0.5 * self.kick * self.color_amt,
            fog: mix(INK, DEEP, 0.5),
            fog_density: 0.008,
        };
        if let Some(gpu) = &self.gpu {
            gpu.draw(rt.render_pass.raw_miniquad_id(), &frame, &pieces);
        } else {
            set_camera(&crate::gfx::rt_cam(rt, g.vw, g.vh));
            clear_background(INK);
            draw::grad_v(Rect::new(0.0, 0.0, g.vw, g.vh), DEEP, INK);
        }
        // ---- light on top, depth-tested against the GPU pass
        set_camera(&Cam { m: vp, pass: Some(rt.render_pass.clone()) });
        let (right, upv) = rig.basis();
        gl_use_material(&self.mat_add);
        let mut b = Batch::new(None);
        let white_hot = mix(HOT, PEACH, 0.7);
        // The edges of the slabs burn.
        for (m, p, d) in [(ma, SLAB_A, DEPTH_A), (mb, SLAB_B, DEPTH_B)] {
            let w = |q: Vec2, z: f32| m.transform_point3(vec3(q.x, q.y, z));
            // Only the face toward the camera's side burns; the rest stays a dark mass.
            let c = alpha(mix(HOT, PEACH, 0.35), (0.12 + 0.45 * edge).min(0.9));
            let z = if eye.z > -4.0 { d * 0.5 } else { -d * 0.5 };
            for i in 0..4 {
                b.line(w(p[i], z), w(p[(i + 1) % 4], z), 0.05 + 0.05 * self.kick * self.color_amt, c, c, eye);
            }
        }
        // The cut: a white-hot seam, and light through it toward the camera.
        let sep = self.separation();
        let cut_light = (self.burst * (0.5 + 2.5 * sep)).min(2.0) + if is_hold(part) { 0.6 } else { 0.0 };
        let toward = (eye - BURST_POS).normalize_or_zero();
        let mut prev: Option<Vec3> = None;
        for i in 0..=16 {
            let y = 0.2 + 7.6 * i as f32 / 16.0;
            let p = self.cut_point(y);
            if let Some(q) = prev {
                let c = alpha(white_hot, (0.4 * cut_light).min(1.0));
                b.line(q, p, 0.12 + 0.3 * sep, c, c, eye);
            }
            prev = Some(p);
            if i % 2 == 0 && cut_light > 0.05 && !is_hold(part) {
                let len = 16.0 + 14.0 * self.burst;
                let a0 = alpha(mix(HOT, PEACH, 0.5), 0.09 * cut_light);
                b.beam(p, p + toward * len + upv * (y - 4.0) * 0.4, 0.15 + sep * 0.5, 2.4 + 3.0 * sep, a0, alpha(HOT, 0.0), eye);
            }
        }
        // Shockwaves across the lake when a drop lands (and smaller ones on the phrases).
        for (bb, big) in DROPS.iter().map(|b| (*b, true)).chain(PHRASES.iter().map(|b| (*b, false))) {
            let d = (self.t - self.time_of_bar(bb)) as f32;
            if !(0.0..2.4).contains(&d) {
                continue;
            }
            let f = 1.0 - d / 2.4;
            let r0 = 2.0 + d * if big { 60.0 } else { 40.0 };
            let w = if big { 4.0 } else { 2.0 } * f + 0.8;
            let segs = 96;
            let c = alpha(mix(HOT, PEACH, 0.4), (if big { 0.8 } else { 0.45 }) * f * f);
            for i in 0..segs {
                let a0 = i as f32 / segs as f32 * TAU;
                let a1 = (i + 1) as f32 / segs as f32 * TAU;
                let pt = |a: f32, r: f32| vec3(a.cos() * r, 0.06, a.sin() * r - 4.0);
                b.quad([pt(a0, r0), pt(a1, r0), pt(a1, r0 - w), pt(a0, r0 - w)], [c, c, alpha(c, 0.0), alpha(c, 0.0)]);
            }
        }
        // Lasers from the shards in the second drop, sweeping the sky.
        if part == Part::Drop2 && !shard_tops.is_empty() {
            let on = ease_out_cubic(clamp01((bar - pa) / 0.5)) * if self.calm { 0.5 } else { 1.0 };
            let tt = self.t as f32;
            for (i, (top, up)) in shard_tops.iter().enumerate() {
                let fi = i as f32;
                let tgt = vec3((tt * 0.6 + fi * 0.9).sin() * 70.0, 34.0 + 22.0 * (tt * 0.45 + fi * 1.7).sin(), -90.0 + 30.0 * (tt * 0.3 + fi).cos());
                let pulse = 0.55 + 0.45 * self.kick;
                let a = on * up * pulse;
                b.line(*top, tgt, 0.9, alpha(HOT, 0.1 * a), alpha(HOT, 0.0), eye);
                b.line(*top, tgt, 0.14, alpha(white_hot, 0.75 * a), alpha(white_hot, 0.05 * a), eye);
            }
        }
        // Sparks off the cut on the snares.
        for s in &self.sparks {
            let f = 1.0 - s.life / s.max;
            let tail = s.pos - s.vel.normalize_or_zero() * (0.6 + s.vel.length() * 0.05);
            b.line(tail, s.pos, 0.07, alpha(HOT, 0.0), alpha(PEACH, 0.9 * f), eye);
        }
        b.flush();
        // Glow sprites: the burst's heart, the shard tips.
        let mut gb = Batch::new(Some(g.tex_glow.clone()));
        let bp = BURST_POS;
        gb.sprite(bp, 14.0 + 16.0 * self.burst, alpha(mix(HOT, PEACH, 0.6), 0.35 * self.burst), right, upv, 1.0);
        gb.sprite(bp, 5.0 + 4.0 * self.kick, alpha(PEACH, 0.6 * self.burst), right, upv, 1.0);
        for (top, up) in &shard_tops {
            gb.sprite(*top, 0.9 + 0.6 * self.kick * self.color_amt, alpha(mix(HOT, PEACH, 0.5), 0.5 * up), right, upv, 1.0);
        }
        gb.flush();
        // ---- the liquid drops: glossy bodies, then their highlights
        gl_use_material(&self.mat_alpha);
        let body_c = mix(mix(BLOOD, HOT, 0.25 + 0.35 * self.burst), hex(0x5a4a4c), self.drain * 0.7);
        let mut db = Batch::new(Some(g.tex_sphere.clone()));
        let fade = |d: &Drop| clamp01(d.life / 0.6).min(clamp01((d.max - d.life) / 0.5));
        let near = |d: &Drop| clamp01(((d.pos - eye).length() - 3.0) / 6.0);
        for d in &self.drops {
            let (axis, perp, st) = Self::streak(d.vel, right, upv);
            db.sprite(d.pos, d.r, alpha(body_c, fade(d) * near(d)), axis, perp, st);
        }
        db.flush();
        gl_use_material(&self.mat_add);
        let mut sb = Batch::new(Some(g.tex_spec.clone()));
        let spec_c = mix(PEACH, CORAL, 0.3 + 0.4 * self.drain);
        let spec_a = 0.45 + 0.6 * self.burst.min(1.2);
        for d in &self.drops {
            let (axis, perp, st) = Self::streak(d.vel, right, upv);
            sb.sprite(d.pos, d.r, alpha(spec_c, spec_a * fade(d) * near(d)), axis, perp, st);
        }
        sb.flush();
        gl_use_default_material();
    }

    /// Screen-space stretch of a moving drop: (long axis, short axis, stretch).
    fn streak(vel: Vec3, right: Vec3, up: Vec3) -> (Vec3, Vec3, f32) {
        let (vr, vu) = (vel.dot(right), vel.dot(up));
        let sp = (vr * vr + vu * vu).sqrt();
        if sp < 0.5 {
            return (right, up, 1.0);
        }
        let axis = (right * vr + up * vu) / sp;
        let perp = (right * (-vu) + up * vr) / sp;
        (axis, perp, 1.0 + (sp * 0.05).min(2.2))
    }

    /// The world layer behind the court.
    pub fn draw_world(&self, g: &Gfx, _proj: &dyn Fn(Vec3) -> (Vec2, f32), _time: f32, _pulse: f32, _title: &str, _artist: &str) {
        let Some(rt) = &self.rt else { return };
        let (vw, vh) = (g.vw, g.vh);
        let rig = self.rig();
        self.render(g, rt, &rig);
        g.upright_scene();
        draw_rectangle(-400.0, -400.0, vw + 800.0, vh + 800.0, INK);
        let full = DrawTextureParams { dest_size: Some(vec2(vw, vh)), ..Default::default() };
        // Chromatic split on the impacts: the red channel slides out and snaps back.
        let ab = if self.calm { self.aberr * 0.3 } else { self.aberr };
        if ab > 0.01 {
            draw_texture_ex(&rt.texture, 0.0, 0.0, Color::new(0.0, 1.0, 1.0, 1.0), full.clone());
            g.additive(true);
            let dx = 14.0 * ab * ab;
            draw_texture_ex(&rt.texture, -dx, 0.0, Color::new(1.0, 0.0, 0.0, 1.0), full);
            g.additive(false);
        } else {
            draw_texture_ex(&rt.texture, 0.0, 0.0, WHITE, full);
        }
        // Vignette, warm at the edges.
        let e = 260.0;
        let vc = alpha(INK, 0.75);
        draw::grad_v(Rect::new(-50.0, -50.0, vw + 100.0, e), vc, alpha(INK, 0.0));
        draw::grad_v(Rect::new(-50.0, vh - e + 50.0, vw + 100.0, e), alpha(INK, 0.0), vc);
        draw::grad_h(Rect::new(-50.0, -50.0, e, vh + 100.0), vc, alpha(INK, 0.0));
        draw::grad_h(Rect::new(vw - e + 50.0, -50.0, e, vh + 100.0), alpha(INK, 0.0), vc);
        // The breakdown and the frozen bars close in from the edges.
        if self.letterbox > 0.01 {
            let k = ease_in_out_cubic(self.letterbox);
            let e2 = vw * 0.32;
            let c = alpha(BLACK, 0.7 * k);
            draw::grad_h(Rect::new(-50.0, -50.0, e2, vh + 100.0), c, alpha(BLACK, 0.0));
            draw::grad_h(Rect::new(vw - e2 + 50.0, -50.0, e2, vh + 100.0), alpha(BLACK, 0.0), c);
            draw::grad_v(Rect::new(-50.0, -50.0, vw + 100.0, vh * 0.3), c, alpha(BLACK, 0.0));
        }
        // White on the impacts and cuts.
        if self.flash > 0.0 {
            g.additive(true);
            let k = if self.calm { 0.07 } else { 0.42 };
            draw_rectangle(-200.0, -200.0, vw + 400.0, vh + 400.0, alpha(mix(PEACH, WHITE, 0.5), self.flash * self.flash * k));
            g.additive(false);
        }
    }

    // ------------------------------------------------------------ titles

    /// No sung words: the title is the lyric. It sharpens out of a blur in the intro, flickers
    /// on the frozen bars, slams in on the drops; the credit card closes the song.
    pub fn draw_lyrics(&self, g: &Gfx, _proj: &dyn Fn(Vec3) -> (Vec2, f32), t: f64, _time: f32) {
        let (vw, vh) = (g.vw, g.vh);
        let bar = self.bar_f(t);
        let (part, _, _, k) = part_at(bar);
        let word = self.title.to_uppercase();
        g.punch_scene();
        let cx = vw / 2.0;
        // Intro: indefinite → definite.
        if (-1.0..7.0).contains(&bar) {
            let sharp = ease_in_out_cubic(clamp01((bar - 0.5) / 4.0));
            let a = clamp01((bar + 1.0) / 1.5) * (1.0 - clamp01((bar - 5.6) / 1.2));
            let y = vh * 0.3;
            let spread = 46.0 * (1.0 - sharp);
            for i in 0..6 {
                let fi = i as f32;
                let ang = fi * 1.9 + t as f32 * 0.7;
                let off = vec2(ang.cos(), ang.sin() * 0.4) * spread;
                draw::text_t(g, F::Disp(KRONA), &word, cx + off.x, y + off.y, 86.0, 0.14 + 0.25 * (1.0 - sharp), alpha(HOT, a * 0.16 * (1.0 - sharp * 0.6)), Align::Center);
            }
            draw::text_t(g, F::Disp(KRONA), &word, cx, y, 86.0, 0.14, alpha(PEACH, a * sharp), Align::Center);
            let la = a * clamp01((bar - 2.5) / 1.0);
            draw::text_t(g, F::Disp(AUDIOWIDE), &self.artist.to_uppercase(), cx, y + 74.0, 20.0, 0.6, alpha(CORAL, la * 0.85), Align::Center);
        }
        // Frozen bars: the word flickers in outline, waiting.
        if is_hold(part) {
            let flick = if self.calm { 0.6 } else if ((t * 14.0) as i64) % 3 == 0 { 0.25 } else { 0.85 };
            let s = 1.0 + 0.06 * k;
            draw::text_t(g, F::Disp(KRONA), &word, cx, vh * 0.42, 120.0 * s, 0.1 + 0.1 * k, alpha(HOT, 0.5 * flick), Align::Center);
            draw::text_t(g, F::Disp(KRONA), &word, cx, vh * 0.42, 120.0 * s, 0.1 + 0.1 * k, alpha(PEACH, 0.12 * flick), Align::Center);
        }
        // The drops: the word lands, huge, and breaks apart.
        for d in DROPS {
            let since = bar - d;
            if !(0.0..1.6).contains(&since) {
                continue;
            }
            let land = ease_out_cubic(clamp01(since / 0.12));
            let out = clamp01((since - 0.9) / 0.7);
            let s = lerp(1.7, 1.0, land) * (1.0 + 0.25 * out);
            let a = land * (1.0 - out);
            let y = vh * 0.42;
            let split = 18.0 * (1.0 - land) + 40.0 * out;
            if !self.calm {
                draw::text_t(g, F::Disp(KRONA), &word, cx - split, y, 150.0 * s, 0.08 + 0.3 * out, alpha(HOT, a * 0.7), Align::Center);
                draw::text_t(g, F::Disp(KRONA), &word, cx + split, y, 150.0 * s, 0.08 + 0.3 * out, alpha(CORAL, a * 0.5), Align::Center);
            }
            draw::text_t(g, F::Disp(KRONA), &word, cx, y, 150.0 * s, 0.08 + 0.3 * out, alpha(PEACH, a), Align::Center);
        }
        // The end: the credit (CC BY asks for it).
        if bar > 129.0 {
            let a = ease_out_cubic(clamp01((bar - 129.0) / 1.5));
            let y = vh * 0.36;
            draw::text_t(g, F::Disp(KRONA), &word, cx, y, 96.0, 0.14, alpha(PEACH, a), Align::Center);
            draw::text_t(g, F::Disp(AUDIOWIDE), &self.artist.to_uppercase(), cx, y + 78.0, 22.0, 0.6, alpha(CORAL, a * 0.9), Align::Center);
            draw::text_t(g, F::Disp(AUDIOWIDE), "CC BY 3.0", cx, y + 116.0, 14.0, 0.5, alpha(CORAL, a * 0.55), Align::Center);
        }
        g.resume_scene();
    }

    pub fn word_hits(&self, _t0: f64, _t1: f64) -> Vec<(bool, bool)> {
        Vec::new()
    }

    // ------------------------------------------------------------ court, balls, HUD

    pub fn skin(&self) -> super::visualizer::Skin {
        super::visualizer::Skin {
            digits: F::Disp(RUBIK_MONO),
            digit_scale: 0.74,
            label: F::Disp(AUDIOWIDE),
            title: F::Disp(KRONA),
            judge: F::Disp(KRONA),
            judge_scale: 0.72,
            streak: "COMBO",
            life: "HP",
            drive: "DRIVE",
            top: PEACH,
            bottom: mix(HOT, EMBER, 0.3),
            shade: DEEP,
            bar: HOT,
            bar_off: alpha(PEACH, 0.1),
            drive_col: EMBER,
            perfect: (mix(LEFT, PEACH, 0.45), mix(RIGHT, PEACH, 0.45)),
            great: EMBER,
            good: CORAL,
            miss: hex(0x8c8c96),
        }
    }

    /// Balls take the colour of the half they land in: crimson left, ember right.
    pub fn ball_color(&self, kind: crate::chart::NoteKind, x: f32) -> Option<Color> {
        use crate::chart::NoteKind as K;
        let side = if x < -0.07 {
            LEFT
        } else if x > 0.07 {
            RIGHT
        } else {
            mix(LEFT, RIGHT, (x + 0.07) / 0.14)
        };
        match kind {
            K::Tap | K::Curve | K::Slide => Some(side),
            K::Chain => Some(mix(side, PEACH, 0.4)),
            K::Smash => Some(SMASH),
            _ => None,
        }
    }

    pub fn shard_color(&self, idx: u8, n: u8) -> Color {
        match (n, idx) {
            (2, 0) => LEFT,
            (2, _) => RIGHT,
            (_, 0) => LEFT,
            (_, 1) => PEACH,
            _ => RIGHT,
        }
    }

    /// Drops of the liquid: a dark glossy body, a hot rim, a sharp highlight. Smash balls wear
    /// two blade slashes; chains are small bright beads.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_ball(&self, g: &Gfx, c: Vec2, r: f32, col: Color, kind: crate::chart::NoteKind, fade: f32, spin: f32) -> bool {
        use crate::chart::NoteKind as K;
        match kind {
            K::Chain => {
                g.additive(true);
                draw::glow_raw(g, c, r * 3.4, alpha(col, 0.5 * fade));
                g.additive(false);
                draw::disc(c, r * 0.95, alpha(mix(col, WHITE, 0.5), fade), 16);
                draw::ring(c, r * 0.95, (r * 0.16).max(1.0), alpha(WHITE, 0.85 * fade), 16);
                true
            }
            K::Tap | K::Curve | K::Slide | K::Smash => {
                let smash = kind == K::Smash;
                g.additive(true);
                draw::glow_raw(g, c, r * if smash { 5.0 } else { 3.2 }, alpha(col, 0.55 * fade));
                g.additive(false);
                let d = r * 2.0;
                let body = mix(BLOOD, col, 0.6);
                draw_texture_ex(&g.tex_sphere, c.x - r, c.y - r, alpha(body, fade), DrawTextureParams { dest_size: Some(vec2(d, d)), ..Default::default() });
                g.additive(true);
                draw_texture_ex(&g.tex_spec, c.x - r, c.y - r, alpha(PEACH, 0.95 * fade), DrawTextureParams { dest_size: Some(vec2(d, d)), ..Default::default() });
                draw::ring(c, r * 0.97, (r * 0.12).max(1.3), alpha(mix(col, PEACH, 0.3), 0.95 * fade), 28);
                g.additive(false);
                if smash {
                    // Two slashes turning around it, like the blade.
                    for s in [0.0f32, PI] {
                        let a = spin * 0.6 + s;
                        let dir = vec2(a.cos(), a.sin());
                        let nrm = vec2(-dir.y, dir.x);
                        let o = c + nrm * r * 1.55;
                        let (l, w) = (r * 1.2, r * 0.22);
                        let sk = dir * r * 0.35;
                        let pts = [o - dir * l - nrm * w + sk, o + dir * l - nrm * w + sk, o + dir * l + nrm * w - sk, o - dir * l + nrm * w - sk];
                        draw::poly(&pts, alpha(mix(col, WHITE, 0.25), fade));
                        draw::outline(&pts, (r * 0.08).max(1.0), alpha(WHITE, 0.9 * fade), true);
                    }
                } else if kind == K::Curve {
                    draw::arc(c, r * 1.45, (r * 0.1).max(1.0), spin, spin + PI * 1.2, alpha(col, 0.8 * fade), 18);
                }
                true
            }
            _ => false,
        }
    }

    pub fn set_calm(&mut self, calm: bool) {
        self.calm = calm;
    }

    pub fn set_note_times(&mut self, mut times: Vec<f64>) {
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        self.note_ts = times;
    }

    /// No ball has to be caught in [a, b].
    fn ball_free(&self, a: f64, b: f64) -> bool {
        let i = self.note_ts.partition_point(|t| *t < a);
        self.note_ts.get(i).map(|t| *t > b).unwrap_or(true)
    }

    /// PERFECT SECTION: the blade flares white and the cut bleeds a fountain of drops.
    pub fn on_perfect_section(&mut self) {
        self.hit = 1.0;
        self.flash = self.flash.max(0.35);
        self.aberr = self.aberr.max(0.4);
        self.spray(160, 1.5);
    }

    /// A catch: the blade's edges flare and the cut throws a few drops.
    pub fn on_hit(&mut self, x: f32, strength: f32) {
        self.hit = self.hit.max(strength);
        self.hit_x = x;
        let n = (strength * 4.0) as usize;
        if self.drops.len() + n < MAX_DROPS {
            self.spray(n, 0.8);
        }
    }

    /// Chains in flight: strung on a thread of liquid light.
    pub fn draw_chain_links(&self, g: &Gfx, beads: &[(Vec2, f32, Color, f32, f64)], time: f32) {
        g.additive(true);
        for w in beads.windows(2) {
            let (a, ra, ca, fa, ta) = w[0];
            let (b, rb, cb, fb, tb) = w[1];
            if tb - ta > 0.27 || (b - a).length() < 1.0 {
                continue;
            }
            let dir = (b - a).normalize_or_zero();
            let nrm = vec2(-dir.y, dir.x);
            let f = fa.min(fb);
            for (wk, al, white) in [(1.3f32, 0.16f32, false), (0.42, 0.55, false), (0.14, 0.9, true)] {
                let (wa, wb) = (ra * wk, rb * wk);
                let (c0, c1) = if white { (PEACH, PEACH) } else { (ca, cb) };
                draw::quad([a + nrm * wa, b + nrm * wb, b - nrm * wb, a - nrm * wa], [alpha(c0, al * f), alpha(c1, al * f), alpha(c1, al * f), alpha(c0, al * f)]);
            }
        }
        if let Some((c, r, col, f, _)) = beads.first() {
            let pulse = 1.0 + 0.15 * (time * 12.0).sin();
            draw::ring(*c, r * 2.1 * pulse, (r * 0.18).max(1.2), alpha(mix(*col, PEACH, 0.4), 0.7 * f), 24);
        }
        g.additive(false);
    }

    /// Slide trail: a channel of molten red with bright banks and drops running in.
    pub fn draw_slide(&self, g: &Gfx, pts: &[Vec2], ws: &[f32], time: f32) {
        if pts.len() < 2 {
            return;
        }
        let n = pts.len();
        let fade = |i: usize| 1.0 - 0.55 * i as f32 / (n - 1) as f32;
        let spill: Vec<f32> = ws.iter().map(|w| w * 2.5).collect();
        let core: Vec<f32> = ws.iter().map(|w| w * 0.16).collect();
        let cs = |c: Color, a: f32| -> Vec<Color> { (0..n).map(|i| alpha(c, a * fade(i))).collect() };
        g.additive(true);
        draw::ribbon(pts, &spill, &cs(HOT, 0.12));
        draw::ribbon(pts, ws, &cs(mix(HOT, EMBER, 0.4), 0.34));
        draw::ribbon(pts, &core, &cs(PEACH, 0.85));
        for side in [-1.0f32, 1.0] {
            let mut e = Vec::with_capacity(n);
            for i in 0..n {
                let d = if i + 1 < n { pts[i + 1] - pts[i] } else { pts[i] - pts[i - 1] };
                let nr = vec2(-d.y, d.x).normalize_or_zero();
                e.push(pts[i] + nr * ws[i] * side);
            }
            let ew: Vec<f32> = ws.iter().map(|w| (w * 0.08).max(0.8)).collect();
            draw::ribbon(&e, &ew, &cs(CORAL, 0.75));
        }
        let step = 3.0f32;
        let mut f = (time * 9.0).rem_euclid(step);
        while f < (n - 1) as f32 {
            let i = f.floor() as usize;
            let u = f - i as f32;
            let p = pts[i] + (pts[i + 1] - pts[i]) * u;
            let w = ws[i] + (ws[i + 1] - ws[i]) * u;
            draw::glow_raw(g, p, w * 0.9, alpha(PEACH, 0.5 * fade(i)));
            f += step;
        }
        g.additive(false);
    }

    /// The court is a strip of the lake: red light pooled at the near end, burning rails, and a
    /// ring running up the court from the paddle on every kick.
    pub fn draw_court(&self, g: &Gfx, pf: &dyn Fn(f32, f32) -> Vec2, t: f64, near: f32) {
        g.additive(true);
        let q = [pf(-1.08, 1.0), pf(1.08, 1.0), pf(1.08, -0.18), pf(-1.08, -0.18)];
        let far = alpha(HOT, 0.012);
        let close = alpha(HOT, 0.07 + 0.06 * self.color_amt);
        draw::quad(q, [far, far, close, close]);
        let q = [pf(-1.08, -0.18), pf(1.08, -0.18), pf(1.08, near), pf(-1.08, near)];
        draw::quad(q, [close; 4]);
        // Rails.
        let boost = 1.0 + 1.5 * self.kick * self.color_amt;
        for u in [-1.08f32, 1.08] {
            let (a, b) = (pf(u, 1.0), pf(u, -0.18));
            for (w, al, c) in [(10.0, 0.08, HOT), (2.2, 0.55, mix(HOT, PEACH, 0.5))] {
                let (an, af) = ((al * boost).min(1.0), al * 0.25 * boost);
                draw::quad([a - vec2(w * 0.2, 0.0), a + vec2(w * 0.2, 0.0), b + vec2(w, 0.0), b - vec2(w, 0.0)], [alpha(c, af), alpha(c, af), alpha(c, an), alpha(c, an)]);
            }
        }
        // A ring up the court on each kick.
        let pd = ((t - self.kick_t) / 0.45) as f32;
        if (0.0..1.0).contains(&pd) {
            let al = 0.5 * (1.0 - pd) * self.kick_s.sqrt() * (0.4 + 0.6 * self.color_amt);
            let (a, b) = (pf(-1.08, pd), pf(1.08, pd));
            let (a2, b2) = (pf(-1.08, pd - 0.035), pf(1.08, pd - 0.035));
            draw::quad([a, b, b2, a2], [alpha(PEACH, al * 0.4), alpha(PEACH, al * 0.4), alpha(HOT, al), alpha(HOT, al)]);
        }
        // Spectrum embers along the near edge.
        for i in 0..24 {
            let u = -1.0 + 2.0 * (i as f32 + 0.5) / 24.0;
            let band = (i * BANDS / 24).min(BANDS - 1);
            let v = self.spectrum[band];
            if v < 0.15 {
                continue;
            }
            let p = pf(u, -0.05 + 0.06 * v);
            draw::glow_raw(g, p, 10.0 + 18.0 * v, alpha(mix(HOT, PEACH, v * 0.5), 0.25 * v));
        }
        g.additive(false);
    }

    /// Court camera for this moment (`turns`: 0 calm, 1 up to 45°, 2 the full show).
    pub fn court_cam(&self, cine: bool, turns: u8) -> super::visualizer::CamFx {
        let bar = self.bar_f(self.t);
        let (part, a, _, k) = part_at(bar);
        let tt = self.t as f32;
        let amp = if cine { 1.6 } else { 1.0 };
        let (mut yaw, lift, mut dolly) = match part {
            Part::Intro => ((tt * 0.2).sin() * 0.04, 0.2 * (1.0 - clamp01(bar / 6.0)), 0.3 * (1.0 - ease_out_cubic(clamp01(bar / 6.0)))),
            Part::Theme | Part::Theme2 | Part::Wake => ((tt * 0.3).sin() * 0.05, 0.03 * (tt * 0.4).sin(), 0.0),
            Part::Build | Part::Build2 => ((tt * 0.4).sin() * 0.05, 0.05 * k, -0.06 * k),
            Part::Roll | Part::Roll2 => ((tt * 0.6).sin() * 0.04, 0.05, -0.06 - 0.1 * k),
            Part::Hold | Part::Hold2 => (0.0, 0.08 + 0.08 * k, -0.18 - 0.08 * k),
            Part::Drop | Part::Drop2 => ((tt * 0.5).sin() * 0.04, -0.03, -0.05),
            Part::Break => ((tt * 0.15).sin() * 0.08, 0.22, 0.24),
            _ => ((tt * 0.2).sin() * 0.05, 0.05, 0.05),
        };
        let mut roll = match part {
            Part::Drop | Part::Drop2 => 3.0 * (bar * PI).sin(),
            Part::Break => 1.5 * (tt * 0.25).sin(),
            _ => 1.2 * (tt * 0.45).sin(),
        };
        let mut flip = 1.0f32;
        let since = |x: f64| (self.t - x) as f32;
        // Drops and phrases: a punch in.
        for b in DROPS.iter().chain(PHRASES.iter()) {
            let d = since(self.time_of_bar(*b));
            if (0.0..1.0).contains(&d) {
                let big = DROPS.contains(b);
                dolly -= (if big { 0.34 } else { 0.16 }) * (-d * 5.0).exp();
                roll += (if big { 5.0 } else { 2.5 }) * (-d * 4.0).exp() * (d * 20.0).sin();
            }
        }
        // ULTRA: a barrel roll through each frozen bar; upside down for two bars of the last drop.
        if turns >= 2 {
            if is_hold(part) {
                roll += 360.0 * ease_in_out_cubic(k);
            }
            for (f0, f1) in FLIPS {
                let (t0, t1) = (self.time_of_bar(f0), self.time_of_bar(f1));
                let x = ease_in_out_cubic(clamp01(since(t0 - 0.15) / 0.4)) - ease_in_out_cubic(clamp01(since(t1) / 0.4));
                if x > 0.0 {
                    flip = (PI * x).cos();
                }
            }
        } else {
            // Quick flips where no ball has to be caught (show.json's flips).
            for q in &self.quick_flips() {
                let d = since(*q);
                if (0.0..super::splitscreen::QUICK_FLIP).contains(&d) && self.ball_free(*q - 0.12, *q + super::splitscreen::QUICK_FLIP as f64 + 0.12) {
                    flip = (2.0 * PI * ease_in_out_cubic(d / super::splitscreen::QUICK_FLIP)).cos();
                }
            }
        }
        match turns {
            0 => {
                roll = 1.0 * (tt * 0.35).sin();
                flip = 1.0;
                yaw *= 0.6;
            }
            1 => roll = roll.clamp(-45.0, 45.0),
            _ => {}
        }
        let _ = a;
        super::visualizer::CamFx { yaw: yaw * amp, lift: lift * amp, dolly: dolly * amp, roll, flip }
    }

    /// Quick flips (below ULTRA): show.json's, or the frozen bars' second half.
    fn quick_flips(&self) -> Vec<f64> {
        if self.flips.is_empty() {
            vec![self.time_of_bar(31.4), self.time_of_bar(95.4)]
        } else {
            self.flips.clone()
        }
    }
}
