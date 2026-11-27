//! Automatic lyric timing for the Studio's Lyrics panel: Whisper (bundled in the binary)
//! listens to the song and finds each word's time; lyrics the player pastes (plain text or
//! LRC) replace Whisper's guesses where they line up, so the result has the player's exact
//! words. The result is saved as the song's `lyrics.words.json`, in the format the game's
//! lyric scenes already read (see `words_json`).
//!
//! The work runs on a background thread (`Transcription`): progress 0..1 for a bar, a result
//! to poll each frame, and cancel. Without the model in the build (scripts/
//! fetch_whisper_model.sh wasn't run) or on phones, transcription returns an error that says
//! so; parsing, alignment and saving work everywhere.

mod align;
mod engine;
mod text;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use crate::audio::SoundBuffer;
use align::{align, heard_as_words, Heard};
pub use engine::{Control, NOT_BUNDLED};

/// The error a cancelled transcription ends with.
pub const CANCELLED: &str = "cancelled";
const NO_WORDS: &str = "Whisper didn't hear any words in this song";
const STOPPED: &str = "the transcription stopped unexpectedly";

/// An error of `run` / `Transcription` in the player's language, for the Lyrics panel (the
/// errors themselves stay English: they're logged).
pub fn describe(e: &str) -> String {
    let fixed = [
        (NOT_BUNDLED, if cfg!(target_os = "macos") { t!("editor.lyr.err_mac") } else { t!("editor.lyr.err_not_bundled") }),
        (engine::NOT_ON_PHONES, t!("editor.lyr.err_phones")),
        (engine::TOO_SHORT, t!("editor.lyr.err_short")),
        (NO_WORDS, t!("editor.lyr.err_no_words")),
        (STOPPED, t!("editor.lyr.err_stopped")),
    ];
    if let Some((_, s)) = fixed.iter().find(|(k, _)| *k == e) {
        return s.to_string();
    }
    let detail = |p: &str| e.strip_prefix(p).and_then(|r| r.strip_prefix(": ")).map(str::to_string);
    if let Some(d) = detail(engine::ERR_LOAD) {
        return t!("editor.lyr.err_load", error = d);
    }
    if let Some(d) = detail(engine::ERR_START) {
        return t!("editor.lyr.err_start", error = d);
    }
    if let Some(d) = detail(engine::ERR_FAILED) {
        return t!("editor.lyr.err_failed", error = d);
    }
    if let Some(d) = detail(engine::ERR_LANGUAGE) {
        return t!("editor.lyr.err_language", error = d);
    }
    e.to_string()
}

/// A sung word in song seconds: one entry of `lyrics.words.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub t0: f64,
    pub t1: f64,
    /// Index of the lyric line (non-empty lines in sung order, as in the song's `.lrc`).
    pub line: usize,
    /// "verse", "chorus", "pre-chorus" ... from the pasted text's `[Section]` tags.
    pub section: String,
    /// The whole line is in parentheses: backing vocals / echo.
    pub backing: bool,
}

/// Whether this build carries the Whisper model (else TRANSCRIBE explains how to add it).
pub fn model_bundled() -> bool {
    engine::model().is_some() && cfg!(not(target_os = "android"))
}

/// The whole job, blocking: song audio (interleaved stereo, as `crate::audio` decodes it)
/// plus optional pasted lyrics -> timed words. `language` is a Whisper code ("en", "ar" ...)
/// or None to guess. Progress and cancel go through `ctl`.
pub fn run(stereo: &[f32], rate: u32, lyrics: &str, language: Option<&str>, ctl: &Arc<Control>) -> Result<Vec<Word>, String> {
    run_with_heard(stereo, rate, lyrics, language, ctl).map(|r| r.1)
}

/// `run`, also giving back what Whisper heard (for the accuracy test).
fn run_with_heard(stereo: &[f32], rate: u32, lyrics: &str, language: Option<&str>, ctl: &Arc<Control>) -> Result<(Vec<Heard>, Vec<Word>), String> {
    if cfg!(target_os = "android") {
        return Err(engine::NOT_ON_PHONES.into());
    }
    if engine::model().is_none() {
        return Err(NOT_BUNDLED.into());
    }
    let user = text::parse(lyrics);
    let pcm = engine::to_16k_mono(stereo, rate);
    if ctl.cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    let words: Vec<&str> = user.flat().into_iter().map(|(_, w)| w).collect();
    let language = language.or_else(|| engine::guess_language(&words));
    let prompt = |a: f64, b: f64| text::window_prompt(&user.lines, a, b, 300);
    let heard = engine::transcribe(&pcm, &prompt, language, ctl, 0.04, 0.98)?;
    let out = if user.is_empty() { heard_as_words(&heard) } else { align(&user, &heard) };
    if out.is_empty() {
        return Err(NO_WORDS.into());
    }
    Ok((heard, out))
}

/// A transcription running on a worker thread. Dropping it cancels it.
pub struct Transcription {
    ctl: Arc<Control>,
    rx: Receiver<Result<Vec<Word>, String>>,
    result: Option<Result<Vec<Word>, String>>,
}

impl Transcription {
    /// Starts transcribing `audio` (the song's decoded buffer). `lyrics` may be empty, plain
    /// text or LRC; `language` as in `run`.
    pub fn start(audio: Arc<SoundBuffer>, lyrics: &str, language: Option<&str>) -> Transcription {
        let ctl = Arc::new(Control::default());
        let (tx, rx) = channel();
        let (c, lyrics, language) = (ctl.clone(), lyrics.to_string(), language.map(str::to_string));
        std::thread::spawn(move || {
            let r = run(&audio.samples, audio.rate, &lyrics, language.as_deref(), &c);
            if let Err(e) = &r {
                if e != CANCELLED {
                    elog!("[lyrics] transcription failed: {e}");
                }
            }
            let _ = tx.send(r);
        });
        Transcription { ctl, rx, result: None }
    }
    /// 0..1.
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.ctl.progress.load(Ordering::Relaxed))
    }
    /// The result once it's there (kept, so every frame can look at it).
    pub fn poll(&mut self) -> Option<&Result<Vec<Word>, String>> {
        if self.result.is_none() {
            match self.rx.try_recv() {
                Ok(r) => self.result = Some(r),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.result = Some(Err(STOPPED.into())),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        self.result.as_ref()
    }
    /// Asks the worker to stop; `poll` then gives `Err(CANCELLED)` within a moment.
    pub fn cancel(&self) {
        self.ctl.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Transcription {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// `lyrics.words.json`: `[{"t", "e", "w", "l", "s", "b"?}]`, as tools/lyrics_whisper_words.py
/// writes it: t / e word start and end (song seconds, 3 decimals), w the word, l the line
/// index, s the section, b only on backing lines. One-space indent like the Python tool.
// The Studio writes its own copy of the words; `toki --transcribe` prints this.
pub fn words_json(words: &[Word]) -> String {
    // A struct, not a JSON map, so the keys keep this order.
    #[derive(serde::Serialize)]
    struct Item<'a> {
        t: f64,
        e: f64,
        w: &'a str,
        l: usize,
        s: &'a str,
        #[serde(skip_serializing_if = "is_false")]
        b: bool,
    }
    fn is_false(b: &bool) -> bool {
        !*b
    }
    fn round3(t: f64) -> f64 {
        (t * 1000.0).round() / 1000.0
    }
    let items: Vec<Item> =
        words.iter().map(|w| Item { t: round3(w.t0), e: round3(w.t1), w: &w.text, l: w.line, s: &w.section, b: w.backing }).collect();
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(&items, &mut ser).expect("plain structs always serialise");
    String::from_utf8(buf).expect("serde_json writes UTF-8")
}

/// Reads a `lyrics.words.json` back (any of the game's variants: missing "s" is "verse",
/// missing "e" is a short word).
// The Studio writes its own copy of the words today; this is the reference format.
#[allow(dead_code)]
pub fn load_words(json: &str) -> Result<Vec<Word>, String> {
    let v: Vec<serde_json::Value> = serde_json::from_str(json).map_err(|e| format!("lyrics.words.json: {e}"))?;
    Ok(v.iter()
        .filter_map(|w| {
            let t0 = w["t"].as_f64()?;
            Some(Word {
                text: w["w"].as_str()?.to_string(),
                t0,
                t1: w["e"].as_f64().unwrap_or(t0 + 0.35),
                line: w["l"].as_u64()? as usize,
                section: w["s"].as_str().unwrap_or("verse").to_string(),
                backing: w["b"].as_bool().unwrap_or(false),
            })
        })
        .collect())
}

/// An `.lrc` matching the words (one stamp per line, the line's words in order, backing
/// lines in parentheses, an empty stamp where the voice rests over 2.5 s), so the game's
/// line-based readers and the word file agree on line l, word k.
// The Studio writes its own copy of the words today; this is the reference format.
#[allow(dead_code)]
pub fn lrc(words: &[Word]) -> String {
    fn stamp(t: f64) -> String {
        let cs = (t.max(0.0) * 100.0 + 1e-6).floor() as u64;
        format!("[{:02}:{:02}.{:02}]", cs / 6000, (cs % 6000) / 100, cs % 100)
    }
    let mut out = String::new();
    let mut i = 0;
    while i < words.len() {
        let l = words[i].line;
        let mut j = i;
        while j < words.len() && words[j].line == l {
            j += 1;
        }
        let text = words[i..j].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        let text = if words[i].backing { format!("({text})") } else { text };
        out.push_str(&format!("{}{text}\n", stamp(words[i].t0)));
        let end = words[j - 1].t1;
        let next = words.get(j).map(|w| w.t0);
        if next.is_none_or(|n| n - end > 2.5) {
            out.push_str(&format!("{}\n", stamp(end)));
        }
        i = j;
    }
    out
}

/// Writes `lyrics.words.json` (and the matching `.lrc` under `lrc_name`, if given) into a song
/// folder. Each file goes to a temporary name first, so a crash never leaves half a file.
// The Studio writes its own copy of the words today; this is the reference format.
#[allow(dead_code)]
pub fn save(dir: &Path, words: &[Word], lrc_name: Option<&str>) -> Result<(), String> {
    let write = |name: &str, body: String| -> Result<(), String> {
        let tmp = dir.join(format!(".{name}.tmp"));
        std::fs::write(&tmp, body).map_err(|e| format!("{name}: {e}"))?;
        std::fs::rename(&tmp, dir.join(name)).map_err(|e| format!("{name}: {e}"))
    };
    write("lyrics.words.json", words_json(words))?;
    if let Some(name) = lrc_name {
        write(name, lrc(words))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, t0: f64, t1: f64, line: usize, backing: bool) -> Word {
        Word { text: text.into(), t0, t1, line, section: "verse".into(), backing }
    }

    #[test]
    fn words_json_matches_the_python_format() {
        let words = vec![w("Oh-ah-oh,", 0.37, 3.66, 0, true), w("And", 6.7400001, 7.2, 1, false)];
        let s = words_json(&words);
        assert_eq!(
            s,
            "[\n {\n  \"t\": 0.37,\n  \"e\": 3.66,\n  \"w\": \"Oh-ah-oh,\",\n  \"l\": 0,\n  \"s\": \"verse\",\n  \"b\": true\n },\n {\n  \"t\": 6.74,\n  \"e\": 7.2,\n  \"w\": \"And\",\n  \"l\": 1,\n  \"s\": \"verse\"\n }\n]"
        );
        assert_eq!(load_words(&s).unwrap(), vec![w("Oh-ah-oh,", 0.37, 3.66, 0, true), w("And", 6.74, 7.2, 1, false)]);
    }

    #[test]
    fn existing_song_files_load() {
        let s = std::fs::read_to_string("songs/south-arcade-splitscreen/lyrics.words.json").unwrap();
        let words = load_words(&s).unwrap();
        assert_eq!(words.len(), 413);
        // Round trip keeps every field.
        assert_eq!(load_words(&words_json(&words)).unwrap(), words);
    }

    #[test]
    fn lrc_lines_follow_the_words() {
        let words = vec![w("Just", 1.0, 1.2, 0, true), w("send", 1.2, 1.5, 0, true), w("Hi", 2.0, 2.3, 1, false), w("there", 2.3, 2.6, 1, false), w("late", 9.0, 9.4, 2, false)];
        assert_eq!(lrc(&words), "[00:01.00](Just send)\n[00:02.00]Hi there\n[00:02.60]\n[00:09.00]late\n[00:09.40]\n");
        // And the game's LRC parser reads it back as those lines.
        let parsed = crate::song::parse_lrc(&lrc(&words));
        let lines: Vec<&str> = parsed.iter().map(|(_, t)| t.as_str()).filter(|t| !t.is_empty()).collect();
        assert_eq!(lines, vec!["(Just send)", "Hi there", "late"]);
    }

    #[test]
    fn save_writes_both_files() {
        let dir = std::env::temp_dir().join(format!("toki-lyrics-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let words = vec![w("Hi", 2.0, 2.3, 0, false)];
        save(&dir, &words, Some("A - B.lrc")).unwrap();
        assert_eq!(load_words(&std::fs::read_to_string(dir.join("lyrics.words.json")).unwrap()).unwrap(), words);
        assert!(std::fs::read_to_string(dir.join("A - B.lrc")).unwrap().starts_with("[00:02.00]Hi"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Start-time errors of `words` against `reference` (paired by spelling), in seconds.
    fn start_errors(words: &[Word], reference: &[Word]) -> (Vec<f64>, usize) {
        let a: Vec<&str> = reference.iter().map(|w| w.text.as_str()).collect();
        let b: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        let pairs = align::pair_words(&a, &b);
        let mut errs: Vec<f64> = pairs.iter().enumerate().filter_map(|(i, p)| p.map(|j| (words[j].t0 - reference[i].t0).abs())).collect();
        errs.sort_by(f64::total_cmp);
        let n = errs.len();
        (errs, n)
    }

    fn report(label: &str, errs: &[f64], of: usize, secs: f64) {
        let q = |p: f64| errs[((errs.len() - 1) as f64 * p).round() as usize];
        let within = |s: f64| 100.0 * errs.iter().filter(|&&e| e <= s).count() as f64 / of as f64;
        println!(
            "{label}: {} of {of} words compared, median start error {:.3} s, p75 {:.3} s, p90 {:.3} s, within 0.1 s {:.0}%, 0.25 s {:.0}%, 0.5 s {:.0}%; took {secs:.1} s",
            errs.len(),
            q(0.5),
            q(0.75),
            q(0.9),
            within(0.1),
            within(0.25),
            within(0.5)
        );
    }

    /// The real thing: SplitScreen (3:01) through the bundled model, with and without the
    /// lyrics, against lyrics.words.json (desktop Whisper large-v3 on the Demucs vocal stem
    /// plus forced alignment, hand-checked). Needs the model and the song's audio:
    /// `cargo test --bin toki splitscreen_whisper -- --ignored --nocapture`
    #[test]
    #[ignore = "runs Whisper on a whole song (needs the model and the song audio)"]
    fn splitscreen_whisper() {
        let dir = Path::new("songs/south-arcade-splitscreen");
        let reference = load_words(&std::fs::read_to_string(dir.join("lyrics.words.json")).unwrap()).unwrap();
        let lyrics = std::fs::read_to_string(dir.join("lyrics.txt")).unwrap();
        let (buf, _) = crate::audio::decode_file(&dir.join("audio.mp3")).expect("songs/south-arcade-splitscreen/audio.mp3");
        let dump = std::env::var("TOKI_LYRICS_DUMP").ok();

        let t = std::time::Instant::now();
        let ctl = Arc::new(Control::default());
        let (heard, words) = run_with_heard(&buf.samples, buf.rate, &lyrics, None, &ctl).unwrap();
        let secs = t.elapsed().as_secs_f64();
        if let Some(d) = &dump {
            let h: Vec<String> = heard.iter().map(|h| format!("{:.2} {:.2} {}", h.t0, h.t1, h.text)).collect();
            std::fs::write(format!("{d}/heard_with_lyrics.txt"), h.join("\n")).unwrap();
        }
        // Same words, same lines as the reference (both come from lyrics.txt).
        let texts = |w: &[Word]| w.iter().map(|w| (w.text.clone(), w.line, w.section.clone(), w.backing)).collect::<Vec<_>>();
        assert_eq!(texts(&words), texts(&reference));
        let mut errs: Vec<f64> = words.iter().zip(&reference).map(|(a, b)| (a.t0 - b.t0).abs()).collect();
        errs.sort_by(f64::total_cmp);
        report("with lyrics.txt", &errs, reference.len(), secs);
        if let Some(d) = &dump {
            std::fs::write(format!("{d}/with_lyrics.words.json"), words_json(&words)).unwrap();
        }
        assert!(errs[errs.len() / 2] < 0.3, "median start error {:.3} s", errs[errs.len() / 2]);

        let t = std::time::Instant::now();
        let (heard_alone, alone) = run_with_heard(&buf.samples, buf.rate, "", Some("en"), &ctl).unwrap();
        let secs = t.elapsed().as_secs_f64();
        let (errs, _) = start_errors(&alone, &reference);
        report("without lyrics (Whisper's own words, paired by spelling)", &errs, reference.len(), secs);
        // The same lyrics aligned to that unprompted transcription: what the prompt adds.
        let words = align(&text::parse(&lyrics), &heard_alone);
        let mut errs: Vec<f64> = words.iter().zip(&reference).map(|(a, b)| (a.t0 - b.t0).abs()).collect();
        errs.sort_by(f64::total_cmp);
        report("lyrics.txt aligned to the unprompted transcription", &errs, reference.len(), 0.0);
        if let Some(d) = &dump {
            std::fs::write(format!("{d}/without_lyrics.words.json"), words_json(&alone)).unwrap();
            std::fs::write(format!("{d}/aligned_unprompted.words.json"), words_json(&words)).unwrap();
            let h: Vec<String> = heard_alone.iter().map(|h| format!("{:.2} {:.2} {}", h.t0, h.t1, h.text)).collect();
            std::fs::write(format!("{d}/heard_without_lyrics.txt"), h.join("\n")).unwrap();
        }
    }

    /// Re-runs only the alignment on a transcription saved by `splitscreen_whisper`
    /// (TOKI_LYRICS_DUMP), to tune the alignment without waiting for Whisper:
    /// `TOKI_LYRICS_HEARD=<dir>/heard_without_lyrics.txt cargo test --bin toki realign -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a saved transcription"]
    fn realign_saved_transcription() {
        let Ok(path) = std::env::var("TOKI_LYRICS_HEARD") else {
            println!("set TOKI_LYRICS_HEARD to a heard_*.txt from splitscreen_whisper");
            return;
        };
        let heard: Vec<Heard> = std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .filter_map(|l| {
                let mut p = l.splitn(3, ' ');
                Some(Heard { t0: p.next()?.parse().ok()?, t1: p.next()?.parse().ok()?, text: p.next()?.to_string() })
            })
            .collect();
        let dir = Path::new("songs/south-arcade-splitscreen");
        let reference = load_words(&std::fs::read_to_string(dir.join("lyrics.words.json")).unwrap()).unwrap();
        let words = align(&text::parse(&std::fs::read_to_string(dir.join("lyrics.txt")).unwrap()), &heard);
        let mut errs: Vec<f64> = words.iter().zip(&reference).map(|(a, b)| (a.t0 - b.t0).abs()).collect();
        errs.sort_by(f64::total_cmp);
        report("lyrics.txt aligned to the saved transcription", &errs, reference.len(), 0.0);
    }

    #[test]
    fn without_the_model_it_says_how_to_get_it() {
        if model_bundled() {
            return;
        }
        let ctl = Arc::new(Control::default());
        assert_eq!(run(&[0.0; 64], 44_100, "", None, &ctl), Err(NOT_BUNDLED.to_string()));
    }
}
