//! The pattern brush: fill a time span with balls in a shape (stream, stairs, zigzag, …).
//!
//! A pattern puts balls at `t0`, `t0 + step`, … up to `t1`, every lane within -1..1. `width`
//! is the lateral extent the shape spans (0..2 lane units); `start` is the shape's centre
//! (stream, zigzag, triangle, burst, spiral) or its first lane (stairs, random walk); jumps
//! cross the middle of the lane and `start` picks the side they begin on.

use std::f32::consts::PI;

use crate::chart::{Note, NoteKind};
use crate::util::Rng;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pattern {
    Stream,
    StairsUp,
    StairsDown,
    Zigzag,
    Triangle,
    Jumps,
    Burst,
    Spiral,
    RandomWalk,
}

/// The patterns with English names (ids); the UI shows `name()`.
pub const PATTERNS: [(Pattern, &str); 9] = [
    (Pattern::Stream, "Stream"),
    (Pattern::StairsUp, "Stairs up"),
    (Pattern::StairsDown, "Stairs down"),
    (Pattern::Zigzag, "Zigzag"),
    (Pattern::Triangle, "Triangle"),
    (Pattern::Jumps, "Jumps"),
    (Pattern::Burst, "Burst"),
    (Pattern::Spiral, "Spiral"),
    (Pattern::RandomWalk, "Random walk"),
];

impl Pattern {
    /// The name in the player's language.
    pub fn name(self) -> &'static str {
        match self {
            Pattern::Stream => t!("editor.pattern.stream"),
            Pattern::StairsUp => t!("editor.pattern.stairs_up"),
            Pattern::StairsDown => t!("editor.pattern.stairs_down"),
            Pattern::Zigzag => t!("editor.pattern.zigzag"),
            Pattern::Triangle => t!("editor.pattern.triangle"),
            Pattern::Jumps => t!("editor.pattern.jumps"),
            Pattern::Burst => t!("editor.pattern.burst"),
            Pattern::Spiral => t!("editor.pattern.spiral"),
            Pattern::RandomWalk => t!("editor.pattern.random_walk"),
        }
    }
    /// One line for a tooltip.
    pub fn hint(self) -> &'static str {
        match self {
            Pattern::Stream => t!("editor.pattern.stream_hint"),
            Pattern::StairsUp => t!("editor.pattern.stairs_up_hint"),
            Pattern::StairsDown => t!("editor.pattern.stairs_down_hint"),
            Pattern::Zigzag => t!("editor.pattern.zigzag_hint"),
            Pattern::Triangle => t!("editor.pattern.triangle_hint"),
            Pattern::Jumps => t!("editor.pattern.jumps_hint"),
            Pattern::Burst => t!("editor.pattern.burst_hint"),
            Pattern::Spiral => t!("editor.pattern.spiral_hint"),
            Pattern::RandomWalk => t!("editor.pattern.random_walk_hint"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PatternSpec {
    pub kind: Pattern,
    pub t0: f64,
    pub t1: f64,
    pub step: f64,
    /// Lateral extent, 0..2 lane units.
    pub width: f32,
    /// Centre (or first lane), -1..1.
    pub start: f32,
    pub note: NoteKind,
    pub seed: u64,
}

/// Most balls one brush stroke makes.
pub const MAX_NOTES: usize = 4096;
/// Steps per stair run.
const STAIR: usize = 4;
/// Notes per sway of a stream and per turn of a spiral.
const SWAY: f32 = 16.0;
const TURN: f32 = 6.0;

/// The balls of a pattern, sorted by time. A bad span (`t1` before `t0`, not finite) gives
/// none; a step of 0 or less gives one ball at `t0`. Slides run half a step toward the next
/// ball's lane.
pub fn generate(spec: &PatternSpec) -> Vec<Note> {
    let s = *spec;
    if !s.t0.is_finite() || !s.t1.is_finite() || s.t1 < s.t0 - 1e-6 {
        return Vec::new();
    }
    let count = if s.step > 0.0 && s.step.is_finite() { ((((s.t1 - s.t0) + 1e-6) / s.step).floor() as usize).saturating_add(1).min(MAX_NOTES) } else { 1 };
    let width = if s.width.is_finite() { s.width.clamp(0.0, 2.0) } else { 0.0 };
    let start = if s.start.is_finite() { s.start.clamp(-1.0, 1.0) } else { 0.0 };
    let xs = lanes(s.kind, count, width, start, s.seed);
    let step = if s.step > 0.0 && s.step.is_finite() { s.step } else { 0.5 };
    (0..count)
        .map(|k| {
            let t = s.t0 + k as f64 * step;
            let x = xs[k].clamp(-1.0, 1.0);
            let mut n = Note::new(t, x, s.note);
            if s.note == NoteKind::Slide {
                n.end_t = Some(t + step * 0.5);
                n.end_x = Some(xs.get(k + 1).copied().unwrap_or(x).clamp(-1.0, 1.0));
            }
            n
        })
        .collect()
}

/// The lanes of `n` balls of a pattern.
fn lanes(kind: Pattern, n: usize, w: f32, start: f32, seed: u64) -> Vec<f32> {
    let half = w / 2.0;
    // A centre that keeps the whole width on the lane.
    let c = start.clamp(-1.0 + half, 1.0 - half);
    let mut rng = Rng::new(seed ^ 0x9e37_79b9_7f4a_7c15);
    match kind {
        Pattern::Stream => (0..n).map(|k| c + half * (2.0 * PI * k as f32 / SWAY).sin()).collect(),
        Pattern::StairsUp => {
            let lo = start.min(1.0 - w);
            (0..n).map(|k| lo + (k % STAIR) as f32 * w / (STAIR - 1) as f32).collect()
        }
        Pattern::StairsDown => {
            let hi = start.max(-1.0 + w);
            (0..n).map(|k| hi - (k % STAIR) as f32 * w / (STAIR - 1) as f32).collect()
        }
        Pattern::Zigzag => (0..n).map(|k| c + if k % 2 == 0 { -half } else { half }).collect(),
        Pattern::Triangle => (0..n).map(|k| c + half * [-1.0, 0.0, 1.0, 0.0][k % 4]).collect(),
        Pattern::Jumps => {
            let first = if start > 0.0 { 1.0 } else { -1.0 };
            (0..n)
                .map(|k| {
                    let side = if k % 2 == 0 { first } else { -first };
                    side * half * rng.range(0.75, 1.0)
                })
                .collect()
        }
        Pattern::Burst => {
            // 0, +1, -1, +2, -2, … steps out from the centre, the last at the full width.
            let steps = (n / 2).max(1) as f32;
            (0..n)
                .map(|k| {
                    let m = k.div_ceil(2) as f32;
                    let side = if k % 2 == 1 { 1.0 } else { -1.0 };
                    c + side * half * m / steps
                })
                .collect()
        }
        Pattern::Spiral => (0..n).map(|k| c + half * (k + 1) as f32 / n as f32 * (2.0 * PI * k as f32 / TURN).sin()).collect(),
        Pattern::RandomWalk => {
            let (lo, hi) = ((start - half).max(-1.0), (start + half).min(1.0));
            let (lo, hi) = if hi - lo < w - 1e-4 { (c - half, c + half) } else { (lo, hi) };
            let mut x = start.clamp(lo, hi);
            let mut out = Vec::with_capacity(n);
            for k in 0..n {
                if k > 0 && w > 0.0 {
                    x += rng.sign() * rng.range(0.25, 0.5) * half;
                    // Bounce off the ends.
                    if x > hi {
                        x = 2.0 * hi - x;
                    }
                    if x < lo {
                        x = 2.0 * lo - x;
                    }
                    x = x.clamp(lo, hi);
                }
                out.push(x);
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(kind: Pattern) -> PatternSpec {
        PatternSpec { kind, t0: 10.0, t1: 12.0, step: 0.25, width: 1.2, start: 0.0, note: NoteKind::Tap, seed: 1 }
    }

    fn xs(v: &[Note]) -> Vec<f32> {
        v.iter().map(|n| (n.x * 1000.0).round() / 1000.0).collect()
    }

    #[test]
    fn times_cover_the_span() {
        for (p, name) in PATTERNS {
            assert_eq!(p.name(), name);
            assert!(!p.hint().is_empty());
            let v = generate(&spec(p));
            assert_eq!(v.len(), 9, "{p:?}");
            for (k, n) in v.iter().enumerate() {
                assert!((n.t - (10.0 + k as f64 * 0.25)).abs() < 1e-9);
                assert!(n.x.abs() <= 1.0, "{p:?} {n:?}");
                assert_eq!(n.kind, NoteKind::Tap);
                assert!(!n.has_flight() && n.end_t.is_none());
            }
        }
        // t1 counts with a little slack for rounding.
        let v = generate(&PatternSpec { t1: 12.0 - 1e-7, ..spec(Pattern::Stream) });
        assert_eq!(v.len(), 9);
        let v = generate(&PatternSpec { t0: 0.1, t1: 0.7, step: 0.2, ..spec(Pattern::Stream) });
        assert_eq!(v.len(), 4);
        // Degenerate spans.
        assert!(generate(&PatternSpec { t1: 9.0, ..spec(Pattern::Zigzag) }).is_empty());
        assert!(generate(&PatternSpec { t0: f64::NAN, ..spec(Pattern::Zigzag) }).is_empty());
        assert_eq!(generate(&PatternSpec { step: 0.0, ..spec(Pattern::Zigzag) }).len(), 1);
        assert_eq!(generate(&PatternSpec { t1: 1e9, step: 0.01, ..spec(Pattern::Stream) }).len(), MAX_NOTES);
    }

    #[test]
    fn every_pattern_stays_on_the_lane_at_any_setting() {
        for (p, _) in PATTERNS {
            for start in [-1.0, -0.7, 0.0, 0.4, 1.0, 5.0] {
                for width in [0.0, 0.5, 1.2, 2.0, 3.0] {
                    let v = generate(&PatternSpec { start, width, t1: 20.0, ..spec(p) });
                    assert!(v.iter().all(|n| n.x.abs() <= 1.0), "{p:?} {start} {width}");
                }
            }
        }
    }

    #[test]
    fn shapes() {
        assert_eq!(xs(&generate(&spec(Pattern::Zigzag)))[..4], [-0.6, 0.6, -0.6, 0.6]);
        assert_eq!(xs(&generate(&spec(Pattern::Triangle)))[..5], [-0.6, 0.0, 0.6, 0.0, -0.6]);
        // Stairs start at `start` and step a third of the width, four at a time.
        let up = xs(&generate(&PatternSpec { start: -0.6, ..spec(Pattern::StairsUp) }));
        assert_eq!(up[..5], [-0.6, -0.2, 0.2, 0.6, -0.6]);
        let down = xs(&generate(&PatternSpec { start: 0.6, ..spec(Pattern::StairsDown) }));
        assert_eq!(down[..5], [0.6, 0.2, -0.2, -0.6, 0.6]);
        // Near the edge the stairs shift to fit.
        let up = xs(&generate(&PatternSpec { start: 0.5, ..spec(Pattern::StairsUp) }));
        assert_eq!(up[..4], [-0.2, 0.2, 0.6, 1.0]);
        // The stream sways around the centre; width 0 is a straight stream.
        let st = generate(&PatternSpec { start: 0.3, width: 0.0, ..spec(Pattern::Stream) });
        assert!(st.iter().all(|n| (n.x - 0.3).abs() < 1e-6));
        let st = generate(&PatternSpec { t1: 20.0, ..spec(Pattern::Stream) });
        let (lo, hi) = st.iter().fold((9.0f32, -9.0f32), |a, n| (a.0.min(n.x), a.1.max(n.x)));
        assert!((lo + 0.6).abs() < 1e-3 && (hi - 0.6).abs() < 1e-3);
        // Jumps cross the middle every ball, starting on `start`'s side.
        let j = generate(&PatternSpec { start: 0.3, ..spec(Pattern::Jumps) });
        assert!(j[0].x > 0.0);
        assert!(j.windows(2).all(|w| w[0].x * w[1].x < 0.0));
        assert!(j.iter().all(|n| (0.45 - 1e-5..=0.6 + 1e-5).contains(&n.x.abs())));
        // Burst: out from the centre, alternating, ending at the full width.
        let b = xs(&generate(&spec(Pattern::Burst)));
        assert_eq!(b[0], 0.0);
        assert!(b[1] > 0.0 && b[2] < 0.0 && b[3] > b[1] && b[4] < b[2]);
        assert!((b.iter().fold(0.0f32, |m, x| m.max(x.abs())) - 0.6).abs() < 1e-3);
        // Spiral: grows from the centre to the full width.
        let s = generate(&PatternSpec { t1: 15.0, ..spec(Pattern::Spiral) });
        let first: f32 = s[..6].iter().map(|n| n.x.abs()).fold(0.0, f32::max);
        let last: f32 = s[s.len() - 6..].iter().map(|n| n.x.abs()).fold(0.0, f32::max);
        assert!(first < last && last <= 0.6 + 1e-5);
    }

    #[test]
    fn random_walk_is_seeded_and_bounded() {
        let a = generate(&PatternSpec { t1: 30.0, start: 0.5, width: 0.8, ..spec(Pattern::RandomWalk) });
        let b = generate(&PatternSpec { t1: 30.0, start: 0.5, width: 0.8, ..spec(Pattern::RandomWalk) });
        let c = generate(&PatternSpec { t1: 30.0, start: 0.5, width: 0.8, seed: 2, ..spec(Pattern::RandomWalk) });
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a[0].x, 0.5);
        assert!(a.iter().all(|n| (0.1 - 1e-5..=0.9 + 1e-5).contains(&n.x)));
        // Steps of a quarter to half the half-width.
        assert!(a.windows(2).all(|w| (w[1].x - w[0].x).abs() <= 0.2 + 1e-5));
        assert!(a.windows(2).any(|w| w[1].x != w[0].x));
        // Near the edge the walk's box shifts inside the lane.
        let e = generate(&PatternSpec { t1: 30.0, start: 0.9, width: 1.0, ..spec(Pattern::RandomWalk) });
        assert!(e.iter().all(|n| (0.0 - 1e-5..=1.0).contains(&n.x)));
    }

    #[test]
    fn slides_and_kinds() {
        let v = generate(&PatternSpec { note: NoteKind::Slide, ..spec(Pattern::Zigzag) });
        assert!(v.iter().all(|n| n.kind == NoteKind::Slide));
        assert_eq!(v[0].end_t, Some(10.125));
        assert_eq!(v[0].end_x, Some(v[1].x));
        assert_eq!(v[8].end_x, Some(v[8].x));
        // They never run into the next ball.
        assert!(v.windows(2).all(|w| w[0].end_t.unwrap() < w[1].t));
        let c = generate(&PatternSpec { note: NoteKind::Chain, ..spec(Pattern::Stream) });
        assert!(c.iter().all(|n| n.kind == NoteKind::Chain && n.end_t.is_none()));
    }
}
