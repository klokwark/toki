//! Level checks for the Validate panel: what in a difficulty's chart (check_chart) or in
//! level.json (check_doc) would play badly, each with a severity, a time, a short message and,
//! where one makes sense, a fix (apply_fix).
//!
//! The limits follow the game's own rules (game.rs, chart.rs); each is explained where it is
//! defined below.

use std::collections::HashSet;
use std::path::Path;

use toki_level::doc::{self as ld, LevelDoc};

use super::transforms::{self, is_slide, leave_x};
use crate::chart::{Difficulty, Note, NoteKind, ARC_RANGE, CURVE_RANGE, DASH_SPEED, FROM_RANGE, LIM, PADDLE_SPEED, SPEED_RANGE, SWING_RANGE};
use crate::show::{Fx, Show};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Hint,
}

impl Severity {
    /// The name in the player's language.
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => t!("editor.val.sev_error"),
            Severity::Warning => t!("editor.val.sev_warning"),
            Severity::Hint => t!("editor.val.sev_hint"),
        }
    }
}

/// A fix for an issue. Indices refer to the notes the check was run on.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    Delete(Vec<usize>),
    /// New landing x (a slide's end is kept on the lane).
    SetX(Vec<(usize, f32)>),
    /// New landing time (a slide's end moves with it).
    #[allow(dead_code)] // no rule retimes yet; apply_fix handles it (tested)
    SetT(Vec<(usize, f64)>),
    /// Unset every flight control (the game's own flight).
    ClearFlight(Vec<usize>),
    /// Clamp the flight controls into range and shrink curve / swing until the path stays in
    /// the lane.
    ClampFlight(Vec<usize>),
}

impl Fix {
    /// Button text ("Delete 2 balls", "Move ball", …) in the player's language.
    pub fn label(&self) -> String {
        match self {
            Fix::Delete(v) => tn!("editor.val.fix_delete", v.len()),
            Fix::SetX(v) => tn!("editor.val.fix_move", v.len()),
            Fix::SetT(v) => tn!("editor.val.fix_retime", v.len()),
            Fix::ClearFlight(_) => t!("editor.val.fix_clear").into(),
            Fix::ClampFlight(_) => t!("editor.val.fix_fit").into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Issue {
    pub severity: Severity,
    /// Song time to jump to.
    pub t: f64,
    /// The balls involved (indices into the checked notes; empty for level.json issues).
    pub notes: Vec<usize>,
    /// Stable id of the rule ("overlap", "unreachable", …), for filtering and tests.
    pub code: &'static str,
    pub message: String,
    pub fix: Option<Fix>,
}

pub struct Check<'a> {
    pub diff: Difficulty,
    /// Song length, seconds.
    pub duration: f64,
    pub bpm: f64,
    pub offset: f64,
    pub show: &'a Show,
    pub doc: &'a LevelDoc,
    /// The song folder (image layers' files live next to level.json).
    pub song_dir: &'a Path,
}

impl Check<'_> {
    /// Beat length as the game computes it (game.rs: bpm floored at 30).
    pub fn beat(&self) -> f64 {
        60.0 / self.bpm.max(30.0)
    }
}

// ---------------------------------------------------------------- the game's rules

/// Two balls closer than this (seconds) land "at the same time".
pub const SAME_TIME: f64 = 0.010;
/// Balls before this (seconds) leave the player no time to settle in.
pub const EARLY: f64 = 1.0;
/// Density is measured over windows this long (seconds).
pub const DENSITY_WINDOW: f64 = 2.0;
/// A spike this close in time to a catch lands where the paddle has to be.
pub const SPIKE_WINDOW: f64 = 0.25;
/// Shortest flight anyone can read (seconds in the air).
pub const MIN_FLIGHT: f64 = 0.4;
/// show.json quick flips (splitscreen.rs `QUICK_FLIP`): one full turn in 0.55 s, which the
/// theme skips if a ball lands within 0.12 s of it.
pub const QUICK_FLIP: f64 = 0.55;
pub const FLIP_MARGIN: f64 = 0.12;
/// The paddle's centre stays within ±1 (game.rs update_paddle `limit`).
pub const PADDLE_LIMIT: f32 = 1.0;

/// Ball radius per kind (game.rs `ball_r`).
pub fn ball_r(k: NoteKind) -> f32 {
    match k {
        NoteKind::Tap | NoteKind::Curve => 0.062,
        NoteKind::Smash => 0.08,
        NoteKind::Chain => 0.036,
        NoteKind::Spike => 0.07,
        NoteKind::Slide => 0.066,
        NoteKind::Prism => 0.06,
        NoteKind::Comet => 0.078,
        NoteKind::Eclipse => 0.08,
    }
}

/// How far from a ball the paddle's centre may be and still catch it (game.rs judge_notes:
/// `dist <= half + r`; a spike hits within the same distance).
pub fn catch_tol(d: Difficulty, k: NoteKind) -> f32 {
    d.paddle_half() + ball_r(k)
}

// How fast the paddle moves (game.rs update_paddle). Mouse, stick and touch put the paddle
// where they point at once, and the bot (AUTO, video exports) eases straight to the next ball
// whatever the distance, so the binding limit is the keyboard: the paddle's velocity is damped
// toward PADDLE_SPEED (2.7 lane units/s), or DASH_SPEED (4.6) holding dash, at a rate of 10/s.
// The paddle speed is the same on every difficulty; what changes is the paddle's width
// (`paddle_half`: EASY 0.30 … ULTRA 0.17), i.e. how close it has to get. The judge
// (game.rs paddle_dist) accepts where the paddle was up to 35 ms before a landing (and a frame
// after), so between two catches the paddle has the gap plus about 0.04 s.
//
// * Error ("unreachable"): impossible on the keyboard however it's played: even passing ball
//   A at full dash (catching it at the edge of the paddle) and using the judge's 35 ms, the
//   paddle can't get within reach of ball B: |xB − xA| − tolA − tolB > 4.6 × (gap + 0.04).
// * Warning ("fast_move"): faster than the difficulty's own limit, the one the chart generator
//   keeps to (chart.rs place_positions: PADDLE_SPEED × move_factor per second plus
//   paddle_half × 0.7 of slack), with 25 % headroom: EASY 1.42, NORMAL 1.96, HARD 2.50,
//   EXPERT 3.04 lane units/s. ULTRA (hand-made showcase charts, never generated) is built
//   around dashing: its limit is DASH_SPEED, 4.6. A ball already within the paddle's reach of
//   the last one needs no move and never warns.

/// Extra time the judge's 35 ms look-back (plus a frame) gives a move between two catches.
pub const JUDGE_SLACK: f64 = 0.04;
/// A slide is lost only after the paddle has been off it this long (game.rs judge_notes).
pub const SLIDE_GRACE: f64 = 0.16;

/// The chart generator's sideways speed factor (chart.rs `params().move_factor`; ULTRA, never
/// generated, gets the full keyboard speed).
pub fn move_factor(d: Difficulty) -> f32 {
    match d {
        Difficulty::Easy => 0.42,
        Difficulty::Normal => 0.58,
        Difficulty::Hard => 0.74,
        Difficulty::Expert => 0.9,
        Difficulty::Ultra => 1.0,
    }
}

/// The difficulty's sideways speed limit (lane units per second), see above.
pub fn comfort_speed(d: Difficulty) -> f32 {
    match d {
        Difficulty::Ultra => DASH_SPEED,
        _ => PADDLE_SPEED * move_factor(d) * 1.25,
    }
}

/// The farthest a ball may land from the last one `dt` seconds later on difficulty `d`.
pub fn comfort_reach(d: Difficulty, dt: f32) -> f32 {
    comfort_speed(d) * dt.max(0.0) + d.paddle_half() * 0.7
}

/// How far the keyboard paddle gets in `dt` seconds dashing from rest (its velocity is damped
/// toward DASH_SPEED at 10/s: V·(t − (1 − e^(−10t))/10); 0.1 s → 0.17, 0.25 s → 0.79,
/// 0.5 s → 1.84). For readouts; the checks use the more generous `max_travel`.
#[cfg(test)]
pub fn dash_reach(dt: f32) -> f32 {
    let dt = dt.max(0.0);
    DASH_SPEED * (dt - (1.0 - (-10.0 * dt).exp()) / 10.0)
}

/// The most the paddle can travel between two catches `dt` seconds apart: full dash the whole
/// way, plus the judge's slack. Past this a move is impossible on the keyboard.
pub fn max_travel(dt: f32) -> f32 {
    DASH_SPEED * (dt.max(0.0) + JUDGE_SLACK as f32)
}

/// How far behind a slide a paddle moving at most `v` falls: (most lag, longest stretch in
/// seconds with the lag over `tol`). The paddle starts on the slide's head.
pub fn slide_follow(n: &Note, v: f32, tol: f32) -> (f32, f64) {
    const STEPS: usize = 200;
    let dur = n.end() - n.t;
    if dur <= 0.0 {
        return (0.0, 0.0);
    }
    let h = dur / STEPS as f64;
    let mut p = n.x;
    let (mut most, mut run, mut longest) = (0.0f32, 0.0f64, 0.0f64);
    for k in 1..=STEPS {
        let s = n.slide_x(n.t + h * k as f64);
        let step = v * h as f32;
        p += (s - p).clamp(-step, step);
        let lag = (s - p).abs();
        most = most.max(lag);
        run = if lag > tol { run + h } else { 0.0 };
        longest = longest.max(run);
    }
    (most, longest)
}

/// Smallest gap between balls a difficulty uses (chart.rs `params().min_gap`).
pub fn min_gap(d: Difficulty) -> f64 {
    match d {
        Difficulty::Easy => 0.40,
        Difficulty::Normal => 0.22,
        Difficulty::Hard => 0.145,
        Difficulty::Expert => 0.10,
        Difficulty::Ultra => 0.08,
    }
}

/// Density cap: balls per second over any 2 s window (chains and spikes count half: chains
/// are "just be under it", spikes "just stay away"). The generator spaces balls at least
/// `min_gap` apart and averages at most 1.45 / 2.5 / 3.9 / 5.6 per second in its busiest bars
/// (chart.rs `dens_hi`), so its charts stay under 1 / min_gap; the caps sit there: EASY 2.5,
/// NORMAL 4.5, HARD 7, EXPERT 10, ULTRA 12. rate_notes rates a chart around these densities
/// at the top of each difficulty's range.
pub fn nps_cap(d: Difficulty) -> f32 {
    match d {
        Difficulty::Easy => 2.5,
        Difficulty::Normal => 4.5,
        Difficulty::Hard => 7.0,
        Difficulty::Expert => 10.0,
        Difficulty::Ultra => 12.0,
    }
}

/// What a ball counts for in the density.
pub fn density_weight(k: NoteKind) -> f32 {
    match k {
        NoteKind::Chain | NoteKind::Spike => 0.5,
        _ => 1.0,
    }
}

/// The heaviest window of DENSITY_WINDOW seconds holding time `t`, over (time, weight) points.
pub fn window_peak(pts: &[(f64, f32)], t: f64) -> f32 {
    let mut best = 0.0f32;
    for &(s, _) in pts.iter().filter(|(s, _)| *s <= t && *s > t - DENSITY_WINDOW) {
        let sum: f32 = pts.iter().filter(|(u, _)| *u >= s && *u < s + DENSITY_WINDOW).map(|p| p.1).sum();
        best = best.max(sum);
    }
    best
}

/// Where a time sits on the beat grid, like the generator's levels: 0 bar line, 1 beat,
/// 2 eighth, 3 sixteenth, 4 off the 16th grid.
pub fn grid_level(t: f64, beat: f64, offset: f64) -> u8 {
    if !(beat > 0.0) || !t.is_finite() {
        return 4;
    }
    let s = (t - offset) / (beat / 4.0);
    let n = s.round();
    if (s - n).abs() > 0.12 {
        return 4;
    }
    let n = n as i64;
    if n.rem_euclid(16) == 0 {
        0
    } else if n.rem_euclid(4) == 0 {
        1
    } else if n.rem_euclid(2) == 0 {
        2
    } else {
        3
    }
}

/// How much a kind matters when thinning (lower = keep first): big moments, then slides,
/// plain catches, spikes, chains.
pub fn kind_rank(k: NoteKind) -> u8 {
    match k {
        NoteKind::Comet => 0,
        NoteKind::Smash => 1,
        NoteKind::Slide => 2,
        NoteKind::Eclipse => 3,
        NoteKind::Prism => 4,
        NoteKind::Tap | NoteKind::Curve => 5,
        NoteKind::Spike => 6,
        NoteKind::Chain => 7,
    }
}

/// Thinning order (lower = stronger): grid level (comets count as bar lines: the generator puts
/// them on drop downbeats), then kind.
pub fn keep_priority(n: &Note, beat: f64, offset: f64) -> (u8, u8) {
    let level = if n.kind == NoteKind::Comet { 0 } else { grid_level(n.t, beat, offset) };
    (level, kind_rank(n.kind))
}

/// Prism groups exactly as the game forms them (game.rs build_notes): consecutive prism balls
/// at most 1.1 beats apart, three at most per group.
pub fn prism_groups(notes: &[Note], beat: f64) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < notes.len() {
        if notes[i].kind != NoteKind::Prism {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < notes.len() && j - i < 3 && notes[j].kind == NoteKind::Prism && notes[j].t - notes[j - 1].t <= beat * 1.1 {
            j += 1;
        }
        out.push(i..j);
        i = j;
    }
    out
}

/// Whether spike `i` (at lane `xs`) sits where the paddle has to be:
/// * Error: it can't be dodged. Either a ball lands at the same moment and every spot that
///   catches it is under the spike (the judge looks at the same 35 ms for both), or every spot
///   the paddle can reach at that moment (full dash, catching the balls around it at the edge of
///   the paddle, riding a slide with its 0.16 s grace) is under it;
/// * Warning: it lands within SPIKE_WINDOW of a catch, on the straight path between the catches
///   around it (the natural move runs into it).
fn spike_conflict_at(notes: &[Note], i: usize, xs: f32, d: Difficulty) -> Option<Severity> {
    let ts = notes[i].t;
    let dz = catch_tol(d, NoteKind::Spike);
    let same = notes.iter().enumerate().any(|(j, m)| j != i && m.kind.catchable() && (m.t - ts).abs() < SAME_TIME && (m.x - xs).abs() + catch_tol(d, m.kind) <= dz + 1e-4);
    if same {
        return Some(Severity::Error);
    }
    let (mut prev, mut next): (Option<usize>, Option<usize>) = (None, None);
    for (j, m) in notes.iter().enumerate() {
        if j == i || !m.kind.catchable() {
            continue;
        }
        if m.t <= ts {
            if prev.is_none_or(|p| notes[p].end() <= m.end()) {
                prev = Some(j);
            }
        } else if next.is_none_or(|q| m.t < notes[q].t) {
            next = Some(j);
        }
    }
    if prev.is_none() && next.is_none() {
        return None;
    }
    let riding = prev.filter(|&p| notes[p].end() > ts);
    // Where the paddle can be at `ts`.
    let (mut lo, mut hi) = (-PADDLE_LIMIT, PADDLE_LIMIT);
    if let Some(p) = prev {
        let m = &notes[p];
        let tol = catch_tol(d, m.kind);
        let grace = (SLIDE_GRACE / 2.0) as f32;
        let (c, r) = if riding.is_some() { (m.slide_x(ts), tol + max_travel(grace)) } else { (leave_x(m), tol + max_travel((ts - m.end()) as f32)) };
        lo = lo.max(c - r);
        hi = hi.min(c + r);
    }
    if let Some(q) = next {
        let m = &notes[q];
        let r = catch_tol(d, m.kind) + max_travel((m.t - ts) as f32);
        lo = lo.max(m.x - r);
        hi = hi.min(m.x + r);
    }
    if lo <= hi && lo >= xs - dz - 1e-4 && hi <= xs + dz + 1e-4 {
        return Some(Severity::Error);
    }
    let near = prev.is_some_and(|p| ts - notes[p].end() <= SPIKE_WINDOW) || next.is_some_and(|q| notes[q].t - ts <= SPIKE_WINDOW);
    let path = spike_path_x(notes, prev, next, ts);
    (near && (path - xs).abs() <= dz).then_some(Severity::Warning)
}

/// The paddle's natural position at `ts`: on the slide it rides, or on the straight line
/// between the catches around.
fn spike_path_x(notes: &[Note], prev: Option<usize>, next: Option<usize>, ts: f64) -> f32 {
    match (prev.map(|p| &notes[p]), next.map(|q| &notes[q])) {
        (Some(a), _) if a.end() > ts => a.slide_x(ts),
        (Some(a), Some(b)) => {
            let k = ((ts - a.end()) / (b.t - a.end()).max(1e-6)).clamp(0.0, 1.0) as f32;
            leave_x(a) + (b.x - leave_x(a)) * k
        }
        (Some(a), None) => leave_x(a),
        (None, Some(b)) => b.x,
        (None, None) => 0.0,
    }
}

/// Whether spike `i` is on the catch path (see `spike_conflict_at`).
pub fn spike_conflict(notes: &[Note], i: usize, d: Difficulty) -> Option<Severity> {
    if notes.get(i)?.kind != NoteKind::Spike {
        return None;
    }
    spike_conflict_at(notes, i, notes[i].x, d)
}

// ---------------------------------------------------------------- chart checks

fn issue(severity: Severity, t: f64, notes: Vec<usize>, code: &'static str, message: impl Into<String>, fix: Option<Fix>) -> Issue {
    Issue { severity, t, notes, code, message: message.into(), fix }
}

/// Everything wrong with one difficulty's notes (sorted by time), sorted by time.
pub fn check_chart(notes: &[Note], c: &Check) -> Vec<Issue> {
    let mut out = Vec::new();
    if notes.is_empty() {
        out.push(issue(Severity::Warning, 0.0, Vec::new(), "empty", t!("editor.val.empty"), None));
        return out;
    }
    check_lanes_and_times(notes, c, &mut out);
    check_overlaps(notes, &mut out);
    check_reach(notes, c, &mut out);
    check_slides(notes, c, &mut out);
    check_spikes(notes, c, &mut out);
    check_density(notes, c, &mut out);
    check_prisms(notes, c, &mut out);
    check_flips(notes, c, &mut out);
    check_flight(notes, c, &mut out);
    out.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.severity.cmp(&b.severity)));
    out
}

/// Balls off the lane, in the first second, after the end; slides without an end.
fn check_lanes_and_times(notes: &[Note], c: &Check, out: &mut Vec<Issue>) {
    for (i, n) in notes.iter().enumerate() {
        if n.x.abs() > 1.0 + 1e-4 || n.end_x.is_some_and(|e| e.abs() > 1.0 + 1e-4) {
            out.push(issue(Severity::Error, n.t, vec![i], "outside", t!("editor.val.outside"), Some(Fix::SetX(vec![(i, n.x.clamp(-1.0, 1.0))]))));
        }
        if n.t < EARLY {
            out.push(issue(Severity::Warning, n.t, vec![i], "early", t!("editor.val.early"), Some(Fix::Delete(vec![i]))));
        }
        if c.duration > 0.0 && n.end().max(n.t) > c.duration {
            out.push(issue(Severity::Error, n.t, vec![i], "late", t!("editor.val.late"), Some(Fix::Delete(vec![i]))));
        }
        if n.kind == NoteKind::Slide && !is_slide(n) {
            out.push(issue(Severity::Error, n.t, vec![i], "slide_end", t!("editor.val.slide_end"), None));
        }
    }
}

/// Catches landing at the same time (and spikes stacked on each other).
fn check_overlaps(notes: &[Note], out: &mut Vec<Issue>) {
    let mut i = 0;
    while i < notes.len() {
        let mut j = i + 1;
        while j < notes.len() && notes[j].t - notes[i].t < SAME_TIME {
            j += 1;
        }
        if j - i >= 2 {
            let catches: Vec<usize> = (i..j).filter(|&k| notes[k].kind.catchable()).collect();
            if catches.len() >= 2 {
                let msg = if catches.len() == 2 { t!("editor.val.overlap_two").to_string() } else { tn!("editor.val.overlap", catches.len()) };
                out.push(issue(Severity::Error, notes[i].t, catches.clone(), "overlap", msg, Some(Fix::Delete(catches[1..].to_vec()))));
            }
            let spikes: Vec<usize> = (i..j).filter(|&k| notes[k].kind == NoteKind::Spike).collect();
            let dups: Vec<usize> = spikes.iter().enumerate().filter(|&(a, &k)| spikes[..a].iter().any(|&m| (notes[m].x - notes[k].x).abs() < 0.02)).map(|(_, &k)| k).collect();
            if !dups.is_empty() {
                let mut all = vec![spikes[0]];
                all.extend(&dups);
                out.push(issue(Severity::Warning, notes[i].t, all, "overlap", t!("editor.val.spikes_same"), Some(Fix::Delete(dups))));
            }
        }
        i = j;
    }
}

/// Moves between consecutive catches (and along slides) the paddle can't make.
fn check_reach(notes: &[Note], c: &Check, out: &mut Vec<Issue>) {
    let d = c.diff;
    let catches: Vec<usize> = (0..notes.len()).filter(|&i| notes[i].kind.catchable()).collect();
    for w in catches.windows(2) {
        let (ia, ib) = (w[0], w[1]);
        let (a, b) = (&notes[ia], &notes[ib]);
        if b.t - a.t < SAME_TIME || b.t < a.end() {
            // Same time: "overlap"; inside a slide: "slide_cross".
            continue;
        }
        let dt = (b.t - a.end()) as f32;
        let from = leave_x(a);
        let dx = (b.x - from).abs();
        let allowed = comfort_reach(d, dt);
        let fix = || Some(Fix::SetX(vec![(ib, (from + (b.x - from).signum() * allowed * 0.999).clamp(-1.0, 1.0))]));
        if dx - catch_tol(d, a.kind) - catch_tol(d, b.kind) > max_travel(dt) {
            out.push(issue(Severity::Error, b.t, vec![ia, ib], "unreachable", t!("editor.val.unreachable", dx = format!("{dx:.2}"), dt = format!("{dt:.2}")), fix()));
        } else if dx > allowed && dx > catch_tol(d, b.kind) {
            out.push(issue(Severity::Warning, b.t, vec![ia, ib], "fast_move", t!("editor.val.fast_move", diff = d.name(), dx = format!("{dx:.2}"), dt = format!("{dt:.2}")), fix()));
        }
    }
    // Slides: following one at full dash, the paddle must never be off it for longer than the
    // slide forgives (Error); at the difficulty's speed it should stay within reach (Warning).
    for (i, n) in notes.iter().enumerate().filter(|(_, n)| is_slide(n)) {
        let tol = catch_tol(d, n.kind);
        if slide_follow(n, DASH_SPEED, tol).1 > SLIDE_GRACE {
            out.push(issue(Severity::Error, n.t, vec![i], "slide_fast", t!("editor.val.slide_too_fast"), None));
        } else if slide_follow(n, comfort_speed(d), tol).0 > tol {
            out.push(issue(Severity::Warning, n.t, vec![i], "slide_fast", t!("editor.val.slide_fast", diff = d.name()), None));
        }
    }
}

/// Balls landing while a slide is being ridden (away from the slide).
fn check_slides(notes: &[Note], c: &Check, out: &mut Vec<Issue>) {
    for (s, n) in notes.iter().enumerate().filter(|(_, n)| is_slide(n)) {
        let (t0, t1) = (n.t + 0.02, n.end() - 0.02);
        let cross: Vec<usize> = notes
            .iter()
            .enumerate()
            .filter(|(j, m)| *j != s && m.kind.catchable() && m.t > t0 && m.t < t1)
            // Right on the slide: the paddle catches both.
            .filter(|(_, m)| (m.x - n.slide_x(m.t)).abs() > catch_tol(c.diff, m.kind))
            .map(|(j, _)| j)
            .collect();
        if !cross.is_empty() {
            let msg = tn!("editor.val.slide_cross", cross.len());
            let mut all = vec![s];
            all.extend(&cross);
            out.push(issue(Severity::Warning, n.t, all, "slide_cross", msg, Some(Fix::Delete(cross))));
        }
    }
}

/// Spikes on the catch path.
fn check_spikes(notes: &[Note], c: &Check, out: &mut Vec<Issue>) {
    let d = c.diff;
    for i in (0..notes.len()).filter(|&i| notes[i].kind == NoteKind::Spike) {
        let Some(sev) = spike_conflict(notes, i, d) else { continue };
        // Fix: the generator's spot across the lane from the path, else the clear spot nearest
        // to where it is, else delete it.
        let path = {
            let mut c2 = notes.to_vec();
            c2.remove(i);
            let ts = notes[i].t;
            let prev = (0..c2.len()).filter(|&j| c2[j].kind.catchable() && c2[j].t <= ts).max_by(|&a, &b| c2[a].end().total_cmp(&c2[b].end()));
            let next = (0..c2.len()).find(|&j| c2[j].kind.catchable() && c2[j].t > ts);
            spike_path_x(&c2, prev, next, ts)
        };
        let ok = |x: f32| spike_conflict_at(notes, i, x, d).is_none();
        let across = if path > 0.0 { -0.7 } else { 0.7 };
        let fix = if ok(across) {
            Some(Fix::SetX(vec![(i, across)]))
        } else {
            let xs = notes[i].x;
            (0..=86)
                .map(|k| -LIM + 2.0 * LIM * k as f32 / 86.0)
                .filter(|&x| ok(x))
                .min_by(|a, b| (a - xs).abs().total_cmp(&(b - xs).abs()))
                .map(|x| Fix::SetX(vec![(i, x)]))
                .or(Some(Fix::Delete(vec![i])))
        };
        let (code, msg) = match sev {
            Severity::Error => ("spike_unavoidable", t!("editor.val.spike_unavoidable")),
            _ => ("spike_path", t!("editor.val.spike_path")),
        };
        out.push(issue(sev, notes[i].t, vec![i], code, msg, fix));
    }
}

/// Stretches denser than the difficulty's cap.
fn check_density(notes: &[Note], c: &Check, out: &mut Vec<Issue>) {
    let cap = nps_cap(c.diff) * DENSITY_WINDOW as f32;
    let w: Vec<f32> = notes.iter().map(|n| density_weight(n.kind)).collect();
    // Weighted count of the window starting at each ball.
    // (Weights are 0.5 / 1, exact in binary: the running sum doesn't drift.)
    let mut sums = vec![0.0f32; notes.len()];
    let mut k = 0;
    let mut run = 0.0f32;
    for i in 0..notes.len() {
        while k < notes.len() && notes[k].t < notes[i].t + DENSITY_WINDOW {
            run += w[k];
            k += 1;
        }
        sums[i] = run;
        run -= w[i];
    }
    // Merge overloaded windows into stretches.
    let mut i = 0;
    while i < notes.len() {
        if sums[i] <= cap + 1e-4 {
            i += 1;
            continue;
        }
        let start = notes[i].t;
        let mut end = start + DENSITY_WINDOW;
        let mut peak = sums[i];
        let mut j = i + 1;
        while j < notes.len() && notes[j].t < end {
            if sums[j] > cap + 1e-4 {
                end = end.max(notes[j].t + DENSITY_WINDOW);
                peak = peak.max(sums[j]);
            }
            j += 1;
        }
        let idx: Vec<usize> = (i..notes.len()).take_while(|&k| notes[k].t < end).collect();
        let del = thin_to_cap(notes, &idx, cap, c.beat(), c.offset);
        out.push(issue(
            Severity::Warning,
            start,
            idx.clone(),
            "density",
            t!("editor.val.density", diff = c.diff.name(), nps = format!("{:.1}", peak / DENSITY_WINDOW as f32), cap = nps_cap(c.diff)),
            (!del.is_empty()).then_some(Fix::Delete(del)),
        ));
        i = idx.last().map(|&k| k + 1).unwrap_or(i + 1);
    }
}

/// Which balls of a dense stretch to delete so every window fits the cap: the weakest (off the
/// beat, chains first) in the most crowded window, one at a time.
fn thin_to_cap(notes: &[Note], idx: &[usize], cap: f32, beat: f64, offset: f64) -> Vec<usize> {
    let mut alive = idx.to_vec();
    let mut del = Vec::new();
    loop {
        let mut worst: Option<(f32, usize, usize)> = None;
        for a in 0..alive.len() {
            let t0 = notes[alive[a]].t;
            let mut s = 0.0;
            let mut b = a;
            while b < alive.len() && notes[alive[b]].t < t0 + DENSITY_WINDOW {
                s += density_weight(notes[alive[b]].kind);
                b += 1;
            }
            if s > cap + 1e-4 && worst.is_none_or(|w| s > w.0) {
                worst = Some((s, a, b));
            }
        }
        let Some((_, a, b)) = worst else { break };
        let Some(k) = (a..b).max_by_key(|&k| (keep_priority(&notes[alive[k]], beat, offset), alive[k])) else { break };
        del.push(alive.remove(k));
    }
    del.sort_unstable();
    del
}

/// Prism groups the game can't split (a lone prism).
fn check_prisms(notes: &[Note], c: &Check, out: &mut Vec<Issue>) {
    let beat = c.beat();
    for g in prism_groups(notes, beat) {
        if g.len() >= 2 {
            continue;
        }
        let i = g.start;
        let run = i > 0 && notes[i - 1].kind == NoteKind::Prism && notes[i].t - notes[i - 1].t <= beat * 1.1;
        let msg = if run { t!("editor.val.prism_run") } else { t!("editor.val.prism_lone") };
        out.push(issue(Severity::Warning, notes[i].t, vec![i], "prism_lone", msg, None));
    }
}

/// The lane flips a level plays for difficulty `c.diff`: (start, end, quick theme flip).
/// show.json's quick flips play below ULTRA (splitscreen.rs: ULTRA has its own camera turns);
/// level.json Flip triggers play on the difficulties they name.
pub fn flip_windows(c: &Check) -> Vec<(f64, f64, bool)> {
    let quick: &[f64] = if c.diff == Difficulty::Ultra { &[] } else { &c.show.flips };
    let mut w: Vec<(f64, f64, bool)> = quick.iter().map(|&q| (q, q + QUICK_FLIP, true)).collect();
    for tr in &c.doc.triggers {
        let ld::Action::Flip { dur } = tr.then else { continue };
        if !tr.difficulties.is_empty() && !tr.difficulties.iter().any(|d| d.trim().eq_ignore_ascii_case(c.diff.name())) {
            continue;
        }
        // When it fires (datalevel.rs build_triggers; words, catches and misses can't be known).
        let occ: Vec<f64> = match &tr.when {
            ld::When::Time(t) => vec![*t],
            ld::When::Section(name) => {
                let name = name.trim();
                c.show.parts.iter().filter(|p| name == "*" || format!("{:?}", p.section).eq_ignore_ascii_case(name)).map(|p| p.t).collect()
            }
            ld::When::Kick => c.show.kicks.iter().map(|k| k.0).collect(),
            ld::When::Snare => c.show.snares.iter().map(|k| k.0).collect(),
            _ => Vec::new(),
        };
        let dur = dur.max(0.2);
        w.extend(occ.into_iter().filter(|t| tr.from.is_none_or(|f| *t >= f) && tr.until.is_none_or(|u| *t <= u)).map(|t| (t, t + dur, false)));
    }
    w.sort_by(|a, b| a.0.total_cmp(&b.0));
    w
}

/// Balls landing (or in the air) while the lane flips.
fn check_flips(notes: &[Note], c: &Check, out: &mut Vec<Issue>) {
    let approach = c.diff.approach();
    for (a, b, quick) in flip_windows(c) {
        // A theme flip is skipped when a ball lands within FLIP_MARGIN of it.
        let (la, lb) = if quick { (a - FLIP_MARGIN, b + FLIP_MARGIN) } else { (a, b) };
        let landing: Vec<usize> = (0..notes.len()).filter(|&i| notes[i].t <= lb && notes[i].end().max(notes[i].t) >= la).collect();
        if !landing.is_empty() {
            let msg = if quick { t!("editor.val.flip_quick") } else { t!("editor.val.flip_land") };
            out.push(issue(Severity::Warning, a, landing.clone(), "flip_land", msg, None));
        }
        let air: Vec<usize> = (0..notes.len()).filter(|&i| !landing.contains(&i) && notes[i].t > b && notes[i].t - notes[i].flight_time(approach) < b).collect();
        if !air.is_empty() {
            let msg = tn!("editor.val.flip_air", air.len());
            out.push(issue(Severity::Hint, a, air, "flip_air", msg, None));
        }
    }
}

/// Flight controls out of range, paths leaving the lane, flights too short to read, balls
/// overtaking each other.
fn check_flight(notes: &[Note], c: &Check, out: &mut Vec<Issue>) {
    let d = c.diff;
    let approach = d.approach();
    let out_of = |v: Option<f32>, r: (f32, f32)| v.is_some_and(|v| !(v >= r.0 - 1e-5 && v <= r.1 + 1e-5));
    for (i, n) in notes.iter().enumerate() {
        let mut bad = Vec::new();
        if out_of(n.from, FROM_RANGE) {
            bad.push("launch point");
        }
        if out_of(n.curve, CURVE_RANGE) {
            bad.push("curve");
        }
        if out_of(n.swing, SWING_RANGE) {
            bad.push("swing");
        }
        if n.bank.is_some_and(|b| b != 0.0 && b != 1.0 && b != -1.0) {
            bad.push("bank");
        }
        if out_of(n.arc, ARC_RANGE) {
            bad.push("arc");
        }
        if out_of(n.speed, SPEED_RANGE) {
            bad.push("speed");
        }
        if !bad.is_empty() {
            let name = |b: &str| match b {
                "launch point" => t!("editor.ins.launch"),
                "curve" => t!("editor.ins.curve"),
                "swing" => t!("editor.ins.swing"),
                "bank" => t!("editor.ins.wall_bounce"),
                "arc" => t!("editor.vp.h_lob_tip"),
                _ => t!("editor.tool.speed"),
            };
            let msg = match bad[..] {
                ["speed"] => t!("editor.val.speed_range").to_string(),
                ["arc"] => t!("editor.val.arc_range").to_string(),
                ["bank"] => t!("editor.val.bank_range").to_string(),
                [one] => t!("editor.val.out_of_range", what = name(one)),
                _ => t!("editor.val.path_range", list = bad.iter().map(|b| name(b)).collect::<Vec<_>>().join(", ")),
            };
            out.push(issue(Severity::Warning, n.t, vec![i], "flight_range", msg, Some(Fix::ClampFlight(vec![i]))));
        } else if n.has_flight() && transforms::leaves_lane(n, Some(d)) {
            out.push(issue(Severity::Warning, n.t, vec![i], "path_lane", t!("editor.val.path_lane"), Some(Fix::ClampFlight(vec![i]))));
        }
        let ft = n.flight_time(approach);
        if n.speed.is_some() && ft < MIN_FLIGHT {
            out.push(issue(Severity::Warning, n.t, vec![i], "speed_fast", t!("editor.val.speed_fast", secs = format!("{ft:.2}")), Some(Fix::ClearFlight(vec![i]))));
        }
    }
    // A later ball launched before an earlier one: they pass each other in the air.
    let mut reported = vec![false; notes.len()];
    for i in 0..notes.len() {
        let si = notes[i].t - notes[i].flight_time(approach);
        for j in i + 1..notes.len() {
            if notes[j].t - notes[i].t > approach / SPEED_RANGE.0 as f64 {
                break;
            }
            if reported[j] || (notes[i].speed.is_none() && notes[j].speed.is_none()) || notes[j].t - notes[i].t < SAME_TIME {
                continue;
            }
            if notes[j].t - notes[j].flight_time(approach) < si - 0.05 {
                reported[j] = true;
                out.push(issue(Severity::Hint, notes[i].t, vec![i, j], "overtake", t!("editor.val.overtake"), None));
            }
        }
    }
}

// ---------------------------------------------------------------- level.json checks

/// Display name of a layer: its name, else its id.
fn layer_label(l: &ld::Layer) -> String {
    if l.name.trim().is_empty() {
        l.id.clone()
    } else {
        l.name.clone()
    }
}

/// The props a pulse target has: camera, lane, stage, post or a layer id (None: no such target).
fn target_specs(doc: &LevelDoc, target: &str) -> Option<Vec<ld::PropSpec>> {
    match target {
        "camera" => Some(ld::CAMERA_PROPS.to_vec()),
        "lane" => Some(ld::LANE_PROPS.to_vec()),
        "stage" => Some(ld::STAGE_PROPS.to_vec()),
        "post" => Some(ld::POST_PROPS.to_vec()),
        id => doc.layer(id).map(|l| ld::layer_specs(l.kind)),
    }
}

/// Problems in level.json: missing pictures, triggers aimed at nothing, unused or missing
/// modulators, keys and times outside the song. Sorted by time; `notes` is empty.
pub fn check_doc(c: &Check) -> Vec<Issue> {
    let doc = c.doc;
    let mut out = Vec::new();
    let mut add = |sev, t: f64, code, msg: String| out.push(issue(sev, t.max(0.0), Vec::new(), code, msg, None));
    let in_song = |t: f64| t >= 0.0 && (c.duration <= 0.0 || t <= c.duration + 1e-6);

    // Layers.
    let mut ids = HashSet::new();
    for l in &doc.layers {
        let name = layer_label(l);
        if !ids.insert(l.id.as_str()) {
            add(Severity::Error, l.t_in, "layer_dup", t!("editor.val.layer_dup", id = l.id));
        }
        if l.kind == ld::LayerKind::Image {
            if l.asset.trim().is_empty() {
                add(Severity::Warning, l.t_in, "image_none", t!("editor.val.image_none", name = name));
            } else if !c.song_dir.join(l.asset.trim()).is_file() {
                add(Severity::Error, l.t_in, "image_missing", t!("editor.val.image_missing", file = l.asset.trim()));
            }
        }
        if (c.duration > 0.0 && l.t_in >= c.duration) || (l.t_out >= 0.0 && l.t_out <= l.t_in) {
            add(Severity::Hint, l.t_in, "layer_time", t!("editor.val.layer_time", name = name));
        }
    }

    // Tracks: keys inside the song, modulators that exist.
    let mod_ids: HashSet<&str> = doc.modulators.iter().map(|m| m.id.as_str()).collect();
    let mut used: HashSet<&str> = HashSet::new();
    let mut tracks: Vec<(String, &ld::Props)> = vec![(t!("editor.scene.camera").into(), &doc.camera), (t!("editor.scene.lane").into(), &doc.lane), (t!("editor.scene.stage").into(), &doc.stage), (t!("editor.scene.post").into(), &doc.post)];
    tracks.extend(doc.layers.iter().map(|l| (layer_label(l), &l.props)));
    for (target, props) in tracks {
        for (prop, tr) in props {
            for m in &tr.mods {
                used.insert(m.id.as_str());
                if !mod_ids.contains(m.id.as_str()) {
                    add(Severity::Warning, 0.0, "mod_missing", t!("editor.val.mod_missing", target = target, prop = super::panels::prop_label(prop), id = m.id));
                }
            }
            if let Some(k) = tr.keys.iter().find(|k| !in_song(k.t)) {
                add(Severity::Warning, k.t.min(c.duration.max(0.0)), "key_range", t!("editor.val.key_range", target = target, prop = super::panels::prop_label(prop), secs = format!("{:.2}", k.t)));
            }
        }
    }

    // Modulators.
    let mut seen = HashSet::new();
    for m in &doc.modulators {
        if !seen.insert(m.id.as_str()) {
            add(Severity::Warning, 0.0, "mod_dup", t!("editor.val.mod_dup", id = m.id));
        } else if !used.contains(m.id.as_str()) {
            add(Severity::Hint, 0.0, "mod_unused", t!("editor.val.mod_unused", id = m.id));
        }
    }

    // Triggers.
    for tr in &doc.triggers {
        let t = match tr.when {
            ld::When::Time(t) => t,
            _ => tr.from.unwrap_or(0.0),
        };
        if let ld::When::Time(t) = tr.when {
            if !in_song(t) {
                add(Severity::Warning, t.min(c.duration.max(0.0)), "trigger_time", t!("editor.val.trigger_time", secs = format!("{t:.2}")));
            }
        }
        if let ld::When::Section(name) = &tr.when {
            let name = name.trim();
            if name != "*" && !c.show.parts.iter().any(|p| format!("{:?}", p.section).eq_ignore_ascii_case(name)) {
                add(Severity::Hint, t, "trigger_section", t!("editor.val.trigger_section", name = name));
            }
        }
        for d in &tr.difficulties {
            if !Difficulty::WITH_ULTRA.iter().any(|x| x.name().eq_ignore_ascii_case(d.trim())) {
                add(Severity::Warning, t, "trigger_diff", t!("editor.val.trigger_diff", diff = d));
            }
        }
        match &tr.then {
            ld::Action::Fx { fx, .. } => {
                if serde_json::from_value::<Fx>(serde_json::Value::String(fx.trim().to_ascii_lowercase())).is_err() {
                    add(Severity::Warning, t, "trigger_fx", t!("editor.val.trigger_fx", fx = fx));
                }
            }
            ld::Action::Burst { layer, .. } => match doc.layer(layer) {
                None => add(Severity::Error, t, "trigger_layer", t!("editor.val.burst_missing", layer = layer)),
                Some(l) if l.kind != ld::LayerKind::Particles => add(Severity::Warning, t, "trigger_kind", t!("editor.val.burst_kind", layer = layer_label(l))),
                _ => {}
            },
            ld::Action::Pulse { target, prop, .. } => match target_specs(doc, target) {
                None => add(Severity::Error, t, "trigger_layer", t!("editor.val.pulse_missing", layer = target)),
                Some(specs) if !specs.iter().any(|s| s.0 == prop) => add(Severity::Warning, t, "trigger_prop", t!("editor.val.pulse_prop", prop = prop, target = target)),
                _ => {}
            },
            ld::Action::CameraKick { .. } | ld::Action::Flip { .. } => {}
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.severity.cmp(&b.severity)));
    out
}

// ---------------------------------------------------------------- fixes

/// Apply a fix. Indices refer to the notes as they were checked; the notes stay sorted.
pub fn apply_fix(notes: &mut Vec<Note>, fix: &Fix) {
    match fix {
        Fix::Delete(idx) => {
            let mut gone = vec![false; notes.len()];
            for &i in idx {
                if let Some(g) = gone.get_mut(i) {
                    *g = true;
                }
            }
            let mut k = 0;
            notes.retain(|_| {
                k += 1;
                !gone[k - 1]
            });
        }
        Fix::SetX(v) => {
            for &(i, x) in v {
                if let Some(n) = notes.get_mut(i) {
                    if x.is_finite() {
                        n.x = x.clamp(-1.0, 1.0);
                    }
                    n.end_x = n.end_x.map(|e| e.clamp(-1.0, 1.0));
                }
            }
        }
        Fix::SetT(v) => {
            for &(i, t) in v {
                if let Some(n) = notes.get_mut(i).filter(|_| t.is_finite()) {
                    let d = t.max(0.0) - n.t;
                    n.t += d;
                    n.end_t = n.end_t.map(|e| e + d);
                }
            }
            transforms::sort_notes(notes);
        }
        Fix::ClearFlight(idx) => {
            for &i in idx {
                if let Some(n) = notes.get_mut(i) {
                    (n.from, n.curve, n.swing, n.bank, n.arc, n.speed) = (None, None, None, None, None, None);
                }
            }
        }
        Fix::ClampFlight(idx) => {
            for &i in idx {
                if let Some(n) = notes.get_mut(i) {
                    transforms::fit_flight(n, None);
                }
            }
        }
    }
}

/// Apply every fix of `issues` (Fix all): they are re-checked one at a time, so indices stay
/// right as balls are deleted. Returns how many fixes were applied.
pub fn fix_all(notes: &mut Vec<Note>, c: &Check, severity: Severity) -> usize {
    let mut done = 0;
    // Each pass applies the first fixable issue and checks again; a fix that changes nothing
    // (or keeps coming back) ends the loop.
    for _ in 0..notes.len() * 4 + 16 {
        let issues = check_chart(notes, c);
        let Some(fix) = issues.iter().filter(|i| i.severity <= severity).find_map(|i| i.fix.clone()) else { break };
        let before = notes.clone();
        apply_fix(notes, &fix);
        if *notes == before {
            break;
        }
        done += 1;
    }
    done
}

#[cfg(test)]
pub(super) mod tests_support {
    use super::*;

    pub fn check_with(notes: &[Note], d: Difficulty, show: &Show, doc: &LevelDoc) -> Vec<Issue> {
        let c = Check { diff: d, duration: 1000.0, bpm: 120.0, offset: 0.0, show, doc, song_dir: Path::new(".") };
        check_chart(notes, &c)
    }

    pub fn check(notes: &[Note], d: Difficulty) -> Vec<Issue> {
        check_with(notes, d, &Show::default(), &LevelDoc::new())
    }

    pub fn errors(notes: &[Note], d: Difficulty) -> Vec<Issue> {
        check(notes, d).into_iter().filter(|i| i.severity == Severity::Error).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::{check, check_with};
    use super::*;
    use crate::show::{Part, Section};

    fn n(t: f64, x: f32) -> Note {
        Note::new(t, x, NoteKind::Tap)
    }

    fn k(t: f64, x: f32, kind: NoteKind) -> Note {
        Note::new(t, x, kind)
    }

    fn slide(t: f64, x: f32, et: f64, ex: f32) -> Note {
        Note { end_t: Some(et), end_x: Some(ex), ..Note::new(t, x, NoteKind::Slide) }
    }

    fn codes(v: &[Issue]) -> Vec<&'static str> {
        v.iter().map(|i| i.code).collect()
    }

    fn find<'a>(v: &'a [Issue], code: &str) -> Option<&'a Issue> {
        v.iter().find(|i| i.code == code)
    }

    /// A calm, valid line of balls.
    fn calm() -> Vec<Note> {
        (0..16).map(|i| n(2.0 + i as f64 * 0.5, if i % 2 == 0 { -0.2 } else { 0.2 })).collect()
    }

    #[test]
    fn clean_chart_has_no_issues() {
        for d in Difficulty::WITH_ULTRA {
            assert!(check(&calm(), d).is_empty(), "{d:?}: {:?}", check(&calm(), d));
        }
    }

    #[test]
    fn empty_difficulty() {
        let v = check(&[], Difficulty::Hard);
        assert_eq!(codes(&v), vec!["empty"]);
        assert_eq!(v[0].severity, Severity::Warning);
    }

    #[test]
    fn same_time_overlaps() {
        let mut v = calm();
        v.insert(4, n(3.505, 0.6));
        let is = check(&v, Difficulty::Expert);
        let o = find(&is, "overlap").unwrap();
        assert_eq!(o.severity, Severity::Error);
        assert_eq!(o.notes, vec![3, 4]);
        assert_eq!(o.fix, Some(Fix::Delete(vec![4])));
        assert_eq!(o.message, "Two balls land at the same time");
        apply_fix(&mut v, o.fix.as_ref().unwrap());
        assert_eq!(v, calm());
        // A spike next to a catch at the same time is a pattern, not an overlap; stacked
        // spikes are.
        let mut w = calm();
        w.insert(1, k(2.0, 0.8, NoteKind::Spike));
        assert!(find(&check(&w, Difficulty::Expert), "overlap").is_none());
        w.insert(2, k(2.004, 0.8, NoteKind::Spike));
        let is = check(&w, Difficulty::Expert);
        let o = find(&is, "overlap").unwrap();
        assert_eq!(o.fix, Some(Fix::Delete(vec![2])));
    }

    #[test]
    fn reach_uses_the_paddle_rules() {
        // Dash numbers.
        assert!(dash_reach(0.0).abs() < 1e-6);
        assert!((dash_reach(0.5) - 4.6 * (0.5 - (1.0 - (-5.0f32).exp()) / 10.0)).abs() < 1e-5);
        assert!(dash_reach(1.0) > dash_reach(0.5));
        // Across the whole lane in 0.15 s: impossible even with dash.
        let v = vec![n(2.0, -0.9), n(2.15, 0.9)];
        let is = check(&v, Difficulty::Expert);
        let e = find(&is, "unreachable").unwrap();
        assert_eq!((e.severity, e.notes.clone()), (Severity::Error, vec![0, 1]));
        // The fix brings it within the difficulty's limit.
        let mut w = v.clone();
        apply_fix(&mut w, e.fix.as_ref().unwrap());
        assert!(find(&check(&w, Difficulty::Expert), "unreachable").is_none());
        assert!(find(&check(&w, Difficulty::Expert), "fast_move").is_none());
        // A move that's fine on EXPERT is too fast for EASY.
        let v = vec![n(2.0, -0.6), n(2.5, 0.6)];
        assert!(find(&check(&v, Difficulty::Expert), "fast_move").is_none());
        let is = check(&v, Difficulty::Easy);
        let f = find(&is, "fast_move").unwrap();
        assert_eq!(f.severity, Severity::Warning);
        assert!(f.message.contains("EASY"));
        // ULTRA is made for dashing.
        let v = vec![n(2.0, -0.27), n(2.12, 0.27)];
        assert!(find(&check(&v, Difficulty::Expert), "fast_move").is_some());
        assert!(find(&check(&v, Difficulty::Ultra), "fast_move").is_none());
        // Inside the paddle's reach already: no move needed, however little time.
        let v = vec![slide(2.0, 0.0, 3.0, 0.3), n(3.02, 0.52)];
        assert!(check(&v, Difficulty::Expert).is_empty());
        // Spikes don't count as catches; slides are left from their end.
        let v = vec![slide(2.0, -0.8, 3.0, 0.6), k(3.05, -0.8, NoteKind::Spike), n(3.2, 0.7)];
        let is = check(&v, Difficulty::Hard);
        assert!(find(&is, "unreachable").is_none() && find(&is, "fast_move").is_none(), "{is:?}");
        // The width matters: EASY's wide paddle reaches what ULTRA's can't (1.2 across in
        // 0.1 s: 4.6 x 0.14 = 0.64 of travel; EASY needs 1.2 - 2 x 0.362, ULTRA 1.2 - 2 x 0.232).
        let v = vec![n(2.0, -0.6), n(2.1, 0.6)];
        assert!(find(&check(&v, Difficulty::Easy), "unreachable").is_none());
        assert!(find(&check(&v, Difficulty::Ultra), "unreachable").is_some());
        assert!((max_travel(0.1) - 4.6 * 0.14).abs() < 1e-5);
    }

    #[test]
    fn slide_speed_and_crossings() {
        // Across the lane in 0.1 s: too fast, but over before the slide's 0.16 s grace runs out.
        let v = vec![slide(2.0, -1.0, 2.1, 1.0)];
        assert_eq!(find(&check(&v, Difficulty::Expert), "slide_fast").unwrap().severity, Severity::Warning);
        // Across the lane and back, for real: the paddle can't stay on it.
        let (lag, off) = slide_follow(&slide(2.0, -1.0, 2.3, 1.0), DASH_SPEED, 0.25);
        assert!(lag > 0.25 && off > 0.0);
        let (lag, off) = slide_follow(&slide(2.0, -1.0, 3.0, 1.0), DASH_SPEED, 0.25);
        assert!(lag < 0.25 && off == 0.0);
        let v = vec![slide(2.0, -0.6, 2.5, 0.6)];
        assert_eq!(find(&check(&v, Difficulty::Easy), "slide_fast").unwrap().severity, Severity::Warning);
        assert!(find(&check(&v, Difficulty::Expert), "slide_fast").is_none());
        // A ball landing away from a slide while it's ridden.
        let mut v = vec![slide(2.0, -0.5, 4.0, 0.5), n(3.0, -0.8), n(3.5, 0.2), n(5.0, 0.5)];
        let is = check(&v, Difficulty::Normal);
        let s = find(&is, "slide_cross").unwrap();
        // 3.5 is right on the slide (slide_x(3.5) ~ 0.34), so only 3.0 crosses.
        assert_eq!(s.notes, vec![0, 1]);
        apply_fix(&mut v, s.fix.as_ref().unwrap());
        assert_eq!(v.len(), 3);
        assert!(find(&check(&v, Difficulty::Normal), "slide_cross").is_none());
        // A slide without an end.
        let v = vec![Note { end_t: Some(1.5), end_x: Some(0.0), ..k(2.0, 0.0, NoteKind::Slide) }];
        assert!(find(&check(&v, Difficulty::Normal), "slide_end").is_some());
    }

    #[test]
    fn spikes_on_the_catch_path() {
        // Right on a catch, at the same moment: every spot that catches it is under the spike
        // (the spike's reach, paddle_half + 0.07, covers the catch reach, paddle_half + 0.062).
        let mut v = vec![n(2.0, 0.0), k(2.0, 0.0, NoteKind::Spike), n(2.5, 0.3)];
        let is = check(&v, Difficulty::Expert);
        let s = find(&is, "spike_unavoidable").unwrap();
        assert_eq!((s.severity, s.notes.clone()), (Severity::Error, vec![1]));
        assert_eq!(s.fix, Some(Fix::SetX(vec![(1, 0.7)])));
        apply_fix(&mut v, s.fix.as_ref().unwrap());
        let is = check(&v, Difficulty::Expert);
        assert!(find(&is, "spike_unavoidable").is_none() && find(&is, "spike_path").is_none(), "{is:?}");
        // A tenth of a second later the paddle can just slip past it, catching at its edge:
        // a trap, not impossible.
        let v = vec![n(2.0, 0.0), k(2.1, 0.0, NoteKind::Spike), n(2.2, 0.0)];
        let is = check(&v, Difficulty::Expert);
        assert!(find(&is, "spike_unavoidable").is_none());
        assert_eq!(find(&is, "spike_path").unwrap().severity, Severity::Warning);
        // On the straight path, soon after a catch: avoidable, but a trap.
        let mut v = vec![n(2.0, -0.6), k(2.2, -0.4, NoteKind::Spike), n(3.0, 0.6)];
        let is = check(&v, Difficulty::Hard);
        let s = find(&is, "spike_path").unwrap();
        assert_eq!(s.severity, Severity::Warning);
        apply_fix(&mut v, s.fix.as_ref().unwrap());
        assert!(check(&v, Difficulty::Hard).iter().all(|i| !i.code.starts_with("spike")));
        // Far from the path or far in time: fine.
        assert!(check(&[n(2.0, -0.6), k(2.2, 0.7, NoteKind::Spike), n(3.0, -0.6)], Difficulty::Hard).iter().all(|i| !i.code.starts_with("spike")));
        assert!(check(&[n(2.0, -0.6), k(3.0, 0.0, NoteKind::Spike), n(4.0, 0.6)], Difficulty::Hard).iter().all(|i| !i.code.starts_with("spike")));
        // On a slide being ridden: dodging means leaving it (it forgives 0.16 s), so a trap.
        let v = vec![slide(2.0, 0.0, 3.0, 0.0), k(2.5, 0.0, NoteKind::Spike)];
        let is = check(&v, Difficulty::Expert);
        assert_eq!(find(&is, "spike_path").unwrap().notes, vec![1]);
        // No catches at all: nothing to be in the way of.
        assert!(check(&[k(2.0, 0.0, NoteKind::Spike)], Difficulty::Expert).is_empty());
    }

    #[test]
    fn early_late_and_off_lane() {
        let mut v = calm();
        v.insert(0, n(0.5, 0.0));
        v.push(n(1200.0, 0.0));
        v.push(Note { x: 1.4, ..n(1201.0, 0.0) });
        let is = check(&v, Difficulty::Normal);
        assert_eq!(find(&is, "early").unwrap().notes, vec![0]);
        assert_eq!(find(&is, "late").unwrap().severity, Severity::Error);
        let o = find(&is, "outside").unwrap();
        assert_eq!(o.fix, Some(Fix::SetX(vec![(18, 1.0)])));
        // Sorted by time.
        assert!(is.windows(2).all(|w| w[0].t <= w[1].t));
    }

    #[test]
    fn density_over_the_cap() {
        // 16ths at 120 BPM for 4 s: 8 balls/s.
        let mut v: Vec<Note> = (0..32).map(|i| n(2.0 + i as f64 * 0.125, if i % 2 == 0 { -0.05 } else { 0.05 })).collect();
        assert!(find(&check(&v, Difficulty::Expert), "density").is_none());
        let is = check(&v, Difficulty::Hard);
        let d = find(&is, "density").unwrap();
        assert!(d.message.contains("8.0") && d.message.contains("limit 7"), "{}", d.message);
        assert_eq!(d.notes.len(), 32);
        apply_fix(&mut v, d.fix.as_ref().unwrap());
        assert!(find(&check(&v, Difficulty::Hard), "density").is_none());
        // The weakest go first: the downbeats stay.
        for t in [2.0, 4.0] {
            assert!(v.iter().any(|m| (m.t - t).abs() < 1e-9));
        }
        assert!(v.len() >= 26);
        // Chains count half.
        let c: Vec<Note> = (0..32).map(|i| k(2.0 + i as f64 * 0.125, 0.0, NoteKind::Chain)).collect();
        assert!(find(&check(&c, Difficulty::Normal), "density").is_none());
        assert!(find(&check(&c, Difficulty::Easy), "density").is_some());
    }

    #[test]
    fn prism_groups_like_the_game() {
        let p = |t: f64, x: f32| k(t, x, NoteKind::Prism);
        let v = vec![p(2.0, 0.0), p(2.5, 0.2), n(4.0, 0.0), p(6.0, 0.0), n(8.0, 0.0)];
        let g = prism_groups(&v, 0.5);
        assert_eq!(g, vec![0..2, 3..4]);
        let is = check(&v, Difficulty::Hard);
        let lone: Vec<_> = is.iter().filter(|i| i.code == "prism_lone").collect();
        assert_eq!(lone.len(), 1);
        assert_eq!(lone[0].notes, vec![3]);
        // Four in a row: 3 + 1.
        let v: Vec<Note> = (0..4).map(|i| p(2.0 + i as f64 * 0.25, 0.1 * i as f32)).collect();
        let is = check(&v, Difficulty::Hard);
        let l = find(&is, "prism_lone").unwrap();
        assert_eq!(l.notes, vec![3]);
        assert!(l.message.starts_with("Fourth"));
        // Too far apart (over 1.1 beats): two lone prisms.
        let v = vec![p(2.0, 0.0), p(2.6, 0.0)];
        assert_eq!(check(&v, Difficulty::Hard).iter().filter(|i| i.code == "prism_lone").count(), 2);
    }

    #[test]
    fn flips_over_balls() {
        let mut show = Show::default();
        show.flips = vec![5.0];
        show.parts = vec![Part { t: 8.0, end: 12.0, section: Section::Drop }];
        let mut doc = LevelDoc::new();
        doc.triggers.push(ld::Trigger { when: ld::When::Section("drop".into()), then: ld::Action::Flip { dur: 1.0 }, from: None, until: None, difficulties: vec![] });
        doc.triggers.push(ld::Trigger { when: ld::When::Time(20.0), then: ld::Action::Flip { dur: 1.0 }, from: None, until: None, difficulties: vec!["easy".into()] });
        // A ball 0.1 s after the quick flip ends (inside its margin), one landing in the drop
        // flip, one just after it (in the air during it), one under the EASY-only flip.
        let v = vec![n(2.0, 0.0), n(5.6, 0.0), n(8.5, 0.0), n(9.4, 0.0), n(20.5, 0.0), n(30.0, 0.0)];
        let is = check_with(&v, Difficulty::Hard, &show, &doc);
        let land: Vec<_> = is.iter().filter(|i| i.code == "flip_land").collect();
        assert_eq!(land.len(), 2, "{is:?}");
        assert_eq!(land[0].notes, vec![1]);
        assert!(land[0].message.contains("skipped"));
        assert_eq!(land[1].notes, vec![2]);
        let air = is.iter().find(|i| i.code == "flip_air" && i.t == 8.0).unwrap();
        assert_eq!((air.severity, air.notes.clone()), (Severity::Hint, vec![3]));
        // On EASY the timed flip fires too.
        let is = check_with(&v, Difficulty::Easy, &show, &doc);
        assert_eq!(is.iter().filter(|i| i.code == "flip_land").count(), 3);
        // ULTRA doesn't play the theme's quick flips.
        let is = check_with(&v, Difficulty::Ultra, &show, &doc);
        assert!(!is.iter().any(|i| i.code == "flip_land" && i.t == 5.0));
    }

    #[test]
    fn flight_paths_and_speeds() {
        let mut v = calm();
        v[2].curve = Some(1.4);
        v[2].from = Some(0.9);
        v[4].speed = Some(5.0);
        v[6].arc = Some(2.0);
        v[6].bank = Some(0.5);
        v[8].speed = Some(3.0);
        let is = check(&v, Difficulty::Expert);
        assert_eq!(find(&is, "path_lane").unwrap().notes, vec![2]);
        let r: Vec<_> = is.iter().filter(|i| i.code == "flight_range").collect();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].message, "Speed out of range (0.4 to 3)");
        assert_eq!(r[1].message, "Path settings out of range: Wall bounce, Lob height");
        // 0.96 s / 3 = 0.32 s in the air.
        assert!(is.iter().any(|i| i.code == "speed_fast" && i.notes == vec![8]));
        // The 3x ball at 4.0 launches after the plain one landing at 4.5: they pass in the air.
        assert!(is.iter().any(|i| i.code == "overtake" && i.notes == vec![4, 5]));
        for i in is.iter().filter(|i| i.code == "path_lane" || i.code == "flight_range") {
            apply_fix(&mut v, i.fix.as_ref().unwrap());
        }
        let is = check(&v, Difficulty::Expert);
        assert!(find(&is, "path_lane").is_none() && find(&is, "flight_range").is_none(), "{is:?}");
        // ClearFlight.
        apply_fix(&mut v, &Fix::ClearFlight(vec![2, 4, 6, 8]));
        assert!(v.iter().all(|m| !m.has_flight()));
        assert!(check(&v, Difficulty::Expert).is_empty());
    }

    #[test]
    fn fixes_keep_notes_sorted() {
        let mut v = calm();
        apply_fix(&mut v, &Fix::SetT(vec![(0, 9.9), (1, f64::NAN)]));
        assert!(v.windows(2).all(|w| w[0].t <= w[1].t));
        assert_eq!(v.len(), 16);
        apply_fix(&mut v, &Fix::Delete(vec![0, 0, 99]));
        assert_eq!(v.len(), 15);
        apply_fix(&mut v, &Fix::SetX(vec![(0, 3.0)]));
        assert_eq!(v[0].x, 1.0);
        let mut s = vec![slide(2.0, 0.0, 3.0, 0.5)];
        apply_fix(&mut s, &Fix::SetT(vec![(0, 4.0)]));
        assert_eq!(s[0].end_t, Some(5.0));
        assert_eq!(Fix::Delete(vec![1, 2]).label(), "Delete 2 balls");
        assert_eq!(Fix::SetX(vec![(1, 0.0)]).label(), "Move ball");
    }

    #[test]
    fn fix_all_clears_what_it_can() {
        let mut v = calm();
        v.insert(4, n(3.505, 0.6));
        v.push(n(2000.0, 0.0));
        v[5].speed = Some(9.0);
        let (show, doc) = (Show::default(), LevelDoc::new());
        let c = Check { diff: Difficulty::Normal, duration: 1000.0, bpm: 120.0, offset: 0.0, show: &show, doc: &doc, song_dir: Path::new(".") };
        let n = fix_all(&mut v, &c, Severity::Warning);
        assert!(n >= 3);
        assert!(check_chart(&v, &c).iter().all(|i| i.fix.is_none()), "{:?}", check_chart(&v, &c));
    }

    #[test]
    fn grid_levels() {
        let b = 0.5;
        assert_eq!(grid_level(2.0, b, 0.0), 0);
        assert_eq!(grid_level(2.5, b, 0.0), 1);
        assert_eq!(grid_level(2.25, b, 0.0), 2);
        assert_eq!(grid_level(2.125, b, 0.0), 3);
        assert_eq!(grid_level(2.06, b, 0.0), 4);
        assert_eq!(grid_level(2.1, b, 0.1), 0);
        assert_eq!(grid_level(-2.0, b, 0.0), 0);
        assert_eq!(grid_level(1.0, 0.0, 0.0), 4);
        assert_eq!(keep_priority(&k(2.125, 0.0, NoteKind::Comet), b, 0.0), (0, 0));
        assert!(window_peak(&[(1.0, 1.0), (2.5, 1.0), (2.9, 0.5), (3.5, 1.0)], 2.9) == 2.5);
    }

    #[test]
    fn document_checks() {
        let mut doc = LevelDoc::new();
        let img = |id: &str, asset: &str| ld::Layer { id: id.into(), name: String::new(), kind: ld::LayerKind::Image, asset: asset.into(), ..Default::default() };
        doc.layers.push(img("bg", "Cargo.toml"));
        doc.layers.push(img("logo", "nope/missing.png"));
        doc.layers.push(img("empty", ""));
        doc.layers.push(ld::Layer { id: "bg".into(), kind: ld::LayerKind::Text, t_in: 5.0, t_out: 4.0, ..Default::default() });
        doc.layers.push(ld::Layer { id: "sparks".into(), name: "Sparks".into(), kind: ld::LayerKind::Particles, ..Default::default() });
        let mut cam = ld::Track::constant(ld::Value::F(1.0));
        cam.keys.push(ld::Key { t: -1.0, v: ld::Value::F(1.0), ease: ld::Ease::Linear });
        cam.mods.push(ld::ModRef { id: "ghost".into(), amount: 0.2 });
        doc.camera.insert("zoom".into(), cam);
        let mut glow = ld::Track::constant(ld::Value::F(0.0));
        glow.mods.push(ld::ModRef { id: "kick".into(), amount: 1.0 });
        glow.keys.push(ld::Key { t: 500.0, v: ld::Value::F(1.0), ease: ld::Ease::Linear });
        doc.layers[4].props.insert("glow".into(), glow);
        doc.modulators.push(ld::Modulator { id: "kick".into(), source: ld::Source::Kick, attack: 0.0, decay: 0.2 });
        doc.modulators.push(ld::Modulator { id: "idle".into(), source: ld::Source::Bass, attack: 0.0, decay: 0.2 });
        let trig = |when, then| ld::Trigger { when, then, from: None, until: None, difficulties: vec![] };
        doc.triggers.push(trig(ld::When::Kick, ld::Action::Burst { layer: "sparks".into(), count: 4 }));
        doc.triggers.push(trig(ld::When::Kick, ld::Action::Burst { layer: "gone".into(), count: 4 }));
        doc.triggers.push(trig(ld::When::Kick, ld::Action::Burst { layer: "logo".into(), count: 4 }));
        doc.triggers.push(trig(ld::When::Time(10.0), ld::Action::Pulse { target: "camera".into(), prop: "zoom".into(), delta: 0.1, dur: 0.3 }));
        doc.triggers.push(trig(ld::When::Time(11.0), ld::Action::Pulse { target: "camera".into(), prop: "zoomz".into(), delta: 0.1, dur: 0.3 }));
        doc.triggers.push(trig(ld::When::Time(12.0), ld::Action::Pulse { target: "nobody".into(), prop: "x".into(), delta: 0.1, dur: 0.3 }));
        doc.triggers.push(trig(ld::When::Time(13.0), ld::Action::Pulse { target: "sparks".into(), prop: "rate".into(), delta: 5.0, dur: 0.3 }));
        doc.triggers.push(trig(ld::When::Time(900.0), ld::Action::Fx { fx: "Flash".into(), dur: 0.2 }));
        doc.triggers.push(trig(ld::When::Time(14.0), ld::Action::Fx { fx: "sparkle".into(), dur: 0.2 }));
        doc.triggers.push(trig(ld::When::Section("drop".into()), ld::Action::CameraKick { shake: 1.0, zoom: 0.1 }));
        let mut t = trig(ld::When::Time(15.0), ld::Action::Flip { dur: 1.0 });
        t.difficulties = vec!["insane".into()];
        doc.triggers.push(t);
        let show = Show::default();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let c = Check { diff: Difficulty::Hard, duration: 300.0, bpm: 120.0, offset: 0.0, show: &show, doc: &doc, song_dir: dir };
        let is = check_doc(&c);
        let has = |code: &str, frag: &str| is.iter().any(|i| i.code == code && i.message.contains(frag) && i.notes.is_empty());
        assert!(has("image_missing", "nope/missing.png"), "{is:?}");
        assert!(!is.iter().any(|i| i.message.contains("Cargo.toml")));
        assert!(has("image_none", "empty"));
        assert!(has("layer_dup", "bg"));
        assert!(has("layer_time", "bg"));
        assert!(has("key_range", "Camera Zoom at -1.00"));
        assert!(has("key_range", "Sparks Glow at 500.00"));
        assert!(has("mod_missing", "ghost"));
        assert!(has("mod_unused", "idle"));
        assert!(!is.iter().any(|i| i.code == "mod_unused" && i.message.contains("kick")));
        assert!(has("trigger_layer", "gone"));
        assert!(has("trigger_kind", "logo"));
        assert!(has("trigger_prop", "zoomz"));
        assert!(has("trigger_layer", "nobody"));
        assert!(!is.iter().any(|i| i.message.contains("\"rate\"") || i.message.contains("\"zoom\"")));
        assert!(has("trigger_time", "900"));
        assert!(has("trigger_fx", "sparkle"));
        assert!(!is.iter().any(|i| i.message.contains("Flash")));
        assert!(has("trigger_section", "drop"));
        assert!(has("trigger_diff", "insane"));
        assert!(is.windows(2).all(|w| w[0].t <= w[1].t));
        assert_eq!(is.iter().filter(|i| i.severity == Severity::Error).count(), 4);
        // A clean document has nothing to say.
        let empty = LevelDoc::new();
        let c = Check { doc: &empty, ..c };
        assert!(check_doc(&c).is_empty());
    }
}
