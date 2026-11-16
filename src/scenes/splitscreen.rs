//! SplitScreen visualizer (song mode `"splitscreen"`, made for South Arcade's "SplitScreen").
//!
//! Two players, one screen. The sky is a real 3D world (GPU meshes with a depth buffer):
//! a pair of glass angel wings over an endless neon floor, a halo spinning like a loading
//! ring, glass pylons and drifting feathers. Every pane of the split screen is that world
//! seen through its own camera, rendered into its own target and stitched along a seam that
//! tears open, rotates, slams shut on the drops and splits into four on the bridge.
//! The lyrics are split by the same seam: verses type themselves out, the refrain arrives as
//! an in-game chat, the chorus slams one extruded word at a time, and "(just send the
//! invite)" is a notification card.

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

// ---------------------------------------------------------------- palette

const NAVY: Color = hex(0x02040d);
const DEEP: Color = hex(0x061538);
const COBALT: Color = hex(0x1748ff);
const AZURE: Color = hex(0x2e8dff);
const CYAN: Color = hex(0x63e4ff);
const ICE: Color = hex(0xdaf6ff);
/// Player one (left) and player two (right).
pub const P1: Color = hex(0x39c6ff);
pub const P2: Color = hex(0x8f7dff);
/// Smash balls stay pink-magenta (players know them by colour), cooled toward the palette.
const SMASH: Color = hex(0xff4fd2);
/// Comet: glow, core, trail head, trail end — an ice comet instead of fire.
pub const COMET_COLS: [Color; 4] = [hex(0x63e4ff), hex(0xf2fcff), hex(0xe8fbff), hex(0x1748ff)];

// Display faces (gfx::Fonts::display).
const AUDIOWIDE: u8 = 0;
const BUNGEE: u8 = 2;
const KRONA: u8 = 5;
const PRESS: u8 = 10;
const SILK: u8 = 18;
const VT: u8 = 20;
const ZEN: u8 = 21;

// ---------------------------------------------------------------- song map (bars)

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Intro,
    Verse,
    /// Pre-chorus (losing all my grip ... just send the invite).
    Pre,
    /// Verse 2 over the full beat ("now I'm on the other side").
    Verse2,
    Refrain,
    Build,
    Chorus,
    Post,
    Bridge,
    Rise,
    Outro,
    Tail,
}

/// The song in bars of 4 beats (126.25 BPM, from the word timings): (from, to, part).
const PARTS: [(f32, f32, Part); 15] = [
    (0.0, 3.3, Part::Intro),
    (3.3, 11.7, Part::Verse),
    (11.7, 19.9, Part::Pre),
    (19.9, 27.0, Part::Refrain),
    (27.0, 28.0, Part::Build),
    (28.0, 35.7, Part::Chorus),
    (35.7, 43.6, Part::Verse2),
    (43.6, 51.0, Part::Refrain),
    (51.0, 52.0, Part::Build),
    (52.0, 59.7, Part::Chorus),
    (59.7, 67.0, Part::Post),
    (67.0, 74.9, Part::Bridge),
    (74.9, 83.0, Part::Rise),
    (83.0, 91.5, Part::Outro),
    (91.5, 200.0, Part::Tail),
];

fn part_at(bar: f32) -> (Part, f32, f32, f32) {
    for (a, b, p) in PARTS {
        if bar < b {
            return (p, a, b, clamp01((bar - a) / (b - a)));
        }
    }
    (Part::Tail, 99.0, 200.0, 1.0)
}

// ---------------------------------------------------------------- lyrics

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// Verses, pre-chorus, bridge: the line types itself out, split by the seam.
    Type,
    /// Refrain: in-game chat messages.
    Chat,
    /// Chorus: one giant extruded word at a time.
    Slam,
    /// Backing vocals: a notification card.
    Card,
}

#[derive(Clone)]
struct Word {
    t: f64,
    e: f64,
    text: String,
}

#[derive(Clone)]
struct Line {
    t: f64,
    end: f64,
    words: Vec<Word>,
    mode: Mode,
    sec: String,
}

fn load_lines(entry: &SongEntry) -> Vec<Line> {
    let Ok(s) = std::fs::read_to_string(entry.dir.join("lyrics.words.json")) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&s) else { return Vec::new() };
    let mut lines: Vec<Line> = Vec::new();
    let mut cur = u64::MAX;
    for w in v {
        let (Some(t), Some(l), Some(text)) = (w["t"].as_f64(), w["l"].as_u64(), w["w"].as_str()) else { continue };
        let e = w["e"].as_f64().unwrap_or(t + 0.35).max(t + 0.05);
        let backing = w["b"].as_bool().unwrap_or(false);
        let sec = w["s"].as_str().unwrap_or("verse").to_lowercase();
        if l != cur {
            cur = l;
            let mode = if backing {
                Mode::Card
            } else {
                match sec.as_str() {
                    "chorus" => Mode::Slam,
                    "refrain" => Mode::Chat,
                    _ => Mode::Type,
                }
            };
            lines.push(Line { t, end: e, words: Vec::new(), mode, sec });
        }
        let line = lines.last_mut().unwrap();
        line.end = line.end.max(e);
        line.words.push(Word { t, e, text: text.trim_matches(|c| c == '(' || c == ')').to_string() });
    }
    lines
}

/// Lyric moments the world reacts to.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kw {
    Online,
    Play,
    HighScore,
    Untouchable,
    Aim,
    TurnUp,
    Unstable,
}

/// (time, keyword) for every trigger word, plus the "stuck in between" time and the starts
/// of the "playing split screen tonight" lines.
fn find_cues(lines: &[Line]) -> (Vec<(f64, Kw)>, Option<f64>, Vec<f64>) {
    let mut kw = Vec::new();
    let mut between = None;
    let mut splits = Vec::new();
    for l in lines {
        let words: Vec<String> = l.words.iter().map(|w| clean(&w.text)).collect();
        for (i, w) in words.iter().enumerate() {
            let t = l.words[i].t;
            let prev = if i > 0 { words[i - 1].as_str() } else { "" };
            let k = match w.as_str() {
                "online" => Some(Kw::Online),
                "play" => Some(Kw::Play),
                "high" if words.get(i + 1).map(|n| n == "score").unwrap_or(false) => Some(Kw::HighScore),
                "untouchable" => Some(Kw::Untouchable),
                "aim" => Some(Kw::Aim),
                "up" if prev == "it" || prev == "turn" => Some(Kw::TurnUp),
                "unstable" => Some(Kw::Unstable),
                _ => None,
            };
            if let Some(k) = k {
                kw.push((t, k));
            }
            if w == "between" && between.is_none() {
                between = Some(t);
            }
        }
        let j = words.join(" ");
        if j.contains("split screen") || j.contains("splitscreen") {
            splits.push(l.t);
        }
    }
    (kw, between, splits)
}

fn clean(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

// ---------------------------------------------------------------- 3D helpers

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

fn mat3(blend: BlendState, depth_write: bool) -> Material {
    load_material(
        ShaderSource::Glsl { vertex: VERT, fragment: FRAG },
        MaterialParams {
            pipeline_params: PipelineParams { depth_test: Comparison::LessOrEqual, depth_write, color_blend: Some(blend), ..Default::default() },
            uniforms: vec![],
            textures: vec![],
        },
    )
    .unwrap_or_else(|e| panic!("splitscreen shader failed: {e:?}"))
}

fn vx(p: Vec3, c: Color) -> Vertex {
    Vertex {
        position: p,
        uv: vec2(0.5, 0.5),
        color: [(c.r.clamp(0.0, 1.0) * 255.0) as u8, (c.g.clamp(0.0, 1.0) * 255.0) as u8, (c.b.clamp(0.0, 1.0) * 255.0) as u8, (c.a.clamp(0.0, 1.0) * 255.0) as u8],
        normal: Vec4::ZERO,
    }
}

/// Triangle soup builder that flushes before macroquad's per-draw-call limits.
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
    fn quad(&mut self, p: [Vec3; 4], c: [Color; 4]) {
        self.room(4, 6);
        let k = self.v.len() as u16;
        for j in 0..4 {
            self.v.push(vx(p[j], c[j]));
        }
        self.i.extend_from_slice(&[k, k + 1, k + 2, k, k + 2, k + 3]);
    }
    fn quad_uv(&mut self, p: [Vec3; 4], uv: [Vec2; 4], c: Color) {
        self.room(4, 6);
        let k = self.v.len() as u16;
        for j in 0..4 {
            let mut v = vx(p[j], c);
            v.uv = uv[j];
            self.v.push(v);
        }
        self.i.extend_from_slice(&[k, k + 1, k + 2, k, k + 2, k + 3]);
    }
    fn tri(&mut self, p: [Vec3; 3], c: [Color; 3]) {
        self.room(3, 3);
        let k = self.v.len() as u16;
        for j in 0..3 {
            self.v.push(vx(p[j], c[j]));
        }
        self.i.extend_from_slice(&[k, k + 1, k + 2]);
    }
    /// Camera-facing line segment of world width `w`.
    fn line(&mut self, a: Vec3, b: Vec3, w: f32, ca: Color, cb: Color, eye: Vec3) {
        let d = b - a;
        let v = ((a + b) * 0.5 - eye).normalize_or_zero();
        let s = d.cross(v).normalize_or_zero() * (w * 0.5);
        self.quad([a - s, a + s, b + s, b - s], [ca, ca, cb, cb]);
    }
    /// Camera-facing square sprite.
    fn sprite(&mut self, c: Vec3, r: f32, col: Color, right: Vec3, up: Vec3) {
        let (x, y) = (right * r, up * r);
        self.quad_uv([c - x + y, c + x + y, c + x - y, c - x - y], [vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0)], col);
    }
}

/// Perspective camera rendering into a pane target (same conventions as gfx::world3d::Cam3).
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
    fn cam(&self, aspect: f32, pass: Option<RenderPass>) -> Cam {
        Cam { pos: self.pos, target: self.target, up: self.up(), fovy: self.fov, aspect, pass }
    }
    /// Screen-aligned right / up vectors in world space (for sprites).
    fn basis(&self) -> (Vec3, Vec3) {
        let f = (self.target - self.pos).normalize_or_zero();
        let u0 = self.up();
        let r = f.cross(u0).normalize_or_zero();
        (r, r.cross(f).normalize_or_zero() * -1.0)
    }
}

/// Like gfx::world3d::Cam3 (upright into our targets, +X to the right) with a far plane
/// that reaches the end of the avenue.
struct Cam {
    pos: Vec3,
    target: Vec3,
    up: Vec3,
    fovy: f32,
    aspect: f32,
    pass: Option<RenderPass>,
}

impl Cam {
    fn proj_view(&self) -> Mat4 {
        Mat4::from_scale(vec3(-1.0, 1.0, 1.0)) * Mat4::perspective_rh_gl(self.fovy, self.aspect, 0.1, 400.0) * Mat4::look_at_rh(self.pos, self.target, self.up)
    }
    fn project(&self, p: Vec3, vw: f32, vh: f32) -> Vec2 {
        let clip = self.proj_view() * p.extend(1.0);
        let w = clip.w.max(0.0001);
        let ndc = clip.truncate() / w;
        vec2((ndc.x + 1.0) * 0.5 * vw, (1.0 - ndc.y) * 0.5 * vh)
    }
    fn scale_at(&self, p: Vec3, vh: f32) -> f32 {
        let d = (p - self.pos).dot((self.target - self.pos).normalize()).max(0.05);
        vh / (2.0 * (self.fovy / 2.0).tan() * d)
    }
}

impl macroquad::camera::Camera for Cam {
    fn matrix(&self) -> Mat4 {
        Mat4::from_scale(vec3(1.0, -1.0, 1.0)) * self.proj_view()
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

// ---------------------------------------------------------------- wings

/// One feather in wing space (x out from the shoulder, y up, z back): base, direction, size.
#[derive(Clone, Copy)]
struct Feather {
    base: Vec3,
    dir: Vec3,
    len: f32,
    width: f32,
    /// 0 coverts (short, front) .. 2 primaries (long, back).
    row: u8,
    seed: f32,
}

/// The bone line of a wing (shoulder → tip), arcing up and out like the cover's wings.
fn bone(k: f32) -> Vec3 {
    // k 0..1 along the arm: up and out from the shoulder, the tip curling outward.
    let x = 0.3 + 5.6 * k + 1.2 * k * k * k;
    let y = 0.4 + 7.4 * k - 1.6 * k * k;
    let z = -0.6 * k;
    vec3(x, y, z)
}

fn build_feathers() -> Vec<Feather> {
    let mut out = Vec::new();
    // rows: (count, length range, droop) — primaries fan off the outer arm.
    let rows: [(usize, f32, f32, f32, f32); 3] = [(14, 1.4, 2.4, 0.26, -0.05), (16, 2.6, 4.4, 0.24, 0.1), (18, 3.6, 7.2, 0.22, 0.25)];
    for (ri, (n, l0, l1, w, back)) in rows.iter().enumerate() {
        for i in 0..*n {
            let k = (i as f32 + 0.5) / *n as f32;
            let base = bone(0.03 + 0.95 * k) + vec3(0.0, -0.2 * ri as f32, *back);
            // Inner feathers hang down, the outer ones sweep out and lift at the tip.
            let ang = lerp(-PI * 0.52, PI * 0.06, k.powf(1.6)) - (ri as f32 - 1.0) * 0.05;
            let dir = vec3(ang.cos(), ang.sin(), 0.1 + 0.05 * ri as f32).normalize();
            let len = lerp(*l0, *l1, (k * 1.15).min(1.0)) * (0.85 + 0.15 * (k * 7.0 + ri as f32).sin().abs());
            out.push(Feather { base, dir, len, width: *w * len, row: ri as u8, seed: hash01(i as u64 * 13 + ri as u64, 3) });
        }
    }
    out
}

// ---------------------------------------------------------------- split layout

/// How the screen is cut this frame.
#[derive(Clone, Copy)]
struct Layout {
    /// 1, 2, 3 or 4 panes.
    n: usize,
    /// Seam angle (radians, 0 = vertical seam).
    angle: f32,
    /// Seam centre offset from the screen centre (virtual px).
    off: Vec2,
    /// Gap between panes (virtual px).
    gap: f32,
    /// 0..1: how far the newest seam has torn open (grows out from the centre).
    tear: f32,
}

/// Clip a convex polygon by the half-plane n·p >= d.
fn clip(poly: &[Vec2], n: Vec2, d: f32) -> Vec<Vec2> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let da = n.dot(a) - d;
        let db = n.dot(b) - d;
        if da >= 0.0 {
            out.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let k = da / (da - db);
            out.push(a + (b - a) * k);
        }
    }
    out
}

struct Pane {
    poly: Vec<Vec2>,
    /// Bounding box the pane's camera frames.
    bb: Rect,
    /// Which camera looks through it (0 P1, 1 P2, 2 P3, 3 P4).
    who: usize,
}

fn panes_for(l: &Layout, vw: f32, vh: f32) -> (Vec<Pane>, Vec<(Vec2, Vec2)>) {
    let m = 220.0; // bleed past the edges (camera shake / rotation)
    let screen = vec![vec2(-m, -m), vec2(vw + m, -m), vec2(vw + m, vh + m), vec2(-m, vh + m)];
    let c = vec2(vw / 2.0, vh / 2.0) + l.off;
    let mut polys: Vec<(Vec<Vec2>, usize)> = Vec::new();
    let mut seams: Vec<(Vec2, Vec2)> = Vec::new();
    let big = vw.max(vh) * 2.0;
    let g = l.gap * 0.5;
    // Seam direction (along the cut) and normal (across).
    let along = vec2(l.angle.sin(), l.angle.cos());
    let across = vec2(along.y, -along.x);
    match l.n {
        1 => polys.push((screen, 0)),
        2 => {
            let a = clip(&screen, -across, -across.dot(c) + g);
            let mut b = clip(&screen, across, across.dot(c) + g);
            let reach = l.tear * big;
            b = clip(&b, along, along.dot(c) - reach);
            b = clip(&b, -along, -along.dot(c) - reach);
            polys.push((a, 0));
            if b.len() >= 3 {
                polys.push((b, 1));
            }
            seams.push((c - along * reach, c + along * reach));
        }
        3 => {
            // Top across the whole width, bottom split in two (3-player couch split).
            let top = clip(&screen, -along, -along.dot(c) + g);
            let bottom = clip(&screen, along, along.dot(c) + g);
            let bl = clip(&bottom, -across, -across.dot(c) + g);
            let mut br = clip(&bottom, across, across.dot(c) + g);
            let reach = l.tear * big;
            br = clip(&br, along, along.dot(c) - g);
            br = clip(&br, -along, -along.dot(c) - reach);
            polys.push((top, 0));
            polys.push((bl, 1));
            if br.len() >= 3 {
                polys.push((br, 2));
            }
            seams.push((c - across * big, c + across * big));
            seams.push((c, c + along * reach));
        }
        _ => {
            let q = [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
            for (k, (sa, sb)) in q.iter().enumerate() {
                let mut p = clip(&screen, across * *sa, across.dot(c) * *sa + g);
                p = clip(&p, along * *sb, along.dot(c) * *sb + g);
                if k == 3 {
                    let reach = l.tear * big;
                    p = clip(&p, -across, -across.dot(c) - reach);
                }
                if p.len() >= 3 {
                    polys.push((p, k));
                }
            }
            seams.push((c - along * big, c + along * big));
            seams.push((c - across * big, c + across * big));
        }
    }
    let panes = polys
        .into_iter()
        .map(|(poly, who)| {
            // Frame the visible part (clamped to the screen) so the subject sits mid-pane.
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in &poly {
                x0 = x0.min(p.x.clamp(0.0, vw));
                y0 = y0.min(p.y.clamp(0.0, vh));
                x1 = x1.max(p.x.clamp(0.0, vw));
                y1 = y1.max(p.y.clamp(0.0, vh));
            }
            let w = (x1 - x0).max(vw * 0.3);
            let h = (y1 - y0).max(vh * 0.3);
            let cx = (x0 + x1) / 2.0;
            let cy = (y0 + y1) / 2.0;
            // Pad so screen shake / bleed never samples outside the target.
            let bb = Rect::new(cx - w / 2.0 - m, cy - h / 2.0 - m, w + 2.0 * m, h + 2.0 * m);
            Pane { poly, bb, who }
        })
        .collect();
    (panes, seams)
}

// ---------------------------------------------------------------- frost

/// Branching ice crystals growing in from the screen edges (unit square coordinates).
fn build_frost() -> Vec<(Vec2, Vec2, f32)> {
    let mut out = Vec::new();
    let mut rng = Rng::new(0xF205);
    fn grow(out: &mut Vec<(Vec2, Vec2, f32)>, rng: &mut Rng, p: Vec2, dir: f32, len: f32, depth: f32, level: u32) {
        let q = p + vec2(dir.cos(), dir.sin()) * len;
        out.push((p, q, depth));
        if level >= 3 {
            return;
        }
        let n = 2 + rng.index(2);
        for i in 0..n {
            let k = (i as f32 + 0.6) / n as f32;
            let at = p + (q - p) * k;
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let (turn, shrink) = (rng.range(0.5, 1.0), rng.range(0.35, 0.55));
            grow(out, rng, at, dir + side * turn, len * shrink, depth + 0.25 * k + 0.15, level + 1);
        }
    }
    for i in 0..46 {
        let k = (i as f32 + rng.range(0.0, 0.8)) / 46.0;
        // Around the frame: top, right, bottom, left.
        let (p, dir) = match (k * 4.0) as u32 {
            0 => (vec2(k * 4.0, 0.0), PI * 0.5),
            1 => (vec2(1.0, k * 4.0 - 1.0), PI),
            2 => (vec2(1.0 - (k * 4.0 - 2.0), 1.0), -PI * 0.5),
            _ => (vec2(0.0, 1.0 - (k * 4.0 - 3.0)), 0.0),
        };
        let (turn, len) = (rng.range(-0.5, 0.5), rng.range(0.06, 0.16));
        grow(&mut out, &mut rng, p, dir + turn, len, 0.0, 0);
    }
    out
}

// ---------------------------------------------------------------- lyric layout

/// Where lyric elements sit: (typed line, previous line, slam word, chat top, card top).
fn lyr_layout(g: &Gfx) -> (f32, f32, f32, f32, f32) {
    if g.vh > g.vw {
        // 9:16: the sky is tall — everything moves down into it.
        (440.0, 345.0, 560.0, 250.0, 820.0)
    } else {
        (196.0, 112.0, 205.0, 70.0, 270.0)
    }
}

// ---------------------------------------------------------------- particles

struct Mote {
    pos: Vec3,
    vel: Vec3,
    size: f32,
    life: f32,
    max: f32,
    col: Color,
    /// 0 feather shard · 1 pixel · 2 snow
    kind: u8,
}

// ---------------------------------------------------------------- the layer

pub struct SplitLayer {
    lines: Vec<Line>,
    t: f64,
    off: f64,
    beat: f64,
    spectrum: [f32; BANDS],
    bass: f32,
    kick: f32,
    snare: f32,
    hat: f32,
    energy: f32,
    pub color_amt: f32,
    flash: f32,
    /// Slam word impact (camera punch), 1 on a new chorus word.
    slam: f32,
    last_slam: usize,
    feathers: Vec<Feather>,
    motes: Vec<Mote>,
    rng: Rng,
    mat_alpha: Material,
    mat_add: Material,
    mat_glass: Material,
    rts: Vec<RenderTarget>,
    rt_size: (u32, u32),
    text_rt: Option<RenderTarget>,
    warm: Vec<(F, Vec<char>, usize)>,
    last_bar: i64,
    /// Smoothed layout values (seam angle, offset, gap).
    seam_angle: f32,
    seam_gap: f32,
    frost: f32,
    night: f32,
    msaa: i32,
    kw: Vec<(f64, Kw)>,
    between_t: Option<f64>,
    between_ts: Vec<f64>,
    split_cues: Vec<f64>,
    temp_ts: Vec<f64>,
    /// When the last word ends (the panes merge for good).
    last_end: f64,
    /// Ice crystals for the bridge: (start, end, depth 0..1 along the growth).
    frost_lines: Vec<(Vec2, Vec2, f32)>,
    /// Song time of the first recorded frame (the edit's hook runs on video time).
    edit_t0: std::cell::Cell<Option<f64>>,
}

impl SplitLayer {
    pub fn new(entry: &SongEntry, g: &Gfx) -> SplitLayer {
        let lines = load_lines(entry);
        let (kw, between_t, split_cues) = find_cues(&lines);
        let words_of = |w: &str| -> Vec<f64> { lines.iter().flat_map(|l| l.words.iter()).filter(|x| clean(&x.text).starts_with(w)).map(|x| x.t).collect() };
        let between_ts = words_of("between");
        let temp_ts = words_of("temperature");
        let last_end = lines.last().map(|l| l.end).unwrap_or(f64::MAX);
        let alpha_b = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
        let add_b = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::One);
        // Glyph warm-up: every face at the raster sizes the lyrics use.
        let mut chars: Vec<char> = lines.iter().flat_map(|l| l.words.iter().flat_map(|w| w.text.to_uppercase().chars().chain(w.text.to_lowercase().chars()).collect::<Vec<_>>())).collect();
        chars.extend("P1P2PLAYER ONLINE INVITE ACCEPT DECLINE HIGH SCORE 0123456789:.-/›>_".chars());
        chars.sort_unstable();
        chars.dedup();
        let mut warm = Vec::new();
        for f in [F::Disp(ZEN), F::Disp(BUNGEE), F::Disp(PRESS), F::Disp(SILK), F::Disp(VT), F::Disp(KRONA), F::Disp(AUDIOWIDE)] {
            for k in 0..=draw::COARSE_N {
                warm.push((f, chars.clone(), k));
            }
        }
        SplitLayer {
            lines,
            t: 0.0,
            off: entry.meta.offset,
            beat: 60.0 / entry.meta.bpm.max(1.0),
            spectrum: [0.0; BANDS],
            bass: 0.0,
            kick: 0.0,
            snare: 0.0,
            hat: 0.0,
            energy: 0.0,
            color_amt: 0.0,
            flash: 0.0,
            slam: 0.0,
            last_slam: usize::MAX,
            feathers: build_feathers(),
            motes: Vec::new(),
            rng: Rng::new(0x5_1717),
            mat_alpha: mat3(alpha_b, false),
            mat_add: mat3(add_b, false),
            mat_glass: mat3(alpha_b, true),
            rts: Vec::new(),
            rt_size: (0, 0),
            text_rt: None,
            warm,
            last_bar: i64::MIN,
            seam_angle: 0.0,
            seam_gap: 0.0,
            frost: 0.0,
            night: 0.0,
            msaa: g.msaa,
            kw,
            between_t,
            between_ts,
            split_cues,
            temp_ts,
            last_end,
            frost_lines: build_frost(),
            edit_t0: std::cell::Cell::new(None),
        }
    }

    fn bar_f(&self, t: f64) -> f32 {
        ((t - self.off) / (self.beat * 4.0)) as f32
    }

    fn time_of_bar(&self, b: f32) -> f64 {
        self.off + b as f64 * self.beat * 4.0
    }

    pub fn accent(&self, _t: f64) -> Color {
        mix(P1, CYAN, self.color_amt * 0.5)
    }

    pub fn accent2(&self) -> Color {
        P2
    }

    pub fn chase(&self, k: f32) -> Color {
        let k = k.rem_euclid(1.0);
        if k < 0.5 {
            mix(P1, P2, k * 2.0)
        } else {
            mix(P2, P1, (k - 0.5) * 2.0)
        }
    }

    /// Court camera for this moment: (yaw radians, lift, dolly). Small while it matters,
    /// bigger in the breaks; recordings get the cinematic version.
    pub fn court_cam(&self, cine: bool) -> (f32, f32, f32) {
        let bar = self.bar_f(self.t);
        let (part, _, _, k) = part_at(bar);
        let tt = self.t as f32;
        let amp = if cine { 1.8 } else { 1.0 };
        let (yaw, lift, dolly) = match part {
            Part::Intro => ((tt * 0.23).sin() * 0.05, 0.25 * (1.0 - k), 0.45 * (1.0 - ease_out_cubic(k))),
            Part::Verse => ((tt * 0.31).sin() * 0.045, 0.06 * (tt * 0.4).sin(), 0.05),
            Part::Pre => ((tt * 0.37).sin() * 0.05, 0.08 - 0.1 * k, 0.05 - 0.1 * k),
            Part::Verse2 => (-(tt * 0.31).sin() * 0.045, 0.0, -0.03),
            Part::Refrain => ((tt * 0.2).sin() * 0.07, 0.18, 0.2),
            Part::Build => (0.0, 0.1 * (1.0 - k), -0.12 * k),
            Part::Chorus => ((tt * 0.5).sin() * 0.03, -0.04, -0.06 - 0.04 * self.slam),
            Part::Post => ((bar * PI * 0.5).sin() * 0.04, 0.0, -0.03),
            Part::Bridge => ((tt * 0.18).sin() * 0.08, 0.22, 0.25),
            Part::Rise => ((tt * 0.6).sin() * 0.05 * k, 0.15 * (1.0 - k), 0.2 * (1.0 - k) - 0.1 * k),
            Part::Outro => ((tt * 0.45).sin() * 0.05, -0.02, -0.05),
            Part::Tail => ((tt * 0.2).sin() * 0.05, 0.1 * k, 0.3 * k),
        };
        (yaw * amp, lift * amp, dolly * amp)
    }

    pub fn update(&mut self, dt: f32, t: f64, song: &LoadedSong, _show: &Show, beat_len: f64, offset: f64) {
        let t = t.max(0.0);
        self.t = t;
        self.beat = beat_len;
        self.off = offset;
        let a = &song.analysis;
        let mut sp = [0.0f32; BANDS];
        a.spectrum_at(t, &mut sp);
        for (o, v) in self.spectrum.iter_mut().zip(sp.iter()) {
            *o = if *v > *o { damp(*o, *v, 40.0, dt) } else { damp(*o, *v, 8.0, dt) };
        }
        let kick = a.low_max(t, 0.03);
        self.kick = if kick > self.kick { kick } else { damp(self.kick, 0.0, 7.0, dt) };
        self.bass = damp(self.bass, kick, 10.0, dt);
        let sn = a.onset_max(t, 0.03);
        self.snare = if sn > self.snare { sn } else { damp(self.snare, 0.0, 8.0, dt) };
        let hat = a.high_max(t, 0.03);
        self.hat = if hat > self.hat { hat } else { damp(self.hat, 0.0, 12.0, dt) };
        self.energy = damp(self.energy, a.intensity_at(t), 3.0, dt);
        let bar = self.bar_f(t);
        let (part, _, _, k) = part_at(bar);
        let loud = matches!(part, Part::Chorus | Part::Post | Part::Outro | Part::Verse2);
        self.color_amt = damp(self.color_amt, if loud { 1.0 } else { 0.0 }, 3.0, dt);
        self.night = damp(self.night, if matches!(part, Part::Refrain | Part::Bridge) { 1.0 } else { 0.0 }, 1.5, dt);
        // "When the temperature's dropping": ice for the next few bars (bridge and outro).
        let frost_on = self.temp_ts.iter().any(|tt| t >= *tt - 0.3 && t < *tt + 7.5);
        let _ = k;
        self.frost = damp(self.frost, if frost_on { 1.0 } else { 0.0 }, if frost_on { 1.4 } else { 0.7 }, dt);
        self.flash = (self.flash - dt * 2.2).max(0.0);
        self.slam = (self.slam - dt * 3.0).max(0.0);
        let bi = bar.floor() as i64;
        if bi != self.last_bar {
            if self.last_bar != i64::MIN {
                let (p_now, _, _, _) = part_at(bi as f32);
                let (p_was, _, _, _) = part_at(bi as f32 - 0.5);
                if p_now != p_was {
                    self.flash = 1.0;
                }
            }
            self.last_bar = bi;
        }
        // Chorus words: punch the camera when each lands.
        if let Some((li, wi)) = self.slam_word(t) {
            let key = li * 64 + wi;
            if key != self.last_slam {
                self.last_slam = key;
                self.slam = 1.0;
            }
        }
        // Motes: feather shards always, pixels on kicks, snow in the bridge.
        let (r, u) = (vec3(1.0, 0.0, 0.0), Vec3::Y);
        let _ = (r, u);
        let want = 140 + (self.energy * 160.0) as usize;
        let mut spawn = if self.motes.len() < want { 3 } else { 0 };
        if kick > 0.8 && self.kick >= kick - 0.01 {
            spawn += (6.0 * kick) as usize;
        }
        for _ in 0..spawn {
            let kind = if self.frost > 0.4 && self.rng.chance(0.7) { 2 } else if self.rng.chance(0.55) { 0 } else { 1 };
            let side = if self.rng.chance(0.5) { -1.0 } else { 1.0 };
            let pos = match kind {
                2 => vec3(self.rng.range(-24.0, 24.0), self.rng.range(14.0, 22.0), self.rng.range(-20.0, 16.0)),
                1 => vec3(self.rng.range(-26.0, 26.0), 0.05, self.rng.range(-30.0, 14.0)),
                _ => vec3(side * self.rng.range(1.0, 12.0), self.rng.range(2.0, 14.0), self.rng.range(-6.0, 6.0)),
            };
            let vel = match kind {
                2 => vec3(self.rng.range(-0.4, 0.4), self.rng.range(-1.6, -0.8), self.rng.range(-0.2, 0.2)),
                1 => vec3(0.0, self.rng.range(1.5, 4.5), 0.0),
                _ => vec3(side * self.rng.range(0.1, 0.6), self.rng.range(-0.7, -0.15), self.rng.range(-0.3, 0.3)),
            };
            let col = match kind {
                2 => ICE,
                1 => if side < 0.0 { P1 } else { P2 },
                _ => mix(CYAN, ICE, self.rng.range(0.0, 1.0)),
            };
            let max = match kind {
                1 => self.rng.range(1.0, 2.2),
                _ => self.rng.range(4.0, 9.0),
            };
            self.motes.push(Mote { pos, vel, size: self.rng.range(0.05, 0.16) * if kind == 1 { 1.4 } else { 1.0 }, life: 0.0, max, col, kind });
        }
        for m in self.motes.iter_mut() {
            m.life += dt;
            m.pos += m.vel * dt;
            if m.kind == 0 {
                m.pos.x += (m.life * 1.3 + m.max).sin() * 0.4 * dt;
            }
        }
        self.motes.retain(|m| m.life < m.max);
        // Seam motion (smoothed).
        let lay = self.layout_raw(t);
        self.seam_angle = damp(self.seam_angle, lay.angle, 6.0, dt);
        self.seam_gap = damp(self.seam_gap, lay.gap, 8.0, dt);
    }

    pub fn warm_step(&mut self, g: &Gfx, budget_ms: f32) {
        // Pane targets follow the scene size.
        let (w, h) = g.scene_size();
        let want = (((w * 0.8) as u32).max(64), ((h * 0.8) as u32).max(64));
        if want != self.rt_size {
            self.rt_size = want;
            self.rts = (0..4).map(|_| render_target_ex(want.0, want.1, RenderTargetParams { sample_count: self.msaa.clamp(1, 4), depth: true })).collect();
            for rt in &self.rts {
                rt.texture.set_filter(FilterMode::Linear);
            }
            let trt = render_target(w as u32, h as u32);
            trt.texture.set_filter(FilterMode::Linear);
            self.text_rt = Some(trt);
        }
        let t0 = get_time();
        while let Some((f, chars, k)) = self.warm.pop() {
            draw::warm(g, f, &chars, k);
            if ((get_time() - t0) * 1000.0) as f32 > budget_ms {
                break;
            }
        }
    }

    // ------------------------------------------------------------ director

    /// Pane count, seam angle and gap straight from the song map.
    fn layout_raw(&self, t: f64) -> Layout {
        let bar = self.bar_f(t);
        let (part, a, _b, k) = part_at(bar);
        let beat_in_bar = (bar.fract() * 4.0).floor();
        let tt = t as f32;
        let mut l = Layout { n: 2, angle: 0.0, off: Vec2::ZERO, gap: 6.0, tear: 1.0 };
        match part {
            Part::Intro => {
                // The seam draws itself down the middle in the first bar, panes open.
                l.n = 2;
                l.tear = ease_in_out_cubic(clamp01((bar - 0.25) / 1.0));
                l.angle = 0.06 * (tt * 0.4).sin();
                l.gap = 4.0 + 10.0 * clamp01(bar / 2.0) * (1.0 - clamp01((bar - 4.0) / 1.0));
            }
            Part::Verse => {
                l.angle = 0.1 * (tt * 0.35).sin();
                l.off = vec2(60.0 * (tt * 0.27).sin(), 0.0);
                l.gap = 6.0 + 6.0 * self.kick;
            }
            Part::Pre => {
                // Tension: the seam leans further each phrase and kicks with the snare.
                l.angle = (0.08 + 0.14 * k) * (tt * 0.5).sin();
                l.off = vec2(80.0 * (tt * 0.31).sin() * k, 0.0);
                l.gap = 6.0 + 10.0 * self.snare * k;
            }
            Part::Verse2 => {
                // "On the other side": a horizontal seam that flips the players every two bars.
                let flips = ((bar - a) / 2.0).floor();
                let whip = ease_out_back(clamp01(((bar - a) / 2.0).fract() * 8.0));
                l.angle = PI * 0.5 + (flips - 1.0 + whip) * PI;
                l.gap = 5.0 + 8.0 * self.kick;
            }
            Part::Refrain => {
                // Waiting for player 2: the panes drift apart, a dark gap opens between them.
                l.angle = 0.08 * (tt * 0.25).sin();
                l.gap = 30.0 + 120.0 * ease_in_out_cubic(clamp01(k * 3.0)) * (1.0 - ease_in_cubic(clamp01((k - 0.8) * 5.0)));
            }
            Part::Build => {
                l.angle = 0.25 * (tt * 9.0).sin() * k;
                l.gap = 4.0 + 30.0 * k * k;
                l.off = vec2((tt * 31.0).sin() * 12.0 * k, 0.0);
            }
            Part::Chorus => {
                l.n = 1;
            }
            Part::Post => {
                // The seam turns a quarter each bar like a clock hand.
                let bi = (bar - a).floor();
                let tw = ease_out_back(clamp01(bar.fract() * 4.0));
                l.n = 2;
                l.angle = (bi + tw) * PI * 0.25;
                l.tear = ease_out_cubic(clamp01((bar - a) * 2.0));
                l.gap = 5.0 + 8.0 * self.kick;
            }
            Part::Bridge | Part::Rise | Part::Outro => {
                // "...stuck in between": the seam appears and freezes mid-screen; then each
                // "playing split screen tonight" adds a player: two, three, four.
                let between = self.between_t.unwrap_or(self.time_of_bar(73.0));
                let cues: Vec<f64> = if self.split_cues.len() >= 3 {
                    self.split_cues[..3].to_vec()
                } else {
                    vec![self.time_of_bar(77.0), self.time_of_bar(79.0), self.time_of_bar(81.0)]
                };
                l.n = 1;
                if t >= between {
                    l.n = 2;
                    l.tear = ease_out_cubic(clamp01(((t - between) as f32) / 0.5));
                    l.gap = 3.0;
                }
                for (i, c) in cues.iter().enumerate().skip(1) {
                    if t >= *c {
                        l.n = 2 + i;
                        l.tear = ease_out_cubic(clamp01(((t - c) as f32) / 0.35));
                        l.gap = 5.0 + 10.0 * self.kick;
                    }
                }
                if l.n >= 2 && t >= cues[0] {
                    l.angle = 0.04 * (tt * 3.0).sin();
                }
                if part == Part::Outro {
                    // The third drop: the cross of seams turns with the music.
                    l.angle = (bar - a) * PI / 16.0;
                }
                let _ = k;
            }
            Part::Tail => {
                // Outro lines: four players, frozen to two on "stuck in between", four again
                // for the last "split screen tonight", one screen when the song ends.
                l.n = 4;
                l.angle = PI * 0.25 * (tt * 0.2).sin();
                l.gap = 6.0;
                if let Some(b2) = self.between_ts.iter().copied().find(|b| *b > self.time_of_bar(91.0)) {
                    if t >= b2 {
                        l.n = 2;
                        l.angle = 0.0;
                        l.tear = 1.0;
                    }
                }
                if let Some(c) = self.split_cues.iter().copied().find(|c| *c > self.time_of_bar(91.0)) {
                    if t >= c {
                        l.n = 4;
                        l.tear = ease_out_cubic(clamp01(((t - c) as f32) / 0.35));
                        l.angle = 0.0;
                    }
                }
                if t >= self.last_end {
                    l.n = 1;
                }
            }
        }
        let _ = beat_in_bar;
        l
    }

    fn layout(&self) -> Layout {
        let mut l = self.layout_raw(self.t);
        l.angle = self.seam_angle;
        l.gap = self.seam_gap.max(0.0);
        l
    }

    /// Camera for pane `who` (0..3). The wings stand 1..11 units tall around x = 0; every
    /// shot keeps them in the upper half (the court covers the lower middle of the screen).
    fn rig(&self, who: usize, n: usize) -> Rig {
        let t = self.t as f32;
        let bar = self.bar_f(self.t);
        let (part, a, _, k) = part_at(bar);
        let side = if who % 2 == 0 { -1.0 } else { 1.0 };
        let punch = self.slam * 0.07 + self.kick * 0.02 * self.color_amt;
        let mut r = match (part, n) {
            (Part::Chorus, _) | (_, 1) => {
                // One wide camera. Chorus: a slow orbit; on the drop it rushes in through the halo.
                let since = bar - a;
                let rush = if part == Part::Chorus { 1.0 - ease_out_cubic(clamp01(since * 0.75)) } else { 0.0 };
                let ang = (t * 0.11).sin() * 0.5 + since * 0.035;
                let dist = 31.0 + 2.0 * (t * 0.27).sin() + 26.0 * rush;
                let h = 4.6 + 1.6 * (t * 0.17).sin() + 6.0 * rush;
                Rig { pos: vec3(ang.sin() * dist, h, ang.cos() * dist), target: vec3(0.0, 3.0 + 2.0 * rush, 0.0), roll: (t * 0.21).sin() * 0.05, fov: 0.86 }
            }
            (Part::Intro, _) => {
                // Crane up from the floor toward each wing.
                let k = ease_in_out_cubic(clamp01(bar / 3.3));
                let pos = vec3(side * lerp(2.0, 7.0, k), lerp(0.5, 4.2, k), lerp(34.0, 23.0, k));
                Rig { pos, target: vec3(side * lerp(0.8, 3.6, k), lerp(4.5, 3.4, k), 0.0), roll: side * 0.04, fov: 0.88 }
            }
            (Part::Refrain, _) | (Part::Bridge, _) => {
                // Low and slow, looking up past the wing at the halo.
                let ang = side * (0.55 + 0.1 * (t * 0.15).sin());
                let pos = vec3(ang.sin() * 21.0, 1.0 + 0.6 * k, ang.cos() * 21.0);
                Rig { pos, target: vec3(side * 2.0, 5.2, -1.0), roll: -side * 0.06, fov: 0.95 }
            }
            (Part::Outro, _) | (Part::Tail, _) | (Part::Rise, _) => {
                // Up to four players: each camera circles at its own height and speed.
                let home = [-0.95f32, 0.95, -0.35, 0.35][who % 4];
                let base = home + 0.3 * (t * (0.2 + 0.05 * who as f32) + who as f32).sin();
                let dist = 25.0 + 3.0 * (t * 0.3 + who as f32).sin();
                let h = [2.5, 9.0, 4.5, 12.0][who % 4];
                Rig { pos: vec3(base.sin() * dist, h, base.cos() * dist), target: vec3(0.0, 4.0, 0.0), roll: (t * 0.4 + who as f32).sin() * 0.1, fov: 0.9 }
            }
            _ => {
                // Verses / post-chorus: each player orbits their own wing (mirrored).
                // Verse 2 ("on the other side"): the cameras swap sides.
                let swap = if part == Part::Verse2 { -1.0 } else { 1.0 };
                let s = side * swap;
                let ang = s * (0.3 + 0.22 * (t * 0.21).sin());
                let dist = 23.0 + 2.0 * (t * 0.13).cos();
                let pos = vec3(s * 3.5 + ang.sin() * dist, 4.0 + 1.8 * (t * 0.17).sin(), ang.cos() * dist);
                Rig { pos, target: vec3(s * 3.6, 3.4, -0.5), roll: s * 0.05 * (t * 0.3).sin(), fov: 0.9 }
            }
        };
        r.fov *= 1.0 - punch;
        // Kick shake.
        r.pos += vec3((t * 41.0).sin(), (t * 37.0).cos(), 0.0) * 0.08 * self.kick * self.color_amt;
        r
    }

    // ------------------------------------------------------------ world

    fn wing_flap(&self) -> (f32, f32) {
        let bar = self.bar_f(self.t);
        let (part, a, _, k) = part_at(bar);
        let beat_ph = ((self.t - self.off) / self.beat) as f32;
        // open: 0 folded .. 1 spread; flap: angle offset.
        let open = match part {
            Part::Intro => ease_in_out_cubic(clamp01((bar - 0.5) / 3.0)) * 0.8,
            Part::Refrain | Part::Bridge => 0.55,
            Part::Build => 0.8 - 0.4 * k,
            Part::Chorus | Part::Outro => 1.0,
            Part::Tail => 1.0 - 0.6 * k,
            _ => 0.8,
        };
        let open = if part == Part::Chorus && bar - a < 1.0 { lerp(0.4, 1.0, ease_out_back(clamp01((bar - a) * 2.0))) } else { open };
        let flap_amp = 0.04 + 0.1 * self.color_amt;
        let flap = (beat_ph * PI).sin() * flap_amp + self.kick * 0.03 * self.color_amt;
        (open, flap)
    }

    /// World → local wing transform for side `s` (-1 left, +1 right).
    fn wing_point(&self, s: f32, p: Vec3, open: f32, flap: f32) -> Vec3 {
        // Fold: rotate around the shoulder (z axis) and sweep back (y axis) when closed.
        let fold = (1.0 - open) * 1.1;
        let rz = 0.28 * open - 0.15 + flap;
        let (sz, cz) = rz.sin_cos();
        let q = vec3(p.x * cz - p.y * sz, p.x * sz + p.y * cz, p.z);
        let (sy, cy) = (fold).sin_cos();
        let q = vec3(q.x * cy, q.y, q.z - q.x * sy);
        vec3(s * q.x, q.y + 4.0, q.z)
    }

    fn draw_wings(&self, b_glass: &mut Batch, b_add: &mut Batch, rig: &Rig, mirror: bool) {
        let (open, flap) = self.wing_flap();
        let eye = rig.pos;
        let light = vec3((self.t as f32 * 0.4).sin() * 6.0, 14.0, 8.0);
        let ych = if mirror { -1.0 } else { 1.0 };
        let col_k = self.color_amt;
        for s in [-1.0f32, 1.0] {
            let pc = if s < 0.0 { P1 } else { P2 };
            for f in &self.feathers {
                let segs = 6;
                // Bend backward along the feather, flutter at the tip.
                let flutter = ((self.t as f32 * 2.3 + f.seed * 9.0).sin() * 0.06 + self.kick * 0.05) * (1.0 + f.row as f32 * 0.4);
                let side_v = vec3(-f.dir.y, f.dir.x, 0.0);
                let mut pts_l = Vec::with_capacity(segs + 1);
                let mut pts_r = Vec::with_capacity(segs + 1);
                let mut spine = Vec::with_capacity(segs + 1);
                for j in 0..=segs {
                    let k = j as f32 / segs as f32;
                    let c = f.base + f.dir * (f.len * k) + vec3(0.0, 0.0, 0.25 + flutter) * k * k * f.len * 0.3;
                    let w = f.width * (PI * k.min(0.97)).sin().powf(0.6) * (1.0 - 0.35 * k);
                    let l = c + side_v * (w * 0.32);
                    let r = c - side_v * (w * 0.68);
                    let m = |p: Vec3| {
                        let q = self.wing_point(s, p, open, flap);
                        vec3(q.x, q.y * ych, q.z)
                    };
                    pts_l.push(m(l));
                    pts_r.push(m(r));
                    spine.push(m(c));
                }
                // Shading: fake glass — facing ratio + a moving highlight.
                let n = (pts_r[segs / 2] - pts_l[segs / 2]).cross(spine[segs] - spine[0]).normalize_or_zero();
                let to_eye = (eye - spine[segs / 2]).normalize_or_zero();
                let to_light = (light - spine[segs / 2]).normalize_or_zero();
                let facing = n.dot(to_eye).abs();
                let spec = (n.dot((to_eye + to_light).normalize_or_zero())).abs().powf(18.0);
                let rim = (1.0 - facing).powf(2.0);
                let base_c = mix(mix(DEEP, COBALT, 0.5), pc, 0.25 + 0.25 * col_k);
                let tip_c = mix(mix(CYAN, ICE, 0.55 + 0.15 * f.seed), WHITE, spec * 0.8);
                let a_mul = if mirror { 0.2 } else { 1.0 };
                let row_k = 0.75 + 0.12 * f.row as f32;
                for j in 0..segs {
                    let k0 = j as f32 / segs as f32;
                    let k1 = (j + 1) as f32 / segs as f32;
                    let c0 = alpha(mix(base_c, tip_c, (k0 * 0.9 + rim * 0.35).min(1.0)), (0.32 + 0.4 * k0) * a_mul * row_k);
                    let c1 = alpha(mix(base_c, tip_c, (k1 * 0.9 + rim * 0.35).min(1.0)), (0.32 + 0.4 * k1) * a_mul * row_k);
                    b_glass.quad([pts_l[j], pts_l[j + 1], pts_r[j + 1], pts_r[j]], [c0, c1, c1, c0]);
                }
                // Edges + spine light (additive): faint, brightest where the light catches.
                let e = alpha(mix(pc, ICE, 0.6 + 0.4 * spec), (0.1 + 0.25 * rim + 0.7 * spec) * a_mul * (0.8 + 0.6 * self.kick * col_k));
                let w = 0.03 + 0.015 * f.row as f32;
                for j in 1..segs {
                    b_add.line(pts_r[j], pts_r[j + 1], w, e, alpha(e, e.a * 0.4), eye);
                }
                let sc = alpha(ICE, 0.22 * a_mul);
                b_add.line(spine[0], spine[segs - 1], w * 0.7, sc, alpha(sc, 0.0), eye);
            }
            // The arm itself: a bright bone of light.
            let mut prev = None;
            for j in 0..=20 {
                let k = j as f32 / 20.0;
                let q = self.wing_point(s, bone(k), open, flap);
                let q = vec3(q.x, q.y * ych, q.z);
                if let Some(p) = prev {
                    let c = alpha(mix(ICE, pc, k), (0.9 - 0.4 * k) * smoothstep(0.0, 0.35, k) * if mirror { 0.2 } else { 1.0 });
                    b_add.line(p, q, 0.14 - 0.08 * k, c, c, eye);
                }
                prev = Some(q);
            }
        }
    }

    fn render_pane(&self, g: &Gfx, rt: &RenderTarget, rig: &Rig, aspect: f32, who: usize) {
        let (vw, vh) = (g.vw, g.vh);
        let cam = rig.cam(aspect, Some(rt.render_pass.clone()));
        // ---- 2D sky first (no depth).
        set_camera(&crate::gfx::rt_cam(rt, vw, vh));
        clear_background(NAVY);
        let horizon = cam.project(rig.pos + vec3(rig.target.x - rig.pos.x, 0.0, rig.target.z - rig.pos.z).normalize_or_zero() * 400.0 + vec3(0.0, -rig.pos.y, 0.0), vw, vh);
        let hy = horizon.y.clamp(-vh, vh * 2.0);
        let top = mix(NAVY, hex(0x050b24), self.night);
        let mid = mix(mix(DEEP, hex(0x0b2a7a), self.color_amt), hex(0x071233), self.night * 0.7);
        draw::grad_v(Rect::new(-vw, hy - vh * 1.6, vw * 3.0, vh * 1.6), top, mid);
        draw::grad_v(Rect::new(-vw, hy, vw * 3.0, vh * 1.6), hex(0x030814), NAVY);
        g.additive(true);
        // Stars (fixed directions far away).
        let mut rng = Rng::new(77);
        for i in 0..140 {
            let th = rng.range(0.0, TAU);
            let ph = rng.range(0.05, 1.2);
            let dir = vec3(th.cos() * ph.cos(), ph.sin(), th.sin() * ph.cos());
            let p = rig.pos + dir * 300.0;
            let fwd = (rig.target - rig.pos).normalize_or_zero();
            if dir.dot(fwd) < 0.1 {
                continue;
            }
            let s = cam.project(p, vw, vh);
            let tw = 0.5 + 0.5 * (self.t as f32 * (1.0 + (i % 5) as f32) + i as f32).sin();
            draw::glow_raw(g, s, 3.0 + 4.0 * tw, alpha(mix(ICE, P2, (i % 3) as f32 * 0.3), 0.35 + 0.4 * tw));
        }
        // Horizon glow + moon behind the wings.
        draw::glow_ellipse_raw(g, vec2(vw / 2.0, hy), vw * 0.9, 120.0 + 80.0 * self.bass, alpha(mix(COBALT, CYAN, self.color_amt * 0.4), 0.35 + 0.25 * self.energy));
        let moon = cam.project(vec3(0.0, 10.0, -70.0), vw, vh);
        let ms = cam.scale_at(vec3(0.0, 10.0, -70.0), vh);
        draw::glow_raw(g, moon, ms * 26.0 * (1.0 + 0.08 * self.bass), alpha(mix(AZURE, ICE, 0.3), 0.32 + 0.2 * self.color_amt));
        draw::glow_raw(g, moon, ms * 9.0, alpha(ICE, 0.45));
        g.additive(false);

        // ---- 3D.
        set_camera(&cam);
        let (right, upv) = rig.basis();
        let eye = rig.pos;
        let beat_ph = ((self.t - self.off) / self.beat) as f32;
        // Floor: dark glass plate.
        gl_use_material(&self.mat_alpha);
        let mut b = Batch::new(None);
        let fl = 120.0;
        b.quad([vec3(-fl, 0.0, -fl), vec3(fl, 0.0, -fl), vec3(fl, 0.0, fl), vec3(-fl, 0.0, fl)], [alpha(hex(0x030a1c), 0.9); 4]);
        b.flush();
        // Reflections of the wings + halo in the floor (drawn flipped, faint).
        let mut bg = Batch::new(None);
        let mut ba = Batch::new(None);
        self.draw_wings(&mut bg, &mut ba, rig, true);
        bg.flush();
        gl_use_material(&self.mat_add);
        ba.flush();
        // Grid lines (additive), fading with distance; a light wave rolls in every beat.
        let mut grid = Batch::new(None);
        let gc = mix(COBALT, CYAN, self.color_amt * 0.5);
        let wave_z = 30.0 - (beat_ph.rem_euclid(1.0)) * 60.0;
        for i in -30..=30 {
            let x = i as f32 * 2.0;
            let c = if i < 0 { mix(gc, P1, 0.4) } else { mix(gc, P2, 0.4) };
            let a = 0.22 * (1.0 - (x.abs() / 60.0)).max(0.0);
            grid.line(vec3(x, 0.01, -80.0), vec3(x, 0.01, 40.0), 0.05, alpha(c, 0.0), alpha(c, a), eye);
        }
        for j in 0..40 {
            let z = 40.0 - j as f32 * 3.0;
            let near = (1.0 - (z - wave_z).abs() / 3.0).max(0.0);
            let a = 0.16 * (1.0 - j as f32 / 40.0) + near * 0.55 * (0.4 + self.energy);
            grid.line(vec3(-60.0, 0.01, z), vec3(60.0, 0.01, z), 0.05 + near * 0.12, alpha(gc, a), alpha(gc, a), eye);
        }
        grid.flush();
        // Pylons: glass slabs lining the avenue, P1 on the left, P2 on the right.
        gl_use_material(&self.mat_alpha);
        let mut slab = Batch::new(None);
        let mut edge = Batch::new(None);
        for i in 0..10 {
            for s in [-1.0f32, 1.0] {
                let z = -54.0 + i as f32 * 9.0;
                let x = s * (14.0 + (i % 3) as f32 * 2.0);
                let h = 9.0 + ((i * 7 + if s < 0.0 { 3 } else { 0 }) % 5) as f32 * 2.2 + self.spectrum[(i * 3) % BANDS] * 3.0;
                let w = 1.2;
                let pc = if s < 0.0 { P1 } else { P2 };
                let body = alpha(mix(hex(0x07173f), pc, 0.08), 0.55);
                let topc = alpha(mix(hex(0x0b2466), pc, 0.25), 0.35);
                let c = [vec3(x - w, 0.0, z - w), vec3(x + w, 0.0, z - w), vec3(x + w, 0.0, z + w), vec3(x - w, 0.0, z + w)];
                for e in 0..4 {
                    let a = c[e];
                    let bb = c[(e + 1) % 4];
                    slab.quad([a, bb, bb + vec3(0.0, h, 0.0), a + vec3(0.0, h, 0.0)], [body, body, topc, topc]);
                }
                let lit = 0.35 + 0.65 * self.kick * self.color_amt + 0.3 * self.spectrum[(i * 5 + 2) % BANDS];
                for e in 0..4 {
                    let a = c[e];
                    edge.line(a, a + vec3(0.0, h, 0.0), 0.06, alpha(pc, 0.1), alpha(mix(pc, ICE, 0.4), 0.7 * lit), eye);
                    edge.line(a + vec3(0.0, h, 0.0), c[(e + 1) % 4] + vec3(0.0, h, 0.0), 0.08, alpha(ICE, 0.8 * lit), alpha(ICE, 0.8 * lit), eye);
                }
            }
        }
        slab.flush();
        // Halo: a loading ring over the wings; fills up as the invite goes out.
        let halo_c = vec3(0.0, 11.6, -3.0);
        let hr = 3.0 + 0.25 * self.bass;
        let spin = self.t as f32 * (0.6 + 1.4 * self.color_amt);
        let segs = 72;
        let tilt = 0.35 + 0.1 * (self.t as f32 * 0.3).sin();
        let ring_p = |a: f32, r: f32| halo_c + vec3(a.cos() * r, a.sin() * r * tilt.cos(), a.sin() * r * tilt.sin());
        for i in 0..segs {
            let a0 = i as f32 / segs as f32 * TAU;
            let a1 = (i + 1) as f32 / segs as f32 * TAU;
            let k = ((a0 - spin).rem_euclid(TAU)) / TAU;
            let c = alpha(mix(P1, P2, (a0 / TAU * 2.0 - 1.0).abs()), 0.25 + 0.75 * k.powf(3.0));
            edge.line(ring_p(a0, hr), ring_p(a1, hr), 0.16 + 0.1 * k, c, c, eye);
            if i % 6 == 0 {
                let tc = alpha(ICE, 0.4 + 0.5 * self.hat);
                edge.line(ring_p(a0, hr * 0.86), ring_p(a0, hr * 0.8), 0.08, tc, tc, eye);
            }
        }
        gl_use_material(&self.mat_add);
        edge.flush();
        // Wings (glass body with depth, then additive light).
        gl_use_material(&self.mat_glass);
        let mut wg = Batch::new(None);
        let mut wa = Batch::new(None);
        self.draw_wings(&mut wg, &mut wa, rig, false);
        wg.flush();
        gl_use_material(&self.mat_add);
        wa.flush();
        // Motes.
        let mut mb = Batch::new(Some(g.tex_glow.clone()));
        for m in &self.motes {
            let life = m.life / m.max;
            let fade = (life * 6.0).min(1.0) * (1.0 - life).powf(0.8);
            let c = alpha(m.col, fade * if m.kind == 1 { 0.9 } else { 0.7 });
            let sz = m.size * if m.kind == 1 { 1.0 + 2.0 * (1.0 - life) } else { 1.0 };
            mb.sprite(m.pos, sz * 3.0, c, right, upv);
        }
        // Light orbs on the wing tips and the halo centre.
        let (open, flap) = self.wing_flap();
        for s in [-1.0f32, 1.0] {
            let tip = self.wing_point(s, bone(1.0), open, flap);
            mb.sprite(tip, 1.4 + 1.0 * self.kick, alpha(if s < 0.0 { P1 } else { P2 }, 0.75), right, upv);
        }
        mb.sprite(halo_c, 2.6 + 1.6 * self.bass, alpha(ICE, 0.25 + 0.35 * self.color_amt), right, upv);
        mb.flush();
        gl_use_default_material();
        let _ = who;
    }

    /// Composite a texture over polygon `poly` (virtual coords); the texture shows `bb`.
    fn composite(poly: &[Vec2], bb: Rect, tex: &Texture2D, tint: Color, shift: Vec2) {
        if poly.len() < 3 {
            return;
        }
        let mut v = Vec::with_capacity(poly.len());
        for p in poly {
            let q = *p - shift;
            let uv = vec2((q.x - bb.x) / bb.w, (q.y - bb.y) / bb.h);
            let mut vt = vx(vec3(p.x, p.y, 0.0), tint);
            vt.uv = uv;
            v.push(vt);
        }
        let mut idx = Vec::with_capacity((poly.len() - 2) * 3);
        for i in 1..poly.len() as u16 - 1 {
            idx.extend_from_slice(&[0, i, i + 1]);
        }
        draw_mesh(&Mesh { vertices: v, indices: idx, texture: Some(tex.clone()) });
    }

    /// The world layer behind the court: every pane rendered and stitched.
    pub fn draw_world(&self, g: &Gfx, _proj: &dyn Fn(Vec3) -> (Vec2, f32), _time: f32, pulse: f32, title: &str, _artist: &str) {
        if self.rts.len() < 4 {
            return;
        }
        let (vw, vh) = (g.vw, g.vh);
        let lay = self.layout();
        let (panes, seams) = panes_for(&lay, vw, vh);
        for p in &panes {
            let rig = self.rig(p.who, lay.n);
            let rt = &self.rts[p.who.min(3)];
            // The pane target holds the pane's bounding box; render with that aspect.
            let aspect = p.bb.w / p.bb.h;
            self.render_pane(g, rt, &rig, aspect, p.who);
        }
        g.resume_scene();
        draw_rectangle(-400.0, -400.0, vw + 800.0, vh + 800.0, NAVY);
        // The target is drawn over the full virtual screen in pane space → map bb to 0..1.
        for p in &panes {
            let rt = &self.rts[p.who.min(3)];
            let bb_virtual = p.bb;
            // rt_cam rendered the pane over (0..vw, 0..vh); the 3D camera's aspect matched bb.
            let uv_bb = Rect::new(bb_virtual.x, bb_virtual.y, bb_virtual.w, bb_virtual.h);
            Self::composite(&p.poly, uv_bb, &rt.texture, WHITE, Vec2::ZERO);
        }
        // Night: the world dims in the refrain and bridge.
        if self.night > 0.01 {
            draw_rectangle(-200.0, -200.0, vw + 400.0, vh + 400.0, alpha(BLACK, 0.35 * self.night));
        }
        // "When the temperature's dropping": ice grows in from the edges of the screen.
        if self.frost > 0.01 {
            g.additive(true);
            let e = 220.0 * self.frost;
            draw::grad_v(Rect::new(-50.0, -50.0, vw + 100.0, e), alpha(ICE, 0.16 * self.frost), alpha(ICE, 0.0));
            draw::grad_v(Rect::new(-50.0, vh - e + 50.0, vw + 100.0, e), alpha(ICE, 0.0), alpha(ICE, 0.12 * self.frost));
            draw::grad_h(Rect::new(-50.0, -50.0, e, vh + 100.0), alpha(ICE, 0.14 * self.frost), alpha(ICE, 0.0));
            draw::grad_h(Rect::new(vw - e + 50.0, -50.0, e, vh + 100.0), alpha(ICE, 0.0), alpha(ICE, 0.14 * self.frost));
            let grow = self.frost * 1.5;
            for (a, b, depth) in &self.frost_lines {
                let f = clamp01((grow - depth) * 2.5);
                if f <= 0.0 {
                    continue;
                }
                let pa = vec2(a.x * vw, a.y * vh);
                let pb = pa + (vec2(b.x * vw, b.y * vh) - pa) * f;
                let al = 0.55 * (1.0 - depth * 0.6) * self.frost;
                draw_line(pa.x, pa.y, pb.x, pb.y, 2.4 - depth.min(1.0) * 1.4, alpha(ICE, al));
            }
            g.additive(false);
        }
        // Seams: white-hot core + coloured glow + sparks where they meet.
        // Balls spawn at the far end of the court: keep that spot clear of seam light.
        let spawn = _proj(vec3(0.0, 0.2, 3.3)).0;
        g.additive(true);
        for (a, b) in &seams {
            let dir = (*b - *a).normalize_or_zero();
            let nrm = vec2(-dir.y, dir.x);
            let w = 1.5 + lay.gap * 0.45 + 2.5 * self.kick;
            let steps = 24;
            for i in 0..steps {
                let p0 = *a + (*b - *a) * (i as f32 / steps as f32);
                let p1 = *a + (*b - *a) * ((i + 1) as f32 / steps as f32);
                let clear = |p: Vec2| smoothstep(70.0, 260.0, (p - spawn).length()) * if p.y > spawn.y { 0.35 } else { 1.0 };
                let (k0, k1) = (clear(p0), clear(p1));
                for (col, ww, al) in [(P1, w * 7.0, 0.12), (P2, w * 3.0, 0.22), (ICE, w, 0.85)] {
                    let o = nrm * ww * 0.5;
                    draw::quad([p0 - o, p1 - o, p1 + o, p0 + o], [alpha(col, al * k0), alpha(col, al * k1), alpha(col, al * k1), alpha(col, al * k0)]);
                }
            }
        }
        let _ = pulse;
        g.additive(false);
        // Player tags in each pane (top inside corner), like a couch co-op split.
        for p in &panes {
            if panes.len() < 2 {
                break;
            }
            let mut cx = 0.0;
            let mut cy = 0.0;
            for q in &p.poly {
                cx += q.x.clamp(0.0, vw);
                cy += q.y.clamp(0.0, vh);
            }
            let n = p.poly.len() as f32;
            let c = vec2(cx / n, cy / n);
            let tag = ["P1", "P2", "P3", "P4"][p.who.min(3)];
            let col = [P1, P2, CYAN, ICE][p.who.min(3)];
            let pos = vec2(c.x, (c.y - vh * 0.22).max(150.0));
            draw::text_t(g, F::Disp(PRESS), tag, pos.x, pos.y, 22.0, 0.15, alpha(col, 0.55), Align::Center);
        }
        // Flash on part changes.
        if self.flash > 0.0 {
            g.additive(true);
            draw_rectangle(-200.0, -200.0, vw + 400.0, vh + 400.0, alpha(mix(CYAN, WHITE, 0.6), self.flash * self.flash * 0.35));
            g.additive(false);
        }
        // Title card in the intro, split across the seam.
        let bar = self.bar_f(self.t);
        if bar < 3.4 && bar > -2.0 {
            let k_in = ease_out_cubic(clamp01((bar - 0.4) * 1.5));
            let k_out = 1.0 - clamp01((bar - 2.6) * 1.4);
            let a = k_in * k_out;
            let y = vh * 0.22;
            let up = title.to_uppercase();
            let (l, r) = if up.contains("SCREEN") { ("SPLIT", "SCREEN") } else { (up.as_str(), "") };
            let gap = 28.0 + 40.0 * (1.0 - k_in);
            draw::text_t(g, F::Disp(KRONA), l, vw / 2.0 - gap, y, 92.0, 0.06, alpha(P1, a), Align::Right);
            draw::text_t(g, F::Disp(KRONA), r, vw / 2.0 + gap, y, 92.0, 0.06, alpha(P2, a), Align::Left);
            draw::text_t(g, F::Disp(PRESS), "SOUTH ARCADE", vw / 2.0, y + 80.0, 18.0, 0.4, alpha(ICE, a * 0.8), Align::Center);
        }
    }

    // ------------------------------------------------------------ lyrics

    /// The chorus word being sung now: (line index, word index).
    fn slam_word(&self, t: f64) -> Option<(usize, usize)> {
        for (li, l) in self.lines.iter().enumerate() {
            if l.mode != Mode::Slam || t < l.t - 0.05 || t > l.end + 0.6 {
                continue;
            }
            let mut cur = None;
            for (wi, w) in l.words.iter().enumerate() {
                if t >= w.t - 0.03 {
                    cur = Some((li, wi));
                }
            }
            if cur.is_some() {
                return cur;
            }
        }
        None
    }

    /// Words that land between t0 and t1: (is a chorus word, is the first word of a line).
    pub fn word_hits(&self, t0: f64, t1: f64) -> Vec<(bool, bool)> {
        let mut out = Vec::new();
        for l in &self.lines {
            if l.end < t0 || l.t > t1 {
                continue;
            }
            for (i, w) in l.words.iter().enumerate() {
                if w.t > t0 && w.t <= t1 {
                    out.push((l.mode == Mode::Slam, i == 0));
                }
            }
        }
        out
    }

    fn draw_type_line(&self, g: &Gfx, l: &Line, t: f64, y: f32, size: f32, fade: f32) {
        let vw = g.vw;
        let f = F::Disp(ZEN);
        let words: Vec<String> = l.words.iter().map(|w| w.text.to_uppercase()).collect();
        let space = draw::measure(g, f, " ", size, 0.0);
        let widths: Vec<f32> = words.iter().map(|w| draw::measure(g, f, w, size, 0.02)).collect();
        // Wrap into rows that fit.
        let max_w = vw * if g.vh > g.vw { 0.88 } else { 0.78 };
        let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
        let mut rw = 0.0;
        for (i, w) in widths.iter().enumerate() {
            if rw + w > max_w && !rows.last().unwrap().is_empty() {
                rows.push(Vec::new());
                rw = 0.0;
            }
            rows.last_mut().unwrap().push(i);
            rw += w + space;
        }
        let row_h = size * 1.25;
        let y0 = y - (rows.len() as f32 - 1.0) * row_h * 0.5;
        for (ri, row) in rows.iter().enumerate() {
            let total: f32 = row.iter().map(|i| widths[*i]).sum::<f32>() + space * (row.len().saturating_sub(1)) as f32;
            let mut x = vw / 2.0 - total / 2.0;
            let yy = y0 + ri as f32 * row_h;
            for &i in row {
                let w = &l.words[i];
                let age = (t - w.t) as f32;
                if age < -0.02 {
                    x += widths[i] + space;
                    continue;
                }
                // Scan-in: rises from below with a bright bar, then settles.
                let k = ease_out_cubic(clamp01(age / 0.22));
                let sung = t <= w.e + 0.1;
                let col = if sung { mix(ICE, WHITE, 1.0 - k) } else { mix(ICE, AZURE, clamp01(((t - w.e) as f32) * 2.0) * 0.45) };
                let dy = (1.0 - k) * size * 0.45;
                draw::text_t(g, f, &words[i], x, yy + dy, size, 0.02, alpha(col, fade * k), Align::Left);
                if k < 1.0 {
                    g.additive(true);
                    draw_rectangle(x - 4.0, yy + dy + size * 0.42, widths[i] + 8.0, 3.0, alpha(CYAN, fade * (1.0 - k)));
                    g.additive(false);
                }
                x += widths[i] + space;
            }
        }
    }

    fn draw_chat(&self, g: &Gfx, t: f64) {
        // Chat log: the refrain lines that started, newest at the bottom.
        let vw = g.vw;
        let shown: Vec<&Line> = self.lines.iter().filter(|l| l.mode == Mode::Chat && l.t <= t + 0.05 && t < l.end + 4.0).collect();
        if shown.is_empty() {
            return;
        }
        let w = (vw * 0.42).max(640.0).min(760.0).min(vw - 60.0);
        let x = vw / 2.0 - w / 2.0;
        let row_h = 44.0;
        let n = shown.len().min(5);
        let last = shown[shown.len() - 1];
        let fade_out = 1.0 - clamp01(((t - last.end) as f32 - 2.5) / 1.0);
        let fade_in = clamp01(((t - shown[0].t) as f32 + 0.3) / 0.3);
        let a = fade_in * fade_out;
        let h = 56.0 + n as f32 * row_h;
        let y = lyr_layout(g).3;
        // Window.
        draw::chamfer(Rect::new(x, y, w, h), 14.0, alpha(hex(0x050d26), 0.82 * a));
        draw::chamfer_line(Rect::new(x, y, w, h), 14.0, 2.0, alpha(P2, 0.7 * a));
        draw::text_t(g, F::Disp(PRESS), "PARTY CHAT", x + 22.0, y + 24.0, 13.0, 0.2, alpha(ICE, 0.8 * a), Align::Left);
        draw::disc(vec2(x + w - 30.0, y + 24.0), 6.0, alpha(hex(0x45ff9a), a * (0.6 + 0.4 * (t as f32 * 4.0).sin().abs())), 12);
        draw::text_t(g, F::Disp(PRESS), "2 ONLINE", x + w - 46.0, y + 24.0, 11.0, 0.15, alpha(hex(0x45ff9a), 0.8 * a), Align::Right);
        for (i, l) in shown.iter().rev().take(5).rev().enumerate() {
            let yy = y + 66.0 + i as f32 * row_h;
            let k = ease_out_cubic(clamp01(((t - l.t) as f32) / 0.25));
            let mut s = String::new();
            for wd in &l.words {
                if t >= wd.t - 0.02 {
                    if !s.is_empty() {
                        s.push(' ');
                    }
                    s.push_str(&wd.text.to_lowercase());
                }
            }
            let cursor = if t < l.end && (t * 3.0).fract() < 0.5 { "_" } else { "" };
            draw::text_t(g, F::Disp(PRESS), "P2", x + 22.0 - (1.0 - k) * 30.0, yy, 15.0, 0.0, alpha(P2, a * k), Align::Left);
            draw::text_t(g, F::Disp(VT), &format!("› {s}{cursor}"), x + 62.0 - (1.0 - k) * 30.0, yy, 32.0, 0.0, alpha(ICE, a * k), Align::Left);
        }
    }

    fn draw_slam(&self, g: &Gfx, t: f64) {
        let Some((li, wi)) = self.slam_word(t) else { return };
        let l = &self.lines[li];
        let w = &l.words[wi];
        let vw = g.vw;
        let age = (t - w.t) as f32;
        let text = w.text.to_uppercase();
        let f = F::Disp(BUNGEE);
        let mut size: f32 = 190.0;
        let tw = draw::measure(g, f, &text, size, 0.0);
        if tw > vw * 0.86 {
            size *= vw * 0.86 / tw;
        }
        let pop = 1.0 + 0.35 * (1.0 - ease_out_back(clamp01(age / 0.16)));
        let size = size * pop;
        let y = lyr_layout(g).2;
        let x = vw / 2.0;
        let fade = 1.0 - clamp01(((t - l.end) as f32 - 0.25) / 0.35);
        // Extrusion: stacked copies sliding toward a vanishing point, deep blue to bright.
        let layers = 12;
        let vp = vec2(vw / 2.0, y + 265.0);
        for i in (1..=layers).rev() {
            let k = i as f32 / layers as f32;
            let p = vec2(x, y) + (vp - vec2(x, y)) * (k * 0.075);
            let c = mix(COBALT, DEEP, k);
            draw::text_t(g, f, &text, p.x, p.y, size * (1.0 - k * 0.04), 0.0, alpha(c, fade), Align::Center);
        }
        // Face: ice gradient + white flash as it lands.
        let flash = 1.0 - clamp01(age / 0.18);
        draw::text_grad(g, f, &text, x, y, size, 0.0, mix(WHITE, ICE, 1.0 - flash), mix(CYAN, WHITE, flash), 0.0, Align::Center);
        g.additive(true);
        draw::glow_ellipse_raw(g, vec2(x, y), size * 2.6, size * 0.8, alpha(AZURE, 0.25 * fade + 0.3 * flash));
        g.additive(false);
        // The whole line underneath, karaoke style.
        let small = 30.0;
        let ff = F::Disp(ZEN);
        let full: Vec<String> = l.words.iter().map(|w| w.text.to_uppercase()).collect();
        let joined = full.join(" ");
        let jw = draw::measure(g, ff, &joined, small, 0.06);
        let mut xx = vw / 2.0 - jw / 2.0;
        for (i, s) in full.iter().enumerate() {
            let ww = draw::measure(g, ff, s, small, 0.06);
            let sung = t >= l.words[i].t - 0.02;
            let c = if i == wi { CYAN } else if sung { ICE } else { alpha(ICE, 0.3) };
            draw::text_t(g, ff, s, xx, y + 150.0, small, 0.06, alpha(c, fade * c.a), Align::Left);
            xx += ww + draw::measure(g, ff, " ", small, 0.06);
        }
    }

    fn draw_cards(&self, g: &Gfx, t: f64) {
        let vw = g.vw;
        for l in &self.lines {
            if l.mode != Mode::Card || t < l.t - 0.3 || t > l.end + 1.6 {
                continue;
            }
            let k_in = ease_out_back(clamp01(((t - l.t) as f32 + 0.3) / 0.35));
            let k_out = ease_in_cubic(clamp01(((t - l.end) as f32 - 1.0) / 0.5));
            let w = 470.0;
            let h = 104.0;
            let x = lerp(vw + 20.0, vw - w - 40.0, k_in) + k_out * (w + 80.0);
            let y = lyr_layout(g).4;
            let r = Rect::new(x, y, w, h);
            draw::chamfer(r, 16.0, alpha(hex(0x071538), 0.92));
            draw::chamfer_line(r, 16.0, 2.0, alpha(CYAN, 0.9));
            g.additive(true);
            draw::glow_ellipse_raw(g, r.center(), w * 0.7, 80.0, alpha(AZURE, 0.25));
            g.additive(false);
            // Envelope icon.
            let ic = Rect::new(x + 22.0, y + 30.0, 56.0, 40.0);
            draw_rectangle_lines(ic.x, ic.y, ic.w, ic.h, 3.0, ICE);
            draw_line(ic.x, ic.y, ic.x + ic.w / 2.0, ic.y + ic.h * 0.6, 3.0, ICE);
            draw_line(ic.x + ic.w, ic.y, ic.x + ic.w / 2.0, ic.y + ic.h * 0.6, 3.0, ICE);
            draw::text_t(g, F::Disp(PRESS), "INVITE RECEIVED", x + 100.0, y + 30.0, 14.0, 0.15, P1, Align::Left);
            let mut s = String::new();
            for wd in &l.words {
                if t >= wd.t - 0.02 {
                    if !s.is_empty() {
                        s.push(' ');
                    }
                    s.push_str(&wd.text.to_lowercase());
                }
            }
            draw::text_t(g, F::Disp(VT), &s, x + 100.0, y + 64.0, 34.0, 0.0, ICE, Align::Left);
            let acc = t > l.end + 0.2;
            draw::text_t(g, F::Disp(PRESS), if acc { "ACCEPTED" } else { "[A] ACCEPT" }, x + w - 20.0, y + h - 16.0, 11.0, 0.1, alpha(if acc { hex(0x45ff9a) } else { ICE }, 0.85), Align::Right);
        }
    }

    pub fn draw_lyrics(&self, g: &Gfx, _proj: &dyn Fn(Vec3) -> (Vec2, f32), t: f64, _time: f32) {
        let Some(trt) = &self.text_rt else { return };
        let (vw, vh) = (g.vw, g.vh);
        // Lyrics go into their own layer first, then get split by the seam like the world.
        set_camera(&crate::gfx::rt_cam(trt, vw, vh));
        clear_background(Color::new(0.0, 0.0, 0.0, 0.0));
        // Typed lines: current + the previous one above it, smaller.
        let cur = self.lines.iter().enumerate().filter(|(_, l)| l.mode == Mode::Type && l.t <= t + 0.05 && t < l.end + 1.2).last();
        if let Some((i, l)) = cur {
            let fade = 1.0 - clamp01(((t - l.end) as f32 - 0.7) / 0.5);
            let (ty, py, _, _, _) = lyr_layout(g);
            self.draw_type_line(g, l, t, ty, 58.0, fade);
            if let Some(prev) = self.lines[..i].iter().rev().find(|p| p.mode == Mode::Type && t - p.end < 4.0) {
                let pf = 0.35 * fade * (1.0 - clamp01(((t - prev.end) as f32 - 2.0) / 1.0));
                self.draw_type_line(g, prev, t, py, 34.0, pf);
            }
        }
        self.draw_chat(g, t);
        self.draw_slam(g, t);
        g.resume_scene();
        // Split the text layer with the seam: each half nudged apart and tinted.
        let lay = self.layout();
        let (panes, _) = panes_for(&lay, vw, vh);
        let screen = Rect::new(0.0, 0.0, vw, vh);
        let along = vec2(lay.angle.sin(), lay.angle.cos());
        let across = vec2(along.y, -along.x);
        // "unstable" / "untouchable": the lyric layer glitches.
        let glitch = self
            .kw
            .iter()
            .filter(|(_, k)| matches!(k, Kw::Unstable | Kw::Untouchable))
            .map(|(kt, _)| {
                let d = (t - kt) as f32;
                if (0.0..1.2).contains(&d) {
                    1.0 - d / 1.2
                } else {
                    0.0
                }
            })
            .fold(0.0f32, f32::max);
        let jit = if glitch > 0.0 { vec2(((t * 53.0).sin() * 24.0) as f32, ((t * 71.0).cos() * 6.0) as f32) * glitch } else { Vec2::ZERO };
        for p in &panes {
            let side = match (lay.n, p.who) {
                (1, _) => 0.0,
                (_, 0) | (_, 2) => -1.0,
                _ => 1.0,
            };
            let shift = across * side * (3.0 + lay.gap * 0.6) + along * side * 4.0 + jit * if p.who % 2 == 0 { 1.0 } else { -1.0 };
            let tint = match p.who {
                0 if lay.n > 1 => mix(WHITE, P1, 0.25),
                1 => mix(WHITE, P2, 0.25),
                _ => WHITE,
            };
            Self::composite(&p.poly, screen, &trt.texture, tint, shift);
        }
        // Cards sit on top, unsplit (system UI).
        self.draw_cards(g, t);
        self.draw_moments(g, t);
    }

    // ------------------------------------------------------------ court, balls, HUD

    /// Arcade HUD: wide techno digits, pixel labels, P1/P2 colours.
    pub fn skin(&self) -> super::visualizer::Skin {
        super::visualizer::Skin {
            digits: F::Disp(ZEN),
            digit_scale: 0.78,
            label: F::Disp(PRESS),
            title: F::Disp(KRONA),
            judge: F::Disp(BUNGEE),
            judge_scale: 0.78,
            streak: "COMBO",
            life: "HP",
            drive: "DRIVE",
            top: ICE,
            bottom: mix(P1, CYAN, 0.4),
            shade: DEEP,
            bar: CYAN,
            bar_off: alpha(ICE, 0.1),
            drive_col: P2,
            perfect: (mix(P1, ICE, 0.35), mix(P2, ICE, 0.35)),
            great: CYAN,
            good: hex(0x7d9cff),
            miss: hex(0xff3d6e),
        }
    }

    /// Balls take the colour of the half they land in: P1 left, P2 right, ice down the seam.
    pub fn ball_color(&self, kind: crate::chart::NoteKind, x: f32) -> Option<Color> {
        use crate::chart::NoteKind as K;
        let side = if x < -0.07 {
            P1
        } else if x > 0.07 {
            P2
        } else {
            mix(P1, P2, (x + 0.07) / 0.14)
        };
        match kind {
            K::Tap | K::Curve | K::Slide => Some(side),
            K::Chain => Some(mix(side, ICE, 0.45)),
            K::Smash => Some(SMASH),
            _ => None,
        }
    }

    pub fn shard_color(&self, idx: u8, n: u8) -> Color {
        match (n, idx) {
            (2, 0) => P1,
            (2, _) => P2,
            (_, 0) => P1,
            (_, 1) => ICE,
            _ => P2,
        }
    }

    /// Glass orbs with a player-coloured rim; smash in a turning hex frame; chains are ice
    /// crystals. Spikes, prisms, comets and eclipses keep the classic shapes.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_ball(&self, g: &Gfx, c: Vec2, r: f32, col: Color, kind: crate::chart::NoteKind, fade: f32, spin: f32) -> bool {
        use crate::chart::NoteKind as K;
        match kind {
            K::Chain => {
                g.additive(true);
                draw::glow_raw(g, c, r * 3.6, alpha(col, 0.5 * fade));
                g.additive(false);
                let rot = spin * 0.6;
                let pts: Vec<Vec2> = (0..4).map(|i| c + vec2((rot + i as f32 * PI * 0.5).cos(), (rot + i as f32 * PI * 0.5).sin()) * r * 1.25).collect();
                draw::poly(&pts, alpha(mix(col, WHITE, 0.55), fade));
                draw::outline(&pts, (r * 0.18).max(1.0), alpha(WHITE, 0.9 * fade), true);
                true
            }
            K::Tap | K::Curve | K::Slide | K::Smash => {
                let smash = kind == K::Smash;
                g.additive(true);
                draw::glow_raw(g, c, r * if smash { 5.0 } else { 3.4 }, alpha(col, 0.5 * fade));
                g.additive(false);
                // Glass body: deep blue core, lit from the top-left.
                let d = r * 2.0;
                let body = mix(DEEP, col, 0.55);
                draw_texture_ex(&g.tex_sphere, c.x - r, c.y - r, alpha(body, fade), DrawTextureParams { dest_size: Some(vec2(d, d)), ..Default::default() });
                g.additive(true);
                draw_texture_ex(&g.tex_spec, c.x - r, c.y - r, alpha(WHITE, 0.95 * fade), DrawTextureParams { dest_size: Some(vec2(d, d)), ..Default::default() });
                draw::ring(c, r * 0.96, (r * 0.13).max(1.4), alpha(mix(col, WHITE, 0.35), 0.95 * fade), 28);
                // Pixel glint: a little plus sign, the arcade sparkle.
                let gl = c + vec2(-r * 0.38, -r * 0.4);
                let k = (r * 0.12).max(1.0);
                draw_rectangle(gl.x - k * 2.5, gl.y - k * 0.5, k * 5.0, k, alpha(WHITE, 0.9 * fade));
                draw_rectangle(gl.x - k * 0.5, gl.y - k * 2.5, k, k * 5.0, alpha(WHITE, 0.9 * fade));
                g.additive(false);
                if smash {
                    // Turning hex frame + corner ticks: press SMASH on this one.
                    let hex_pts: Vec<Vec2> = (0..6).map(|i| c + vec2((spin * 0.5 + i as f32 * PI / 3.0).cos(), (spin * 0.5 + i as f32 * PI / 3.0).sin()) * r * 1.65).collect();
                    draw::outline(&hex_pts, (r * 0.16).max(1.6), alpha(mix(col, WHITE, 0.3), fade), true);
                    for p in &hex_pts {
                        draw::disc(*p, (r * 0.16).max(1.5), alpha(WHITE, fade), 8);
                    }
                } else if kind == K::Curve {
                    // Curves wear an orbit ring that shows the swerve.
                    draw::arc(c, r * 1.45, (r * 0.1).max(1.0), spin, spin + PI * 1.2, alpha(col, 0.8 * fade), 18);
                }
                true
            }
            _ => false,
        }
    }

    /// The court: each half tinted for its player, a pixel floor that twinkles with the
    /// music, the seam running down the middle while the screen is split, P1 / P2 painted at
    /// the near end.
    pub fn draw_court(&self, g: &Gfx, pf: &dyn Fn(f32, f32) -> Vec2, t: f64) {
        let lay = self.layout();
        let split = if lay.n >= 2 { 1.0 } else { 0.0 } * (0.4 + 0.6 * lay.tear);
        g.additive(true);
        for (u0, u1, col) in [(-1.08f32, 0.0f32, P1), (0.0, 1.08, P2)] {
            let q = [pf(u0, 1.0), pf(u1, 1.0), pf(u1, -0.18), pf(u0, -0.18)];
            draw::quad(q, [alpha(col, 0.015), alpha(col, 0.015), alpha(col, 0.09), alpha(col, 0.09)]);
        }
        // Pixel floor.
        let beat_ph = ((t - self.off) / self.beat) as f32;
        for row in 0..14 {
            let d = row as f32 / 14.0 - (beat_ph.rem_euclid(1.0) / 14.0);
            if !(0.0..=1.0).contains(&d) {
                continue;
            }
            for col_i in -7..=7 {
                let u = col_i as f32 / 7.5;
                let band = ((col_i + 7) as usize * 2) % BANDS;
                let tw = self.spectrum[band] * (1.0 - d);
                if tw < 0.12 {
                    continue;
                }
                let p = pf(u, d);
                let sz = (1.0 - d * 0.7) * 5.0;
                let c = if u < 0.0 { P1 } else { P2 };
                draw_rectangle(p.x - sz / 2.0, p.y - sz / 2.0, sz, sz, alpha(mix(c, ICE, 0.3), 0.5 * tw));
            }
        }
        // The seam down the court, with light flowing toward the player.
        if split > 0.01 {
            let a = pf(0.0, 1.0);
            let b = pf(0.0, -0.18);
            for (w, al, c) in [(18.0, 0.12, P1), (7.0, 0.25, P2), (2.5, 0.85, ICE)] {
                draw::quad([a - vec2(w * 0.15, 0.0), a + vec2(w * 0.15, 0.0), b + vec2(w, 0.0), b - vec2(w, 0.0)], [alpha(c, al * split * 0.3), alpha(c, al * split * 0.3), alpha(c, al * split), alpha(c, al * split)]);
            }
            for k in 0..4 {
                let d = 1.0 - ((beat_ph * 0.5 + k as f32 * 0.25).rem_euclid(1.0));
                let p0 = pf(0.0, d + 0.03);
                let p1 = pf(0.0, (d - 0.03).max(-0.18));
                draw::quad([p0 - vec2(2.0, 0.0), p0 + vec2(2.0, 0.0), p1 + vec2(6.0, 0.0), p1 - vec2(6.0, 0.0)], [alpha(WHITE, 0.9 * split * (1.0 - d)); 4]);
            }
        }
        g.additive(false);
        for (u, tag, col) in [(-0.78f32, "P1", P1), (0.78, "P2", P2)] {
            let p = pf(u, -0.1);
            draw::text_t(g, F::Disp(PRESS), tag, p.x, p.y, 22.0, 0.1, alpha(col, 0.35), Align::Center);
        }
    }

    /// Social-video layer (recordings with TOKI_REC_EDIT=1): a hook up front, countdowns into
    /// the drops, prompts that ask the viewer something, an end card. Drawn over the HUD.
    pub fn draw_edit(&self, g: &Gfx, t: f64, end: f64, combo: u32) {
        let (vw, vh) = (g.vw, g.vh);
        let portrait = vh > vw;
        if self.edit_t0.get().is_none() {
            self.edit_t0.set(Some(t));
        }
        // Hook and teaser run on video time (the recording may start mid-song or in the lead-in).
        let tt = (t - self.edit_t0.get().unwrap_or(t)) as f32;
        // ---- Hook: "THIS LEVEL / SPLITS YOUR SCREEN", the second line cut in half and snapping
        // together.
        let hook_end = 3.6f32;
        if tt < hook_end + 0.4 {
            let k_out = ease_in_cubic(clamp01((tt - hook_end) / 0.4));
            let y = if portrait { vh * 0.3 } else { vh * 0.36 };
            let size = if portrait { 92.0 } else { 84.0 };
            let a = 1.0 - k_out;
            draw_rectangle(0.0, 0.0, vw, vh, alpha(NAVY, 0.55 * a));
            let snap = ease_out_back(clamp01((tt - 0.5) / 0.35));
            draw::text_t(g, F::Disp(KRONA), "THIS LEVEL", vw / 2.0, y - size * 0.9, size * 0.62, 0.06, alpha(WHITE, a * clamp01(tt / 0.2)), Align::Center);
            let off = (1.0 - snap) * 60.0;
            for (dx, col) in [(-off, P1), (off, P2)] {
                draw::text_t(g, F::Disp(KRONA), "SPLITS YOUR", vw / 2.0 + dx, y + 10.0, size * 0.8, 0.04, alpha(col, a * 0.55), Align::Center);
            }
            draw::text_t(g, F::Disp(KRONA), "SPLITS YOUR", vw / 2.0, y + 10.0, size * 0.8, 0.04, alpha(WHITE, a * snap), Align::Center);
            draw::text_grad(g, F::Disp(BUNGEE), "SCREEN", vw / 2.0, y + size * 1.15, size * 1.45, 0.02, ICE, CYAN, 0.0, Align::Center);
            if a < 1.0 {
                draw_rectangle(0.0, 0.0, 0.0, 0.0, BLANK);
            }
            let pill = "SOUND ON";
            let w = draw::measure(g, F::Disp(PRESS), pill, 15.0, 0.15) + 46.0;
            let r = Rect::new(vw / 2.0 - w / 2.0, y + size * 2.1, w, 40.0);
            draw::chamfer(r, 10.0, alpha(hex(0x04102a), 0.9 * a));
            draw::chamfer_line(r, 10.0, 2.0, alpha(CYAN, a * (0.6 + 0.4 * (tt * 6.0).sin().abs())));
            draw::text_t(g, F::Disp(PRESS), pill, vw / 2.0, r.y + 20.0, 15.0, 0.15, alpha(ICE, a), Align::Center);
        }
        // ---- Teaser after the hook.
        let drop1 = self.time_of_bar(28.0);
        if tt > hook_end + 0.4 && t < drop1 - 6.0 && t < 20.0 {
            let k = ease_out_cubic(clamp01((tt - hook_end - 0.4) / 0.3)) * (1.0 - clamp01((tt - 9.0) / 0.4));
            if k > 0.0 {
                let mm = (drop1 / 60.0) as u32;
                let ss = (drop1 % 60.0) as u32;
                self.pill(g, &format!("WAIT FOR {mm}:{ss:02}"), if portrait { vh * 0.83 } else { vh - 150.0 }, k, P1);
            }
        }
        // ---- Countdowns into the three drops.
        for b in [28.0f32, 52.0, 83.0] {
            let dt = ((self.time_of_bar(b) - t) / self.beat) as f32; // beats until the drop
            if (-0.6..3.05).contains(&dt) {
                let n = dt.ceil() as i32;
                let ph = 1.0 - (dt - dt.floor());
                let (label, col) = match n {
                    3 => ("3", P1),
                    2 => ("2", P2),
                    1 => ("1", CYAN),
                    _ => ("DROP", WHITE),
                };
                let size = if n <= 0 { 150.0 } else { 220.0 } * (1.0 + 0.3 * (1.0 - ease_out_back(clamp01(ph * 3.0))));
                let a = if n <= 0 { 1.0 - clamp01((-dt) / 0.6) } else { 1.0 - ph * 0.5 };
                let y = if portrait { vh * 0.36 } else { vh * 0.3 };
                draw::text_t(g, F::Disp(BUNGEE), label, vw / 2.0 + 8.0, y + 8.0, size, 0.0, alpha(COBALT, a * 0.8), Align::Center);
                draw::text_t(g, F::Disp(BUNGEE), label, vw / 2.0, y, size, 0.0, alpha(col, a), Align::Center);
            }
        }
        // ---- Prompts that talk to the viewer.
        let first = |w: &str| self.kw.iter().find(|(_, k)| match (w, k) {
            ("score", Kw::HighScore) => true,
            _ => false,
        });
        let py = if portrait { vh * 0.83 } else { vh - 150.0 };
        if let Some((kt, _)) = first("score") {
            let d = (t - kt) as f32;
            if (0.0..4.0).contains(&d) {
                self.pill(g, "COMMENT YOUR HIGH SCORE", py, ease_out_cubic(clamp01(d / 0.3)) * (1.0 - clamp01((d - 3.6) / 0.4)), P2);
            }
        }
        if let Some(inv) = self.lines.iter().find(|l| l.mode == Mode::Card) {
            let d = (t - inv.t) as f32;
            if (0.0..3.5).contains(&d) {
                self.pill(g, "TAG YOUR PLAYER 2", py, ease_out_cubic(clamp01(d / 0.3)) * (1.0 - clamp01((d - 3.1) / 0.4)), P1);
            }
        }
        if let Some(c) = self.split_cues.first() {
            let d = (t - c) as f32;
            if (0.0..4.0).contains(&d) {
                self.pill(g, "THE SPLIT SCREEN PART", py, ease_out_cubic(clamp01(d / 0.3)) * (1.0 - clamp01((d - 3.6) / 0.4)), CYAN);
            }
        }
        let rate_t = self.time_of_bar(93.0);
        let d = (t - rate_t) as f32;
        if (0.0..5.0).contains(&d) {
            self.pill(g, "RATE THIS LEVEL 1-10", py, ease_out_cubic(clamp01(d / 0.3)) * (1.0 - clamp01((d - 4.6) / 0.4)), P2);
        }
        if combo >= 100 && combo < 103 {
            self.pill(g, &format!("{combo} COMBO"), py - 70.0, 1.0, ICE);
        }
        // ---- End card over the last bars.
        let card_t = (end - 7.0).max(self.time_of_bar(97.0));
        let d = (t - card_t) as f32;
        if d > 0.0 {
            let k = ease_out_cubic(clamp01(d / 0.6));
            draw_rectangle(0.0, 0.0, vw, vh, alpha(NAVY, 0.72 * k));
            let y = vh * if portrait { 0.36 } else { 0.32 };
            let gap = 22.0 + 50.0 * (1.0 - k);
            let size = if portrait { 96.0 } else { 104.0 };
            draw::text_t(g, F::Disp(KRONA), "SPLIT", vw / 2.0 - gap, y, size, 0.04, alpha(P1, k), Align::Right);
            draw::text_t(g, F::Disp(KRONA), "SCREEN", vw / 2.0 + gap, y, size, 0.04, alpha(P2, k), Align::Left);
            draw::text_t(g, F::Disp(PRESS), "SOUTH ARCADE", vw / 2.0, y + size * 0.95, 20.0, 0.4, alpha(ICE, k * 0.85), Align::Center);
            let k2 = ease_out_cubic(clamp01((d - 0.5) / 0.5));
            draw::text_t(g, F::Disp(ZEN), "PLAY IT FREE ON TOKI", vw / 2.0, y + size * 2.0, 46.0, 0.02, alpha(WHITE, k2), Align::Center);
            draw::text_t(g, F::Disp(PRESS), "TOKIGAME.COM", vw / 2.0, y + size * 2.0 + 64.0, 22.0, 0.3, alpha(CYAN, k2), Align::Center);
            let k3 = ease_out_cubic(clamp01((d - 1.1) / 0.5));
            self.pill(g, "FOLLOW FOR MORE LEVELS", y + size * 2.0 + 170.0, k3, P2);
        }
    }

    fn pill(&self, g: &Gfx, text: &str, y: f32, k: f32, col: Color) {
        if k <= 0.0 {
            return;
        }
        let size = if g.vh > g.vw { 26.0 } else { 22.0 };
        let w = draw::measure(g, F::Disp(PRESS), text, size, 0.1) + 70.0;
        let h = size * 2.4;
        let x = g.vw / 2.0 - w / 2.0;
        let yy = y + (1.0 - k) * 30.0;
        let r = Rect::new(x, yy - h / 2.0, w, h);
        draw::chamfer(r, 14.0, alpha(hex(0x04102a), 0.92 * k));
        draw::chamfer_line(r, 14.0, 3.0, alpha(col, k));
        draw::text_t(g, F::Disp(PRESS), text, g.vw / 2.0, yy, size, 0.1, alpha(WHITE, k), Align::Center);
    }

    /// Game-UI moments on trigger words: ONLINE, HIGH SCORE, the aim reticle, the shield.
    fn draw_moments(&self, g: &Gfx, t: f64) {
        let (vw, vh) = (g.vw, g.vh);
        for (kt, k) in &self.kw {
            let d = (t - kt) as f32;
            if !(-0.3..4.0).contains(&d) {
                continue;
            }
            match k {
                Kw::Online => {
                    let k_in = ease_out_back(clamp01((d + 0.2) / 0.35));
                    let k_out = ease_in_cubic(clamp01((d - 2.6) / 0.4));
                    let y = lerp(-60.0, 34.0, k_in) - 100.0 * k_out;
                    let txt = "PLAYER 2 IS ONLINE";
                    let w = draw::measure(g, F::Disp(PRESS), txt, 16.0, 0.12) + 80.0;
                    let r = Rect::new(vw / 2.0 - w / 2.0, y - 22.0, w, 44.0);
                    draw::chamfer(r, 12.0, alpha(hex(0x04102a), 0.9));
                    draw::chamfer_line(r, 12.0, 2.0, alpha(hex(0x45ff9a), 0.9));
                    let blink = 0.6 + 0.4 * ((t * 5.0) as f32).sin().abs();
                    draw::disc(vec2(r.x + 26.0, y), 7.0, alpha(hex(0x45ff9a), blink), 14);
                    draw::text_t(g, F::Disp(PRESS), txt, r.x + 46.0, y, 16.0, 0.12, ICE, Align::Left);
                }
                Kw::HighScore => {
                    if d > 3.2 {
                        continue;
                    }
                    let k_in = ease_out_cubic(clamp01((d + 0.2) / 0.3));
                    let k_out = ease_in_cubic(clamp01((d - 2.8) / 0.4));
                    let a = k_in * (1.0 - k_out);
                    let w = 380.0;
                    let x = lerp(-w, 40.0, k_in) - k_out * (w + 60.0);
                    let y = vh * 0.24;
                    let r = Rect::new(x, y, w, 170.0);
                    draw::chamfer(r, 14.0, alpha(hex(0x050d26), 0.9 * a));
                    draw::chamfer_line(r, 14.0, 2.0, alpha(P1, 0.9 * a));
                    draw::text_t(g, F::Disp(PRESS), "HIGH SCORES", x + 24.0, y + 30.0, 15.0, 0.15, alpha(CYAN, a), Align::Left);
                    let roll = clamp01(d / 1.6);
                    let rows = [("P1", P1, 987_650.0f32), ("P2", P2, 999_990.0)];
                    for (i, (tag, col, val)) in rows.iter().enumerate() {
                        let yy = y + 78.0 + i as f32 * 48.0;
                        let v = (val * ease_out_cubic(roll)) as u64;
                        draw::text_t(g, F::Disp(PRESS), tag, x + 24.0, yy, 16.0, 0.0, alpha(*col, a), Align::Left);
                        draw::text_t(g, F::Disp(VT), &format!("{v:07}"), x + w - 24.0, yy, 40.0, 0.05, alpha(ICE, a), Align::Right);
                    }
                }
                Kw::Aim => {
                    if d > 2.4 {
                        continue;
                    }
                    let c = vec2(vw / 2.0, vh * 0.2);
                    let lock = ease_out_back(clamp01(d / 0.5));
                    let a = 1.0 - clamp01((d - 1.8) / 0.6);
                    let r = lerp(160.0, 70.0, lock);
                    g.additive(true);
                    draw::ring(c, r, 2.5, alpha(CYAN, 0.8 * a), 48);
                    draw::ring(c, r * 0.35, 2.0, alpha(ICE, 0.7 * a), 32);
                    for i in 0..4 {
                        let ang = i as f32 * PI * 0.5 + (1.0 - lock) * 0.8;
                        let dir = vec2(ang.cos(), ang.sin());
                        let p0 = c + dir * (r * 0.55);
                        let p1 = c + dir * (r * 1.25);
                        draw_line(p0.x, p0.y, p1.x, p1.y, 3.0, alpha(ICE, 0.9 * a));
                    }
                    draw::glow_raw(g, c, 40.0, alpha(CYAN, 0.4 * a * lock));
                    g.additive(false);
                    if lock > 0.95 {
                        draw::text_t(g, F::Disp(PRESS), "LOCKED", c.x, c.y + r + 26.0, 13.0, 0.25, alpha(CYAN, a), Align::Center);
                    }
                }
                Kw::Untouchable => {
                    if d > 1.8 {
                        continue;
                    }
                    let c = vec2(vw / 2.0, vh * 0.19);
                    let k = ease_out_cubic(clamp01(d / 0.4));
                    let a = (1.0 - clamp01((d - 1.0) / 0.8)) * k;
                    let r = 120.0 + 40.0 * k;
                    g.additive(true);
                    // Hex shield.
                    let pts: Vec<Vec2> = (0..6).map(|i| c + vec2((i as f32 * PI / 3.0 + PI / 6.0).cos(), (i as f32 * PI / 3.0 + PI / 6.0).sin()) * r).collect();
                    draw::outline(&pts, 3.0, alpha(CYAN, 0.9 * a), true);
                    let inner: Vec<Vec2> = pts.iter().map(|p| c + (*p - c) * 0.8).collect();
                    draw::outline(&inner, 1.5, alpha(ICE, 0.5 * a), true);
                    draw::glow_raw(g, c, r * 1.4, alpha(AZURE, 0.25 * a));
                    g.additive(false);
                }
                Kw::TurnUp => {
                    if d > 0.8 || d < 0.0 {
                        continue;
                    }
                    g.additive(true);
                    draw_rectangle(-200.0, -200.0, vw + 400.0, vh + 400.0, alpha(mix(CYAN, WHITE, 0.5), 0.3 * (1.0 - d / 0.8)));
                    g.additive(false);
                }
                Kw::Play | Kw::Unstable => {}
            }
        }
    }
}
