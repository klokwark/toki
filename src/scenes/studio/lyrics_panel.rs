//! The Lyrics panel's tools: paste the lyrics (plain text or LRC, optional), press TRANSCRIBE,
//! and Whisper (bundled, `crate::lyrics`) times every word on a worker thread. The words land
//! in the LYRICS row of the sequencer (drag to fix), and SAVE writes lyrics.words.json.

use super::icons::Icon;
use super::kit;
use super::panels::Col;
use super::project::LyricWord;
use super::*;
use crate::lyrics::{self, Transcription};
use crate::ui::FieldOpts;

const LANGS: [(&str, Option<&str>); 11] = [
    ("AUTO", None),
    ("ENGLISH", Some("en")),
    ("GERMAN", Some("de")),
    ("SPANISH", Some("es")),
    ("FRENCH", Some("fr")),
    ("PORTUGUESE", Some("pt")),
    ("ITALIAN", Some("it")),
    ("DUTCH", Some("nl")),
    ("JAPANESE", Some("ja")),
    ("KOREAN", Some("ko")),
    ("ARABIC", Some("ar")),
];

#[derive(Default)]
pub struct State {
    /// The pasted lyrics.
    pub(super) text: String,
    /// Filled from the song's .lrc the first time the panel opens.
    loaded: bool,
    lang: usize,
    pub(super) job: Option<Transcription>,
    pub(super) error: Option<String>,
}

impl Studio {
    /// Every frame: pick up a finished transcription.
    pub(super) fn poll_lyrics(&mut self) {
        let Some(job) = self.lyr.job.as_mut() else { return };
        let Some(r) = job.poll() else { return };
        match r {
            Ok(words) => {
                let words: Vec<LyricWord> = words.iter().map(|w| LyricWord { t: w.t0, e: w.t1, w: w.text.clone(), l: w.line as u32, s: w.section.clone(), b: w.backing }).collect();
                let n = words.len();
                self.p.checkpoint_named("Whisper lyrics");
                self.p.level.words = words;
                self.lyr.error = None;
                self.say(format!("Whisper timed {n} words. Save to keep them"), MINT);
            }
            Err(e) if e == lyrics::CANCELLED => self.lyr.error = None,
            Err(e) => self.lyr.error = Some(e.clone()),
        }
        self.lyr.job = None;
    }

    pub(super) fn lyrics_tools(&mut self, ctx: &mut Ctx, c: &mut Col) {
        if !self.lyr.loaded {
            self.lyr.loaded = true;
            if let Some(lrc) = self.song_lrc() {
                self.lyr.text = lrc;
            }
        }
        Self::title(ctx, c, Icon::Mic, "LYRICS  ·  WHISPER");
        Self::note_line(ctx, c, "Paste the lyrics (plain text or LRC) so the words come out exactly right, or leave it empty and let Whisper write them down. Then TRANSCRIBE.", TEXT_DIM);
        if let Some(r) = c.next(200.0) {
            self.kit.anchor("lyr_text", r);
            let o = FieldOpts { max_chars: 30000, placeholder: "Paste lyrics here (optional)", ..FieldOpts::default() };
            ctx.ui.text_area(&ctx.gfx, "lyr_text", r, &mut self.lyr.text, &o);
        }
        let names: Vec<&str> = LANGS.iter().map(|(n, _)| *n).collect();
        if let Some(i) = self.drop(ctx, c, "lyr_lang", "Language", &names, self.lyr.lang) {
            self.lyr.lang = i;
        }
        let running = self.lyr.job.as_ref().map(|j| j.progress());
        if let Some(p) = running {
            if let Some(r) = c.next(28.0) {
                draw_rectangle(r.x, r.y + 6.0, r.w, 16.0, kit::FIELD);
                draw_rectangle(r.x, r.y + 6.0, r.w * clamp01(p), 16.0, ctx.stage.accent);
                kit::hair(Rect::new(r.x, r.y + 6.0, r.w, 16.0), kit::HAIR);
                draw::text_t(&ctx.gfx, F::Mono, &format!("LISTENING  {:.0}%", p * 100.0), r.x + r.w / 2.0, r.y + 14.0, 12.0, 0.1, WHITE, Align::Center);
            }
            if self.btn(ctx, c, "lyr_cancel", "CANCEL", Some(Icon::Close), false) {
                if let Some(job) = &self.lyr.job {
                    job.cancel();
                }
            }
        } else if lyrics::model_bundled() {
            if self.btn(ctx, c, "lyr_go", "TRANSCRIBE", Some(Icon::Wand), true) {
                self.lyr.error = None;
                self.lyr.job = Some(Transcription::start(self.p.song.buffer.clone(), &self.lyr.text, LANGS[self.lyr.lang].1));
            }
        } else {
            Self::note_line(ctx, c, "This build has no Whisper model: run scripts/fetch_whisper_model.sh and build again.", AMBER);
        }
        if let Some(e) = self.lyr.error.clone() {
            Self::note_line(ctx, c, &e, CORAL);
        }
        if !self.p.level.words.is_empty() && self.btn(ctx, c, "lyr_clear", &format!("CLEAR {} WORDS", self.p.level.words.len()), Some(Icon::Trash), false) {
            self.p.checkpoint_named("Clear lyrics");
            self.p.level.words.clear();
        }
    }

    /// The song folder's .lrc, if it has one.
    fn song_lrc(&self) -> Option<String> {
        let rd = std::fs::read_dir(&self.p.entry.dir).ok()?;
        let name = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n.to_lowercase().ends_with(".lrc"))?;
        self.p.entry.read_text(&name)
    }
}
