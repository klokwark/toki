//! Visualizer theme for the gameplay scene (songs with `"mode": "visualizer"`):
//! the level is played in black and white, the sky becomes a music visualizer
//! (treated cover art + spectrum ring, hand-drawn doodles, hearts, flag ribbons),
//! choruses flood with the lesbian-flag sunset palette, and the lyrics land word by word.
//!
//! Lyrics: `*.lrc` (line times) + `lyrics.words.json` ([{"t","e","w","l"}], word times
//! from tools/align_lyrics.py). Without the word file, words are spread by syllables.

use crate::analysis::BANDS;
use crate::gfx::draw::{self, F};
use crate::gfx::Gfx;
use crate::show::{Section, Show};
use crate::song::{LoadedSong, SongEntry};
use crate::util::*;
use macroquad::prelude::*;

/// Lesbian flag (7 stripes), top to bottom.
const FLAG: [u32; 7] = [0xd52d00, 0xef7627, 0xff9a56, 0xffffff, 0xd162a4, 0xb55690, 0xa30262];

pub fn flag(i: usize) -> Color {
    hex(FLAG[i % 7])
}

/// Smooth walk through the coloured flag stripes (white skipped).
pub fn flag_at(k: f32) -> Color {
    const C: [usize; 6] = [0, 1, 2, 4, 5, 6];
    let x = k.rem_euclid(1.0) * 6.0;
    let i = x.floor() as usize;
    mix(flag(C[i % 6]), flag(C[(i + 1) % 6]), x.fract())
}

#[derive(Clone)]
struct Word {
    t: f64,
    text: String,
    /// What is drawn (upper-cased, or reshaped + reversed for Arabic).
    shown: String,
    font: F,
    /// 0 plain · 1 chrome · 2 sticker · 3 hollow · 4 holo
    style: u8,
    /// 0 pop · 1 drop · 2 glitch · 3 spin · 4 stretch · 5 typewriter
    anim: u8,
    tilt: f32,
}

#[derive(Clone)]
struct Line {
    t: f64,
    end: f64,
    words: Vec<Word>,
    /// Arabic line: laid out right to left.
    rtl: bool,
    /// The hook ("... a boy" lines): giant slammed words, camera punches.
    hook: bool,
}

fn is_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
}

/// Y2K ransom-note styling: every word its own face, finish and entrance.
fn style_words(lines: &mut [Line], n_fonts: usize) {
    for (li, line) in lines.iter_mut().enumerate() {
        line.rtl = line.words.iter().any(|w| is_arabic(&w.text));
        let joined: String = line.words.iter().map(|w| w.text.to_lowercase()).collect::<Vec<_>>().join(" ");
        line.hook = joined.contains("boy");
        for (k, w) in line.words.iter_mut().enumerate() {
            let h = |salt: u64| hash01(li as u64 * 977 + k as u64 * 31 + 5, salt);
            if line.hook {
                // Hook words: the heaviest faces only, chrome or sticker, slamming in.
                const HEAVY: [u8; 4] = [1, 2, 13, 18];
                w.font = if k % 3 == 0 { F::Hero } else { F::Disp(HEAVY[(h(2) * 4.0) as usize % 4]) };
                w.shown = w.text.to_uppercase();
                w.style = if k % 2 == 0 { 1 } else { 2 };
                w.anim = 0;
                w.tilt = (h(5) - 0.5) * 0.12;
                continue;
            }
            if line.rtl {
                w.font = F::Arabic;
                w.shown = ar_reshaper::reshape_line(&w.text).chars().rev().collect();
                w.style = [0u8, 1, 4][(h(3) * 3.0) as usize % 3];
            } else {
                w.font = if h(1) < 0.18 { F::Hero } else { F::Disp((h(2) * n_fonts as f32) as u8) };
                w.shown = w.text.to_uppercase();
                w.style = (h(3) * 5.0) as u8 % 5;
            }
            w.anim = (h(4) * 6.0) as u8 % 6;
            w.tilt = (h(5) - 0.5) * 0.2;
        }
    }
}

/// A doodle or heart floating in the 3D world (court coordinates: x across, y up, z depth).
struct Floater {
    kind: u8,
    pos: Vec3,
    size: f32,
    rot: f32,
    spin: f32,
    seed: u64,
    /// Hearts: coloured, short-lived.
    heart: Option<(Color, f32)>,
}

pub struct VizLayer {
    lines: Vec<Line>,
    cover_bw: Option<Texture2D>,
    cover_duo: Option<Texture2D>,
    floaters: Vec<Floater>,
    spectrum: [f32; BANDS],
    bass: f32,
    /// 0 = black & white verse, 1 = full colour chorus.
    pub color_amt: f32,
    /// Distance the world has travelled toward the camera (one tunnel ring per beat).
    travel: f32,
    last_sec: Option<Section>,
    last_bar: i64,
    flash: f32,
    /// Glyphs still to rasterize before the words need them: (font, chars, raster size step).
    warm: Vec<(F, Vec<char>, usize)>,
}

/// Tunnel ring spacing (world units) — one ring passes the paddle every beat.
const RING_GAP: f32 = 1.6;
/// Where sung words hang in the sky: depth and height above the court.
const WORD_Z: f32 = 3.0;
/// Centre height of the lyric block (rows spread around it, so nothing clips the top).
const WORD_Y: f32 = 1.62;

fn syllables(w: &str) -> f32 {
    let mut n = 0;
    let mut prev = false;
    for c in w.chars() {
        let v = "aeiouyAEIOUY".contains(c);
        if v && !prev {
            n += 1;
        }
        prev = v;
    }
    n.max(1) as f32
}

fn load_lines(entry: &SongEntry) -> Vec<Line> {
    let raw = crate::song::load_lyrics(entry);
    let mut lines: Vec<Line> = Vec::new();
    for (i, (t, text)) in raw.iter().enumerate() {
        let next = raw.get(i + 1).map(|r| r.0).unwrap_or(t + 5.0);
        if text.trim().is_empty() {
            continue;
        }
        let toks: Vec<&str> = text.split_whitespace().collect();
        let span = (next - t).clamp(0.6, 6.0) * 0.86;
        let total: f32 = toks.iter().map(|w| syllables(w)).sum();
        let mut acc = 0.0f32;
        let words = toks
            .iter()
            .map(|w| {
                let wt = t + span * (acc / total) as f64;
                acc += syllables(w);
                Word { t: wt, text: w.to_string(), shown: String::new(), font: F::Hero, style: 0, anim: 0, tilt: 0.0 }
            })
            .collect();
        lines.push(Line { t: *t, end: next, words, rtl: false, hook: false });
    }
    // Exact word timings, by position (line index + order), so repeated words never swap.
    if let Some(s) = entry.read_text("lyrics.words.json") {
        if let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&s) {
            let mut k_in_line = vec![0usize; lines.len()];
            for w in v {
                let (Some(t), Some(l)) = (w["t"].as_f64(), w["l"].as_u64()) else { continue };
                let l = l as usize;
                if let Some(line) = lines.get_mut(l) {
                    let k = k_in_line[l];
                    if let Some(word) = line.words.get_mut(k) {
                        word.t = t;
                    }
                    k_in_line[l] += 1;
                }
            }
            for line in lines.iter_mut() {
                if let Some(f) = line.words.first() {
                    line.t = line.t.min(f.t);
                }
            }
        }
    }
    lines
}

/// High-contrast mono and a flag-sunset duotone version of the cover.
fn treated_covers(entry: &SongEntry) -> (Option<Texture2D>, Option<Texture2D>) {
    let Some(bytes) = entry.read("cover.png").or_else(|| entry.read("cover.jpg")) else { return (None, None) };
    let Ok(img) = Image::from_file_with_format(&bytes, None) else { return (None, None) };
    let mut bw = img.clone();
    let mut duo = img.clone();
    let stops = [hex(0x0b0006), hex(0xa30262), hex(0xd162a4), hex(0xff9a56), hex(0xffffff)];
    for y in 0..img.height() as u32 {
        for x in 0..img.width() as u32 {
            let c = img.get_pixel(x, y);
            let l = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
            let l = ((l - 0.08) / 0.84).clamp(0.0, 1.0);
            let l = l * l * (3.0 - 2.0 * l);
            bw.set_pixel(x, y, Color::new(l, l, l, 1.0));
            let k = l * 4.0;
            let i = (k.floor() as usize).min(3);
            duo.set_pixel(x, y, mix(stops[i], stops[i + 1], k - i as f32));
        }
    }
    let a = Texture2D::from_image(&bw);
    let b = Texture2D::from_image(&duo);
    a.set_filter(FilterMode::Linear);
    b.set_filter(FilterMode::Linear);
    (Some(a), Some(b))
}

/// Filled ellipse (soft halos behind lyrics).
fn draw_ellipse_like(c: Vec2, rx: f32, ry: f32, col: Color) {
    let pts: Vec<Vec2> = (0..36).map(|i| {
        let a = i as f32 / 36.0 * std::f32::consts::TAU;
        c + vec2(a.cos() * rx, a.sin() * ry)
    }).collect();
    draw::poly(&pts, col);
}

/// Hand-drawn doodle shapes (unit size), redrawn with a jitter that "boils" at 12 fps.
fn doodle(kind: u8, c: Vec2, size: f32, rot: f32, seed: u64, frame: u64, col: Color) {
    let pts: Vec<Vec2> = match kind {
        0 => (0..=10)
            .map(|i| {
                let a = i as f32 / 10.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let r = if i % 2 == 0 { 1.0 } else { 0.42 };
                vec2(a.cos(), a.sin()) * r
            })
            .collect(),
        1 => (0..=24)
            .map(|i| {
                let a = i as f32 / 24.0 * std::f32::consts::TAU;
                let x = 16.0 * a.sin().powi(3);
                let y = -(13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos());
                vec2(x, y) / 17.0
            })
            .collect(),
        2 => (0..=40)
            .map(|i| {
                let a = i as f32 / 40.0 * std::f32::consts::TAU * 2.2;
                vec2(a.cos(), a.sin()) * (0.12 + i as f32 / 40.0 * 0.9)
            })
            .collect(),
        3 => vec![vec2(-1.0, 0.6), vec2(-1.0, -0.4), vec2(-0.5, 0.1), vec2(0.0, -0.7), vec2(0.5, 0.1), vec2(1.0, -0.4), vec2(1.0, 0.6), vec2(-1.0, 0.6)],
        4 => {
            let mut v: Vec<Vec2> = (0..=16)
                .map(|i| {
                    let a = i as f32 / 16.0 * std::f32::consts::PI;
                    vec2(-a.cos(), -a.sin() * 0.55)
                })
                .collect();
            v.extend((0..=16).map(|i| {
                let a = i as f32 / 16.0 * std::f32::consts::PI;
                vec2(a.cos(), a.sin() * 0.55)
            }));
            v
        }
        _ => vec![vec2(0.0, -1.0), vec2(0.0, 1.0), vec2(0.0, 0.0), vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 0.0), vec2(-0.6, -0.6), vec2(0.6, 0.6), vec2(0.0, 0.0), vec2(0.6, -0.6), vec2(-0.6, 0.6)],
    };
    let (s, co) = rot.sin_cos();
    for pass in 0..2u64 {
        let world: Vec<Vec2> = pts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let j = vec2(hash01(seed + i as u64 * 13 + pass * 101, frame) - 0.5, hash01(seed + i as u64 * 17 + pass * 103, frame + 7) - 0.5) * 0.09;
                let q = *p + j;
                c + vec2(q.x * co - q.y * s, q.x * s + q.y * co) * size
            })
            .collect();
        draw::outline(&world, if pass == 0 { 2.6 } else { 1.4 }, alpha(col, if pass == 0 { col.a } else { col.a * 0.55 }), false);
    }
    if kind == 4 {
        draw::disc(c, size * 0.2, col, 14);
    }
}

impl VizLayer {
    pub fn new(entry: &SongEntry, n_fonts: usize) -> VizLayer {
        let (cover_bw, cover_duo) = treated_covers(entry);
        let mut rng = Rng::new(hash_str(&entry.id));
        let floaters = (0..26)
            .map(|i| {
                let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                Floater {
                    kind: (i % 6) as u8,
                    pos: vec3(side * rng.range(1.4, 4.2), rng.range(0.4, 3.4), rng.range(0.0, 30.0)),
                    size: rng.range(0.22, 0.5),
                    rot: rng.range(0.0, 6.28),
                    spin: rng.range(-0.6, 0.6),
                    seed: i as u64 * 7919,
                    heart: None,
                }
            })
            .collect();
        let mut lines = load_lines(entry);
        style_words(&mut lines, n_fonts);
        let mut per_font: Vec<(F, Vec<char>)> = Vec::new();
        for w in lines.iter().flat_map(|l| l.words.iter()) {
            let i = match per_font.iter().position(|(f, _)| *f == w.font) {
                Some(i) => i,
                None => {
                    per_font.push((w.font, Vec::new()));
                    per_font.len() - 1
                }
            };
            for c in w.shown.chars() {
                if !per_font[i].1.contains(&c) {
                    per_font[i].1.push(c);
                }
            }
        }
        // Small sizes first; each font's atlas is uploaded once, after its last size.
        let mut warm = Vec::new();
        for (f, chars) in per_font {
            for k in (0..=draw::COARSE_N).rev() {
                warm.push((f, chars.clone(), k));
            }
        }
        VizLayer {
            warm,
            lines,
            cover_bw,
            cover_duo,
            floaters,
            spectrum: [0.0; BANDS],
            bass: 0.0,
            color_amt: 0.0,
            travel: 0.0,
            last_sec: None,
            last_bar: i64::MIN,
            flash: 0.0,
        }
    }

    /// Rasterize upcoming lyric glyphs for up to `budget_ms` this frame (see draw::warm).
    pub fn warm_step(&mut self, g: &Gfx, budget_ms: f32) {
        let t0 = std::time::Instant::now();
        while let Some((f, chars, k)) = self.warm.pop() {
            draw::warm(g, f, &chars, k);
            if t0.elapsed().as_secs_f32() * 1000.0 > budget_ms {
                break;
            }
        }
    }

    /// Level accent: white in the verses, the flag sunset (slowly cycling) on choruses.
    pub fn accent(&self, t: f64) -> Color {
        mix(hex(0xf4f2f6), flag_at(t as f32 * 0.04), self.color_amt)
    }

    pub fn accent2(&self, t: f64) -> Color {
        mix(hex(0xbdbdbd), flag_at(t as f32 * 0.04 + 0.5), self.color_amt)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, dt: f32, t: f64, song: &LoadedSong, show: &Show, beat_len: f64, offset: f64) {
        let t = t.max(0.0);
        let a = &song.analysis;
        let mut sp = [0.0f32; BANDS];
        a.spectrum_at(t, &mut sp);
        for (o, v) in self.spectrum.iter_mut().zip(sp.iter()) {
            *o = if *v > *o { damp(*o, *v, 40.0, dt) } else { damp(*o, *v, 8.0, dt) };
        }
        let kick = a.low_max(t, 0.03);
        self.bass = if kick > self.bass { kick } else { damp(self.bass, 0.0, 6.0, dt) };
        let sec = show.part_at(t).map(|(p, _)| p.section);
        let chorus = sec == Some(Section::Drop);
        self.color_amt = damp(self.color_amt, if chorus { 1.0 } else { 0.0 }, 3.0, dt);
        if sec != self.last_sec {
            if self.last_sec.is_some() {
                self.flash = 1.0;
            }
            self.last_sec = sec;
        }
        self.flash = (self.flash - dt * 2.5).max(0.0);
        // The world flies toward the camera at one ring per beat (faster on choruses).
        let speed = RING_GAP / beat_len as f32 * (1.0 + 0.6 * self.color_amt);
        self.travel += speed * dt;
        let bar = ((t - offset) / (beat_len * 4.0)).floor() as i64;
        if bar != self.last_bar {
            self.last_bar = bar;
            if chorus {
                let mut rng = Rng::new(bar as u64 * 31 + 7);
                for i in 0..6 {
                    let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                    self.floaters.push(Floater {
                        kind: 1,
                        pos: vec3(side * rng.range(0.8, 3.6), rng.range(0.6, 3.0), rng.range(18.0, 26.0)),
                        size: rng.range(0.3, 0.6),
                        rot: 0.0,
                        spin: 0.0,
                        seed: bar as u64 * 7 + i,
                        heart: Some((flag([0, 1, 2, 4, 5, 6][i as usize % 6]), 0.0)),
                    });
                }
            }
        }
        self.step_floaters(dt, speed);
    }

    /// Song select: the tunnel without the song. It drifts toward the camera, the dots ripple
    /// on the preview's beat and the flag colours come in when the preview is loud.
    pub fn menu_idle(&mut self, dt: f32, pulse: f32, energy: f32) {
        let hit = pulse * (0.3 + 0.7 * energy);
        self.bass = if hit > self.bass { hit } else { damp(self.bass, 0.0, 6.0, dt) };
        self.color_amt = damp(self.color_amt, smoothstep(0.35, 0.7, energy), 1.5, dt);
        let speed = RING_GAP * 0.9 * (1.0 + 0.6 * self.color_amt);
        self.travel += speed * dt;
        self.step_floaters(dt, speed);
    }

    fn step_floaters(&mut self, dt: f32, speed: f32) {
        for f in self.floaters.iter_mut() {
            f.pos.z -= speed * dt;
            f.rot += f.spin * dt;
            if let Some((_, life)) = &mut f.heart {
                *life += dt;
            } else if f.pos.z < -1.2 {
                f.pos.z += 31.0;
            }
        }
        self.floaters.retain(|f| f.heart.map(|(_, l)| l < 6.0 && f.pos.z > -1.2).unwrap_or(true));
    }

    /// The 3D world around the court (world layer, instead of the concert stage).
    /// `proj` maps a court point to (screen pos, pixels per world unit).
    pub fn draw_world(&self, g: &Gfx, proj: &dyn Fn(Vec3) -> (Vec2, f32), time: f32, pulse: f32, title: &str, artist: &str) {
        let (vw, vh) = (g.vw, g.vh);
        let ca = self.color_amt;
        draw_rectangle(-60.0, -60.0, vw + 120.0, vh + 120.0, hex(0x040404));
        let vp = proj(vec3(0.0, 1.3, 400.0)).0;
        // Halftone dot field rippling out from the vanishing point on the beat.
        let cols = 44;
        let sp = vw / cols as f32;
        let rows = (vh / sp) as i32 + 1;
        let mut dots: Vec<(Vec2, f32, Color)> = Vec::with_capacity((cols * rows.max(0) as usize) as usize);
        for gy in 0..rows {
            for gx in 0..cols {
                let p = vec2((gx as f32 + 0.5) * sp, (gy as f32 + 0.5) * sp);
                let d = (p - vp).length();
                let wave = ((d * 0.011 - self.travel * 0.9).sin() * 0.5 + 0.5).powf(2.0);
                let r = sp * 0.36 * (0.08 + 0.92 * wave * (0.35 + 0.65 * self.bass.max(0.3 * pulse)));
                if r < 0.8 {
                    continue;
                }
                let col = mix(Color::new(0.2, 0.2, 0.2, 1.0), flag_at(gx as f32 / cols as f32 * 0.8 + time * 0.03), ca * 0.8);
                dots.push((p, r, alpha(col, 0.55)));
            }
        }
        draw::discs(&dots, 8);
        // The photo at the end of the tunnel, glitch-sliced on the kick.
        let s = 820.0 * (1.0 + 0.04 * self.bass);
        let rect = Rect::new(vp.x - s / 2.0, vp.y - s * 0.62, s, s);
        let tex = if ca > 0.5 { self.cover_duo.as_ref() } else { self.cover_bw.as_ref() };
        if let Some(tx) = tex {
            let (tw, th) = (tx.width(), tx.height());
            let slices = 14;
            for k in 0..slices {
                let f0 = k as f32 / slices as f32;
                let jitter = if self.bass > 0.55 { (hash01(k as u64, (time * 24.0) as u64) - 0.5) * 60.0 * self.bass } else { 0.0 };
                draw_texture_ex(
                    tx,
                    rect.x + jitter,
                    rect.y + f0 * s,
                    Color::new(1.0, 1.0, 1.0, 0.42),
                    DrawTextureParams { dest_size: Some(vec2(s, s / slices as f32 + 1.0)), source: Some(Rect::new(0.0, f0 * th, tw, th / slices as f32)), ..Default::default() },
                );
            }
        }
        draw::grad_v(Rect::new(rect.x - 2.0, rect.y + s * 0.55, s + 4.0, s * 0.46), alpha(hex(0x040404), 0.0), hex(0x040404));
        let fog = |z: f32| (1.0 - z / 34.0).clamp(0.0, 1.0);
        // Chorus: the flag runs down both walls of the highway.
        g.additive(true);
        if ca > 0.01 {
            for side in [-1.0f32, 1.0] {
                for i in 0..7 {
                    let y0 = 0.15 + i as f32 * 0.32;
                    for k in 0..18 {
                        let z0 = k as f32 * 2.0 - self.travel.rem_euclid(2.0);
                        let z1 = z0 + 1.5;
                        if z1 < 0.05 {
                            continue;
                        }
                        let z0 = z0.max(0.05);
                        let x = side * 3.4;
                        let q = [proj(vec3(x, y0, z0)).0, proj(vec3(x, y0, z1)).0, proj(vec3(x, y0 + 0.26, z1)).0, proj(vec3(x, y0 + 0.26, z0)).0];
                        draw::quad(q, [alpha(flag(i), 0.22 * ca * fog(z0)); 4]);
                    }
                }
            }
        }
        if self.flash > 0.0 {
            draw::glow_ellipse_raw(g, vp, vw * 0.6, vh * 0.5, alpha(mix(WHITE, flag(4), ca), 0.35 * self.flash));
        }
        g.additive(false);
        // Marquees: the title and artist scroll down the tunnel walls, each pass a new face.
        let n_fonts = g.fonts.display.len() as u64;
        let words = [title.to_uppercase(), artist.to_uppercase()];
        let gap = 5.0;
        for (wi, (side, y)) in [(-1.0f32, 3.0f32), (1.0, 0.45), (-1.0, 0.45), (1.0, 3.0)].iter().enumerate() {
            for k in 0..7 {
                let slot = k as f32 * gap - (self.travel * 0.8 + wi as f32 * 1.7).rem_euclid(gap);
                let z = slot + 0.6;
                if z < 0.6 || z > 32.0 {
                    continue;
                }
                let (p, sc) = proj(vec3(side * 3.6, *y, z));
                let idx = ((self.travel * 0.8 / gap) as i64 + k as i64 + wi as i64 * 3).unsigned_abs();
                let font = F::Disp((idx % n_fonts.max(1)) as u8);
                let text = &words[(wi + k) % 2];
                let size = 0.62 * sc;
                if size < 6.0 {
                    continue;
                }
                let col = mix(WHITE, flag_at(idx as f32 * 0.17 + time * 0.05), ca);
                draw::text_rot(g, font, text, p.x, p.y, size, 0.0, alpha(col, 0.16 * fog(z) * (z / 2.0).min(1.0)));
            }
        }
        // Chrome Y2K sparkles turning slowly in the dark.
        g.additive(true);
        for k in 0..9 {
            let side = if k % 2 == 0 { -1.0 } else { 1.0 };
            let z = (k as f32 * 3.7 + 2.0 - self.travel * 0.5).rem_euclid(30.0) + 0.4;
            let (p, sc) = proj(vec3(side * (2.0 + (k % 3) as f32 * 0.8), 1.4 + (k % 4) as f32 * 0.6, z));
            let r = sc * 0.55 * (1.0 + 0.25 * pulse);
            if r < 3.0 {
                continue;
            }
            let col = mix(WHITE, flag_at(k as f32 / 9.0 + time * 0.05), ca);
            draw::sparkle(p, r, time * 0.6 + k as f32, alpha(col, 0.8 * fog(z)));
            draw::glow_raw(g, p, r * 0.6, alpha(col, 0.35 * fog(z)));
        }
        g.additive(false);
        // Doodles and hearts floating past at every depth.
        let frame = (time * 12.0) as u64;
        for fl in &self.floaters {
            if fl.pos.z < 0.1 {
                continue;
            }
            let (p, sc) = proj(fl.pos);
            let size = fl.size * sc;
            if size < 3.0 || p.x < -200.0 || p.x > vw + 200.0 {
                continue;
            }
            let f = fog(fl.pos.z) * (fl.pos.z / 0.8).min(1.0);
            let col = match fl.heart {
                Some((c, life)) => alpha(c, 0.95 * f * (1.0 - (life / 6.0).powi(2))),
                None => alpha(mix(WHITE, flag([0, 2, 4, 6][(fl.seed % 4) as usize]), ca * 0.8), (0.4 + 0.35 * pulse) * f),
            };
            doodle(fl.kind, p, size * (1.0 + 0.1 * pulse), fl.rot, fl.seed, frame, col);
        }
    }

    /// Lyrics as objects in the world: each word flies in from deep down the tunnel and
    /// lands in the sky the moment it is sung (Y2K ransom-note styling, a different face
    /// and entrance per word); finished lines fly past the camera.
    pub fn draw_lyrics_3d(&self, g: &Gfx, proj: &dyn Fn(Vec3) -> (Vec2, f32), t: f64, time: f32) {
        let ca = self.color_amt;
        let Some(li) = self.lines.iter().rposition(|l| l.t - 1.6 <= t) else { return };
        let mut show: Vec<(usize, f32)> = vec![(li, 0.0)];
        if li > 0 {
            let out = (t - self.lines[li].t) as f32;
            if out < 1.2 {
                show.push((li - 1, out.max(0.0)));
            }
        }
        let (_, s_ref) = proj(vec3(0.0, WORD_Y, WORD_Z));
        for (idx, out) in show {
            let line = &self.lines[idx];
            let size_ref = if line.hook { 0.8 } else { 0.56 };
            if idx == li {
                // A dark halo so the words always read against the visuals.
                let (c, sc) = proj(vec3(0.0, WORD_Y, WORD_Z));
                for k in 0..3 {
                    let f = 1.0 - k as f32 * 0.25;
                    draw_ellipse_like(c, sc * 3.4 * f, sc * size_ref * 1.25 * f, alpha(BLACK, 0.22));
                }
            }
            let leaving = if idx != li { out } else { ((t - line.end) as f32 - 0.4).max(0.0) };
            let px = size_ref * s_ref;
            let widths: Vec<f32> = line.words.iter().map(|w| draw::measure(g, w.font, &w.shown, px, 0.0) / s_ref).collect();
            let gap = size_ref * 0.34;
            let order: Vec<usize> = if line.rtl { (0..line.words.len()).rev().collect() } else { (0..line.words.len()).collect() };
            let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
            let mut rw = 0.0;
            for &i in &order {
                if rw + widths[i] > 5.4 && !rows.last().unwrap().is_empty() {
                    rows.push(Vec::new());
                    rw = 0.0;
                }
                rows.last_mut().unwrap().push(i);
                rw += widths[i] + gap;
            }
            if line.rtl {
                rows.reverse(); // first sung row on top
            }
            let current = line.words.iter().rposition(|w| w.t <= t);
            let nrows = rows.len() as f32;
            for (ri, row) in rows.iter().enumerate() {
                let total: f32 = row.iter().map(|i| widths[*i]).sum::<f32>() + gap * (row.len().saturating_sub(1)) as f32;
                let mut x = -total / 2.0;
                let y = WORD_Y + ((nrows - 1.0) * 0.5 - ri as f32) * size_ref * 1.2;
                for &i in row {
                    let w = &line.words[i];
                    let until = (w.t - t) as f32;
                    let cx = x + widths[i] / 2.0;
                    x += widths[i] + gap;
                    let z = WORD_Z + until.max(0.0) * 7.0 - leaving * 9.0;
                    if !(0.25..=22.0).contains(&z) {
                        continue;
                    }
                    let (p, sc) = proj(vec3(cx, y, z));
                    let size = size_ref * sc;
                    let a_out = (1.0 - leaving / 0.9).clamp(0.0, 1.0);
                    if until > 0.0 {
                        // Incoming: a ghost of the word sliding down the tunnel.
                        let a = (0.18 + 0.35 * (1.0 - (until / 2.0).min(1.0))) * a_out;
                        draw::text_rot(g, w.font, &w.shown, p.x, p.y, size, w.tilt, alpha(WHITE, a));
                        continue;
                    }
                    let since = -until;
                    let k = clamp01(since / 0.28);
                    let mut rot = w.tilt;
                    let mut sz = size;
                    if line.hook {
                        // Slam: arrives huge and crashes down into place.
                        sz *= 1.0 + 0.9 * (1.0 - ease_out_expo(clamp01(since / 0.16)));
                    }
                    let mut pos = p;
                    let mut text: &str = &w.shown;
                    let typed: String;
                    match w.anim {
                        0 => sz *= 1.0 + 0.4 * (1.0 - ease_out_back(k)),
                        1 => pos.y -= size * 1.1 * (1.0 - ease_out_back(k)),
                        3 => rot += (1.0 - ease_out_back(k)) * std::f32::consts::PI,
                        4 => sz *= 1.0 + 0.9 * (1.0 - ease_out_expo(k)),
                        5 => {
                            let n = w.shown.chars().count();
                            let m = ((n as f32 * (since / 0.3)).ceil() as usize).clamp(1, n.max(1));
                            typed = w.shown.chars().take(m).collect();
                            text = &typed;
                        }
                        _ => {}
                    }
                    let is_cur = Some(i) == current && idx == li;
                    let a = a_out;
                    let fill = if ca > 0.5 { mix(WHITE, flag_at(i as f32 * 0.17 + time * 0.08), 0.35) } else { WHITE };
                    // Current word: a marker block behind it (rotated with the word).
                    if is_cur {
                        let ww = widths[i] * sc * (sz / size);
                        let mk = ease_out_expo(clamp01(since / 0.18));
                        let hw = (ww / 2.0 + sz * 0.2) * mk;
                        let hh = sz * 0.5;
                        let (sn, cs) = rot.sin_cos();
                        let c = pos;
                        let corner = |dx: f32, dy: f32| c + vec2(dx * cs - dy * sn, dx * sn + dy * cs);
                        let col = if ca > 0.5 { flag([0, 1, 2, 4, 5, 6][i % 6]) } else { WHITE };
                        draw::quad([corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh)], [alpha(col, 0.95 * a); 4]);
                    }
                    let o = (sz * 0.045).max(1.0);
                    match w.style {
                        1 => {
                            // Chrome: stacked greys under a white face.
                            draw::text_rot(g, w.font, text, pos.x + o * 1.6, pos.y + o * 2.2, sz, rot, alpha(hex(0x2a2a2a), a));
                            draw::text_rot(g, w.font, text, pos.x + o * 0.8, pos.y + o * 1.1, sz, rot, alpha(hex(0x9a9a9a), a));
                        }
                        2 => {
                            // Sticker: a white plate (black text) unless it's the marked word.
                            if !is_cur {
                                let ww = widths[i] * sc * (sz / size) / 2.0 + sz * 0.16;
                                let (sn, cs) = rot.sin_cos();
                                let corner = |dx: f32, dy: f32| pos + vec2(dx * cs - dy * sn, dx * sn + dy * cs);
                                draw::quad([corner(-ww, -sz * 0.48), corner(ww, -sz * 0.48), corner(ww, sz * 0.48), corner(-ww, sz * 0.48)], [alpha(fill, 0.95 * a); 4]);
                                draw::text_rot(g, w.font, text, pos.x, pos.y, sz, rot, alpha(BLACK, a));
                                continue;
                            }
                        }
                        3 => {
                            // Hollow: outline only.
                            for (dx, dy) in [(-o, -o), (o, o), (-o, o), (o, -o)] {
                                draw::text_rot(g, w.font, text, pos.x + dx, pos.y + dy, sz, rot, alpha(fill, a));
                            }
                            draw::text_rot(g, w.font, text, pos.x, pos.y, sz, rot, alpha(if is_cur { fill } else { hex(0x050505) }, a));
                            if is_cur {
                                draw::text_rot(g, w.font, text, pos.x, pos.y, sz, rot, alpha(BLACK, a));
                            }
                            continue;
                        }
                        4 => {
                            // Holographic fringes.
                            draw::text_rot(g, w.font, text, pos.x - o * 1.5, pos.y, sz, rot, alpha(flag(4), 0.85 * a));
                            draw::text_rot(g, w.font, text, pos.x + o * 1.5, pos.y, sz, rot, alpha(hex(0x5fe8ff), 0.85 * a));
                        }
                        _ => {
                            draw::text_rot(g, w.font, text, pos.x + o, pos.y + o * 1.4, sz, rot, alpha(BLACK, 0.8 * a));
                        }
                    }
                    if w.anim == 2 && since < 0.32 {
                        // Glitch-in: sliced, offset copies.
                        let j = (hash01(i as u64, (time * 30.0) as u64) - 0.5) * sz * 0.4;
                        draw::text_rot(g, w.font, text, pos.x + j, pos.y, sz, rot, alpha(flag(0), 0.7 * a));
                        draw::text_rot(g, w.font, text, pos.x - j, pos.y, sz, rot, alpha(hex(0x5fe8ff), 0.7 * a));
                    }
                    let fg = if is_cur { BLACK } else { fill };
                    draw::text_rot(g, w.font, text, pos.x, pos.y, sz, rot, alpha(fg, a));
                }
            }
        }
    }

    /// Words that started being sung in (t0, t1]: (is hook line, last word of its line).
    pub fn word_hits(&self, t0: f64, t1: f64) -> Vec<(bool, bool)> {
        let mut out = Vec::new();
        for line in &self.lines {
            if line.t > t1 + 1.0 || line.end < t0 - 6.0 {
                continue;
            }
            let n = line.words.len();
            for (k, w) in line.words.iter().enumerate() {
                if w.t > t0 && w.t <= t1 {
                    out.push((line.hook, k + 1 == n));
                }
            }
        }
        out
    }
}


/// The visualizer a song asks for (`mode` in song.json): "visualizer" (She Likes a Boy's
/// Y2K tunnel) or "gothic" (the cathedral nave).
/// A theme's camera move on top of the classic court view.
#[derive(Clone, Copy)]
pub struct CamFx {
    /// Court yaw (radians), eye lift and dolly (world units).
    pub yaw: f32,
    pub lift: f32,
    pub dolly: f32,
    /// Roll of the whole world layer (degrees).
    pub roll: f32,
    /// Vertical flip: 1 upright, -1 upside down.
    pub flip: f32,
}

impl Default for CamFx {
    fn default() -> CamFx {
        CamFx { yaw: 0.0, lift: 0.0, dolly: 0.0, roll: 0.0, flip: 1.0 }
    }
}

/// How a theme dresses the HUD: faces, colours and labels (the default is the classic look).
#[derive(Clone, Copy)]
pub struct Skin {
    /// Score and streak numbers.
    pub digits: F,
    pub digit_scale: f32,
    /// Small labels (LIFE, accuracy, ...).
    pub label: F,
    /// Song title on the card.
    pub title: F,
    /// Judgement stamps.
    pub judge: F,
    pub judge_scale: f32,
    pub streak: &'static str,
    pub life: &'static str,
    pub drive: &'static str,
    /// Digit gradient (top, bottom) and outline.
    pub top: Color,
    pub bottom: Color,
    pub shade: Color,
    pub bar: Color,
    pub bar_off: Color,
    pub drive_col: Color,
    /// PERFECT / GREAT / GOOD / MISS (PERFECT on the left and right half of the court).
    pub perfect: (Color, Color),
    pub great: Color,
    pub good: Color,
    pub miss: Color,
}

pub enum Viz {
    Slab(VizLayer),
    Goth(super::gothic::GothLayer),
    Split(Box<super::splitscreen::SplitLayer>),
    /// Definite (Nasko): the blade in the red lake (definite.rs).
    Def(Box<super::definite::DefLayer>),
    /// The level's own `level.json` (layers, camera, triggers, …; datalevel.rs).
    Data(Box<super::datalevel::DataLayer>),
}

impl Viz {
    pub fn for_song(entry: &SongEntry, g: &Gfx) -> Option<Viz> {
        match entry.meta.mode.as_str() {
            "visualizer" => Some(Viz::Slab(VizLayer::new(entry, draw::display_count(g)))),
            "gothic" => Some(Viz::Goth(super::gothic::GothLayer::new(entry))),
            "splitscreen" => Some(Viz::Split(Box::new(super::splitscreen::SplitLayer::new(entry, g)))),
            "definite" => Some(Viz::Def(Box::new(super::definite::DefLayer::new(entry, g)))),
            // A hand-made theme wins; any other song with a level document plays it.
            _ => entry.load_doc().map(|doc| Viz::Data(Box::new(super::datalevel::DataLayer::new(entry, doc)))),
        }
    }

    pub fn is_data(&self) -> bool {
        matches!(self, Viz::Data(_))
    }

    /// Data levels: the song's show, analysis and the difficulty being played (once loaded).
    pub fn bind(&mut self, show: &Show, analysis: &std::sync::Arc<crate::analysis::Analysis>, diff: crate::chart::Difficulty) {
        if let Viz::Data(v) = self {
            v.bind(show, analysis, diff);
        }
    }

    /// Data levels: fire the triggers up to song time `t`; the built-in effects to play now.
    /// None for the other themes (the show's own cues drive them).
    pub fn step(&mut self, t: f64) -> Option<Vec<crate::show::Fx>> {
        match self {
            Viz::Data(v) => Some(v.step(t)),
            _ => None,
        }
    }

    /// Data levels: the light-show effects their triggers have running at `t` (progress 0..1).
    pub fn active_fx(&self, t: f64) -> Option<Vec<(crate::show::Fx, f32)>> {
        match self {
            Viz::Data(v) => Some(v.active_fx(t)),
            _ => None,
        }
    }

    /// A ball was missed: the world reacts.
    pub fn on_miss(&mut self) {
        if let Viz::Data(v) = self {
            v.on_miss();
        }
    }

    /// The song jumped to `t` (Studio scrub): time-driven state catches up at once.
    pub fn seek(&mut self, t: f64) {
        if let Viz::Data(v) = self {
            v.seek(t);
        }
    }

    /// Camera zoom / pan / shake and post effects on top of the game's (after it set them).
    pub fn apply_view(&self, g: &mut Gfx, shake_scale: f32) {
        if let Viz::Data(v) = self {
            v.apply_view(g, shake_scale);
        }
    }

    /// Theme things in the lane's 3D world, drawn through the lane camera over the floor and
    /// under the balls.
    pub fn draw_lane_layers(&self, g: &Gfx, proj: &dyn Fn(Vec3) -> (Vec2, f32)) {
        if let Viz::Data(v) = self {
            v.draw_lane_layers(g, proj);
        }
    }

    /// Crisp overlays in the UI layer, under the HUD.
    pub fn draw_overlay(&self, g: &Gfx) {
        if let Viz::Data(v) = self {
            v.draw_overlay(g);
        }
    }

    pub fn accent(&self, t: f64) -> Color {
        match self {
            Viz::Slab(v) => v.accent(t),
            Viz::Goth(v) => v.accent(),
            Viz::Split(v) => v.accent(t),
            Viz::Def(v) => v.accent(t),
            Viz::Data(v) => v.accent(),
        }
    }

    pub fn accent2(&self, t: f64) -> Color {
        match self {
            Viz::Slab(v) => v.accent2(t),
            Viz::Goth(v) => v.accent2(),
            Viz::Split(v) => v.accent2(),
            Viz::Def(v) => v.accent2(),
            Viz::Data(v) => v.accent2(),
        }
    }

    /// Accent while overdrive is on.
    pub fn od_color(&self) -> Color {
        match self {
            Viz::Slab(_) => flag(4),
            Viz::Goth(_) => hex(0xff4d5e),
            Viz::Split(_) => hex(0xb8f3ff),
            Viz::Def(_) => hex(0xffd2bd),
            Viz::Data(_) => hex(0xffc34d),
        }
    }

    /// Colour of the rail chase lights / lane dashes (k: position along the cycle).
    pub fn chase(&self, k: f32) -> Color {
        match self {
            Viz::Slab(v) => mix(WHITE, flag_at(k), v.color_amt),
            Viz::Goth(v) => v.chase(k),
            Viz::Split(v) => v.chase(k),
            Viz::Def(v) => v.chase(k),
            Viz::Data(v) => v.chase(k),
        }
    }

    /// Flash colour of hook hits.
    pub fn flash_color(&self) -> Color {
        match self {
            Viz::Slab(_) => WHITE,
            Viz::Goth(v) => mix(super::gothic::BONE, super::gothic::EMBER, v.color_amt),
            Viz::Split(_) => hex(0xdaf6ff),
            Viz::Def(_) => hex(0xfde9e1),
            Viz::Data(_) => WHITE,
        }
    }

    pub fn grain(&self) -> f32 {
        match self {
            Viz::Slab(_) => 0.05,
            Viz::Goth(_) => 0.07,
            Viz::Split(_) => 0.03,
            Viz::Def(_) => 0.04,
            Viz::Data(v) => v.grain(),
        }
    }

    pub fn update(&mut self, dt: f32, t: f64, song: &LoadedSong, show: &Show, beat_len: f64, offset: f64) {
        match self {
            Viz::Slab(v) => v.update(dt, t, song, show, beat_len, offset),
            Viz::Goth(v) => v.update(dt, t, song, show, beat_len, offset),
            Viz::Split(v) => v.update(dt, t, song, show, beat_len, offset),
            Viz::Def(v) => v.update(dt, t, song, show, beat_len, offset),
            Viz::Data(v) => v.update(dt, t, song, show, beat_len, offset),
        }
    }

    /// Song select backdrop: advance the world without the song (see the layers' menu_idle).
    pub fn menu_idle(&mut self, dt: f32, pulse: f32, energy: f32) {
        match self {
            Viz::Slab(v) => v.menu_idle(dt, pulse, energy),
            Viz::Goth(v) => v.menu_idle(dt, pulse, energy),
            Viz::Split(_) | Viz::Def(_) | Viz::Data(_) => {}
        }
    }

    pub fn warm_step(&mut self, g: &Gfx, budget_ms: f32) {
        match self {
            Viz::Slab(v) => v.warm_step(g, budget_ms),
            Viz::Goth(v) => v.warm_step(g, budget_ms),
            Viz::Split(v) => v.warm_step(g, budget_ms),
            Viz::Def(v) => v.warm_step(g, budget_ms),
            Viz::Data(v) => v.warm_step(g, budget_ms),
        }
    }

    pub fn draw_world(&self, g: &Gfx, proj: &dyn Fn(Vec3) -> (Vec2, f32), time: f32, pulse: f32, title: &str, artist: &str) {
        match self {
            Viz::Slab(v) => v.draw_world(g, proj, time, pulse, title, artist),
            Viz::Goth(v) => v.draw_world(g, proj, time, pulse, title, artist),
            Viz::Split(v) => v.draw_world(g, proj, time, pulse, title, artist),
            Viz::Def(v) => v.draw_world(g, proj, time, pulse, title, artist),
            Viz::Data(v) => v.draw_world(g, pulse),
        }
    }

    pub fn draw_lyrics_3d(&self, g: &Gfx, proj: &dyn Fn(Vec3) -> (Vec2, f32), t: f64, time: f32) {
        match self {
            Viz::Slab(v) => v.draw_lyrics_3d(g, proj, t, time),
            Viz::Goth(v) => v.draw_lyrics(g, proj, t, time),
            Viz::Split(v) => v.draw_lyrics(g, proj, t, time),
            Viz::Def(v) => v.draw_lyrics(g, proj, t, time),
            // Data levels draw their lyrics with the screen layers (draw_overlay).
            Viz::Data(_) => {}
        }
    }

    pub fn word_hits(&self, t0: f64, t1: f64) -> Vec<(bool, bool)> {
        match self {
            Viz::Slab(v) => v.word_hits(t0, t1),
            Viz::Goth(v) => v.word_hits(t0, t1),
            Viz::Split(v) => v.word_hits(t0, t1),
            Viz::Def(v) => v.word_hits(t0, t1),
            Viz::Data(_) => Vec::new(),
        }
    }

    /// The theme's HUD look (None = classic).
    pub fn skin(&self) -> Option<Skin> {
        match self {
            Viz::Split(v) => Some(v.skin()),
            Viz::Def(v) => Some(v.skin()),
            _ => None,
        }
    }

    /// Ball colour override (x = landing position).
    pub fn ball_color(&self, kind: crate::chart::NoteKind, x: f32) -> Option<Color> {
        match self {
            Viz::Split(v) => v.ball_color(kind, x),
            Viz::Def(v) => v.ball_color(kind, x),
            _ => None,
        }
    }

    /// Prism shard colour override.
    pub fn shard_color(&self, idx: u8, n: u8) -> Option<Color> {
        match self {
            Viz::Split(v) => Some(v.shard_color(idx, n)),
            Viz::Def(v) => Some(v.shard_color(idx, n)),
            _ => None,
        }
    }

    /// Comet colours (glow, core, trail head, trail end) override.
    pub fn comet_cols(&self) -> Option<[Color; 4]> {
        match self {
            Viz::Split(_) => Some(super::splitscreen::COMET_COLS),
            Viz::Def(_) => Some(super::definite::COMET_COLS),
            _ => None,
        }
    }

    /// Draw a ball the theme's way; false = use the classic ball.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_ball(&self, g: &Gfx, c: Vec2, r: f32, col: Color, kind: crate::chart::NoteKind, fade: f32, spin: f32) -> bool {
        match self {
            Viz::Split(v) => v.draw_ball(g, c, r, col, kind, fade, spin),
            Viz::Def(v) => v.draw_ball(g, c, r, col, kind, fade, spin),
            _ => false,
        }
    }

    /// Extra court decoration over the floor. `pf(u, d)`: court point (across, depth 0..1).
    /// The chart's ball times (sorted), once at the start of a song.
    pub fn set_note_times(&mut self, times: Vec<f64>) {
        match self {
            Viz::Split(v) => v.set_note_times(times),
            Viz::Def(v) => v.set_note_times(times),
            _ => {}
        }
    }

    /// REDUCE FLASHING: themes tone down full-screen flashes and strobing accents.
    pub fn set_calm(&mut self, calm: bool) {
        match self {
            Viz::Split(v) => v.set_calm(calm),
            Viz::Def(v) => v.set_calm(calm),
            Viz::Data(v) => v.set_calm(calm),
            _ => {}
        }
    }

    /// A PERFECT SECTION just ended: the world can celebrate its own way.
    pub fn on_perfect_section(&mut self) {
        match self {
            Viz::Def(v) => v.on_perfect_section(),
            Viz::Split(v) => v.on_hit(0.0, 1.0),
            _ => {}
        }
    }

    /// A catch (strength 0..1, court x): the world reacts.
    pub fn on_hit(&mut self, x: f32, strength: f32) {
        match self {
            Viz::Split(v) => v.on_hit(x, strength),
            Viz::Def(v) => v.on_hit(x, strength),
            Viz::Data(v) => v.on_hit(strength),
            _ => {}
        }
    }

    /// Chains in flight: (screen pos, radius, colour, fade, note time), oldest first. Themes
    /// string the beads together.
    pub fn draw_chain_links(&self, g: &Gfx, beads: &[(Vec2, f32, Color, f32, f64)], time: f32) {
        match self {
            Viz::Split(v) => v.draw_chain_links(g, beads, time),
            Viz::Def(v) => v.draw_chain_links(g, beads, time),
            _ => {}
        }
    }

    /// A slide's trail on the floor (points from the paddle outward, half-widths). True when
    /// the theme drew it.
    pub fn draw_slide(&self, g: &Gfx, pts: &[Vec2], ws: &[f32], time: f32) -> bool {
        match self {
            Viz::Split(v) => v.draw_slide(g, pts, ws, time),
            Viz::Def(v) => v.draw_slide(g, pts, ws, time),
            _ => return false,
        }
        true
    }

    /// `near`: depth (court units) where the floor ends toward the camera.
    pub fn draw_court(&self, g: &Gfx, pf: &dyn Fn(f32, f32) -> Vec2, t: f64, near: f32) {
        match self {
            Viz::Split(v) => v.draw_court(g, pf, t, near),
            Viz::Def(v) => v.draw_court(g, pf, t, near),
            Viz::Data(v) => v.draw_court(g, pf, t, near),
            _ => {}
        }
    }

    /// Overlay for social-video recordings (hook, countdowns, prompts, end card).
    pub fn draw_edit(&self, g: &Gfx, t: f64, end: f64, combo: u32) {
        if let Viz::Split(v) = self {
            v.draw_edit(g, t, end, combo);
        }
    }

    /// Lyrics drawn after the eclipse darkness (they stay readable in the dark).
    pub fn lyrics_over_dark(&self) -> bool {
        matches!(self, Viz::Split(_))
    }

    /// The game's eclipse darkness this frame (0..1).
    pub fn set_dark(&mut self, dark: f32, t: f64) {
        if let Viz::Split(v) = self {
            v.set_dark(dark, t);
        }
    }

    /// The theme's eclipse look over the darkness (`light`: the eclipse ball on screen).
    pub fn draw_eclipse(&self, g: &Gfx, dark: f32, light: Option<Vec2>, t: f64) {
        if let Viz::Split(v) = self {
            v.draw_eclipse(g, dark, light, t);
        }
    }

    /// Court camera move for this moment. Only some themes move it.
    /// `turns`: 0 calm, 1 rolls up to 45°, 2 barrel rolls and flips.
    pub fn court_cam(&self, cine: bool, turns: u8) -> CamFx {
        match self {
            Viz::Split(v) => v.court_cam(cine, turns),
            Viz::Def(v) => v.court_cam(cine, turns),
            Viz::Data(v) => v.court_cam(),
            _ => CamFx::default(),
        }
    }
}
