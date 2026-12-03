//! Selection transforms: pure functions over one difficulty's notes (sorted by time).
//!
//! Every transform takes the selection as indices into the notes (any order, repeats and
//! out-of-range indices ignored), keeps the Vec sorted by time and returns the new selection:
//! where the affected notes are after re-sorting. An empty selection changes nothing and
//! returns nothing.
//!
//! The path checks the Studio needs (does a path leave the lane, fit a path inside it) live
//! here too, next to the path presets that use them, on top of chart.rs's flight maths.

use super::validate;
use crate::chart::{flight_pos, Difficulty, Flight, Note, NoteKind, ARC_RANGE, CURVE_RANGE, FROM_RANGE, LIM, PADDLE_SPEED, RAIL, SPEED_RANGE, SWING_RANGE};
use crate::util::Rng;

// ---------------------------------------------------------------- helpers

/// Valid selection indices, ascending, without repeats.
pub fn clean_sel(notes: &[Note], sel: &[usize]) -> Vec<usize> {
    let mut s: Vec<usize> = sel.iter().copied().filter(|&i| i < notes.len()).collect();
    s.sort_unstable();
    s.dedup();
    s
}

/// Stable sort by time (equal times keep their order).
pub fn sort_notes(notes: &mut [Note]) {
    notes.sort_by(|a, b| a.t.total_cmp(&b.t));
}

/// Sort by time (stable) and return the new indices of the `marked` notes, ascending.
fn resort(notes: &mut Vec<Note>, marked: &[usize]) -> Vec<usize> {
    let mut flags = vec![false; notes.len()];
    for &i in marked {
        if let Some(f) = flags.get_mut(i) {
            *f = true;
        }
    }
    let mut tagged: Vec<(Note, bool)> = notes.drain(..).zip(flags).collect();
    tagged.sort_by(|a, b| a.0.t.total_cmp(&b.0.t));
    let mut out = Vec::new();
    for (i, (n, f)) in tagged.into_iter().enumerate() {
        if f {
            out.push(i);
        }
        notes.push(n);
    }
    out
}

/// Negate without producing -0.0 (which would save as "-0").
fn neg(v: f32) -> f32 {
    if v == 0.0 {
        0.0
    } else {
        -v
    }
}

/// Whether a note is a slide with a usable end.
pub fn is_slide(n: &Note) -> bool {
    n.kind == NoteKind::Slide && n.end_x.is_some() && n.end_t.is_some_and(|e| e > n.t)
}

/// Where the paddle is when it lets go of a ball: the slide's end, else the landing spot.
pub fn leave_x(n: &Note) -> f32 {
    n.slide_x(n.end())
}

/// Move a note in time, its slide end with it.
fn shift_t(n: &mut Note, dt: f64) {
    n.t += dt;
    if let Some(e) = n.end_t.as_mut() {
        *e += dt;
    }
}

/// Move a note's landing to `x`, its slide end by the same amount (kept on the lane).
fn move_x(n: &mut Note, x: f32) {
    let d = x - n.x;
    n.x = x;
    if let Some(e) = n.end_x.as_mut() {
        *e = (*e + d).clamp(-1.0, 1.0);
    }
}

// ---------------------------------------------------------------- lanes and times

/// Mirror across the middle of the lane: landing, slide end and every sideways flight control.
pub fn mirror(notes: &mut Vec<Note>, sel: &[usize]) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    for &i in &s {
        let n = &mut notes[i];
        n.x = neg(n.x);
        n.end_x = n.end_x.map(neg);
        n.from = n.from.map(neg);
        n.curve = n.curve.map(neg);
        n.swing = n.swing.map(neg);
        n.bank = n.bank.map(neg);
    }
    s
}

/// Play the selection backwards inside its own span (first landing to last slide end). Slides
/// keep their length; their start and end swap.
pub fn reverse(notes: &mut Vec<Note>, sel: &[usize]) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.is_empty() {
        return s;
    }
    let t0 = s.iter().map(|&i| notes[i].t).fold(f64::INFINITY, f64::min);
    let t1 = s.iter().map(|&i| notes[i].end().max(notes[i].t)).fold(f64::NEG_INFINITY, f64::max);
    let flip = |t: f64| t0 + t1 - t;
    for &i in &s {
        let n = &mut notes[i];
        if is_slide(n) {
            let (et, ex) = (n.end_t.unwrap_or(n.t), n.end_x.unwrap_or(n.x));
            let (t, x) = (n.t, n.x);
            n.t = flip(et);
            n.x = ex;
            n.end_t = Some(flip(t));
            n.end_x = Some(x);
        } else {
            n.t = flip(n.t);
            n.end_t = n.end_t.map(flip);
        }
    }
    resort(notes, &s)
}

/// Scale lane positions by `k` about `center` (landing and slide end), kept on the lane.
pub fn scale_lanes(notes: &mut Vec<Note>, sel: &[usize], k: f32, center: f32) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if !k.is_finite() || !center.is_finite() {
        return s;
    }
    let f = |x: f32| (center + (x - center) * k).clamp(-1.0, 1.0);
    for &i in &s {
        let n = &mut notes[i];
        n.x = f(n.x);
        n.end_x = n.end_x.map(f);
    }
    s
}

/// Stretch times by `k` about `anchor` (k > 0; slide ends too). Nothing moves before 0.
pub fn stretch(notes: &mut Vec<Note>, sel: &[usize], anchor: f64, k: f64) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.is_empty() || !(k > 0.0 && k.is_finite()) || !anchor.is_finite() {
        return s;
    }
    let f = |t: f64| (anchor + (t - anchor) * k).max(0.0);
    for &i in &s {
        let n = &mut notes[i];
        n.t = f(n.t);
        n.end_t = n.end_t.map(f);
    }
    resort(notes, &s)
}

/// Pull times toward the grid `offset + n·step` by `strength` (0 = nothing, 1 = onto the
/// grid). Slide ends snap too, but a slide never collapses (it keeps its length instead).
pub fn quantize(notes: &mut Vec<Note>, sel: &[usize], offset: f64, step: f64, strength: f32) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.is_empty() || !(step > 0.0 && step.is_finite()) || !offset.is_finite() {
        return s;
    }
    let k = strength.clamp(0.0, 1.0) as f64;
    let snap = |t: f64| offset + ((t - offset) / step).round() * step;
    for &i in &s {
        let n = &mut notes[i];
        let nt = (n.t + (snap(n.t) - n.t) * k).max(0.0);
        if let Some(et) = n.end_t {
            let mut ne = et + (snap(et) - et) * k;
            if ne <= nt + 1e-6 {
                ne = nt + (et - n.t).max(0.0);
            }
            n.end_t = Some(ne);
        }
        n.t = nt;
    }
    resort(notes, &s)
}

/// Move each ball onto the nearest onset within `max_dist` seconds (slides keep their length).
/// Each onset takes one ball at most (the closest), and never one that already has a ball.
pub fn snap_to_onsets(notes: &mut Vec<Note>, sel: &[usize], onsets: &[f64], max_dist: f64) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.is_empty() || !(max_dist >= 0.0) {
        return s;
    }
    let mut on: Vec<f64> = onsets.iter().copied().filter(|t| t.is_finite()).collect();
    on.sort_by(|a, b| a.total_cmp(b));
    on.dedup();
    if on.is_empty() {
        return s;
    }
    let nearest = |t: f64| -> usize {
        let k = on.partition_point(|o| *o < t);
        match (k.checked_sub(1), (k < on.len()).then_some(k)) {
            (Some(a), Some(b)) => {
                if t - on[a] <= on[b] - t {
                    a
                } else {
                    b
                }
            }
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => 0,
        }
    };
    let selected: Vec<bool> = (0..notes.len()).map(|i| s.binary_search(&i).is_ok()).collect();
    // Onsets already taken by a ball that isn't moving.
    let mut used = vec![false; on.len()];
    for (i, n) in notes.iter().enumerate() {
        if !selected[i] {
            let k = nearest(n.t);
            if (on[k] - n.t).abs() < 1e-3 {
                used[k] = true;
            }
        }
    }
    // Every (ball, onset) pair in reach, closest first: a ball whose nearest onset went to a
    // closer ball takes its next nearest.
    let mut wants: Vec<(f64, usize, usize)> = Vec::new();
    for &i in &s {
        let t = notes[i].t;
        let a = on.partition_point(|o| *o < t - max_dist);
        let b = on.partition_point(|o| *o <= t + max_dist);
        wants.extend((a..b).map(|k| ((on[k] - t).abs(), i, k)));
    }
    wants.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut moved = vec![false; notes.len()];
    for (_, i, k) in wants {
        if used[k] || moved[i] {
            continue;
        }
        used[k] = true;
        moved[i] = true;
        let d = on[k] - notes[i].t;
        shift_t(&mut notes[i], d);
    }
    resort(notes, &s)
}

/// Space the selection evenly in time between its first and last ball (slides keep length).
pub fn distribute_time(notes: &mut Vec<Note>, sel: &[usize]) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.len() < 3 {
        return s;
    }
    let (t0, t1) = (notes[s[0]].t, notes[s[s.len() - 1]].t);
    let m = (s.len() - 1) as f64;
    for (k, &i) in s.iter().enumerate() {
        let want = t0 + (t1 - t0) * k as f64 / m;
        let d = want - notes[i].t;
        shift_t(&mut notes[i], d);
    }
    resort(notes, &s)
}

/// Spread the selection evenly across the lane, in time order, from `from` to `to` (one ball:
/// at `from`). Slide ends move with their slide.
pub fn distribute_lane(notes: &mut Vec<Note>, sel: &[usize], from: f32, to: f32) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.is_empty() || !from.is_finite() || !to.is_finite() {
        return s;
    }
    let (a, b) = (from.clamp(-1.0, 1.0), to.clamp(-1.0, 1.0));
    let m = (s.len().max(2) - 1) as f32;
    for (k, &i) in s.iter().enumerate() {
        move_x(&mut notes[i], a + (b - a) * k as f32 / m);
    }
    s
}

/// New random lanes (seeded): each ball jumps `min_jump`..`max_jump` from the ball before it
/// (the previous catch in the chart, moved or not), within the generator's lane (±LIM). A
/// first ball with nothing before it lands anywhere.
pub fn randomize_lanes(notes: &mut Vec<Note>, sel: &[usize], seed: u64, min_jump: f32, max_jump: f32) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.is_empty() || !min_jump.is_finite() || !max_jump.is_finite() {
        return s;
    }
    let (mut lo, mut hi) = (min_jump.abs(), max_jump.abs());
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    hi = hi.min(2.0 * LIM);
    lo = lo.min(hi);
    let mut rng = Rng::new(seed ^ 0x6c62_272e_07bb_0142);
    for &i in &s {
        let prev = (0..i).rev().find(|&j| notes[j].kind.catchable()).map(|j| leave_x(&notes[j]));
        let x = match prev {
            None => rng.range(-LIM, LIM),
            Some(px) => {
                let jump = rng.range(lo, hi);
                let dir = rng.sign();
                let mut x = px + dir * jump;
                if x.abs() > LIM {
                    x = px - dir * jump;
                }
                if x.abs() > LIM {
                    // Neither side has room for the whole jump: go as far as the lane allows.
                    x = if px > 0.0 { (px - jump).max(-LIM) } else { (px + jump).min(LIM) };
                }
                x
            }
        };
        move_x(&mut notes[i], x);
    }
    s
}

/// Seeded jitter: up to ±`dt` seconds and ±`dx` lane (slides move whole).
pub fn humanize(notes: &mut Vec<Note>, sel: &[usize], seed: u64, dt: f64, dx: f32) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.is_empty() || !dt.is_finite() || !dx.is_finite() {
        return s;
    }
    let (dt, dx) = (dt.abs(), dx.abs());
    let mut rng = Rng::new(seed ^ 0x2545_f491_4f6c_dd1d);
    for &i in &s {
        let jt = rng.range(-1.0, 1.0) as f64 * dt;
        let jx = rng.range(-1.0, 1.0) * dx;
        let n = &mut notes[i];
        let jt = jt.max(-n.t);
        shift_t(n, jt);
        let x = (n.x + jx).clamp(-1.0, 1.0);
        move_x(n, x);
    }
    resort(notes, &s)
}

// ---------------------------------------------------------------- flight paths
//
// The flight maths is the game's own (chart.rs `Flight` / `flight_pos`, `RAIL`). For checks the
// Studio can't use one seeded flight (chart.rs `flights`): the game draws every ball's own
// choices in chart order, so adding a ball earlier re-rolls a later ball's launch point. A path
// counts as leaving the lane if any flight the game could give it does.

/// How far inside the lane the path presets keep a path (a little inside the rails).
const PRESET_LIMIT: f32 = 1.0;

/// Lane x of a ball's flight at progress `p` (0 = far wall, 1 = paddle line), landing at `x`
/// from launch point `from` with the given curve, swing and bank (chart.rs `flight_pos`).
#[cfg(test)]
pub fn flight_x(x: f32, from: f32, curve: f32, swing: f32, bank: f32, p: f32) -> f32 {
    let f = Flight { x_far: from, bank, curve, swing, arc: 0.0, time: 1.0 };
    flight_pos(&Note::new(0.0, x, NoteKind::Tap), &f, p).0
}

/// The launch points the game may pick for a ball without `from` (chart.rs `flights`:
/// x·0.35 ± 0.55, kept within ±0.85).
pub fn auto_from_range(x: f32) -> (f32, f32) {
    ((x * 0.35 - 0.55).clamp(-0.85, 0.85), (x * 0.35 + 0.55).clamp(-0.85, 0.85))
}

/// Every flight the game may give a ball (chart.rs `flights`): set controls as the game reads
/// them (clamped, bank rounded to a side), unset ones over every value the game could draw: the
/// launch point across its range, a curve ball's 0.45..0.75 swerve toward the middle, a bank
/// on HARD / EXPERT taps out wide (`diff` None: assume it may happen). Prisms and comets get no
/// bounce, swerve or swing.
pub fn candidate_flights(n: &Note, diff: Option<Difficulty>) -> Vec<Flight> {
    let shaped = !matches!(n.kind, NoteKind::Prism | NoteKind::Comet);
    let side = |v: f32| if v > 0.5 { 1.0 } else if v < -0.5 { -1.0 } else { 0.0 };
    let froms: Vec<f32> = match n.from {
        Some(f) => vec![f.clamp(FROM_RANGE.0, FROM_RANGE.1)],
        None => {
            let (a, b) = auto_from_range(n.x);
            (0..5).map(|k| a + (b - a) * k as f32 / 4.0).collect()
        }
    };
    let curves: Vec<f32> = match (shaped, n.curve) {
        (false, _) => vec![0.0],
        (true, Some(c)) => vec![c.clamp(CURVE_RANGE.0, CURVE_RANGE.1)],
        (true, None) if n.kind == NoteKind::Curve => {
            let s = if n.x > 0.0 { -1.0 } else { 1.0 };
            vec![0.45 * s, 0.75 * s]
        }
        (true, None) => vec![0.0],
    };
    let swing = if shaped { n.swing.map(|v| v.clamp(SWING_RANGE.0, SWING_RANGE.1)).unwrap_or(0.0) } else { 0.0 };
    let banks: Vec<f32> = match (shaped, n.bank) {
        (false, _) => vec![0.0],
        (true, Some(b)) => vec![side(b)],
        (true, None) => {
            let bank_ok = diff.map(|d| matches!(d, Difficulty::Hard | Difficulty::Expert)).unwrap_or(true);
            if bank_ok && n.kind == NoteKind::Tap && n.x.abs() > 0.25 {
                vec![0.0, n.x.signum()]
            } else {
                vec![0.0]
            }
        }
    };
    let mut out = Vec::new();
    for &x_far in &froms {
        for &curve in &curves {
            for &bank in &banks {
                out.push(Flight { x_far, bank, curve, swing, arc: 0.0, time: 1.0 });
            }
        }
    }
    out
}

/// Widest |lane x| a ball reaches in flight, over every flight the game may give it.
pub fn flight_extent(n: &Note, diff: Option<Difficulty>) -> f32 {
    let mut m = n.x.abs();
    for f in candidate_flights(n, diff) {
        for k in 0..=48 {
            m = m.max(flight_pos(n, &f, k as f32 / 48.0).0.abs());
        }
    }
    m
}

/// Whether a ball's flight passes the rails.
pub fn leaves_lane(n: &Note, diff: Option<Difficulty>) -> bool {
    flight_extent(n, diff) > RAIL + 0.005
}

/// Clamp every flight control into its range (bank to -1 / 0 / 1; NaN cleared).
pub fn clamp_flight(n: &mut Note) {
    let c = |v: Option<f32>, r: (f32, f32)| v.filter(|v| v.is_finite()).map(|v| v.clamp(r.0, r.1));
    n.from = c(n.from, FROM_RANGE);
    n.curve = c(n.curve, CURVE_RANGE);
    n.swing = c(n.swing, SWING_RANGE);
    n.arc = c(n.arc, ARC_RANGE);
    n.speed = c(n.speed, SPEED_RANGE);
    n.bank = n.bank.filter(|v| v.is_finite()).map(|b| if b > 0.5 { 1.0 } else if b < -0.5 { -1.0 } else { 0.0 });
}

/// Clamp the flight controls, then shrink curve and swing until the flight stays within
/// `limit` (a banked flight touches the rails by design, so it only has to stay within them).
pub fn fit_flight_within(n: &mut Note, diff: Option<Difficulty>, limit: f32) {
    clamp_flight(n);
    let may_bank = candidate_flights(n, diff).iter().any(|f| f.bank != 0.0);
    let limit = if may_bank { limit.max(RAIL) + 0.005 } else { limit };
    if flight_extent(n, diff) <= limit {
        return;
    }
    // A curve ball's swerve is the game's pick: make it explicit so it can shrink.
    if n.curve.is_none() && n.kind == NoteKind::Curve {
        n.curve = Some(if n.x > 0.0 { -0.6 } else { 0.6 });
    }
    for _ in 0..60 {
        if flight_extent(n, diff) <= limit {
            return;
        }
        n.curve = n.curve.map(|c| c * 0.9);
        n.swing = n.swing.map(|s| s * 0.9);
    }
    n.curve = n.curve.map(|_| 0.0);
    n.swing = n.swing.map(|_| 0.0);
}

/// Clamp the flight controls and keep the flight inside the rails.
pub fn fit_flight(n: &mut Note, diff: Option<Difficulty>) {
    fit_flight_within(n, diff, RAIL);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathPreset {
    Straight,
    ArcLeft,
    ArcRight,
    SCurve,
    BankLeft,
    BankRight,
    Lob,
    Fast,
    Slow,
    Clear,
}

/// The presets with English names (ids); the UI shows `name()`.
pub const PATH_PRESETS: [(PathPreset, &str); 10] = [
    (PathPreset::Straight, "Straight"),
    (PathPreset::ArcLeft, "Arc left"),
    (PathPreset::ArcRight, "Arc right"),
    (PathPreset::SCurve, "S-curve"),
    (PathPreset::BankLeft, "Bank left"),
    (PathPreset::BankRight, "Bank right"),
    (PathPreset::Lob, "Lob"),
    (PathPreset::Fast, "Fast"),
    (PathPreset::Slow, "Slow"),
    (PathPreset::Clear, "Clear"),
];

impl PathPreset {
    /// The name in the player's language.
    pub fn name(self) -> &'static str {
        match self {
            PathPreset::Straight => t!("editor.path.straight"),
            PathPreset::ArcLeft => t!("editor.path.arc_left"),
            PathPreset::ArcRight => t!("editor.path.arc_right"),
            PathPreset::SCurve => t!("editor.path.s_curve"),
            PathPreset::BankLeft => t!("editor.path.bank_left"),
            PathPreset::BankRight => t!("editor.path.bank_right"),
            PathPreset::Lob => t!("editor.path.lob"),
            PathPreset::Fast => t!("editor.path.fast"),
            PathPreset::Slow => t!("editor.path.slow"),
            PathPreset::Clear => t!("editor.path.clear"),
        }
    }
    /// One line for a tooltip.
    pub fn hint(self) -> &'static str {
        match self {
            PathPreset::Straight => t!("editor.path.straight_hint"),
            PathPreset::ArcLeft => t!("editor.path.arc_left_hint"),
            PathPreset::ArcRight => t!("editor.path.arc_right_hint"),
            PathPreset::SCurve => t!("editor.path.s_curve_hint"),
            PathPreset::BankLeft => t!("editor.path.bank_left_hint"),
            PathPreset::BankRight => t!("editor.path.bank_right_hint"),
            PathPreset::Lob => t!("editor.path.lob_hint"),
            PathPreset::Fast => t!("editor.path.fast_hint"),
            PathPreset::Slow => t!("editor.path.slow_hint"),
            PathPreset::Clear => t!("editor.path.clear_hint"),
        }
    }
}

/// Speed multipliers of the Fast / Slow presets, and the Lob's height.
pub const FAST_SPEED: f32 = 1.5;
pub const SLOW_SPEED: f32 = 0.7;
pub const LOB_ARC: f32 = 1.0;
/// Swerve of the arc presets and swing of the S-curve (lane units, before fitting).
const ARC_CURVE: f32 = 0.6;
const S_SWING: f32 = 0.45;

/// Set the flight controls of a preset. Shapes (straight, arcs, S-curve) launch from straight
/// above the landing and are fitted inside the lane; banks keep the launch point; lob, fast and
/// slow only touch height or speed; Clear unsets everything (the game's own flight).
pub fn apply_path(notes: &mut Vec<Note>, sel: &[usize], p: PathPreset) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    for &i in &s {
        let n = &mut notes[i];
        let x = n.x.clamp(FROM_RANGE.0, FROM_RANGE.1);
        match p {
            PathPreset::Straight => {
                (n.from, n.curve, n.swing, n.bank) = (Some(x), Some(0.0), Some(0.0), Some(0.0));
            }
            PathPreset::ArcLeft | PathPreset::ArcRight => {
                let c = if p == PathPreset::ArcLeft { -ARC_CURVE } else { ARC_CURVE };
                (n.from, n.curve, n.swing, n.bank) = (Some(x), Some(c), Some(0.0), Some(0.0));
                fit_flight_within(n, None, PRESET_LIMIT);
            }
            PathPreset::SCurve => {
                // Out toward the middle first, so it has room both ways.
                let sw = if n.x > 0.0 { -S_SWING } else { S_SWING };
                (n.from, n.curve, n.swing, n.bank) = (Some(x), Some(0.0), Some(sw), Some(0.0));
                fit_flight_within(n, None, PRESET_LIMIT);
            }
            PathPreset::BankLeft | PathPreset::BankRight => {
                let b = if p == PathPreset::BankLeft { -1.0 } else { 1.0 };
                (n.curve, n.swing, n.bank) = (Some(0.0), Some(0.0), Some(b));
            }
            PathPreset::Lob => n.arc = Some(LOB_ARC),
            PathPreset::Fast => n.speed = Some(FAST_SPEED),
            PathPreset::Slow => n.speed = Some(SLOW_SPEED),
            PathPreset::Clear => {
                (n.from, n.curve, n.swing, n.bank, n.arc, n.speed) = (None, None, None, None, None, None);
            }
        }
    }
    s
}

/// Set (or with None, unset) the flight speed, clamped to its range.
pub fn set_speed(notes: &mut Vec<Note>, sel: &[usize], speed: Option<f32>) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    let v = speed.filter(|v| v.is_finite()).map(|v| v.clamp(SPEED_RANGE.0, SPEED_RANGE.1));
    for &i in &s {
        notes[i].speed = v;
    }
    s
}

// ---------------------------------------------------------------- kinds and counts

/// Change the kind. A ball becoming a slide gets an end one beat later (at 120 BPM: use
/// `set_kind_beat` with the song's beat), straight along the lane; every other kind drops its
/// slide end.
#[cfg(test)]
pub fn set_kind(notes: &mut Vec<Note>, sel: &[usize], kind: NoteKind) -> Vec<usize> {
    set_kind_beat(notes, sel, kind, 0.5)
}

/// `set_kind` with the song's beat length. A new slide ends one beat later, or before the next
/// ball if that comes sooner (but lasts at least a quarter beat).
pub fn set_kind_beat(notes: &mut Vec<Note>, sel: &[usize], kind: NoteKind, beat_len: f64) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    let beat = if beat_len > 0.0 && beat_len.is_finite() { beat_len } else { 0.5 };
    for &i in &s {
        if kind == NoteKind::Slide {
            if !(notes[i].end_t.is_some_and(|e| e > notes[i].t) && notes[i].end_x.is_some()) {
                let t = notes[i].t;
                let mut end = t + beat;
                if let Some(next) = notes[i + 1..].iter().find(|m| m.t > t + 1e-6) {
                    end = end.min(next.t - 0.08).max(t + beat * 0.25);
                }
                notes[i].end_t = Some(end);
                notes[i].end_x = Some(notes[i].x);
            }
        } else {
            notes[i].end_t = None;
            notes[i].end_x = None;
        }
        notes[i].kind = kind;
    }
    s
}

/// Keep every `keep_every`-th ball of the selection (the 1st, the N+1-th, …) and delete the
/// rest. Returns the kept ones.
pub fn thin(notes: &mut Vec<Note>, sel: &[usize], keep_every: usize) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if keep_every <= 1 {
        return s;
    }
    let del: Vec<usize> = s.iter().enumerate().filter(|(k, _)| k % keep_every != 0).map(|(_, &i)| i).collect();
    delete_keeping(notes, &del, &s)
}

/// Delete `fraction` (0..1) of the selection: the balls on the weakest onsets (strength of the
/// nearest onset within 50 ms; none = 0; ties: the later ball goes). Returns the kept ones.
pub fn thin_weakest(notes: &mut Vec<Note>, sel: &[usize], onsets: &[(f64, f32)], fraction: f32) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    let drop = ((s.len() as f32) * fraction.clamp(0.0, 1.0)).round() as usize;
    if drop == 0 {
        return s;
    }
    let strength = |t: f64| onsets.iter().filter(|o| (o.0 - t).abs() <= 0.05).map(|o| o.1).fold(0.0f32, f32::max);
    let mut scored: Vec<(f32, usize)> = s.iter().map(|&i| (strength(notes[i].t), i)).collect();
    scored.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let del: Vec<usize> = scored.iter().take(drop).map(|x| x.1).collect();
    delete_keeping(notes, &del, &s)
}

/// Delete `del` and return where the notes of `keep` that survive end up.
fn delete_keeping(notes: &mut Vec<Note>, del: &[usize], keep: &[usize]) -> Vec<usize> {
    let mut gone = vec![false; notes.len()];
    for &i in del {
        if let Some(g) = gone.get_mut(i) {
            *g = true;
        }
    }
    let mut want = vec![false; notes.len()];
    for &i in keep {
        if let Some(w) = want.get_mut(i) {
            *w = true;
        }
    }
    let mut out = Vec::new();
    let mut kept = Vec::with_capacity(notes.len());
    for (i, n) in notes.iter().enumerate() {
        if gone[i] {
            continue;
        }
        if want[i] {
            out.push(kept.len());
        }
        kept.push(*n);
    }
    *notes = kept;
    out
}

/// Insert a ball halfway (in time and lane) between each pair of neighbouring selected balls
/// (one ball selected: between it and the next ball). After a slide the gap starts at its end.
/// Pairs with under 60 ms between them, or a spike and a catch, get nothing. The new ball is
/// a chain between chains, a curve between curves, a spike between spikes, else a tap.
/// Returns the selection plus the new balls.
pub fn densify(notes: &mut Vec<Note>, sel: &[usize]) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    let pairs: Vec<(usize, usize)> = match s.len() {
        0 => return s,
        1 => match (s[0] + 1 < notes.len()).then_some(s[0] + 1) {
            Some(j) => vec![(s[0], j)],
            None => return s,
        },
        _ => s.windows(2).map(|w| (w[0], w[1])).collect(),
    };
    let mut marked = s.clone();
    let mut added = Vec::new();
    for (a, b) in pairs {
        let (na, nb) = (notes[a], notes[b]);
        let t0 = na.end().max(na.t);
        if nb.t - t0 < 0.06 {
            continue;
        }
        let spikes = (na.kind == NoteKind::Spike) as u8 + (nb.kind == NoteKind::Spike) as u8;
        if spikes == 1 {
            continue;
        }
        let kind = if na.kind == nb.kind && matches!(na.kind, NoteKind::Chain | NoteKind::Curve | NoteKind::Spike) { na.kind } else { NoteKind::Tap };
        added.push(Note::new((t0 + nb.t) / 2.0, (leave_x(&na) + nb.x) / 2.0, kind));
    }
    for n in added {
        marked.push(notes.len());
        notes.push(n);
    }
    resort(notes, &marked)
}

/// Copy the selection so its first ball lands at `at`, keeping the spacing. Returns the copies.
pub fn duplicate_at(notes: &mut Vec<Note>, sel: &[usize], at: f64) -> Vec<usize> {
    let s = clean_sel(notes, sel);
    if s.is_empty() || !at.is_finite() {
        return Vec::new();
    }
    let first = s.iter().map(|&i| notes[i].t).fold(f64::INFINITY, f64::min);
    let d = at - first;
    let mut marked = Vec::new();
    for &i in &s {
        let mut n = notes[i];
        shift_t(&mut n, d);
        marked.push(notes.len());
        notes.push(n);
    }
    resort(notes, &marked)
}

/// Copy balls into another difficulty's notes (copy to difficulty), skipping exact duplicates
/// of balls already there. Returns where the new ones are.
pub fn merge_into(dst: &mut Vec<Note>, src: &[Note]) -> Vec<usize> {
    let mut marked = Vec::new();
    for n in src {
        if dst.iter().any(|m| (m.t - n.t).abs() < 1e-3 && (m.x - n.x).abs() < 1e-3 && m.kind == n.kind) {
            continue;
        }
        marked.push(dst.len());
        dst.push(*n);
    }
    resort(dst, &marked)
}

// ---------------------------------------------------------------- reduce

/// Whether a difficulty uses a kind (what generate() makes for it): EASY has taps, smashes and
/// comets; NORMAL adds slides, chains, curves, eclipses and prisms; HARD and up add spikes.
pub fn kind_used(d: Difficulty, k: NoteKind) -> bool {
    match d {
        Difficulty::Easy => matches!(k, NoteKind::Tap | NoteKind::Smash | NoteKind::Comet),
        Difficulty::Normal => k != NoteKind::Spike,
        _ => true,
    }
}

/// Density `reduce` aims for (balls per second over any 2 s window, chains and spikes half):
/// the generator's own busiest bars (chart.rs `dens_hi`: 1.45 / 2.5 / 3.9 / 5.6), a little
/// over, well under the validator's caps.
pub fn reduce_nps(d: Difficulty) -> f32 {
    match d {
        Difficulty::Easy => 1.5,
        Difficulty::Normal => 2.6,
        Difficulty::Hard => 4.0,
        Difficulty::Expert => 5.8,
        Difficulty::Ultra => 7.0,
    }
}

/// An easier version of a chart for `to`: keeps the strong beats (downbeats, then beats, 8ths,
/// 16ths; big moments before plain taps) at the difficulty's minimum spacing and the density
/// the generator gives it (`reduce_nps`),
/// turns kinds the difficulty doesn't use into taps (spikes go), breaks up lone prisms, caps
/// the sideways speed at what the generator allows for `to`, drops spikes left on the catch
/// path and, on EASY / NORMAL, removes banks and tames speeds (0.6..1.5).
pub fn reduce(notes: &[Note], to: Difficulty, beat_len: f64, offset: f64) -> Vec<Note> {
    let beat = if beat_len > 0.0 && beat_len.is_finite() { beat_len } else { 0.5 };
    let gap = validate::min_gap(to);
    let cap = reduce_nps(to) as f64 * validate::DENSITY_WINDOW;
    let mut order: Vec<usize> = (0..notes.len()).filter(|&i| notes[i].t.is_finite() && (notes[i].kind != NoteKind::Spike || kind_used(to, NoteKind::Spike))).collect();
    order.sort_by_key(|&i| (validate::keep_priority(&notes[i], beat, offset), i));
    // Greedy: strongest first, each kept only if it keeps its distance and the density cap.
    let mut keep: Vec<usize> = Vec::new();
    for i in order {
        let n = &notes[i];
        let (a, b) = (n.t, n.end().max(n.t));
        let close = keep.iter().any(|&j| {
            let m = &notes[j];
            let (c, d) = (m.t, m.end().max(m.t));
            (c - b).max(a - d) < gap - 1e-6
        });
        if close {
            continue;
        }
        let near: Vec<(f64, f32)> = keep
            .iter()
            .map(|&j| (notes[j].t, validate::density_weight(notes[j].kind)))
            .filter(|(t, _)| (t - a).abs() < validate::DENSITY_WINDOW)
            .chain(std::iter::once((a, validate::density_weight(n.kind))))
            .collect();
        if validate::window_peak(&near, a) > cap as f32 + 1e-4 {
            continue;
        }
        keep.push(i);
    }
    keep.sort_unstable();
    let mut out: Vec<Note> = keep.iter().map(|&i| notes[i]).collect();
    // Kinds the difficulty doesn't use become taps.
    for n in out.iter_mut() {
        if !kind_used(to, n.kind) {
            n.kind = NoteKind::Tap;
        }
        if n.kind != NoteKind::Slide {
            n.end_t = None;
            n.end_x = None;
        } else if !is_slide(n) {
            n.kind = NoteKind::Tap;
            n.end_t = None;
            n.end_x = None;
        }
        if matches!(to, Difficulty::Easy | Difficulty::Normal) {
            n.bank = None;
            n.speed = n.speed.map(|v| v.clamp(0.6, 1.5));
        }
    }
    // A prism on its own can't split: make it a tap.
    for g in validate::prism_groups(&out, beat) {
        if g.len() < 2 {
            for k in g {
                out[k].kind = NoteKind::Tap;
            }
        }
    }
    // Cap the sideways speed (the generator's limit for `to`).
    let vmax = PADDLE_SPEED * validate::move_factor(to);
    let slack = to.paddle_half() * 0.7;
    let mut prev: Option<(f64, f32)> = None;
    for n in out.iter_mut() {
        if !n.kind.catchable() {
            continue;
        }
        if let Some((pt, px)) = prev {
            let reach = vmax * (n.t - pt).max(0.0) as f32 + slack;
            let x = n.x.clamp(px - reach, px + reach).clamp(-1.0, 1.0);
            move_x(n, x);
        }
        if let (Some(et), Some(ex)) = (n.end_t, n.end_x) {
            // A slide eases (smoothstep): its fastest moment is 1.5x its average speed.
            let r = vmax * (et - n.t).max(0.0) as f32 / 1.5;
            n.end_x = Some(ex.clamp(n.x - r, n.x + r).clamp(-1.0, 1.0));
        }
        prev = Some((n.end(), leave_x(n)));
    }
    // Spikes left on the catch path go.
    let bad: Vec<usize> = (0..out.len()).filter(|&i| out[i].kind == NoteKind::Spike && validate::spike_conflict(&out, i, to).is_some()).collect();
    for i in bad.into_iter().rev() {
        out.remove(i);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(t: f64, x: f32) -> Note {
        Note::new(t, x, NoteKind::Tap)
    }

    fn slide(t: f64, x: f32, et: f64, ex: f32) -> Note {
        Note { end_t: Some(et), end_x: Some(ex), ..Note::new(t, x, NoteKind::Slide) }
    }

    fn sorted(v: &[Note]) -> bool {
        v.windows(2).all(|w| w[0].t <= w[1].t)
    }

    fn times(v: &[Note]) -> Vec<f64> {
        v.iter().map(|n| (n.t * 1000.0).round() / 1000.0).collect()
    }

    fn row() -> Vec<Note> {
        (0..8).map(|i| n(1.0 + i as f64 * 0.5, -0.6 + i as f32 * 0.15)).collect()
    }

    #[test]
    fn empty_selection_is_a_no_op() {
        let base = row();
        let empty: &[usize] = &[];
        let mut v = base.clone();
        assert!(mirror(&mut v, empty).is_empty());
        assert!(reverse(&mut v, empty).is_empty());
        assert!(scale_lanes(&mut v, empty, 2.0, 0.0).is_empty());
        assert!(stretch(&mut v, empty, 0.0, 2.0).is_empty());
        assert!(quantize(&mut v, empty, 0.0, 0.25, 1.0).is_empty());
        assert!(snap_to_onsets(&mut v, empty, &[1.0], 1.0).is_empty());
        assert!(distribute_time(&mut v, empty).is_empty());
        assert!(distribute_lane(&mut v, empty, -1.0, 1.0).is_empty());
        assert!(randomize_lanes(&mut v, empty, 1, 0.2, 0.5).is_empty());
        assert!(humanize(&mut v, empty, 1, 0.1, 0.1).is_empty());
        assert!(apply_path(&mut v, empty, PathPreset::ArcLeft).is_empty());
        assert!(set_speed(&mut v, empty, Some(2.0)).is_empty());
        assert!(set_kind(&mut v, empty, NoteKind::Slide).is_empty());
        assert!(thin(&mut v, empty, 2).is_empty());
        assert!(thin_weakest(&mut v, empty, &[], 0.5).is_empty());
        assert!(densify(&mut v, empty).is_empty());
        assert!(duplicate_at(&mut v, empty, 9.0).is_empty());
        assert_eq!(v, base);
        // Out-of-range and repeated indices are ignored.
        assert_eq!(mirror(&mut v, &[99, 2, 2]), vec![2]);
    }

    #[test]
    fn mirror_negates_lanes_and_sideways_flight() {
        let mut v = vec![Note { from: Some(0.4), curve: Some(-0.5), swing: Some(0.2), bank: Some(1.0), arc: Some(0.8), speed: Some(1.2), ..slide(1.0, 0.3, 2.0, -0.7) }, n(3.0, 0.0)];
        let s = mirror(&mut v, &[1, 0]);
        assert_eq!(s, vec![0, 1]);
        let a = v[0];
        assert_eq!((a.x, a.end_x, a.from, a.curve, a.swing, a.bank), (-0.3, Some(0.7), Some(-0.4), Some(0.5), Some(-0.2), Some(-1.0)));
        assert_eq!((a.arc, a.speed), (Some(0.8), Some(1.2)));
        // No negative zero.
        assert!(v[1].x.is_sign_positive());
        // Twice = the original.
        mirror(&mut v, &[0, 1]);
        assert_eq!(v[0].x, 0.3);
        assert_eq!(v[0].bank, Some(1.0));
    }

    #[test]
    fn reverse_flips_the_span_and_swaps_slide_ends() {
        let mut v = vec![n(0.5, 0.9), n(1.0, -0.5), n(2.0, 0.0), slide(3.0, 0.2, 4.0, 0.8), n(9.0, 0.1)];
        let s = reverse(&mut v, &[1, 2, 3]);
        assert!(sorted(&v));
        // Span 1.0 .. 4.0 (the slide's end): the slide now starts at 1.0, the taps at 3.0 / 4.0.
        assert_eq!(times(&v), vec![0.5, 1.0, 3.0, 4.0, 9.0]);
        assert_eq!(s, vec![1, 2, 3]);
        let sl = v[1];
        assert_eq!(sl.kind, NoteKind::Slide);
        assert_eq!((sl.x, sl.end_t, sl.end_x), (0.8, Some(2.0), Some(0.2)));
        assert_eq!((v[2].x, v[3].x), (0.0, -0.5));
        // Untouched outside the selection.
        assert_eq!((v[0].x, v[4].x), (0.9, 0.1));
        // Reversing twice gives the original back.
        reverse(&mut v, &s);
        assert_eq!(times(&v), vec![0.5, 1.0, 2.0, 3.0, 9.0]);
        assert_eq!(v[3].end_x, Some(0.8));
    }

    #[test]
    fn scale_and_distribute_lanes() {
        let mut v = row();
        scale_lanes(&mut v, &[0, 7], 2.0, 0.0);
        assert_eq!(v[0].x, -1.0); // -1.2 clamped
        assert!((v[7].x - 0.9).abs() < 1e-5);
        let mut v = row();
        scale_lanes(&mut v, &[1], 0.0, 0.25);
        assert_eq!(v[1].x, 0.25);

        let mut v = row();
        let s = distribute_lane(&mut v, &[4, 2, 3, 5, 6], 0.8, -0.8);
        assert_eq!(s, vec![2, 3, 4, 5, 6]);
        let xs: Vec<f32> = s.iter().map(|&i| v[i].x).collect();
        for (a, b) in xs.iter().zip([0.8, 0.4, 0.0, -0.4, -0.8]) {
            assert!((a - b).abs() < 1e-5, "{xs:?}");
        }
        // Slide ends ride along.
        let mut v = vec![slide(1.0, 0.0, 2.0, 0.3)];
        distribute_lane(&mut v, &[0], -0.5, 0.5);
        assert_eq!(v[0].x, -0.5);
        assert!((v[0].end_x.unwrap() + 0.2).abs() < 1e-6);
    }

    #[test]
    fn stretch_about_an_anchor() {
        let mut v = vec![n(1.0, 0.0), slide(2.0, 0.0, 3.0, 0.5), n(4.0, 0.0), n(5.0, 0.0)];
        let s = stretch(&mut v, &[0, 1, 2], 1.0, 2.0);
        assert_eq!(times(&v), vec![1.0, 3.0, 5.0, 7.0]);
        assert_eq!(v[1].end_t, Some(5.0));
        // The note at 4.0 moved past the unselected 5.0 one.
        assert_eq!(s, vec![0, 1, 3]);
        assert_eq!(v[2].t, 5.0);
        // Bad factors change nothing.
        let before = v.clone();
        stretch(&mut v, &[0, 1], 0.0, 0.0);
        stretch(&mut v, &[0, 1], 0.0, -1.0);
        stretch(&mut v, &[0, 1], 0.0, f64::NAN);
        assert_eq!(v, before);
        // Never before zero.
        let mut v = vec![n(1.0, 0.0), n(2.0, 0.0)];
        stretch(&mut v, &[0, 1], 3.0, 2.0);
        assert_eq!(v[0].t, 0.0);
    }

    #[test]
    fn quantize_full_partial_and_slides() {
        let mut v = vec![n(1.07, 0.0), n(1.24, 0.0), slide(2.02, 0.0, 2.97, 0.4)];
        quantize(&mut v, &[0, 1, 2], 0.0, 0.25, 1.0);
        assert_eq!(times(&v), vec![1.0, 1.25, 2.0]);
        assert_eq!(v[2].end_t.map(|e| (e * 1000.0).round() / 1000.0), Some(3.0));
        let mut v = vec![n(1.1, 0.0)];
        quantize(&mut v, &[0], 0.0, 0.25, 0.5);
        assert!((v[0].t - 1.05).abs() < 1e-9);
        // An offset grid.
        let mut v = vec![n(1.12, 0.0)];
        quantize(&mut v, &[0], 0.1, 0.5, 1.0);
        assert!((v[0].t - 1.1).abs() < 1e-9);
        // A short slide whose end would snap onto its start keeps its length.
        let mut v = vec![slide(1.0, 0.0, 1.05, 0.3)];
        quantize(&mut v, &[0], 0.0, 0.5, 1.0);
        assert_eq!(v[0].t, 1.0);
        assert!((v[0].end_t.unwrap() - 1.05).abs() < 1e-9);
        // Notes that cross keep the Vec sorted and the selection follows them.
        let mut v = vec![n(1.0, 0.0), n(1.2, 0.5), n(1.3, 0.0)];
        let s = quantize(&mut v, &[2], 0.0, 1.0, 1.0);
        assert!(sorted(&v));
        assert_eq!(v[s[0]].x, 0.0);
        assert_eq!(v[s[0]].t, 1.0);
    }

    #[test]
    fn snap_to_onsets_takes_the_closest_and_shares_nothing() {
        let mut v = vec![n(1.02, 0.0), n(1.05, 0.5), n(2.0, 0.0), n(3.3, 0.0)];
        let s = snap_to_onsets(&mut v, &[0, 1, 2, 3], &[3.0, 1.0, 2.1, 1.1], 0.12);
        assert!(sorted(&v));
        assert_eq!(s, vec![0, 1, 2, 3]);
        // 1.02 -> 1.0 (closest), 1.05 -> 1.1 (1.0 taken), 2.0 -> 2.1, 3.3 too far.
        assert_eq!(times(&v), vec![1.0, 1.1, 2.1, 3.3]);
        // An onset with an unselected ball on it is taken.
        let mut v = vec![n(1.0, 0.0), n(1.04, 0.5)];
        snap_to_onsets(&mut v, &[1], &[1.0], 0.1);
        assert_eq!(times(&v), vec![1.0, 1.04]);
        // Slides keep their length.
        let mut v = vec![slide(1.95, 0.0, 2.95, 0.5)];
        snap_to_onsets(&mut v, &[0], &[2.0], 0.1);
        assert!((v[0].end_t.unwrap() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn distribute_time_evenly() {
        let mut v = vec![n(1.0, 0.0), n(1.1, 0.1), n(1.2, 0.2), n(3.0, 0.3), n(5.0, 0.4)];
        let s = distribute_time(&mut v, &[0, 1, 2, 4]);
        assert!(sorted(&v));
        // 1.0, 2.333, 3.0 (unselected), 3.667, 5.0
        assert_eq!(times(&v), vec![1.0, 2.333, 3.0, 3.667, 5.0]);
        assert_eq!(s.iter().map(|&i| v[i].x).collect::<Vec<_>>(), vec![0.0, 0.1, 0.2, 0.4]);
        // Fewer than three: nothing to spread.
        let mut w = vec![n(1.0, 0.0), n(1.1, 0.0)];
        distribute_time(&mut w, &[0, 1]);
        assert_eq!(times(&w), vec![1.0, 1.1]);
    }

    #[test]
    fn randomize_lanes_is_seeded_and_keeps_its_jumps() {
        let base: Vec<Note> = (0..40).map(|i| n(1.0 + i as f64 * 0.3, 0.0)).collect();
        let all: Vec<usize> = (0..40).collect();
        let mut a = base.clone();
        let mut b = base.clone();
        randomize_lanes(&mut a, &all, 7, 0.3, 0.6);
        randomize_lanes(&mut b, &all, 7, 0.3, 0.6);
        assert_eq!(a, b);
        let mut c = base.clone();
        randomize_lanes(&mut c, &all, 8, 0.3, 0.6);
        assert_ne!(a, c);
        for w in a.windows(2) {
            let d = (w[1].x - w[0].x).abs();
            assert!(w[1].x.abs() <= LIM + 1e-5);
            // Either the full jump, or as far as the lane allowed.
            assert!((0.3 - 1e-4..=0.6 + 1e-4).contains(&d) || w[1].x.abs() >= LIM - 1e-4, "{d}");
        }
        // min > max is forgiven.
        let mut d = base.clone();
        randomize_lanes(&mut d, &all, 7, 0.6, 0.3);
        assert_eq!(a, d);
    }

    #[test]
    fn humanize_stays_within_bounds() {
        let base: Vec<Note> = (0..30).map(|i| n(1.0 + i as f64 * 0.5, 0.0)).collect();
        let all: Vec<usize> = (0..30).collect();
        let mut v = base.clone();
        let s = humanize(&mut v, &all, 3, 0.02, 0.1);
        assert_eq!(s.len(), 30);
        assert!(sorted(&v));
        for (a, b) in v.iter().zip(base.iter()) {
            assert!((a.t - b.t).abs() <= 0.02 + 1e-9);
            assert!(a.x.abs() <= 0.1 + 1e-6);
        }
        assert_ne!(v, base);
        let mut w = base.clone();
        humanize(&mut w, &all, 3, 0.02, 0.1);
        assert_eq!(v, w);
    }

    #[test]
    fn flight_formula_matches_the_game() {
        // Straight line from the launch point.
        assert_eq!(flight_x(0.5, -0.5, 0.0, 0.0, 0.0, 0.0), -0.5);
        assert_eq!(flight_x(0.5, -0.5, 0.0, 0.0, 0.0, 1.0), 0.5);
        assert!((flight_x(0.5, -0.5, 0.0, 0.0, 0.0, 0.5)).abs() < 1e-6);
        // Curve peaks mid-flight; swing at the quarters, both gone on landing.
        assert!((flight_x(0.0, 0.0, 0.6, 0.0, 0.0, 0.5) - 0.6).abs() < 1e-6);
        assert!((flight_x(0.0, 0.0, 0.0, 0.4, 0.0, 0.25) - 0.4).abs() < 1e-6);
        assert!((flight_x(0.0, 0.0, 0.0, 0.4, 0.0, 0.75) + 0.4).abs() < 1e-6);
        assert!(flight_x(0.3, 0.0, 0.6, 0.4, 0.0, 1.0) - 0.3 < 1e-5);
        // A bank touches the rail and comes back to land.
        let peak = (0..=200).map(|k| flight_x(0.5, 0.0, 0.0, 0.0, 1.0, k as f32 / 200.0)).fold(f32::MIN, f32::max);
        assert!((peak - RAIL).abs() < 0.02, "{peak}");
        assert!((flight_x(0.5, 0.0, 0.0, 0.0, 1.0, 1.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn lane_leaving_paths_are_found_and_fitted() {
        let mut a = Note { from: Some(0.86), curve: Some(0.6), ..n(1.0, 0.86) };
        assert!(leaves_lane(&a, Some(Difficulty::Hard)));
        fit_flight(&mut a, Some(Difficulty::Hard));
        assert!(!leaves_lane(&a, Some(Difficulty::Hard)));
        assert!(a.curve.unwrap() > 0.0);
        // Plain balls never leave, whatever the game picks.
        for x in [-1.0, -0.5, 0.0, 0.7, 1.0] {
            for k in [NoteKind::Tap, NoteKind::Curve, NoteKind::Prism, NoteKind::Comet] {
                assert!(!leaves_lane(&Note::new(1.0, x, k), None), "{x} {k:?}");
            }
        }
        // A user launch point plus the game's own swerve on a curve ball can leave.
        let mut c = Note { from: Some(-1.0), ..Note::new(1.0, 0.1, NoteKind::Curve) };
        assert!(leaves_lane(&c, None));
        fit_flight(&mut c, None);
        assert!(!leaves_lane(&c, None));
        assert!(c.curve.is_some());
        // Prisms ignore curve and swing.
        assert!(!leaves_lane(&Note { curve: Some(1.5), ..Note::new(1.0, 0.9, NoteKind::Prism) }, None));
        // A user curve on a wide tap: the game may bank it on HARD, not on EASY.
        let t = Note { curve: Some(0.3), from: Some(0.6), ..n(1.0, 0.6) };
        assert!(!leaves_lane(&t, Some(Difficulty::Easy)));
        assert!(leaves_lane(&t, Some(Difficulty::Hard)));
        // Out-of-range values are clamped.
        let mut r = Note { speed: Some(9.0), arc: Some(-1.0), bank: Some(0.3), from: Some(f32::NAN), ..n(1.0, 0.0) };
        clamp_flight(&mut r);
        assert_eq!((r.speed, r.arc, r.bank, r.from), (Some(3.0), Some(0.0), Some(0.0), None));
    }

    #[test]
    fn path_presets() {
        let base = vec![n(1.0, 0.0), n(2.0, -0.86), n(3.0, 0.86)];
        let all = [0, 1, 2];
        let mut v = base.clone();
        apply_path(&mut v, &all, PathPreset::Straight);
        for m in &v {
            assert_eq!((m.from, m.curve, m.swing, m.bank), (Some(m.x), Some(0.0), Some(0.0), Some(0.0)));
        }
        let mut v = base.clone();
        apply_path(&mut v, &all, PathPreset::ArcLeft);
        assert_eq!(v[0].curve, Some(-ARC_CURVE));
        for m in &v {
            assert!(m.curve.unwrap() < 0.0);
            assert!(flight_extent(m, None) <= PRESET_LIMIT + 1e-4, "{m:?}");
        }
        let mut v = base.clone();
        apply_path(&mut v, &all, PathPreset::ArcRight);
        assert!(v.iter().all(|m| m.curve.unwrap() > 0.0 && !leaves_lane(m, None)));
        let mut v = base.clone();
        apply_path(&mut v, &all, PathPreset::SCurve);
        assert!(v.iter().all(|m| m.swing.unwrap() != 0.0 && !leaves_lane(m, None)));
        assert!(v[2].swing.unwrap() < 0.0 && v[1].swing.unwrap() > 0.0);
        let mut v = base.clone();
        apply_path(&mut v, &all, PathPreset::BankLeft);
        assert!(v.iter().all(|m| m.bank == Some(-1.0) && m.from.is_none() && !leaves_lane(m, None)));
        apply_path(&mut v, &all, PathPreset::BankRight);
        assert!(v.iter().all(|m| m.bank == Some(1.0)));
        apply_path(&mut v, &all, PathPreset::Lob);
        apply_path(&mut v, &all, PathPreset::Fast);
        assert!(v.iter().all(|m| m.arc == Some(LOB_ARC) && m.speed == Some(FAST_SPEED) && m.bank == Some(1.0)));
        apply_path(&mut v, &all, PathPreset::Slow);
        assert!(v.iter().all(|m| m.speed == Some(SLOW_SPEED)));
        apply_path(&mut v, &all, PathPreset::Clear);
        assert!(v.iter().all(|m| !m.has_flight()));
        assert_eq!(v, base);
        // Names.
        assert_eq!(PathPreset::SCurve.name(), "S-curve");
        assert!(PATH_PRESETS.iter().all(|(p, s)| p.name() == *s && !p.hint().is_empty()));
    }

    #[test]
    fn speed_is_clamped() {
        let mut v = row();
        set_speed(&mut v, &[0, 1, 2], Some(10.0));
        assert_eq!(v[0].speed, Some(3.0));
        set_speed(&mut v, &[1], Some(0.1));
        assert_eq!(v[1].speed, Some(0.4));
        set_speed(&mut v, &[2], None);
        assert_eq!(v[2].speed, None);
    }

    #[test]
    fn kinds_and_slide_ends() {
        let mut v = vec![n(1.0, 0.2), n(1.3, 0.0), n(3.0, 0.0)];
        set_kind_beat(&mut v, &[0, 2], NoteKind::Slide, 0.5);
        // Cut short before the next ball, which comes within a beat.
        assert_eq!(v[0].kind, NoteKind::Slide);
        assert!((v[0].end_t.unwrap() - 1.22).abs() < 1e-9);
        assert_eq!(v[0].end_x, Some(0.2));
        assert!((v[2].end_t.unwrap() - 3.5).abs() < 1e-9);
        // An existing slide keeps its end.
        let mut w = vec![slide(1.0, 0.0, 2.0, 0.5)];
        set_kind(&mut w, &[0], NoteKind::Slide);
        assert_eq!((w[0].end_t, w[0].end_x), (Some(2.0), Some(0.5)));
        // Anything else loses it.
        set_kind(&mut w, &[0], NoteKind::Smash);
        assert_eq!((w[0].kind, w[0].end_t, w[0].end_x), (NoteKind::Smash, None, None));
        // Default beat is 0.5 s.
        let mut u = vec![n(1.0, 0.0)];
        set_kind(&mut u, &[0], NoteKind::Slide);
        assert_eq!(u[0].end_t, Some(1.5));
    }

    #[test]
    fn thin_keeps_every_nth() {
        let mut v = row();
        let s = thin(&mut v, &[1, 2, 3, 4, 5, 6], 2);
        assert_eq!(v.len(), 5);
        assert_eq!(s, vec![1, 2, 3]);
        assert_eq!(times(&v), vec![1.0, 1.5, 2.5, 3.5, 4.5]);
        let mut w = row();
        assert_eq!(thin(&mut w, &[1, 2], 1), vec![1, 2]);
        assert_eq!(w.len(), 8);
        let mut z = row();
        let s = thin(&mut z, &[0, 1, 2, 3, 4, 5, 6, 7], 3);
        assert_eq!(times(&z), vec![1.0, 2.5, 4.0]);
        assert_eq!(s, vec![0, 1, 2]);
    }

    #[test]
    fn thin_weakest_drops_the_soft_ones() {
        let mut v = row();
        let onsets = [(1.0, 0.9), (1.5, 0.1), (2.0, 0.8), (2.5, 0.2)];
        let s = thin_weakest(&mut v, &[0, 1, 2, 3], &onsets, 0.5);
        assert_eq!(times(&v)[..3], [1.0, 2.0, 3.0]);
        assert_eq!(s, vec![0, 1]);
        assert_eq!(v.len(), 6);
    }

    #[test]
    fn densify_fills_the_gaps() {
        let mut v = vec![n(1.0, -0.4), n(2.0, 0.4), n(3.0, 0.0), n(9.0, 0.0)];
        let s = densify(&mut v, &[0, 1, 2]);
        assert!(sorted(&v));
        assert_eq!(times(&v), vec![1.0, 1.5, 2.0, 2.5, 3.0, 9.0]);
        assert_eq!(s, vec![0, 1, 2, 3, 4]);
        assert!((v[1].x).abs() < 1e-6 && (v[3].x - 0.2).abs() < 1e-6);
        // One ball: up to the next one; a slide's gap starts at its end.
        let mut w = vec![slide(1.0, 0.0, 2.0, 0.6), n(3.0, 0.0)];
        let s = densify(&mut w, &[0]);
        assert_eq!(times(&w), vec![1.0, 2.5, 3.0]);
        assert!((w[1].x - 0.3).abs() < 1e-6);
        assert_eq!(s, vec![0, 1]);
        // Chains between chains; nothing between a spike and a catch.
        let mut c = vec![Note::new(1.0, 0.0, NoteKind::Chain), Note::new(1.2, 0.2, NoteKind::Chain), Note::new(2.0, 0.6, NoteKind::Spike)];
        densify(&mut c, &[0, 1, 2]);
        assert_eq!(c.len(), 4);
        assert_eq!(c[1].kind, NoteKind::Chain);
        // Too close: nothing.
        let mut d = vec![n(1.0, 0.0), n(1.05, 0.0)];
        assert_eq!(densify(&mut d, &[0, 1]), vec![0, 1]);
        assert_eq!(d.len(), 2);
    }

    #[test]
    fn duplicate_keeps_spacing() {
        let mut v = vec![n(1.0, 0.1), slide(1.5, 0.2, 2.0, 0.4), n(5.0, 0.0)];
        let s = duplicate_at(&mut v, &[1, 0], 3.0);
        assert!(sorted(&v));
        assert_eq!(times(&v), vec![1.0, 1.5, 3.0, 3.5, 5.0]);
        assert_eq!(s, vec![2, 3]);
        assert_eq!(v[3].end_t, Some(4.0));
        assert_eq!((v[2].x, v[3].x), (0.1, 0.2));
    }

    #[test]
    fn merge_skips_duplicates() {
        let mut dst = vec![n(1.0, 0.0), n(2.0, 0.5)];
        let s = merge_into(&mut dst, &[n(1.0, 0.0), n(1.5, 0.2)]);
        assert_eq!(times(&dst), vec![1.0, 1.5, 2.0]);
        assert_eq!(s, vec![1]);
    }

    /// A busy EXPERT-like chart at 120 BPM: every 16th, wide jumps, every kind.
    fn busy() -> Vec<Note> {
        let kinds = [NoteKind::Tap, NoteKind::Chain, NoteKind::Curve, NoteKind::Spike, NoteKind::Tap, NoteKind::Smash, NoteKind::Chain, NoteKind::Eclipse];
        let mut v: Vec<Note> = (0..240)
            .map(|i| {
                let x = if i % 2 == 0 { -0.8 } else { 0.8 };
                Note::new(2.0 + i as f64 * 0.125, x, kinds[i % kinds.len()])
            })
            .collect();
        v[40] = slide(v[40].t, 0.0, v[40].t + 1.0, 0.8);
        v[100].kind = NoteKind::Prism;
        v[101].kind = NoteKind::Prism;
        v[102].kind = NoteKind::Prism;
        v[150].kind = NoteKind::Comet;
        v[151].bank = Some(1.0);
        v[151].speed = Some(3.0);
        v
    }

    #[test]
    fn reduce_makes_a_playable_easier_chart() {
        let src = busy();
        for to in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
            let out = reduce(&src, to, 0.5, 0.0);
            assert!(!out.is_empty());
            assert!(out.len() < src.len());
            assert!(sorted(&out));
            // Spacing.
            for w in out.windows(2) {
                assert!(w[1].t - w[0].end().max(w[0].t) >= validate::min_gap(to) - 1e-6, "{to:?} {:?}", w);
            }
            // Only kinds the difficulty uses.
            assert!(out.iter().all(|m| kind_used(to, m.kind)), "{to:?}");
            // Sideways speed within the generator's limit.
            let vmax = PADDLE_SPEED * validate::move_factor(to);
            let slack = to.paddle_half() * 0.7;
            let catches: Vec<&Note> = out.iter().filter(|m| m.kind.catchable()).collect();
            for w in catches.windows(2) {
                let dt = (w[1].t - w[0].end()) as f32;
                assert!((w[1].x - leave_x(w[0])).abs() <= vmax * dt + slack + 1e-4, "{to:?}");
            }
            // No validation errors left.
            let errs: Vec<_> = validate::tests_support::errors(&out, to);
            assert!(errs.is_empty(), "{to:?}: {errs:?}");
        }
        let easy = reduce(&src, Difficulty::Easy, 0.5, 0.0);
        // Downbeats are kept first: the first ball of every bar (2.0, 4.0, ...) survives.
        for bar in 1..15 {
            let t = bar as f64 * 2.0;
            assert!(easy.iter().any(|m| (m.t - t).abs() < 1e-6), "bar at {t}");
        }
        assert!(easy.iter().all(|m| m.bank.is_none() && m.speed.is_none_or(|s| s <= 1.5)));
        assert!(easy.iter().all(|m| m.kind != NoteKind::Spike));
        // The comet stays a comet.
        assert!(easy.iter().any(|m| m.kind == NoteKind::Comet));
    }

    #[test]
    fn reduce_breaks_up_lone_prisms() {
        let v = vec![Note::new(1.0, 0.0, NoteKind::Prism), Note::new(1.125, 0.3, NoteKind::Prism), Note::new(1.25, 0.5, NoteKind::Prism)];
        // EASY keeps one of the three (0.4 s apart at least) and it can't be a prism.
        let out = reduce(&v, Difficulty::Easy, 0.5, 0.0);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, NoteKind::Tap);
        let out = reduce(&v, Difficulty::Normal, 0.5, 0.0);
        assert!(out.iter().all(|m| m.kind != NoteKind::Prism) || out.len() >= 2);
        assert!(reduce(&[], Difficulty::Easy, 0.5, 0.0).is_empty());
    }
}
