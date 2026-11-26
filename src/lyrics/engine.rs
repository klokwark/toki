//! Running Whisper (whisper.cpp through whisper-rs) on a song: audio in, timed words out.
//!
//! The model is whisper.cpp's multilingual "small", quantised to 8 bits, embedded in the
//! binary by build.rs when scripts/fetch_whisper_model.sh has fetched it. CPU only, all cores.

// Phones never run Whisper (no model, no whisper.cpp): only the stub below is used there.
#![cfg_attr(target_os = "android", allow(dead_code))]

use super::align::Heard;
#[cfg(not(target_os = "android"))]
use std::sync::atomic::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::Arc;

/// Whisper's sample rate.
pub const RATE: u32 = 16_000;

#[cfg(toki_whisper_model)]
static MODEL: &[u8] = include_bytes!(env!("TOKI_WHISPER_MODEL"));

/// The embedded model, if this build has one.
pub fn model() -> Option<&'static [u8]> {
    #[cfg(toki_whisper_model)]
    return Some(MODEL);
    #[cfg(not(toki_whisper_model))]
    return None;
}

pub const NOT_BUNDLED: &str = "the Whisper model isn't bundled in this build: run scripts/fetch_whisper_model.sh and rebuild";
pub const NOT_ON_PHONES: &str = "automatic lyric timing isn't available on phones";
pub const TOO_SHORT: &str = "the song is too short to transcribe";
// The start of the other errors (": <the reason>" follows); `super::describe` translates them.
pub const ERR_LOAD: &str = "couldn't load the Whisper model";
pub const ERR_START: &str = "couldn't start Whisper";
pub const ERR_FAILED: &str = "Whisper failed";
pub const ERR_LANGUAGE: &str = "Whisper couldn't tell the language";

/// Shared between the job's worker thread and the UI.
#[derive(Default)]
pub struct Control {
    /// 0..1 as f32 bits.
    pub progress: AtomicU32,
    pub cancel: AtomicBool,
}

impl Control {
    #[cfg(not(target_os = "android"))]
    pub fn set_progress(&self, p: f32) {
        self.progress.store(p.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    #[cfg(not(target_os = "android"))]
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Mono 16 kHz from the game's decoded audio (interleaved stereo at the file's rate). A
/// windowed-sinc low-pass at just under 8 kHz first, so the cymbals above Whisper's band don't
/// fold back into it. Runs on all cores (a 4 minute song is ~4 M output samples).
pub fn to_16k_mono(stereo: &[f32], rate: u32) -> Vec<f32> {
    let mono: Vec<f32> = stereo.chunks_exact(2).map(|f| 0.5 * (f[0] + f[1])).collect();
    if rate == RATE || mono.is_empty() || rate == 0 {
        return mono;
    }
    // Input samples per output sample, and the cut-off in cycles per input sample (a bit
    // under the output's Nyquist frequency, or the input's when upsampling).
    let step = rate as f64 / RATE as f64;
    let fc = 0.47 * (1.0 / step).min(1.0);
    // 16 zero crossings either side, Blackman window; the kernel is tabulated (256 points
    // per input sample) so the inner loop is a lookup, not a sine.
    let half = 16.0 / (2.0 * fc);
    const RES: f64 = 256.0;
    let table: Vec<f32> = (0..=(half * RES).ceil() as usize + 1)
        .map(|i| {
            let x = i as f64 / RES;
            if x >= half {
                return 0.0;
            }
            let arg = 2.0 * fc * x;
            let sinc = if arg.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * arg).sin() / (std::f64::consts::PI * arg) };
            let u = x / half;
            let win = 0.42 + 0.5 * (std::f64::consts::PI * u).cos() + 0.08 * (2.0 * std::f64::consts::PI * u).cos();
            (sinc * win) as f32
        })
        .collect();
    let n_out = (mono.len() as f64 / step).floor() as usize;
    let mut out = vec![0.0f32; n_out];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let chunk = n_out.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (c, part) in out.chunks_mut(chunk).enumerate() {
            let (mono, table) = (&mono, &table);
            s.spawn(move || {
                for (k, o) in part.iter_mut().enumerate() {
                    let centre = (c * chunk + k) as f64 * step;
                    let lo = ((centre - half).ceil().max(0.0)) as usize;
                    let hi = ((centre + half).floor() as usize).min(mono.len() - 1);
                    let (mut acc, mut wsum) = (0.0f32, 0.0f32);
                    for (i, &v) in mono.iter().enumerate().take(hi + 1).skip(lo) {
                        let x = (i as f64 - centre).abs() * RES;
                        let j = x as usize;
                        let f = (x - j as f64) as f32;
                        let w = table[j] + (table[j + 1] - table[j]) * f;
                        acc += v * w;
                        wsum += w;
                    }
                    *o = if wsum.abs() > 1e-6 { acc / wsum } else { 0.0 };
                }
            });
        }
    });
    out
}

/// One token as Whisper produced it: raw bytes (a character can span tokens), its time span
/// in song seconds, and whether it's a control token (timestamps, end of text).
#[derive(Clone, Debug)]
pub struct Token {
    pub bytes: Vec<u8>,
    pub t0: f64,
    pub t1: f64,
    pub special: bool,
}

/// Opening punctuation that belongs to the next word, not the one before.
fn opens(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| "([{\"'¿¡«“‘".contains(c))
}

/// Merges Whisper's sub-word tokens into words: a token starting with a space starts a word,
/// the rest continue it; punctuation-only tokens join the word before (or, if they open a
/// quote or bracket, the word after) without moving its times. Sound descriptions Whisper
/// sometimes writes on music ("[Music]", "♪") are dropped.
pub fn merge_tokens(tokens: &[Token]) -> Vec<Heard> {
    struct Cur {
        bytes: Vec<u8>,
        t0: f64,
        t1: f64,
    }
    let mut out: Vec<Heard> = Vec::new();
    let mut cur: Option<Cur> = None;
    let mut prefix: Vec<u8> = Vec::new();
    let finish = |c: Cur, out: &mut Vec<Heard>| {
        let text = String::from_utf8_lossy(&c.bytes).trim().to_string();
        let noise = text.is_empty() || text.starts_with('[') || text.contains('♪') || !text.chars().any(|ch| ch.is_alphanumeric());
        if !noise {
            out.push(Heard { text, t0: c.t0, t1: c.t1.max(c.t0) });
        }
    };
    for tok in tokens.iter().filter(|t| !t.special) {
        // Complete characters only for the checks below; partial UTF-8 just continues a word.
        let s = String::from_utf8_lossy(&tok.bytes);
        if s.contains('♪') {
            continue;
        }
        let starts_word = tok.bytes.first() == Some(&b' ');
        let word_char = s.chars().any(|c| c.is_alphanumeric()) || std::str::from_utf8(&tok.bytes).is_err();
        if !word_char {
            let t = s.trim();
            if starts_word && opens(t) || cur.is_none() {
                prefix.extend_from_slice(t.as_bytes());
            } else if let Some(c) = cur.as_mut() {
                c.bytes.extend_from_slice(&tok.bytes);
            }
            continue;
        }
        if starts_word || cur.is_none() || !prefix.is_empty() {
            if let Some(c) = cur.take() {
                finish(c, &mut out);
            }
            let mut bytes = std::mem::take(&mut prefix);
            bytes.extend_from_slice(tok.bytes.strip_prefix(b" ").unwrap_or(&tok.bytes));
            cur = Some(Cur { bytes, t0: tok.t0, t1: tok.t1 });
        } else if let Some(c) = cur.as_mut() {
            c.bytes.extend_from_slice(&tok.bytes);
            c.t1 = c.t1.max(tok.t1);
        }
    }
    if let Some(c) = cur.take() {
        finish(c, &mut out);
    }
    out
}

/// Drops words the audio doesn't back: when Whisper writes words that aren't sung (a line
/// from its prompt, a loop), the attention alignment has nowhere to put them and piles them
/// onto one spot. Four words starting within 0.2 s can't be singing (even fast rap is ~7
/// words a second), so every word in such a pile goes.
pub fn drop_piles(words: Vec<Heard>) -> Vec<Heard> {
    let n = words.len();
    let mut keep = vec![true; n];
    for i in 0..n.saturating_sub(3) {
        if words[i + 3].t0 - words[i].t0 < 0.2 {
            keep[i..i + 4].iter_mut().for_each(|k| *k = false);
        }
    }
    words.into_iter().zip(keep).filter(|(_, k)| *k).map(|(w, _)| w).collect()
}

/// Common English words: if enough of the pasted lyrics are among them, Whisper is told the
/// song is English instead of guessing from the first seconds (often an instrumental intro).
const ENGLISH: &[&str] = &[
    "the", "you", "i", "and", "to", "me", "my", "a", "it", "in", "that", "is", "your", "of", "on", "all", "we", "be", "im", "dont", "know", "just",
    "like", "so", "but", "for", "with", "what", "this", "love", "no", "oh", "can", "when", "got", "get", "up", "now", "never", "baby",
];

/// The song's language for Whisper: given by the caller, English when the pasted lyrics
/// clearly are, otherwise None (detected from the audio).
pub fn guess_language(words: &[&str]) -> Option<&'static str> {
    if words.len() < 8 {
        return None;
    }
    let hits = words.iter().filter(|w| ENGLISH.contains(&super::text::norm(w).as_str())).count();
    (hits * 5 >= words.len()).then_some("en")
}

/// Seconds of audio per Whisper window (what the model was trained on), and the furthest
/// apart windows start: neighbours overlap by 4 s or more, so a word cut at one window's edge
/// is whole in the other.
const WINDOW: f64 = 30.0;
const HOP: f64 = 26.0;
/// The alignment still runs a little late after the fix in `timed_tokens` (measured on
/// SplitScreen against hand-checked times: median +0.10 to +0.14 s), so starts move earlier.
const DTW_LAG: f64 = 0.1;

/// One token of a window as whisper.cpp reports it: times in centiseconds from the window's
/// start (`t0` from the timestamp-token heuristic, `t_dtw` from the attention alignment, -1
/// when missing).
#[derive(Clone, Debug)]
pub struct RawToken {
    pub bytes: Vec<u8>,
    pub special: bool,
    pub t0: i64,
    pub t1: i64,
    pub t_dtw: i64,
}

/// Song-time spans for a window's tokens. whisper.cpp's DTW labels each text token with the
/// moment the alignment path moves on to the *next* row, and its rows start one token early
/// (the no-timestamps token sits in front of the text), so the time it gives token k is where
/// token k+1 begins: token k's own start is the time given to token k-1, its end its own time.
/// The window's first token has no predecessor: it takes the timestamp-token start if that's
/// sane, else a typical token length before its end.
pub fn timed_tokens(raw: &[RawToken], offset: f64) -> Vec<Token> {
    let mut out = Vec::with_capacity(raw.len());
    let mut prev_dtw: Option<i64> = None;
    for r in raw {
        if r.special {
            out.push(Token { bytes: r.bytes.clone(), t0: offset, t1: offset, special: true });
            continue;
        }
        let (t0, t1) = if r.t_dtw >= 0 {
            let start = match prev_dtw {
                Some(p) => p,
                None if r.t0 >= 0 && r.t0 <= r.t_dtw && r.t_dtw - r.t0 <= 100 => r.t0,
                None => (r.t_dtw - 30).max(0),
            };
            prev_dtw = Some(r.t_dtw);
            (start as f64 / 100.0 - DTW_LAG, r.t_dtw as f64 / 100.0 - DTW_LAG)
        } else {
            (r.t0 as f64 / 100.0, r.t1 as f64 / 100.0)
        };
        let t0 = offset + t0.max(0.0);
        out.push(Token { bytes: r.bytes.clone(), t0, t1: (offset + t1).max(t0), special: false });
    }
    out
}

/// Window start times (seconds) covering `len` seconds of audio: as few windows as the
/// largest hop allows, spread evenly so the last one ends with the song.
fn windows(len: f64) -> Vec<f64> {
    if len <= WINDOW {
        return vec![0.0];
    }
    let hops = ((len - WINDOW) / HOP).ceil().max(1.0) as usize;
    (0..=hops).map(|i| (len - WINDOW) * i as f64 / hops as f64).collect()
}

/// The part of window `k` whose words are kept: from the middle of the overlap with the
/// window before to the middle of the overlap with the window after.
fn core(starts: &[f64], k: usize) -> (f64, f64) {
    let lo = if k == 0 { f64::NEG_INFINITY } else { (starts[k - 1] + WINDOW + starts[k]) / 2.0 };
    let hi = if k + 1 == starts.len() { f64::INFINITY } else { (starts[k] + WINDOW + starts[k + 1]) / 2.0 };
    (lo, hi)
}

/// Transcribes 16 kHz mono audio. `prompt(a, b)` gives Whisper's prompt for the window from
/// `a` to `b` seconds (empty for none); `language` is a Whisper language code or None to
/// detect it. Progress goes from `p0` to `p1`.
///
/// The song is cut into overlapping 30 s windows, transcribed by up to four workers at once
/// (one per core), each single-threaded: whisper.cpp's threads wait for each other in spin
/// loops, and as soon as anything else wants the same cores (the game drawing its frames) a
/// token can take a second instead of 40 ms, while single-threaded workers simply share the
/// cores. Only machines with cores to spare give workers more threads, keeping one core free.
#[cfg(not(target_os = "android"))]
pub fn transcribe(pcm: &[f32], prompt: &(dyn Fn(f64, f64) -> String + Sync), language: Option<&str>, ctl: &Arc<Control>, p0: f32, p1: f32) -> Result<Vec<Heard>, String> {
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;
    use std::time::Instant;
    use whisper_rs::{DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

    let bytes = model().ok_or(NOT_BUNDLED)?;
    if pcm.len() < RATE as usize {
        return Err(TOO_SHORT.into());
    }
    // whisper.cpp prints a lot to stderr; route it nowhere (our own summary goes to elog!).
    whisper_rs::install_logging_hooks();
    let started = Instant::now();
    let starts = windows(pcm.len() as f64 / RATE as f64);
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    // Each worker holds ~340 MB of Whisper state, so at most four.
    let workers = cores.clamp(1, 4).min(starts.len());
    let threads = (cores.saturating_sub(1) / workers).max(1);

    let mut cparams = WhisperContextParameters::default();
    cparams.use_gpu(false);
    // Word times come from the cross-attention alignment (DTW), which follows the voice far
    // more closely than the timestamp-token heuristic over a band.
    cparams.dtw_parameters(DtwParameters { mode: DtwMode::ModelPreset { model_preset: DtwModelPreset::Small }, ..Default::default() });
    let ctx = WhisperContext::new_from_buffer_with_params(bytes, cparams).map_err(|e| format!("{ERR_LOAD}: {e}"))?;
    if ctl.cancelled() {
        return Err(super::CANCELLED.into());
    }
    let lang = match language {
        Some(l) => l.to_string(),
        None => {
            let mut state = ctx.create_state().map_err(|e| format!("{ERR_START}: {e}"))?;
            // Runs alone before the workers start, so it may use the spare cores.
            detect_language(&mut state, pcm, cores.saturating_sub(1).max(1))?
        }
    };
    ctl.set_progress(p0 + (p1 - p0) * 0.05);

    // Progress: finished windows, plus the ones in flight by their time so far against how
    // long finished windows took.
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Vec<Token>>>> = Mutex::new(vec![None; starts.len()]);
    let timing: Mutex<(usize, f64, Vec<Option<Instant>>)> = Mutex::new((0, 0.0, vec![None; starts.len()]));
    let failure: Mutex<Option<String>> = Mutex::new(None);
    let report = |timing: &(usize, f64, Vec<Option<Instant>>)| {
        let (done, spent, running) = timing;
        let typical = if *done > 0 { spent / *done as f64 } else { 25.0 };
        let partial: f64 = running.iter().flatten().map(|t| (t.elapsed().as_secs_f64() / typical).min(0.9)).sum();
        let frac = (*done as f64 + partial) / starts.len() as f64;
        ctl.set_progress(p0 + (p1 - p0) * (0.05 + 0.95 * frac as f32));
    };
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let mut state = match ctx.create_state() {
                    Ok(st) => st,
                    Err(e) => {
                        *failure.lock().unwrap() = Some(format!("{ERR_START}: {e}"));
                        return;
                    }
                };
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= starts.len() || ctl.cancelled() || failure.lock().unwrap().is_some() {
                        return;
                    }
                    let a = (starts[k] * RATE as f64) as usize;
                    let b = ((starts[k] + WINDOW) * RATE as f64) as usize;
                    let slice = &pcm[a..b.min(pcm.len())];
                    timing.lock().unwrap().2[k] = Some(Instant::now());
                    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
                    params.set_n_threads(threads as i32);
                    params.set_language(Some(&lang));
                    params.set_translate(false);
                    params.set_print_progress(false);
                    params.set_print_realtime(false);
                    params.set_print_special(false);
                    params.set_print_timestamps(false);
                    params.set_token_timestamps(true);
                    params.set_suppress_nst(true);
                    // One decode per window (no second pass for the last few seconds).
                    params.set_single_segment(true);
                    // A sung refrain can send the decoder round in a loop; whisper.cpp then
                    // retries hotter (temperature fallback), and this caps a loop it misses.
                    params.set_max_tokens(160);
                    let text = prompt(starts[k], starts[k] + WINDOW);
                    if !text.is_empty() {
                        params.set_initial_prompt(&text);
                    }
                    // Not set_abort_callback_safe: in whisper-rs 0.16 it boxes the closure twice
                    // but reads it back as the bare closure, so it returns garbage and aborts
                    // the encoder at random. This hands whisper.cpp the Control itself, which
                    // outlives the call (the Arc is held until the scope ends).
                    // SAFETY: `abort_if_cancelled` only reads an atomic through the pointer.
                    unsafe {
                        params.set_abort_callback(Some(abort_if_cancelled));
                        params.set_abort_callback_user_data(Arc::as_ptr(ctl) as *mut std::ffi::c_void);
                    }
                    let t = Instant::now();
                    let res = state.full(params, slice);
                    {
                        let mut tm = timing.lock().unwrap();
                        tm.2[k] = None;
                        tm.0 += 1;
                        tm.1 += t.elapsed().as_secs_f64();
                        report(&tm);
                    }
                    if ctl.cancelled() {
                        return;
                    }
                    if let Err(e) = res {
                        *failure.lock().unwrap() = Some(format!("{ERR_FAILED}: {e}"));
                        return;
                    }
                    let mut raw = Vec::new();
                    for seg in state.as_iter() {
                        for i in 0..seg.n_tokens() {
                            let Some(tok) = seg.get_token(i) else { continue };
                            let d = tok.token_data();
                            let bytes = tok.to_bytes().map(|b| b.to_vec()).unwrap_or_default();
                            raw.push(RawToken { bytes, special: tok.token_id() >= ctx.token_eot(), t0: d.t0, t1: d.t1, t_dtw: d.t_dtw });
                        }
                    }
                    results.lock().unwrap()[k] = Some(timed_tokens(&raw, starts[k]));
                }
            });
        }
        // The UI's bar keeps moving while windows are in flight.
        while next.load(Ordering::Relaxed) < starts.len() + workers && !ctl.cancelled() {
            if results.lock().unwrap().iter().all(|r| r.is_some()) || failure.lock().unwrap().is_some() {
                break;
            }
            report(&timing.lock().unwrap());
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    if ctl.cancelled() {
        return Err(super::CANCELLED.into());
    }
    if let Some(e) = failure.into_inner().unwrap() {
        return Err(e);
    }
    let mut heard = Vec::new();
    for (k, toks) in results.into_inner().unwrap().into_iter().enumerate() {
        let (lo, hi) = core(&starts, k);
        heard.extend(drop_piles(merge_tokens(&toks.unwrap_or_default())).into_iter().filter(|w| w.t0 >= lo && w.t0 < hi));
    }
    elog!(
        "[lyrics] whisper ({lang}): {} words from {} windows in {:.1} s ({workers} workers x {threads} threads)",
        heard.len(),
        starts.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(heard)
}

/// whisper.cpp's abort check: `data` is the job's `Control`.
#[cfg(not(target_os = "android"))]
unsafe extern "C" fn abort_if_cancelled(data: *mut std::ffi::c_void) -> bool {
    // SAFETY: set from `Arc::as_ptr` on a Control that lives for the whole transcription.
    let ctl = unsafe { &*(data as *const Control) };
    ctl.cancelled()
}

/// Whisper's language guess from the loudest half minute (the intro is often instrumental).
#[cfg(not(target_os = "android"))]
fn detect_language(state: &mut whisper_rs::WhisperState, pcm: &[f32], threads: usize) -> Result<String, String> {
    let win = 30 * RATE as usize;
    let hop = 5 * RATE as usize;
    let mut best = (0usize, -1.0f64);
    let mut start = 0;
    while start + win.min(pcm.len()) <= pcm.len() {
        let e: f64 = pcm[start..start + win.min(pcm.len())].iter().map(|v| (*v as f64) * (*v as f64)).sum();
        if e > best.1 {
            best = (start, e);
        }
        start += hop;
    }
    let slice = &pcm[best.0..(best.0 + win).min(pcm.len())];
    state.pcm_to_mel(slice, threads).map_err(|e| format!("{ERR_FAILED}: {e}"))?;
    let (id, _) = state.lang_detect(0, threads).map_err(|e| format!("{ERR_LANGUAGE}: {e}"))?;
    Ok(whisper_rs::get_lang_str(id).unwrap_or("en").to_string())
}

#[cfg(target_os = "android")]
pub fn transcribe(_: &[f32], _: &(dyn Fn(f64, f64) -> String + Sync), _: Option<&str>, _: &Arc<Control>, _: f32, _: f32) -> Result<Vec<Heard>, String> {
    Err(NOT_ON_PHONES.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(s: &str, t0: f64, t1: f64) -> Token {
        Token { bytes: s.as_bytes().to_vec(), t0, t1, special: false }
    }

    #[test]
    fn tokens_become_words() {
        let toks = vec![
            Token { bytes: b"[_BEG_]".to_vec(), t0: 0.0, t1: 0.0, special: true },
            tok(" And", 1.0, 1.2),
            tok(" I", 1.2, 1.3),
            tok("'ve", 1.3, 1.5),
            tok(" been", 1.5, 1.8),
            tok(" try", 1.8, 2.0),
            tok("na", 2.0, 2.2),
            tok(",", 2.2, 2.2),
            tok(" (", 2.4, 2.4),
            tok("Just", 2.5, 2.7),
            tok(")", 2.7, 2.7),
            tok(" [Music]", 3.0, 4.0),
            tok(" love", 4.0, 4.5),
            tok(" ♪", 4.5, 5.0),
        ];
        let w = merge_tokens(&toks);
        let got: Vec<(&str, f64, f64)> = w.iter().map(|h| (h.text.as_str(), h.t0, h.t1)).collect();
        assert_eq!(got, vec![("And", 1.0, 1.2), ("I've", 1.2, 1.5), ("been", 1.5, 1.8), ("tryna,", 1.8, 2.2), ("(Just)", 2.5, 2.7), ("love", 4.0, 4.5)]);
    }

    #[test]
    fn split_utf8_characters_join_up() {
        // "é" is two bytes, split across tokens.
        let toks = vec![Token { bytes: vec![b' ', b'c', b'a', b'f', 0xC3], t0: 0.0, t1: 0.2, special: false }, Token { bytes: vec![0xA9], t0: 0.2, t1: 0.4, special: false }];
        let w = merge_tokens(&toks);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].text, "café");
        assert_eq!(w[0].t1, 0.4);
    }

    #[test]
    fn resampler_keeps_the_band_and_drops_what_would_alias() {
        let rate = 44_100;
        let tone = |f: f64| -> Vec<f32> {
            (0..rate as usize).flat_map(|i| {
                let v = (2.0 * std::f64::consts::PI * f * i as f64 / rate as f64).sin() as f32;
                [v, v]
            }).collect()
        };
        let rms = |v: &[f32]| (v[2000..v.len() - 2000].iter().map(|x| x * x).sum::<f32>() / (v.len() - 4000) as f32).sqrt();
        let pass = to_16k_mono(&tone(1000.0), rate);
        assert_eq!(pass.len(), 16_000);
        assert!((rms(&pass) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01, "{}", rms(&pass));
        // 1 kHz stays at 1 kHz: zero crossings per second.
        let crossings = pass.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((999..=1001).contains(&crossings), "{crossings}");
        // 12 kHz would fold to 4 kHz without the low-pass.
        let stop = to_16k_mono(&tone(12_000.0), rate);
        assert!(rms(&stop) < 0.01, "{}", rms(&stop));
        assert_eq!(to_16k_mono(&[0.5, 0.25], 16_000), vec![0.375]);
    }

    #[test]
    fn dtw_times_move_back_one_token() {
        let raw = |s: &str, t0: i64, td: i64| RawToken { bytes: s.as_bytes().to_vec(), special: false, t0, t1: t0 + 20, t_dtw: td };
        let toks = timed_tokens(
            &[
                RawToken { bytes: b"[_BEG_]".to_vec(), special: true, t0: 0, t1: 0, t_dtw: -1 },
                raw(" And", 150, 230),
                raw(" I", 230, 260),
                raw("'ve", 260, 300),
                raw(" been", 300, 340),
            ],
            10.0,
        );
        let got: Vec<(f64, f64)> = toks.iter().filter(|t| !t.special).map(|t| ((t.t0 * 100.0).round() / 100.0, (t.t1 * 100.0).round() / 100.0)).collect();
        // First token: its timestamp-token start; the rest start where the one before "ends".
        assert_eq!(got, vec![(11.4, 12.2), (12.2, 12.5), (12.5, 12.9), (12.9, 13.3)]);
        // A first token whose timestamp start is far off gets a typical length instead.
        let toks = timed_tokens(&[raw(" Far", 0, 500)], 0.0);
        assert!((toks[0].t0 - (4.7 - DTW_LAG)).abs() < 1e-9);
    }

    #[test]
    fn windows_overlap_and_cores_tile() {
        assert_eq!(windows(20.0), vec![0.0]);
        assert_eq!(windows(35.0), vec![0.0, 5.0]);
        // 181 s: six hops of 25.17 s, the last window ending with the song.
        let s = windows(181.0);
        assert_eq!(s.len(), 7);
        assert!((s[6] + WINDOW - 181.0).abs() < 1e-9);
        assert!(s.windows(2).all(|w| w[1] - w[0] <= HOP));
        let (lo, hi) = core(&s, 1);
        assert_eq!(lo, core(&s, 0).1);
        assert!((hi - (s[1] + WINDOW + s[2]) / 2.0).abs() < 1e-9);
        assert_eq!(core(&s, 0).0, f64::NEG_INFINITY);
        assert_eq!(core(&s, 6).1, f64::INFINITY);
    }

    #[test]
    fn piled_up_words_are_dropped() {
        let h = |w: &str, t: f64| Heard { text: w.into(), t0: t, t1: t };
        let words = vec![h("real", 1.0), h("words", 1.3), h("here", 1.6), h("put", 5.0), h("this", 5.0), h("all", 5.05), h("to", 5.1), h("sleep", 5.12), h("then", 7.0)];
        let kept: Vec<String> = drop_piles(words).into_iter().map(|w| w.text).collect();
        assert_eq!(kept, vec!["real", "words", "here", "then"]);
    }

    #[test]
    fn english_guess() {
        let en: Vec<&str> = "I know it's late but I want more what do you wanna play".split(' ').collect();
        assert_eq!(guess_language(&en), Some("en"));
        let de: Vec<&str> = "Ich weiß es ist spät aber ich will mehr was willst du spielen".split(' ').collect();
        assert_eq!(guess_language(&de), None);
    }
}
