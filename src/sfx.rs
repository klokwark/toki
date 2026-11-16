//! Sound effects: Toki's own synthesized set, pre-rendered to assets/sfx/synth/*.wav by
//! `toki --export-assets` (recipes in synth.rs), plus CC0 recordings (assets/sfx/CREDITS.txt).
//! Both are embedded in the binary like the fonts.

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

impl SfxBank {
    pub fn new(rate: u32) -> SfxBank {
        let sr = rate as f32;
        let mut bufs: Vec<Option<Arc<SoundBuffer>>> = (0..COUNT).map(|_| None).collect();
        let mut set = |s: Sfx, b: SoundBuffer| bufs[s as usize] = Some(Arc::new(b));
        // 48 kHz files; the mixer resamples them when the device runs at another rate.
        for (s, name, bytes) in SYNTH {
            match crate::audio::decode_bytes(bytes.to_vec(), Some("wav")) {
                Ok((b, _)) => set(s, b),
                Err(e) => eprintln!("[sfx] {name}.wav: {e}"),
            }
        }
        // Recorded clips (CC0, see assets/sfx/CREDITS.txt): UI, transitions, results.
        let clips: [(Sfx, &'static [u8], f32); 20] = [
            (Sfx::UiHover, include_bytes!("../assets/sfx/ui-hover.mp3"), 0.3),
            (Sfx::UiScroll, include_bytes!("../assets/sfx/ui-scroll.mp3"), 0.3),
            (Sfx::UiSelect, include_bytes!("../assets/sfx/ui-confirm.mp3"), 0.9),
            (Sfx::UiBack, include_bytes!("../assets/sfx/ui-back.mp3"), 0.7),
            (Sfx::UiToggle, include_bytes!("../assets/sfx/ui-toggle.mp3"), 0.25),
            (Sfx::UiError, include_bytes!("../assets/sfx/ui-error.mp3"), 0.9),
            (Sfx::Miss, include_bytes!("../assets/sfx/miss-whiff.mp3"), 0.4),
            (Sfx::Dodge, include_bytes!("../assets/sfx/dodge-swish.mp3"), 0.4),
            (Sfx::Charge, include_bytes!("../assets/sfx/charge.mp3"), 1.1),
            (Sfx::Combo, include_bytes!("../assets/sfx/streak-ring.mp3"), 0.7),
            (Sfx::Count, include_bytes!("../assets/sfx/count-beep.mp3"), 0.3),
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
        let peaks = bufs.iter().map(|b| b.as_ref().map(|b| synth::peak_time(b)).unwrap_or(0.0)).collect();
        SfxBank { bufs, peaks, volume_scale: 1.0, muted: false }
    }

    /// Seconds from the start of a sound to its loudest moment.
    pub fn peak(&self, s: Sfx) -> f32 {
        self.peaks[s as usize]
    }

    /// Raw buffer (e.g. the ambience loop, played on the music bus).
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
        self.bufs[s as usize].as_ref().map(|b| audio.play_sfx_at(b, vol * base_gain(s) * self.volume_scale, 0.0, at))
    }

    pub fn play_ex(&self, audio: &Audio, s: Sfx, vol: f32, pan: f32, rate: f32) {
        if self.muted {
            return;
        }
        if let Some(b) = &self.bufs[s as usize] {
            audio.play_sfx(b, vol * base_gain(s) * self.volume_scale, pan, rate);
        }
    }
}

fn base_gain(s: Sfx) -> f32 {
    match s {
        Sfx::Hit => 0.7,
        Sfx::HitSoft => 0.45,
        Sfx::Smash => 0.9,
        Sfx::SmashZap => 0.35,
        Sfx::Miss => 0.35,
        Sfx::UiHover => 0.22,
        Sfx::UiSelect => 0.5,
        Sfx::UiBack => 0.45,
        Sfx::UiToggle => 0.4,
        Sfx::UiScroll => 0.3,
        Sfx::UiError => 0.4,
        Sfx::Glitch => 0.35,
        Sfx::Combo => 0.45,
        Sfx::Overdrive => 0.55,
        Sfx::Fail => 0.6,
        Sfx::Clear => 0.5,
        Sfx::Grade => 0.6,
        Sfx::Place => 0.45,
        Sfx::Remove => 0.45,
        Sfx::Count => 0.45,
        Sfx::Wall => 0.2,
        Sfx::Start => 0.5,
        Sfx::Metro => 0.5,
        Sfx::MetroAccent => 0.55,
        Sfx::Dodge => 0.4,
        Sfx::Charge => 0.32,
        Sfx::WhooshQuick => 0.5,
        Sfx::WhooshLight => 0.42,
        Sfx::WhooshTrailer => 0.45,
        Sfx::WhooshImpact => 0.62,
        Sfx::WhooshClear => 0.7,
        Sfx::WhooshFail => 0.7,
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
            assert!(diff <= 1e-5, "{name}.wav differs from its recipe by {diff}: re-run toki --export-assets assets");
        }
    }
}
