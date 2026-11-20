//! Level document v2 (`level.json` in a song folder, and in its `.toki` package): everything a
//! level shows besides its charts, as data. The game plays it (src/scenes/datalevel.rs) and the
//! in-game editor (src/scenes/studio/) authors it; both share these types. Design notes and the
//! road ahead: docs/LEVEL_V2.md.
//!
//! In short, After-Effects style:
//!   * **layers** (shapes, text, images, particles, spectrum bars, …) drawn in order, each with
//!     an in / out time and **props** (position, rotation, scale, opacity, colour, …);
//!   * every prop is a **track**: a base value, **keyframes** with easing, and **modulators**
//!     (audio-reactive: `value = keyframed + Σ source × amount`);
//!   * fixed targets for the **camera**, the **lane**, the **stage** behind it and the **post**
//!     effects, with tracks the same way;
//!   * **triggers**: on a time, section, kick, snare, lyric word, catch or miss, do an action
//!     (an effect, a burst, a camera kick, …).
//!
//! Times are song seconds (the editor shows bars and beats). Screen positions are virtual units
//! with (0, 0) the screen centre, 1080 units tall (the width follows the screen's shape).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DOC_FILE: &str = "level.json";
pub const DOC_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LevelDoc {
    pub version: u32,
    /// Drawn first to last.
    pub layers: Vec<Layer>,
    /// zoom, roll, flip, shake, x, y, yaw, horizon (see `CAMERA_PROPS`).
    pub camera: Props,
    /// lane look: color, glow, width, opacity, … (`LANE_PROPS`).
    pub lane: Props,
    /// behind everything: top / bottom colours, beams, dust, … (`STAGE_PROPS`).
    pub stage: Props,
    /// bloom, chroma, grain, vignette, glitch, desat, tint, … (`POST_PROPS`).
    pub post: Props,
    pub modulators: Vec<Modulator>,
    pub triggers: Vec<Trigger>,
    pub lyrics: LyricStyle,
}

impl LevelDoc {
    pub fn new() -> LevelDoc {
        LevelDoc { version: DOC_VERSION, ..Default::default() }
    }
    pub fn parse(text: &str) -> Result<LevelDoc, String> {
        serde_json::from_str(text).map_err(|e| format!("level.json: {e}"))
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
    pub fn layer(&self, id: &str) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }
    pub fn layer_mut(&mut self, id: &str) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }
    /// A fresh layer id ("l1", "l2", …).
    pub fn new_id(&self) -> String {
        (1..).map(|i| format!("l{i}")).find(|id| self.layer(id).is_none()).unwrap_or_default()
    }
}

// ---------------------------------------------------------------- layers

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub kind: LayerKind,
    pub space: Space,
    pub blend: Blend,
    /// Shown from `t_in` to `t_out` (seconds; `t_out` < 0 = to the end).
    pub t_in: f64,
    pub t_out: f64,
    pub hidden: bool,
    /// x, y, rot, sx, sy, opacity, color, w, h, … (`LAYER_PROPS` + the kind's own).
    pub props: Props,
    /// Text layers: the words, or `{lyric}` / `{word}` / `{title}` / `{artist}`.
    pub text: String,
    /// Image layers: a file next to level.json (`*.png` / `*.jpg`).
    pub asset: String,
}

impl Default for Layer {
    fn default() -> Layer {
        Layer {
            id: String::new(),
            name: String::new(),
            kind: LayerKind::Shape(ShapeKind::Rect),
            space: Space::Screen,
            blend: Blend::Normal,
            t_in: 0.0,
            t_out: -1.0,
            hidden: false,
            props: Props::default(),
            text: String::new(),
            asset: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    Shape(ShapeKind),
    Text,
    Image,
    /// Emitter: rate, life, speed, spread, size, gravity, color (`PARTICLE_PROPS`).
    Particles,
    /// Spectrum bars from the music: bars, gap, height (`SPECTRUM_PROPS`).
    Spectrum,
    /// Laser fan from a point: beams, spread, length, thickness.
    Lasers,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    Rect,
    Ellipse,
    /// Ring: `thickness`.
    Ring,
    /// Regular polygon: `sides`.
    Polygon,
    /// Star: `sides` points, `inner` radius ratio.
    Star,
    Line,
}

/// Where a layer lives.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Space {
    /// Over everything, crisp, in screen units (HUD-like overlays, titles).
    #[default]
    Screen,
    /// Behind the lane, in the glowing world layer (bloom, post effects), screen units.
    Backdrop,
    /// In the lane's 3D space: x across the lane (-1 … 1), y up, z away from the player
    /// (0 = paddle line); moves with the camera.
    World,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Add,
}

// ---------------------------------------------------------------- props, tracks, keys

/// Property name -> track.
pub type Props = BTreeMap<String, Track>;

/// A number or a colour.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Value {
    F(f32),
    C([f32; 4]),
}

impl Value {
    pub fn f(self) -> f32 {
        match self {
            Value::F(v) => v,
            Value::C(c) => c[3],
        }
    }
    pub fn c(self) -> [f32; 4] {
        match self {
            Value::C(c) => c,
            Value::F(v) => [v, v, v, 1.0],
        }
    }
    pub fn lerp(a: Value, b: Value, k: f32) -> Value {
        match (a, b) {
            (Value::F(x), Value::F(y)) => Value::F(x + (y - x) * k),
            _ => {
                let (x, y) = (a.c(), b.c());
                Value::C([0, 1, 2, 3].map(|i| x[i] + (y[i] - x[i]) * k))
            }
        }
    }
    pub fn add(self, d: f32) -> Value {
        match self {
            Value::F(v) => Value::F(v + d),
            Value::C(c) => Value::C([c[0] + d, c[1] + d, c[2] + d, c[3]]),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Track {
    /// The value with no keyframes (and before the first one is reached).
    pub base: Value,
    /// Sorted by time.
    pub keys: Vec<Key>,
    /// Added on top of the keyframed value.
    pub mods: Vec<ModRef>,
}

impl Default for Track {
    fn default() -> Track {
        Track { base: Value::F(0.0), keys: Vec::new(), mods: Vec::new() }
    }
}

impl Track {
    pub fn constant(v: Value) -> Track {
        Track { base: v, ..Default::default() }
    }

    /// The keyframed value at `t` (modulators are added by the player, which has the music).
    /// Before the first key: the first key's value; after the last: the last's. Each key's
    /// easing shapes the way *into* the next key.
    pub fn sample(&self, t: f64) -> Value {
        let ks = &self.keys;
        match ks.len() {
            0 => self.base,
            _ if t <= ks[0].t => ks[0].v,
            _ if t >= ks[ks.len() - 1].t => ks[ks.len() - 1].v,
            _ => {
                let i = ks.partition_point(|k| k.t <= t) - 1;
                let (a, b) = (&ks[i], &ks[i + 1]);
                let k = ((t - a.t) / (b.t - a.t).max(1e-9)) as f32;
                Value::lerp(a.v, b.v, a.ease.apply(k))
            }
        }
    }

    /// Set (or replace) the key at `t` (within `eps` seconds); keeps keys sorted.
    pub fn set_key(&mut self, t: f64, v: Value, ease: Ease, eps: f64) {
        if let Some(k) = self.keys.iter_mut().find(|k| (k.t - t).abs() <= eps) {
            k.v = v;
            return;
        }
        let i = self.keys.partition_point(|k| k.t < t);
        self.keys.insert(i, Key { t, v, ease });
    }

    pub fn key_at(&self, t: f64, eps: f64) -> Option<usize> {
        self.keys.iter().position(|k| (k.t - t).abs() <= eps)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Key {
    pub t: f64,
    pub v: Value,
    #[serde(default)]
    pub ease: Ease,
}

/// How a key eases into the next one.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    /// Holds, then jumps at the next key.
    Step,
    #[default]
    Linear,
    InQuad,
    OutQuad,
    InOutQuad,
    InCubic,
    OutCubic,
    InOutCubic,
    InExpo,
    OutExpo,
    /// Overshoots and settles.
    OutBack,
    OutElastic,
    OutBounce,
    /// CSS-style cubic bezier (x1, y1, x2, y2).
    Bezier([f32; 4]),
}

impl Ease {
    pub const NAMED: [Ease; 13] = [
        Ease::Step,
        Ease::Linear,
        Ease::InQuad,
        Ease::OutQuad,
        Ease::InOutQuad,
        Ease::InCubic,
        Ease::OutCubic,
        Ease::InOutCubic,
        Ease::InExpo,
        Ease::OutExpo,
        Ease::OutBack,
        Ease::OutElastic,
        Ease::OutBounce,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Ease::Step => "STEP",
            Ease::Linear => "LINEAR",
            Ease::InQuad => "IN QUAD",
            Ease::OutQuad => "OUT QUAD",
            Ease::InOutQuad => "IN-OUT QUAD",
            Ease::InCubic => "IN CUBIC",
            Ease::OutCubic => "OUT CUBIC",
            Ease::InOutCubic => "IN-OUT CUBIC",
            Ease::InExpo => "IN EXPO",
            Ease::OutExpo => "OUT EXPO",
            Ease::OutBack => "OUT BACK",
            Ease::OutElastic => "OUT ELASTIC",
            Ease::OutBounce => "OUT BOUNCE",
            Ease::Bezier(_) => "BEZIER",
        }
    }

    /// 0..1 -> eased 0..1 (back / elastic go a little past 1 on the way).
    pub fn apply(self, k: f32) -> f32 {
        use std::f32::consts::PI;
        let k = k.clamp(0.0, 1.0);
        match self {
            Ease::Step => {
                if k >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Ease::Linear => k,
            Ease::InQuad => k * k,
            Ease::OutQuad => 1.0 - (1.0 - k) * (1.0 - k),
            Ease::InOutQuad => {
                if k < 0.5 {
                    2.0 * k * k
                } else {
                    1.0 - (-2.0 * k + 2.0).powi(2) / 2.0
                }
            }
            Ease::InCubic => k * k * k,
            Ease::OutCubic => 1.0 - (1.0 - k).powi(3),
            Ease::InOutCubic => {
                if k < 0.5 {
                    4.0 * k * k * k
                } else {
                    1.0 - (-2.0 * k + 2.0).powi(3) / 2.0
                }
            }
            Ease::InExpo => {
                if k <= 0.0 {
                    0.0
                } else {
                    2f32.powf(10.0 * k - 10.0)
                }
            }
            Ease::OutExpo => {
                if k >= 1.0 {
                    1.0
                } else {
                    1.0 - 2f32.powf(-10.0 * k)
                }
            }
            Ease::OutBack => {
                let (c1, c3) = (1.70158f32, 2.70158f32);
                1.0 + c3 * (k - 1.0).powi(3) + c1 * (k - 1.0).powi(2)
            }
            Ease::OutElastic => {
                if k <= 0.0 || k >= 1.0 {
                    k
                } else {
                    2f32.powf(-10.0 * k) * ((k * 10.0 - 0.75) * (2.0 * PI / 3.0)).sin() + 1.0
                }
            }
            Ease::OutBounce => {
                let (n1, d1) = (7.5625f32, 2.75f32);
                if k < 1.0 / d1 {
                    n1 * k * k
                } else if k < 2.0 / d1 {
                    let k = k - 1.5 / d1;
                    n1 * k * k + 0.75
                } else if k < 2.5 / d1 {
                    let k = k - 2.25 / d1;
                    n1 * k * k + 0.9375
                } else {
                    let k = k - 2.625 / d1;
                    n1 * k * k + 0.984375
                }
            }
            Ease::Bezier([x1, y1, x2, y2]) => bezier(k, x1, y1, x2, y2),
        }
    }
}

/// CSS cubic-bezier timing: solve x(s) = k for s (Newton, then bisection), return y(s).
fn bezier(k: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let f = |s: f32, a: f32, b: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * b + s * s * s;
    let df = |s: f32, a: f32, b: f32| 3.0 * (1.0 - s) * (1.0 - s) * a + 6.0 * (1.0 - s) * s * (b - a) + 3.0 * s * s * (1.0 - b);
    let mut s = k;
    for _ in 0..8 {
        let d = df(s, x1, x2);
        if d.abs() < 1e-5 {
            break;
        }
        s = (s - (f(s, x1, x2) - k) / d).clamp(0.0, 1.0);
    }
    if (f(s, x1, x2) - k).abs() > 1e-3 {
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..30 {
            s = (lo + hi) / 2.0;
            if f(s, x1, x2) < k {
                lo = s;
            } else {
                hi = s;
            }
        }
    }
    f(s, y1, y2)
}

// ---------------------------------------------------------------- modulators

/// A named audio-reactive signal (0..1, mostly), reusable by any track.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Modulator {
    pub id: String,
    pub source: Source,
    /// Seconds to rise / fall (envelope sources).
    #[serde(default)]
    pub attack: f32,
    #[serde(default = "default_decay")]
    pub decay: f32,
}

fn default_decay() -> f32 {
    0.25
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Kick drum hits (show.json `kicks`), with their strength.
    Kick,
    Snare,
    /// Low-end energy of the music right now.
    Bass,
    /// Overall loudness right now.
    Energy,
    /// 0 → 1 over each beat / bar.
    BeatPhase,
    BarPhase,
    /// 0 → 1 through the current section.
    SectionProgress,
    /// Sine 0..1 with this period in beats.
    Lfo(f32),
    /// Smooth noise 0..1 at this speed (changes per second).
    Noise(f32),
    /// A ball was caught / missed (envelope).
    Catch,
    Miss,
    /// The current lyric word is being sung (envelope).
    Word,
}

/// A modulator applied to a track: value += amount × modulator.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ModRef {
    pub id: String,
    pub amount: f32,
}

// ---------------------------------------------------------------- triggers

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Trigger {
    pub when: When,
    pub then: Action,
    /// Only from / until these song times (the whole song when unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<f64>,
    /// Only on these difficulties ("easy" … "ultra"); empty = all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub difficulties: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// At this song time.
    Time(f64),
    /// When a section of this type (show.json: intro, build, drop, …) starts.
    Section(String),
    Kick,
    Snare,
    /// A sung word matching this text (case-insensitive; "*" = every word).
    Word(String),
    Catch,
    Miss,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// One of the built-in effects: flash, shockwave, lasers, strobe, confetti, title,
    /// blackout (seconds).
    Fx { fx: String, dur: f64 },
    /// Kick the camera: shake amount, zoom punch.
    CameraKick { shake: f32, zoom: f32 },
    /// Particles layer: emit this many at once.
    Burst { layer: String, count: u32 },
    /// Animate a prop from its current value by `delta` and back, over `dur` seconds.
    Pulse { target: String, prop: String, delta: f32, dur: f64 },
    /// Flip the lane upside down for `dur` seconds (kept clear of balls by the chart).
    Flip { dur: f64 },
}

// ---------------------------------------------------------------- lyrics

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LyricStyle {
    /// Off, Line (the current line), Words (word by word, karaoke).
    pub mode: LyricMode,
    /// Screen position of the line's centre (virtual units from the centre).
    pub y: f32,
    pub size: f32,
    pub color: [f32; 4],
    /// The word being sung.
    pub highlight: [f32; 4],
    /// Words pop in (scale) / glow on the beat.
    pub pop: f32,
}

impl Default for LyricStyle {
    fn default() -> LyricStyle {
        LyricStyle { mode: LyricMode::Words, y: -300.0, size: 64.0, color: [1.0, 1.0, 1.0, 0.85], highlight: [1.0, 0.85, 0.3, 1.0], pop: 0.5 }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LyricMode {
    Off,
    Line,
    #[default]
    Words,
}

// ---------------------------------------------------------------- the props each target has

/// (name, default, min, max) for the editor's inspector and the player's defaults. Colours have
/// min/max 0..1.
pub type PropSpec = (&'static str, Value, f32, f32);

const W: Value = Value::C([1.0, 1.0, 1.0, 1.0]);

pub const LAYER_PROPS: &[PropSpec] = &[
    ("x", Value::F(0.0), -2000.0, 2000.0),
    ("y", Value::F(0.0), -2000.0, 2000.0),
    ("z", Value::F(0.0), -10.0, 60.0),
    ("rot", Value::F(0.0), -720.0, 720.0),
    ("sx", Value::F(1.0), -10.0, 10.0),
    ("sy", Value::F(1.0), -10.0, 10.0),
    ("opacity", Value::F(1.0), 0.0, 1.0),
    ("color", W, 0.0, 1.0),
    ("w", Value::F(200.0), 0.0, 4000.0),
    ("h", Value::F(200.0), 0.0, 4000.0),
    ("glow", Value::F(0.0), 0.0, 2.0),
];

pub const SHAPE_PROPS: &[PropSpec] = &[("thickness", Value::F(8.0), 0.0, 400.0), ("sides", Value::F(6.0), 3.0, 24.0), ("inner", Value::F(0.45), 0.05, 1.0)];
pub const TEXT_PROPS: &[PropSpec] = &[("size", Value::F(72.0), 4.0, 600.0), ("tracking", Value::F(0.02), -0.2, 1.0)];
pub const PARTICLE_PROPS: &[PropSpec] = &[
    ("rate", Value::F(20.0), 0.0, 500.0),
    ("life", Value::F(1.5), 0.05, 10.0),
    ("speed", Value::F(300.0), 0.0, 3000.0),
    ("spread", Value::F(360.0), 0.0, 360.0),
    ("angle", Value::F(-90.0), -360.0, 360.0),
    ("size", Value::F(8.0), 0.5, 200.0),
    ("gravity", Value::F(0.0), -3000.0, 3000.0),
];
pub const SPECTRUM_PROPS: &[PropSpec] = &[("bars", Value::F(32.0), 4.0, 128.0), ("gap", Value::F(4.0), 0.0, 40.0), ("height", Value::F(300.0), 0.0, 2000.0)];
pub const LASER_PROPS: &[PropSpec] = &[("beams", Value::F(6.0), 1.0, 32.0), ("spread", Value::F(60.0), 0.0, 360.0), ("length", Value::F(2000.0), 10.0, 6000.0), ("thickness", Value::F(6.0), 0.5, 80.0)];

pub const CAMERA_PROPS: &[PropSpec] = &[
    ("zoom", Value::F(1.0), 0.2, 4.0),
    ("roll", Value::F(0.0), -360.0, 360.0),
    ("flip", Value::F(0.0), 0.0, 1.0),
    ("shake", Value::F(0.0), 0.0, 60.0),
    ("x", Value::F(0.0), -800.0, 800.0),
    ("y", Value::F(0.0), -800.0, 800.0),
    ("yaw", Value::F(0.0), -60.0, 60.0),
    ("horizon", Value::F(0.0), -400.0, 400.0),
];
pub const LANE_PROPS: &[PropSpec] = &[("color", W, 0.0, 1.0), ("glow", Value::F(1.0), 0.0, 3.0), ("opacity", Value::F(1.0), 0.0, 1.0), ("grid", Value::F(1.0), 0.0, 1.0)];
pub const STAGE_PROPS: &[PropSpec] = &[
    ("top", Value::C([0.05, 0.03, 0.12, 1.0]), 0.0, 1.0),
    ("bottom", Value::C([0.0, 0.0, 0.0, 1.0]), 0.0, 1.0),
    ("accent", Value::C([1.0, 0.75, 0.3, 1.0]), 0.0, 1.0),
    ("beams", Value::F(1.0), 0.0, 3.0),
    ("dust", Value::F(1.0), 0.0, 3.0),
    ("dim", Value::F(0.0), 0.0, 1.0),
];
pub const POST_PROPS: &[PropSpec] = &[
    ("bloom", Value::F(1.0), 0.0, 4.0),
    ("chroma", Value::F(0.0), 0.0, 3.0),
    ("grain", Value::F(0.0), 0.0, 1.0),
    ("vignette", Value::F(0.3), 0.0, 1.0),
    ("glitch", Value::F(0.0), 0.0, 1.0),
    ("desat", Value::F(0.0), 0.0, 1.0),
    ("tint", Value::C([1.0, 1.0, 1.0, 0.0]), 0.0, 1.0),
    ("zoomblur", Value::F(0.0), 0.0, 1.0),
];

/// The props a layer of this kind has (shared transform props first).
pub fn layer_specs(kind: LayerKind) -> Vec<PropSpec> {
    let own: &[PropSpec] = match kind {
        LayerKind::Shape(_) => SHAPE_PROPS,
        LayerKind::Text => TEXT_PROPS,
        LayerKind::Image => &[],
        LayerKind::Particles => PARTICLE_PROPS,
        LayerKind::Spectrum => SPECTRUM_PROPS,
        LayerKind::Lasers => LASER_PROPS,
    };
    LAYER_PROPS.iter().chain(own.iter()).copied().collect()
}

/// Default for a prop of a target ("camera", "lane", "stage", "post" or a layer kind).
pub fn default_of(specs: &[PropSpec], name: &str) -> Value {
    specs.iter().find(|s| s.0 == name).map(|s| s.1).unwrap_or(Value::F(0.0))
}

/// The value of `name` in `props` at `t` (keyframes only), or the spec default.
pub fn sample(props: &Props, specs: &[PropSpec], name: &str, t: f64) -> Value {
    match props.get(name) {
        Some(tr) => tr.sample(t),
        None => default_of(specs, name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_interpolate_and_ease() {
        let mut tr = Track::constant(Value::F(5.0));
        assert_eq!(tr.sample(3.0), Value::F(5.0));
        tr.set_key(1.0, Value::F(0.0), Ease::Linear, 1e-3);
        tr.set_key(3.0, Value::F(10.0), Ease::Linear, 1e-3);
        assert_eq!(tr.sample(0.0), Value::F(0.0));
        assert_eq!(tr.sample(2.0), Value::F(5.0));
        assert_eq!(tr.sample(9.0), Value::F(10.0));
        tr.keys[0].ease = Ease::Step;
        assert_eq!(tr.sample(2.9), Value::F(0.0));
        // Replacing a key at the same time keeps one key.
        tr.set_key(3.0005, Value::F(4.0), Ease::Linear, 1e-3);
        assert_eq!(tr.keys.len(), 2);
        for e in Ease::NAMED {
            assert!((e.apply(0.0) - 0.0).abs() < 1e-3, "{e:?} at 0");
            assert!((e.apply(1.0) - 1.0).abs() < 1e-3, "{e:?} at 1");
        }
        let b = Ease::Bezier([0.25, 0.1, 0.25, 1.0]);
        assert!(b.apply(0.5) > 0.5 && b.apply(0.5) < 1.0);
    }

    #[test]
    fn colours_and_round_trip() {
        let c = Value::lerp(Value::C([0.0, 0.0, 0.0, 1.0]), Value::C([1.0, 0.5, 0.0, 1.0]), 0.5);
        assert_eq!(c, Value::C([0.5, 0.25, 0.0, 1.0]));
        let mut d = LevelDoc::new();
        let id = d.new_id();
        let mut l = Layer { id: id.clone(), name: "Title".into(), kind: LayerKind::Text, text: "{title}".into(), ..Default::default() };
        l.props.insert("opacity".into(), Track { base: Value::F(1.0), keys: vec![Key { t: 0.0, v: Value::F(0.0), ease: Ease::OutCubic }], mods: vec![ModRef { id: "kick".into(), amount: 0.2 }] });
        d.layers.push(l);
        d.modulators.push(Modulator { id: "kick".into(), source: Source::Kick, attack: 0.0, decay: 0.2 });
        d.triggers.push(Trigger { when: When::Section("drop".into()), then: Action::CameraKick { shake: 12.0, zoom: 0.08 }, from: None, until: None, difficulties: vec![] });
        d.camera.insert("zoom".into(), Track::constant(Value::F(1.1)));
        let back = LevelDoc::parse(&d.to_json()).unwrap();
        assert_eq!(back, d);
        assert_eq!(d.new_id(), "l2");
    }
}
