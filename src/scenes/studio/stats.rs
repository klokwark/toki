#![allow(dead_code)] // the Studio wires these up
//! Numbers for the Stats panel: counts per kind, the density over time, spacing, how far the
//! paddle has to jump, the rated level, and the density of each section.

use super::transforms::leave_x;
use crate::chart::{rate_notes, Difficulty, Note, NoteKind};
use crate::show::{Section, Show};

/// Every kind, in the order the panel lists them.
pub const KINDS: [NoteKind; 9] = [NoteKind::Tap, NoteKind::Smash, NoteKind::Chain, NoteKind::Spike, NoteKind::Slide, NoteKind::Curve, NoteKind::Prism, NoteKind::Comet, NoteKind::Eclipse];

/// Longest song the per-second series covers (seconds), so a bad duration can't allocate much.
const MAX_SECONDS: f64 = 4.0 * 3600.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub count: usize,
    /// Every kind (KINDS order), zeros included, so difficulties line up.
    pub per_kind: Vec<(NoteKind, usize)>,
    /// Balls landing in each second of the song ([i, i+1) s), over the whole duration.
    pub nps: Vec<f32>,
    /// Most balls landing within any one second (a sliding window, not the per-second bins).
    pub peak_nps: f32,
    /// Balls per second from the first ball to the last.
    pub avg_nps: f32,
    /// The game's rating (chart::rate_notes).
    pub level: u8,
    /// Widest sideways move between two consecutive catches (lane units, 0..2).
    pub max_jump: f32,
    /// Mean time between consecutive balls (seconds; 0 with fewer than two).
    pub mean_gap: f64,
    /// Balls with a hand-set path (launch point, curve, swing, bank or arc).
    pub with_path: usize,
    /// Balls with a hand-set speed.
    pub with_speed: usize,
    pub sections: Vec<SectionStat>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SectionStat {
    pub section: Section,
    pub t0: f64,
    pub t1: f64,
    pub count: usize,
    /// Balls per second in the section.
    pub nps: f32,
}

/// Stats of one difficulty's notes (sorted by time).
pub fn compute(notes: &[Note], diff: Difficulty, duration: f64, show: &Show) -> Stats {
    let count = notes.len();
    let per_kind = KINDS.iter().map(|&k| (k, notes.iter().filter(|n| n.kind == k).count())).collect();

    // Per second, over the song (or up to the last ball if the duration is unknown).
    let last = notes.iter().map(|n| n.t).filter(|t| t.is_finite()).fold(0.0f64, f64::max);
    let span = if duration > 0.0 && duration.is_finite() { duration } else { last };
    let bins = (span.min(MAX_SECONDS).ceil().max(0.0) as usize).max(usize::from(count > 0));
    let mut nps = vec![0.0f32; bins];
    for n in notes {
        if n.t >= 0.0 && n.t.is_finite() {
            if let Some(b) = nps.get_mut(n.t as usize) {
                *b += 1.0;
            }
        }
    }

    // Busiest second: the window starting at each ball.
    let mut peak = 0usize;
    let mut k = 0;
    for i in 0..count {
        k = k.max(i);
        while k < count && notes[k].t < notes[i].t + 1.0 {
            k += 1;
        }
        peak = peak.max(k - i);
    }

    let (first, end) = (notes.first().map(|n| n.t), notes.last().map(|n| n.t));
    let charted = match (first, end) {
        (Some(a), Some(b)) if b > a => b - a,
        _ => 0.0,
    };
    let avg_nps = if charted > 0.0 {
        count as f32 / charted as f32
    } else if span > 0.0 {
        count as f32 / span as f32
    } else {
        0.0
    };
    let mean_gap = if count >= 2 { charted / (count - 1) as f64 } else { 0.0 };

    let catches: Vec<&Note> = notes.iter().filter(|n| n.kind.catchable()).collect();
    let max_jump = catches.windows(2).map(|w| (w[1].x - leave_x(w[0])).abs()).fold(0.0f32, f32::max);

    let sections = show
        .parts
        .iter()
        .map(|p| {
            let c = notes.iter().filter(|n| n.t >= p.t && n.t < p.end).count();
            let len = p.end - p.t;
            SectionStat { section: p.section, t0: p.t, t1: p.end, count: c, nps: if len > 0.0 { (c as f64 / len) as f32 } else { 0.0 } }
        })
        .collect();

    Stats {
        count,
        per_kind,
        nps,
        peak_nps: peak as f32,
        avg_nps,
        level: rate_notes(notes, diff),
        max_jump,
        mean_gap,
        with_path: notes.iter().filter(|n| n.from.is_some() || n.curve.is_some() || n.swing.is_some() || n.bank.is_some() || n.arc.is_some()).count(),
        with_speed: notes.iter().filter(|n| n.speed.is_some()).count(),
        sections,
    }
}

impl Stats {
    /// How many balls of a kind.
    pub fn of(&self, k: NoteKind) -> usize {
        self.per_kind.iter().find(|p| p.0 == k).map(|p| p.1).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::show::Part;

    fn n(t: f64, x: f32, k: NoteKind) -> Note {
        Note::new(t, x, k)
    }

    #[test]
    fn empty_chart() {
        let s = compute(&[], Difficulty::Easy, 10.0, &Show::default());
        assert_eq!(s.count, 0);
        assert_eq!(s.nps, vec![0.0; 10]);
        assert_eq!((s.peak_nps, s.avg_nps, s.max_jump, s.mean_gap), (0.0, 0.0, 0.0, 0.0));
        assert_eq!(s.level, 1);
        assert_eq!(s.per_kind.len(), 9);
        assert!(s.sections.is_empty());
        // No duration and no balls: no series.
        assert!(compute(&[], Difficulty::Easy, 0.0, &Show::default()).nps.is_empty());
    }

    #[test]
    fn counts_density_and_spacing() {
        let notes = vec![
            n(1.0, -0.5, NoteKind::Tap),
            n(1.25, 0.5, NoteKind::Tap),
            n(1.5, 0.0, NoteKind::Spike),
            n(1.75, -0.5, NoteKind::Chain),
            Note { end_t: Some(3.0), end_x: Some(0.8), ..n(2.0, -0.4, NoteKind::Slide) },
            Note { curve: Some(0.3), ..n(4.0, 0.0, NoteKind::Curve) },
            Note { speed: Some(1.5), ..n(5.0, -0.9, NoteKind::Tap) },
            Note { bank: Some(1.0), speed: Some(0.8), ..n(5.5, 0.2, NoteKind::Smash) },
        ];
        let mut show = Show::default();
        show.parts = vec![Part { t: 0.0, end: 2.0, section: Section::Intro }, Part { t: 2.0, end: 6.0, section: Section::Drop }];
        let s = compute(&notes, Difficulty::Hard, 8.0, &show);
        assert_eq!(s.count, 8);
        assert_eq!((s.of(NoteKind::Tap), s.of(NoteKind::Spike), s.of(NoteKind::Slide), s.of(NoteKind::Prism)), (3, 1, 1, 0));
        assert_eq!(s.per_kind.iter().map(|p| p.1).sum::<usize>(), 8);
        assert_eq!(s.nps, vec![0.0, 4.0, 1.0, 0.0, 1.0, 2.0, 0.0, 0.0]);
        // Four within one second (1.0 .. 1.75, or 1.25 .. 2.0).
        assert_eq!(s.peak_nps, 4.0);
        assert!((s.avg_nps - 8.0 / 4.5).abs() < 1e-5);
        assert!((s.mean_gap - 4.5 / 7.0).abs() < 1e-9);
        // Spikes don't count and a slide is left from its end (0.8, then 0.0 at 4.0); the
        // biggest move is the last one, -0.9 -> 0.2.
        assert!((s.max_jump - 1.1).abs() < 1e-5, "{}", s.max_jump);
        assert_eq!((s.with_path, s.with_speed), (2, 2));
        assert_eq!(s.level, rate_notes(&notes, Difficulty::Hard));
        assert_eq!(s.sections.len(), 2);
        assert_eq!((s.sections[0].count, s.sections[1].count), (4, 4));
        assert!((s.sections[0].nps - 2.0).abs() < 1e-6 && (s.sections[1].nps - 1.0).abs() < 1e-6);
        assert_eq!(s.sections[1].section, Section::Drop);
    }

    #[test]
    fn duration_bounds_the_series() {
        // Balls after the duration aren't binned; an unknown duration uses the last ball.
        let notes = vec![n(0.5, 0.0, NoteKind::Tap), n(9.5, 0.0, NoteKind::Tap)];
        assert_eq!(compute(&notes, Difficulty::Normal, 5.0, &Show::default()).nps.iter().sum::<f32>(), 1.0);
        let s = compute(&notes, Difficulty::Normal, 0.0, &Show::default());
        assert_eq!(s.nps.len(), 10);
        assert_eq!(s.nps.iter().sum::<f32>(), 2.0);
        assert_eq!(s.peak_nps, 1.0);
        // One ball: no spacing, average over the song.
        let s = compute(&notes[..1], Difficulty::Normal, 10.0, &Show::default());
        assert_eq!((s.mean_gap, s.avg_nps), (0.0, 0.1));
    }
}
