//! Running Whisper (whisper.cpp through whisper-rs) on a song: audio in, timed words out.
//!
//! The model is whisper.cpp's multilingual "small", quantised to 8 bits, embedded in the
//! binary by build.rs when scripts/fetch_whisper_model.sh has fetched it. CPU only, all cores.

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

/// Transcribes 16 kHz mono audio. `prompt` primes Whisper with the pasted lyrics; `language`
/// is a Whisper language code or None to detect it. Progress goes from `p0` to `p1`.
#[cfg(not(target_os = "android"))]
pub fn transcribe(pcm: &[f32], prompt: &str, language: Option<&str>, ctl: &Arc<Control>, p0: f32, p1: f32) -> Result<Vec<Heard>, String> {
    use whisper_rs::{DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

    let bytes = model().ok_or(NOT_BUNDLED)?;
    if pcm.len() < RATE as usize {
        return Err("the song is too short to transcribe".into());
    }
    // whisper.cpp prints a lot to stderr; route it nowhere (our own summary goes to elog!).
    whisper_rs::install_logging_hooks();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);

    let mut cparams = WhisperContextParameters::default();
    cparams.use_gpu(false);
    // Word starts come from the cross-attention alignment (DTW), which follows the voice more
    // closely than the timestamp-token heuristic, especially over a band.
    cparams.dtw_parameters(DtwParameters { mode: DtwMode::ModelPreset { model_preset: DtwModelPreset::Small }, ..Default::default() });
    let ctx = WhisperContext::new_from_buffer_with_params(bytes, cparams).map_err(|e| format!("couldn't load the Whisper model: {e}"))?;
    let mut state = ctx.create_state().map_err(|e| format!("couldn't start Whisper: {e}"))?;
    if ctl.cancelled() {
        return Err(super::CANCELLED.into());
    }

    let lang = match language {
        Some(l) => l.to_string(),
        None => detect_language(&mut state, pcm, threads)?,
    };
    if ctl.cancelled() {
        return Err(super::CANCELLED.into());
    }
    ctl.set_progress(p0 + (p1 - p0) * 0.03);

    let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 3, patience: -1.0 });
    params.set_n_threads(threads as i32);
    params.set_language(Some(&lang));
    params.set_translate(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_token_timestamps(true);
    params.set_suppress_nst(true);
    // Sung lines repeat a lot, which can send Whisper into a loop when it reads its own last
    // window as context; the pasted lyrics are better context, so each window gets those.
    params.set_no_context(true);
    if !prompt.is_empty() {
        params.set_initial_prompt(prompt);
    }
    let progress = ctl.clone();
    params.set_progress_callback_safe(move |pct: i32| {
        progress.set_progress(p0 + (p1 - p0) * (0.03 + 0.97 * pct as f32 / 100.0));
    });
    let abort = ctl.clone();
    params.set_abort_callback_safe(move || abort.cancelled());

    let started = std::time::Instant::now();
    let res = state.full(params, pcm);
    if ctl.cancelled() {
        return Err(super::CANCELLED.into());
    }
    res.map_err(|e| format!("Whisper failed: {e}"))?;

    let eot = ctx.token_eot();
    let mut tokens = Vec::new();
    for seg in state.as_iter() {
        for i in 0..seg.n_tokens() {
            let Some(tok) = seg.get_token(i) else { continue };
            let d = tok.token_data();
            let special = tok.token_id() >= eot;
            let bytes = tok.to_bytes().map(|b| b.to_vec()).unwrap_or_default();
            // DTW gives one point per token (where it's sung); -1 when it has none.
            let t0 = if d.t_dtw >= 0 { d.t_dtw as f64 / 100.0 } else { d.t0 as f64 / 100.0 };
            tokens.push(Token { bytes, t0, t1: (d.t1 as f64 / 100.0).max(t0), special });
        }
    }
    let heard = merge_tokens(&tokens);
    elog!("[lyrics] whisper ({lang}, {threads} threads): {} words in {:.1} s", heard.len(), started.elapsed().as_secs_f64());
    Ok(heard)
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
    state.pcm_to_mel(slice, threads).map_err(|e| format!("Whisper failed: {e}"))?;
    let (id, _) = state.lang_detect(0, threads).map_err(|e| format!("Whisper couldn't tell the language: {e}"))?;
    Ok(whisper_rs::get_lang_str(id).unwrap_or("en").to_string())
}

#[cfg(target_os = "android")]
pub fn transcribe(_: &[f32], _: &str, _: Option<&str>, _: &Arc<Control>, _: f32, _: f32) -> Result<Vec<Heard>, String> {
    Err("automatic lyric timing isn't available on phones".into())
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
    fn english_guess() {
        let en: Vec<&str> = "I know it's late but I want more what do you wanna play".split(' ').collect();
        assert_eq!(guess_language(&en), Some("en"));
        let de: Vec<&str> = "Ich weiß es ist spät aber ich will mehr was willst du spielen".split(' ').collect();
        assert_eq!(guess_language(&de), None);
    }
}
