//! Sound effects: CC0 recordings (assets/sfx/CREDITS.txt) — the hits are takes of a real
//! impact — plus a few synthesized editor sounds pre-rendered to assets/sfx/synth/*.wav by
//! `toki --export-assets` (recipes in synth.rs).
//! Both are embedded in the binary like the fonts. The hit sounds can be swapped for another
//! hit-sound pack at runtime (`HIT_PACKS`, `SfxBank::set_hit_pack`).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::audio::{Audio, SoundBuffer};
use crate::synth;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sfx {
    Hit,
    HitSoft,
    Smash,
    SmashZap,
    Miss,
    UiHover,
    UiSelect,
    UiBack,
    UiToggle,
    UiScroll,
    UiError,
    Glitch,
    Combo,
    Overdrive,
    Fail,
    Clear,
    Grade,
    Place,
    Remove,
    Count,
    Wall,
    Start,
    Metro,
    MetroAccent,
    Dodge,
    Charge,
    WhooshQuick,
    WhooshLight,
    WhooshTrailer,
    WhooshImpact,
    WhooshClear,
    WhooshFail,
}

const COUNT: usize = 32;

pub struct SfxBank {
    bufs: Vec<Option<Arc<SoundBuffer>>>,
    peaks: Vec<f32>,
    pub volume_scale: f32,
    /// Silences every effect (visualizer songs play the music alone).
    pub muted: bool,
    /// Output rate the recorded clips are prepared at.
    rate: f32,
    /// Toki's own hit sounds (`HIT_SOUNDS` order), put back when a pack leaves a slot out.
    toki_hits: [Option<Arc<SoundBuffer>>; 4],
    /// Id of the hit pack in use (`HIT_PACKS`).
    hit_pack: &'static str,
    /// `preview_pack`'s phrase, rendered whenever the pack changes.
    preview: Option<Arc<SoundBuffer>>,
    /// Toki's catch sound is several takes of a real impact, played in turn so a run of
    /// catches never sounds like one sample on repeat.
    hit_takes: Vec<Arc<SoundBuffer>>,
    next_take: AtomicUsize,
}

/// The synthesized sounds, rendered from the recipes in synth.rs (`synth::recipe(name)`) at
/// `synth::EXPORT_RATE` as 32-bit float WAV: file name (assets/sfx/synth/<name>.wav) and bytes.
pub const SYNTH: [(Sfx, &str, &[u8]); 12] = [
    (Sfx::Hit, "hit", include_bytes!("../assets/sfx/synth/hit.wav")),
    (Sfx::HitSoft, "hit-soft", include_bytes!("../assets/sfx/synth/hit-soft.wav")),
    // SMASH = recorded racket strike (CC0) + synthesized sub thump.
    (Sfx::Smash, "smash", include_bytes!("../assets/sfx/synth/smash.wav")),
    (Sfx::SmashZap, "smash-zap", include_bytes!("../assets/sfx/synth/smash-zap.wav")),
    (Sfx::Overdrive, "overdrive", include_bytes!("../assets/sfx/synth/overdrive.wav")),
    (Sfx::Fail, "fail", include_bytes!("../assets/sfx/synth/fail.wav")),
    (Sfx::Clear, "clear", include_bytes!("../assets/sfx/synth/clear.wav")),
    (Sfx::Grade, "grade", include_bytes!("../assets/sfx/synth/grade.wav")),
    (Sfx::Remove, "remove", include_bytes!("../assets/sfx/synth/remove.wav")),
    (Sfx::Wall, "wall", include_bytes!("../assets/sfx/synth/wall.wav")),
    (Sfx::Metro, "metro", include_bytes!("../assets/sfx/synth/metro.wav")),
    (Sfx::MetroAccent, "metro-accent", include_bytes!("../assets/sfx/synth/metro-accent.wav")),
];

/// Decode an embedded recording into a ready-to-play clip.
fn clip(bytes: &'static [u8], sr: f32, max_secs: f32, peak: f32) -> Option<SoundBuffer> {
    crate::audio::decode_bytes(bytes.to_vec(), Some("mp3")).ok().map(|(b, _)| synth::clip_from_sample(&b, sr, max_secs, peak))
}

// ====================================================================== hit-sound packs

/// Selectable hit-sound packs: (id stored in `settings.hit_pack`, display name). The first is
/// the default, Toki's own recorded hits (takes of a real impact); the others swap in CC0 recordings
/// (assets/sfx/packs/<id>/*.ogg, sources in assets/sfx/CREDITS.txt).
///
/// A settings picker calls `ctx.sfx.set_hit_pack(id)` (instant, no restart), saves the id in
/// `settings.hit_pack`, and can let the player hear it with `ctx.sfx.preview_pack(&ctx.audio, 1.0)`
/// (or just `ctx.play(Sfx::Hit)`).
pub const HIT_PACKS: &[(&str, &str)] = &[("toki", "TOKI"), ("drums", "DRUM KIT"), ("wood", "WOODBLOCK"), ("chime", "CHIME")];

/// The sounds a hit pack can replace. A pack that leaves one out keeps Toki's own.
pub const HIT_SOUNDS: [Sfx; 4] = [Sfx::Hit, Sfx::HitSoft, Sfx::Smash, Sfx::SmashZap];

/// The `HIT_PACKS` id `id` names (case and spaces ignored), or "toki" for an unknown one.
pub fn hit_pack_id(id: &str) -> &'static str {
    let id = id.trim();
    HIT_PACKS.iter().find(|(i, _)| i.eq_ignore_ascii_case(id)).map(|(i, _)| *i).unwrap_or(HIT_PACKS[0].0)
}

/// Position of a pack in `HIT_PACKS` (0 = "toki" for an unknown id), e.g. for a picker row.
#[allow(dead_code)] // API for the settings picker
pub fn hit_pack_index(id: &str) -> usize {
    let id = hit_pack_id(id);
    HIT_PACKS.iter().position(|(i, _)| *i == id).unwrap_or(0)
}

/// One sound of a pack: CC0 excerpts layered (each trimmed to its onset and normalised to 1,
/// then scaled by its gain), peak-limited by `limit` dB and normalised to `peak`. Recordings
/// have much spikier peaks than Toki's saturated synth hits; `limit` + `peak` bring each one to
/// about the loudness of Toki's sound in that slot (`pack_levels_match_toki` test).
struct PackSound {
    sfx: Sfx,
    layers: &'static [(&'static [u8], f32)],
    /// Longest it may ring (s); the last 18 % fades out.
    secs: f32,
    limit: f32,
    peak: f32,
}

/// An excerpt in assets/sfx/packs/ (cut, mono, Ogg Vorbis; see assets/sfx/CREDITS.txt).
macro_rules! pack_file {
    ($p:literal) => {
        include_bytes!(concat!("../assets/sfx/packs/", $p, ".ogg"))
    };
}

const KICK: &[u8] = pack_file!("drums/kick");
const HAT: &[u8] = pack_file!("drums/hat");
const SNARE: &[u8] = pack_file!("drums/snare");
const BLOCK_LOW: &[u8] = pack_file!("wood/block-low");
const BLOCK_HIGH: &[u8] = pack_file!("wood/block-high");
const KNOCK: &[u8] = pack_file!("wood/knock");
const HAMMER: &[u8] = pack_file!("wood/hammer");
const PING: &[u8] = pack_file!("chime/ping");
const PLUCK: &[u8] = pack_file!("chime/pluck");
const GLASS: &[u8] = pack_file!("chime/glass");
const BELL: &[u8] = pack_file!("chime/bell");

/// Toki's own catch sound: five takes of a light impact (Kenney "Impact Sounds", CC0,
/// assets/sfx/CREDITS.txt), unchanged files, each a single-layer pack sound.
macro_rules! take {
    ($n:literal) => {
        &[(include_bytes!(concat!("../assets/sfx/hits/impact-light-", $n, ".ogg")), 1.0)]
    };
}
const TAKES: [&[(&[u8], f32)]; 5] = [take!("0"), take!("1"), take!("2"), take!("3"), take!("4")];

/// A catch: one take (tight, ~0.14 s).
fn toki_hit(take: &'static [(&'static [u8], f32)]) -> PackSound {
    PackSound { sfx: Sfx::Hit, layers: take, secs: 0.14, limit: 4.0, peak: 0.9 }
}

/// What every pack but "toki" plays. None replaces SMASH-ZAP, so it stays Toki's.
const PACKS: &[(&str, &[PackSound])] = &[
    // DRUM KIT: a kick on every catch, a closed hi-hat on chain balls, snare + kick on a SMASH.
    (
        "drums",
        &[
            PackSound { sfx: Sfx::Hit, layers: &[(KICK, 1.0)], secs: 0.24, limit: 3.0, peak: 0.46 },
            PackSound { sfx: Sfx::HitSoft, layers: &[(HAT, 1.0)], secs: 0.07, limit: 0.0, peak: 0.31 },
            PackSound { sfx: Sfx::Smash, layers: &[(SNARE, 1.0), (KICK, 0.8)], secs: 0.48, limit: 6.0, peak: 1.0 },
        ],
    ),
    // WOODBLOCK: a wood block over a wooden knock, a higher block alone for chain balls, and a
    // wooden hammer blow with both on a SMASH.
    (
        "wood",
        &[
            PackSound { sfx: Sfx::Hit, layers: &[(BLOCK_LOW, 1.0), (KNOCK, 0.6)], secs: 0.22, limit: 8.0, peak: 0.54 },
            PackSound { sfx: Sfx::HitSoft, layers: &[(BLOCK_HIGH, 1.0)], secs: 0.14, limit: 0.0, peak: 0.32 },
            PackSound { sfx: Sfx::Smash, layers: &[(HAMMER, 1.0), (KNOCK, 0.6), (BLOCK_LOW, 0.7)], secs: 0.4, limit: 7.0, peak: 1.0 },
        ],
    ),
    // CHIME: a glass ping with a synth pluck on its attack, a short glass tink for chain balls,
    // a struck bell over the ping on a SMASH.
    (
        "chime",
        &[
            PackSound { sfx: Sfx::Hit, layers: &[(PING, 1.0), (PLUCK, 0.4)], secs: 0.2, limit: 3.5, peak: 0.38 },
            PackSound { sfx: Sfx::HitSoft, layers: &[(GLASS, 1.0)], secs: 0.12, limit: 7.0, peak: 0.37 },
            PackSound { sfx: Sfx::Smash, layers: &[(BELL, 1.0), (PING, 0.5)], secs: 0.9, limit: 6.0, peak: 0.95 },
        ],
    ),
];

/// Decode, trim, mix and level one pack sound at the output rate `sr`.
fn render_pack_sound(p: &PackSound, sr: f32) -> Result<SoundBuffer, String> {
    let mut mix: Vec<f32> = Vec::new();
    for (bytes, gain) in p.layers {
        let (b, _) = crate::audio::decode_bytes(bytes.to_vec(), Some("ogg"))?;
        let c = synth::clip_from_sample(&b, sr, p.secs, 1.0);
        if mix.len() < c.samples.len() {
            mix.resize(c.samples.len(), 0.0);
        }
        for (m, v) in mix.iter_mut().zip(&c.samples) {
            *m += v * gain;
        }
    }
    synth::limit(&mut mix, sr, p.limit, 0.02);
    let pk = mix.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if pk.is_nan() || pk <= 1e-4 {
        return Err("no audio".into());
    }
    for v in &mut mix {
        *v *= p.peak / pk;
    }
    Ok(SoundBuffer { samples: mix, rate: sr as u32 })
}

/// `preview_pack`'s phrase: (start s, sound, volume as the game plays it).
const PREVIEW: [(f32, Sfx, f32); 5] =
    [(0.0, Sfx::Hit, 1.0), (0.24, Sfx::Hit, 1.0), (0.48, Sfx::HitSoft, 0.55), (0.6, Sfx::HitSoft, 0.55), (0.72, Sfx::Smash, 1.0)];

/// Add `b` (any rate, linearly resampled to `sr`) into the interleaved stereo `out` at `at` s.
fn mix_into(out: &mut Vec<f32>, b: &SoundBuffer, sr: f32, at: f32, gain: f32) {
    let step = b.rate as f32 / sr;
    let frames = b.frames();
    let n = (frames as f32 / step) as usize;
    let start = (at * sr) as usize;
    if out.len() < (start + n) * 2 {
        out.resize((start + n) * 2, 0.0);
    }
    for i in 0..n {
        let pos = i as f32 * step;
        let k = pos as usize;
        if k + 1 >= frames {
            break;
        }
        let f = pos - k as f32;
        for c in 0..2 {
            let (a, z) = (b.samples[k * 2 + c], b.samples[(k + 1) * 2 + c]);
            out[(start + i) * 2 + c] += (a + (z - a) * f) * gain;
        }
    }
}

impl SfxBank {
    pub fn new(rate: u32) -> SfxBank {
        let sr = rate as f32;
        let mut bufs: Vec<Option<Arc<SoundBuffer>>> = (0..COUNT).map(|_| None).collect();
        let mut set = |s: Sfx, b: SoundBuffer| bufs[s as usize] = Some(Arc::new(b));
        // 48 kHz files; the mixer resamples them when the device runs at another rate.
        for (s, name, bytes) in SYNTH {
            match crate::audio::decode_bytes(bytes.to_vec(), Some("wav")) {
                Ok((b, _)) => set(s, b),
                Err(e) => elog!("[sfx] {name}.wav: {e}"),
            }
        }
        // Recorded clips (CC0, see assets/sfx/CREDITS.txt): UI, transitions, results.
        let clips: [(Sfx, &'static [u8], f32); 19] = [
            (Sfx::UiHover, include_bytes!("../assets/sfx/ui-hover.mp3"), 0.3),
            (Sfx::UiScroll, include_bytes!("../assets/sfx/ui-scroll.mp3"), 0.3),
            (Sfx::UiSelect, include_bytes!("../assets/sfx/ui-confirm.mp3"), 0.9),
            (Sfx::UiBack, include_bytes!("../assets/sfx/ui-back.mp3"), 0.7),
            (Sfx::UiToggle, include_bytes!("../assets/sfx/ui-toggle.mp3"), 0.25),
            (Sfx::UiError, include_bytes!("../assets/sfx/ui-error.mp3"), 0.9),
            (Sfx::Miss, include_bytes!("../assets/sfx/miss-whiff.mp3"), 0.4),
            (Sfx::Dodge, include_bytes!("../assets/sfx/dodge-swish.mp3"), 0.4),
            // Overdrive: a soft real whoosh (the old 8-bit power-up was too much).
            (Sfx::Charge, include_bytes!("../assets/sfx/whoosh-light.mp3"), 1.2),
            (Sfx::Combo, include_bytes!("../assets/sfx/streak-ring.mp3"), 0.7),
            (Sfx::Place, include_bytes!("../assets/sfx/editor-click.mp3"), 0.25),
            (Sfx::Start, include_bytes!("../assets/sfx/whoosh-trailer.mp3"), 1.4),
            (Sfx::Glitch, include_bytes!("../assets/sfx/whoosh-quick.mp3"), 1.0),
            (Sfx::WhooshQuick, include_bytes!("../assets/sfx/whoosh-quick.mp3"), 1.2),
            (Sfx::WhooshLight, include_bytes!("../assets/sfx/whoosh-light.mp3"), 1.6),
            (Sfx::WhooshTrailer, include_bytes!("../assets/sfx/whoosh-trailer.mp3"), 1.6),
            (Sfx::WhooshImpact, include_bytes!("../assets/sfx/whoosh-impact.mp3"), 2.4),
            (Sfx::WhooshClear, include_bytes!("../assets/sfx/whoosh-clear.mp3"), 2.8),
            (Sfx::WhooshFail, include_bytes!("../assets/sfx/whoosh-fail.mp3"), 1.75),
        ];
        for (s, bytes, len) in clips {
            if let Some(b) = clip(bytes, sr, len, 0.95) {
                set(s, b);
            }
        }
        // The countdown: a real wood block, like a drummer's count-in.
        if let Ok((b, _)) = crate::audio::decode_bytes(BLOCK_HIGH.to_vec(), Some("ogg")) {
            set(Sfx::Count, synth::clip_from_sample(&b, sr, 0.14, 0.9));
        }
        // Toki's hits are recordings now: takes of a real impact for a catch, the same impact
        // lighter and shorter for chain balls, the recorded racket strike alone for a SMASH.
        let mut hit_takes = Vec::new();
        for take in TAKES {
            match render_pack_sound(&toki_hit(take), sr) {
                Ok(b) => hit_takes.push(Arc::new(b)),
                Err(e) => elog!("[sfx] hit take: {e}"),
            }
        }
        if let Some(first) = hit_takes.first() {
            bufs[Sfx::Hit as usize] = Some(first.clone());
        }
        let soft = PackSound { sfx: Sfx::HitSoft, layers: TAKES[3], secs: 0.07, limit: 4.0, peak: 0.6 };
        match render_pack_sound(&soft, sr) {
            Ok(b) => bufs[Sfx::HitSoft as usize] = Some(Arc::new(b)),
            Err(e) => elog!("[sfx] chain tick: {e}"),
        }
        if let Some(b) = clip(include_bytes!("../assets/sfx/tennis-smash.mp3"), sr, 0.45, 0.95) {
            bufs[Sfx::Smash as usize] = Some(Arc::new(b));
        }
        let peaks = bufs.iter().map(|b| b.as_ref().map(|b| synth::peak_time(b)).unwrap_or(0.0)).collect();
        let toki_hits = HIT_SOUNDS.map(|s| bufs[s as usize].clone());
        let mut bank = SfxBank { bufs, peaks, volume_scale: 1.0, muted: false, rate: sr, toki_hits, hit_pack: HIT_PACKS[0].0, preview: None, hit_takes, next_take: AtomicUsize::new(0) };
        bank.preview = Some(Arc::new(bank.render_preview()));
        bank
    }

    /// `new` + `set_hit_pack` (startup: `SfxBank::new(rate).with_hit_pack(&settings.hit_pack)`).
    pub fn with_hit_pack(mut self, id: &str) -> SfxBank {
        self.set_hit_pack(id);
        self
    }

    /// Switch the hit sounds (`HIT_SOUNDS`) to another pack of `HIT_PACKS` at once, no restart.
    /// Unknown ids select "toki". Sounds already scheduled keep playing the old pack.
    pub fn set_hit_pack(&mut self, id: &str) {
        let id = hit_pack_id(id);
        for (s, b) in HIT_SOUNDS.iter().zip(&self.toki_hits) {
            self.bufs[*s as usize] = b.clone();
        }
        for p in PACKS.iter().filter(|(pid, _)| *pid == id).flat_map(|(_, sounds)| sounds.iter()) {
            match render_pack_sound(p, self.rate) {
                Ok(b) => self.bufs[p.sfx as usize] = Some(Arc::new(b)),
                Err(e) => elog!("[sfx] hit pack {id} {:?}: {e}", p.sfx),
            }
        }
        for s in HIT_SOUNDS {
            self.peaks[s as usize] = self.bufs[s as usize].as_ref().map(|b| synth::peak_time(b)).unwrap_or(0.0);
        }
        self.hit_pack = id;
        self.preview = Some(Arc::new(self.render_preview()));
    }

    /// Id of the hit pack in use (always one of `HIT_PACKS`).
    #[allow(dead_code)] // API for the settings picker
    pub fn hit_pack(&self) -> &'static str {
        self.hit_pack
    }

    /// Play a short phrase in the current hit pack, the way a song plays it: two catches, two
    /// chain balls, a SMASH (about a second). For the settings picker, right after `set_hit_pack`.
    #[allow(dead_code)] // API for the settings picker
    pub fn preview_pack(&self, audio: &Audio, vol: f32) {
        if self.muted {
            return;
        }
        if let Some(b) = &self.preview {
            audio.play_sfx(b, vol * self.volume_scale, 0.0, 1.0);
        }
    }

    /// `preview_pack`'s phrase as one buffer at the output rate (each sound at its game gain).
    fn render_preview(&self) -> SoundBuffer {
        let mut out = Vec::new();
        for (at, s, vol) in PREVIEW {
            if let Some(b) = &self.bufs[s as usize] {
                mix_into(&mut out, b, self.rate, at, vol * base_gain(s));
            }
        }
        SoundBuffer { samples: out, rate: self.rate as u32 }
    }

    /// Seconds from the start of a sound to its loudest moment.
    pub fn peak(&self, s: Sfx) -> f32 {
        self.peaks[s as usize]
    }

    /// Raw buffer of a sound (e.g. to play it on the music bus).
    pub fn buffer(&self, s: Sfx) -> Option<Arc<SoundBuffer>> {
        self.bufs[s as usize].clone()
    }

    pub fn play(&self, audio: &Audio, s: Sfx, vol: f32) {
        self.play_ex(audio, s, vol, 0.0, 1.0);
    }

    /// Schedule at an exact music time (sample accurate). Returns a cancel id.
    pub fn play_at(&self, audio: &mut Audio, s: Sfx, vol: f32, at: f64) -> Option<u64> {
        if self.muted {
            return None;
        }
        self.buf_for(s).map(|b| audio.play_sfx_at(&b, vol * base_gain(s) * self.volume_scale, 0.0, at))
    }

    /// The buffer to play for `s`: Toki's catch rotates through its takes.
    fn buf_for(&self, s: Sfx) -> Option<Arc<SoundBuffer>> {
        if s == Sfx::Hit && self.hit_pack == HIT_PACKS[0].0 && !self.hit_takes.is_empty() {
            let i = self.next_take.fetch_add(1, Ordering::Relaxed) % self.hit_takes.len();
            return Some(self.hit_takes[i].clone());
        }
        self.bufs[s as usize].clone()
    }

    pub fn play_ex(&self, audio: &Audio, s: Sfx, vol: f32, pan: f32, rate: f32) {
        if self.muted {
            return;
        }
        if let Some(b) = self.buf_for(s) {
            audio.play_sfx(&b, vol * base_gain(s) * self.volume_scale, pan, rate);
        }
    }
}

fn base_gain(s: Sfx) -> f32 {
    match s {
        Sfx::Hit => 0.42,
        Sfx::HitSoft => 0.24,
        Sfx::Smash => 0.5,
        Sfx::SmashZap => 0.35,
        Sfx::Miss => 0.22,
        Sfx::UiHover => 0.22,
        Sfx::UiSelect => 0.5,
        Sfx::UiBack => 0.45,
        Sfx::UiToggle => 0.4,
        Sfx::UiScroll => 0.3,
        Sfx::UiError => 0.4,
        Sfx::Glitch => 0.22,
        Sfx::Combo => 0.2,
        Sfx::Overdrive => 0.55,
        Sfx::Fail => 0.6,
        Sfx::Clear => 0.5,
        Sfx::Grade => 0.6,
        Sfx::Place => 0.45,
        Sfx::Remove => 0.45,
        Sfx::Count => 0.28,
        Sfx::Wall => 0.2,
        Sfx::Start => 0.3,
        Sfx::Metro => 0.5,
        Sfx::MetroAccent => 0.55,
        Sfx::Dodge => 0.25,
        Sfx::Charge => 0.2,
        Sfx::WhooshQuick => 0.5,
        Sfx::WhooshLight => 0.42,
        Sfx::WhooshTrailer => 0.45,
        Sfx::WhooshImpact => 0.62,
        Sfx::WhooshClear => 0.45,
        Sfx::WhooshFail => 0.45,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipped WAVs are what the recipes in synth.rs render (bit-exact on the machine that
    /// exported them; other platforms' libm may differ in the last float bits).
    #[test]
    fn shipped_sounds_match_recipes() {
        for (_, name, bytes) in SYNTH {
            let (file, _) = crate::audio::decode_bytes(bytes.to_vec(), Some("wav")).unwrap_or_else(|e| panic!("{name}.wav: {e}"));
            let made = synth::recipe(name, synth::EXPORT_RATE as f32).unwrap_or_else(|| panic!("no recipe for {name}"));
            assert_eq!(file.rate, synth::EXPORT_RATE, "{name}.wav rate");
            assert_eq!(file.samples.len(), made.samples.len(), "{name}.wav length: re-run toki --export-assets assets");
            let diff = file.samples.iter().zip(&made.samples).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
            // 5e-4 ≈ 16 steps of 16-bit audio: libm differences (macOS shows ~1e-4) pass,
            // a changed recipe doesn't.
            assert!(diff <= 5e-4, "{name}.wav differs from its recipe by {diff}: re-run toki --export-assets assets");
        }
    }

    const SR: u32 = 48_000;

    /// Short-term loudness (dB): ITU-R BS.1770 K-weighting (its 48 kHz coefficients), then the
    /// loudest 100 ms mean square, both channels summed.
    fn loudness(b: &SoundBuffer) -> f32 {
        assert_eq!(b.rate, SR);
        let biquad = |x: &[f32], bc: [f64; 3], ac: [f64; 2]| -> Vec<f32> {
            let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            x.iter()
                .map(|&v| {
                    let v = v as f64;
                    let y = bc[0] * v + bc[1] * x1 + bc[2] * x2 - ac[0] * y1 - ac[1] * y2;
                    (x2, x1, y2, y1) = (x1, v, y1, y);
                    y as f32
                })
                .collect()
        };
        let mut energy = vec![0.0f32; b.frames()];
        for c in 0..2 {
            let ch: Vec<f32> = b.samples.iter().skip(c).step_by(2).copied().collect();
            let shelf = biquad(&ch, [1.53512485958697, -2.69169618940638, 1.19839281085285], [-1.69065929318241, 0.73248077421585]);
            let hp = biquad(&shelf, [1.0, -2.0, 1.0], [-1.99004745483398, 0.99007225036621]);
            for (e, v) in energy.iter_mut().zip(hp) {
                *e += v * v;
            }
        }
        let win = (SR / 10) as usize;
        let (mut sum, mut best) = (0.0f64, 0.0f64);
        for i in 0..energy.len() {
            sum += energy[i] as f64;
            if i >= win {
                sum -= energy[i - win] as f64;
            }
            best = best.max(sum);
        }
        (10.0 * (best / win as f64 + 1e-12).log10()) as f32 - 0.691
    }

    fn write_wav(path: &str, b: &SoundBuffer) {
        let data_len = (b.samples.len() * 2) as u32;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        for v in [16u32.to_le_bytes(), [1, 0, 2, 0], b.rate.to_le_bytes(), (b.rate * 4).to_le_bytes(), [4, 0, 16, 0]] {
            out.extend_from_slice(&v);
        }
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for s in &b.samples {
            out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn hit_pack_list_is_consistent() {
        assert_eq!(HIT_PACKS[0].0, "toki");
        for (i, (id, name)) in HIT_PACKS.iter().enumerate() {
            assert!(!name.is_empty() && *id == id.to_ascii_lowercase(), "{id}");
            assert_eq!(HIT_PACKS.iter().filter(|(j, _)| j == id).count(), 1, "duplicate id {id}");
            assert_eq!(hit_pack_index(id), i);
            assert_eq!(PACKS.iter().any(|(p, _)| p == id), i > 0, "{id}: PACKS entry");
        }
        for (id, _) in PACKS {
            assert!(HIT_PACKS.iter().any(|(i, _)| i == id), "{id} missing from HIT_PACKS");
        }
        assert_eq!(hit_pack_id(" DRUMS "), "drums");
        for unknown in ["", "nope", "toki2"] {
            assert_eq!(hit_pack_id(unknown), "toki");
            assert_eq!(hit_pack_index(unknown), 0);
        }
    }

    /// Every pack decodes, has HIT, HIT-SOFT and SMASH, and each is short, clean, starts on the
    /// beat and peaks where it should. TOKI_SFX_OUT=dir also writes them as WAVs to listen to.
    #[test]
    fn hit_packs_render() {
        let dir = std::env::var("TOKI_SFX_OUT").ok();
        for (id, sounds) in PACKS {
            for need in [Sfx::Hit, Sfx::HitSoft, Sfx::Smash] {
                assert!(sounds.iter().any(|p| p.sfx == need), "{id} has no {need:?}");
            }
            for p in sounds.iter() {
                assert!(HIT_SOUNDS.contains(&p.sfx), "{id}: {:?} is not a hit sound", p.sfx);
                let b = render_pack_sound(p, SR as f32).unwrap_or_else(|e| panic!("{id} {:?}: {e}", p.sfx));
                let secs = b.duration() as f32;
                let max = match p.sfx {
                    Sfx::Hit => 0.3,
                    Sfx::HitSoft => 0.2,
                    _ => 1.0,
                };
                assert!(secs >= 0.04 && secs <= max && secs <= p.secs + 0.01, "{id} {:?}: {secs} s", p.sfx);
                assert!(b.samples.iter().all(|v| v.is_finite()), "{id} {:?}: NaN", p.sfx);
                let peak = b.samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!((peak - p.peak).abs() < 1e-3 && peak <= 1.0, "{id} {:?}: peak {peak}", p.sfx);
                // On the beat: loud within 15 ms, loudest within 60 ms, quiet at the very end.
                let first = b.samples[..(SR as usize * 15 / 1000) * 2].iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(first > peak * 0.3, "{id} {:?}: slow attack ({first})", p.sfx);
                assert!(synth::peak_time(&b) <= 0.06, "{id} {:?}: peaks at {} s", p.sfx, synth::peak_time(&b));
                let tail = b.samples[b.samples.len() - 8..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(tail < 0.01, "{id} {:?}: clicks at the end ({tail})", p.sfx);
                println!("{id:<6} {:<8} {:>4.0} ms  peak {peak:.2}  {:>6.1} dB", format!("{:?}", p.sfx), secs * 1000.0, loudness(&b));
                if let Some(d) = &dir {
                    write_wav(&format!("{d}/{id}-{:?}.wav", p.sfx), &b);
                }
            }
        }
    }

    /// Each pack sound plays about as loud as Toki's own sound in that slot.
    #[test]
    fn pack_levels_match_toki() {
        let bank = SfxBank::new(SR);
        let mut off = Vec::new();
        for (id, sounds) in PACKS {
            for p in sounds.iter() {
                let b = render_pack_sound(p, SR as f32).unwrap();
                let i = HIT_SOUNDS.iter().position(|s| *s == p.sfx).unwrap();
                let (l, t) = (loudness(&b), loudness(bank.toki_hits[i].as_ref().unwrap()));
                println!("{id:<6} {:<8} {l:6.1} dB, toki {t:6.1} dB: {:+.1}", format!("{:?}", p.sfx), l - t);
                if (l - t).abs() > 1.5 {
                    off.push(format!("{id} {:?} {:+.1} dB", p.sfx, l - t));
                }
            }
        }
        assert!(off.is_empty(), "off Toki's level: {off:?}");
    }

    #[test]
    fn switching_packs_swaps_hit_sounds() {
        let mut bank = SfxBank::new(SR);
        assert_eq!(bank.hit_pack(), "toki");
        let toki: Vec<_> = HIT_SOUNDS.iter().map(|s| bank.buffer(*s).expect("toki sound")).collect();
        let others: Vec<_> = [Sfx::Miss, Sfx::UiSelect, Sfx::Overdrive].iter().map(|s| bank.buffer(*s).unwrap()).collect();
        let dir = std::env::var("TOKI_SFX_OUT").ok();
        for (id, _) in HIT_PACKS.iter().rev() {
            bank.set_hit_pack(id);
            assert_eq!(bank.hit_pack(), *id);
            for (s, t) in HIT_SOUNDS.iter().zip(&toki) {
                let b = bank.buffer(*s).unwrap();
                let replaced = PACKS.iter().any(|(p, ss)| p == id && ss.iter().any(|x| x.sfx == *s));
                assert_eq!(!Arc::ptr_eq(&b, t), replaced, "{id} {s:?}");
                assert_eq!(bank.peak(*s), synth::peak_time(&b), "{id} {s:?} peak");
            }
            // Nothing else changes.
            for (s, o) in [Sfx::Miss, Sfx::UiSelect, Sfx::Overdrive].iter().zip(&others) {
                assert!(Arc::ptr_eq(&bank.buffer(*s).unwrap(), o), "{id} touched {s:?}");
            }
            let pv = bank.preview.clone().expect("preview");
            let pk = pv.samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(pv.duration() > 0.75 && pv.duration() < 2.0 && pk > 0.2 && pk <= 1.0, "{id} preview: {} s, peak {pk}", pv.duration());
            if let Some(d) = &dir {
                write_wav(&format!("{d}/preview-{id}.wav"), &pv);
            }
        }
        bank.set_hit_pack("drums");
        bank.set_hit_pack("no-such-pack");
        assert_eq!(bank.hit_pack(), "toki");
        for (s, t) in HIT_SOUNDS.iter().zip(&toki) {
            assert!(Arc::ptr_eq(&bank.buffer(*s).unwrap(), t), "{s:?} not back to toki");
        }
        assert_eq!(SfxBank::new(SR).with_hit_pack("Wood").hit_pack(), "wood");
        assert_eq!(SfxBank::new(SR).with_hit_pack("").hit_pack(), "toki");
    }
}
