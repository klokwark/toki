//! Gothic visualizer (song mode `"gothic"`, made for loveshy's "Like That"): the court runs
//! down the nave of a cathedral at night. Pillared arcades and tall stained-glass lancets line
//! both walls, a rose window burns at the end of the nave and is mirrored in the polished
//! floor; rose petals fall through its light. Lyrics are set like a hymnal — one clean line,
//! the hook in crimson Fraktur — and lift away into ash once sung.

use crate::analysis::BANDS;
use crate::gfx::draw::{self, F};
use crate::gfx::Gfx;
use crate::show::{Section, Show};
use crate::song::{LoadedSong, SongEntry};
use crate::util::*;
use macroquad::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub const BONE: Color = hex(0xece4d6);
pub const BLOOD: Color = hex(0xa8001b);
pub const EMBER: Color = hex(0xff2e45);
const ASH: Color = hex(0x8f8894);
const SKY: Color = hex(0x060508);
const STONE: Color = hex(0x0d0b10);
const LEAD: Color = hex(0x050406);
const FLAME: Color = hex(0xffa64d);
/// Stained glass, deep: cobalt, crimson, violet, old gold, wine, midnight.
const GLASS: [Color; 6] = [hex(0x1b3a8c), hex(0x9c0a22), hex(0x45187a), hex(0x9a7222), hex(0x6d0c3c), hex(0x10245a)];

/// The nave: a bay (pillar + arch + lancet) every two beats along both walls.
const BAY: f32 = 3.2;
const DEPTH: f32 = 44.0;

// Faces in gfx::Fonts::gothic.
const FRAKTUR: u8 = 0;
const FRAKTUR_B: u8 = 1;
const CINZEL: u8 = 5;
const CORMORANT: u8 = 6;
const FELL: u8 = 7;

/// Words that bleed red (same face as their line).
const DARK_WORDS: &[&str] = &[
    "devil", "devils", "wicked", "pray", "sign", "lies", "sinner", "god", "killer", "finger", "trigger", "bitter", "drug", "quit", "falling",
    "rabbit", "hole", "deny", "more", "scratch", "bite", "kiss", "fight", "need",
];

#[derive(Clone)]
struct Word {
    t: f64,
    text: String,
    font: F,
    /// 0 plain · 1 dark word · 2 hook word · 3 echo (backing vocal)
    kind: u8,
}

#[derive(Clone)]
struct Line {
    t: f64,
    end: f64,
    words: Vec<Word>,
    hook: bool,
    sec: String,
}

struct Petal {
    pos: Vec3,
    rot: f32,
    spin: f32,
    size: f32,
    sway: f32,
}

/// Where things sit (landscape or portrait capture): rose window on screen, lyric height and
/// width in world units.
struct Layout {
    win: Vec2,
    r: f32,
    lyr_y: f32,
    max_w: f32,
    scale: f32,
}

pub struct GothLayer {
    lines: Vec<Line>,
    t: f64,
    spectrum: [f32; BANDS],
    bass: f32,
    /// 0 verse (bone and stone) → 1 chorus (the window bleeds crimson).
    pub color_amt: f32,
    /// Break: the nave goes dark, only candles stay lit.
    dark: f32,
    /// Pre-chorus: the light swells.
    swell: f32,
    travel: f32,
    flash: f32,
    last_sec: String,
    petals: Vec<Petal>,
    warm: Vec<(F, Vec<char>, usize)>,
}

fn clean(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

fn load(entry: &SongEntry) -> Vec<Line> {
    let Ok(s) = std::fs::read_to_string(entry.dir.join("lyrics.words.json")) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&s) else { return Vec::new() };
    let mut lines: Vec<Line> = Vec::new();
    let mut cur = u64::MAX;
    for w in v {
        let (Some(t), Some(l), Some(text)) = (w["t"].as_f64(), w["l"].as_u64(), w["w"].as_str()) else { continue };
        let e = w["e"].as_f64().unwrap_or(t + 0.4);
        if l != cur {
            cur = l;
            lines.push(Line { t, end: e, words: Vec::new(), hook: false, sec: w["s"].as_str().unwrap_or("verse").to_string() });
        }
        let line = lines.last_mut().unwrap();
        line.end = line.end.max(e);
        line.words.push(Word { t, text: text.to_string(), font: F::Goth(FELL), kind: 0 });
    }
    // Hymnal setting: one face per line — Fraktur for the chorus and break, Cinzel for the
    // sermon of the pre-chorus, old-print italic for the verses; echoes in light italic.
    for (i, line) in lines.iter_mut().enumerate() {
        let joined: String = line.words.iter().map(|w| clean(&w.text)).collect::<Vec<_>>().join(" ");
        line.hook = joined.contains("like that") || joined.contains("like it");
        let base = match line.sec.as_str() {
            "prechorus" => CINZEL,
            "chorus" => FRAKTUR_B,
            "break" => FRAKTUR,
            _ if i % 2 == 0 => FELL,
            _ => CORMORANT,
        };
        let mut paren = false;
        for w in line.words.iter_mut() {
            if w.text.starts_with('(') {
                paren = true;
            }
            let c = clean(&w.text);
            let (font, kind) = if paren {
                (CORMORANT, 3)
            } else if line.hook && (c == "like" || c == "that") {
                (base, 2)
            } else if DARK_WORDS.contains(&c.as_str()) {
                (base, 1)
            } else {
                (base, 0)
            };
            w.font = F::Goth(font);
            w.kind = kind;
            if w.text.ends_with(')') {
                paren = false;
            }
        }
    }
    lines
}

fn layout(g: &Gfx, vp: Vec2) -> Layout {
    if g.vh > g.vw {
        Layout { win: vec2(vp.x, vp.y - 520.0), r: 215.0, lyr_y: 3.2, max_w: 4.2, scale: 1.5 }
    } else {
        Layout { win: vec2(vp.x, vp.y - 150.0), r: 235.0, lyr_y: 2.05, max_w: 5.4, scale: 1.0 }
    }
}

impl GothLayer {
    pub fn new(entry: &SongEntry) -> GothLayer {
        let lines = load(entry);
        let mut rng = Rng::new(hash_str(&entry.id) ^ 0x60f1c);
        let petals = (0..70)
            .map(|_| Petal {
                pos: vec3(rng.range(-3.0, 3.0), rng.range(0.0, 5.0), rng.range(0.6, 28.0)),
                rot: rng.range(0.0, 6.28),
                spin: rng.range(-1.6, 1.6),
                size: rng.range(0.05, 0.1),
                sway: rng.range(0.0, 6.28),
            })
            .collect();
        // Glyph warm-up (see draw::warm): every face × the characters it will show.
        let mut per_font: Vec<(F, Vec<char>)> = Vec::new();
        let mut add = |f: F, s: &str| {
            let i = match per_font.iter().position(|(g, _)| *g == f) {
                Some(i) => i,
                None => {
                    per_font.push((f, Vec::new()));
                    per_font.len() - 1
                }
            };
            for c in s.chars() {
                if !per_font[i].1.contains(&c) {
                    per_font[i].1.push(c);
                }
            }
        };
        for w in lines.iter().flat_map(|l| l.words.iter()) {
            add(w.font, &w.text);
        }
        add(F::Goth(FRAKTUR), &entry.meta.title);
        add(F::Goth(CINZEL), &spaced(&entry.meta.artist.to_uppercase()));
        let mut warm = Vec::new();
        for (f, chars) in per_font {
            for k in (0..=draw::COARSE_N).rev() {
                warm.push((f, chars.clone(), k));
            }
        }
        GothLayer {
            lines,
            t: 0.0,
            spectrum: [0.0; BANDS],
            bass: 0.0,
            color_amt: 0.0,
            dark: 0.0,
            swell: 0.0,
            travel: 0.0,
            flash: 0.0,
            last_sec: String::new(),
            petals,
            warm,
        }
    }

    pub fn warm_step(&mut self, g: &Gfx, budget_ms: f32) {
        let t0 = std::time::Instant::now();
        while let Some((f, chars, k)) = self.warm.pop() {
            draw::warm(g, f, &chars, k);
            if t0.elapsed().as_secs_f32() * 1000.0 > budget_ms {
                break;
            }
        }
    }

    pub fn accent(&self) -> Color {
        mix(BONE, EMBER, self.color_amt)
    }

    pub fn accent2(&self) -> Color {
        mix(hex(0x8a8394), BLOOD, self.color_amt)
    }

    /// Rail chase lights: candlelight in the verses, blood on the choruses.
    pub fn chase(&self, k: f32) -> Color {
        let flicker = 0.85 + 0.15 * (k * 37.0 + self.t as f32 * 9.0).sin();
        alpha(mix(mix(BONE, FLAME, 0.35), EMBER, self.color_amt), flicker)
    }

    /// Section of the song from the lyrics ("inst" between sung parts).
    fn section(&self, t: f64) -> (&str, &str) {
        let Some(i) = self.lines.iter().rposition(|l| l.t - 0.4 <= t) else {
            return ("intro", self.lines.first().map(|l| l.sec.as_str()).unwrap_or(""));
        };
        let l = &self.lines[i];
        let next = self.lines.get(i + 1).map(|n| n.sec.as_str()).unwrap_or("");
        if t > l.end + 2.5 {
            ("inst", if next == "break" || l.sec == "break" { "break" } else { next })
        } else {
            (l.sec.as_str(), next)
        }
    }

    pub fn update(&mut self, dt: f32, t: f64, song: &LoadedSong, show: &Show, beat_len: f64, _offset: f64) {
        let t = t.max(0.0);
        self.t = t;
        let a = &song.analysis;
        let mut sp = [0.0f32; BANDS];
        a.spectrum_at(t, &mut sp);
        for (o, v) in self.spectrum.iter_mut().zip(sp.iter()) {
            *o = if *v > *o { damp(*o, *v, 40.0, dt) } else { damp(*o, *v, 6.0, dt) };
        }
        let kick = a.low_max(t, 0.03);
        self.bass = if kick > self.bass { kick } else { damp(self.bass, 0.0, 5.0, dt) };
        let (sec, next) = self.section(t);
        let loud = show.part_at(t).map(|(p, _)| p.section == Section::Drop).unwrap_or(false);
        let chorus = sec == "chorus" || (sec == "inst" && loud && next != "break");
        let dark = sec == "break" || (sec == "inst" && next == "break");
        let swell = sec == "prechorus";
        let sec = sec.to_string();
        self.color_amt = damp(self.color_amt, if chorus { 1.0 } else { 0.0 }, 2.6, dt);
        self.dark = damp(self.dark, if dark { 1.0 } else { 0.0 }, 1.6, dt);
        self.swell = damp(self.swell, if swell { 1.0 } else { 0.0 }, 1.2, dt);
        if sec != self.last_sec {
            if sec == "chorus" && !self.last_sec.is_empty() {
                self.flash = 1.0;
            }
            self.last_sec = sec;
        }
        self.flash = (self.flash - dt * 1.6).max(0.0);
        // The nave glides past: one bay every two beats, a little faster on the choruses.
        let speed = BAY / (2.0 * beat_len as f32) * (1.0 + 0.35 * self.color_amt) * (1.0 - 0.5 * self.dark);
        self.travel += speed * dt;
        self.step_petals(dt, speed, t);
    }

    /// Song select: the nave without the song. It glides slowly, the window glows with the
    /// preview's energy (crimson when it is loud) and breathes on its beat.
    pub fn menu_idle(&mut self, dt: f32, pulse: f32, energy: f32) {
        let hit = pulse * (0.35 + 0.65 * energy);
        self.bass = if hit > self.bass { hit } else { damp(self.bass, 0.0, 5.0, dt) };
        self.color_amt = damp(self.color_amt, smoothstep(0.35, 0.7, energy), 1.5, dt);
        self.swell = damp(self.swell, 0.4, 1.0, dt);
        let speed = BAY / 1.6 * (1.0 + 0.35 * self.color_amt);
        self.travel += speed * dt;
        self.step_petals(dt, speed, self.travel as f64);
    }

    fn step_petals(&mut self, dt: f32, speed: f32, t: f64) {
        let fall = 0.3 + 0.35 * self.color_amt;
        for (i, p) in self.petals.iter_mut().enumerate() {
            p.pos.z -= speed * dt;
            p.pos.y -= fall * dt * (0.7 + (i % 5) as f32 * 0.12);
            p.sway += dt * 1.3;
            p.pos.x += p.sway.sin() * 0.25 * dt;
            p.rot += p.spin * dt;
            if p.pos.y < -0.1 || p.pos.z < 0.2 {
                let h = hash01(i as u64, (t * 10.0) as u64);
                p.pos = vec3((h - 0.5) * 6.0, 5.0 + h, if p.pos.z < 0.2 { 26.0 + 2.0 * h } else { p.pos.z });
            }
        }
    }

    /// How much light the rose window throws right now.
    fn glow(&self) -> f32 {
        let lit = (1.0 - 0.85 * self.dark) * (0.8 + 0.2 * self.swell);
        lit * (0.38 + 0.42 * self.color_amt + 0.2 * self.bass + 0.15 * self.swell)
    }

    fn glass(&self, i: usize, time: f32) -> Color {
        let ca = self.color_amt;
        let base = GLASS[i % GLASS.len()];
        // chorus: the glass floods crimson and gold
        let hot = if i % 3 == 0 { hex(0xc8902a) } else { hex(0xb00a24) };
        let shimmer = 0.82 + 0.18 * (time * 0.8 + hash01(i as u64, 77) * 6.0).sin();
        mix(LEAD, mix(base, hot, ca * 0.7), (0.15 + 0.55 * self.glow()) * shimmer)
    }

    // ------------------------------------------------------------------ world

    pub fn draw_world(&self, g: &Gfx, proj: &dyn Fn(Vec3) -> (Vec2, f32), time: f32, _pulse: f32, title: &str, artist: &str) {
        let (vw, vh) = (g.vw, g.vh);
        let ca = self.color_amt;
        let glow = self.glow();
        let vp = proj(vec3(0.0, 1.3, 400.0)).0;
        let lay = layout(g, vp);
        draw::grad_v(Rect::new(-80.0, -80.0, vw + 160.0, vp.y + 80.0), hex(0x09070c), hex(0x0f0b10));
        draw_rectangle(-80.0, vp.y, vw + 160.0, vh - vp.y + 80.0, SKY);

        // ---- end wall: the rose window and its light
        let c = lay.win;
        let r = lay.r * (1.0 + 0.02 * self.bass);
        g.additive(true);
        draw::glow_raw(g, c, r * 2.6, alpha(mix(hex(0x3a2a7a), EMBER, ca), 0.2 * glow));
        g.additive(false);
        self.rose(g, c, r, time);
        g.additive(true);
        // god rays fanning down the nave
        for k in 0..11u64 {
            let a = FRAC_PI_2 + (k as f32 - 5.0) * 0.16 + (time * 0.05 + k as f32).sin() * 0.03;
            let dir = vec2(a.cos(), a.sin());
            let nrm = vec2(-dir.y, dir.x);
            let p0 = c + dir * r * 0.5;
            let p1 = c + dir * vh * 1.6;
            let w0 = r * 0.04;
            let w1 = r * (0.25 + 0.25 * hash01(k, 3));
            let col = mix(mix(BONE, hex(0x8e7ad0), 0.45), EMBER, ca * 0.8);
            let al = (0.035 + 0.035 * hash01(k, 9)) * glow * (0.7 + 0.3 * (time * 0.5 + k as f32 * 1.7).sin());
            draw::quad([p0 + nrm * w0, p0 - nrm * w0, p1 - nrm * w1, p1 + nrm * w1], [alpha(col, al), alpha(col, al), alpha(col, 0.0), alpha(col, 0.0)]);
        }
        // the window mirrored in the polished floor
        draw::glow_ellipse_raw(g, vec2(c.x, vp.y + r * 0.55), r * 0.5, r * 1.1, alpha(mix(hex(0x5a4aa0), EMBER, ca), 0.16 * glow));
        g.additive(false);

        // ---- floating candles hanging in the dark along both sides of the court
        let fog = |z: f32| (1.0 - z / DEPTH).clamp(0.0, 1.0);
        let gap = BAY * 0.5;
        let phase = self.travel.rem_euclid(gap);
        let n = (30.0 / gap) as i32 + 2;
        let mut flames: Vec<(Vec2, f32, f32)> = Vec::new();
        for k in (0..n).rev() {
            let slot = k + (self.travel / gap) as i32;
            let z = k as f32 * gap - phase + 0.4;
            if !(0.4..30.0).contains(&z) {
                continue;
            }
            for j in 0..2u64 {
                let id = slot as u64 * 2 + j;
                let side = if (id + j) % 2 == 0 { -1.0 } else { 1.0 };
                let x = side * (1.6 + 1.8 * hash01(id, 1));
                let y = 1.7 + 2.6 * hash01(id, 2) + 0.07 * (time * 1.2 + id as f32).sin();
                let (top, sc) = proj(vec3(x, y, z));
                let (bot, _) = proj(vec3(x, y - 0.28 - 0.18 * hash01(id, 3), z));
                let w = (sc * 0.045).max(1.0);
                let f = fog(z) * (0.35 + 0.65 * (1.0 - self.dark * 0.3));
                draw::quad([vec2(top.x - w, top.y), vec2(top.x + w, top.y), vec2(bot.x + w, bot.y), vec2(bot.x - w, bot.y)], [alpha(hex(0xe6dcc8), f), alpha(hex(0xe6dcc8), f), alpha(hex(0x6a6258), 0.0), alpha(hex(0x6a6258), 0.0)]);
                flames.push((top - vec2(0.0, sc * 0.05), sc, f * (0.8 + 0.2 * (time * 11.0 + id as f32 * 1.7).sin() * (time * 6.1 + id as f32).cos())));
            }
        }
        g.additive(true);
        for (p, sc, f) in &flames {
            draw::glow_ellipse_raw(g, *p, sc * 0.03, sc * 0.075, alpha(mix(FLAME, WHITE, 0.5), 0.95 * f));
            draw::glow_raw(g, *p, sc * 0.45, alpha(mix(FLAME, EMBER, 0.35 * ca), 0.13 * f));
        }
        g.additive(false);


        // ---- floor fog
        for k in 0..7 {
            let z = 2.5 + k as f32 * 4.0;
            let x = (time * 0.05 + k as f32 * 0.37).sin() * 2.0;
            let (p, sc) = proj(vec3(x, 0.15, z));
            draw::glow_ellipse_raw(g, p, sc * 3.0, sc * 0.5, alpha(hex(0x241f2a), 0.45 * fog(z)));
        }
        // ---- dust in the light
        g.additive(true);
        for k in 0..60u64 {
            let h1 = hash01(k, 1);
            let h2 = hash01(k, 2);
            let p = vec2(c.x + (h1 - 0.5) * vw * 0.8 + (time * 0.15 + k as f32).sin() * 18.0, ((h2 * vh) + time * (5.0 + 9.0 * hash01(k, 3))) % vh);
            let d = ((p.x - c.x).abs() / (vw * 0.4)).min(1.0);
            draw::glow_raw(g, p, 2.5 + 3.0 * hash01(k, 4), alpha(BONE, 0.22 * glow * (1.0 - d)));
        }
        if self.flash > 0.0 {
            draw::glow_ellipse_raw(g, c, vw * 0.6, vh * 0.5, alpha(EMBER, 0.28 * self.flash));
        }
        g.additive(false);
        // ---- rose petals falling through the nave
        for (i, p) in self.petals.iter().enumerate() {
            if (i >= 40 && ca < 0.05) || p.pos.z < 0.25 {
                continue;
            }
            let (pc, sc) = proj(p.pos);
            let s = p.size * sc;
            if s < 1.0 || pc.x < -50.0 || pc.x > vw + 50.0 {
                continue;
            }
            let a = fog(p.pos.z) * if i >= 40 { ca } else { 1.0 } * (0.5 + 0.5 * (1.0 - self.dark));
            petal(pc, s, p.rot, alpha(mix(hex(0x55000f), BLOOD, hash01(i as u64, 5)), 0.9 * a));
        }
        // ---- title card over the intro
        let tt = self.t as f32;
        let first = self.lines.first().map(|l| l.t as f32).unwrap_or(12.0);
        let k = clamp01((tt - 0.8) / 1.6) * clamp01((first - 1.5 - tt) / 1.8);
        if k > 0.0 {
            let y = proj(vec3(0.0, lay.lyr_y + 0.2, 7.0)).0.y;
            g.additive(true);
            draw::glow_ellipse_raw(g, vec2(vw / 2.0, y), 460.0 * lay.scale, 120.0, alpha(EMBER, 0.16 * k));
            g.additive(false);
            draw::text_rot(g, F::Goth(FRAKTUR), title, vw / 2.0 + 3.0, y + 4.0, 140.0 * lay.scale, 0.0, alpha(BLACK, 0.8 * k));
            draw::text_rot(g, F::Goth(FRAKTUR), title, vw / 2.0, y, 140.0 * lay.scale, 0.0, alpha(BONE, k));
            draw::text_rot(g, F::Goth(CINZEL), &spaced(&artist.to_uppercase()), vw / 2.0, y + 95.0, 26.0, 0.0, alpha(EMBER, 0.9 * k));
        }
    }

    /// The rose window: sixteen lancets, a ring of quatrefoils, an inner rosette and a dark
    /// oculus, all held in black lead and stone.
    fn rose(&self, g: &Gfx, c: Vec2, r: f32, time: f32) {
        let ca = self.color_amt;
        let glow = self.glow();
        draw_circle(c.x, c.y, r * 1.1, STONE);
        draw_circle(c.x, c.y, r * 1.0, LEAD);
        // outer lancets
        let n = 16;
        for i in 0..n {
            let a = i as f32 / n as f32 * TAU - FRAC_PI_2;
            draw::poly(&lancet_radial(c, a, r * 0.6, r * 0.97, r * 0.085), self.glass(i, time));
            // a smaller light between each pair of lancets
            let a2 = a + PI / n as f32;
            let p = c + vec2(a2.cos(), a2.sin()) * r * 0.9;
            draw_circle(p.x, p.y, r * 0.045, self.glass(i + 5, time));
        }
        // quatrefoils
        for i in 0..8 {
            let a = (i as f32 + 0.5) / 8.0 * TAU - FRAC_PI_2;
            let q = c + vec2(a.cos(), a.sin()) * r * 0.43;
            for k in 0..4 {
                let b = k as f32 * FRAC_PI_2 + a;
                let p = q + vec2(b.cos(), b.sin()) * r * 0.05;
                draw_circle(p.x, p.y, r * 0.05, self.glass(i * 3 + k + 1, time));
            }
        }
        // inner rosette
        for i in 0..8 {
            let a = i as f32 / 8.0 * TAU - FRAC_PI_2;
            draw::poly(&lancet_radial(c, a, r * 0.13, r * 0.31, r * 0.06), self.glass(i + 11, time));
        }
        // oculus: dark, ringed with fire on the choruses
        draw_circle(c.x, c.y, r * 0.11, mix(hex(0x0c0408), BLOOD, 0.4 * ca));
        // lead and stone tracery
        let w = (r * 0.012).max(1.0);
        for ring in [0.98f32, 0.6, 0.36, 0.11] {
            draw_circle_lines(c.x, c.y, r * ring, w * if ring > 0.9 { 3.0 } else { 1.6 }, LEAD);
        }
        for i in 0..n {
            let a = (i as f32 + 0.5) / n as f32 * TAU - FRAC_PI_2;
            let d = vec2(a.cos(), a.sin());
            let (p0, p1) = (c + d * r * 0.6, c + d * r * 0.98);
            draw_line(p0.x, p0.y, p1.x, p1.y, w * 1.4, LEAD);
        }
        // light through the glass
        g.additive(true);
        for i in 0..n {
            let a = i as f32 / n as f32 * TAU - FRAC_PI_2;
            let p = c + vec2(a.cos(), a.sin()) * r * 0.78;
            draw::glow_raw(g, p, r * 0.22, alpha(self.glass(i, time), 0.4 * glow));
        }
        draw::glow_raw(g, c, r * 0.7, alpha(mix(hex(0x6a5ab8), EMBER, ca), 0.22 * glow));
        draw_circle_lines(c.x, c.y, r * 0.11, w * 1.5, alpha(mix(BONE, EMBER, ca), 0.5 * glow));
        g.additive(false);
    }

    // ------------------------------------------------------------------ lyrics

    /// Lyrics live in the nave: each line hangs in the air far down the aisle as faint ink and
    /// glides toward you while it is sung — every word ignites the moment it is sung (the hook
    /// slams in crimson) — then flies past overhead and crumbles into ash.
    pub fn draw_lyrics(&self, g: &Gfx, proj: &dyn Fn(Vec3) -> (Vec2, f32), t: f64, time: f32) {
        const LEAD: f64 = 1.1;
        const TAIL: f64 = 0.55;
        let portrait = g.vh > g.vw;
        let (z_far, z_near) = if portrait { (12.0f32, 3.8f32) } else { (17.0, 6.2) };
        let vp = proj(vec3(0.0, 1.3, 400.0)).0;
        let lay = layout(g, vp);
        let mut idxs: Vec<usize> = (0..self.lines.len()).filter(|i| t >= self.lines[*i].t - LEAD && t <= self.lines[*i].end + TAIL).collect();
        // far lines first
        idxs.reverse();
        let mut ash: Vec<(Vec2, f32, Color)> = Vec::new();
        for idx in idxs {
            let line = &self.lines[idx];
            // the next line takes over: this one leaves early
            let leave_at = self.lines.get(idx + 1).map(|n| (n.t - 0.25).min(line.end)).unwrap_or(line.end).max(line.t + 0.3);
            let span = (leave_at - (line.t - LEAD)).max(0.6);
            let u = clamp01(((t - (line.t - LEAD)) / span) as f32);
            let out = (t - leave_at).max(0.0) as f32;
            if out > TAIL as f32 {
                continue;
            }
            let z = lerp(z_far, z_near, ease_out_cubic(u) * 0.35 + u * 0.65) - out * 3.5;
            if z < 0.6 {
                continue;
            }
            let appear = clamp01(((t - (line.t - LEAD)) / 0.5) as f32);
            let fade = (1.0 - out / TAIL as f32).clamp(0.0, 1.0) * appear;
            let size_w = if line.hook { 0.5 } else { 0.42 } * if portrait { 1.25 } else { 1.0 };
            // measure in world units
            let px_ref = 100.0;
            let ws: Vec<f32> = line
                .words
                .iter()
                .map(|w| {
                    let s = size_w * if w.kind == 3 { 0.6 } else if w.font == F::Goth(CINZEL) { 0.8 } else { 1.0 };
                    draw::measure(g, w.font, &w.text, px_ref, 0.0) / px_ref * s
                })
                .collect();
            let gap = size_w * 0.32;
            let mut rows: Vec<Vec<usize>> = Vec::new();
            for group in [true, false] {
                let ids: Vec<usize> = (0..line.words.len()).filter(|i| (line.words[*i].kind != 3) == group).collect();
                if ids.is_empty() {
                    continue;
                }
                let mut row = Vec::new();
                let mut rw = 0.0;
                for i in ids {
                    if rw + ws[i] > lay.max_w && !row.is_empty() {
                        rows.push(std::mem::take(&mut row));
                        rw = 0.0;
                    }
                    row.push(i);
                    rw += ws[i] + gap;
                }
                rows.push(row);
            }
            let row_h = size_w * 1.15;
            let n_rows = rows.len() as f32;
            let current = line.words.iter().rposition(|w| w.t <= t && w.kind != 3);
            // smoke behind the line so it reads over the window
            let (hc, hsc) = proj(vec3(0.0, lay.lyr_y, z));
            draw::glow_ellipse_raw(g, hc, hsc * lay.max_w * 0.55, hsc * (row_h * n_rows * 0.8 + 0.25), alpha(BLACK, 0.5 * fade));
            for (ri, row) in rows.iter().enumerate() {
                let total: f32 = row.iter().map(|i| ws[*i] + gap).sum::<f32>() - gap;
                let mut x = -total / 2.0;
                let y = lay.lyr_y + ((n_rows - 1.0) / 2.0 - ri as f32) * row_h;
                for &i in row {
                    let w = &line.words[i];
                    let cxw = x + ws[i] / 2.0;
                    x += ws[i] + gap;
                    let (p, sc) = proj(vec3(cxw, y, z));
                    let s = size_w * sc * if w.kind == 3 { 0.6 } else if w.font == F::Goth(CINZEL) { 0.8 } else { 1.0 };
                    if s < 4.0 {
                        continue;
                    }
                    let since = (t - w.t) as f32;
                    let col = match w.kind {
                        2 => EMBER,
                        1 => mix(BONE, EMBER, 0.85),
                        3 => ASH,
                        _ => BONE,
                    };
                    if since < 0.0 {
                        draw::text_rot(g, w.font, &w.text, p.x, p.y, s, 0.0, alpha(ASH, (if w.kind == 3 { 0.08 } else { 0.18 }) * fade));
                        continue;
                    }
                    let k = clamp01(since / 0.16);
                    let mut sz = s * (1.0 + 0.08 * (1.0 - k));
                    if w.kind == 2 {
                        sz = s * (1.0 + 0.45 * (1.0 - ease_out_expo(clamp01(since / 0.2))));
                        let k2 = clamp01(since / 0.6);
                        g.additive(true);
                        draw::glow_ellipse_raw(g, p, ws[i] * sc * 0.75 + 20.0, s * 0.8, alpha(EMBER, 0.5 * (1.0 - k2) * fade));
                        g.additive(false);
                        if since < 0.5 {
                            for q in 0..7u64 {
                                let a = hash01(i as u64 + idx as u64 * 31, q) * TAU;
                                let d = (0.6 + 1.2 * hash01(q, i as u64)) * s * ease_out_cubic(clamp01(since / 0.5));
                                ash.push((p + vec2(a.cos() * d, a.sin() * d * 0.6), 1.5 + 2.5 * hash01(q, 3) * (1.0 - since * 2.0), alpha(EMBER, (1.0 - since * 2.0) * fade)));
                            }
                        }
                    }
                    let lit = if w.kind == 2 { mix(WHITE, EMBER, clamp01(since / 0.2)) } else { col };
                    let a = ease_out_cubic(k) * fade;
                    // embers catch as the word ignites
                    if since < 0.35 && w.kind != 3 {
                        g.additive(true);
                        draw::glow_ellipse_raw(g, p, ws[i] * sc * 0.6, s * 0.5, alpha(mix(FLAME, EMBER, 0.5), 0.35 * (1.0 - since / 0.35) * fade));
                        g.additive(false);
                    }
                    draw::text_rot(g, w.font, &w.text, p.x + s * 0.035, p.y + s * 0.05, sz, 0.0, alpha(BLACK, 0.8 * a));
                    draw::text_rot(g, w.font, &w.text, p.x, p.y, sz, 0.0, alpha(lit, a));
                    if out == 0.0 && Some(i) == current {
                        let b = ease_out_expo(clamp01(since / 0.2));
                        let ly = p.y + s * 0.44;
                        let l0 = p.x - ws[i] * sc / 2.0;
                        draw_line(l0, ly, l0 + ws[i] * sc * b, ly, (s * 0.045).max(1.5), alpha(EMBER, 0.9 * fade));
                    }
                    if out > 0.0 && w.kind != 3 {
                        let nash = (ws[i] * sc / 10.0) as u64 + 3;
                        for q in 0..nash {
                            let h1 = hash01(idx as u64 * 977 + i as u64, q);
                            let h2 = hash01(q * 31 + i as u64, idx as u64 + 7);
                            let px = p.x + (h1 - 0.5) * ws[i] * sc + (time * 2.0 + h2 * 9.0).sin() * 12.0 * out;
                            let py = p.y + (h2 - 0.5) * s * 0.5 - out * (80.0 + 140.0 * h2);
                            let c = if h1 > 0.75 { EMBER } else { mix(ASH, hex(0x3a3540), h2) };
                            ash.push((vec2(px, py), 1.3 + 2.2 * h2, alpha(c, (1.0 - out / TAIL as f32) * clamp01(out * 6.0))));
                        }
                    }
                }
            }
        }
        if !ash.is_empty() {
            draw::discs(&ash, 6);
        }
    }


    /// Words that started in (t0, t1]: (hook word, the slamming "that").
    pub fn word_hits(&self, t0: f64, t1: f64) -> Vec<(bool, bool)> {
        let mut out = Vec::new();
        for line in &self.lines {
            if line.t > t1 + 1.0 || line.end < t0 - 6.0 {
                continue;
            }
            for w in &line.words {
                if w.t > t0 && w.t <= t1 {
                    let hook = w.kind == 2;
                    out.push((hook, hook && clean(&w.text) == "that"));
                }
            }
        }
        out
    }
}

/// Lancet outline in a local 2D frame: x across (±hw), y from y0 up to a pointed head at y1.
fn lancet_2d(_x: f32, y0: f32, y1: f32, hw: f32) -> Vec<Vec2> {
    let head = y1 - (y1 - y0) * 0.28;
    let mut pts = vec![vec2(-hw, y0), vec2(hw, y0), vec2(hw, head)];
    for i in 1..8 {
        let a = i as f32 / 8.0;
        pts.push(vec2(hw * (1.0 - a).powf(0.7), head + (y1 - head) * (a * FRAC_PI_2).sin()));
    }
    pts.push(vec2(0.0, y1));
    for i in (1..8).rev() {
        let a = i as f32 / 8.0;
        pts.push(vec2(-hw * (1.0 - a).powf(0.7), head + (y1 - head) * (a * FRAC_PI_2).sin()));
    }
    pts.push(vec2(-hw, head));
    pts
}

/// A lancet pane pointing outward from c along angle a, from radius r0 to r1.
fn lancet_radial(c: Vec2, a: f32, r0: f32, r1: f32, hw: f32) -> Vec<Vec2> {
    let d = vec2(a.cos(), a.sin());
    let n = vec2(-d.y, d.x);
    lancet_2d(0.0, r0, r1, hw).iter().map(|p| c + n * p.x + d * p.y).collect()
}

/// A rose petal: a rotated teardrop.
fn petal(c: Vec2, s: f32, rot: f32, col: Color) {
    let (sn, cs) = rot.sin_cos();
    let pts: Vec<Vec2> = (0..9)
        .map(|i| {
            let a = i as f32 / 9.0 * TAU;
            let r = s * (0.55 + 0.45 * (a * 0.5).sin().abs());
            let p = vec2(a.cos() * r, a.sin() * r * 0.62);
            c + vec2(p.x * cs - p.y * sn, p.x * sn + p.y * cs)
        })
        .collect();
    draw::poly(&pts, col);
}

fn spaced(s: &str) -> String {
    s.chars().map(|c| c.to_string()).collect::<Vec<_>>().join(" ")
}
