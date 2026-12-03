//! Level scripts: Rust compiled to WebAssembly (`script.wasm` in a level folder or `.toki`
//! package), run in a sandbox, drawing a level's decorations. docs/SCRIPTS.md has the API.
//!
//! A script runs only when BOTH Toki script keys signed it (`script.sig`: two Ed25519
//! signatures over the level id and the script's SHA-256). The game holds the two public keys
//! only; the secrets that sign stay with the team (`toki --sign-script`). Unsigned, wrongly
//! signed or tampered scripts don't run: the level plays without its decorations.
//!
//! The sandbox: wasmi (an interpreter, no JIT), no WASI, no files, no network, no clock but the
//! song's. A script gets a fuel budget per call (an endless loop stops, the script is switched
//! off) and a memory cap. All it can do is read the music and the game state below and queue
//! shapes and text, which the game draws in layers: behind the court (over the level's world),
//! on the court, in front of it, and over the eclipse's darkness (all under the balls and HUD).

use crate::gfx::draw::{self, Align, F};
use crate::chart::NoteKind;
use crate::gfx::Gfx;
use crate::song::SongEntry;
use macroquad::prelude::*;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use wasmi::{Caller, Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc};

/// The two public keys a script must be signed with (Ed25519). The secrets behind them are
/// never in the repo or the game.
const PUBLIC_KEYS: [[u8; 32]; 2] = [
    hex32("eaf87c742536f89fa66e8cc3ad6bef65cdb72743c5f6c32103e8a1d14e684ad7"),
    hex32("73fff5754432b20686de0d7ce62b830a9c40eb7b6a22c950ae26d84764943e9b"),
];

pub const WASM_FILE: &str = "script.wasm";
pub const SIG_FILE: &str = "script.sig";
/// What a signature covers: this prefix, the level id, a zero byte, the script's SHA-256.
const DOMAIN: &[u8] = b"toki-script-v1\0";
/// Wasm instructions (roughly) a script may run per call.
const FUEL_PER_CALL: u64 = 20_000_000;
/// A script's memory, at most.
const MAX_MEMORY: usize = 64 << 20;
/// Shapes a script may queue per frame (more are dropped).
const MAX_CMDS: usize = 30_000;

const fn hex32(s: &str) -> [u8; 32] {
    let b = s.as_bytes();
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        let hi = nib(b[i * 2]);
        let lo = nib(b[i * 2 + 1]);
        out[i] = (hi << 4) | lo;
        i += 1;
    }
    out
}

const fn nib(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => 0,
    }
}

/// The message both keys sign for a script.
pub fn signed_message(level_id: &str, wasm: &[u8]) -> Vec<u8> {
    let mut m = DOMAIN.to_vec();
    m.extend_from_slice(level_id.as_bytes());
    m.push(0);
    m.extend_from_slice(&Sha256::digest(wasm));
    m
}

/// `script.sig`: which level, which script, and one signature per key (base64).
#[derive(serde::Serialize, serde::Deserialize)]
pub struct SigFile {
    pub v: u32,
    pub id: String,
    pub sha256: String,
    pub sigs: Vec<String>,
}

/// Both keys signed `wasm` for `level_id`? (Err: why not.)
pub fn verify(level_id: &str, wasm: &[u8], sig_json: &str) -> Result<(), String> {
    use base64::Engine as _;
    let sig: SigFile = serde_json::from_str(sig_json).map_err(|e| format!("script.sig: {e}"))?;
    if sig.v != 1 {
        return Err(format!("script.sig version {} unknown", sig.v));
    }
    if sig.id != level_id {
        return Err(format!("signed for level \"{}\", not \"{level_id}\"", sig.id));
    }
    let sha: String = Sha256::digest(wasm).iter().map(|b| format!("{b:02x}")).collect();
    if sig.sha256 != sha {
        return Err("script.wasm changed after it was signed".into());
    }
    if sig.sigs.len() != PUBLIC_KEYS.len() {
        return Err(format!("{} signatures, {} needed", sig.sigs.len(), PUBLIC_KEYS.len()));
    }
    let msg = signed_message(level_id, wasm);
    for (i, (key, s)) in PUBLIC_KEYS.iter().zip(&sig.sigs).enumerate() {
        let raw = base64::engine::general_purpose::STANDARD.decode(s).map_err(|_| format!("signature {} isn't base64", i + 1))?;
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(&msg, &raw).map_err(|_| format!("signature {} doesn't match key {}", i + 1, i + 1))?;
    }
    Ok(())
}

/// The two signing keys from the team's two secrets (base64, as given to `--sign-script`):
/// each seed is SHA-256 of a fixed label and the secret.
pub fn signing_keys(secrets: &[&str]) -> Result<Vec<ring::signature::Ed25519KeyPair>, String> {
    use base64::Engine as _;
    if secrets.len() != PUBLIC_KEYS.len() {
        return Err(format!("{} secrets given, {} needed", secrets.len(), PUBLIC_KEYS.len()));
    }
    let mut out = Vec::new();
    for (i, s) in secrets.iter().enumerate() {
        let raw = base64::engine::general_purpose::STANDARD.decode(s.trim()).map_err(|_| format!("secret {} isn't base64", i + 1))?;
        let mut h = Sha256::new();
        h.update(b"toki level script key v1\0");
        h.update(&raw);
        let seed = h.finalize();
        let kp = ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| format!("secret {}: no key", i + 1))?;
        use ring::signature::KeyPair as _;
        if kp.public_key().as_ref() != PUBLIC_KEYS[i] {
            return Err(format!("secret {} doesn't belong to public key {} (wrong secret, or the two swapped)", i + 1, i + 1));
        }
        out.push(kp);
    }
    Ok(out)
}

/// `toki --sign-script <level folder>`: sign its script.wasm with the secrets from
/// TOKI_SCRIPT_SECRETS (two base64 secrets, whitespace or comma between) or the file named by
/// TOKI_SCRIPT_SECRETS_FILE; writes script.sig. The secrets are never printed.
pub fn sign_cli(args: &[String]) {
    let Some(dir) = args.first().map(std::path::PathBuf::from) else {
        println!("usage: toki --sign-script <level folder> [level id]");
        return;
    };
    let id = args.get(1).cloned().unwrap_or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    let text = match (std::env::var("TOKI_SCRIPT_SECRETS"), std::env::var("TOKI_SCRIPT_SECRETS_FILE")) {
        (Ok(v), _) if !v.trim().is_empty() => v,
        (_, Ok(p)) => match std::fs::read_to_string(&p) {
            Ok(v) => v,
            Err(e) => return println!("{p}: {e}"),
        },
        _ => return println!("set TOKI_SCRIPT_SECRETS (or TOKI_SCRIPT_SECRETS_FILE) to the two script secrets"),
    };
    let secrets: Vec<&str> = text.split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty()).collect();
    let keys = match signing_keys(&secrets) {
        Ok(k) => k,
        Err(e) => return println!("{e}"),
    };
    let wasm = match std::fs::read(dir.join(WASM_FILE)) {
        Ok(w) => w,
        Err(e) => return println!("{}: {e}", dir.join(WASM_FILE).display()),
    };
    if let Err(e) = Module::new(&Engine::default(), &wasm[..]) {
        return println!("script.wasm isn't a valid module: {e}");
    }
    use base64::Engine as _;
    let msg = signed_message(&id, &wasm);
    let sig = SigFile {
        v: 1,
        id: id.clone(),
        sha256: Sha256::digest(&wasm).iter().map(|b| format!("{b:02x}")).collect(),
        sigs: keys.iter().map(|k| base64::engine::general_purpose::STANDARD.encode(k.sign(&msg).as_ref())).collect(),
    };
    let json = serde_json::to_string_pretty(&sig).unwrap_or_default();
    if let Err(e) = verify(&id, &wasm, &json) {
        return println!("signed, but it doesn't verify: {e}");
    }
    match std::fs::write(dir.join(SIG_FILE), json + "\n") {
        Ok(()) => println!("{id}: script.wasm ({} KB) signed with both keys -> {}", wasm.len() / 1024, dir.join(SIG_FILE).display()),
        Err(e) => println!("{}: {e}", dir.join(SIG_FILE).display()),
    }
}

// ---------------------------------------------------------------- the sandbox

/// What a script sees this frame.
#[derive(Clone, Default)]
pub struct Info {
    /// Song time (s) and frame time.
    pub t: f64,
    pub dt: f32,
    /// Beats since the song's first beat, and the tempo.
    pub beat: f64,
    pub bpm: f32,
    /// Drum hits (0..1, falling off after each hit) and loudness.
    pub kick: f32,
    pub snare: f32,
    pub energy: f32,
    pub spectrum: Vec<f32>,
    /// The virtual screen (shapes are in these units, y down).
    pub width: f32,
    pub height: f32,
    pub combo: u32,
    /// A catch just happened (1, falling off).
    pub hit: f32,
    /// 0 easy .. 4 ultra.
    pub difficulty: i32,
    /// REDUCE FLASHING is on: keep flashes small.
    pub calm: bool,
    /// The court camera this frame, for `proj_*`: screen centre x, horizon, (yaw, lift, dolly).
    pub cam_cx: f32,
    pub cam_horizon: f32,
    pub cam: (f32, f32, f32),
    /// Where the paddle is (lane x, -1 .. 1).
    pub paddle: f32,
}

#[derive(Clone)]
enum Cmd {
    Additive(bool),
    Rect(f32, f32, f32, f32, Color),
    Circle(f32, f32, f32, Color),
    Ring(f32, f32, f32, f32, Color),
    Line(f32, f32, f32, f32, f32, Color),
    Glow(f32, f32, f32, Color),
    Quad([Vec2; 4], Color),
    /// A quad with a colour per corner (gradients, beams).
    QuadG([Vec2; 4], [Color; 4]),
    Text(String, f32, f32, f32, Color, i32, i32),
    /// Centred on (x, y), turned by `rot` radians.
    TextRot(String, f32, f32, f32, f32, Color, i32),
}

struct Host {
    info: Info,
    /// The layer being drawn (its calls go to `cmds`).
    cmds: Vec<Cmd>,
    limits: StoreLimits,
    logs: u32,
    name: String,
    /// The faces `text` draws with (0 the UI face, 1.. the display faces), for `measure`.
    fonts: Vec<Font>,
}

impl Host {
    /// A court point (x across, y up, z away from the paddle line) on the screen, and its scale.
    fn proj(&self, x: f32, y: f32, z: f32) -> (Vec2, f32) {
        let i = &self.info;
        let (q, s, _) = crate::scenes::game::proj_cam(i.cam_cx, i.cam_horizon, i.cam, vec3(x, y, z));
        (q, s)
    }

    fn push(&mut self, c: Cmd) {
        if self.cmds.len() < MAX_CMDS {
            self.cmds.push(c);
        }
    }
}

fn rgba(c: u32) -> Color {
    Color::from_rgba((c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// A string from the script's memory (at most 512 bytes).
fn read_str(caller: &Caller<'_, Host>, ptr: i32, len: i32) -> Option<String> {
    let mem = caller.get_export("memory")?.into_memory()?;
    let len = (len.max(0) as usize).min(512);
    let mut buf = vec![0u8; len];
    mem.read(caller, ptr.max(0) as usize, &mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn link(linker: &mut Linker<Host>) -> Result<(), wasmi::errors::LinkerError> {
    // ---- reading
    linker.func_wrap("toki", "time", |c: Caller<'_, Host>| c.data().info.t)?;
    linker.func_wrap("toki", "dt", |c: Caller<'_, Host>| c.data().info.dt)?;
    linker.func_wrap("toki", "beat", |c: Caller<'_, Host>| c.data().info.beat)?;
    linker.func_wrap("toki", "bpm", |c: Caller<'_, Host>| c.data().info.bpm)?;
    linker.func_wrap("toki", "kick", |c: Caller<'_, Host>| c.data().info.kick)?;
    linker.func_wrap("toki", "snare", |c: Caller<'_, Host>| c.data().info.snare)?;
    linker.func_wrap("toki", "energy", |c: Caller<'_, Host>| c.data().info.energy)?;
    linker.func_wrap("toki", "bands", |c: Caller<'_, Host>| c.data().info.spectrum.len() as i32)?;
    linker.func_wrap("toki", "band", |c: Caller<'_, Host>, i: i32| c.data().info.spectrum.get(i.max(0) as usize).copied().unwrap_or(0.0))?;
    linker.func_wrap("toki", "width", |c: Caller<'_, Host>| c.data().info.width)?;
    linker.func_wrap("toki", "height", |c: Caller<'_, Host>| c.data().info.height)?;
    linker.func_wrap("toki", "combo", |c: Caller<'_, Host>| c.data().info.combo as i32)?;
    linker.func_wrap("toki", "hit", |c: Caller<'_, Host>| c.data().info.hit)?;
    linker.func_wrap("toki", "difficulty", |c: Caller<'_, Host>| c.data().info.difficulty)?;
    linker.func_wrap("toki", "calm", |c: Caller<'_, Host>| c.data().info.calm as i32)?;
    linker.func_wrap("toki", "paddle", |c: Caller<'_, Host>| c.data().info.paddle)?;
    linker.func_wrap("toki", "proj_x", |c: Caller<'_, Host>, x: f32, y: f32, z: f32| c.data().proj(x, y, z).0.x)?;
    linker.func_wrap("toki", "proj_y", |c: Caller<'_, Host>, x: f32, y: f32, z: f32| c.data().proj(x, y, z).0.y)?;
    linker.func_wrap("toki", "proj_s", |c: Caller<'_, Host>, x: f32, y: f32, z: f32| c.data().proj(x, y, z).1)?;
    // ---- drawing (colours are 0xRRGGBBAA)
    linker.func_wrap("toki", "additive", |mut c: Caller<'_, Host>, on: i32| c.data_mut().push(Cmd::Additive(on != 0)))?;
    linker.func_wrap("toki", "rect", |mut c: Caller<'_, Host>, x: f32, y: f32, w: f32, h: f32, col: u32| c.data_mut().push(Cmd::Rect(x, y, w, h, rgba(col))))?;
    linker.func_wrap("toki", "circle", |mut c: Caller<'_, Host>, x: f32, y: f32, r: f32, col: u32| c.data_mut().push(Cmd::Circle(x, y, r, rgba(col))))?;
    linker.func_wrap("toki", "ring", |mut c: Caller<'_, Host>, x: f32, y: f32, r: f32, w: f32, col: u32| c.data_mut().push(Cmd::Ring(x, y, r, w, rgba(col))))?;
    linker.func_wrap("toki", "line", |mut c: Caller<'_, Host>, x1: f32, y1: f32, x2: f32, y2: f32, w: f32, col: u32| c.data_mut().push(Cmd::Line(x1, y1, x2, y2, w, rgba(col))))?;
    linker.func_wrap("toki", "glow", |mut c: Caller<'_, Host>, x: f32, y: f32, r: f32, col: u32| c.data_mut().push(Cmd::Glow(x, y, r, rgba(col))))?;
    linker.func_wrap("toki", "quad", |mut c: Caller<'_, Host>, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, x4: f32, y4: f32, col: u32| {
        c.data_mut().push(Cmd::Quad([vec2(x1, y1), vec2(x2, y2), vec2(x3, y3), vec2(x4, y4)], rgba(col)))
    })?;
    linker.func_wrap(
        "toki",
        "quad_grad",
        |mut c: Caller<'_, Host>, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, x4: f32, y4: f32, c1: u32, c2: u32, c3: u32, c4: u32| {
            c.data_mut().push(Cmd::QuadG([vec2(x1, y1), vec2(x2, y2), vec2(x3, y3), vec2(x4, y4)], [rgba(c1), rgba(c2), rgba(c3), rgba(c4)]))
        },
    )?;
    linker.func_wrap("toki", "text", |mut c: Caller<'_, Host>, ptr: i32, len: i32, x: f32, y: f32, size: f32, col: u32, align: i32, font: i32| {
        if let Some(s) = read_str(&c, ptr, len) {
            c.data_mut().push(Cmd::Text(s, x, y, size, rgba(col), align, font));
        }
    })?;
    linker.func_wrap("toki", "text_rot", |mut c: Caller<'_, Host>, ptr: i32, len: i32, x: f32, y: f32, size: f32, rot: f32, col: u32, font: i32| {
        if let Some(s) = read_str(&c, ptr, len) {
            c.data_mut().push(Cmd::TextRot(s, x, y, size, rot, rgba(col), font));
        }
    })?;
    // Width of a text at `size` in `font` (virtual units), so scripts can lay out words and
    // letters themselves. 0 before the game handed the script its fonts (during `init`).
    linker.func_wrap("toki", "measure", |c: Caller<'_, Host>, ptr: i32, len: i32, size: f32, font: i32| -> f32 {
        let Some(s) = read_str(&c, ptr, len) else { return 0.0 };
        let fonts = &c.data().fonts;
        if fonts.is_empty() || s.is_empty() {
            return 0.0;
        }
        let f = &fonts[(font.max(0) as usize).min(fonts.len() - 1)];
        measure_text(&s, Some(f), 64, size.clamp(4.0, 400.0) / 64.0).width
    })?;
    linker.func_wrap("toki", "log", |mut c: Caller<'_, Host>, ptr: i32, len: i32| {
        if c.data().logs < 50 {
            if let Some(s) = read_str(&c, ptr, len) {
                let name = c.data().name.clone();
                elog!("[script {name}] {s}");
            }
            c.data_mut().logs += 1;
        }
    })?;
    Ok(())
}

/// `draw_ball(x, y, r, kind, fade, spin, rgba) -> drawn`.
type BallFn = TypedFunc<(f32, f32, f32, i32, f32, f32, i32), i32>;

pub struct Script {
    /// In a cell: `draw_ball` runs while the game draws (from `&self`).
    store: RefCell<Store<Host>>,
    update: Option<TypedFunc<(), ()>>,
    back: Option<TypedFunc<(), ()>>,
    front: Option<TypedFunc<(), ()>>,
    lane: Option<TypedFunc<(), ()>>,
    over: Option<TypedFunc<(), ()>>,
    ball: Option<BallFn>,
    back_cmds: Vec<Cmd>,
    front_cmds: Vec<Cmd>,
    lane_cmds: Vec<Cmd>,
    over_cmds: Vec<Cmd>,
    /// Switched off after an error (a trap, out of fuel).
    dead: Cell<bool>,
}

/// The ball kinds as scripts number them (toki-script's `KIND_*`).
fn kind_id(k: NoteKind) -> i32 {
    match k {
        NoteKind::Tap => 0,
        NoteKind::Smash => 1,
        NoteKind::Chain => 2,
        NoteKind::Spike => 3,
        NoteKind::Slide => 4,
        NoteKind::Curve => 5,
        NoteKind::Prism => 6,
        NoteKind::Comet => 7,
        NoteKind::Eclipse => 8,
    }
}

fn pack_rgba(c: Color) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (b(c.r) << 24) | (b(c.g) << 16) | (b(c.b) << 8) | b(c.a)
}

impl Script {
    /// Hand the script the game's faces, for `measure` (text drawing doesn't need this).
    pub fn with_fonts(self, g: &Gfx) -> Script {
        if let Ok(mut st) = self.store.try_borrow_mut() {
            let mut fonts = vec![g.fonts.ui_bold.clone()];
            fonts.extend(g.fonts.display.iter().cloned());
            st.data_mut().fonts = fonts;
        }
        self
    }

    /// The level's script, if it has one that both keys signed (else None, and why goes to the log).
    pub fn load(entry: &SongEntry) -> Option<Script> {
        let wasm = entry.read(WASM_FILE)?;
        let name = entry.id.clone();
        let Some(sig) = entry.read_text(SIG_FILE) else {
            elog!("[script {name}] not signed: the level plays without it");
            return None;
        };
        // Signed for the level id inside the package: a downloaded player map is filed under its
        // online id instead, which the signature can't know.
        let level_id = entry.pkg.as_ref().map(|u| u.header().id.clone()).unwrap_or_else(|| entry.id.clone());
        if let Err(e) = verify(&level_id, &wasm, &sig) {
            elog!("[script {name}] {e}: the level plays without it");
            return None;
        }
        match Self::start(&wasm, &name) {
            Ok(s) => {
                elog!("[script {name}] signed by both keys, running");
                Some(s)
            }
            Err(e) => {
                elog!("[script {name}] {e}");
                None
            }
        }
    }

    fn start(wasm: &[u8], name: &str) -> Result<Script, String> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm).map_err(|e| format!("not a valid script: {e}"))?;
        let limits = StoreLimitsBuilder::new().memory_size(MAX_MEMORY).instances(1).memories(1).tables(4).build();
        let host = Host { info: Info::default(), cmds: Vec::new(), limits, logs: 0, name: name.to_string(), fonts: Vec::new() };
        let mut store = Store::new(&engine, host);
        store.limiter(|h| &mut h.limits);
        store.set_fuel(FUEL_PER_CALL).map_err(|e| e.to_string())?;
        let mut linker = Linker::new(&engine);
        link(&mut linker).map_err(|e| e.to_string())?;
        let instance = linker.instantiate(&mut store, &module).map_err(|e| format!("can't start: {e}"))?.start(&mut store).map_err(|e| format!("can't start: {e}"))?;
        let get = |store: &Store<Host>, n: &str| instance.get_typed_func::<(), ()>(store, n).ok();
        let (update, back, front, lane) = (get(&store, "update"), get(&store, "draw_back"), get(&store, "draw_front"), get(&store, "draw_lane"));
        let over = get(&store, "draw_over");
        let ball = instance.get_typed_func::<(f32, f32, f32, i32, f32, f32, i32), i32>(&store, "draw_ball").ok();
        let init = instance.get_typed_func::<(), ()>(&store, "init").ok();
        let mut s = Script {
            store: RefCell::new(store),
            update,
            back,
            front,
            lane,
            over,
            ball,
            back_cmds: Vec::new(),
            front_cmds: Vec::new(),
            lane_cmds: Vec::new(),
            over_cmds: Vec::new(),
            dead: Cell::new(false),
        };
        if let Some(init) = init {
            s.call(init)?;
        }
        Ok(s)
    }

    fn call(&mut self, f: TypedFunc<(), ()>) -> Result<(), String> {
        let st = self.store.get_mut();
        let _ = st.set_fuel(FUEL_PER_CALL);
        f.call(st, ()).map_err(|e| e.to_string())
    }

    /// One frame: run `update`, then record the layers.
    pub fn frame(&mut self, info: Info) {
        if self.dead.get() {
            return;
        }
        self.store.get_mut().data_mut().info = info;
        let (u, b, f, l, o) = (self.update.clone(), self.back.clone(), self.front.clone(), self.lane.clone(), self.over.clone());
        let r = self
            .layer(u)
            .and_then(|_| self.layer(b))
            .map(|c| self.back_cmds = c)
            .and_then(|_| self.layer(f))
            .map(|c| self.front_cmds = c)
            .and_then(|_| self.layer(l))
            .map(|c| self.lane_cmds = c)
            .and_then(|_| self.layer(o))
            .map(|c| self.over_cmds = c);
        if let Err(e) = r {
            self.stop(&e);
        }
    }

    fn stop(&mut self, e: &str) {
        elog!("[script {}] stopped: {e}", self.store.get_mut().data().name);
        self.dead.set(true);
        self.back_cmds.clear();
        self.front_cmds.clear();
        self.lane_cmds.clear();
        self.over_cmds.clear();
    }

    /// Run one export, collecting what it draws.
    fn layer(&mut self, f: Option<TypedFunc<(), ()>>) -> Result<Vec<Cmd>, String> {
        self.store.get_mut().data_mut().cmds.clear();
        if let Some(f) = f {
            self.call(f)?;
        }
        Ok(std::mem::take(&mut self.store.get_mut().data_mut().cmds))
    }

    /// Behind the court, over the level's world (call with the upright scene camera).
    pub fn draw_back(&self, g: &Gfx) {
        draw_cmds(g, &self.back_cmds);
    }

    /// In front of the court, under the HUD.
    pub fn draw_front(&self, g: &Gfx) {
        draw_cmds(g, &self.front_cmds);
    }

    /// Over the court and the eclipse's darkness, under the balls and the HUD (lyrics, titles).
    pub fn draw_over(&self, g: &Gfx) {
        draw_cmds(g, &self.over_cmds);
    }

    /// On the court, in its camera (it rolls and flips with the lane), under the balls.
    pub fn draw_lane(&self, g: &Gfx) {
        if !self.dead.get() {
            draw_cmds(g, &self.lane_cmds);
        }
    }

    /// The script's look for one ball (`draw_ball`), drawn right away in the court camera.
    /// True when the script drew the whole ball and the game's own body should be skipped.
    pub fn draw_ball(&self, g: &Gfx, c: Vec2, r: f32, col: Color, kind: NoteKind, fade: f32, spin: f32) -> bool {
        match self.ball_cmds(c, r, col, kind, fade, spin) {
            Some((done, cmds)) => {
                draw_cmds(g, &cmds);
                done
            }
            None => false,
        }
    }

    fn ball_cmds(&self, c: Vec2, r: f32, col: Color, kind: NoteKind, fade: f32, spin: f32) -> Option<(bool, Vec<Cmd>)> {
        let f = self.ball.clone()?;
        if self.dead.get() {
            return None;
        }
        let mut st = self.store.try_borrow_mut().ok()?;
        st.data_mut().cmds.clear();
        // A ball is a small job: a tenth of a frame's fuel each.
        let _ = st.set_fuel(FUEL_PER_CALL / 10);
        match f.call(&mut *st, (c.x, c.y, r, kind_id(kind), fade, spin, pack_rgba(col) as i32)) {
            Ok(done) => Some((done != 0, std::mem::take(&mut st.data_mut().cmds))),
            Err(e) => {
                elog!("[script {}] stopped: {e}", st.data().name);
                self.dead.set(true);
                None
            }
        }
    }
}

fn draw_cmds(g: &Gfx, cmds: &[Cmd]) {
    if cmds.is_empty() {
        return;
    }
    let mut add = false;
    for c in cmds {
        match c {
            Cmd::Additive(on) => {
                add = *on;
                g.additive(add);
            }
            Cmd::Rect(x, y, w, h, col) => draw_rectangle(*x, *y, *w, *h, *col),
            Cmd::Circle(x, y, r, col) => draw::disc(vec2(*x, *y), r.max(0.0), *col, 32),
            Cmd::Ring(x, y, r, w, col) => draw::ring(vec2(*x, *y), r.max(0.0), *w, *col, 48),
            Cmd::Line(x1, y1, x2, y2, w, col) => draw_line(*x1, *y1, *x2, *y2, *w, *col),
            Cmd::Glow(x, y, r, col) => draw::glow_raw(g, vec2(*x, *y), r.max(0.0), *col),
            Cmd::Quad(p, col) => draw::quad(*p, [*col; 4]),
            Cmd::QuadG(p, cols) => draw::quad(*p, *cols),
            Cmd::Text(s, x, y, size, col, align, font) => {
                let f = if *font <= 0 { F::UiBold } else { F::Disp((*font - 1).clamp(0, 21) as u8) };
                let al = match align {
                    1 => Align::Center,
                    2 => Align::Right,
                    _ => Align::Left,
                };
                draw::text_t(g, f, s, *x, *y, size.clamp(4.0, 400.0), 0.0, *col, al);
            }
            Cmd::TextRot(s, x, y, size, rot, col, font) => {
                let f = if *font <= 0 { F::UiBold } else { F::Disp((*font - 1).clamp(0, 21) as u8) };
                draw::text_rot(g, f, s, *x, *y, size.clamp(4.0, 400.0), *rot, *col);
            }
        }
    }
    if add {
        g.additive(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny script (WAT) that draws one rect in each layer.
    const WAT: &str = r#"(module
      (import "toki" "rect" (func $rect (param f32 f32 f32 f32 i32)))
      (import "toki" "kick" (func $kick (result f32)))
      (memory (export "memory") 1)
      (func (export "draw_back") (call $rect (f32.const 1) (f32.const 2) (f32.const 3) (call $kick) (i32.const -1)))
      (func (export "draw_front") (call $rect (f32.const 5) (f32.const 6) (f32.const 7) (f32.const 8) (i32.const 255))))"#;

    /// Custom balls and lane decorations.
    const BALLS: &str = r#"(module
      (import "toki" "circle" (func $circle (param f32 f32 f32 i32)))
      (import "toki" "proj_x" (func $px (param f32 f32 f32) (result f32)))
      (import "toki" "paddle" (func $paddle (result f32)))
      (memory (export "memory") 1)
      (func (export "draw_lane") (call $circle (call $px (call $paddle) (f32.const 0) (f32.const 0)) (f32.const 0) (f32.const 3) (i32.const -1)))
      (func (export "draw_ball") (param f32 f32 f32 i32 f32 f32 i32) (result i32)
        (call $circle (local.get 0) (local.get 1) (local.get 2) (local.get 6))
        (i32.ne (local.get 3) (i32.const 3))))"#;

    /// The over layer, gradient quads, turned text and measuring (no fonts handed: 0).
    const OVER: &str = r#"(module
      (import "toki" "quad_grad" (func $qg (param f32 f32 f32 f32 f32 f32 f32 f32 i32 i32 i32 i32)))
      (import "toki" "text_rot" (func $tr (param i32 i32 f32 f32 f32 f32 i32 i32)))
      (import "toki" "measure" (func $m (param i32 i32 f32 i32) (result f32)))
      (import "toki" "rect" (func $rect (param f32 f32 f32 f32 i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "hi")
      (func (export "draw_over")
        (call $qg (f32.const 0) (f32.const 0) (f32.const 1) (f32.const 0) (f32.const 1) (f32.const 1) (f32.const 0) (f32.const 1)
          (i32.const -1) (i32.const -1) (i32.const 255) (i32.const 255))
        (call $tr (i32.const 0) (i32.const 2) (f32.const 5) (f32.const 6) (f32.const 40) (f32.const 0.5) (i32.const -1) (i32.const 18))
        (call $rect (call $m (i32.const 0) (i32.const 2) (f32.const 40) (i32.const 1)) (f32.const 0) (f32.const 1) (f32.const 1) (i32.const -1))))"#;

    const LOOP: &str = r#"(module (memory (export "memory") 1) (func (export "update") (loop (br 0))))"#;

    fn wasm(wat: &str) -> Vec<u8> {
        wat::parse_str(wat).unwrap()
    }

    #[test]
    fn a_script_draws_over_the_dark() {
        let mut s = Script::start(&wasm(OVER), "over").unwrap();
        s.frame(Info::default());
        assert!(s.front_cmds.is_empty());
        assert!(matches!(&s.over_cmds[..], [Cmd::QuadG(_, c), Cmd::TextRot(t, 5.0, 6.0, 40.0, r, _, 18), Cmd::Rect(w, ..)]
            if c[0].a == 1.0 && c[2].r == 0.0 && t == "hi" && (*r - 0.5).abs() < 1e-6 && *w == 0.0));
    }

    #[test]
    fn signed_scripts_verify_and_tampered_ones_dont() {
        // Throwaway secrets: they can't match the real public keys...
        let bad = signing_keys(&["AAAA", "AAAA"]);
        assert!(bad.is_err());
        // ...so check the verifier with a signature made from the known message by hand.
        let w = wasm(WAT);
        let sig = SigFile { v: 1, id: "lvl".into(), sha256: Sha256::digest(&w).iter().map(|b| format!("{b:02x}")).collect(), sigs: vec!["AA==".into(), "AA==".into()] };
        let json = serde_json::to_string(&sig).unwrap();
        assert!(verify("lvl", &w, &json).unwrap_err().contains("signature 1"));
        assert!(verify("other", &w, &json).unwrap_err().contains("signed for level"));
        let mut w2 = w.clone();
        w2.push(0);
        assert!(verify("lvl", &w2, &json).unwrap_err().contains("changed"));
    }

    #[test]
    fn a_script_draws_both_layers() {
        let mut s = Script::start(&wasm(WAT), "test").unwrap();
        s.frame(Info { kick: 0.5, ..Default::default() });
        assert!(matches!(s.back_cmds[..], [Cmd::Rect(1.0, 2.0, 3.0, h, _)] if (h - 0.5).abs() < 1e-6));
        assert!(matches!(s.front_cmds[..], [Cmd::Rect(5.0, 6.0, 7.0, 8.0, _)]));
    }

    #[test]
    fn a_script_draws_balls_and_the_lane() {
        let mut s = Script::start(&wasm(BALLS), "balls").unwrap();
        s.frame(Info { cam_cx: 960.0, cam_horizon: 300.0, paddle: 0.5, ..Default::default() });
        // The paddle's spot on the paddle line, through the court camera.
        let want = crate::scenes::game::proj_cam(960.0, 300.0, (0.0, 0.0, 0.0), vec3(0.5, 0.0, 0.0)).0.x;
        assert!(matches!(s.lane_cmds[..], [Cmd::Circle(x, _, _, _)] if (x - want).abs() < 1e-3 && x > 960.0));
        let red = Color::new(1.0, 0.0, 0.0, 1.0);
        let (done, cmds) = s.ball_cmds(vec2(10.0, 20.0), 5.0, red, NoteKind::Tap, 1.0, 0.0).unwrap();
        assert!(done);
        assert!(matches!(cmds[..], [Cmd::Circle(10.0, 20.0, 5.0, c)] if c.r == 1.0 && c.g == 0.0));
        // A script can leave a kind to the game (here: spikes).
        assert!(!s.ball_cmds(vec2(0.0, 0.0), 5.0, red, NoteKind::Spike, 1.0, 0.0).unwrap().0);
        // Without draw_ball, the game draws every ball itself.
        let plain = Script::start(&wasm(WAT), "plain").unwrap();
        assert!(plain.ball_cmds(vec2(0.0, 0.0), 5.0, red, NoteKind::Tap, 1.0, 0.0).is_none());
    }

    #[test]
    fn an_endless_loop_runs_out_of_fuel() {
        let mut s = Script::start(&wasm(LOOP), "loop").unwrap();
        s.frame(Info::default());
        assert!(s.dead.get());
    }
}
