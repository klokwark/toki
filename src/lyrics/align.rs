//! Lining up the pasted lyrics with what Whisper heard.
//!
//! Whisper's text is close but not exact on sung vocals ("tryna" heard as "try na", a missed
//! ad-lib, an extra "yeah"), while the pasted lyrics are exact but have no times. A global
//! sequence alignment (Needleman-Wunsch) on normalised words, scored by spelling similarity,
//! pairs them up in order; the output keeps the player's words and takes Whisper's times.
//! Words Whisper missed are spread between their timed neighbours, and LRC line stamps pin
//! the first word of each line.

use super::text::{norm, syllables, UserText};
use super::Word;

/// A word Whisper heard, in song seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub text: String,
    pub t0: f64,
    pub t1: f64,
}

/// Penalty for a lyric word Whisper didn't hear, or a word Whisper heard that isn't in the
/// lyrics. Pairing two unrelated words scores -1, so a pair is only made when the words share
/// some spelling, or when that keeps a long run of good pairs together.
const GAP: f32 = 0.45;
/// Extra cost of pairing one word with two (or two with one): "tryna" / "try na".
const SPLIT: f32 = 0.15;
/// Pairs at least this similar are trusted on their own; weaker pairs (misheard words in the
/// right place) still give a time, but only between trusted neighbours, and only if they share
/// a fair bit of spelling (WEAK): "residue" / "rest you" (0.43) yes, "losing" / "sleigh" no.
/// Measured on SplitScreen: dropping the loosest pairs cut the 90th percentile error from 1.7 s
/// to 1.3 s; 0.4 did a little better than 0.3.
const STRONG: f32 = 0.5;
const WEAK: f32 = 0.4;
/// Singing pace for words without a time, seconds per syllable, when the song gives too few
/// timed neighbours to measure its own (see `pace`).
const PACE: f64 = 0.2;

/// Similarity 0..1 of two normalised words (1 - edit distance / longer length).
pub fn similarity(a: &str, b: &str) -> f32 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    1.0 - prev[b.len()] as f32 / a.len().max(b.len()) as f32
}

#[derive(Clone, Copy, PartialEq)]
enum Move {
    Start,
    /// One lyric word with one heard word.
    Pair,
    /// One lyric word with two heard words.
    OneTwo,
    /// Two lyric words with one heard word.
    TwoOne,
    /// A lyric word Whisper missed.
    SkipLyric,
    /// A heard word that isn't in the lyrics.
    SkipHeard,
}

/// For each lyric word: the heard words it pairs with (first, last) and how alike they are.
type Pairing = Vec<Option<(usize, usize, f32)>>;

/// Needleman-Wunsch over the lyric words `u` and heard words `h` (both normalised). `window`
/// gives a lyric word's expected time span (from LRC stamps); pairing it with a word heard
/// well outside that span costs extra, so a repeated chorus pairs with the right repeat.
fn pair_up(u: &[String], h: &[String], h_t: &[f64], window: &[Option<(f64, f64)>]) -> Pairing {
    let (n, m) = (u.len(), h.len());
    let w = m + 1;
    let mut score = vec![f32::NEG_INFINITY; (n + 1) * w];
    let mut from = vec![Move::Start; (n + 1) * w];
    let time_cost = |i: usize, j: usize| -> f32 {
        match window[i] {
            Some((lo, hi)) => {
                let t = h_t[j];
                let out = if t < lo { lo - t } else if t > hi { t - hi } else { 0.0 };
                (out * 0.6).min(3.0) as f32
            }
            None => 0.0,
        }
    };
    score[0] = 0.0;
    for i in 0..=n {
        for j in 0..=m {
            if i == 0 && j == 0 {
                continue;
            }
            let mut best = (f32::NEG_INFINITY, Move::Start);
            let mut consider = |s: f32, mv: Move| {
                if s > best.0 {
                    best = (s, mv);
                }
            };
            if i >= 1 && j >= 1 {
                let s = 2.0 * similarity(&u[i - 1], &h[j - 1]) - 1.0 - time_cost(i - 1, j - 1);
                consider(score[(i - 1) * w + j - 1] + s, Move::Pair);
            }
            if i >= 1 && j >= 2 {
                let joined = format!("{}{}", h[j - 2], h[j - 1]);
                let s = 2.0 * similarity(&u[i - 1], &joined) - 1.0 - SPLIT - time_cost(i - 1, j - 2);
                consider(score[(i - 1) * w + j - 2] + s, Move::OneTwo);
            }
            if i >= 2 && j >= 1 {
                let joined = format!("{}{}", u[i - 2], u[i - 1]);
                let s = 2.0 * similarity(&joined, &h[j - 1]) - 1.0 - SPLIT - time_cost(i - 2, j - 1);
                consider(score[(i - 2) * w + j - 1] + s, Move::TwoOne);
            }
            if i >= 1 {
                consider(score[(i - 1) * w + j] - GAP, Move::SkipLyric);
            }
            if j >= 1 {
                consider(score[i * w + j - 1] - GAP, Move::SkipHeard);
            }
            score[i * w + j] = best.0;
            from[i * w + j] = best.1;
        }
    }
    let mut out: Pairing = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        match from[i * w + j] {
            Move::Pair => {
                out[i - 1] = Some((j - 1, j - 1, similarity(&u[i - 1], &h[j - 1])));
                i -= 1;
                j -= 1;
            }
            Move::OneTwo => {
                out[i - 1] = Some((j - 2, j - 1, similarity(&u[i - 1], &format!("{}{}", h[j - 2], h[j - 1]))));
                i -= 1;
                j -= 2;
            }
            Move::TwoOne => {
                let s = similarity(&format!("{}{}", u[i - 2], u[i - 1]), &h[j - 1]);
                out[i - 2] = Some((j - 1, j - 1, s));
                out[i - 1] = Some((j - 1, j - 1, s));
                i -= 2;
                j -= 1;
            }
            Move::SkipLyric => i -= 1,
            Move::SkipHeard => j -= 1,
            Move::Start => break,
        }
    }
    out
}

/// Pairs two word lists by spelling alone: for each word of `a`, the index of its partner in
/// `b`, if it has one (used to score transcriptions against a reference).
#[cfg(test)]
pub fn pair_words(a: &[&str], b: &[&str]) -> Vec<Option<usize>> {
    let a: Vec<String> = a.iter().map(|w| norm(w)).collect();
    let b: Vec<String> = b.iter().map(|w| norm(w)).collect();
    let none = vec![None; a.len()];
    pair_up(&a, &b, &vec![0.0; b.len()], &none).into_iter().map(|p| p.filter(|p| p.2 >= STRONG).map(|p| p.0)).collect()
}

/// A word on its way to the output: where its time came from decides what may move it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Src {
    None,
    /// Pinned by an LRC line stamp.
    Stamp,
    Strong,
    Weak,
}

/// The pasted lyrics with times from Whisper's words (see the module comment).
pub fn align(user: &UserText, heard: &[Heard]) -> Vec<Word> {
    let flat = user.flat();
    let n = flat.len();
    if n == 0 {
        return Vec::new();
    }
    let heard: Vec<&Heard> = heard.iter().filter(|h| !norm(&h.text).is_empty()).collect();
    let u: Vec<String> = flat.iter().map(|(_, w)| norm(w)).collect();
    let h: Vec<String> = heard.iter().map(|w| norm(&w.text)).collect();
    let h_t: Vec<f64> = heard.iter().map(|w| w.t0).collect();

    // Each stamped line's expected span: from its stamp to the next stamp. Whisper's times
    // can be a little off, so straying outside only costs in proportion to how far.
    let stamps: Vec<Option<f64>> = user.lines.iter().map(|l| l.t).collect();
    let next_stamp = |l: usize| stamps[l + 1..].iter().flatten().next().copied();
    let window: Vec<Option<(f64, f64)>> =
        flat.iter().map(|&(l, _)| stamps[l].map(|t| (t, next_stamp(l).unwrap_or(f64::INFINITY)))).collect();
    let pairs = pair_up(&u, &h, &h_t, &window);

    let mut t0 = vec![0.0f64; n];
    let mut dur: Vec<Option<f64>> = vec![None; n];
    let mut src = vec![Src::None; n];
    let mut k = 0;
    while k < n {
        let Some((a, b, s)) = pairs[k].filter(|p| p.2 >= WEAK) else {
            k += 1;
            continue;
        };
        // Lyric words sharing one heard word split its time by syllables.
        let mut end = k + 1;
        while end < n && pairs[end].filter(|p| p.2 >= WEAK).map(|p| (p.0, p.1)) == Some((a, b)) {
            end += 1;
        }
        let (h0, h1) = (heard[a].t0, heard[b].t1.max(heard[a].t0));
        let total: f64 = (k..end).map(|q| syllables(flat[q].1)).sum();
        let mut acc = 0.0;
        for q in k..end {
            let share = syllables(flat[q].1) / total;
            t0[q] = h0 + (h1 - h0) * acc;
            dur[q] = Some((h1 - h0) * share);
            acc += share;
            src[q] = if s >= STRONG { Src::Strong } else { Src::Weak };
        }
        k = end;
    }

    // Weak pairs only count between strong neighbours that agree on the order.
    let strong: Vec<usize> = (0..n).filter(|&q| src[q] == Src::Strong).collect();
    for q in 0..n {
        if src[q] != Src::Weak {
            continue;
        }
        let before = strong.iter().rev().find(|&&s| s < q).map(|&s| t0[s]);
        let after = strong.iter().find(|&&s| s > q).map(|&s| t0[s]);
        let ok = before.is_none_or(|b| t0[q] > b) && after.is_none_or(|a| t0[q] < a);
        if !ok {
            src[q] = Src::None;
            dur[q] = None;
        }
    }

    // LRC stamps: the line starts at its stamp, and its words can't fall outside its span.
    let mut first_of_line = vec![usize::MAX; user.lines.len()];
    for (q, &(l, _)) in flat.iter().enumerate().rev() {
        first_of_line[l] = q;
    }
    for q in 0..n {
        let l = flat[q].0;
        let Some(ts) = stamps[l] else { continue };
        if first_of_line[l] == q {
            // Whisper's length for the word (if it heard it) still holds.
            t0[q] = ts;
            src[q] = Src::Stamp;
        } else if src[q] != Src::None {
            let hi = next_stamp(l).unwrap_or(f64::INFINITY);
            if t0[q] <= ts || t0[q] >= hi {
                src[q] = Src::None;
                dur[q] = None;
            }
        }
    }
    // Keep the timed words in order (a stamp can disagree with Whisper about a neighbour).
    let mut last = f64::NEG_INFINITY;
    for q in 0..n {
        if src[q] == Src::None {
            continue;
        }
        if t0[q] <= last && src[q] != Src::Stamp {
            src[q] = Src::None;
            dur[q] = None;
            continue;
        }
        last = last.max(t0[q]);
    }

    let pace = pace(&flat, &t0, &src);
    fill_gaps(&flat, &mut t0, &mut dur, &src, pace);

    // Starts strictly increasing (a hair apart), then ends.
    for q in 1..n {
        let gap = if flat[q].0 == flat[q - 1].0 { 0.06 } else { 0.03 };
        if t0[q] < t0[q - 1] + gap {
            t0[q] = t0[q - 1] + gap;
        }
    }
    let rests = &user.rests;
    (0..n)
        .map(|q| {
            let (l, text) = flat[q];
            let next = if q + 1 < n { t0[q + 1] } else { f64::INFINITY };
            let natural = pace * syllables(text) + 0.1;
            let d = dur[q].unwrap_or(natural).clamp(0.08, 2.5);
            let rest = rests.iter().copied().find(|&r| r > t0[q] + 0.05).unwrap_or(f64::INFINITY);
            let e = (t0[q] + d).min(next).min(rest).max(t0[q] + 0.02);
            let line = &user.lines[l];
            Word { text: text.to_string(), t0: t0[q], t1: e, line: l, section: line.section.clone(), backing: line.backing }
        })
        .collect()
}

/// This song's singing pace in seconds per syllable: the median over neighbouring words on one
/// line that Whisper timed with confidence (a ballad sings slower than a rap).
fn pace(flat: &[(usize, &str)], t0: &[f64], src: &[Src]) -> f64 {
    let mut v: Vec<f64> = (1..flat.len())
        .filter(|&q| src[q - 1] == Src::Strong && src[q] == Src::Strong && flat[q - 1].0 == flat[q].0)
        .map(|q| (t0[q] - t0[q - 1]) / syllables(flat[q - 1].1))
        .filter(|p| *p > 0.0)
        .collect();
    if v.len() < 5 {
        return PACE;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2].clamp(0.12, 0.45)
}

/// Gives every untimed word a time between its timed neighbours: at the song's singing pace
/// next to the neighbour on its own line, with the spare time between lines (a missed line
/// end hugs the line before, a missed line start hugs the line after).
fn fill_gaps(flat: &[(usize, &str)], t0: &mut [f64], dur: &mut [Option<f64>], src: &[Src], pace: f64) {
    let n = flat.len();
    let natural = |q: usize| pace * syllables(flat[q].1) + 0.05;
    let mut q = 0;
    while q < n {
        if src[q] != Src::None {
            q += 1;
            continue;
        }
        let a = q;
        while q < n && src[q] == Src::None {
            q += 1;
        }
        let b = q; // run is a..b
        let prev = a.checked_sub(1);
        let next = (b < n).then_some(b);
        // Natural lengths, and the line breaks inside the run (a break before word k).
        let lens: Vec<f64> = (a..b).map(natural).collect();
        let mut breaks: Vec<usize> = Vec::new();
        for k in a..=b.min(n - 1) {
            let before = if k == a { prev } else { Some(k - 1) };
            if let Some(p) = before {
                if (k < b || next.is_some()) && flat[p].0 != flat[k].0 {
                    breaks.push(k);
                }
            }
        }
        match (prev, next) {
            (None, None) => {
                let mut t = 0.0;
                for k in a..b {
                    t0[k] = t;
                    t += lens[k - a];
                }
            }
            (Some(p), None) => {
                let mut t = t0[p] + dur[p].unwrap_or(natural(p)).min(1.0);
                for k in a..b {
                    if breaks.contains(&k) {
                        t += 0.5;
                    }
                    t0[k] = t;
                    t += lens[k - a];
                }
            }
            (None, Some(nx)) => {
                let mut t = t0[nx];
                for k in (a..b).rev() {
                    if breaks.contains(&(k + 1)) {
                        t -= 0.5;
                    }
                    t -= lens[k - a];
                    t0[k] = t.max(0.0);
                }
            }
            (Some(p), Some(nx)) => {
                let start = t0[p] + dur[p].unwrap_or(natural(p)).min(t0[nx] - t0[p]).max(0.0);
                let (start, end) = if start < t0[nx] { (start, t0[nx]) } else { (t0[p], t0[nx]) };
                let span = (end - start).max(0.0);
                let need: f64 = lens.iter().sum();
                // Spare time goes to the line breaks if there are any, else between all words.
                let slots = if breaks.is_empty() { b - a + 1 } else { breaks.len() };
                let (scale, spare) = if need >= span { (span / need.max(1e-9), 0.0) } else { (1.0, (span - need) / slots as f64) };
                let mut t = start;
                for k in a..b {
                    if breaks.is_empty() || breaks.contains(&k) {
                        t += spare;
                    }
                    t0[k] = t;
                    t += lens[k - a] * scale;
                }
            }
        }
        for k in a..b {
            dur[k] = Some(lens[k - a]);
        }
    }
}

/// Whisper's words as they are, grouped into lines where the voice pauses or a sentence
/// ends (for songs without pasted lyrics).
pub fn heard_as_words(heard: &[Heard]) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut line = 0;
    let mut in_line = 0;
    for (i, h) in heard.iter().enumerate() {
        if i > 0 {
            let p = &heard[i - 1];
            let gap = h.t0 - p.t1;
            let sentence = p.text.ends_with(['.', '?', '!']);
            if gap > 0.6 || sentence || (in_line >= 8 && gap > 0.25) || in_line >= 12 {
                line += 1;
                in_line = 0;
            }
        }
        in_line += 1;
        out.push(Word { text: h.text.clone(), t0: h.t0, t1: h.t1.max(h.t0 + 0.02), line, section: "verse".into(), backing: false });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::text::parse;
    use super::*;

    fn heard(words: &[(&str, f64)]) -> Vec<Heard> {
        words.iter().map(|&(w, t)| Heard { text: w.into(), t0: t, t1: t + 0.3 }).collect()
    }

    #[test]
    fn similarity_basics() {
        assert_eq!(similarity("hello", "hello"), 1.0);
        assert!(similarity("tryna", "trying") > 0.5);
        assert_eq!(similarity("abc", "xyz"), 0.0);
        assert_eq!(similarity("", "a"), 0.0);
    }

    #[test]
    fn exact_words_take_whisper_times() {
        let u = parse("And I've been tryna\nturn the page");
        let h = heard(&[("and", 1.0), ("I've", 1.4), ("been", 1.7), ("tryna", 2.0), ("turn", 3.0), ("the", 3.3), ("page", 3.6)]);
        let w = align(&u, &h);
        let got: Vec<(String, f64, usize)> = w.iter().map(|w| (w.text.clone(), w.t0, w.line)).collect();
        assert_eq!(got[0], ("And".to_string(), 1.0, 0));
        assert_eq!(got[3], ("tryna".to_string(), 2.0, 0));
        assert_eq!(got[4], ("turn".to_string(), 3.0, 1));
        assert_eq!(got[6], ("page".to_string(), 3.6, 1));
        // Ends stop at the next word.
        assert!((w[0].t1 - 1.3).abs() < 1e-9);
    }

    #[test]
    fn misheard_split_and_missing_words() {
        // "tryna" heard as "try na", "residue" misheard, "all" missed, an extra "yeah".
        let u = parse("I'm tryna put this all to sleep but there's residue");
        let h = heard(&[
            ("yeah", 0.2),
            ("I'm", 1.0),
            ("try", 1.2),
            ("na", 1.4),
            ("put", 1.6),
            ("this", 1.9),
            ("to", 2.5),
            ("sleep", 2.7),
            ("but", 3.2),
            ("there's", 3.4),
            ("rest", 3.7),
            ("you", 4.0),
        ]);
        let w = align(&u, &h);
        let texts: Vec<&str> = w.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, vec!["I'm", "tryna", "put", "this", "all", "to", "sleep", "but", "there's", "residue"]);
        assert_eq!(w[0].t0, 1.0);
        assert_eq!(w[1].t0, 1.2);
        assert_eq!(w[2].t0, 1.6);
        // "all" sits between "this" and "to".
        assert!(w[4].t0 > 1.9 && w[4].t0 < 2.5, "{}", w[4].t0);
        // "residue" pairs with the misheard "rest" (+ "you"): weak, but between strong words.
        assert!((w[9].t0 - 3.7).abs() < 1e-9, "{}", w[9].t0);
        for p in w.windows(2) {
            assert!(p[1].t0 > p[0].t0);
            assert!(p[0].t1 <= p[1].t0 + 1e-9);
        }
    }

    #[test]
    fn repeated_chorus_follows_lrc_windows() {
        // The same line twice; Whisper only heard the second time. Without stamps the words
        // would pair with the first line; the stamps send them to the second.
        let u = parse("[00:05.00]send the invite\n[00:20.00]send the invite\n[00:30.00]end");
        let h = heard(&[("send", 20.2), ("the", 20.5), ("invite", 20.8), ("end", 30.1)]);
        let w = align(&u, &h);
        assert_eq!(w[0].t0, 5.0);
        assert_eq!(w[3].t0, 20.0, "line start pinned to its stamp");
        assert_eq!(w[4].t0, 20.5);
        assert_eq!(w[5].t0, 20.8);
        assert_eq!(w[6].t0, 30.0);
        // The unheard first line is spread after its stamp, at a singing pace.
        assert!(w[1].t0 > 5.0 && w[1].t0 < 6.5 && w[2].t0 > w[1].t0);
    }

    #[test]
    fn missed_line_start_hugs_next_words_and_line_end_hugs_previous() {
        let u = parse("one two three\nfour five six");
        // Heard: "one" and "six" only, far apart.
        let h = heard(&[("one", 1.0), ("six", 11.0)]);
        let w = align(&u, &h);
        // "two three" right after "one"; "four five" right before "six".
        assert!(w[1].t0 < 2.0 && w[2].t0 < 2.5, "{:?}", w);
        assert!(w[3].t0 > 9.5 && w[4].t0 > 10.0 && w[4].t0 < 11.0, "{:?}", w);
    }

    #[test]
    fn rests_end_words() {
        let u = parse("[00:01.00]hold on\n[00:03.00]\n[00:10.00]next");
        let h = heard(&[("hold", 1.0), ("on", 1.3)]);
        let mut h = h;
        h[1].t1 = 6.0;
        let w = align(&u, &h);
        assert!(w[1].t1 <= 3.0, "{}", w[1].t1);
    }

    #[test]
    fn whisper_only_lines() {
        let h = heard(&[("hello", 0.0), ("there.", 0.3), ("how", 0.7), ("are", 1.0), ("you", 3.0)]);
        let w = heard_as_words(&h);
        let lines: Vec<usize> = w.iter().map(|w| w.line).collect();
        assert_eq!(lines, vec![0, 0, 1, 1, 2]);
    }

    #[test]
    fn no_heard_words_still_times_everything() {
        let u = parse("a b c\nd e");
        let w = align(&u, &[]);
        assert_eq!(w.len(), 5);
        for p in w.windows(2) {
            assert!(p[1].t0 > p[0].t0);
        }
    }
}
