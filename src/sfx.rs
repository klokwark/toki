//! Sound effects: Toki's own synthesized set (see synth.rs).

use std::sync::Arc;

use crate::audio::{synth_click, Audio, SoundBuffer};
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
    Ambience,
    WhooshQuick,
    WhooshLight,
    WhooshTrailer,
    WhooshImpact,
    WhooshClear,
    WhooshFail,
}

const COUNT: usize = 33;

pub struct SfxBank {
    bufs: Vec<Option<Arc<SoundBuffer>>>,
    peaks: Vec<f32>,
    pub volume_scale: f32,
    /// Silences every effect (visualizer songs play the music alone).
    pub muted: bool,
}

/// Decode an embedded recording into a ready-to-play clip.
fn clip(bytes: &'static [u8], sr: f32, max_secs: f32, peak: f32) -> Option<SoundBuffer> {
    crate::audio::decode_bytes(bytes.to_vec(), Some("mp3")).ok().map(|(b, _)| synth::clip_from_sample(&b, sr, max_secs, peak))
}

impl SfxBank {
    pub fn new(rate: u32) -> SfxBank {
        let sr = rate as f32;
        let mut bufs: Vec<Option<Arc<SoundBuffer>>> = (0..COUNT).map(|_| None).collect();
        let mut set = |s: Sfx, b: SoundBuffer| bufs[s as usize] = Some(Arc::new(b));
        set(Sfx::Hit, synth::hit(sr));
        set(Sfx::HitSoft, synth::hit_soft(sr));
        // SMASH = recorded racket strike (CC0, see assets/sfx/CREDITS.txt) + sub thump.
        let smash = crate::audio::decode_bytes(include_bytes!("../assets/sfx/tennis-smash.mp3").to_vec(), Some("mp3"))
            .map(|(b, _)| synth::smash_from_sample(&b, sr))
            .unwrap_or_else(|_| synth::smash(sr));
        set(Sfx::Smash, smash);
        set(Sfx::SmashZap, synth::smash_zap(sr));
        set(Sfx::Miss, synth::miss(sr));
        set(Sfx::UiHover, synth::ui_hover(sr));
        set(Sfx::UiSelect, synth::ui_select(sr));
        set(Sfx::UiBack, synth::ui_back(sr));
        set(Sfx::UiToggle, synth::ui_toggle(sr));
        set(Sfx::UiScroll, synth::ui_nav(sr));
        set(Sfx::UiError, synth::ui_error(sr));
        set(Sfx::Glitch, synth::whoosh(sr));
        set(Sfx::Combo, synth::combo(sr));
        set(Sfx::Overdrive, synth::overdrive(sr));
        set(Sfx::Fail, synth::fail(sr));
        set(Sfx::Clear, synth::clear(sr));
        set(Sfx::Grade, synth::grade(sr));
        set(Sfx::Place, synth::tick(sr, 1760.0));
        set(Sfx::Remove, synth::tick(sr, 880.0));
        set(Sfx::Count, synth::tick(sr, 1400.0));
        set(Sfx::Wall, synth::wall(sr));
        set(Sfx::Start, synth::start(sr));
        set(Sfx::Metro, synth_click(1320.0, 0.08, rate));
        set(Sfx::MetroAccent, synth_click(1980.0, 0.1, rate));
        set(Sfx::Dodge, synth::dodge(sr));
        set(Sfx::Charge, synth::charge(sr));
        set(Sfx::Ambience, synth::ambience(sr));
        // Recorded whooshes (CC0, see assets/sfx/CREDITS.txt) for transitions and results.
        let whooshes: [(Sfx, &'static [u8], f32); 20] = [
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
        for (s, bytes, len) in whooshes {
            let b = clip(bytes, sr, len, 0.95).unwrap_or_else(|| synth::whoosh(sr));
            set(s, b);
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
        Sfx::Ambience => 0.5,
        Sfx::WhooshQuick => 0.5,
        Sfx::WhooshLight => 0.42,
        Sfx::WhooshTrailer => 0.45,
        Sfx::WhooshImpact => 0.62,
        Sfx::WhooshClear => 0.7,
        Sfx::WhooshFail => 0.7,
    }
}
