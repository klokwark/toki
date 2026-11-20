//! Charts (note maps), difficulties and the automatic chart generator.

use crate::analysis::Analysis;
use crate::util::{hash_str, hex, Rng};
use macroquad::prelude::Color;
use serde::{Deserialize, Serialize};

/// Paddle keyboard speed in field units per second (field spans -1..1).
pub const PADDLE_SPEED: f32 = 2.7;
pub const DASH_SPEED: f32 = 4.6;
/// Notes are placed within +-LIM.
pub const LIM: f32 = 0.86;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Easy,
    Normal,
    Hard,
    Expert,
    /// Showcase levels only (a song ships ultra.json): never generated, not in the Song
    /// Builder, scores stay on the device until the server knows it.
    Ultra,
}

impl Difficulty {
    /// The four standard difficulties (generated for every song, editable, online).
    pub const ALL: [Difficulty; 4] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard, Difficulty::Expert];
    /// Everything a song can have, ULTRA included.
    pub const WITH_ULTRA: [Difficulty; 5] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard, Difficulty::Expert, Difficulty::Ultra];

    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Easy => "EASY",
            Difficulty::Normal => "NORMAL",
            Difficulty::Hard => "HARD",
            Difficulty::Expert => "EXPERT",
            Difficulty::Ultra => "ULTRA",
        }
    }
    pub fn file(self) -> &'static str {
        match self {
            Difficulty::Easy => "easy.json",
            Difficulty::Normal => "normal.json",
            Difficulty::Hard => "hard.json",
            Difficulty::Expert => "expert.json",
            Difficulty::Ultra => "ultra.json",
        }
    }
    pub fn color(self) -> Color {
        match self {
            Difficulty::Easy => hex(0x3dffa8),
            Difficulty::Normal => hex(0x3dd8ff),
            Difficulty::Hard => hex(0xffa03d),
            Difficulty::Expert => hex(0xff3d8e),
            Difficulty::Ultra => hex(0xb46bff),
        }
    }
    /// Half paddle width in field units.
    pub fn paddle_half(self) -> f32 {
        match self {
            Difficulty::Easy => 0.30,
            Difficulty::Normal => 0.25,
            Difficulty::Hard => 0.215,
            Difficulty::Expert => 0.185,
            Difficulty::Ultra => 0.17,
        }
    }
    /// Seconds a ball travels from the far wall to the paddle (before the speed setting).
    pub fn approach(self) -> f64 {
        match self {
            Difficulty::Easy => 1.55,
            Difficulty::Normal => 1.32,
            Difficulty::Hard => 1.12,
            Difficulty::Expert => 0.96,
            Difficulty::Ultra => 0.86,
        }
    }
    pub fn drain(self) -> f32 {
        match self {
            Difficulty::Easy => 0.055,
            Difficulty::Normal => 0.075,
            Difficulty::Hard => 0.095,
            Difficulty::Expert => 0.115,
            Difficulty::Ultra => 0.13,
        }
    }
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn from_index(i: usize) -> Difficulty {
        Difficulty::WITH_ULTRA[i.min(4)]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    #[default]
    Tap,
    /// Catch + press SPACE on impact.
    Smash,
    /// Small droplet in a stream: just be under it.
    Chain,
    /// Dangerous ball: do NOT be under it.
    Spike,
    /// Lands, then rides the paddle line to `end_x` until `end_t`: stay under it.
    Slide,
    /// Tap whose flight swerves sideways.
    Curve,
    /// One white ball that splits on a beat mid-flight into 2-3 coloured balls
    /// (consecutive prism notes form one group); catch them in order.
    Prism,
    /// Super fast: waits far beyond the horizon, then streaks in. Big moments (drop starts).
    Comet,
    /// The stage goes dark when it spawns; its corona is the only light for the next few notes.
    Eclipse,
}

impl NoteKind {
    pub fn name(self) -> &'static str {
        match self {
            NoteKind::Tap => "tap",
            NoteKind::Smash => "smash",
            NoteKind::Chain => "chain",
            NoteKind::Spike => "spike",
            NoteKind::Slide => "slide",
            NoteKind::Curve => "curve",
            NoteKind::Prism => "prism",
            NoteKind::Comet => "comet",
            NoteKind::Eclipse => "eclipse",
        }
    }
    /// Notes the player must catch (everything except spikes).
    pub fn catchable(self) -> bool {
        self != NoteKind::Spike
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Note {
    /// Time in seconds when the ball reaches the paddle line.
    pub t: f64,
    /// Horizontal landing position, -1..1.
    pub x: f32,
    #[serde(default)]
    pub kind: NoteKind,
    /// Slide end time / position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_t: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_x: Option<f32>,
    // Flight controls (the Studio's Path / Speed tools). None = the game's own choice (seeded
    // per song). They shape the flight only: the landing time and spot never change.
    /// Launch point at the far wall, lane x -1..1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<f32>,
    /// Sideways swerve peaking mid-flight, lane units (-1.5..1.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<f32>,
    /// S-curve: out one way, back the other, lane units (-1.5..1.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swing: Option<f32>,
    /// Bounce off a side wall: -1 left, 1 right, 0 none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bank: Option<f32>,
    /// Lob height, world units (0..1.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<f32>,
    /// Flight speed multiplier (0.4..3): 2 = flies twice as fast, so it shows up later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
}

/// Ranges of the flight controls (the Studio's inspector, validation, clamping on load).
pub const FROM_RANGE: (f32, f32) = (-1.0, 1.0);
pub const CURVE_RANGE: (f32, f32) = (-1.5, 1.5);
/// `swing` has the same range as `curve`.
pub const SWING_RANGE: (f32, f32) = CURVE_RANGE;
pub const ARC_RANGE: (f32, f32) = (0.0, 1.5);
pub const SPEED_RANGE: (f32, f32) = (0.4, 3.0);

impl Note {
    pub fn new(t: f64, x: f32, kind: NoteKind) -> Note {
        Note { t, x, kind, ..Note::default() }
    }
    /// Seconds this ball is in the air, for the game's approach time.
    pub fn flight_time(&self, approach: f64) -> f64 {
        approach / self.speed.unwrap_or(1.0).clamp(SPEED_RANGE.0, SPEED_RANGE.1) as f64
    }
    /// Whether any flight control is set.
    pub fn has_flight(&self) -> bool {
        self.from.is_some() || self.curve.is_some() || self.swing.is_some() || self.bank.is_some() || self.arc.is_some() || self.speed.is_some()
    }
    /// Mirror the ball left / right: its landing, slide end and sideways flight controls.
    pub fn mirror(&mut self) {
        self.x = -self.x;
        for v in [&mut self.end_x, &mut self.from, &mut self.curve, &mut self.swing, &mut self.bank] {
            *v = v.map(|x| -x);
        }
    }
    /// Slide position at time `t` (eased).
    pub fn slide_x(&self, t: f64) -> f32 {
        match (self.end_t, self.end_x) {
            (Some(et), Some(ex)) if et > self.t => {
                let k = ((t - self.t) / (et - self.t)).clamp(0.0, 1.0) as f32;
                let k = k * k * (3.0 - 2.0 * k);
                self.x + (ex - self.x) * k
            }
            _ => self.x,
        }
    }
    pub fn end(&self) -> f64 {
        self.end_t.unwrap_or(self.t)
    }
}

/// On-screen coaching text (tutorial charts).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Caption {
    pub t: f64,
    pub d: f64,
    pub title: String,
    #[serde(default)]
    pub sub: String,
    /// What to spotlight while explaining: paddle, rings, smash, slides, chains, drive.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub focus: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Chart {
    pub difficulty: Difficulty,
    #[serde(default)]
    pub level: u8,
    /// True while the chart is untouched auto-generated output.
    #[serde(default)]
    pub auto: bool,
    pub notes: Vec<Note>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captions: Vec<Caption>,
    /// Optional early end (tutorial): the song fades out here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    /// Designer credit shown in song select.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
}

impl Chart {
    pub fn sort(&mut self) {
        self.notes.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    }

    pub fn load(path: &std::path::Path) -> Option<Chart> {
        Chart::parse(&std::fs::read_to_string(path).ok()?)
    }

    pub fn parse(s: &str) -> Option<Chart> {
        let mut c: Chart = serde_json::from_str(s).ok()?;
        c.sort();
        Some(c)
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        // Compact but readable: one note per line.
        let mut s = String::new();
        s.push_str("{\n");
        s.push_str(&format!("  \"difficulty\": \"{}\",\n", self.difficulty.name().to_lowercase()));
        s.push_str(&format!("  \"level\": {},\n", self.level));
        s.push_str(&format!("  \"auto\": {},\n", self.auto));
        if !self.author.is_empty() {
            s.push_str(&format!("  \"author\": {},\n", serde_json::to_string(&self.author).unwrap()));
        }
        if let Some(e) = self.end {
            s.push_str(&format!("  \"end\": {:.3},\n", e));
        }
        if !self.captions.is_empty() {
            s.push_str(&format!("  \"captions\": {},\n", serde_json::to_string(&self.captions).unwrap()));
        }
        s.push_str("  \"notes\": [\n");
        for (i, n) in self.notes.iter().enumerate() {
            let mut extra = match (n.end_t, n.end_x) {
                (Some(et), Some(ex)) => format!(", \"end_t\": {:.4}, \"end_x\": {:.3}", et, ex),
                _ => String::new(),
            };
            // The flight controls (only the ones set).
            for (key, v) in [("from", n.from), ("curve", n.curve), ("swing", n.swing), ("bank", n.bank), ("arc", n.arc), ("speed", n.speed)] {
                if let Some(v) = v {
                    extra.push_str(&format!(", \"{key}\": {v:.3}"));
                }
            }
            s.push_str(&format!(
                "    {{\"t\": {:.4}, \"x\": {:.3}, \"kind\": \"{}\"{}}}{}\n",
                n.t,
                n.x,
                n.kind.name(),
                extra,
                if i + 1 < self.notes.len() { "," } else { "" }
            ));
        }
        s.push_str("  ]\n}\n");
        std::fs::write(path, s).map_err(|e| e.to_string())
    }

    /// Stable fingerprint so scores reset when a chart is edited.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 1469598103934665603;
        for n in &self.notes {
            let v = ((n.t * 1000.0) as i64 as u64) ^ (((n.x * 1000.0) as i32 as u64) << 32) ^ (n.kind as u64) << 60;
            h ^= v;
            h = h.wrapping_mul(1099511628211);
            // Flight controls change how the level plays (a faster ball is a harder read): they
            // count, but only when set, so charts without them keep their old fingerprint.
            for (tag, f) in [(1u64, n.from), (2, n.curve), (3, n.swing), (4, n.bank), (5, n.arc), (6, n.speed)] {
                if let Some(f) = f {
                    h ^= (tag << 56) ^ ((f * 1000.0).round() as i32 as u32 as u64);
                    h = h.wrapping_mul(1099511628211);
                }
            }
        }
        h
    }

    /// Difficulty rating 1..15 from density, movement and smash share.
    pub fn compute_level(&mut self) {
        self.level = rate_notes(&self.notes, self.difficulty);
    }
}

pub fn rate_notes(notes: &[Note], d: Difficulty) -> u8 {
    if notes.len() < 2 {
        return 1;
    }
    let first = notes[0].t;
    let last = notes[notes.len() - 1].t;
    // Notes-per-second in sliding 4s windows -> 85th percentile.
    let mut dens = Vec::new();
    let mut j = 0;
    let mut t = first;
    while t < last {
        while j < notes.len() && notes[j].t < t {
            j += 1;
        }
        let mut k = j;
        while k < notes.len() && notes[k].t < t + 4.0 {
            k += 1;
        }
        dens.push((k - j) as f32 / 4.0);
        t += 1.0;
    }
    if dens.is_empty() {
        // Every ball at the same moment: one window holds them all.
        dens.push(notes.len() as f32 / 4.0);
    }
    dens.sort_by(|a, b| a.total_cmp(b));
    let d85 = dens[((dens.len() - 1) as f32 * 0.85) as usize];
    let mut speeds: Vec<f32> = notes
        .windows(2)
        .map(|w| {
            let dt = (w[1].t - w[0].t).max(0.05) as f32;
            ((w[1].x - w[0].x).abs() - d.paddle_half() * 0.6).max(0.0) / dt
        })
        .collect();
    speeds.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let s85 = speeds[((speeds.len() - 1) as f32 * 0.85) as usize];
    let smash = notes.iter().filter(|n| matches!(n.kind, NoteKind::Smash | NoteKind::Comet | NoteKind::Prism)).count() as f32 / notes.len() as f32;
    let width_bonus = (0.30 - d.paddle_half()) * 12.0;
    let r = d85 * 1.55 + s85 * 0.9 + smash * 6.0 + width_bonus + (1.6 - d.approach() as f32) * 2.0;
    r.round().clamp(1.0, 15.0) as u8
}

// ====================================================================== flights

/// The court's side rails (lane x): banked balls bounce off them.
pub const RAIL: f32 = 1.08;

/// How one ball flies from the far wall to the paddle line: what the game draws and the Studio
/// shows. Made by [`flights`]; positions along it by [`flight_pos`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    /// Launch point at the far wall (lane x).
    pub x_far: f32,
    /// -1 / 1: bounces off the left / right rail on the way; 0: no bounce.
    pub bank: f32,
    /// Sideways swerve peaking mid-flight (lane units).
    pub curve: f32,
    /// S-curve: out one way in the first half, back the other way in the second (lane units).
    pub swing: f32,
    /// Lob height at mid-flight (world units, above the ball's radius). Comets: the height
    /// they hover at beyond the horizon.
    pub arc: f32,
    /// Seconds in the air ([`Note::flight_time`]).
    pub time: f64,
}

/// The lob of a ball kind when its chart doesn't set one.
pub fn default_arc(kind: NoteKind) -> f32 {
    match kind {
        NoteKind::Smash => 0.42,
        NoteKind::Chain => 0.12,
        NoteKind::Spike | NoteKind::Prism => 0.3,
        NoteKind::Comet => 0.9,
        _ => 0.26,
    }
}

/// Every ball's flight, in chart order (pass the notes already mirrored when the MIRROR mod is
/// on). Balls without flight controls get the game's own seeded choices: a launch point near
/// their landing spot, a bounce off a rail now and then on HARD / EXPERT, and a swerve for
/// curves. The choices are drawn for every ball in order, so one ball's controls never change
/// another's flight. Prisms fly as a group (the game splits them; only `from` on a group's first
/// ball, `arc` and `speed` apply); comets streak in from beyond the horizon (`from`, `arc` as
/// their hover height and `speed` apply).
pub fn flights(song_id: &str, diff: Difficulty, notes: &[Note], approach: f64) -> Vec<Flight> {
    let mut rng = Rng::new(hash_str(song_id) ^ diff as u64);
    let bank_ok = matches!(diff, Difficulty::Hard | Difficulty::Expert);
    let side = |v: f32| if v > 0.5 { 1.0 } else if v < -0.5 { -1.0 } else { 0.0 };
    notes
        .iter()
        .map(|n| {
            let x_far = (n.x * 0.35 + rng.range(-0.55, 0.55)).clamp(-0.85, 0.85);
            let bank = if bank_ok && n.kind == NoteKind::Tap && n.x.abs() > 0.25 && rng.chance(0.2) { n.x.signum() } else { 0.0 };
            let curve = if n.kind == NoteKind::Curve { rng.range(0.45, 0.75) * if n.x > 0.0 { -1.0 } else { 1.0 } } else { 0.0 };
            // Prisms and comets have flights of their own: no bounce or swerve.
            let shaped = !matches!(n.kind, NoteKind::Prism | NoteKind::Comet);
            let pick = |set: Option<f32>, (lo, hi): (f32, f32), auto: f32| if shaped { set.map(|v| v.clamp(lo, hi)).unwrap_or(auto) } else { 0.0 };
            Flight {
                x_far: n.from.map(|v| v.clamp(FROM_RANGE.0, FROM_RANGE.1)).unwrap_or(x_far),
                bank: if shaped { n.bank.map(side).unwrap_or(bank) } else { 0.0 },
                curve: pick(n.curve, CURVE_RANGE, curve),
                swing: pick(n.swing, SWING_RANGE, 0.0),
                arc: n.arc.map(|v| v.clamp(ARC_RANGE.0, ARC_RANGE.1)).unwrap_or_else(|| default_arc(n.kind)),
                time: n.flight_time(approach),
            }
        })
        .collect()
}

/// Where a ball is at progress `p` of its flight (0 = far wall, 1 = paddle line, a little past 1
/// after it): (lane x, height above its radius). At `p` = 1 it is always (`n.x`, 0). Prisms are
/// shown as one straight lob here (the game splits the group mid-flight); comets with their
/// streak (they wait far beyond the horizon, then strike: `p` is their share of the flight time).
pub fn flight_pos(n: &Note, f: &Flight, p: f32) -> (f32, f32) {
    let pi = std::f32::consts::PI;
    if n.kind == NoteKind::Comet {
        let k = p.clamp(0.0, 1.0).powi(3);
        return (lerp_f(f.x_far, n.x, k), f.arc * (1.0 - k));
    }
    let q = p.min(1.0);
    let mut u = if f.bank != 0.0 {
        // Aim at the landing spot's mirror image behind the rail: the bounce brings it back.
        let target = f.bank * 2.0 * RAIL - n.x;
        let lin = lerp_f(f.x_far, target, p);
        if lin.abs() > RAIL {
            lin.signum() * 2.0 * RAIL - lin
        } else {
            lin
        }
    } else {
        lerp_f(f.x_far, n.x, p)
    };
    u += f.curve * (pi * q).sin();
    u += f.swing * (2.0 * pi * q).sin();
    (u, f.arc * (pi * q).sin().max(0.0))
}

// ====================================================================== generator

struct GenParams {
    min_gap: f64,
    dens_lo: f32,
    dens_hi: f32,
    max_level: u8,
    req: [f32; 4],
    smash_bars: usize,
    move_factor: f32,
}

fn params(d: Difficulty) -> GenParams {
    match d {
        // ULTRA is never generated (hand-made only); if asked, it charts like EXPERT.
        Difficulty::Ultra => params(Difficulty::Expert),
        Difficulty::Easy => GenParams {
            min_gap: 0.40,
            dens_lo: 0.55,
            dens_hi: 1.45,
            max_level: 2,
            req: [0.0, 0.0, 0.6, 9.0],
            smash_bars: 0,
            move_factor: 0.42,
        },
        Difficulty::Normal => GenParams {
            min_gap: 0.22,
            dens_lo: 1.0,
            dens_hi: 2.5,
            max_level: 2,
            req: [0.0, 0.0, 0.35, 9.0],
            smash_bars: 8,
            move_factor: 0.58,
        },
        Difficulty::Hard => GenParams {
            min_gap: 0.145,
            dens_lo: 1.5,
            dens_hi: 3.9,
            max_level: 3,
            req: [0.0, 0.0, 0.2, 0.6],
            smash_bars: 4,
            move_factor: 0.74,
        },
        Difficulty::Expert => GenParams {
            min_gap: 0.1,
            dens_lo: 2.2,
            dens_hi: 5.6,
            max_level: 3,
            req: [0.0, 0.0, 0.1, 0.32],
            smash_bars: 2,
            move_factor: 0.9,
        },
    }
}

#[derive(Clone, Copy)]
enum Pattern {
    Walk,
    Sweep,
    ZigZag,
    Jump,
    Stair,
    Hold,
}

/// Generate a chart from the analysis. Deterministic per (song id, difficulty).
pub fn generate(a: &Analysis, bpm: f64, offset: f64, d: Difficulty, song_id: &str) -> Chart {
    let p = params(d);
    let mut rng = Rng::new(hash_str(song_id) ^ (d as u64 + 1).wrapping_mul(0x51_7cc1_b727_220a));
    let beat = 60.0 / bpm.max(30.0);
    let step = beat / 4.0;
    let start_t = 1.2;
    let end_t = a.duration - 0.4;
    let bar_len = beat * 4.0;

    // Bars indexed from the first downbeat at/before start.
    let first_bar = ((start_t - offset) / bar_len).floor() as i64;
    let last_bar = ((end_t - offset) / bar_len).ceil() as i64;

    let mut picked: Vec<(f64, u8, f32)> = Vec::new(); // (time, level, strength)
    let level_bonus = [0.6f32, 0.35, 0.12, 0.0];

    for bar in first_bar..=last_bar {
        let bar_t = offset + bar as f64 * bar_len;
        let inten = a.intensity_mean(bar_t, bar_t + bar_len);
        let mut target = (p.dens_lo + (p.dens_hi - p.dens_lo) * inten) * bar_len as f32;
        let bar_onset = a.onset_max(bar_t + bar_len * 0.5, bar_len * 0.5);
        if inten < 0.08 && bar_onset < 0.35 {
            target = target.min(1.0);
        }
        if inten < 0.03 && bar_onset < 0.15 {
            continue;
        }
        let target = (target + rng.range(-0.4, 0.4)).round().max(0.0) as usize;

        let mut cands: Vec<(f32, f64, u8, f32)> = Vec::new();
        for s in 0..16 {
            let t = bar_t + s as f64 * step;
            if t < start_t || t > end_t {
                continue;
            }
            let level: u8 = if s == 0 {
                0
            } else if s % 4 == 0 {
                1
            } else if s % 2 == 0 {
                2
            } else {
                3
            };
            if level > p.max_level {
                continue;
            }
            let strength = a.onset_max(t, 0.035).max(a.mid_max(t, 0.03) * 0.85);
            if strength < p.req[level as usize] {
                continue;
            }
            let lowk = if level <= 1 { a.low_max(t, 0.035) * 0.3 } else { 0.0 };
            let score = strength + level_bonus[level as usize] + lowk + rng.range(0.0, 0.05);
            cands.push((score, t, level, strength));
        }
        cands.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut chosen = 0;
        for (_, t, level, strength) in cands {
            if chosen >= target {
                break;
            }
            if picked.iter().rev().take(24).any(|(pt, _, _)| (pt - t).abs() < p.min_gap - 1e-6) {
                continue;
            }
            picked.push((t, level, strength));
            chosen += 1;
        }
    }
    picked.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());

    let mut notes: Vec<Note> = picked.iter().map(|(t, _, _)| Note::new(*t, 0.0, NoteKind::Tap)).collect();

    // ---- smash notes: drops + periodic accents in intense parts.
    let mut last_smash_bar: i64 = -1000;
    for i in 0..notes.len() {
        let (t, level, strength) = picked[i];
        if level > 1 {
            continue;
        }
        let bar = ((t - offset) / bar_len).floor() as i64;
        let now_i = a.intensity_mean(t, t + bar_len);
        let before_i = a.intensity_mean(t - bar_len * 2.0, t - bar_len * 0.25);
        let is_drop = level == 0 && now_i > 0.62 && now_i - before_i > 0.28;
        let gap_before = if i > 0 { t - notes[i - 1].t } else { 9.0 };
        let mut make = false;
        if is_drop && bar - last_smash_bar >= 2 {
            make = true;
        } else if p.smash_bars > 0
            && now_i > 0.62
            && strength > 0.75
            && bar - last_smash_bar >= p.smash_bars as i64
            && gap_before >= p.min_gap.max(0.2)
        {
            make = true;
        }
        if make {
            notes[i].kind = NoteKind::Smash;
            last_smash_bar = bar;
        }
    }

    place_positions(&mut notes, &p, d.paddle_half(), &mut rng, beat, offset);
    follow_melody(&mut notes, a, &p, d.paddle_half());
    add_variety(&mut notes, a, &p, d, &mut rng, beat, offset);

    let mut c = Chart { difficulty: d, level: 1, auto: true, notes, captions: Vec::new(), end: None, author: String::new() };
    c.compute_level();
    c
}

fn place_positions(notes: &mut [Note], p: &GenParams, half_w: f32, rng: &mut Rng, beat: f64, offset: f64) {
    if notes.is_empty() {
        return;
    }
    let vmax = PADDLE_SPEED * p.move_factor;
    let slack = half_w * 0.7;
    let bar_len = beat * 4.0;

    let mut x = rng.range(-0.25, 0.25);
    let mut dir = rng.sign();
    let mut pattern = Pattern::Walk;
    let mut left = 0;
    let mut zz_side = 1.0f32;
    let mut zz_amp = 0.4f32;
    let mut zz_center = 0.0f32;

    // Bar rhythm memory for mirrored repeats: (bar index, signature, positions)
    let mut memory: Vec<(i64, Vec<i32>, Vec<f32>)> = Vec::new();

    let mut i = 0;
    while i < notes.len() {
        // Group of notes in this bar.
        let bar = ((notes[i].t - offset) / bar_len).floor() as i64;
        let mut j = i;
        while j < notes.len() && ((notes[j].t - offset) / bar_len).floor() as i64 == bar {
            j += 1;
        }
        let bar_t = offset + bar as f64 * bar_len;
        let sig: Vec<i32> = notes[i..j]
            .iter()
            .map(|n| ((n.t - bar_t) / (beat / 4.0)).round() as i32 * 2 + (n.kind == NoteKind::Smash) as i32)
            .collect();

        // Try repeating an earlier bar with the same rhythm, mirrored.
        let mut done = false;
        if sig.len() >= 2 && rng.chance(0.65) {
            if let Some((_, _, pos)) = memory.iter().rev().take(2).find(|(_, s, _)| *s == sig) {
                let mirrored: Vec<f32> = if rng.chance(0.7) { pos.iter().map(|v| -v).collect() } else { pos.clone() };
                let dt0 = if i > 0 { (notes[i].t - notes[i - 1].t) as f32 } else { 9.0 };
                if (mirrored[0] - x).abs() <= vmax * dt0 + slack {
                    for (k, n) in notes[i..j].iter_mut().enumerate() {
                        n.x = mirrored[k];
                    }
                    x = mirrored[mirrored.len() - 1];
                    if mirrored.len() >= 2 {
                        let d = mirrored[mirrored.len() - 1] - mirrored[mirrored.len() - 2];
                        if d.abs() > 0.01 {
                            dir = d.signum();
                        }
                    }
                    done = true;
                }
            }
        }

        if !done {
            for k in i..j {
                let dt = if k == 0 { 9.0 } else { (notes[k].t - notes[k - 1].t) as f32 };
                let reach = (vmax * dt + slack).min(2.0 * LIM);
                let fast = (dt as f64) < beat * 0.3;
                if left == 0 {
                    pattern = if fast {
                        if rng.chance(0.6) {
                            Pattern::Stair
                        } else {
                            Pattern::Hold
                        }
                    } else {
                        match rng.index(10) {
                            0..=2 => Pattern::Walk,
                            3..=4 => Pattern::Sweep,
                            5..=7 => Pattern::ZigZag,
                            _ => Pattern::Jump,
                        }
                    };
                    left = 3 + rng.index(5);
                    zz_center = (x * 0.5).clamp(-0.4, 0.4);
                    zz_amp = rng.range(0.25, 0.6);
                }
                let mut desired = match pattern {
                    Pattern::Walk => x + dir * rng.range(0.25, 0.6) * reach.min(1.2),
                    Pattern::Sweep => x + dir * rng.range(0.16, 0.3),
                    Pattern::ZigZag => {
                        zz_side = -zz_side;
                        zz_center + zz_side * zz_amp
                    }
                    Pattern::Jump => {
                        let s = if x.abs() < 0.05 { rng.sign() } else { -x.signum() };
                        s * rng.range(0.5, 0.82)
                    }
                    Pattern::Stair => x + dir * rng.range(0.07, 0.15),
                    Pattern::Hold => x + rng.range(-0.06, 0.06),
                };
                if notes[k].kind == NoteKind::Smash {
                    // Smashes like a big cross-court move when there is time for it.
                    desired = if reach > 1.1 {
                        if x > 0.0 {
                            -rng.range(0.45, 0.7)
                        } else {
                            rng.range(0.45, 0.7)
                        }
                    } else {
                        x + dir * reach * 0.85
                    };
                }
                // Bounce off the edges.
                if desired > LIM {
                    desired = 2.0 * LIM - desired;
                    dir = -1.0;
                }
                if desired < -LIM {
                    desired = -2.0 * LIM - desired;
                    dir = 1.0;
                }
                let mut nx = desired.clamp(x - reach, x + reach).clamp(-LIM, LIM);
                // Keep slow sections moving.
                if dt as f64 > beat * 0.45 && (nx - x).abs() < 0.14 {
                    nx = (x + dir * 0.22).clamp(-LIM, LIM);
                    if (nx - x).abs() < 0.1 {
                        dir = -dir;
                        nx = (x + dir * 0.22).clamp(-LIM, LIM);
                    }
                }
                if matches!(pattern, Pattern::Walk | Pattern::Sweep | Pattern::Stair) && (nx - x).abs() > 0.01 {
                    dir = (nx - x).signum();
                }
                notes[k].x = nx;
                x = nx;
                left = left.saturating_sub(1);
            }
        }
        memory.push((bar, sig, notes[i..j].iter().map(|n| n.x).collect()));
        if memory.len() > 4 {
            memory.remove(0);
        }
        i = j;
    }
}

/// Pull note positions toward the melody's pitch contour (higher = right),
/// keeping every move reachable.
fn follow_melody(notes: &mut [Note], a: &Analysis, p: &GenParams, half_w: f32) {
    if a.pitch.is_empty() || notes.is_empty() {
        return;
    }
    let vmax = PADDLE_SPEED * p.move_factor;
    let slack = half_w * 0.7;
    let mut prev_x = notes[0].x;
    for i in 0..notes.len() {
        let target = (a.pitch_at(notes[i].t) - 0.5) * 1.5;
        let w = 0.45 * a.mid_level_at(notes[i].t).max(0.3);
        let mut x = lerp_f(notes[i].x, target, w).clamp(-LIM, LIM);
        if i > 0 {
            let dt = (notes[i].t - notes[i - 1].t) as f32;
            let reach = vmax * dt + slack;
            x = x.clamp(prev_x - reach, prev_x + reach);
        }
        notes[i].x = x;
        prev_x = x;
    }
}

fn lerp_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Turn the music's other layers into note variety: hat runs -> chains,
/// held vocals/pads -> slides, melodic accents -> curves, drops -> spikes.
fn add_variety(notes: &mut Vec<Note>, a: &Analysis, p: &GenParams, d: Difficulty, rng: &mut Rng, beat: f64, offset: f64) {
    if notes.len() < 4 || a.high.is_empty() {
        return;
    }
    let half = d.paddle_half();
    let vmax = PADDLE_SPEED * p.move_factor;
    let s16 = beat / 4.0;

    // ---- Slides: a long gap with sustained mid-band sound and few attacks.
    if d != Difficulty::Easy {
        let mut last_slide = -100.0;
        for i in 0..notes.len() - 1 {
            if notes[i].kind != NoteKind::Tap {
                continue;
            }
            let (t0, t1) = (notes[i].t, notes[i + 1].t);
            let gap = t1 - t0;
            if gap < beat * 0.95 || t0 - last_slide < beat * 6.0 {
                continue;
            }
            let held = a.mid_level_at(t0 + gap * 0.5) > 0.32 && a.onset_mean(t0 + 0.05, t1 - 0.05) < 0.5;
            if !held {
                continue;
            }
            let end_t = t1 - (beat * 0.5).max(0.18);
            if end_t - t0 < beat * 0.6 {
                continue;
            }
            let target = (a.pitch_at(end_t) - 0.5) * 1.6;
            let reach = vmax * 0.6 * (end_t - t0) as f32;
            let mut ex = target.clamp(notes[i].x - reach, notes[i].x + reach).clamp(-LIM, LIM);
            if (ex - notes[i].x).abs() < 0.3 {
                ex = (notes[i].x + if notes[i].x > 0.0 { -0.5 } else { 0.5 }).clamp(-LIM, LIM);
            }
            // The next note must be reachable from the slide's end.
            let after = (vmax * (t1 - end_t) as f32 + half * 0.7) >= (notes[i + 1].x - ex).abs();
            if !after {
                continue;
            }
            notes[i].kind = NoteKind::Slide;
            notes[i].end_t = Some(end_t);
            notes[i].end_x = Some(ex);
            last_slide = t0;
        }
    }

    // ---- Chains: hi-hat runs in gaps of busy sections.
    if matches!(d, Difficulty::Hard | Difficulty::Expert | Difficulty::Normal) {
        let step = if d == Difficulty::Normal { s16 * 2.0 } else { s16 };
        let mut added = Vec::new();
        for i in 0..notes.len() - 1 {
            if notes[i].kind == NoteKind::Slide {
                continue;
            }
            let (t0, t1) = (notes[i].t, notes[i + 1].t);
            if t1 - t0 < step * 2.5 || t1 - t0 > beat * 2.0 || a.intensity_at(t0) < 0.5 {
                continue;
            }
            let mut slots = Vec::new();
            let mut t = t0 + step;
            while t < t1 - step * 0.6 {
                slots.push(t);
                t += step;
            }
            let hats = slots.iter().filter(|t| a.high_max(**t, 0.025) > 0.45).count();
            if hats + 1 < slots.len() || slots.len() < 2 {
                continue;
            }
            let (x0, x1) = (notes[i].x, notes[i + 1].x);
            let bow = rng.range(-0.25, 0.25);
            for (k, t) in slots.iter().enumerate() {
                let f = (k + 1) as f32 / (slots.len() + 1) as f32;
                let x = (x0 + (x1 - x0) * f + bow * (std::f32::consts::PI * f).sin()).clamp(-LIM, LIM);
                added.push(Note::new(*t, x, NoteKind::Chain));
            }
        }
        notes.extend(added);
        notes.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap());
    }

    // ---- Curves: melodic accents on taps with room to breathe.
    if d != Difficulty::Easy {
        for i in 1..notes.len() {
            if notes[i].kind == NoteKind::Tap && notes[i].t - notes[i - 1].t >= beat * 0.5 && a.mid_max(notes[i].t, 0.03) > 0.7 && rng.chance(0.35) {
                notes[i].kind = NoteKind::Curve;
            }
        }
    }

    // ---- Spikes: in drops, away from where the paddle needs to be.
    if matches!(d, Difficulty::Hard | Difficulty::Expert) {
        let bar = beat * 4.0;
        let every = if d == Difficulty::Expert { 4.0 } else { 8.0 };
        let mut last = -100.0;
        let mut spikes = Vec::new();
        for i in 0..notes.len().saturating_sub(1) {
            let t = notes[i].t + beat * 0.5;
            if t - last < bar * every || a.intensity_at(t) < 0.7 {
                continue;
            }
            let (pa, pb) = (&notes[i], &notes[i + 1]);
            if pb.t - pa.t < beat * 0.9 || pa.kind == NoteKind::Slide {
                continue;
            }
            let k = ((t - pa.t) / (pb.t - pa.t)) as f32;
            let path = pa.x + (pb.x - pa.x) * k;
            let x = if path > 0.0 { -0.7 } else { 0.7 };
            if (x - path).abs() < half * 2.6 {
                continue;
            }
            spikes.push(Note::new(t, x, NoteKind::Spike));
            last = t;
        }
        notes.extend(spikes);
        notes.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap());
    }

    add_moments(notes, a, d, rng, beat, offset, vmax, half);
}

/// Structure-driven "moment" balls: comets on drop downbeats, an eclipse late in
/// each breakdown (darkness before the drop), prisms on melodic runs.
#[allow(clippy::too_many_arguments)]
fn add_moments(notes: &mut [Note], a: &Analysis, d: Difficulty, rng: &mut Rng, beat: f64, offset: f64, vmax: f32, half: f32) {
    use crate::show::Section;
    let show = crate::show::auto(a, 60.0 / beat, offset);
    let plain = |k: NoteKind| matches!(k, NoteKind::Tap | NoteKind::Curve | NoteKind::Smash);

    // Comets: the note closest to each drop's first downbeat.
    for part in show.parts.iter().filter(|p| p.section == Section::Drop) {
        let best = notes
            .iter()
            .enumerate()
            .filter(|(_, n)| plain(n.kind) && (n.t - part.t).abs() < beat * 0.75)
            .min_by(|x, y| (x.1.t - part.t).abs().partial_cmp(&(y.1.t - part.t).abs()).unwrap())
            .map(|(i, _)| i);
        if let Some(i) = best {
            notes[i].kind = NoteKind::Comet;
        }
    }

    if d == Difficulty::Easy {
        return;
    }

    // Eclipse: ~2 bars before the end of a breakdown that leads into a build or drop.
    for (pi, part) in show.parts.iter().enumerate() {
        if part.section != Section::Break || part.end - part.t < beat * 12.0 {
            continue;
        }
        let next_big = show.parts.get(pi + 1).map(|p| matches!(p.section, Section::Build | Section::Drop)).unwrap_or(false);
        if !next_big {
            continue;
        }
        let target = part.end - beat * 8.0;
        let best = notes
            .iter()
            .enumerate()
            .filter(|(_, n)| plain(n.kind) && n.t >= part.t + beat * 2.0 && (n.t - target).abs() < beat * 4.0)
            .min_by(|x, y| (x.1.t - target).abs().partial_cmp(&(y.1.t - target).abs()).unwrap())
            .map(|(i, _)| i);
        if let Some(i) = best {
            notes[i].kind = NoteKind::Eclipse;
            // Every eclipse is ended by a comet: make sure one strikes at the drop/build after it.
            let has_comet = notes.iter().skip(i + 1).any(|n| n.kind == NoteKind::Comet && n.t - notes[i].t < beat * 48.0);
            if !has_comet {
                let at = show.parts.get(pi + 1).map(|p| p.t).unwrap_or(part.end);
                let c = notes
                    .iter()
                    .enumerate()
                    .skip(i + 1)
                    .filter(|(_, n)| plain(n.kind) && n.t >= at - beat * 0.75)
                    .min_by(|x, y| (x.1.t - at).abs().partial_cmp(&(y.1.t - at).abs()).unwrap())
                    .map(|(j, _)| j);
                if let Some(j) = c {
                    notes[j].kind = NoteKind::Comet;
                }
            }
        }
    }

    // Prisms: 2-3 quick taps after a breath, in melodic (non-breakdown) passages.
    let min_gap = if d == Difficulty::Expert { beat * 0.24 } else { beat * 0.45 };
    let every = beat * 4.0 * match d {
        Difficulty::Normal => 12.0,
        Difficulty::Hard => 8.0,
        _ => 6.0,
    };
    let mut last = -100.0;
    let mut i = 1;
    while i + 1 < notes.len() {
        let breath = notes[i].t - notes[i - 1].t >= beat * 0.9;
        let sec = show.part_at(notes[i].t).map(|(p, _)| p.section);
        let melodic = matches!(sec, Some(Section::Calm | Section::Groove | Section::Build | Section::Drop)) && a.mid_level_at(notes[i].t) > 0.3;
        if !breath || !melodic || notes[i].t - last < every || !plain(notes[i].kind) || notes[i].kind == NoteKind::Smash {
            i += 1;
            continue;
        }
        let mut n = 1;
        while n < 3 && i + n < notes.len() {
            let g = notes[i + n].t - notes[i + n - 1].t;
            if g < min_gap || g > beat * 1.05 || !plain(notes[i + n].kind) || notes[i + n].kind == NoteKind::Smash {
                break;
            }
            n += 1;
        }
        // The note after the group must not touch it, or it would join the split.
        let clear_after = notes.get(i + n).map(|x| x.t - notes[i + n - 1].t > beat * 1.05 || x.kind != NoteKind::Tap).unwrap_or(true);
        if n < 2 || !clear_after || !rng.chance(0.8) {
            i += 1;
            continue;
        }
        // Fan the shards out sideways so the split reads, keeping each move reachable.
        let dir = if notes[i].x > 0.0 { -1.0 } else { 1.0 };
        for k in 1..n {
            let dt = (notes[i + k].t - notes[i + k - 1].t) as f32;
            let reach = vmax * dt + half * 0.6;
            let want = notes[i + k - 1].x + dir * reach.min(0.42);
            notes[i + k].x = want.clamp(-LIM, LIM);
        }
        for k in 0..n {
            notes[i + k].kind = NoteKind::Prism;
        }
        last = notes[i].t;
        i += n;
    }
    let _ = offset;
}

#[cfg(test)]
mod flight_tests {
    use super::*;

    /// The game's flight code before per-ball controls (game.rs build_notes + incoming + the
    /// comet streak), kept here as the reference.
    fn old_flights(song_id: &str, diff: Difficulty, notes: &[Note]) -> Vec<(f32, f32, f32)> {
        let mut rng = Rng::new(hash_str(song_id) ^ diff as u64);
        let bank_ok = matches!(diff, Difficulty::Hard | Difficulty::Expert);
        notes
            .iter()
            .map(|n| {
                let x_far = (n.x * 0.35 + rng.range(-0.55, 0.55)).clamp(-0.85, 0.85);
                let bank = if bank_ok && n.kind == NoteKind::Tap && n.x.abs() > 0.25 && rng.chance(0.2) { n.x.signum() } else { 0.0 };
                let curve = if n.kind == NoteKind::Curve { rng.range(0.45, 0.75) * if n.x > 0.0 { -1.0 } else { 1.0 } } else { 0.0 };
                // Prism groups dropped their bank and curve.
                if n.kind == NoteKind::Prism {
                    (x_far, 0.0, 0.0)
                } else {
                    (x_far, bank, curve)
                }
            })
            .collect()
    }

    fn old_pos(n: &Note, (x_far, bank, curve): (f32, f32, f32), p: f32) -> (f32, f32) {
        let pi = std::f32::consts::PI;
        if n.kind == NoteKind::Comet {
            const COMET_Z: f32 = 3.3 * 4.2;
            let rem = (1.0 - p).max(-0.5);
            let z = if rem >= 0.0 { COMET_Z * (1.0 - (1.0 - rem).powi(3)) } else { rem * 3.3 };
            let k = 1.0 - (z / COMET_Z).clamp(0.0, 1.0);
            return (x_far + (n.x - x_far) * k, 0.9 * (z / COMET_Z).max(0.0));
        }
        let x1 = n.x;
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let mut u = if bank != 0.0 {
            let target = bank * 2.0 * 1.08 - x1;
            let lin = lerp(x_far, target, p);
            if lin.abs() > 1.08 {
                lin.signum() * 2.0 * 1.08 - lin
            } else {
                lin
            }
        } else {
            lerp(x_far, x1, p)
        };
        u += curve * (pi * p.min(1.0)).sin();
        let arc = match n.kind {
            NoteKind::Smash => 0.42,
            NoteKind::Chain => 0.12,
            NoteKind::Spike => 0.3,
            // The prism group's lob (game.rs pos_at).
            NoteKind::Prism => 0.3,
            _ => 0.26,
        };
        (u, arc * (pi * p.min(1.0)).sin().max(0.0))
    }

    /// A chart with every kind, all over the lane.
    fn sample_notes() -> Vec<Note> {
        let kinds = [NoteKind::Tap, NoteKind::Curve, NoteKind::Smash, NoteKind::Chain, NoteKind::Spike, NoteKind::Slide, NoteKind::Prism, NoteKind::Comet, NoteKind::Eclipse];
        (0..300).map(|i| Note::new(1.0 + i as f64 * 0.37, ((i * 37 % 173) as f32 / 173.0 - 0.5) * 1.7, kinds[(i * 7 + i / 5) % kinds.len()])).collect()
    }

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
    }

    #[test]
    fn flight_controls_change_the_fingerprint_only_when_set() {
        let plain = Chart { difficulty: Difficulty::Hard, level: 1, auto: false, notes: vec![Note::new(1.0, 0.5, NoteKind::Tap), Note::new(2.0, -0.5, NoteKind::Smash)], captions: Vec::new(), end: None, author: String::new() };
        let old = {
            let mut h: u64 = 1469598103934665603;
            for n in &plain.notes {
                h ^= ((n.t * 1000.0) as i64 as u64) ^ (((n.x * 1000.0) as i32 as u64) << 32) ^ (n.kind as u64) << 60;
                h = h.wrapping_mul(1099511628211);
            }
            h
        };
        assert_eq!(plain.fingerprint(), old, "charts without flight controls keep their fingerprint");
        let mut fast = plain.clone();
        fast.notes[1].speed = Some(1.5);
        assert_ne!(fast.fingerprint(), plain.fingerprint());
        let mut curved = plain.clone();
        curved.notes[0].curve = Some(0.4);
        assert_ne!(curved.fingerprint(), fast.fingerprint());
    }

    #[test]
    fn balls_without_controls_fly_as_before() {
        let mut charts: Vec<(String, Difficulty, Vec<Note>)> = Difficulty::WITH_ULTRA.iter().map(|d| ("some-song".to_string(), *d, sample_notes())).collect();
        // A real chart too, when the repo has it.
        let real = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("songs/rezadead-pretend/expert.json");
        if let Some(c) = Chart::load(&real) {
            charts.push(("rezadead-pretend".into(), Difficulty::Expert, c.notes));
        }
        for (id, d, notes) in &charts {
            let old = old_flights(id, *d, notes);
            let new = flights(id, *d, notes, d.approach());
            assert_eq!(new.len(), notes.len());
            for ((n, o), f) in notes.iter().zip(&old).zip(&new) {
                assert_eq!((f.x_far, f.bank, f.curve, f.swing), (o.0, o.1, o.2, 0.0), "{id} {d:?} ball at {}", n.t);
                assert_eq!(f.time, d.approach());
                for k in 0..=27 {
                    let p = k as f32 / 25.0;
                    let (a, b) = (flight_pos(n, f, p), old_pos(n, *o, p));
                    assert!(close(a, b), "{id} {d:?} {:?} at {} p {p}: {a:?} vs {b:?}", n.kind, n.t);
                }
            }
        }
    }

    #[test]
    fn every_flight_ends_on_the_landing_spot() {
        let mut notes = sample_notes();
        for (i, n) in notes.iter_mut().enumerate() {
            let k = i as f32;
            if i % 2 == 0 {
                n.from = Some((k * 0.37).sin());
            }
            if i % 3 == 0 {
                n.curve = Some((k * 0.71).cos() * 1.4);
            }
            if i % 4 == 0 {
                n.swing = Some((k * 1.3).sin() * 1.5);
            }
            if i % 5 == 0 {
                n.bank = Some(if i % 10 == 0 { 1.0 } else { -1.0 });
            }
            if i % 3 == 1 {
                n.arc = Some(1.2);
            }
            if i % 7 == 0 {
                n.speed = Some(0.5 + (i % 5) as f32 * 0.6);
            }
        }
        for d in Difficulty::WITH_ULTRA {
            for (n, f) in notes.iter().zip(flights("song", d, &notes, d.approach())) {
                let (x, h) = flight_pos(n, &f, 1.0);
                assert!((x - n.x).abs() < 1e-5 && h.abs() < 1e-6, "{:?} {n:?} {f:?}: ends at ({x}, {h})", n.kind);
            }
        }
    }

    #[test]
    fn flight_controls_shape_the_flight() {
        let base = Note::new(10.0, 0.4, NoteKind::Tap);
        let fl = |n: Note| flights("song", Difficulty::Normal, &[n], 1.2)[0];
        let mid = |n: &Note, f: &Flight, p: f32| f.x_far + (n.x - f.x_far) * p;
        // Launch point.
        let n = Note { from: Some(-0.75), ..base };
        let f = fl(n);
        assert_eq!(f.x_far, -0.75);
        assert!(close(flight_pos(&n, &f, 0.0), (-0.75, 0.0)));
        assert_eq!(fl(Note { from: Some(-4.0), ..base }).x_far, FROM_RANGE.0, "clamped");
        // Curve: the full swerve at mid-flight.
        let n = Note { from: Some(0.0), curve: Some(0.8), ..base };
        let f = fl(n);
        assert!((flight_pos(&n, &f, 0.5).0 - (mid(&n, &f, 0.5) + 0.8)).abs() < 1e-5);
        // Swing: out at a quarter, back at three quarters, on the straight line at half.
        let n = Note { from: Some(0.0), swing: Some(-0.6), ..base };
        let f = fl(n);
        assert!((flight_pos(&n, &f, 0.25).0 - (mid(&n, &f, 0.25) - 0.6)).abs() < 1e-5);
        assert!((flight_pos(&n, &f, 0.75).0 - (mid(&n, &f, 0.75) + 0.6)).abs() < 1e-5);
        assert!((flight_pos(&n, &f, 0.5).0 - mid(&n, &f, 0.5)).abs() < 1e-5);
        // Bank: touches the right rail on the way, never goes through it, comes back.
        for (bank, x) in [(1.0f32, 0.4f32), (-1.0, 0.4), (1.0, -0.8), (-1.0, -0.2)] {
            let n = Note { x, from: Some(0.1), bank: Some(bank), ..base };
            let f = fl(n);
            assert_eq!(f.bank, bank);
            let xs: Vec<f32> = (0..=400).map(|k| flight_pos(&n, &f, k as f32 / 400.0).0).collect();
            let reach = xs.iter().map(|v| v * bank).fold(f32::MIN, f32::max);
            assert!((reach - RAIL).abs() < 0.01, "bank {bank} x {x}: reaches {reach}");
            assert!(xs.iter().all(|v| v.abs() <= RAIL + 1e-4));
        }
        assert_eq!(fl(Note { bank: Some(0.0), ..Note::new(1.0, 0.7, NoteKind::Tap) }).bank, 0.0, "0 = no bounce");
        // Arc: the lob's top at mid-flight.
        let n = Note { arc: Some(1.1), ..base };
        let f = fl(n);
        assert!((flight_pos(&n, &f, 0.5).1 - 1.1).abs() < 1e-5);
        assert_eq!(flight_pos(&n, &f, 0.0).1, 0.0);
        assert_eq!(fl(Note::new(1.0, 0.0, NoteKind::Smash)).arc, 0.42, "kind default");
        // Speed: the flight time, and with it when the ball shows up.
        let n = Note { speed: Some(2.0), ..base };
        let f = fl(n);
        assert!((f.time - 0.6).abs() < 1e-9);
        assert!((n.t - f.time - 9.4).abs() < 1e-9, "spawns 0.6 s before landing");
        assert!((fl(Note { speed: Some(0.5), ..base }).time - 2.4).abs() < 1e-9);
        assert!((fl(Note { speed: Some(9.0), ..base }).time - 1.2 / SPEED_RANGE.1 as f64).abs() < 1e-9, "clamped");
        // Prisms and comets keep their own flights.
        let n = Note { curve: Some(1.0), bank: Some(1.0), swing: Some(1.0), from: Some(0.5), ..Note::new(1.0, 0.0, NoteKind::Comet) };
        let f = fl(n);
        assert_eq!((f.x_far, f.bank, f.curve, f.swing), (0.5, 0.0, 0.0, 0.0));
    }

    #[test]
    fn controls_dont_reshuffle_other_balls() {
        let notes = sample_notes();
        let mut edited = notes.clone();
        for n in edited.iter_mut().step_by(3) {
            n.from = Some(0.2);
            n.curve = Some(-0.5);
            n.speed = Some(1.7);
        }
        let (a, b) = (flights("s", Difficulty::Expert, &notes, 1.0), flights("s", Difficulty::Expert, &edited, 1.0));
        for (i, (fa, fb)) in a.iter().zip(&b).enumerate() {
            if i % 3 != 0 {
                assert_eq!(fa, fb);
            }
        }
    }

    #[test]
    fn mirror_flips_the_flight_controls() {
        let mut n = Note { from: Some(0.3), curve: Some(-0.4), swing: Some(0.2), bank: Some(1.0), arc: Some(0.5), speed: Some(1.5), end_x: Some(0.6), ..Note::new(1.0, 0.25, NoteKind::Slide) };
        n.mirror();
        assert_eq!((n.x, n.end_x, n.from, n.curve, n.swing, n.bank, n.arc, n.speed), (-0.25, Some(-0.6), Some(-0.3), Some(0.4), Some(-0.2), Some(-1.0), Some(0.5), Some(1.5)));
    }

    #[test]
    fn saved_charts_keep_the_flight_controls() {
        let notes = vec![
            Note::new(1.0, 0.1, NoteKind::Tap),
            Note { from: Some(-0.5), curve: Some(0.75), swing: Some(-0.25), bank: Some(1.0), arc: Some(1.25), speed: Some(2.5), ..Note::new(2.0, -0.3, NoteKind::Curve) },
        ];
        let c = Chart { difficulty: Difficulty::Hard, level: 3, auto: false, notes, captions: Vec::new(), end: None, author: String::new() };
        let path = std::env::temp_dir().join(format!("toki-flight-test-{}.json", std::process::id()));
        c.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let back = Chart::parse(&text).unwrap();
        assert_eq!(back.notes, c.notes);
        assert!(!text.lines().find(|l| l.contains("\"t\": 1.0")).unwrap().contains("from"), "unset controls stay out of the file");
    }
}
