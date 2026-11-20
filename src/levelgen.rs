//! Dev tool: `toki --design-levels [song-id ...]` designs the NCS levels as data. For each song
//! it reads the sections and drum hits (show.json, or the automatic show), then writes a
//! `level.json` (layers, camera / lane / stage / post keyframes, modulators, triggers) and the
//! show.json it was built from, so the Studio opens it and everything stays editable there.
//!
//! Every song gets the same grammar (calm sections dim and drift, builds push in and brighten,
//! drops punch: flash, camera kicks on the kick drum, bloom, lane in the accent colour) and its
//! own palette and motifs (rings, lasers, spectrum, rising particles, stars, a synth sun,
//! glitch, speed streaks, title cards). Re-running it overwrites level.json: run it before
//! hand-tuning a level in the Studio, not after.

use crate::show::{Section, Show};
use toki_level::doc::*;

#[derive(Clone, Copy, PartialEq)]
enum Motif {
    Rings,
    Lasers,
    Spectrum,
    /// Particles rising from the bottom (bubbles, embers, sparks).
    Rise,
    Stars,
    /// Synthwave sun on the horizon with scanlines.
    Sun,
    Glitch,
    /// Speed streaks out of the centre on drops.
    Streaks,
    /// A big rotating polygon outline behind the lane.
    Poly,
}

struct Theme {
    id: &'static str,
    /// Accent (lane, lasers, rings) and second colour.
    a: u32,
    b: u32,
    /// Stage gradient on drops.
    top: u32,
    bottom: u32,
    motifs: &'static [Motif],
    /// Display font for the title card (datalevel FONTS).
    font: &'static str,
    /// Camera kick strength on drops.
    punch: f32,
}

use Motif::*;

const THEMES: &[Theme] = &[
    Theme { id: "alex-hagen-superhero", a: 0xffc23d, b: 0xff3d5a, top: 0x2a0d12, bottom: 0x080208, motifs: &[Rings, Lasers, Streaks], font: "bungee", punch: 1.2 },
    Theme { id: "alie-hiking-flirt", a: 0xff7eb6, b: 0xffc59e, top: 0x2b0f24, bottom: 0x0b0410, motifs: &[Rise, Stars], font: "righteous", punch: 0.7 },
    Theme { id: "angelrot-skrta-brb", a: 0x7dff4a, b: 0xff2a6d, top: 0x061a0a, bottom: 0x000000, motifs: &[Glitch, Lasers, Poly], font: "press-start", punch: 1.3 },
    Theme { id: "cartoon-on-and-on", a: 0xffa64d, b: 0x6ad4ff, top: 0x2a1530, bottom: 0x0a0612, motifs: &[Spectrum, Sun, Rise], font: "righteous", punch: 0.8 },
    Theme { id: "desmeon-hellcat", a: 0xff2b2b, b: 0xff9e3d, top: 0x260404, bottom: 0x000000, motifs: &[Lasers, Poly, Streaks], font: "bowlby", punch: 1.5 },
    Theme { id: "elektronomia-sky-high", a: 0x5fd0ff, b: 0xffffff, top: 0x0a2440, bottom: 0x02060f, motifs: &[Stars, Rings, Rise], font: "audiowide", punch: 0.9 },
    Theme { id: "elektronomia-sky-high-pt-ii", a: 0x9a7dff, b: 0x5fd0ff, top: 0x160c3a, bottom: 0x02020c, motifs: &[Stars, Spectrum, Lasers], font: "audiowide", punch: 1.0 },
    Theme { id: "emin-nilsen-bane", a: 0x2de0c0, b: 0xc03dff, top: 0x041a1a, bottom: 0x000306, motifs: &[Poly, Glitch, Rings], font: "krona", punch: 1.2 },
    Theme { id: "lxngvx-follow-back", a: 0xc23dff, b: 0xff3d6e, top: 0x1c0628, bottom: 0x030006, motifs: &[Glitch, Streaks, Lasers], font: "bungee", punch: 1.6 },
    Theme { id: "more-plastic-so-good", a: 0xff4fd8, b: 0x3df2ff, top: 0x240a2c, bottom: 0x05020a, motifs: &[Spectrum, Rings, Lasers], font: "monoton", punch: 1.0 },
    Theme { id: "retrovision-hope", a: 0xff5fa2, b: 0xffb23d, top: 0x2a0a3a, bottom: 0x05010c, motifs: &[Sun, Spectrum, Stars], font: "audiowide", punch: 1.0 },
    Theme { id: "rezadead-pretend", a: 0xff7a3d, b: 0x9a5cff, top: 0x200c24, bottom: 0x040108, motifs: &[Rings, Rise, Lasers], font: "righteous", punch: 1.0 },
    Theme { id: "robin-hustin-light-it-up", a: 0xffe14a, b: 0x4affd1, top: 0x1e1a06, bottom: 0x030300, motifs: &[Lasers, Spectrum, Stars], font: "bungee", punch: 1.2 },
    Theme { id: "rxmalian-tsvneo-drowning", a: 0x3da8ff, b: 0x7dffe6, top: 0x041c30, bottom: 0x000610, motifs: &[Rise, Rings, Glitch], font: "krona", punch: 0.9 },
    Theme { id: "syn-cole-feel-good", a: 0xffd23d, b: 0xff7a3d, top: 0x2a1a06, bottom: 0x0a0402, motifs: &[Stars, Sun, Rings], font: "righteous", punch: 0.9 },
    Theme { id: "tonytonychopper999-feel-the-rush", a: 0x3dffb0, b: 0xff3df2, top: 0x062218, bottom: 0x000403, motifs: &[Streaks, Spectrum, Lasers], font: "faster-one", punch: 1.3 },
];

fn rgb(h: u32, a: f32) -> Value {
    Value::C([((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0, a])
}

fn dim(v: Value, k: f32) -> Value {
    match v {
        Value::C([r, g, b, a]) => Value::C([r * k, g * k, b * k, a]),
        x => x,
    }
}

/// Builds keyframes on one props map.
struct Anim<'a>(&'a mut Props);

impl Anim<'_> {
    fn set(&mut self, name: &str, v: Value) -> &mut Self {
        self.0.insert(name.into(), Track::constant(v));
        self
    }
    fn key(&mut self, name: &str, t: f64, v: Value, ease: Ease) -> &mut Self {
        self.0.entry(name.into()).or_insert_with(|| Track::constant(v)).set_key(t.max(0.0), v, ease, 1e-3);
        self
    }
    fn modulate(&mut self, name: &str, id: &str, amount: f32) -> &mut Self {
        if let Some(tr) = self.0.get_mut(name) {
            tr.mods.push(ModRef { id: id.into(), amount });
        }
        self
    }
}

fn hot(s: Section) -> bool {
    matches!(s, Section::Drop | Section::Groove)
}

fn calm(s: Section) -> bool {
    matches!(s, Section::Intro | Section::Calm | Section::Break | Section::Outro)
}

/// How bright / busy a section is, 0..1.
fn level_of(s: Section) -> f32 {
    match s {
        Section::Intro => 0.25,
        Section::Calm => 0.35,
        Section::Break => 0.3,
        Section::Build => 0.6,
        Section::Groove => 0.8,
        Section::Drop => 1.0,
        Section::Outro => 0.2,
    }
}

fn layer(doc: &mut LevelDoc, name: &str, kind: LayerKind, space: Space, blend: Blend) -> usize {
    let id = doc.new_id();
    doc.layers.push(Layer { id, name: name.into(), kind, space, blend, ..Layer::default() });
    doc.layers.len() - 1
}

/// Keys `prop` per section from `f(section)`, switching quickly at each section start (`fade`
/// seconds, longer into calm parts).
fn per_section(props: &mut Props, show: &Show, prop: &str, f: &dyn Fn(Section) -> Value) {
    let mut a = Anim(props);
    let mut prev: Option<Value> = None;
    for p in &show.parts {
        let v = f(p.section);
        match prev {
            None => {
                a.key(prop, p.t, v, Ease::Linear);
            }
            Some(pv) if pv != v => {
                let fade = if hot(p.section) { 0.06 } else if p.section == Section::Build { 0.8 } else { 1.6 };
                a.key(prop, p.t - fade, pv, if hot(p.section) { Ease::Linear } else { Ease::InOutCubic });
                a.key(prop, p.t, v, Ease::Linear);
            }
            _ => {}
        }
        prev = Some(v);
    }
}

pub fn design(id: &str, show: &Show, bpm: f64, duration: f64) -> Option<LevelDoc> {
    let th = THEMES.iter().find(|t| t.id == id)?;
    let beat = 60.0 / bpm.max(30.0);
    let mut doc = LevelDoc::new();
    let (ca, cb) = (rgb(th.a, 1.0), rgb(th.b, 1.0));
    let drops: Vec<(f64, f64)> = show.parts.iter().filter(|p| hot(p.section)).map(|p| (p.t, p.end)).collect();
    let first_drop = drops.first().map(|d| d.0);

    // ---- modulators
    doc.modulators = vec![
        Modulator { id: "kick".into(), source: Source::Kick, attack: 0.0, decay: 0.22 },
        Modulator { id: "snare".into(), source: Source::Snare, attack: 0.0, decay: 0.18 },
        Modulator { id: "bass".into(), source: Source::Bass, attack: 0.02, decay: 0.3 },
        Modulator { id: "sway".into(), source: Source::Lfo(16.0), attack: 0.0, decay: 0.25 },
        Modulator { id: "drift".into(), source: Source::Noise(0.25), attack: 0.0, decay: 0.25 },
    ];

    // ---- stage: gradient per section
    let (top, bottom) = (rgb(th.top, 1.0), rgb(th.bottom, 1.0));
    per_section(&mut doc.stage, show, "top", &|s| dim(top, 0.35 + 0.65 * level_of(s)));
    per_section(&mut doc.stage, show, "bottom", &|s| dim(bottom, 0.5 + 0.5 * level_of(s)));
    Anim(&mut doc.stage).set("accent", ca);
    per_section(&mut doc.stage, show, "beams", &|s| Value::F(if hot(s) { 1.6 } else if calm(s) { 0.4 } else { 1.0 }));
    per_section(&mut doc.stage, show, "dust", &|s| Value::F(if calm(s) { 1.4 } else { 0.8 }));

    // ---- lane
    per_section(&mut doc.lane, show, "color", &|s| if hot(s) { ca } else if s == Section::Build { cb } else { Value::C([0.85, 0.85, 0.95, 1.0]) });
    per_section(&mut doc.lane, show, "glow", &|s| Value::F(if hot(s) { 1.5 } else { 0.9 }));
    Anim(&mut doc.lane).modulate("glow", "kick", 0.6);

    // ---- post
    per_section(&mut doc.post, show, "bloom", &|s| Value::F(if hot(s) { 1.5 } else { 1.0 }));
    per_section(&mut doc.post, show, "vignette", &|s| Value::F(if calm(s) { 0.5 } else { 0.3 }));
    per_section(&mut doc.post, show, "desat", &|s| Value::F(if s == Section::Break { 0.35 } else { 0.0 }));

    // ---- camera: builds push in and tilt, drops snap back with a punch, calm parts sway
    {
        let mut cam = Anim(&mut doc.camera);
        cam.set("zoom", Value::F(1.0)).set("roll", Value::F(0.0)).set("yaw", Value::F(0.0));
        let mut side = 1.0f32;
        for p in &show.parts {
            match p.section {
                Section::Build => {
                    cam.key("zoom", p.t, Value::F(1.0), Ease::InQuad);
                    cam.key("zoom", p.end - 0.03, Value::F(1.14), Ease::Step);
                    cam.key("roll", p.t, Value::F(0.0), Ease::InQuad);
                    cam.key("roll", p.end - 0.03, Value::F(4.0 * side), Ease::Step);
                    side = -side;
                }
                s if hot(s) => {
                    cam.key("zoom", p.t, Value::F(1.0 + 0.12 * th.punch), Ease::OutExpo);
                    cam.key("zoom", p.t + beat * 2.0, Value::F(1.0), Ease::Linear);
                    cam.key("roll", p.t, Value::F(-3.0 * side), Ease::OutBack);
                    cam.key("roll", p.t + beat * 4.0, Value::F(0.0), Ease::Linear);
                }
                _ => {
                    // Slow sway, four bars each way.
                    let mut t = p.t;
                    let mut k = 0;
                    while t < p.end - beat * 4.0 {
                        cam.key("yaw", t, Value::F(if k % 2 == 0 { 3.0 } else { -3.0 }), Ease::InOutCubic);
                        t += beat * 16.0;
                        k += 1;
                    }
                    cam.key("yaw", p.end - 0.05, Value::F(0.0), Ease::Linear);
                }
            }
        }
    }

    // ---- triggers: every drop flashes, kicks shake the camera and the colours on drops
    for (i, &(t0, t1)) in drops.iter().enumerate() {
        let new_part = i == 0 || (t0 - drops[i - 1].1).abs() > 0.05;
        if new_part {
            doc.triggers.push(Trigger { when: When::Time(t0), then: Action::Fx { fx: if i == 0 { "shockwave".into() } else { "flash".into() }, dur: 0.35 }, from: None, until: None, difficulties: Vec::new() });
        }
        doc.triggers.push(Trigger { when: When::Kick, then: Action::CameraKick { shake: 5.0 * th.punch, zoom: 0.025 * th.punch }, from: Some(t0), until: Some(t1), difficulties: Vec::new() });
        doc.triggers.push(Trigger { when: When::Kick, then: Action::Pulse { target: "post".into(), prop: "chroma".into(), delta: 0.5 * th.punch, dur: 0.16 }, from: Some(t0), until: Some(t1), difficulties: Vec::new() });
    }

    // ---- title card over the intro
    let title_out = show.parts.iter().find(|p| p.section != Section::Intro).map(|p| p.t).unwrap_or(8.0).clamp(4.0, 14.0);
    {
        let i = layer(&mut doc, "TITLE", LayerKind::Text, Space::Backdrop, Blend::Add);
        let l = &mut doc.layers[i];
        l.text = "{title}".into();
        l.asset = th.font.into();
        l.t_in = 0.0;
        l.t_out = title_out;
        let mut a = Anim(&mut l.props);
        a.set("y", Value::F(-260.0)).set("size", Value::F(120.0)).set("color", ca).set("glow", Value::F(0.8)).set("tracking", Value::F(0.06));
        a.key("opacity", 0.3, Value::F(0.0), Ease::OutCubic).key("opacity", 1.6, Value::F(1.0), Ease::Linear).key("opacity", title_out - 1.2, Value::F(1.0), Ease::InCubic).key("opacity", title_out, Value::F(0.0), Ease::Linear);
        a.key("sx", 0.3, Value::F(0.9), Ease::OutCubic).key("sx", title_out, Value::F(1.06), Ease::Linear);
        a.key("sy", 0.3, Value::F(0.9), Ease::OutCubic).key("sy", title_out, Value::F(1.06), Ease::Linear);
        let j = layer(&mut doc, "ARTIST", LayerKind::Text, Space::Backdrop, Blend::Add);
        let l = &mut doc.layers[j];
        l.text = "{artist}".into();
        l.asset = "ui-bold".into();
        l.t_in = 0.0;
        l.t_out = title_out;
        let mut a = Anim(&mut l.props);
        a.set("y", Value::F(-170.0)).set("size", Value::F(36.0)).set("color", Value::C([1.0, 1.0, 1.0, 0.8])).set("tracking", Value::F(0.3));
        a.key("opacity", 0.8, Value::F(0.0), Ease::OutCubic).key("opacity", 2.2, Value::F(1.0), Ease::Linear).key("opacity", title_out - 1.2, Value::F(1.0), Ease::InCubic).key("opacity", title_out, Value::F(0.0), Ease::Linear);
    }

    // ---- motifs
    for m in th.motifs {
        match m {
            Rings => {
                for (k, size) in [520.0f32, 860.0, 1240.0].iter().enumerate() {
                    let i = layer(&mut doc, &format!("RING {}", k + 1), LayerKind::Shape(ShapeKind::Ring), Space::Backdrop, Blend::Add);
                    let l = &mut doc.layers[i];
                    let mut a = Anim(&mut l.props);
                    a.set("y", Value::F(-120.0)).set("w", Value::F(*size)).set("h", Value::F(*size)).set("thickness", Value::F(5.0 - k as f32)).set("color", if k == 1 { cb } else { ca }).set("glow", Value::F(0.6));
                    a.set("sx", Value::F(1.0)).set("sy", Value::F(1.0)).modulate("sx", "kick", 0.06 + 0.03 * k as f32).modulate("sy", "kick", 0.06 + 0.03 * k as f32);
                    per_section(&mut l.props, show, "opacity", &|s| Value::F(if hot(s) { 0.55 - 0.12 * k as f32 } else if s == Section::Build { 0.3 } else { 0.08 }));
                }
            }
            Lasers => {
                for (k, x) in [-620.0f32, 620.0].iter().enumerate() {
                    let i = layer(&mut doc, &format!("LASERS {}", if k == 0 { "L" } else { "R" }), LayerKind::Lasers, Space::Backdrop, Blend::Add);
                    let l = &mut doc.layers[i];
                    let mut a = Anim(&mut l.props);
                    a.set("x", Value::F(*x)).set("y", Value::F(560.0)).set("beams", Value::F(5.0)).set("spread", Value::F(50.0)).set("length", Value::F(1500.0)).set("thickness", Value::F(5.0)).set("color", if k == 0 { ca } else { cb });
                    a.set("rot", Value::F(if k == 0 { 18.0 } else { -18.0 })).modulate("rot", "sway", if k == 0 { 22.0 } else { -22.0 });
                    per_section(&mut l.props, show, "opacity", &|s| Value::F(if hot(s) { 0.9 } else if s == Section::Build { 0.25 } else { 0.0 }));
                    Anim(&mut l.props).modulate("opacity", "kick", 0.3);
                }
            }
            Spectrum => {
                let i = layer(&mut doc, "SPECTRUM", LayerKind::Spectrum, Space::Backdrop, Blend::Add);
                let l = &mut doc.layers[i];
                let mut a = Anim(&mut l.props);
                a.set("y", Value::F(540.0)).set("w", Value::F(1900.0)).set("bars", Value::F(64.0)).set("gap", Value::F(6.0)).set("height", Value::F(260.0)).set("color", cb).set("glow", Value::F(0.4));
                per_section(&mut l.props, show, "opacity", &|s| Value::F(if hot(s) { 0.6 } else { 0.25 }));
            }
            Rise => {
                let i = layer(&mut doc, "RISING", LayerKind::Particles, Space::Backdrop, Blend::Add);
                let l = &mut doc.layers[i];
                let mut a = Anim(&mut l.props);
                a.set("y", Value::F(600.0)).set("angle", Value::F(-90.0)).set("spread", Value::F(40.0)).set("speed", Value::F(160.0)).set("life", Value::F(6.0)).set("size", Value::F(7.0)).set("gravity", Value::F(-20.0)).set("color", cb).set("glow", Value::F(0.6)).set("w", Value::F(1900.0)).set("h", Value::F(40.0));
                per_section(&mut l.props, show, "rate", &|s| Value::F(10.0 + 50.0 * level_of(s)));
                let id = l.id.clone();
                for &(t0, _) in &drops {
                    doc.triggers.push(Trigger { when: When::Time(t0), then: Action::Burst { layer: id.clone(), count: 120 }, from: None, until: None, difficulties: Vec::new() });
                }
            }
            Stars => {
                let spots = [(-760.0f32, -380.0f32, 46.0f32), (700.0, -330.0, 34.0), (-560.0, -40.0, 22.0), (820.0, 60.0, 28.0), (-860.0, 180.0, 18.0), (430.0, -440.0, 20.0)];
                for (k, (x, y, size)) in spots.iter().enumerate() {
                    let i = layer(&mut doc, &format!("STAR {}", k + 1), LayerKind::Shape(ShapeKind::Star), Space::Backdrop, Blend::Add);
                    let l = &mut doc.layers[i];
                    let mut a = Anim(&mut l.props);
                    a.set("x", Value::F(*x)).set("y", Value::F(*y)).set("w", Value::F(*size)).set("h", Value::F(*size)).set("sides", Value::F(4.0)).set("inner", Value::F(0.3)).set("color", if k % 2 == 0 { ca } else { cb }).set("glow", Value::F(1.0));
                    a.key("rot", 0.0, Value::F(0.0), Ease::Linear).key("rot", duration, Value::F(if k % 2 == 0 { 360.0 } else { -360.0 }), Ease::Linear);
                    a.set("opacity", Value::F(0.55)).modulate("opacity", if k % 2 == 0 { "snare" } else { "kick" }, 0.45);
                }
            }
            Sun => {
                let i = layer(&mut doc, "SUN", LayerKind::Shape(ShapeKind::Ellipse), Space::Backdrop, Blend::Normal);
                let l = &mut doc.layers[i];
                let mut a = Anim(&mut l.props);
                a.set("y", Value::F(-110.0)).set("w", Value::F(400.0)).set("h", Value::F(400.0)).set("color", dim(cb, 0.8)).set("glow", Value::F(0.45)).set("opacity", Value::F(0.7));
                a.set("sx", Value::F(1.0)).set("sy", Value::F(1.0)).modulate("sx", "bass", 0.04).modulate("sy", "bass", 0.04);
                if let Some(fd) = first_drop {
                    a.key("y", 0.0, Value::F(80.0), Ease::OutCubic).key("y", fd, Value::F(-110.0), Ease::Linear);
                }
                for k in 0..5 {
                    let j = layer(&mut doc, &format!("SCANLINE {}", k + 1), LayerKind::Shape(ShapeKind::Rect), Space::Backdrop, Blend::Normal);
                    let l = &mut doc.layers[j];
                    let mut a = Anim(&mut l.props);
                    let y = -40.0 + k as f32 * 26.0;
                    a.set("y", Value::F(y)).set("w", Value::F(430.0)).set("h", Value::F(6.0 + k as f32 * 3.0)).set("color", rgb(th.top, 1.0));
                    if let Some(fd) = first_drop {
                        a.key("y", 0.0, Value::F(y + 200.0), Ease::OutCubic).key("y", fd, Value::F(y), Ease::Linear);
                    }
                }
            }
            Glitch => {
                for &(t0, t1) in &drops {
                    doc.triggers.push(Trigger { when: When::Snare, then: Action::Pulse { target: "post".into(), prop: "glitch".into(), delta: 0.6, dur: 0.12 }, from: Some(t0), until: Some(t1), difficulties: Vec::new() });
                }
                Anim(&mut doc.post).set("grain", Value::F(0.12));
            }
            Streaks => {
                let i = layer(&mut doc, "STREAKS", LayerKind::Particles, Space::Backdrop, Blend::Add);
                let l = &mut doc.layers[i];
                let mut a = Anim(&mut l.props);
                a.set("y", Value::F(-120.0)).set("spread", Value::F(360.0)).set("speed", Value::F(1400.0)).set("life", Value::F(0.9)).set("size", Value::F(4.0)).set("color", Value::C([1.0, 1.0, 1.0, 0.8])).set("glow", Value::F(0.3)).set("w", Value::F(60.0)).set("h", Value::F(60.0));
                per_section(&mut l.props, show, "rate", &|s| Value::F(if hot(s) { 140.0 } else if s == Section::Build { 40.0 } else { 0.0 }));
                per_section(&mut doc.post, show, "zoomblur", &|s| Value::F(if hot(s) { 0.25 } else { 0.0 }));
            }
            Poly => {
                let i = layer(&mut doc, "HEX", LayerKind::Shape(ShapeKind::Polygon), Space::Backdrop, Blend::Add);
                let l = &mut doc.layers[i];
                let mut a = Anim(&mut l.props);
                a.set("y", Value::F(-120.0)).set("w", Value::F(980.0)).set("h", Value::F(980.0)).set("sides", Value::F(6.0)).set("color", cb).set("glow", Value::F(0.4));
                a.key("rot", 0.0, Value::F(0.0), Ease::Linear).key("rot", duration, Value::F(30.0 * (duration / 60.0) as f32), Ease::Linear);
                a.set("sx", Value::F(1.0)).set("sy", Value::F(1.0)).modulate("sx", "kick", 0.08).modulate("sy", "kick", 0.08);
                per_section(&mut l.props, show, "opacity", &|s| Value::F(if hot(s) { 0.16 } else { 0.05 }));
            }
        }
    }

    // ---- lyrics: off unless the song has them (the NCS songs here are instrumental or untimed)
    doc.lyrics.mode = LyricMode::Words;
    Some(doc)
}

/// `--design-levels [ids]`: write level.json + show.json for the themed songs.
pub fn run(ids: &[String]) {
    let lib = crate::song::Library::new();
    for th in THEMES {
        if !ids.is_empty() && !ids.iter().any(|i| i == th.id) {
            continue;
        }
        let Some(e) = lib.find(th.id) else {
            println!("{}: not in the library", th.id);
            continue;
        };
        if e.pkg.is_some() {
            println!("{}: a package, skipped", th.id);
            continue;
        }
        let (buf, _) = match e.decode_audio() {
            Ok(b) => b,
            Err(err) => {
                println!("{}: {err}", th.id);
                continue;
            }
        };
        let a = crate::analysis::analyze(&buf, &|_| {});
        let show = Show::load_or_auto(e.read_text("show.json").as_deref(), &a, e.meta.bpm, e.meta.offset);
        let Some(doc) = design(th.id, &show, e.meta.bpm, a.duration) else { continue };
        let show_json = serde_json::to_string_pretty(&show).unwrap_or_default();
        let r1 = std::fs::write(e.dir.join("show.json"), show_json);
        let r2 = std::fs::write(e.dir.join(DOC_FILE), doc.to_json());
        println!("{}: {} layers, {} triggers, {} sections {}", th.id, doc.layers.len(), doc.triggers.len(), show.parts.len(), if r1.is_ok() && r2.is_ok() { "written" } else { "WRITE FAILED" });
    }
}

/// `--pack-levels <out dir> [song-id ...]`: seal the themed songs (or the given ones) as
/// `.toki` packages with the first level key: from the TOKI_LEVEL_KEYS environment variable when
/// it is set, else the one baked into this build. The key itself is never printed.
pub fn pack(args: &[String]) {
    let Some(out) = args.first().map(std::path::PathBuf::from) else {
        println!("usage: toki --pack-levels <out dir> [song-id ...]");
        return;
    };
    let ids: Vec<String> = if args.len() > 1 { args[1..].to_vec() } else { THEMES.iter().map(|t| t.id.to_string()).collect() };
    let env = std::env::var("TOKI_LEVEL_KEYS").ok().filter(|v| !v.trim().is_empty()).and_then(|v| toki_level::Keyring::parse(&v).ok());
    let ring = env.as_ref().unwrap_or_else(|| crate::level::keyring());
    let Some(key) = ring.0.first() else {
        println!("no level key: set TOKI_LEVEL_KEYS or build with it");
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&out) {
        println!("{}: {e}", out.display());
        return;
    }
    let lib = crate::song::Library::new();
    let created = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    for id in ids {
        let Some(e) = lib.find(&id) else {
            println!("{id}: not in the library");
            continue;
        };
        if e.pkg.is_some() {
            println!("{id}: already a package");
            continue;
        }
        let path = out.join(format!("{id}.{}", toki_level::EXT));
        match toki_level::pack_folder(&e.dir, &id, key, "toki studio", created, &path) {
            Ok((_, report)) => {
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                println!("{id}: {} files, {:.1} MB{}", report.included.len(), size as f64 / 1e6, if report.skipped.is_empty() { String::new() } else { format!(" (skipped {})", report.skipped.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(", ")) });
            }
            Err(err) => println!("{id}: {err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::show::Part;

    #[test]
    fn every_theme_designs_a_valid_document() {
        let show = Show {
            parts: vec![
                Part { t: 0.0, end: 10.0, section: Section::Intro },
                Part { t: 10.0, end: 20.0, section: Section::Build },
                Part { t: 20.0, end: 40.0, section: Section::Drop },
                Part { t: 40.0, end: 60.0, section: Section::Break },
                Part { t: 60.0, end: 70.0, section: Section::Outro },
            ],
            ..Show::default()
        };
        for th in THEMES {
            let doc = design(th.id, &show, 128.0, 70.0).expect("theme");
            let back = LevelDoc::parse(&doc.to_json()).expect("round trip");
            assert_eq!(back, doc, "{}", th.id);
            for l in &doc.layers {
                for tr in l.props.values() {
                    assert!(tr.keys.windows(2).all(|w| w[0].t <= w[1].t), "{} {}", th.id, l.name);
                }
            }
        }
    }
}
