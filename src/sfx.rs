//! Sound effects: CC0 recordings (assets/sfx/CREDITS.txt) — the hits are takes of a real
//! impact — plus a few synthesized editor sounds pre-rendered to assets/sfx/synth/*.wav by
//! `toki --export-assets` (recipes in synth.rs).
//! Both are embedded in the binary like the fonts. The hit sounds can be swapped for another
//! hit-sound pack at runtime (`HIT_PACKS`, `SfxBank::set_hit_pack`).

use std::cell::Cell;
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
    // The menu kit (`UI_KIT`). Hover and slider ticks go through `SfxBank::hover` / `tick`
    // (`ctx.hover_sfx`, `ctx.tick_sfx`), which pitch and throttle them.
    /// An overlay, panel or dropdown opens: an airy swoosh up.
    UiOpen,
    /// …and closes: the swoosh going down.
    UiClose,
    /// A switch turned off (`UiToggle` is on).
    UiToggleOff,
    /// Sliders and list / carousel scrolling (`tick`).
    UiTick,
    /// The main menu's button row slides out…
    UiExpand,
    /// …and folds back.
    UiCollapse,
    /// A normal screen change (the wipe between menus).
    UiSwipe,
    /// The big logo clicked / entering the menu: a short chord.
    UiSting,
    /// A toast or notification.
    UiNotify,
    /// Results: one step of the accuracy filling up (played rising, `tick` style).
    ResultTick,
    /// Results: the grade lands.
    ResultReveal,
}

const COUNT: usize = 43;

/// Off until Toki has a proper sound pack: everything but the menu scroll tick and the Song
/// Builder's tools (metronome, place / remove clicks; its note ticks go through `play_tool_at`).
/// The slots, packs and every call stay, so a new pack only has to fill them and this list
/// shrinks.
pub fn silenced(s: Sfx) -> bool {
    // 0.4.1: the menus' sounds are back (the supplied click for hover / select / back / toggles,
    // the light whooshes for screens and panels); the game's own effects wait for the new pack.
    !matches!(
        s,
        Sfx::UiScroll
            | Sfx::Metro
            | Sfx::MetroAccent
            | Sfx::Place
            | Sfx::Remove
            | Sfx::UiHover
            | Sfx::UiSelect
            | Sfx::UiBack
            | Sfx::UiToggle
            | Sfx::UiToggleOff
            | Sfx::UiTick
            | Sfx::UiError
            | Sfx::UiOpen
            | Sfx::UiClose
            | Sfx::UiExpand
            | Sfx::UiCollapse
            | Sfx::UiSwipe
            | Sfx::UiSting
            | Sfx::UiNotify
            // The results screen's recorded whooshes (sweep in, grade stamp, new best).
            | Sfx::WhooshQuick
            | Sfx::WhooshLight
            | Sfx::WhooshImpact
            | Sfx::WhooshTrailer
    )
}

/// The HIT SOUNDS settings (on/off, pack) only show while hit sounds can be heard.
pub fn hit_sounds_available() -> bool {
    !silenced(Sfx::Hit)
}

pub struct SfxBank {
    bufs: Vec<Option<Arc<SoundBuffer>>>,
    peaks: Vec<f32>,
    pub volume_scale: f32,
    /// Silences every effect (visualizer songs play the music alone).
    pub muted: bool,
    /// Output rate the recorded clips are prepared at.
    rate: f32,
    /// The built-in (synthesized) hit sounds (`HIT_SOUNDS` order), kept in the slots a pack
    /// leaves out (SMASH-ZAP).
    base_hits: [Option<Arc<SoundBuffer>>; 4],
    /// Id of the hit pack in use (`HIT_PACKS`).
    hit_pack: &'static str,
    /// `preview_pack`'s phrase, rendered whenever the pack changes.
    preview: Option<Arc<SoundBuffer>>,
    /// The pack's catch takes (several hits of the same instrument), played in turn so a run
    /// of catches never sounds like one sample on repeat.
    hit_takes: Vec<Arc<SoundBuffer>>,
    next_take: AtomicUsize,
    /// `hover` / `tick` throttling: when each last played (the caller's clock, s), and the
    /// seed of the hover's little pitch wobble.
    hover_at: Cell<f64>,
    tick_at: Cell<f64>,
    seed: Cell<u32>,
}

/// Hover ticks climb this scale (semitones) with the item's index, wrapping every 8 items, so
/// moving down a list plays a gentle rising run.
const HOVER_STEPS: [f32; 8] = [0.0, 2.0, 4.0, 5.0, 7.0, 9.0, 11.0, 12.0];
/// Playback rate of the first step (the scale sits around the sound's own pitch).
const HOVER_BASE: f32 = 0.84;
/// No two hover ticks closer than this (s): a fast sweep across a list plays a light patter,
/// not a machine gun. Ticks that come close after the last one are also played softer.
const HOVER_GAP: f64 = 0.045;
const HOVER_SOFT: f64 = 0.12;
/// Slider / scroll ticks: at most one per this many seconds.
const TICK_GAP: f64 = 0.035;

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
/// the default. All but the drum kit are studio recordings of real instruments and objects
/// (University of Iowa Musical Instrument Samples, free to use; assets/sfx/studio/, cut by
/// tools/sfx_studio.py, sources in assets/sfx/CREDITS.txt).
///
/// A settings picker calls `ctx.sfx.set_hit_pack(id)` (instant, no restart), saves the id in
/// `settings.hit_pack`, and can let the player hear it with `ctx.sfx.preview_pack(&ctx.audio, 1.0)`
/// (or just `ctx.play(Sfx::Hit)`).
/// The names here are English; `hit_pack_name` gives them in the current language.
pub const HIT_PACKS: &[(&str, &str)] = &[("toki", "EUPHONIA"), ("claves", "CLAVES"), ("wood", "WOODBLOCK"), ("chime", "CHIME"), ("ball", "BALL"), ("drums", "DRUM KIT")];

/// A hit pack's name (`HIT_PACKS` id) as the settings show it, in the current language.
#[allow(dead_code)] // for the settings picker as the menus move to t!
pub fn hit_pack_name(id: &str) -> &'static str {
    match id {
        "claves" => t!("core.hitpack.claves"),
        "wood" => t!("core.hitpack.wood"),
        "chime" => t!("core.hitpack.chime"),
        "ball" => t!("core.hitpack.ball"),
        "drums" => t!("core.hitpack.drums"),
        _ => "EUPHONIA",
    }
}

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

/// One sound of a pack: recordings layered (each trimmed to its onset and normalised to 1,
/// then scaled by its gain), peak-limited by `limit` dB, then levelled to its slot's loudness
/// (`slot_loudness`): every pack, and every take, plays equally loud.
struct PackSound {
    sfx: Sfx,
    layers: &'static [(&'static [u8], f32)],
    /// Longest it may ring (s); the last 18 % fades out.
    secs: f32,
    limit: f32,
}

/// Short-term loudness a hit sound is levelled to (dB, `loudness`): what Toki's hit sounds
/// were tuned to in play.
fn slot_loudness(s: Sfx) -> f32 {
    match s {
        Sfx::Hit => -13.5,
        Sfx::HitSoft => -19.3,
        _ => -7.4,
    }
}

/// Short-term loudness (dB) of interleaved stereo: ITU-R BS.1770 K-weighting (its 48 kHz
/// coefficients; at 44.1 kHz it reads within a fraction of a dB), then the loudest 100 ms
/// mean square, both channels summed.
fn loudness(samples: &[f32], sr: f32) -> f32 {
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
    let frames = samples.len() / 2;
    let mut energy = vec![0.0f32; frames];
    for c in 0..2 {
        let ch: Vec<f32> = samples.iter().skip(c).step_by(2).copied().collect();
        let shelf = biquad(&ch, [1.53512485958697, -2.69169618940638, 1.19839281085285], [-1.69065929318241, 0.73248077421585]);
        let hp = biquad(&shelf, [1.0, -2.0, 1.0], [-1.99004745483398, 0.99007225036621]);
        for (e, v) in energy.iter_mut().zip(hp) {
            *e += v * v;
        }
    }
    let win = ((sr / 10.0) as usize).max(1);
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

/// An excerpt in assets/sfx/packs/ (cut, mono, Ogg Vorbis; see assets/sfx/CREDITS.txt).
macro_rules! pack_file {
    ($p:literal) => {
        include_bytes!(concat!("../assets/sfx/packs/", $p, ".ogg"))
    };
}

/// A studio cut in assets/sfx/studio/ (tools/sfx_studio.py).
macro_rules! studio {
    ($p:literal) => {
        include_bytes!(concat!("../assets/sfx/studio/", $p, ".ogg"))
    };
}

const KICK: &[u8] = pack_file!("drums/kick");
const HAT: &[u8] = pack_file!("drums/hat");
const SNARE: &[u8] = pack_file!("drums/snare");

const BALL: [&[u8]; 4] = [studio!("ball-1"), studio!("ball-2"), studio!("ball-3"), studio!("ball-4")];
const BALL_LOW: &[u8] = studio!("ball-low");
const GRANITE: [&[u8]; 3] = [studio!("granite-1"), studio!("granite-2"), studio!("granite-3")];
const GRANITE_LOW: &[u8] = studio!("granite-low");
const GRANITE_SOFT: &[u8] = studio!("granite-soft");
const CLAVE: [&[u8]; 4] = [studio!("clave-1"), studio!("clave-2"), studio!("clave-3"), studio!("clave-4")];
const CASTANET: &[u8] = studio!("castanet");
const WOOD: [&[u8]; 3] = [studio!("wood-1"), studio!("wood-2"), studio!("wood-3")];
const WOOD_LOW: &[u8] = studio!("wood-low");
const WOOD_HIGH: &[u8] = studio!("wood-high");
const CROTALE_E6: &[u8] = studio!("crotale-e6");
const CROTALE_B6: &[u8] = studio!("crotale-b6");
const CROTALE_E7: &[u8] = studio!("crotale-e7");
const CROTALE_B7: &[u8] = studio!("crotale-b7");
const CROTALE_C8: &[u8] = studio!("crotale-c8");
const BALLOON: &[u8] = studio!("balloon");
const SPLASH: &[u8] = studio!("splash");
const CRASH: &[u8] = studio!("crash");
const TAMBOURINE: [&[u8]; 2] = [studio!("tambourine-1"), studio!("tambourine-2")];

const fn catch(layers: &'static [(&'static [u8], f32)], secs: f32, limit: f32) -> PackSound {
    PackSound { sfx: Sfx::Hit, layers, secs, limit }
}

/// Every pack: its catch takes (each `Sfx::Hit` entry is one, played in turn), the chain-ball
/// tick and the SMASH. None replaces SMASH-ZAP, so it stays the built-in one.
const PACKS: &[(&str, &[PackSound])] = &[
    // TOKI: granite blocks with the snap of a real ball bouncing on top; a lighter granite tick
    // for chain balls; a SMASH is a balloon burst over a low granite block, a splash cymbal and
    // a tambourine.
    (
        "toki",
        &[
            catch(&[(GRANITE[0], 1.0), (BALL[0], 0.35)], 0.2, 3.0),
            catch(&[(GRANITE[1], 1.0), (BALL[1], 0.35)], 0.2, 3.0),
            catch(&[(GRANITE[2], 1.0), (BALL[2], 0.35)], 0.2, 3.0),
            PackSound { sfx: Sfx::HitSoft, layers: &[(GRANITE_SOFT, 1.0)], secs: 0.12, limit: 2.0 },
            PackSound { sfx: Sfx::Smash, layers: &[(BALLOON, 1.0), (GRANITE_LOW, 0.8), (SPLASH, 0.45), (TAMBOURINE[1], 0.5)], secs: 0.9, limit: 6.0 },
        ],
    ),
    // CLAVES: four claves in turn, a castanet click for chain balls, a clave with a tambourine,
    // a splash cymbal and a balloon burst on a SMASH.
    (
        "claves",
        &[
            catch(&[(CLAVE[0], 1.0)], 0.16, 4.0),
            catch(&[(CLAVE[1], 1.0)], 0.16, 4.0),
            catch(&[(CLAVE[2], 1.0)], 0.16, 4.0),
            catch(&[(CLAVE[3], 1.0)], 0.16, 4.0),
            PackSound { sfx: Sfx::HitSoft, layers: &[(CASTANET, 1.0)], secs: 0.07, limit: 4.0 },
            PackSound { sfx: Sfx::Smash, layers: &[(CLAVE[1], 1.0), (TAMBOURINE[0], 0.7), (SPLASH, 0.45), (BALLOON, 0.5)], secs: 0.9, limit: 6.0 },
        ],
    ),
    // WOODBLOCK: three temple-style wood blocks in turn, the smallest block for chain balls,
    // the two biggest with a tambourine and a balloon burst on a SMASH.
    (
        "wood",
        &[
            catch(&[(WOOD[0], 1.0)], 0.16, 4.0),
            catch(&[(WOOD[1], 1.0)], 0.16, 4.0),
            catch(&[(WOOD[2], 1.0)], 0.16, 4.0),
            PackSound { sfx: Sfx::HitSoft, layers: &[(WOOD_HIGH, 1.0)], secs: 0.12, limit: 2.0 },
            PackSound { sfx: Sfx::Smash, layers: &[(WOOD_LOW, 1.0), (WOOD[2], 0.7), (TAMBOURINE[0], 0.6), (BALLOON, 0.45)], secs: 0.7, limit: 6.0 },
        ],
    ),
    // CHIME: crotales (antique cymbals, tuned bronze discs): E7 rings on a catch, a short C8
    // for chain balls, an E-B-E chord with a splash cymbal on a SMASH.
    (
        "chime",
        &[
            catch(&[(CROTALE_E7, 1.0)], 0.3, 3.0),
            PackSound { sfx: Sfx::HitSoft, layers: &[(CROTALE_C8, 1.0)], secs: 0.16, limit: 3.0 },
            PackSound { sfx: Sfx::Smash, layers: &[(CROTALE_E6, 1.0), (CROTALE_B6, 0.8), (CROTALE_E7, 0.7), (SPLASH, 0.5)], secs: 1.0, limit: 5.0 },
        ],
    ),
    // BALL: a real ball bouncing, over the thump of a big one; a castanet for chain balls; a
    // balloon burst into a crash cymbal on a SMASH.
    (
        "ball",
        &[
            catch(&[(BALL[0], 1.0), (BALL_LOW, 0.6)], 0.1, 6.0),
            catch(&[(BALL[1], 1.0), (BALL_LOW, 0.6)], 0.1, 6.0),
            catch(&[(BALL[2], 1.0), (BALL_LOW, 0.6)], 0.1, 6.0),
            catch(&[(BALL[3], 1.0), (BALL_LOW, 0.6)], 0.1, 6.0),
            PackSound { sfx: Sfx::HitSoft, layers: &[(CASTANET, 1.0)], secs: 0.07, limit: 4.0 },
            PackSound { sfx: Sfx::Smash, layers: &[(BALLOON, 1.0), (CRASH, 0.5), (BALL_LOW, 0.8)], secs: 0.9, limit: 6.0 },
        ],
    ),
    // DRUM KIT: a kick on every catch, a closed hi-hat on chain balls, snare + kick on a SMASH.
    (
        "drums",
        &[
            catch(&[(KICK, 1.0)], 0.24, 3.0),
            PackSound { sfx: Sfx::HitSoft, layers: &[(HAT, 1.0)], secs: 0.07, limit: 0.0 },
            PackSound { sfx: Sfx::Smash, layers: &[(SNARE, 1.0), (KICK, 0.8)], secs: 0.48, limit: 6.0 },
        ],
    ),
];

/// The countdown before a song: a clave, like a drummer's count-in.
const COUNT_IN: &[u8] = studio!("clave-2");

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
    level_to(&mut mix, sr, slot_loudness(p.sfx), f32::INFINITY)?;
    Ok(SoundBuffer { samples: mix, rate: sr as u32 })
}

/// Bring a finished sound to `target` dB loudness under full scale. A sound too spiky to get
/// there is limited harder, by at most `max_limit` dB in all (it stays quieter after that).
fn level_to(mix: &mut [f32], sr: f32, target: f32, max_limit: f32) -> Result<(), String> {
    let peak = |m: &[f32]| m.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    if !(peak(mix) > 1e-4) {
        return Err("no audio".into());
    }
    let mut gain = 1.0;
    let mut limited = 0.0;
    for _ in 0..12 {
        gain = 10f32.powf((target - loudness(mix, sr)) / 20.0);
        let over = peak(mix) * gain / 0.97;
        if over <= 1.0 || limited >= max_limit {
            break;
        }
        let db = (20.0 * over.log10() + 1.0).min(max_limit - limited);
        synth::limit(mix, sr, db, 0.02);
        limited += db;
    }
    gain = gain.min(0.97 / peak(mix));
    for v in mix.iter_mut() {
        *v = (*v * gain).clamp(-0.99, 0.99);
    }
    Ok(())
}

/// One layer of a menu sound: studio sample, start (s), gain, pitch (1 = as recorded).
type UiLayer = (&'static [u8], f32, f32, f32);

/// The menu sounds, built from the same studio recordings as the hit packs (woodblocks, claves,
/// crotales, granite), so moving through menus and catching balls sound like one set of
/// instruments: (sound, layers, length s, loudness dB). Levelled like the recorded clips they
/// replaced, so volumes and the mix stay where they were.
const UI_SOUNDS: &[(Sfx, &[UiLayer], f32, f32)] = &[
    // Hover: the smallest woodblock, tuned up, just a tick.
    (Sfx::UiHover, &[(WOOD_HIGH, 0.0, 1.0, 1.3)], 0.05, -12.1),
    // Scroll: a slightly lower woodblock tick.
    (Sfx::UiScroll, &[(WOOD[2], 0.0, 1.0, 1.15)], 0.07, -9.5),
    // Toggle: one clave click.
    (Sfx::UiToggle, &[(CLAVE[2], 0.0, 1.0, 1.0)], 0.08, -24.9),
    // Select: a woodblock knock with two crotales ringing up a fourth (E7, then B7).
    (Sfx::UiSelect, &[(WOOD[0], 0.0, 0.8, 1.0), (CROTALE_E7, 0.0, 0.45, 1.0), (CROTALE_B7, 0.07, 0.4, 1.0)], 0.55, -3.0),
    // Back: two woodblocks stepping down.
    (Sfx::UiBack, &[(WOOD[1], 0.0, 0.9, 1.0), (WOOD_LOW, 0.075, 0.9, 1.0)], 0.3, -11.0),
    // Error: a dull double knock on the low granite block, the second a little flatter.
    (Sfx::UiError, &[(GRANITE_LOW, 0.0, 1.0, 1.0), (GRANITE_LOW, 0.12, 0.85, 0.94)], 0.35, -7.0),
];

fn render_ui_sound(layers: &[UiLayer], secs: f32, target: f32, sr: f32) -> Result<SoundBuffer, String> {
    let mut mix: Vec<f32> = Vec::new();
    for &(bytes, at, gain, pitch) in layers {
        let (mut b, _) = crate::audio::decode_bytes(bytes.to_vec(), Some("ogg"))?;
        // Read faster than recorded = higher.
        b.rate = (b.rate as f32 * pitch).round() as u32;
        let c = synth::clip_from_sample(&b, sr, (secs - at).max(0.02), 1.0);
        mix_into(&mut mix, &c, sr, at, gain);
    }
    // Up to 6 dB of limiting: enough to stand next to the old clips, not enough to squash a
    // woodblock's attack.
    level_to(&mut mix, sr, target, 6.0)?;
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
        // Menu sounds: the studio recordings the hit packs use (see UI_SOUNDS).
        for (s, layers, secs, target) in UI_SOUNDS {
            match render_ui_sound(layers, *secs, *target, sr) {
                Ok(b) => set(*s, b),
                Err(e) => elog!("[sfx] {s:?}: {e}"),
            }
        }
        // Recorded clips (CC0, see assets/sfx/CREDITS.txt): transitions, results.
        let clips: [(Sfx, &'static [u8], f32); 18] = [
            // The supplied click (0.4.1 menus): confirm, and quieter (base_gain) for hover,
            // back, toggles and ticks; hover / tick pitch it by position.
            (Sfx::UiSelect, include_bytes!("../assets/sfx/ui-click-confirm.mp3"), 0.7),
            // Hover: just the click's front, a short soft tick (pitched by position, `hover`).
            (Sfx::UiHover, include_bytes!("../assets/sfx/ui-click-confirm.mp3"), 0.075),
            (Sfx::UiBack, include_bytes!("../assets/sfx/ui-click-confirm.mp3"), 0.5),
            (Sfx::UiToggle, include_bytes!("../assets/sfx/ui-click-confirm.mp3"), 0.22),
            (Sfx::UiToggleOff, include_bytes!("../assets/sfx/ui-click-confirm.mp3"), 0.22),
            (Sfx::UiTick, include_bytes!("../assets/sfx/ui-click-confirm.mp3"), 0.05),
            (Sfx::Miss, include_bytes!("../assets/sfx/miss-whiff.mp3"), 0.4),
            (Sfx::Dodge, include_bytes!("../assets/sfx/dodge-swish.mp3"), 0.4),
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
        // OVERDRIVE: the soft whoosh with crotales rising over it (B6, E7, B7).
        if let Some(whoosh) = clip(include_bytes!("../assets/sfx/whoosh-light.mp3"), sr, 1.2, 0.95) {
            let mut out = whoosh.samples.clone();
            let mut tail = 0usize;
            for (at, bytes, gain) in [(0.0f32, CROTALE_B6, 0.5f32), (0.07, CROTALE_E7, 0.45), (0.14, CROTALE_B7, 0.4)] {
                if let Ok((b, _)) = crate::audio::decode_bytes(bytes.to_vec(), Some("ogg")) {
                    let c = synth::clip_from_sample(&b, sr, 1.0, 1.0);
                    tail = tail.max(((at * sr) as usize + c.frames()) * 2);
                    mix_into(&mut out, &c, sr, at, gain);
                }
            }
            out.resize(out.len().max(tail), 0.0);
            let pk = out.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
            for v in &mut out {
                *v *= 0.95 / pk;
            }
            set(Sfx::Charge, SoundBuffer { samples: out, rate: sr as u32 });
        }
        // The countdown: a clave, like a drummer's count-in.
        if let Ok((b, _)) = crate::audio::decode_bytes(COUNT_IN.to_vec(), Some("ogg")) {
            set(Sfx::Count, synth::clip_from_sample(&b, sr, 0.14, 0.9));
        }
        // The menu kit: stand-ins from the sounds above until its own files land.
        for (s, from) in [
            (Sfx::UiOpen, Sfx::WhooshLight),
            (Sfx::UiClose, Sfx::WhooshLight),
            (Sfx::UiToggleOff, Sfx::UiToggle),
            (Sfx::UiTick, Sfx::UiScroll),
            (Sfx::UiExpand, Sfx::UiToggle),
            (Sfx::UiCollapse, Sfx::UiBack),
            (Sfx::UiSwipe, Sfx::Glitch),
            (Sfx::UiSting, Sfx::UiSelect),
            (Sfx::UiNotify, Sfx::UiSelect),
            (Sfx::ResultTick, Sfx::UiScroll),
            (Sfx::ResultReveal, Sfx::Grade),
        ] {
            bufs[s as usize] = bufs[from as usize].clone();
        }
        let peaks = bufs.iter().map(|b| b.as_ref().map(|b| synth::peak_time(b)).unwrap_or(0.0)).collect();
        let base_hits = HIT_SOUNDS.map(|s| bufs[s as usize].clone());
        let mut bank = SfxBank {
            bufs,
            peaks,
            volume_scale: 1.0,
            muted: false,
            rate: sr,
            base_hits,
            hit_pack: HIT_PACKS[0].0,
            preview: None,
            hit_takes: Vec::new(),
            next_take: AtomicUsize::new(0),
            hover_at: Cell::new(f64::NEG_INFINITY),
            tick_at: Cell::new(f64::NEG_INFINITY),
            seed: Cell::new(0x9e37_79b9),
        };
        bank.set_hit_pack(HIT_PACKS[0].0);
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
        for (s, b) in HIT_SOUNDS.iter().zip(&self.base_hits) {
            self.bufs[*s as usize] = b.clone();
        }
        let mut takes = Vec::new();
        for p in PACKS.iter().filter(|(pid, _)| *pid == id).flat_map(|(_, sounds)| sounds.iter()) {
            match render_pack_sound(p, self.rate) {
                Ok(b) => {
                    let b = Arc::new(b);
                    // Catches: the first take sits in the slot, all of them rotate (buf_for).
                    if p.sfx == Sfx::Hit {
                        takes.push(b.clone());
                        if takes.len() > 1 {
                            continue;
                        }
                    }
                    self.bufs[p.sfx as usize] = Some(b);
                }
                Err(e) => elog!("[sfx] hit pack {id} {:?}: {e}", p.sfx),
            }
        }
        self.hit_takes = takes;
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
        if silenced(Sfx::Hit) {
            return;
        }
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

    /// Raw buffer of a sound (tests).
    #[cfg(test)]
    pub fn buffer(&self, s: Sfx) -> Option<Arc<SoundBuffer>> {
        self.bufs[s as usize].clone()
    }

    pub fn play(&self, audio: &Audio, s: Sfx, vol: f32) {
        self.play_ex(audio, s, vol, 0.0, default_rate(s));
    }

    /// Schedule at an exact music time (sample accurate). Returns a cancel id.
    pub fn play_at(&self, audio: &mut Audio, s: Sfx, vol: f32, at: f64) -> Option<u64> {
        if silenced(s) {
            return None;
        }
        self.play_tool_at(audio, s, vol, at)
    }

    /// `play_at` for a tool (the Song Builder's note ticks): plays even while `s` is silenced.
    pub fn play_tool_at(&self, audio: &mut Audio, s: Sfx, vol: f32, at: f64) -> Option<u64> {
        if self.muted {
            return None;
        }
        self.buf_for(s).map(|b| audio.play_sfx_at(&b, vol * base_gain(s) * self.volume_scale, 0.0, at))
    }

    /// The buffer to play for `s`: a catch rotates through the pack's takes.
    fn buf_for(&self, s: Sfx) -> Option<Arc<SoundBuffer>> {
        if s == Sfx::Hit && self.hit_takes.len() > 1 {
            let i = self.next_take.fetch_add(1, Ordering::Relaxed) % self.hit_takes.len();
            return Some(self.hit_takes[i].clone());
        }
        self.bufs[s as usize].clone()
    }

    pub fn play_ex(&self, audio: &Audio, s: Sfx, vol: f32, pan: f32, rate: f32) {
        if self.muted || silenced(s) {
            return;
        }
        if let Some(b) = self.buf_for(s) {
            audio.play_sfx(&b, vol * base_gain(s) * self.volume_scale, pan, rate);
        }
    }

    /// The hover tick for item `index` of a list (any widget: 0), at `now` (s, any steady
    /// clock): pitched up the `HOVER_STEPS` scale by the index, ±2 % at random, throttled.
    /// Returns whether it played.
    pub fn hover(&self, audio: &Audio, index: usize, now: f64) -> bool {
        let since = now - self.hover_at.get();
        if (0.0..HOVER_GAP).contains(&since) {
            return false;
        }
        self.hover_at.set(now);
        let semis = HOVER_STEPS[index % HOVER_STEPS.len()];
        let rate = HOVER_BASE * 2f32.powf(semis / 12.0) * (1.0 + 0.02 * self.wobble());
        // Right on the heels of the last one (a sweep): softer.
        let vol = if (0.0..HOVER_SOFT).contains(&since) { 0.6 } else { 1.0 };
        self.play_ex(audio, Sfx::UiHover, vol, 0.0, rate);
        true
    }

    /// A slider / scroll tick for a value `value01` (0..1, its pitch follows it), at `now` (s),
    /// at most one per `TICK_GAP`. Returns whether it played.
    pub fn tick(&self, audio: &Audio, value01: f32, now: f64) -> bool {
        self.tick_as(audio, Sfx::UiTick, value01, now)
    }

    /// `tick` with another sound (the results screen's `ResultTick`).
    pub fn tick_as(&self, audio: &Audio, s: Sfx, value01: f32, now: f64) -> bool {
        let since = now - self.tick_at.get();
        if (0.0..TICK_GAP).contains(&since) {
            return false;
        }
        self.tick_at.set(now);
        let v = if value01.is_finite() { value01.clamp(0.0, 1.0) } else { 0.5 };
        // Seven semitones low to seven high around the sound's own pitch.
        let rate = 2f32.powf((v - 0.5) * 14.0 / 12.0);
        self.play_ex(audio, s, 1.0, 0.0, rate);
        true
    }

    /// -1..1, a new one each call (xorshift).
    fn wobble(&self) -> f32 {
        let mut x = self.seed.get();
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed.set(x);
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// The menu sounds made from one click: back sits lower, toggles a little above / below it.
fn default_rate(s: Sfx) -> f32 {
    match s {
        Sfx::UiBack => 0.8,
        Sfx::UiToggle => 1.12,
        Sfx::UiToggleOff => 0.9,
        _ => 1.0,
    }
}

fn base_gain(s: Sfx) -> f32 {
    match s {
        Sfx::Hit => 0.42,
        Sfx::HitSoft => 0.24,
        Sfx::Smash => 0.5,
        Sfx::SmashZap => 0.35,
        Sfx::Miss => 0.22,
        Sfx::UiHover => 0.3,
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
        Sfx::UiOpen => 0.3,
        Sfx::UiClose => 0.28,
        Sfx::UiToggleOff => 0.4,
        Sfx::UiTick => 0.25,
        Sfx::UiExpand => 0.35,
        Sfx::UiCollapse => 0.32,
        Sfx::UiSwipe => 0.3,
        Sfx::UiSting => 0.45,
        Sfx::UiNotify => 0.4,
        Sfx::ResultTick => 0.25,
        Sfx::ResultReveal => 0.55,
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

    fn loudness(b: &SoundBuffer) -> f32 {
        assert_eq!(b.rate, SR);
        super::loudness(&b.samples, SR as f32)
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

    /// Loudness of the recorded menu clips (to level the studio-built ones the same).
    #[test]
    #[ignore]
    fn print_ui_clip_loudness() {
        for (name, bytes, len) in [
            ("hover", &include_bytes!("../assets/sfx/ui-hover.mp3")[..], 0.3),
            ("scroll", &include_bytes!("../assets/sfx/ui-scroll.mp3")[..], 0.3),
            ("select", &include_bytes!("../assets/sfx/ui-confirm.mp3")[..], 0.9),
            ("back", &include_bytes!("../assets/sfx/ui-back.mp3")[..], 0.7),
            ("toggle", &include_bytes!("../assets/sfx/ui-toggle.mp3")[..], 0.25),
            ("error", &include_bytes!("../assets/sfx/ui-error.mp3")[..], 0.9),
        ] {
            let c = clip(bytes, SR as f32, len, 0.95).unwrap();
            println!("{name}: {:.1} dB, {:.3} s", loudness(&c), c.frames() as f32 / SR as f32);
        }
        let bank = SfxBank::new(SR);
        for (s, ..) in UI_SOUNDS {
            let b = bank.buffer(*s).unwrap();
            println!("new {s:?}: {:.1} dB, {:.3} s", loudness(&b), b.frames() as f32 / SR as f32);
        }
        // TOKI_UI_PREVIEW=out.wav: each sound old then new (at game volume), then a menu walk
        // with the new ones.
        if let Ok(path) = std::env::var("TOKI_UI_PREVIEW") {
            let sr = SR as f32;
            let mut out = Vec::new();
            let mut t = 0.3f32;
            let old: [(&[u8], f32); 6] = [
                (include_bytes!("../assets/sfx/ui-hover.mp3"), 0.3),
                (include_bytes!("../assets/sfx/ui-scroll.mp3"), 0.3),
                (include_bytes!("../assets/sfx/ui-toggle.mp3"), 0.25),
                (include_bytes!("../assets/sfx/ui-confirm.mp3"), 0.9),
                (include_bytes!("../assets/sfx/ui-back.mp3"), 0.7),
                (include_bytes!("../assets/sfx/ui-error.mp3"), 0.9),
            ];
            for ((s, ..), (bytes, len)) in UI_SOUNDS.iter().zip(old) {
                let g = base_gain(*s);
                mix_into(&mut out, &clip(bytes, sr, len, 0.95).unwrap(), sr, t, g);
                mix_into(&mut out, &bank.buffer(*s).unwrap(), sr, t + 1.0, g);
                t += 2.4;
            }
            for (dt, s) in [(0.0, Sfx::UiScroll), (0.18, Sfx::UiScroll), (0.18, Sfx::UiScroll), (0.3, Sfx::UiHover), (0.4, Sfx::UiToggle), (0.5, Sfx::UiSelect), (0.9, Sfx::UiBack), (0.6, Sfx::UiError)] {
                t += dt;
                mix_into(&mut out, &bank.buffer(s).unwrap(), sr, t, base_gain(s));
            }
            out.resize(out.len() + SR as usize, 0.0);
            write_wav(&path, &SoundBuffer { samples: out, rate: SR });
        }
    }

    /// Hover and slider ticks are throttled, whatever the caller's clock does.
    #[test]
    fn ui_ticks_are_throttled() {
        let bank = SfxBank::new(SR);
        let audio = Audio::new();
        assert!(bank.hover(&audio, 3, 10.0));
        assert!(!bank.hover(&audio, 4, 10.02), "a sweep machine-guns");
        assert!(bank.hover(&audio, 5, 10.06));
        assert!(bank.tick(&audio, 0.2, 10.0));
        assert!(!bank.tick(&audio, 0.3, 10.01));
        assert!(bank.tick(&audio, 0.4, 10.04));
        // A clock that went back (a new scene's timer) never blocks them for good.
        assert!(bank.hover(&audio, 0, 1.0));
        assert!(bank.tick(&audio, f32::NAN, 1.0));
        for _ in 0..1000 {
            let w = bank.wobble();
            assert!((-1.0..=1.0).contains(&w));
        }
    }

    #[test]
    fn hit_pack_list_is_consistent() {
        assert_eq!(HIT_PACKS[0].0, "toki");
        for (i, (id, name)) in HIT_PACKS.iter().enumerate() {
            assert!(!name.is_empty() && *id == id.to_ascii_lowercase(), "{id}");
            assert_eq!(HIT_PACKS.iter().filter(|(j, _)| j == id).count(), 1, "duplicate id {id}");
            assert_eq!(hit_pack_index(id), i);
            assert!(PACKS.iter().any(|(p, _)| p == id), "{id}: PACKS entry");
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
                assert!(peak <= 0.99, "{id} {:?}: peak {peak}", p.sfx);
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

    /// Every pack sound (every take) plays at its slot's loudness, so switching packs never
    /// makes the game louder or quieter.
    #[test]
    fn pack_levels_match() {
        let mut off = Vec::new();
        for (id, sounds) in PACKS {
            for p in sounds.iter() {
                let b = render_pack_sound(p, SR as f32).unwrap();
                let (l, t) = (loudness(&b), slot_loudness(p.sfx));
                println!("{id:<7} {:<8} {l:6.1} dB (target {t:6.1})", format!("{:?}", p.sfx));
                if (l - t).abs() > 0.5 {
                    off.push(format!("{id} {:?} {:+.1} dB", p.sfx, l - t));
                }
            }
        }
        assert!(off.is_empty(), "off level: {off:?}");
    }

    /// TOKI_SFX_DEMO=dir: a few bars of each pack the way a song plays them (catches with the
    /// takes in turn, a chain run, a SMASH) plus the countdown and OVERDRIVE, as WAVs.
    #[test]
    #[ignore]
    fn render_demos() {
        let Ok(dir) = std::env::var("TOKI_SFX_DEMO") else { return };
        let mut bank = SfxBank::new(SR);
        let beat = 60.0 / 126.0;
        let mut pattern: Vec<(f32, Sfx)> = Vec::new();
        for b in 0..4 {
            pattern.push((b as f32 * beat, Sfx::Hit));
        }
        for k in 0..6 {
            pattern.push(((4.0 + k as f32 * 0.5) * beat, Sfx::HitSoft));
        }
        for k in 0..4 {
            pattern.push(((7.0 + k as f32 * 0.5) * beat, Sfx::Hit));
        }
        pattern.push((9.0 * beat, Sfx::Hit));
        pattern.push((10.0 * beat, Sfx::Smash));
        for (id, _) in HIT_PACKS {
            bank.set_hit_pack(id);
            let mut out = Vec::new();
            for (at, s) in &pattern {
                let b = bank.buf_for(*s).unwrap();
                mix_into(&mut out, &b, SR as f32, *at, base_gain(*s) * if *s == Sfx::HitSoft { 0.55 } else { 1.0 } * 1.6);
            }
            out.resize(out.len() + SR as usize, 0.0);
            write_wav(&format!("{dir}/pack-{id}.wav"), &SoundBuffer { samples: out, rate: SR });
        }
        let mut out = Vec::new();
        for k in 0..3 {
            mix_into(&mut out, &bank.buffer(Sfx::Count).unwrap(), SR as f32, k as f32 * 0.4, base_gain(Sfx::Count) * 0.6 * 2.0);
        }
        write_wav(&format!("{dir}/countdown.wav"), &SoundBuffer { samples: out, rate: SR });
        let od = bank.buffer(Sfx::Charge).unwrap();
        let mut out = Vec::new();
        mix_into(&mut out, &od, SR as f32, 0.0, base_gain(Sfx::Charge) * 3.0);
        write_wav(&format!("{dir}/overdrive.wav"), &SoundBuffer { samples: out, rate: SR });
    }

    #[test]
    fn switching_packs_swaps_hit_sounds() {
        let mut bank = SfxBank::new(SR);
        assert_eq!(bank.hit_pack(), "toki");
        let same = |a: &Arc<SoundBuffer>, b: &Arc<SoundBuffer>| a.samples == b.samples;
        let toki: Vec<_> = HIT_SOUNDS.iter().map(|s| bank.buffer(*s).expect("toki sound")).collect();
        let others: Vec<_> = [Sfx::Miss, Sfx::UiSelect, Sfx::Overdrive].iter().map(|s| bank.buffer(*s).unwrap()).collect();
        let dir = std::env::var("TOKI_SFX_OUT").ok();
        for (id, _) in HIT_PACKS.iter().rev() {
            bank.set_hit_pack(id);
            assert_eq!(bank.hit_pack(), *id);
            let sounds = PACKS.iter().find(|(p, _)| p == id).map(|(_, s)| *s).unwrap();
            for (s, base) in HIT_SOUNDS.iter().zip(&bank.base_hits) {
                let b = bank.buffer(*s).unwrap();
                let replaced = sounds.iter().any(|x| x.sfx == *s);
                assert_eq!(!Arc::ptr_eq(&b, base.as_ref().unwrap()), replaced, "{id} {s:?}");
                assert_eq!(bank.peak(*s), synth::peak_time(&b), "{id} {s:?} peak");
            }
            // Catches rotate through the pack's takes.
            let n = sounds.iter().filter(|x| x.sfx == Sfx::Hit).count();
            assert_eq!(bank.hit_takes.len(), n, "{id} takes");
            if n > 1 {
                let a = bank.buf_for(Sfx::Hit).unwrap();
                let b = bank.buf_for(Sfx::Hit).unwrap();
                assert!(!Arc::ptr_eq(&a, &b), "{id}: the same take twice in a row");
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
            assert!(same(&bank.buffer(*s).unwrap(), t), "{s:?} not back to toki");
        }
        assert_eq!(SfxBank::new(SR).with_hit_pack("Wood").hit_pack(), "wood");
        assert_eq!(SfxBank::new(SR).with_hit_pack("").hit_pack(), "toki");
    }
}
