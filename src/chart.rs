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

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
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
}

impl Note {
    pub fn new(t: f64, x: f32, kind: NoteKind) -> Note {
        Note { t, x, kind, end_t: None, end_x: None }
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
            let extra = match (n.end_t, n.end_x) {
                (Some(et), Some(ex)) => format!(", \"end_t\": {:.4}, \"end_x\": {:.3}", et, ex),
                _ => String::new(),
            };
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
    dens.sort_by(|a, b| a.partial_cmp(b).unwrap());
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
