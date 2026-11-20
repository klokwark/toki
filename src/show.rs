//! Song-driven light shows: sections (intro, build, drop, ...) and one-shot
//! cues (flash, shockwave, lasers, strobe, confetti, title card, blackout).
//! Auto-detected from the analysis, or hand-made in `show.json` next to the song.

use serde::{Deserialize, Serialize};

use crate::analysis::Analysis;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Section {
    Intro,
    Calm,
    Build,
    Drop,
    Groove,
    Break,
    Outro,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fx {
    Flash,
    Shockwave,
    Lasers,
    Strobe,
    Confetti,
    Title,
    Blackout,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub t: f64,
    pub end: f64,
    pub section: Section,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub t: f64,
    pub fx: Fx,
    #[serde(default)]
    pub dur: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Show {
    pub parts: Vec<Part>,
    pub cues: Vec<Cue>,
    /// Drum hits on the 16th grid, `[time, strength 0..1]` (themes pulse on these).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kicks: Vec<(f64, f32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snares: Vec<(f64, f32)>,
    /// Quick lane flips a theme may play (song time), kept clear of balls by the chart.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flips: Vec<f64>,
}

impl Show {
    /// The song's hand-made `show.json` text if it has one, else an automatic show.
    pub fn load_or_auto(text: Option<&str>, a: &Analysis, bpm: f64, offset: f64) -> Show {
        if let Some(s) = text {
            if let Ok(mut show) = serde_json::from_str::<Show>(s) {
                show.cues.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap());
                return show;
            }
        }
        auto(a, bpm, offset)
    }

    /// Current part and progress 0..1 through it.
    pub fn part_at(&self, t: f64) -> Option<(&Part, f32)> {
        self.parts
            .iter()
            .find(|p| t >= p.t && t < p.end)
            .map(|p| (p, ((t - p.t) / (p.end - p.t).max(0.01)) as f32))
    }

    /// Cues active at time t (started, not yet over), with progress 0..1.
    pub fn active(&self, t: f64) -> impl Iterator<Item = (&Cue, f32)> {
        self.cues.iter().filter_map(move |c| {
            let d = c.dur.max(0.001);
            if t >= c.t && t < c.t + d {
                Some((c, ((t - c.t) / d) as f32))
            } else {
                None
            }
        })
    }

    /// Cues whose start lies in (t0, t1].
    pub fn fired(&self, t0: f64, t1: f64) -> impl Iterator<Item = &Cue> {
        self.cues.iter().filter(move |c| c.t > t0 && c.t <= t1)
    }
}

/// Detect song structure from loudness / onset density and stage a show.
pub fn auto(a: &Analysis, bpm: f64, offset: f64) -> Show {
    // Bar-resolution sections (4-bar blocks put drops a bar early/late whenever a
    // song has a pickup bar), with each boundary snapped to the real loudness jump.
    let beat = 60.0 / bpm.max(30.0);
    let bar = beat * 4.0;
    let n = ((a.duration - offset) / bar).ceil().max(1.0) as usize;
    let level: Vec<f32> = (0..n)
        .map(|i| {
            let t0 = offset + i as f64 * bar;
            a.intensity_mean(t0, (t0 + bar).min(a.duration))
        })
        .collect();
    let mut sorted = level.clone();
    sorted.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let p75 = sorted[((n - 1) as f32 * 0.75) as usize];
    // Songs whose grooves are nearly as loud as the drops need a higher bar for "drop".
    let hi = (p75 - 0.1).max(0.66);
    let lo = 0.42;
    let mut high: Vec<bool> = level.iter().map(|v| *v >= hi).collect();
    // One-bar dips inside a drop stay part of it; lone loud bars are not drops.
    for i in 1..n.saturating_sub(1) {
        if !high[i] && high[i - 1] && high[i + 1] && level[i] >= lo {
            high[i] = true;
        }
    }
    for i in 0..n {
        let prev = i > 0 && high[i - 1];
        let next = i + 1 < n && high[i + 1];
        if high[i] && !prev && !next {
            high[i] = false;
        }
    }
    let first_high = high.iter().position(|h| *h).unwrap_or(n);
    let last_high = high.iter().rposition(|h| *h).unwrap_or(0);
    let next_high_within = |i: usize, k: usize| (i + 1..(i + 1 + k).min(n)).any(|j| high[j]);
    let secs: Vec<Section> = (0..n)
        .map(|i| {
            let v = level[i];
            if i < first_high {
                if next_high_within(i, 4) && v >= 0.25 {
                    Section::Build
                } else {
                    Section::Intro
                }
            } else if i > last_high {
                Section::Outro
            } else if high[i] {
                Section::Drop
            } else if next_high_within(i, 4) && v > lo * 0.8 {
                Section::Build
            } else if v < lo {
                Section::Break
            } else {
                Section::Groove
            }
        })
        .collect();
    // Runs of bars -> (start bar, end bar, section); fold 1-bar blips into the previous run.
    let mut runs: Vec<(usize, usize, Section)> = Vec::new();
    for (i, s) in secs.iter().enumerate() {
        match runs.last_mut() {
            Some(r) if r.2 == *s => r.1 = i + 1,
            _ => runs.push((i, i + 1, *s)),
        }
    }
    let mut k = 1;
    while k < runs.len() {
        if runs[k].1 - runs[k].0 < 2 && runs[k].2 != Section::Drop {
            runs[k - 1].1 = runs[k].1;
            runs.remove(k);
            if k < runs.len() && runs[k - 1].2 == runs[k].2 {
                runs[k - 1].1 = runs[k].1;
                runs.remove(k);
            }
        } else {
            k += 1;
        }
    }
    // Snap each boundary to the bar line (±2 bars) with the biggest loudness jump.
    let jump = |b: usize| {
        let t = offset + b as f64 * bar;
        (a.loud_mean(t, t + beat) - a.loud_mean(t - beat, t)).abs()
    };
    for k in 1..runs.len() {
        let b = runs[k].0;
        let lo_b = (runs[k - 1].0 + 1).max(b.saturating_sub(2));
        let hi_b = (runs[k].1 - 1).min(b + 2);
        if lo_b <= hi_b {
            let best = (lo_b..=hi_b).max_by(|x, y| jump(*x).partial_cmp(&jump(*y)).unwrap()).unwrap_or(b);
            runs[k - 1].1 = best;
            runs[k].0 = best;
        }
    }
    let mut parts: Vec<Part> = Vec::new();
    if offset > 0.5 {
        parts.push(Part { t: 0.0, end: offset, section: Section::Intro });
    }
    for (b0, b1, s) in &runs {
        let t0 = offset + *b0 as f64 * bar;
        let t1 = (offset + *b1 as f64 * bar).min(a.duration + 1.0);
        parts.push(Part { t: t0, end: t1, section: *s });
    }
    let mut cues = vec![Cue { t: 0.2, fx: Fx::Title, dur: bar * 2.0 }];
    for p in &parts {
        match p.section {
            Section::Drop => {
                cues.push(Cue { t: p.t, fx: Fx::Flash, dur: 0.4 });
                cues.push(Cue { t: p.t, fx: Fx::Shockwave, dur: 0.8 });
                cues.push(Cue { t: p.t, fx: Fx::Confetti, dur: 0.1 });
                let mut t = p.t;
                while t < p.end - 0.1 {
                    cues.push(Cue { t, fx: Fx::Lasers, dur: bar * 2.0 });
                    t += bar * 4.0;
                }
            }
            Section::Build => {
                if p.end - p.t >= bar {
                    cues.push(Cue { t: p.end - bar, fx: Fx::Strobe, dur: bar });
                }
            }
            Section::Break => {
                cues.push(Cue { t: p.t, fx: Fx::Blackout, dur: 60.0 / bpm });
                cues.push(Cue { t: p.t + 60.0 / bpm, fx: Fx::Title, dur: bar * 2.0 });
            }
            _ => {}
        }
    }
    cues.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap());
    Show { parts, cues, kicks: Vec::new(), snares: Vec::new(), flips: Vec::new() }
}
