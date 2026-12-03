//! Data levels: the game plays a level's `level.json` (the level document,
//! crates/toki-level/src/doc.rs) as its theme, `Viz::Data`. Everything the level shows besides
//! its balls is data: layers (shapes, text, images, particles, spectrum bars, lasers) in three
//! spaces (the crisp screen, the glowing backdrop behind the lane, the lane's own 3D world),
//! fixed targets for the camera, the lane, the stage and the post effects, audio-reactive
//! modulators and triggers. The Studio (src/scenes/studio/) authors it and previews it through
//! this same code, so what the editor shows is what players get.
//!
//! How it plugs into the game (visualizer.rs delegates the theme hooks here):
//!   * `bind` once the song is loaded: drum hits, sections and lyrics become the trigger
//!     occurrences;
//!   * `step` from the game's update: triggers fire as the song passes them (once each;
//!     seeking backwards re-arms them), catches and misses fire theirs;
//!   * `update` every frame: modulators, particles, the sampled camera / lane / stage / post;
//!   * the draw hooks: backdrop (world layer, upright), the lane's world layers (through the
//!     lane camera, over the floor and under the balls), the screen layers and lyrics (UI).
//!
//! Anything that only depends on the song time (keyframes, kick and word envelopes, pulses,
//! flips, camera kicks, the light-show effects a trigger started) is worked out from the time
//! alone, so a scrub in the Studio lands on exactly what a player sees at that moment.
//!
//! Units: screen and backdrop positions are 1080 units tall, (0, 0) is the screen centre and
//! y grows downward. World positions are lane units (x across -1..1, y up, z away from the
//! paddle line); world sizes are screen units at the paddle line and shrink with depth.

use std::collections::HashMap;
use std::sync::Arc;

use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;
use toki_level::doc as ld;

use super::visualizer::CamFx;
use crate::analysis::{Analysis, BANDS};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::show::{Fx, Show};
use crate::song::{LoadedSong, SongEntry};
use crate::util::*;

/// Screen space is this many units tall, whatever the window.
const UNITS: f32 = 1080.0;
/// Screen units per lane unit at the paddle line (game.rs: FOCAL / CAM_BACK). The camera's
/// `horizon` prop is in screen units; the court camera wants lane units.
const LANE_SCALE: f32 = 434.0;
/// How long a camera kick rings out (s).
const KICK_RING: f64 = 0.6;
/// Raster sizes (pixels) text layers are drawn from. Animated text is scaled from these on the
/// GPU: rasterizing a new size every frame would keep growing the font atlas (stutters).
const LADDER: [f32; 7] = [18.0, 32.0, 56.0, 96.0, 150.0, 220.0, 320.0];
/// Particles per layer, at most.
const MAX_PARTS: usize = 2000;
/// After a jump forward (a stalled frame, a seek the game didn't announce), triggers further
/// back than this stay quiet instead of all firing at once.
const STALE: f64 = 0.25;
/// The game's clock can step back a few milliseconds while it locks onto the audio clock; only
/// a jump back further than this is a seek (practice loop) that re-arms the triggers.
const REWIND: f64 = 0.25;

// ---------------------------------------------------------------- fonts

/// The faces a text layer can use, by the name its `asset` field holds (empty = "hero"). The
/// Studio lists these; "display-N" also picks display face N.
pub const FONTS: &[(&str, F)] = &[
    ("hero", F::Hero),
    ("hero-bold", F::HeroB),
    ("ui", F::Ui),
    ("ui-semi", F::UiSemi),
    ("ui-bold", F::UiBold),
    ("mono", F::Mono),
    ("audiowide", F::Disp(0)),
    ("bowlby", F::Disp(1)),
    ("bungee", F::Disp(2)),
    ("bungee-shade", F::Disp(3)),
    ("faster-one", F::Disp(4)),
    ("krona", F::Disp(5)),
    ("major-mono", F::Disp(6)),
    ("monoton", F::Disp(7)),
    ("permanent-marker", F::Disp(8)),
    ("pirata", F::Disp(9)),
    ("press-start", F::Disp(10)),
    ("righteous", F::Disp(11)),
    ("rubik-glitch", F::Disp(12)),
    ("rubik-mono", F::Disp(13)),
    ("rubik-spray", F::Disp(14)),
    ("rubik-wet", F::Disp(15)),
    ("sedgwick", F::Disp(16)),
    ("shrikhand", F::Disp(17)),
    ("silkscreen", F::Disp(18)),
    ("fraktur", F::Disp(19)),
    ("vt323", F::Disp(20)),
    ("zen-dots", F::Disp(21)),
    ("arabic", F::Arabic),
];

fn font_by_name(name: &str) -> F {
    let n = name.trim().to_ascii_lowercase().replace(['_', ' '], "-");
    if let Some((_, f)) = FONTS.iter().find(|(k, _)| *k == n) {
        return *f;
    }
    match n.strip_prefix("display-").and_then(|i| i.parse::<u8>().ok()) {
        Some(i) => F::Disp(i),
        None => F::Hero,
    }
}

fn font(g: &Gfx, f: F) -> &Font {
    let pick = |v: &'_ [Font], i: u8| -> Option<usize> { (!v.is_empty()).then(|| i as usize % v.len()) };
    match f {
        F::Hero => &g.fonts.hero,
        F::HeroB => &g.fonts.hero_b,
        F::Light => &g.fonts.light,
        F::Ui => &g.fonts.ui,
        F::UiSemi => &g.fonts.ui_semi,
        F::UiBold => &g.fonts.ui_bold,
        F::Mono => &g.fonts.mono,
        F::Arabic => &g.fonts.arabic,
        F::Disp(i) => pick(&g.fonts.display, i).map(|k| &g.fonts.display[k]).unwrap_or(&g.fonts.hero),
        F::Goth(i) => pick(&g.fonts.gothic, i).map(|k| &g.fonts.gothic[k]).unwrap_or(&g.fonts.hero),
    }
}

// ---------------------------------------------------------------- lyrics

struct LWord {
    t: f64,
    e: f64,
    text: String,
}

struct LLine {
    t: f64,
    end: f64,
    words: Vec<LWord>,
}

/// `lyrics.words.json` ([{"t", "e", "w", "l"}]: word start, end, text, line number).
fn parse_words(s: &str) -> Vec<LLine> {
    let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(s) else { return Vec::new() };
    let mut lines: Vec<LLine> = Vec::new();
    let mut cur = u64::MAX;
    for w in v {
        let (Some(t), Some(l), Some(text)) = (w["t"].as_f64(), w["l"].as_u64(), w["w"].as_str()) else { continue };
        let e = w["e"].as_f64().unwrap_or(t + 0.35).max(t + 0.05);
        if l != cur || lines.is_empty() {
            cur = l;
            lines.push(LLine { t, end: e, words: Vec::new() });
        }
        let line = lines.last_mut().unwrap();
        line.end = line.end.max(e);
        line.words.push(LWord { t, e, text: text.trim().to_string() });
    }
    lines.sort_by(|a, b| a.t.total_cmp(&b.t));
    lines
}

/// The level's lyrics: word timings when it has them, else its `.lrc` lines with the words
/// spread evenly over each line.
fn load_lines(entry: &SongEntry) -> Vec<LLine> {
    if entry.has("lyrics.words.json") {
        if let Some(s) = entry.read_text("lyrics.words.json") {
            return parse_words(&s);
        }
    }
    let lrc = crate::song::load_lyrics(entry);
    let mut out = Vec::new();
    for (i, (t, text)) in lrc.iter().enumerate() {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let end = lrc.get(i + 1).map(|n| n.0).unwrap_or(t + 4.0).min(t + 6.0).max(t + 0.3);
        let each = (end - t) * 0.85 / words.len() as f64;
        let words = words.iter().enumerate().map(|(k, w)| LWord { t: t + k as f64 * each, e: t + (k + 1) as f64 * each, text: w.to_string() }).collect();
        out.push(LLine { t: *t, end, words });
    }
    out
}

/// Lower-case letters and digits only ("Love," == "love").
fn clean(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

// ---------------------------------------------------------------- signals

/// Envelope of an event `d` seconds ago: rises over `attack`, falls back to 0 over `decay`
/// (quadratic, so hits feel punchy and still end exactly when the author said).
fn env(d: f64, attack: f32, decay: f32) -> f32 {
    if d < 0.0 {
        return 0.0;
    }
    let d = d as f32;
    if d < attack {
        return d / attack;
    }
    let k = (d - attack) / decay.max(0.001);
    if k >= 1.0 {
        0.0
    } else {
        (1.0 - k) * (1.0 - k)
    }
}

/// The strongest envelope of the events (time, strength, sorted by time) at `t`.
fn env_of(ev: &[(f64, f32)], t: f64, attack: f32, decay: f32) -> f32 {
    let span = (attack + decay.max(0.001)) as f64;
    let i = ev.partition_point(|e| e.0 <= t);
    ev[..i].iter().rev().take_while(|e| t - e.0 <= span).map(|e| e.1 * env(t - e.0, attack, decay)).fold(0.0, f32::max)
}

/// Seconds since each occurrence (sorted times) that started less than `dur` ago, newest first.
fn recent(occ: &[f64], t: f64, dur: f64) -> impl Iterator<Item = f64> + '_ {
    let i = occ.partition_point(|x| *x <= t);
    occ[..i].iter().rev().map(move |x| t - x).take_while(move |d| *d < dur)
}

/// Smooth value noise 0..1 (cubic between hashed lattice points).
fn noise1(x: f64, seed: u64) -> f32 {
    let i = x.floor();
    let f = (x - i) as f32;
    let a = hash01(i as i64 as u64, seed);
    let b = hash01((i as i64 + 1) as u64, seed);
    a + (b - a) * f * f * (3.0 - 2.0 * f)
}

/// Drum hits from an analysis onset band (for songs whose show.json has none): local peaks
/// above `thr`, at least `gap` seconds apart, with their strength.
pub(crate) fn onset_peaks(v: &[f32], fps: f64, t0: f64, thr: f32, gap: f64) -> Vec<(f64, f32)> {
    let mut out: Vec<(f64, f32)> = Vec::new();
    let w = 3usize;
    for i in 0..v.len() {
        let x = v[i];
        if x < thr {
            continue;
        }
        let lo = i.saturating_sub(w);
        let hi = (i + w + 1).min(v.len());
        if v[lo..hi].iter().any(|y| *y > x) {
            continue;
        }
        let t = t0 + i as f64 / fps;
        if out.last().is_some_and(|l| t - l.0 < gap) {
            continue;
        }
        out.push((t, (x / 1.5).min(1.0)));
    }
    out
}

/// Rotate a colour's hue (0..1 = a full turn), keeping its saturation, brightness and alpha.
fn hue_shift(c: Color, dh: f32) -> Color {
    let mx = c.r.max(c.g).max(c.b);
    let mn = c.r.min(c.g).min(c.b);
    let d = mx - mn;
    let h = if d <= 1e-5 {
        0.0
    } else if mx == c.r {
        ((c.g - c.b) / d).rem_euclid(6.0) / 6.0
    } else if mx == c.g {
        ((c.b - c.r) / d + 2.0) / 6.0
    } else {
        ((c.r - c.g) / d + 4.0) / 6.0
    };
    let s = if mx <= 0.0 { 0.0 } else { d / mx };
    Color { a: c.a, ..hsv(h + dh, s, mx) }
}

fn col4(c: [f32; 4]) -> Color {
    Color::new(c[0], c[1], c[2], c[3])
}

fn parse_fx(name: &str) -> Option<Fx> {
    serde_json::from_value(serde_json::Value::String(name.trim().to_ascii_lowercase())).ok()
}

/// How long an effect shows when its trigger gives no duration.
fn default_dur(fx: Option<Fx>) -> f64 {
    match fx {
        Some(Fx::Lasers) => 3.3,
        Some(Fx::Strobe) => 2.2,
        Some(Fx::Title) => 4.4,
        Some(Fx::Blackout) => 0.55,
        Some(Fx::Shockwave) => 0.8,
        Some(Fx::Flash) => 0.4,
        _ => 0.1,
    }
}

fn visible(l: &ld::Layer, t: f64) -> bool {
    !l.hidden && t >= l.t_in && (l.t_out < 0.0 || t < l.t_out)
}

/// The default of a layer prop: the shared transform props, then the kind's own.
fn layer_default(kind: ld::LayerKind, name: &str) -> ld::Value {
    let own: &[ld::PropSpec] = match kind {
        ld::LayerKind::Shape(_) => ld::SHAPE_PROPS,
        ld::LayerKind::Text => ld::TEXT_PROPS,
        ld::LayerKind::Image => &[],
        ld::LayerKind::Particles => ld::PARTICLE_PROPS,
        ld::LayerKind::Spectrum => ld::SPECTRUM_PROPS,
        ld::LayerKind::Lasers => ld::LASER_PROPS,
    };
    ld::LAYER_PROPS.iter().chain(own.iter()).find(|s| s.0 == name).map(|s| s.1).unwrap_or(ld::Value::F(0.0))
}

// ---------------------------------------------------------------- runtime state

/// Runtime events the catch / miss triggers and modulators follow.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ev {
    Catch,
    Miss,
}

/// A trigger, ready to play.
struct Trig {
    /// Song times it happens at, sorted. Catch / miss triggers collect theirs as they happen.
    occ: Vec<f64>,
    on: Option<Ev>,
    /// Not on this difficulty.
    off: bool,
    fx: Option<Fx>,
    /// How long its action shows after each occurrence (s).
    dur: f64,
}

struct Part {
    p: Vec2,
    v: Vec2,
    age: f32,
    life: f32,
    size: f32,
    grav: f32,
}

#[derive(Default)]
struct Emitter {
    parts: Vec<Part>,
    /// Fractional particles owed by the rate.
    acc: f32,
}

/// What a particle layer emits right now.
struct EmitP {
    origin: Vec2,
    area: Vec2,
    rot: f32,
    rate: f32,
    life: f32,
    speed: f32,
    spread: f32,
    angle: f32,
    size: f32,
    grav: f32,
}

fn spawn(rng: &mut Rng, p: &EmitP, n: usize, out: &mut Vec<Part>) {
    let (sn, cs) = p.rot.sin_cos();
    for _ in 0..n {
        if out.len() >= MAX_PARTS {
            break;
        }
        let o = vec2(rng.range(-0.5, 0.5) * p.area.x, rng.range(-0.5, 0.5) * p.area.y);
        let o = vec2(o.x * cs - o.y * sn, o.x * sn + o.y * cs);
        let a = (p.angle + rng.range(-0.5, 0.5) * p.spread).to_radians() + p.rot;
        let sp = p.speed * rng.range(0.55, 1.0);
        out.push(Part { p: p.origin + o, v: vec2(a.cos(), a.sin()) * sp, age: 0.0, life: (p.life * rng.range(0.7, 1.0)).max(0.05), size: p.size * rng.range(0.6, 1.2), grav: p.grav });
    }
}

/// The fixed targets (camera, lane, stage, post) sampled for this frame.
#[derive(Clone, Copy)]
struct Look {
    zoom: f32,
    roll: f32,
    /// Lane flip in turns (0.5 = upside down; triggers add whole quick turns).
    flip: f32,
    shake: f32,
    pan: Vec2,
    yaw: f32,
    horizon: f32,
    kick_zoom: f32,
    kick_shake: f32,
    lane: Color,
    lane_glow: f32,
    lane_op: f32,
    grid: f32,
    top: Color,
    bottom: Color,
    accent: Color,
    accent2: Color,
    beams: f32,
    dust: f32,
    dim: f32,
    bloom: f32,
    chroma: f32,
    grain: f32,
    vignette: f32,
    glitch: f32,
    desat: f32,
    tint: [f32; 4],
    zoomblur: f32,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            zoom: 1.0,
            roll: 0.0,
            flip: 0.0,
            shake: 0.0,
            pan: Vec2::ZERO,
            yaw: 0.0,
            horizon: 0.0,
            kick_zoom: 0.0,
            kick_shake: 0.0,
            lane: WHITE,
            lane_glow: 1.0,
            lane_op: 1.0,
            grid: 1.0,
            top: hex(0x0d0820),
            bottom: BLACK,
            accent: WHITE,
            accent2: WHITE,
            beams: 1.0,
            dust: 1.0,
            dim: 0.0,
            bloom: 1.0,
            chroma: 0.0,
            grain: 0.0,
            vignette: 0.3,
            glitch: 0.0,
            desat: 0.0,
            tint: [1.0, 1.0, 1.0, 0.0],
            zoomblur: 0.0,
        }
    }
}

/// Where a layer sits on screen: anchor, virtual units per layer unit, rotation (radians),
/// scale.
#[derive(Clone, Copy)]
struct Xf {
    at: Vec2,
    s: f32,
    rot: f32,
    sx: f32,
    sy: f32,
}

impl Xf {
    fn pt(&self, x: f32, y: f32) -> Vec2 {
        let v = vec2(x * self.sx, y * self.sy) * self.s;
        let (sn, cs) = self.rot.sin_cos();
        self.at + vec2(v.x * cs - v.y * sn, v.x * sn + v.y * cs)
    }
}

pub struct DataLayer {
    doc: ld::LevelDoc,
    /// The level's files (pictures); None in tests.
    entry: Option<SongEntry>,
    title: String,
    artist: String,
    beat: f64,
    off: f64,
    /// The song's own colours (used while the stage sets no accent).
    song_acc: (Color, Color),
    lines: Vec<LLine>,
    /// Every sung word: (start, end), sorted.
    words: Vec<(f64, f64)>,

    // The song (from `bind`).
    show: Show,
    analysis: Option<Arc<Analysis>>,
    diff: String,
    kicks: Vec<(f64, f32)>,
    snares: Vec<(f64, f32)>,
    trigs: Vec<Trig>,
    catches: Vec<(f64, f32)>,
    misses: Vec<(f64, f32)>,
    /// Catches / misses since the last `step`.
    pending: Vec<(Ev, f32)>,
    /// Triggers have fired up to this song time.
    cursor: f64,

    // This frame.
    t: f64,
    /// Modulator values, by index into `doc.modulators`.
    mods: Vec<f32>,
    /// Smoothed raw values of the continuous sources (bass, energy).
    smooth: Vec<f32>,
    /// (target, prop, offset) of the pulses ringing now.
    pulses: Vec<(String, String, f32)>,
    spectrum: [f32; BANDS],
    look: Look,
    line_now: Option<usize>,
    word_now: Option<usize>,
    emitters: HashMap<String, Emitter>,
    rng: Rng,
    calm: bool,
    images: HashMap<String, Option<Texture2D>>,
    /// Glyphs to rasterize ahead of time: (font, chars, ladder index).
    warm: Vec<(F, Vec<char>, usize)>,
}

impl DataLayer {
    pub fn new(entry: &SongEntry, doc: ld::LevelDoc) -> DataLayer {
        let mut d = DataLayer::blank(doc, entry.meta.bpm, entry.meta.offset, load_lines(entry));
        d.title = entry.meta.title.clone();
        d.artist = entry.meta.artist.clone();
        d.song_acc = (entry.accent(), entry.accent2());
        d.entry = Some(entry.clone());
        d.build_warm();
        d
    }

    fn blank(doc: ld::LevelDoc, bpm: f64, offset: f64, lines: Vec<LLine>) -> DataLayer {
        let words = lines.iter().flat_map(|l| l.words.iter().map(|w| (w.t, w.e))).collect::<Vec<_>>();
        let mut d = DataLayer {
            doc,
            entry: None,
            title: String::new(),
            artist: String::new(),
            beat: 60.0 / bpm.max(30.0),
            off: offset,
            song_acc: (hsv(0.6, 0.72, 1.0), hsv(0.72, 0.8, 1.0)),
            lines,
            words,
            show: Show::default(),
            analysis: None,
            diff: "expert".into(),
            kicks: Vec::new(),
            snares: Vec::new(),
            trigs: Vec::new(),
            catches: Vec::new(),
            misses: Vec::new(),
            pending: Vec::new(),
            cursor: f64::NEG_INFINITY,
            t: 0.0,
            mods: Vec::new(),
            smooth: Vec::new(),
            pulses: Vec::new(),
            spectrum: [0.0; BANDS],
            look: Look::default(),
            line_now: None,
            word_now: None,
            emitters: HashMap::new(),
            rng: Rng::new(0xDA7A),
            calm: false,
            images: HashMap::new(),
            warm: Vec::new(),
        };
        d.words.sort_by(|a, b| a.0.total_cmp(&b.0));
        d.build_triggers();
        d
    }

    /// The song this level plays on: its show (sections, drum hits), analysis (when the show has
    /// no drum hits: found from the audio) and the difficulty being played (triggers can be
    /// limited to some).
    pub fn bind(&mut self, show: &Show, analysis: &Arc<Analysis>, diff: Difficulty) {
        self.show = show.clone();
        self.analysis = Some(analysis.clone());
        self.diff = diff.name().to_ascii_lowercase();
        let a = analysis.as_ref();
        self.kicks = if show.kicks.is_empty() { onset_peaks(&a.low, a.fps, a.t0, 0.55, 0.12) } else { show.kicks.clone() };
        self.snares = if show.snares.is_empty() { onset_peaks(&a.mid, a.fps, a.t0, 0.7, 0.14) } else { show.snares.clone() };
        self.build_triggers();
    }

    /// Hot-reload the document (the Studio, after an edit), keeping the time.
    /// Studio: the lyrics changed (`lyrics.words.json` text).
    pub fn set_words_json(&mut self, json: &str) {
        self.lines = parse_words(json);
        self.words = self.lines.iter().flat_map(|l| l.words.iter().map(|w| (w.t, w.e))).collect();
        self.words.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    /// Studio: the tempo or the first beat changed.
    pub fn set_timing(&mut self, bpm: f64, offset: f64) {
        self.beat = 60.0 / bpm.max(30.0);
        self.off = offset;
    }

    pub fn set_doc(&mut self, doc: ld::LevelDoc) {
        self.doc = doc;
        self.build_triggers();
        let ids: Vec<&str> = self.doc.layers.iter().filter(|l| l.kind == ld::LayerKind::Particles).map(|l| l.id.as_str()).collect();
        self.emitters.retain(|k, _| ids.contains(&k.as_str()));
        self.mods.clear();
        self.smooth.clear();
        self.build_warm();
    }

    /// Hot-reload the show (sections, drum hits), keeping the time.
    pub fn set_show(&mut self, show: &Show) {
        let diff = Difficulty::WITH_ULTRA.into_iter().find(|d| d.name().eq_ignore_ascii_case(&self.diff)).unwrap_or(Difficulty::Expert);
        match self.analysis.clone() {
            Some(a) => self.bind(show, &a, diff),
            None => {
                self.show = show.clone();
                self.kicks = show.kicks.clone();
                self.snares = show.snares.clone();
                self.build_triggers();
            }
        }
    }

    fn build_triggers(&mut self) {
        let mut trigs = Vec::with_capacity(self.doc.triggers.len());
        for tr in &self.doc.triggers {
            let off = !tr.difficulties.is_empty() && !tr.difficulties.iter().any(|d| d.trim().eq_ignore_ascii_case(&self.diff));
            let mut on = None;
            let mut occ: Vec<f64> = match &tr.when {
                ld::When::Time(t) => vec![*t],
                ld::When::Section(name) => {
                    let name = name.trim();
                    self.show.parts.iter().filter(|p| name == "*" || format!("{:?}", p.section).eq_ignore_ascii_case(name)).map(|p| p.t).collect()
                }
                ld::When::Kick => self.kicks.iter().map(|k| k.0).collect(),
                ld::When::Snare => self.snares.iter().map(|k| k.0).collect(),
                ld::When::Word(w) => {
                    let any = w.trim() == "*";
                    let want = clean(w);
                    self.lines.iter().flat_map(|l| l.words.iter()).filter(|x| any || clean(&x.text) == want).map(|x| x.t).collect()
                }
                ld::When::Catch => {
                    on = Some(Ev::Catch);
                    Vec::new()
                }
                ld::When::Miss => {
                    on = Some(Ev::Miss);
                    Vec::new()
                }
            };
            occ.retain(|t| tr.from.is_none_or(|f| *t >= f) && tr.until.is_none_or(|u| *t <= u));
            occ.sort_by(|a, b| a.total_cmp(b));
            let (fx, dur) = match &tr.then {
                ld::Action::Fx { fx, dur } => {
                    let f = parse_fx(fx);
                    if f.is_none() {
                        elog!("[level] unknown effect {fx:?} in a trigger (flash, shockwave, lasers, strobe, confetti, title, blackout)");
                    }
                    (f, if *dur > 0.0 { *dur } else { default_dur(f) })
                }
                ld::Action::CameraKick { .. } => (None, KICK_RING),
                ld::Action::Burst { .. } => (None, 0.0),
                ld::Action::Pulse { dur, .. } => (None, dur.max(0.01)),
                ld::Action::Flip { dur } => (None, dur.max(0.2)),
            };
            trigs.push(Trig { occ, on, off, fx, dur });
        }
        self.trigs = trigs;
    }

    fn build_warm(&mut self) {
        let mut want: Vec<(F, Vec<char>)> = Vec::new();
        let lyric_chars: Vec<char> = self.lines.iter().flat_map(|l| l.words.iter().flat_map(|w| w.text.chars())).collect();
        for l in self.doc.layers.iter().filter(|l| l.kind == ld::LayerKind::Text) {
            let mut chars: Vec<char> = l.text.replace("{title}", &self.title).replace("{artist}", &self.artist).chars().collect();
            if l.text.contains("{lyric}") || l.text.contains("{word}") {
                chars.extend(lyric_chars.iter().copied());
            }
            chars.sort_unstable();
            chars.dedup();
            want.push((font_by_name(&l.asset), chars));
        }
        self.warm.clear();
        for (f, chars) in want {
            for k in 0..LADDER.len() - 1 {
                self.warm.push((f, chars.clone(), k));
            }
        }
    }

    // ------------------------------------------------------------ time

    /// Re-arm the triggers at `t` (seeking backwards): occurrences after `t` will fire again,
    /// catches and misses after `t` never happened.
    fn rearm(&mut self, t: f64) {
        self.cursor = t;
        for tr in self.trigs.iter_mut().filter(|tr| tr.on.is_some()) {
            tr.occ.retain(|x| *x <= t);
        }
        self.catches.retain(|c| c.0 <= t);
        self.misses.retain(|c| c.0 <= t);
        self.pending.clear();
    }

    /// Jump to song time `t` (the Studio's scrub, the practice loop): triggers re-arm, the
    /// smoothed signals snap, particle layers refill as if they had been running.
    pub fn seek(&mut self, t: f64) {
        self.rearm(t);
        self.t = t;
        if let Some(a) = &self.analysis {
            a.spectrum_at(t.max(0.0), &mut self.spectrum);
        }
        for s in self.smooth.iter_mut() {
            *s = f32::NAN;
        }
        self.rng = Rng::new(0xDA7A ^ (t.max(0.0) * 1000.0) as u64);
        self.emitters.clear();
        self.eval_frame(0.0);
        self.prewarm();
    }

    /// Fire the triggers the song passed since the last call (and the pending catch / miss
    /// ones). Returns the built-in effects the game should play now.
    pub fn step(&mut self, t: f64) -> Vec<Fx> {
        if t < self.cursor - REWIND {
            self.rearm(t);
        }
        let from = self.cursor.max(t - STALE);
        let mut fire: Vec<usize> = Vec::new();
        for (i, tr) in self.trigs.iter().enumerate() {
            if tr.off || tr.on.is_some() {
                continue;
            }
            let a = tr.occ.partition_point(|x| *x <= from);
            let b = tr.occ.partition_point(|x| *x <= t);
            fire.extend((a..b).map(|_| i));
        }
        // Catches and misses since the last step happen now (never before the last one, so the
        // event lists stay sorted when the clock wobbles back a little).
        let t = t.max(self.cursor);
        for (ev, s) in std::mem::take(&mut self.pending) {
            match ev {
                Ev::Catch => self.catches.push((t, s)),
                Ev::Miss => self.misses.push((t, s)),
            }
            for (i, tr) in self.trigs.iter_mut().enumerate() {
                let spec = &self.doc.triggers[i];
                if tr.on == Some(ev) && !tr.off && spec.from.is_none_or(|f| t >= f) && spec.until.is_none_or(|u| t <= u) {
                    tr.occ.push(t);
                    fire.push(i);
                }
            }
        }
        self.cursor = t;
        let mut out = Vec::new();
        for i in fire {
            match &self.doc.triggers[i].then {
                ld::Action::Fx { .. } => out.extend(self.trigs[i].fx),
                ld::Action::Burst { layer, count } => {
                    let (layer, n) = (layer.clone(), *count as usize);
                    self.burst(&layer, n);
                }
                // Pulses, flips and camera kicks are worked out from the time each frame.
                _ => {}
            }
        }
        out
    }

    /// A ball was caught (strength 0..1).
    pub fn on_hit(&mut self, strength: f32) {
        self.pending.push((Ev::Catch, strength.clamp(0.0, 1.0)));
    }

    pub fn on_miss(&mut self) {
        self.pending.push((Ev::Miss, 1.0));
    }

    pub fn set_calm(&mut self, calm: bool) {
        self.calm = calm;
    }

    /// The light-show effects (lasers, title card, strobe, blackout, …) the triggers have running
    /// at `t`, with their progress 0..1.
    pub fn active_fx(&self, t: f64) -> Vec<(Fx, f32)> {
        let mut out = Vec::new();
        for tr in self.trigs.iter().filter(|tr| !tr.off) {
            if let Some(fx) = tr.fx {
                for d in recent(&tr.occ, t, tr.dur) {
                    out.push((fx, (d / tr.dur) as f32));
                }
            }
        }
        out
    }

    /// A modulator's value this frame (0 for unknown ids).
    pub fn modulator(&self, id: &str) -> f32 {
        self.doc.modulators.iter().position(|m| m.id == id).and_then(|i| self.mods.get(i).copied()).unwrap_or(0.0)
    }

    pub fn update(&mut self, dt: f32, t: f64, song: &LoadedSong, _show: &Show, beat_len: f64, offset: f64) {
        self.beat = beat_len;
        self.off = offset;
        if self.analysis.is_none() {
            self.analysis = Some(song.analysis.clone());
        }
        if t < self.t - REWIND {
            // The game jumped back without saying so (practice loop).
            self.seek(t);
            return;
        }
        let dts = ((t - self.t) as f32).clamp(0.0, 0.1);
        self.t = t;
        let mut sp = [0.0f32; BANDS];
        song.analysis.spectrum_at(t.max(0.0), &mut sp);
        for (o, v) in self.spectrum.iter_mut().zip(sp.iter()) {
            *o = if *v > *o { damp(*o, *v, 40.0, dt) } else { damp(*o, *v, 9.0, dt) };
        }
        self.eval_frame(dt);
        self.sim_particles(dts);
    }

    /// Modulators, pulses, lyrics and the fixed targets at `self.t`.
    fn eval_frame(&mut self, dt: f32) {
        let t = self.t;
        let n = self.doc.modulators.len();
        self.mods.resize(n, 0.0);
        self.smooth.resize(n, f32::NAN);
        for i in 0..n {
            let m = &self.doc.modulators[i];
            let raw = self.raw_mod(m, t);
            let v = match m.source {
                ld::Source::Bass | ld::Source::Energy => {
                    let s = self.smooth[i];
                    let tau = if raw > s { m.attack } else { m.decay } * 0.33;
                    let v = if s.is_nan() || tau <= 0.0 { raw } else { s + (raw - s) * (1.0 - (-dt / tau).exp()) };
                    self.smooth[i] = v;
                    v
                }
                _ => raw,
            };
            self.mods[i] = v;
        }
        // Pulses ringing now.
        let mut pulses = Vec::new();
        for (i, tr) in self.trigs.iter().enumerate() {
            if tr.off {
                continue;
            }
            if let ld::Action::Pulse { target, prop, delta, dur } = &self.doc.triggers[i].then {
                let sum: f32 = recent(&tr.occ, t, *dur).map(|d| delta * (std::f32::consts::PI * (d / dur.max(0.01)) as f32).sin()).sum();
                if sum != 0.0 {
                    pulses.push((target.clone(), prop.clone(), sum));
                }
            }
        }
        self.pulses = pulses;
        // Lyrics: the line on screen and the word being sung.
        let i = self.lines.partition_point(|l| l.t - 0.12 <= t);
        self.line_now = i.checked_sub(1).filter(|&k| t < self.lines[k].end + 0.6);
        self.word_now = self.line_now.and_then(|k| self.lines[k].words.iter().rposition(|w| w.t <= t));
        self.look = self.sample_look();
    }

    fn raw_mod(&self, m: &ld::Modulator, t: f64) -> f32 {
        let beats = (t - self.off) / self.beat;
        match m.source {
            ld::Source::Kick => env_of(&self.kicks, t, m.attack, m.decay),
            ld::Source::Snare => env_of(&self.snares, t, m.attack, m.decay),
            ld::Source::Catch => env_of(&self.catches, t, m.attack, m.decay),
            ld::Source::Miss => env_of(&self.misses, t, m.attack, m.decay),
            ld::Source::Bass => {
                let Some(a) = &self.analysis else { return 0.0 };
                let mut sp = [0.0f32; BANDS];
                a.spectrum_at(t.max(0.0), &mut sp);
                clamp01((sp[..5].iter().sum::<f32>() / 5.0 - 0.3) / 0.55)
            }
            ld::Source::Energy => self.analysis.as_ref().map(|a| clamp01(a.loud_mean(t - 0.05, t + 0.05))).unwrap_or(0.0),
            ld::Source::BeatPhase => beats.rem_euclid(1.0) as f32,
            ld::Source::BarPhase => (beats / 4.0).rem_euclid(1.0) as f32,
            ld::Source::SectionProgress => self.show.part_at(t).map(|(_, k)| clamp01(k)).unwrap_or(0.0),
            ld::Source::Lfo(period) => 0.5 - 0.5 * (std::f64::consts::TAU * beats / period.max(0.01) as f64).cos() as f32,
            ld::Source::Noise(speed) => noise1(t * speed.max(0.0) as f64, hash_str(&m.id)),
            ld::Source::Word => {
                let i = self.words.partition_point(|w| w.0 <= t);
                let Some(&(s, e)) = i.checked_sub(1).map(|k| &self.words[k]) else { return 0.0 };
                let rise = if m.attack > 0.0 { clamp01(((t - s) / m.attack as f64) as f32) } else { 1.0 };
                if t <= e {
                    rise
                } else {
                    rise * env(t - e, 0.0, m.decay)
                }
            }
        }
    }

    fn mod_val(&self, id: &str) -> f32 {
        self.modulator(id)
    }

    /// A prop at this frame: keyframes, plus its modulators, plus any pulse on it.
    fn sample(&self, props: &ld::Props, default: ld::Value, target: &str, name: &str) -> ld::Value {
        let mut v = match props.get(name) {
            Some(tr) => {
                let mut v = tr.sample(self.t);
                for m in &tr.mods {
                    v = v.add(self.mod_val(&m.id) * m.amount);
                }
                v
            }
            None => default,
        };
        for (tg, p, d) in &self.pulses {
            if tg == target && p == name {
                v = v.add(*d);
            }
        }
        v
    }

    fn tf(&self, props: &ld::Props, specs: &[ld::PropSpec], target: &str, name: &str) -> f32 {
        self.sample(props, ld::default_of(specs, name), target, name).f()
    }

    fn tc(&self, props: &ld::Props, specs: &[ld::PropSpec], target: &str, name: &str) -> Color {
        col4(self.sample(props, ld::default_of(specs, name), target, name).c())
    }

    fn lf(&self, l: &ld::Layer, name: &str) -> f32 {
        self.sample(&l.props, layer_default(l.kind, name), &l.id, name).f()
    }

    fn lc(&self, l: &ld::Layer, name: &str) -> Color {
        col4(self.sample(&l.props, layer_default(l.kind, name), &l.id, name).c())
    }

    fn sample_look(&self) -> Look {
        let d = &self.doc;
        let cam = |n: &str| self.tf(&d.camera, ld::CAMERA_PROPS, "camera", n);
        let lane = |n: &str| self.tf(&d.lane, ld::LANE_PROPS, "lane", n);
        let stage = |n: &str| self.tf(&d.stage, ld::STAGE_PROPS, "stage", n);
        let post = |n: &str| self.tf(&d.post, ld::POST_PROPS, "post", n);
        // The stage's accent when the level sets one, the song's own colour otherwise.
        let (accent, accent2) = if d.stage.contains_key("accent") {
            let a = self.tc(&d.stage, ld::STAGE_PROPS, "stage", "accent");
            (a, hue_shift(a, 0.12))
        } else {
            self.song_acc
        };
        let (mut kz, mut ks) = (0.0f32, 0.0f32);
        let mut turns = 0.0f32;
        for (i, tr) in self.trigs.iter().enumerate().filter(|(_, tr)| !tr.off) {
            match &d.triggers[i].then {
                ld::Action::CameraKick { shake, zoom } => {
                    for dd in recent(&tr.occ, self.t, KICK_RING) {
                        let e = clamp01(dd as f32 / 0.03) * (1.0 - dd as f32 / KICK_RING as f32).powi(2);
                        kz += zoom * e;
                        ks += shake * e;
                    }
                }
                ld::Action::Flip { dur } => {
                    let dur = dur.max(0.2) as f32;
                    for dd in recent(&tr.occ, self.t, dur as f64) {
                        let dd = dd as f32;
                        turns += if dur < 0.9 {
                            // A quick flip: once all the way round.
                            ease_in_out_cubic(dd / dur)
                        } else {
                            // Upside down, hold, and back.
                            0.5 * (ease_in_out_cubic(clamp01(dd / 0.4)) - ease_in_out_cubic(clamp01((dd - (dur - 0.4)) / 0.4)))
                        };
                    }
                }
                _ => {}
            }
        }
        let tint = self.sample(&d.post, ld::default_of(ld::POST_PROPS, "tint"), "post", "tint").c();
        Look {
            zoom: cam("zoom"),
            roll: cam("roll"),
            flip: clamp01(cam("flip")) * 0.5 + turns,
            shake: cam("shake").max(0.0),
            pan: vec2(cam("x"), cam("y")),
            yaw: cam("yaw"),
            horizon: cam("horizon"),
            kick_zoom: kz,
            kick_shake: ks,
            lane: self.tc(&d.lane, ld::LANE_PROPS, "lane", "color"),
            lane_glow: lane("glow").max(0.0),
            lane_op: clamp01(lane("opacity")),
            grid: clamp01(lane("grid")),
            top: self.tc(&d.stage, ld::STAGE_PROPS, "stage", "top"),
            bottom: self.tc(&d.stage, ld::STAGE_PROPS, "stage", "bottom"),
            accent,
            accent2,
            beams: stage("beams").max(0.0),
            dust: stage("dust").max(0.0),
            dim: clamp01(stage("dim")),
            bloom: post("bloom").max(0.0),
            chroma: post("chroma").max(0.0),
            grain: clamp01(post("grain")),
            vignette: post("vignette").max(0.0),
            glitch: clamp01(post("glitch")),
            desat: clamp01(post("desat")),
            tint,
            zoomblur: clamp01(post("zoomblur")),
        }
    }

    // ------------------------------------------------------------ particles

    fn emit_params(&self, l: &ld::Layer) -> EmitP {
        let world = l.space == ld::Space::World;
        EmitP {
            origin: if world { Vec2::ZERO } else { vec2(self.lf(l, "x"), self.lf(l, "y")) },
            area: vec2(self.lf(l, "w") * self.lf(l, "sx"), self.lf(l, "h") * self.lf(l, "sy")),
            rot: self.lf(l, "rot").to_radians(),
            rate: self.lf(l, "rate").max(0.0),
            life: self.lf(l, "life"),
            speed: self.lf(l, "speed"),
            spread: self.lf(l, "spread"),
            angle: self.lf(l, "angle"),
            size: self.lf(l, "size").max(0.1),
            grav: self.lf(l, "gravity"),
        }
    }

    fn burst(&mut self, layer: &str, n: usize) {
        let Some(l) = self.doc.layers.iter().find(|l| l.id == layer && l.kind == ld::LayerKind::Particles) else { return };
        let p = self.emit_params(l);
        let em = self.emitters.entry(l.id.clone()).or_default();
        spawn(&mut self.rng, &p, n, &mut em.parts);
    }

    fn sim_particles(&mut self, dts: f32) {
        let t = self.t;
        for li in 0..self.doc.layers.len() {
            let l = &self.doc.layers[li];
            if l.kind != ld::LayerKind::Particles {
                continue;
            }
            let p = self.emit_params(l);
            let on = visible(l, t);
            let em = self.emitters.entry(l.id.clone()).or_default();
            for q in em.parts.iter_mut() {
                q.age += dts;
                q.v.y += q.grav * dts;
                q.p += q.v * dts;
            }
            em.parts.retain(|q| q.age < q.life);
            if on && dts > 0.0 {
                em.acc += p.rate * dts;
                let n = em.acc.floor();
                em.acc -= n;
                spawn(&mut self.rng, &p, n as usize, &mut em.parts);
            }
        }
    }

    /// After a seek: run the particle layers for a while so their streams are already flowing.
    fn prewarm(&mut self) {
        let t = self.t;
        let has = self.doc.layers.iter().any(|l| l.kind == ld::LayerKind::Particles && visible(l, t));
        if !has {
            return;
        }
        let longest = self.doc.layers.iter().filter(|l| l.kind == ld::LayerKind::Particles).map(|l| self.lf(l, "life")).fold(0.0f32, f32::max);
        let span = longest.clamp(0.0, 4.0) as f64;
        // Props are sampled at the target time: close enough for a stream already running.
        for _ in 0..(span * 30.0).ceil() as usize {
            self.sim_particles(1.0 / 30.0);
        }
    }

    // ------------------------------------------------------------ theme hooks

    pub fn accent(&self) -> Color {
        self.look.accent
    }

    pub fn accent2(&self) -> Color {
        self.look.accent2
    }

    pub fn grain(&self) -> f32 {
        self.look.grain
    }

    /// The lane camera (yaw, eye height, roll, flip) for this frame.
    pub fn court_cam(&self) -> CamFx {
        let l = &self.look;
        CamFx { yaw: l.yaw.to_radians(), lift: l.horizon / LANE_SCALE, dolly: 0.0, roll: l.roll, flip: (l.flip * std::f32::consts::TAU).cos() }
    }

    /// The camera's zoom / pan / shake and the post effects, on top of what the game set.
    pub fn apply_view(&self, g: &mut Gfx, shake_scale: f32) {
        let l = &self.look;
        let k = g.vh / UNITS;
        g.cam_zoom *= l.zoom.max(0.05) * (1.0 + l.kick_zoom);
        let amp = (l.shake + l.kick_shake) * shake_scale;
        let jit = vec2(noise1(self.t * 17.0, 11) - 0.5, noise1(self.t * 17.0, 12) - 0.5) * 2.0 * amp;
        // x / y move the camera: the world moves the other way.
        g.shake += (jit - l.pan) * k;
        let calm = if self.calm { 0.3 } else { 1.0 };
        let p = &mut g.post;
        p.bloom *= l.bloom;
        p.chroma += l.chroma * calm;
        p.vignette = (p.vignette + l.vignette - 0.3).max(0.0);
        p.glitch += l.glitch * calm;
        p.desat = p.desat.max(l.desat);
        if l.tint[3] > 0.001 {
            p.tint = vec4(l.tint[0], l.tint[1], l.tint[2], l.tint[3]);
        }
        if l.zoomblur * 0.15 > p.zoom.z {
            p.zoom = vec3(0.5, 0.5, l.zoomblur * 0.15);
        }
    }

    /// Colour of the rail chase lights.
    pub fn chase(&self, k: f32) -> Color {
        mix(self.look.accent, self.look.accent2, 0.5 + 0.5 * (k * std::f32::consts::TAU).sin())
    }

    /// The stage behind everything (gradient, beams, dust) and the backdrop layers. Drawn in the
    /// world layer with the upright camera.
    pub fn draw_world(&self, g: &Gfx, pulse: f32) {
        let (vw, vh) = (g.vw, g.vh);
        let l = &self.look;
        let t = self.t as f32;
        // Over-scan so zoom-outs and shakes never show an edge.
        draw_rectangle(-vw, -vh, vw * 3.0, vh * 1.01, l.top);
        draw_rectangle(-vw, vh * 0.99, vw * 3.0, vh * 1.01, l.bottom);
        draw::quad([vec2(-vw, 0.0), vec2(vw * 2.0, 0.0), vec2(vw * 2.0, vh), vec2(-vw, vh)], [l.top, l.top, l.bottom, l.bottom]);
        g.additive(true);
        let beam_col = brighten(l.accent, 0.45);
        if l.beams > 0.01 {
            let n = 6;
            for i in 0..n {
                let fx = (i as f32 + 0.5) / n as f32;
                let side = if fx < 0.5 { 1.0 } else { -1.0 };
                let src = vec2(vw * (0.06 + fx * 0.88), -80.0);
                let sway = (t * (0.33 + i as f32 * 0.07) + i as f32 * 1.9).sin() * 0.17;
                let ang = std::f32::consts::FRAC_PI_2 - side * (0.22 + 0.12 * (1.0 - (fx - 0.5).abs() * 2.0)) + sway;
                let dir = vec2(ang.cos(), ang.sin());
                let nrm = vec2(-dir.y, dir.x);
                let end = src + dir * vh * 1.3;
                let inten = l.beams * (0.5 + 0.5 * pulse);
                for (k, (wd, al)) in [(0.55f32, 0.09f32), (1.0, 0.05), (1.6, 0.028)].iter().enumerate() {
                    let w0 = 10.0 + k as f32 * 8.0;
                    let w1 = 150.0 * wd;
                    let c0 = alpha(beam_col, al * inten * 1.6);
                    let c1 = alpha(beam_col, 0.0);
                    draw::quad([src - nrm * w0, src + nrm * w0, end + nrm * w1, end - nrm * w1], [c0, c0, c1, c1]);
                }
                draw::glow_raw(g, src + dir * 70.0, 70.0, alpha(WHITE, 0.22 * inten.min(1.5)));
            }
        }
        if l.dust > 0.01 {
            for i in 0..90u64 {
                let sp = 0.008 + 0.03 * hash01(i, 3);
                let y = (hash01(i, 2) - t * sp).rem_euclid(1.0);
                let x = hash01(i, 1) + 0.015 * (t * 0.3 + i as f32).sin();
                let tw = 0.5 + 0.5 * (t * (1.0 + 2.0 * hash01(i, 4)) + i as f32).sin();
                let size = 1.2 + 3.2 * hash01(i, 5);
                draw::glow_raw(g, vec2(x * vw, y * vh), size * 3.2, alpha(brighten(l.accent, 0.6), (0.12 + 0.3 * tw) * l.dust.min(3.0) * 0.5));
            }
        }
        g.additive(false);
        if l.dim > 0.003 {
            draw_rectangle(-vw, -vh, vw * 3.0, vh * 3.0, alpha(BLACK, l.dim));
        }
        self.draw_layers(g, ld::Space::Backdrop, None);
    }

    /// Light on the lane over the court floor: a wash in the lane colour, glowing rails and grid
    /// lines that pulse down the lane on the beat. `pf(u, d)`: court point (across, depth 0..1).
    pub fn draw_court(&self, g: &Gfx, pf: &dyn Fn(f32, f32) -> Vec2, t: f64, near: f32) {
        let l = &self.look;
        if l.lane_op <= 0.005 {
            return;
        }
        let col = Color::new(l.accent.r * l.lane.r, l.accent.g * l.lane.g, l.accent.b * l.lane.b, 1.0);
        let op = l.lane_op * l.lane.a;
        let glow = l.lane_glow;
        g.additive(true);
        let (af, an) = (0.05 * glow * op, 0.14 * glow * op);
        draw::quad([pf(-1.08, 1.0), pf(1.08, 1.0), pf(1.08, -0.18), pf(-1.08, -0.18)], [alpha(col, af), alpha(col, af), alpha(col, an), alpha(col, an)]);
        for side in [-1.0f32, 1.0] {
            let a = pf(side * 1.08, 1.0);
            let b = pf(side * 1.08, near);
            let c = alpha(brighten(col, 0.3), 0.3 * glow * op);
            draw::quad([a + vec2(-3.0, 0.0), a + vec2(3.0, 0.0), b + vec2(18.0, 0.0), b + vec2(-18.0, 0.0)], [alpha(c, 0.0), alpha(c, 0.0), c, c]);
        }
        if l.grid > 0.005 {
            let bp = ((t - self.off) / self.beat).rem_euclid(1.0) as f32;
            for k in -4..=4 {
                let u = k as f32 * 0.25;
                let a = pf(u, 1.0);
                let b = pf(u, near.max(-0.18));
                draw_line(a.x, a.y, b.x, b.y, 1.5, alpha(col, 0.07 * l.grid * op));
                // A spark running down each line toward the paddle on every beat.
                let d = 1.0 - bp;
                let p0 = pf(u, (d + 0.05).min(1.0));
                let p1 = pf(u, (d - 0.05).max(-0.18));
                draw_line(p0.x, p0.y, p1.x, p1.y, 3.0, alpha(brighten(col, 0.4), 0.35 * l.grid * op * (1.0 - d)));
            }
        }
        g.additive(false);
    }

    /// The world layers, through the lane camera (call with it active).
    pub fn draw_lane_layers(&self, g: &Gfx, proj: &dyn Fn(Vec3) -> (Vec2, f32)) {
        self.draw_layers(g, ld::Space::World, Some(proj));
    }

    /// The screen layers and the lyrics, in the crisp UI layer, under the HUD.
    pub fn draw_overlay(&self, g: &Gfx) {
        self.draw_layers(g, ld::Space::Screen, None);
        self.draw_lyrics(g);
    }

    // ------------------------------------------------------------ layers

    fn text_of(&self, l: &ld::Layer) -> String {
        let mut s = l.text.replace("{title}", &self.title).replace("{artist}", &self.artist);
        if s.contains("{lyric}") {
            let line = self.line_now.map(|i| self.lines[i].words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
            s = s.replace("{lyric}", &line);
        }
        if s.contains("{word}") {
            let w = self.line_now.zip(self.word_now).map(|(li, wi)| self.lines[li].words[wi].text.clone()).unwrap_or_default();
            s = s.replace("{word}", &w);
        }
        s
    }

    fn draw_layers(&self, g: &Gfx, space: ld::Space, proj: Option<&dyn Fn(Vec3) -> (Vec2, f32)>) {
        let (vw, vh) = (g.vw, g.vh);
        let k = vh / UNITS;
        let c = vec2(vw / 2.0, vh / 2.0);
        let s0 = proj.map(|p| p(Vec3::ZERO).1).unwrap_or(1.0).max(1e-3);
        for l in &self.doc.layers {
            if l.space != space || !visible(l, self.t) {
                continue;
            }
            let opacity = clamp01(self.lf(l, "opacity"));
            if opacity <= 0.003 {
                continue;
            }
            let (x, y, z) = (self.lf(l, "x"), self.lf(l, "y"), self.lf(l, "z"));
            let (at, s) = match (space, proj) {
                (ld::Space::World, Some(p)) => {
                    if z < -1.5 {
                        continue; // behind the camera
                    }
                    let (at, sc) = p(vec3(x, y, z));
                    (at, k * sc / s0)
                }
                _ => {
                    // Screen / backdrop: z pushes a layer back (smaller, toward the centre).
                    let zf = (10.0 / (10.0 + z)).clamp(0.05, 8.0);
                    (c + vec2(x, y) * k * zf, k * zf)
                }
            };
            let xf = Xf { at, s, rot: self.lf(l, "rot").to_radians(), sx: self.lf(l, "sx"), sy: self.lf(l, "sy") };
            let base = self.lc(l, "color");
            let col = Color { a: base.a * opacity, ..base };
            let glow = self.lf(l, "glow").max(0.0);
            let add = l.blend == ld::Blend::Add;
            match l.kind {
                ld::LayerKind::Shape(shape) => {
                    let (w, h) = (self.lf(l, "w"), self.lf(l, "h"));
                    if glow > 0.0 {
                        halo(g, &xf, vec2(w, h) * 0.5, col, glow);
                    }
                    g.additive(add);
                    self.draw_shape(l, shape, &xf, w, h, col);
                }
                ld::LayerKind::Text => {
                    let text = self.text_of(l);
                    let size = self.lf(l, "size");
                    let f = font_by_name(&l.asset);
                    if glow > 0.0 {
                        let w = draw::measure(g, f, &text, size, self.lf(l, "tracking")).min(4000.0);
                        halo(g, &xf, vec2(w * 0.5, size * 0.5), col, glow);
                    }
                    g.additive(add);
                    text_block(g, f, &text, &xf, size, self.lf(l, "tracking"), col);
                }
                ld::LayerKind::Image => {
                    let Some(Some(tex)) = self.images.get(&l.asset) else { continue };
                    let w = self.lf(l, "w");
                    let h = if l.props.contains_key("h") { self.lf(l, "h") } else { w * tex.height() / tex.width().max(1.0) };
                    if glow > 0.0 {
                        halo(g, &xf, vec2(w, h) * 0.5, col, glow);
                    }
                    g.additive(add);
                    let size = vec2(w * xf.sx.abs(), h * xf.sy.abs()) * xf.s;
                    draw_texture_ex(
                        tex,
                        at.x - size.x / 2.0,
                        at.y - size.y / 2.0,
                        col,
                        DrawTextureParams { dest_size: Some(size), rotation: xf.rot, pivot: Some(at), flip_x: xf.sx < 0.0, flip_y: xf.sy < 0.0, ..Default::default() },
                    );
                }
                ld::LayerKind::Particles => {
                    let Some(em) = self.emitters.get(&l.id) else { continue };
                    // Particles keep where they were emitted (screen units); in the world they
                    // ride along with the emitter.
                    let (origin, ps) = if space == ld::Space::World { (at, s) } else { (c, k) };
                    let soft = add || glow > 0.0;
                    if soft {
                        g.additive(true);
                        for q in &em.parts {
                            let kq = q.age / q.life;
                            let a = col.a * clamp01(kq / 0.08) * (1.0 - kq).powf(1.4);
                            let r = q.size * ps * (1.0 - 0.4 * kq);
                            draw::glow_raw(g, origin + q.p * ps, r * (2.5 + glow), alpha(col, a * 0.55 * glow.max(0.6)));
                        }
                    }
                    g.additive(add);
                    let items: Vec<(Vec2, f32, Color)> = em
                        .parts
                        .iter()
                        .map(|q| {
                            let kq = q.age / q.life;
                            let a = col.a * clamp01(kq / 0.08) * (1.0 - kq).powf(1.4);
                            (origin + q.p * ps, q.size * ps * (1.0 - 0.4 * kq) * 0.5, alpha(col, a))
                        })
                        .collect();
                    draw::discs(&items, 10);
                }
                ld::LayerKind::Spectrum => {
                    let n = self.lf(l, "bars").round().clamp(1.0, 256.0) as usize;
                    let (gap, height, w) = (self.lf(l, "gap"), self.lf(l, "height"), self.lf(l, "w"));
                    let bw = ((w - gap * (n as f32 - 1.0)) / n as f32).max(0.5);
                    if glow > 0.0 {
                        halo(g, &xf, vec2(w * 0.5, height * 0.3), col, glow);
                    }
                    g.additive(add);
                    for i in 0..n {
                        let u = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
                        let v = self.band(u);
                        let x0 = -w / 2.0 + i as f32 * (bw + gap);
                        let hb = 2.0 + v * height;
                        draw::poly(&[xf.pt(x0, 0.0), xf.pt(x0 + bw, 0.0), xf.pt(x0 + bw, -hb), xf.pt(x0, -hb)], col);
                    }
                }
                ld::LayerKind::Lasers => {
                    let n = self.lf(l, "beams").round().clamp(1.0, 64.0) as usize;
                    let (spread, len, th) = (self.lf(l, "spread"), self.lf(l, "length"), self.lf(l, "thickness"));
                    g.additive(true);
                    for i in 0..n {
                        let off = if n > 1 { i as f32 / (n - 1) as f32 - 0.5 } else { 0.0 };
                        let a = (-90.0 + off * spread).to_radians();
                        let end = xf.pt(a.cos() * len, a.sin() * len);
                        let dir = (end - at).normalize_or_zero();
                        let nrm = vec2(-dir.y, dir.x) * th * xf.s * xf.sx.abs() * 0.5;
                        let wide = alpha(col, col.a * 0.12 * (1.0 + glow));
                        draw::quad([at - nrm * 5.0, at + nrm * 5.0, end + nrm * 9.0, end - nrm * 9.0], [wide, wide, alpha(col, 0.0), alpha(col, 0.0)]);
                        let core = alpha(brighten(col, 0.5), col.a * 0.85);
                        draw::quad([at - nrm, at + nrm, end + nrm * 0.6, end - nrm * 0.6], [core, core, alpha(core, 0.0), alpha(core, 0.0)]);
                    }
                    draw::glow_raw(g, at, (th * 10.0 + 40.0) * xf.s, alpha(col, col.a * 0.5 * (0.5 + glow)));
                }
            }
            g.additive(false);
        }
    }

    /// The live spectrum at `u` (0 = bass, 1 = treble), 0..1.
    fn band(&self, u: f32) -> f32 {
        let f = 1.0 + clamp01(u) * (BANDS as f32 - 3.0);
        let i = f.floor() as usize;
        let k = f - i as f32;
        let a = self.spectrum[i.min(BANDS - 1)];
        let b = self.spectrum[(i + 1).min(BANDS - 1)];
        clamp01(a + (b - a) * k)
    }

    fn draw_shape(&self, l: &ld::Layer, shape: ld::ShapeKind, xf: &Xf, w: f32, h: f32, col: Color) {
        let (hw, hh) = (w / 2.0, h / 2.0);
        let ellipse = |rx: f32, ry: f32, n: usize| -> Vec<Vec2> {
            (0..n)
                .map(|i| {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    xf.pt(a.cos() * rx, a.sin() * ry)
                })
                .collect()
        };
        match shape {
            ld::ShapeKind::Rect => draw::poly(&[xf.pt(-hw, -hh), xf.pt(hw, -hh), xf.pt(hw, hh), xf.pt(-hw, hh)], col),
            ld::ShapeKind::Ellipse => draw::poly(&ellipse(hw, hh, 56), col),
            ld::ShapeKind::Ring => {
                let th = self.lf(l, "thickness").max(0.0);
                let outer = ellipse(hw, hh, 64);
                let inner = ellipse((hw - th).max(0.0), (hh - th).max(0.0), 64);
                strip(&outer, &inner, col);
            }
            ld::ShapeKind::Polygon => {
                let n = self.lf(l, "sides").round().clamp(3.0, 64.0) as usize;
                let pts: Vec<Vec2> = (0..n)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2 + i as f32 / n as f32 * std::f32::consts::TAU;
                        xf.pt(a.cos() * hw, a.sin() * hh)
                    })
                    .collect();
                draw::poly(&pts, col);
            }
            ld::ShapeKind::Star => {
                let n = self.lf(l, "sides").round().clamp(3.0, 64.0) as usize;
                let inner = self.lf(l, "inner").clamp(0.01, 1.0);
                // A fan from the centre fills a star (it's star-shaped around it).
                let mut pts = vec![xf.at];
                for i in 0..=n * 2 {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 / (n * 2) as f32 * std::f32::consts::TAU;
                    let r = if i % 2 == 0 { 1.0 } else { inner };
                    pts.push(xf.pt(a.cos() * hw * r, a.sin() * hh * r));
                }
                draw::poly(&pts, col);
            }
            ld::ShapeKind::Line => {
                let th = self.lf(l, "thickness").max(0.5) / 2.0;
                draw::poly(&[xf.pt(-hw, -th), xf.pt(hw, -th), xf.pt(hw, th), xf.pt(-hw, th)], col);
            }
        }
    }

    // ------------------------------------------------------------ lyrics

    fn draw_lyrics(&self, g: &Gfx) {
        let st = &self.doc.lyrics;
        if st.mode == ld::LyricMode::Off {
            return;
        }
        let Some(li) = self.line_now else { return };
        let line = &self.lines[li];
        let t = self.t;
        let a = clamp01(((t - (line.t - 0.12)) / 0.15) as f32) * (1.0 - clamp01(((t - line.end - 0.25) / 0.35) as f32));
        if a <= 0.003 || line.words.is_empty() {
            return;
        }
        let (vw, vh) = (g.vw, g.vh);
        let k = vh / UNITS;
        let y = vh / 2.0 + st.y * k;
        let texts: Vec<String> = line.words.iter().map(|w| w.text.to_uppercase()).collect();
        let mut size = st.size.max(4.0) * k;
        let gap = |size: f32| size * 0.3;
        let width = |size: f32| texts.iter().map(|w| draw::measure(g, F::HeroB, w, size, 0.0)).sum::<f32>() + gap(size) * (texts.len() as f32 - 1.0);
        let total = width(size);
        if total > vw * 0.88 {
            size *= vw * 0.88 / total;
        }
        let total = width(size);
        let (color, hl) = (col4(st.color), col4(st.highlight));
        let mut x = vw / 2.0 - total / 2.0;
        let cur = self.word_now.filter(|_| st.mode == ld::LyricMode::Words);
        for (i, (w, text)) in line.words.iter().zip(texts.iter()).enumerate() {
            let ww = draw::measure(g, F::HeroB, text, size, 0.0);
            let cx = x + ww / 2.0;
            let (c, scale) = match cur {
                Some(ci) if i == ci => {
                    let kw = clamp01(((t - w.t) / 0.28) as f32);
                    let sung = clamp01(((t - w.e) / 0.25) as f32);
                    (mix(hl, color, sung), 1.0 + st.pop * 0.35 * (1.0 - kw).powi(2))
                }
                Some(ci) if i > ci => (Color { a: color.a * 0.4, ..color }, 1.0),
                None if st.mode == ld::LyricMode::Words && w.t > t => (Color { a: color.a * 0.4, ..color }, 1.0),
                _ => (color, 1.0),
            };
            if cur == Some(i) && st.pop > 0.0 {
                let kw = clamp01(((t - w.t) / 0.5) as f32);
                g.additive(true);
                draw::glow_ellipse_raw(g, vec2(cx, y), ww * 0.75 + size * 0.4, size * 0.9, alpha(hl, 0.35 * st.pop * (1.0 - kw * 0.6) * a));
                g.additive(false);
            }
            draw::text_t(g, F::HeroB, text, cx, y, size * scale, 0.0, alpha(c, c.a * a), Align::Center);
            x += ww + gap(size);
        }
    }

    // ------------------------------------------------------------ assets

    /// Load the pictures the layers show and rasterize text glyphs ahead of need, within
    /// `budget_ms` per frame.
    pub fn warm_step(&mut self, g: &Gfx, budget_ms: f32) {
        let start = std::time::Instant::now();
        let over = |s: &std::time::Instant| s.elapsed().as_secs_f32() * 1000.0 > budget_ms;
        if let Some(entry) = &self.entry {
            let want: Vec<String> = self.doc.layers.iter().filter(|l| l.kind == ld::LayerKind::Image && !l.asset.is_empty() && !self.images.contains_key(&l.asset)).map(|l| l.asset.clone()).collect();
            for name in want {
                let tex = entry.read(&name).and_then(|b| match image::load_from_memory(&b) {
                    Ok(img) => {
                        // Huge pictures are scaled to fit 4096 px (the GPU limit on old Macs).
                        let img = if img.width() > 4096 || img.height() > 4096 { img.thumbnail(4096, 4096) } else { img };
                        let rgba = img.to_rgba8();
                        let t = Texture2D::from_rgba8(rgba.width() as u16, rgba.height() as u16, rgba.as_raw());
                        t.set_filter(FilterMode::Linear);
                        Some(t)
                    }
                    Err(e) => {
                        elog!("[level] {name}: {e}");
                        None
                    }
                });
                self.images.insert(name, tex);
                if over(&start) {
                    return;
                }
            }
        }
        while let Some((f, chars, k)) = self.warm.pop() {
            font(g, f).populate_font_cache(&chars, LADDER[k] as u16);
            if over(&start) {
                return;
            }
        }
    }
}

// ---------------------------------------------------------------- drawing helpers

/// A soft additive halo behind a layer (half size `half` in layer units).
fn halo(g: &Gfx, xf: &Xf, half: Vec2, col: Color, amt: f32) {
    let r = vec2(half.x * xf.sx.abs(), half.y * xf.sy.abs()) * xf.s * (1.4 + 0.5 * amt) + Vec2::splat(18.0 * xf.s * amt);
    if r.x <= 0.0 || r.y <= 0.0 {
        return;
    }
    g.additive(true);
    draw_texture_ex(
        &g.tex_glow,
        xf.at.x - r.x,
        xf.at.y - r.y,
        alpha(col, col.a * (0.45 * amt).min(1.0)),
        DrawTextureParams { dest_size: Some(r * 2.0), rotation: xf.rot, pivot: Some(xf.at), ..Default::default() },
    );
    g.additive(false);
}

/// The band between two outlines with the same number of points (rings).
fn strip(outer: &[Vec2], inner: &[Vec2], col: Color) {
    let n = outer.len().min(inner.len());
    if n < 3 || col.a <= 0.003 {
        return;
    }
    let mut vertices = Vec::with_capacity(n * 2);
    for i in 0..n {
        vertices.push(Vertex::new(outer[i].x, outer[i].y, 0.0, 0.0, 0.0, col));
        vertices.push(Vertex::new(inner[i].x, inner[i].y, 0.0, 0.0, 0.0, col));
    }
    let mut indices = Vec::with_capacity(n * 6);
    for i in 0..n as u16 {
        let j = (i + 1) % n as u16;
        let (o0, i0, o1, i1) = (i * 2, i * 2 + 1, j * 2, j * 2 + 1);
        indices.extend_from_slice(&[o0, o1, i0, i0, o1, i1]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

/// Text centred on the layer anchor, rotated and scaled with it; `\n` starts a new line.
fn text_block(g: &Gfx, f: F, s: &str, xf: &Xf, size: f32, tracking: f32, col: Color) {
    if s.trim().is_empty() || col.a <= 0.003 || size <= 0.0 {
        return;
    }
    let fnt = font(g, f);
    // Virtual size of the glyphs and the raster size they come from.
    let px = size * xf.s * xf.sy.abs();
    if px < 0.5 {
        return;
    }
    let want = px * g.scale;
    let fs = LADDER.iter().copied().find(|c| *c >= want * 0.85).unwrap_or(LADDER[LADDER.len() - 1]);
    let sc = px / fs;
    let aspect = if xf.sy.abs() > 1e-4 { (xf.sx / xf.sy).abs() } else { 1.0 };
    let (sn, cs) = xf.rot.sin_cos();
    let lines: Vec<&str> = s.lines().collect();
    let lh = px * 1.12;
    for (j, line) in lines.iter().enumerate() {
        let n = line.chars().count();
        let adv: Vec<f32> = line.chars().map(|ch| measure_text(ch.encode_utf8(&mut [0u8; 4]), Some(fnt), fs as u16, sc).width * aspect).collect();
        let track = tracking * px * aspect;
        let total = if tracking == 0.0 { measure_text(line, Some(fnt), fs as u16, sc).width * aspect } else { adv.iter().sum::<f32>() + track * (n.saturating_sub(1)) as f32 };
        let oy = px * 0.36 + (j as f32 - (lines.len() as f32 - 1.0) / 2.0) * lh;
        let params = TextParams { font: Some(fnt), font_size: fs as u16, font_scale: sc, font_scale_aspect: aspect, rotation: xf.rot, color: col };
        let place = |lx: f32| xf.at + vec2(lx * cs - oy * sn, lx * sn + oy * cs);
        if tracking == 0.0 {
            let p = place(-total / 2.0);
            draw_text_ex(line, p.x, p.y, params);
            continue;
        }
        let mut lx = -total / 2.0;
        let mut buf = [0u8; 4];
        for (ch, w) in line.chars().zip(adv.iter()) {
            let p = place(lx);
            draw_text_ex(ch.encode_utf8(&mut buf), p.x, p.y, params.clone());
            lx += w + track;
        }
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SoundBuffer;
    use crate::show::{Part as ShowPart, Section};

    fn song() -> LoadedSong {
        LoadedSong { id: "t".into(), buffer: Arc::new(SoundBuffer { samples: Vec::new(), rate: 44100 }), analysis: Arc::new(Analysis::empty(120.0)) }
    }

    fn show() -> Show {
        Show {
            parts: vec![ShowPart { t: 0.0, end: 10.0, section: Section::Intro }, ShowPart { t: 10.0, end: 20.0, section: Section::Drop }, ShowPart { t: 20.0, end: 30.0, section: Section::Drop }],
            cues: Vec::new(),
            kicks: vec![(1.0, 1.0), (2.0, 0.5), (2.1, 1.0)],
            snares: vec![(1.5, 1.0)],
            flips: Vec::new(),
        }
    }

    fn trig(when: ld::When, then: ld::Action) -> ld::Trigger {
        ld::Trigger { when, then, from: None, until: None, difficulties: Vec::new() }
    }

    fn layer(doc: ld::LevelDoc, lines: Vec<LLine>) -> DataLayer {
        let mut d = DataLayer::blank(doc, 120.0, 0.0, lines);
        d.bind(&show(), &song().analysis, Difficulty::Hard);
        d
    }

    fn at(d: &mut DataLayer, t: f64) {
        let s = song();
        d.update(1.0 / 60.0, t, &s, &Show::default(), 0.5, 0.0);
    }

    fn flash(at: f64) -> ld::Trigger {
        trig(ld::When::Time(at), ld::Action::Fx { fx: "flash".into(), dur: 0.0 })
    }

    #[test]
    fn envelopes_rise_and_fall() {
        assert_eq!(env(-0.1, 0.0, 0.2), 0.0);
        assert_eq!(env(0.0, 0.0, 0.2), 1.0);
        assert!((env(0.1, 0.0, 0.2) - 0.25).abs() < 1e-6);
        assert_eq!(env(0.2, 0.0, 0.2), 0.0);
        // Attack: a ramp up, then the fall.
        assert!((env(0.05, 0.1, 0.2) - 0.5).abs() < 1e-6);
        assert!((env(0.1, 0.1, 0.2) - 1.0).abs() < 1e-6);
        // Overlapping hits: the strongest wins, never the sum.
        let ev = [(1.0, 1.0), (1.05, 0.3)];
        assert!((env_of(&ev, 1.05, 0.0, 0.5) - (0.9f32).powi(2)).abs() < 1e-5);
        assert_eq!(env_of(&ev, 0.99, 0.0, 0.5), 0.0);

        let mut doc = ld::LevelDoc::new();
        doc.modulators.push(ld::Modulator { id: "kick".into(), source: ld::Source::Kick, attack: 0.0, decay: 0.25 });
        doc.modulators.push(ld::Modulator { id: "beat".into(), source: ld::Source::BeatPhase, attack: 0.0, decay: 0.25 });
        doc.modulators.push(ld::Modulator { id: "lfo".into(), source: ld::Source::Lfo(4.0), attack: 0.0, decay: 0.25 });
        doc.modulators.push(ld::Modulator { id: "sec".into(), source: ld::Source::SectionProgress, attack: 0.0, decay: 0.25 });
        let mut d = layer(doc, Vec::new());
        at(&mut d, 1.0);
        assert!((d.modulator("kick") - 1.0).abs() < 1e-5);
        assert!((d.modulator("beat") - 0.0).abs() < 1e-5);
        at(&mut d, 1.125);
        assert!((d.modulator("kick") - 0.25).abs() < 1e-5);
        assert!((d.modulator("beat") - 0.25).abs() < 1e-5);
        at(&mut d, 1.6);
        assert_eq!(d.modulator("kick"), 0.0);
        // The weaker kick at 2.0 is overtaken by the full one at 2.1.
        at(&mut d, 2.1);
        assert!((d.modulator("kick") - 1.0).abs() < 1e-5);
        // LFO over 4 beats (2 s at 120 bpm): 0 on the downbeat, 1 halfway.
        at(&mut d, 3.0);
        assert!((d.modulator("lfo") - 1.0).abs() < 1e-4);
        at(&mut d, 15.0);
        assert!((d.modulator("sec") - 0.5).abs() < 1e-4);
        assert_eq!(d.modulator("nope"), 0.0);
    }

    #[test]
    fn triggers_fire_once_and_rearm_on_seek() {
        let mut doc = ld::LevelDoc::new();
        doc.triggers.push(flash(5.0));
        doc.triggers.push(trig(ld::When::Section("drop".into()), ld::Action::Fx { fx: "shockwave".into(), dur: 0.0 }));
        let mut only_easy = flash(5.0);
        only_easy.difficulties = vec!["easy".into()];
        doc.triggers.push(only_easy);
        let mut d = layer(doc, Vec::new());
        assert!(d.step(0.0).is_empty());
        assert!(d.step(4.99).is_empty());
        assert_eq!(d.step(5.01), vec![Fx::Flash]);
        assert!(d.step(5.02).is_empty());
        assert!(d.step(9.0).is_empty());
        assert_eq!(d.step(10.01), vec![Fx::Shockwave]);
        // The clock wobbling back a few milliseconds re-fires nothing.
        assert!(d.step(10.0).is_empty());
        assert!(d.step(10.02).is_empty());
        // Back before both: they fire again on the way past.
        assert!(d.step(4.0).is_empty());
        assert!(d.step(4.9).is_empty());
        assert_eq!(d.step(5.1), vec![Fx::Flash]);
        // A seek forward fires nothing it skipped (stale), only what it lands on.
        d.seek(19.0);
        assert!(d.step(19.5).is_empty());
        assert_eq!(d.step(20.05), vec![Fx::Shockwave]);
        // The drop's shockwave shows from the section start for its duration.
        assert_eq!(d.active_fx(20.2).len(), 1);
        assert!(d.active_fx(21.0).is_empty());
    }

    #[test]
    fn catches_misses_and_words() {
        let mut doc = ld::LevelDoc::new();
        doc.triggers.push(trig(ld::When::Catch, ld::Action::Fx { fx: "flash".into(), dur: 0.0 }));
        doc.triggers.push(trig(ld::When::Word("Love".into()), ld::Action::Fx { fx: "confetti".into(), dur: 0.0 }));
        doc.triggers.push(trig(ld::When::Miss, ld::Action::Pulse { target: "camera".into(), prop: "zoom".into(), delta: 0.2, dur: 0.5 }));
        doc.modulators.push(ld::Modulator { id: "catch".into(), source: ld::Source::Catch, attack: 0.0, decay: 0.5 });
        doc.modulators.push(ld::Modulator { id: "word".into(), source: ld::Source::Word, attack: 0.0, decay: 0.2 });
        let lines = parse_words(r#"[{"t":3.0,"e":3.4,"w":"my","l":0},{"t":3.5,"e":4.0,"w":"LOVE,","l":0}]"#);
        let mut d = layer(doc, lines);
        assert!(d.step(1.0).is_empty());
        d.on_hit(0.8);
        assert_eq!(d.step(1.1), vec![Fx::Flash]);
        at(&mut d, 1.1);
        assert!((d.modulator("catch") - 0.8).abs() < 1e-5);
        assert!(d.step(1.2).is_empty());
        assert_eq!(d.step(3.6), vec![Fx::Confetti]);
        at(&mut d, 3.6);
        assert_eq!(d.modulator("word"), 1.0);
        assert_eq!(d.text_of(&ld::Layer { text: "{word} / {lyric}".into(), ..Default::default() }), "LOVE, / my LOVE,");
        at(&mut d, 4.1);
        assert!((d.modulator("word") - 0.25).abs() < 1e-5);
        // A miss pulses the camera zoom: up and back down over half a second.
        d.on_miss();
        d.step(5.0);
        at(&mut d, 5.25);
        assert!((d.look.zoom - 1.2).abs() < 1e-4);
        at(&mut d, 5.6);
        assert!((d.look.zoom - 1.0).abs() < 1e-5);
        // Seeking back before the catch forgets it.
        d.seek(0.5);
        assert!(d.catches.is_empty() && d.misses.is_empty());
        assert_eq!(d.modulator("catch"), 0.0);
        assert!(d.trigs[0].occ.is_empty());
    }

    #[test]
    fn flips_kicks_and_bursts_follow_the_time() {
        let mut doc = ld::LevelDoc::new();
        doc.triggers.push(trig(ld::When::Time(10.0), ld::Action::Flip { dur: 2.0 }));
        doc.triggers.push(trig(ld::When::Time(20.0), ld::Action::Flip { dur: 0.5 }));
        doc.triggers.push(trig(ld::When::Kick, ld::Action::CameraKick { shake: 10.0, zoom: 0.1 }));
        doc.triggers.push(trig(ld::When::Snare, ld::Action::Burst { layer: "sparks".into(), count: 25 }));
        doc.layers.push(ld::Layer { id: "sparks".into(), kind: ld::LayerKind::Particles, ..Default::default() });
        doc.layers[0].props.insert("rate".into(), ld::Track::constant(ld::Value::F(0.0)));
        let mut d = layer(doc, Vec::new());
        // Scrubbing straight into the middle of a flip shows it upside down.
        d.seek(11.0);
        assert!((d.court_cam().flip + 1.0).abs() < 1e-4);
        d.seek(12.5);
        assert!((d.court_cam().flip - 1.0).abs() < 1e-4);
        d.seek(20.25);
        assert!((d.court_cam().flip + 1.0).abs() < 1e-3);
        d.seek(1.05);
        assert!(d.look.kick_zoom > 0.05 && d.look.kick_shake > 5.0);
        d.seek(1.7);
        assert_eq!(d.look.kick_zoom, 0.0);
        // The snare at 1.5 bursts the particle layer (once).
        d.seek(1.4);
        d.step(1.45);
        assert!(d.emitters.get("sparks").is_none_or(|e| e.parts.is_empty()));
        d.step(1.55);
        at(&mut d, 1.55);
        assert_eq!(d.emitters["sparks"].parts.len(), 25);
        d.step(1.6);
        at(&mut d, 1.6);
        assert_eq!(d.emitters["sparks"].parts.len(), 25);
    }

    #[test]
    fn the_showcase_level_plays() {
        // songs/rezadead-pretend/level.json shows off every kind of layer, in every space.
        let doc = ld::LevelDoc::parse(include_str!("../../songs/rezadead-pretend/level.json")).unwrap();
        for kind in [ld::LayerKind::Text, ld::LayerKind::Image, ld::LayerKind::Particles, ld::LayerKind::Spectrum, ld::LayerKind::Lasers] {
            assert!(doc.layers.iter().any(|l| l.kind == kind), "{kind:?}");
        }
        for s in [ld::ShapeKind::Rect, ld::ShapeKind::Ellipse, ld::ShapeKind::Ring, ld::ShapeKind::Polygon, ld::ShapeKind::Star, ld::ShapeKind::Line] {
            assert!(doc.layers.iter().any(|l| l.kind == ld::LayerKind::Shape(s)), "{s:?}");
        }
        for sp in [ld::Space::Screen, ld::Space::Backdrop, ld::Space::World] {
            assert!(doc.layers.iter().any(|l| l.space == sp));
        }
        // Every modulator and burst target it names exists.
        let ids: Vec<&str> = doc.modulators.iter().map(|m| m.id.as_str()).collect();
        let tracks = doc.layers.iter().flat_map(|l| l.props.values()).chain(doc.camera.values()).chain(doc.lane.values()).chain(doc.stage.values()).chain(doc.post.values());
        for tr in tracks {
            for m in &tr.mods {
                assert!(ids.contains(&m.id.as_str()), "{}", m.id);
            }
        }
        for t in &doc.triggers {
            if let ld::Action::Burst { layer, .. } | ld::Action::Pulse { target: layer, .. } = &t.then {
                assert!(doc.layer(layer).is_some() || ["camera", "lane", "stage", "post"].contains(&layer.as_str()), "{layer}");
            }
            if let ld::Action::Fx { fx, .. } = &t.then {
                assert!(parse_fx(fx).is_some(), "{fx}");
            }
        }
        let mut d = layer(doc, Vec::new());
        for t in [0.0, 1.0, 16.0, 17.3, 40.0, 75.0, 99.0] {
            d.step(t);
            at(&mut d, t);
        }
    }

    #[test]
    fn derived_drum_hits_and_names() {
        let mut v = vec![0.0f32; 100];
        v[10] = 0.9;
        v[11] = 0.8;
        v[12] = 1.2; // the same hit, its real peak
        v[50] = 0.7;
        v[52] = 0.2;
        let p = onset_peaks(&v, 100.0, 0.0, 0.55, 0.12);
        assert_eq!(p.len(), 2);
        assert!((p[0].0 - 0.12).abs() < 1e-9 && (p[1].0 - 0.5).abs() < 1e-9);
        assert_eq!(parse_fx("Lasers"), Some(Fx::Lasers));
        assert_eq!(parse_fx("nope"), None);
        assert!(font_by_name("display-3") == F::Disp(3) && font_by_name("") == F::Hero && font_by_name("UI_BOLD") == F::UiBold && font_by_name("Zen Dots") == F::Disp(21));
        let c = hue_shift(Color::new(1.0, 0.0, 0.0, 0.5), 1.0 / 3.0);
        assert!((c.g - 1.0).abs() < 1e-4 && c.r.abs() < 1e-4 && c.a == 0.5);
    }
}
