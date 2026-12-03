//! Song library: discovery, automatic import of dropped audio files,
//! metadata, and asynchronous decoding/analysis for playback.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use macroquad::prelude::Color;
use serde::{Deserialize, Serialize};

use crate::analysis::{analyze, Analysis};
use crate::audio::{decode_file, SoundBuffer};
use crate::chart::{generate, Chart, Difficulty};
use crate::util::{hash_str, hsv, slugify};

pub const AUDIO_EXTS: [&str; 5] = ["mp3", "ogg", "wav", "flac", "oga"];

fn default_preview_len() -> f64 {
    16.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SongMeta {
    pub title: String,
    pub artist: String,
    pub audio: String,
    pub bpm: f64,
    pub offset: f64,
    #[serde(default)]
    pub preview_start: f64,
    #[serde(default = "default_preview_len")]
    pub preview_length: f64,
    #[serde(default)]
    pub duration: f64,
    /// Accent hue 0..1.
    #[serde(default)]
    pub hue: f32,
    #[serde(default)]
    pub credit: String,
    #[serde(default)]
    pub source: String,
    /// Average spectrum of the hook (32 bands, 0..255) for cover art / visuals.
    #[serde(default)]
    pub fingerprint: Vec<u8>,
    /// "visualizer": the song opens as a lyric visualizer instead of a level.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    /// Free-text genre ("Jersey Club"). Studio songs get it from tokigame.com (`/api/songs`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub genre: String,
    /// Moods from the fixed list in `MOODS` (max 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moods: Vec<String>,
    /// The uploader confirmed they may share this music (Song Builder → PUBLISH). Sent in the
    /// uploaded song.json; tokigame.com won't take a map without it.
    #[serde(default, rename = "rightsConfirmed", skip_serializing_if = "std::ops::Not::not")]
    pub rights_confirmed: bool,
    /// Song time where `loop.ogg` (a prepared, seamless instrumental loop in the song folder)
    /// starts; with it, menus and the end screens loop that instead of a faded preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_start: Option<f64>,
    /// Only listed on a dev machine (dev mode on, see dev.rs): a level that is not cleared for
    /// release yet.
    #[serde(default, rename = "devOnly", skip_serializing_if = "std::ops::Not::not")]
    pub dev_only: bool,
}

/// The mood tags tokigame.com accepts (same list as NCS), spelled exactly like this.
pub const MOODS: [&str; 38] = [
    "Angry", "Chasing", "Dark", "Dramatic", "Dreamy", "Eccentric", "Elegant", "Energetic", "Epic", "Euphoric", "Exciting", "Fear", "Floating", "Funny",
    "Glamorous", "Gloomy", "Happy", "Heavy", "Hopeful", "Laid Back", "Majestic", "Mysterious", "Negative", "Neutral", "Peaceful", "Positive", "Powerful",
    "Quirky", "Relaxed", "Restless", "Romantic", "Sad", "Scary", "Sentimental", "Sexy", "Suspense", "Tense", "Weird",
];
/// Longest genre text and most moods a song may carry.
pub const GENRE_MAX: usize = 60;
pub const MOODS_MAX: usize = 5;

#[derive(Clone, Copy, Debug)]
pub struct ChartInfo {
    pub level: u8,
    pub notes: usize,
    pub fingerprint: u64,
}

#[derive(Clone)]
pub struct SongEntry {
    pub id: String,
    pub dir: PathBuf,
    pub meta: SongMeta,
    /// Indexed by Difficulty::index() (ULTRA last, only when the song ships one).
    pub charts: [Option<ChartInfo>; 5],
    /// Chart designer credits (hand-made charts).
    pub authors: [Option<String>; 5],
    /// A player map downloaded from tokigame.com (folder = its uuid).
    pub player: bool,
    /// When the song folder appeared (unix seconds), for "Newest" when the server doesn't know it.
    pub added: u64,
    /// A level package (`.toki`, see level.rs): every file comes out of it, decrypted in
    /// memory. `dir` is then only a scratch folder (generated cover art), never media.
    pub pkg: Option<Arc<crate::level::Unlocked>>,
    /// A package this build can't play (song select shows it greyed out, nothing else sees it).
    pub locked: Option<crate::level::Lock>,
}

impl SongEntry {
    pub fn audio_path(&self) -> PathBuf {
        self.dir.join(&self.meta.audio)
    }
    pub fn chart_path(&self, d: Difficulty) -> PathBuf {
        self.dir.join(d.file())
    }
    /// The song's colour (song select tints the whole screen with it). A level that can't be
    /// played is grey.
    pub fn accent(&self) -> Color {
        if self.locked.is_some() {
            return Color::new(0.6, 0.6, 0.64, 1.0);
        }
        hsv(self.meta.hue, 0.72, 1.0)
    }
    pub fn accent2(&self) -> Color {
        if self.locked.is_some() {
            return Color::new(0.4, 0.4, 0.45, 1.0);
        }
        hsv(self.meta.hue + 0.12, 0.8, 1.0)
    }
    pub fn load_chart(&self, d: Difficulty) -> Option<Chart> {
        Chart::parse(&self.read_text(d.file())?)
    }
    /// A level package: protected media, read-only (no Song Builder, no recording).
    pub fn protected(&self) -> bool {
        self.pkg.is_some()
    }
    /// One of the level's files: from the folder, or decrypted from the package.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        match &self.pkg {
            Some(p) => p.read(name).inspect_err(|e| elog!("[levels] {}: {name}: {e}", self.id)).ok(),
            None => std::fs::read(self.dir.join(name)).ok(),
        }
    }
    pub fn read_text(&self, name: &str) -> Option<String> {
        self.read(name).and_then(|b| String::from_utf8(b).ok())
    }
    pub fn has(&self, name: &str) -> bool {
        match &self.pkg {
            Some(p) => p.header().has(name),
            None => self.dir.join(name).is_file(),
        }
    }
    /// Names of the level's files with this extension (e.g. "lrc"), sorted.
    pub fn files_with_ext(&self, ext: &str) -> Vec<String> {
        let mut v: Vec<String> = match &self.pkg {
            Some(p) => p.header().names().map(str::to_string).collect(),
            None => std::fs::read_dir(&self.dir).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default(),
        };
        v.retain(|n| Path::new(n).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext)));
        v.sort();
        v
    }
    /// Decode the song (works for folders and packages; package audio never touches disk).
    pub fn decode_audio(&self) -> Result<(SoundBuffer, crate::audio::DecodedTags), String> {
        if self.pkg.is_none() {
            return decode_file(&self.audio_path());
        }
        let bytes = self.read(&self.meta.audio).ok_or_else(|| t!("core.song.cant_read_audio", song = &self.id))?;
        crate::audio::decode_bytes(bytes, ext_of(&self.meta.audio).as_deref())
    }
    /// Decode only `len` seconds from near `start` (previews); returns the actual start.
    pub fn decode_clip(&self, start: f64, len: f64) -> Result<(SoundBuffer, f64), String> {
        if self.pkg.is_none() {
            return crate::audio::decode_segment(&self.audio_path(), start, len);
        }
        // A package's audio is decrypted into memory first; only the clip gets decoded.
        let bytes = self.read(&self.meta.audio).ok_or_else(|| t!("core.song.cant_read_audio", song = &self.id))?;
        crate::audio::decode_segment_bytes(bytes, ext_of(&self.meta.audio).as_deref(), start, len)
    }
    /// The prepared seamless loop exists (`loop_start` set and `loop.ogg` present).
    pub fn has_loop(&self) -> bool {
        self.meta.loop_start.is_some() && self.has("loop.ogg")
    }
    pub fn decode_loop(&self) -> Option<Result<SoundBuffer, String>> {
        if !self.has_loop() {
            return None;
        }
        let bytes = self.read("loop.ogg")?;
        Some(crate::audio::decode_bytes(bytes, Some("ogg")).map(|(b, _)| b))
    }
    pub fn save_meta(&self) -> Result<(), String> {
        if self.protected() {
            return Err(t!("core.song.read_only").into());
        }
        let s = serde_json::to_string_pretty(&self.meta).map_err(|e| e.to_string())?;
        std::fs::write(self.dir.join("song.json"), s).map_err(|e| e.to_string())
    }
    pub fn refresh_charts(&mut self) {
        for d in Difficulty::WITH_ULTRA {
            let c = self.load_chart(d);
            // The official charts say "Toki" (the game's old name); the files keep it so their
            // hashes (scores, leaderboards) stay the same.
            self.authors[d.index()] = c.as_ref().filter(|c| !c.author.is_empty()).map(|c| if c.author == "Toki" { "Euphonia".to_string() } else { c.author.clone() });
            self.charts[d.index()] = c.map(|c| ChartInfo {
                level: c.level,
                notes: c.notes.len(),
                fingerprint: c.fingerprint(),
            });
        }
    }
    pub fn has_tutorial(&self) -> bool {
        self.has("tutorial.json")
    }
    /// The level document (`level.json`: layers, camera, triggers, …; docs/LEVEL_V2.md), from
    /// the folder or the package. A broken file is logged and the level keeps its classic look
    /// rather than failing to load.
    pub fn load_doc(&self) -> Option<toki_level::doc::LevelDoc> {
        if !self.has(toki_level::doc::DOC_FILE) {
            return None;
        }
        match toki_level::doc::LevelDoc::parse(&self.read_text(toki_level::doc::DOC_FILE)?) {
            Ok(d) => Some(d),
            Err(e) => {
                elog!("[levels] {}: {e}", self.id);
                None
            }
        }
    }
    pub fn load(dir: &Path) -> Option<SongEntry> {
        let s = std::fs::read_to_string(dir.join("song.json")).ok()?;
        let meta: SongMeta = serde_json::from_str(&s).ok()?;
        let id = dir.file_name()?.to_string_lossy().to_string();
        if crate::testbuild::excluded(&id) {
            return None;
        }
        let added = std::fs::metadata(dir.join("song.json"))
            .and_then(|m| m.created().or_else(|_| m.modified()))
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut e = SongEntry { id, dir: dir.to_path_buf(), meta, charts: [None; 5], authors: Default::default(), player: false, added, pkg: None, locked: None };
        if !e.audio_path().exists() {
            return None;
        }
        e.refresh_charts();
        Some(e)
    }

    /// A level package. `None` (logged) when this build can't open it or it's incomplete.
    pub fn load_package(path: &Path) -> Option<SongEntry> {
        let u = match crate::level::open(path) {
            Ok(u) => u,
            Err(e) => {
                elog!("[levels] {}: {e}", path.display());
                return None;
            }
        };
        // Imported packages are always listed (the song lists only limit what Toki ships).
        let id = u.header().id.clone();
        let meta: SongMeta = match u.read_string("song.json").map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
            Ok(m) => m,
            Err(e) => {
                elog!("[levels] {id}: song.json: {e}");
                return None;
            }
        };
        if !u.header().has(&meta.audio) {
            elog!("[levels] {id}: the package has no {}", meta.audio);
            return None;
        }
        let added = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let dir = crate::level::cache_dir(&id);
        let _ = std::fs::create_dir_all(&dir);
        let mut e = SongEntry { id, dir, meta, charts: [None; 5], authors: Default::default(), player: false, added, pkg: Some(Arc::new(u)), locked: None };
        e.refresh_charts();
        Some(e)
    }

    /// A package `load_package` refused, as a placeholder song select can list (title, artist
    /// and colour from the package header; no files). None when it isn't a level at all.
    pub fn locked_package(path: &Path) -> Option<SongEntry> {
        let (lock, id, info) = crate::level::diagnose(path)?;
        let mut charts = [None; 5];
        for d in Difficulty::WITH_ULTRA {
            if info.difficulties.iter().any(|n| n.eq_ignore_ascii_case(d.name())) {
                charts[d.index()] = Some(ChartInfo { level: 0, notes: 0, fingerprint: 0 });
            }
        }
        let meta = SongMeta {
            title: if info.title.is_empty() { id.clone() } else { info.title },
            artist: info.artist,
            audio: String::new(),
            bpm: info.bpm,
            offset: 0.0,
            preview_start: 0.0,
            preview_length: default_preview_len(),
            duration: info.duration,
            hue: info.hue,
            credit: String::new(),
            source: String::new(),
            fingerprint: Vec::new(),
            mode: String::new(),
            genre: String::new(),
            moods: Vec::new(),
            rights_confirmed: false,
            loop_start: None,
            dev_only: false,
        };
        Some(SongEntry { id, dir: PathBuf::new(), meta, charts, authors: Default::default(), player: false, added: 0, pkg: None, locked: Some(lock) })
    }
}

fn ext_of(name: &str) -> Option<String> {
    Path::new(name).extension().and_then(|e| e.to_str()).map(|s| s.to_lowercase())
}

// ====================================================================== import

#[derive(Clone)]
pub struct ImportJob {
    pub key: String,
    pub name: String,
    pub progress: f32,
    pub stage: String,
    pub error: Option<String>,
    /// Second line of the progress card (song downloads: current song + MB).
    pub detail: String,
}

enum ImportMsg {
    Progress { key: String, p: f32, stage: &'static str },
    Done { key: String, result: Result<PathBuf, String> },
    /// Song download progress snapshot.
    Dl(Download),
    /// A downloaded song's files are complete: rescan so it shows up right away.
    DlSongReady,
    /// Player map download progress; `result` when finished.
    Player { id: String, done: u64, total: u64, result: Option<Result<(), String>> },
    /// A player song's preview arrived in the preview cache (a folder with song.json + audio,
    /// or the song's `.toki`), or failed.
    PlayerPreview { id: String, result: Result<PathBuf, String> },
}

/// A player song heard in song select before it's downloaded.
pub enum PlayerPreview {
    Loading,
    Ready(SongEntry),
    Failed,
}

/// Where player song previews are kept: `<data>/cache/player-previews/<id>/` (plain songs) or
/// `<data>/cache/player-previews/<package file>` (packaged ones).
pub fn preview_root() -> PathBuf {
    data_dir().join("cache").join("player-previews")
}

/// A player song at `path`: a plain folder, or its `.toki` package (filed under the song's
/// online `id`, which scores use, whatever id the package header carries).
pub fn player_entry_at(path: &Path, id: &str) -> Option<SongEntry> {
    let is_pkg = path.extension().map(|x| x.eq_ignore_ascii_case(toki_level::EXT)).unwrap_or(false);
    let mut e = if is_pkg { SongEntry::load_package(path)? } else { SongEntry::load(path)? };
    e.id = id.to_string();
    e.player = true;
    Some(e)
}

/// A server-named package file we may store (`<level id>.<8 hex>.toki`).
fn package_name_ok(name: &str) -> bool {
    safe_name(name) && name.to_lowercase().ends_with(".toki")
}

/// The first 8 hex digits of the package id a server file name carries
/// (`<level id>.<first 8 hex of package>.toki`).
fn package_tag(name: &str) -> Option<String> {
    let stem = name.strip_suffix(".toki").or_else(|| name.strip_suffix(".TOKI"))?;
    let tag = stem.rsplit('.').next()?;
    (tag.len() == 8 && tag.chars().all(|c| c.is_ascii_hexdigit())).then(|| tag.to_lowercase())
}

/// Does the package at `path` carry the build `name` refers to?
fn package_matches(path: &Path, name: &str) -> bool {
    match (toki_level::Package::open(path), package_tag(name)) {
        (Ok(p), Some(tag)) => p.header.package.to_lowercase().starts_with(&tag),
        _ => false,
    }
}

struct ImportReq {
    key: String,
    src: PathBuf,
    dest_root: PathBuf,
    in_place: bool,
}

pub struct Library {
    pub songs: Vec<SongEntry>,
    /// Level packages this build can't play (newer, damaged): only song select lists them.
    pub locked: Vec<SongEntry>,
    pub roots: Vec<PathBuf>,
    pub import_root: PathBuf,
    pub jobs: Vec<ImportJob>,
    req_tx: Sender<ImportReq>,
    msg_tx: Sender<ImportMsg>,
    msg_rx: Receiver<ImportMsg>,
    /// The player's own song folder (downloads go here).
    pub user_root: PathBuf,
    /// Downloaded player maps: `<data>/player-songs/<uuid>/`.
    pub player_root: PathBuf,
    /// Player songs' previews (song select), by id.
    pub player_previews: std::collections::HashMap<String, PlayerPreview>,
    /// Player map downloads in progress / finished with an error, by id.
    pub player_dl: std::collections::HashMap<String, PlayerDl>,
    pub download: Download,
    /// Bumped whenever the song list changes.
    pub revision: u64,
    pub last_imported: Option<String>,
}

pub fn data_dir() -> PathBuf {
    let d = app_dir(&dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// `<base>/Euphonia`. The first start after the rename moves `<base>/Toki` there (or the
/// working title's `<base>/Backbeat`), so songs, settings, scores and the login carry over.
/// On macOS and Windows the data and config folders are the same, so this runs once for both.
pub fn app_dir(base: &Path) -> PathBuf {
    let d = base.join("Euphonia");
    if !d.exists() {
        for old in ["Toki", "Backbeat"] {
            let o = base.join(old);
            if o.is_dir() && std::fs::rename(&o, &d).is_ok() {
                break;
            }
        }
    }
    d
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

impl Library {
    pub fn new() -> Library {
        let mut roots = Vec::new();
        let cwd_songs = PathBuf::from("songs");
        if cwd_songs.is_dir() {
            roots.push(std::fs::canonicalize(&cwd_songs).unwrap_or(cwd_songs));
        }
        if let Some(e) = exe_dir() {
            for cand in [e.join("songs"), e.join("../Resources/songs"), e.join("../../songs"), e.join("../../../songs")] {
                if cand.is_dir() {
                    let c = std::fs::canonicalize(&cand).unwrap_or(cand);
                    if !roots.contains(&c) {
                        roots.push(c);
                    }
                }
            }
        }
        let user = data_dir().join("songs");
        let _ = std::fs::create_dir_all(&user);
        let user = std::fs::canonicalize(&user).unwrap_or(user);
        if !roots.contains(&user) {
            roots.push(user.clone());
        }
        // New imports go to ./songs while developing, else the user's data folder
        // (never inside an app bundle).
        let cwd = std::fs::canonicalize("songs").ok().filter(|p| p.is_dir());
        let import_root = cwd.unwrap_or_else(|| user.clone());

        let (req_tx, req_rx) = channel::<ImportReq>();
        let (msg_tx, msg_rx) = channel::<ImportMsg>();
        let worker_tx = msg_tx.clone();
        std::thread::spawn(move || {
            let msg_tx = worker_tx;
            while let Ok(req) = req_rx.recv() {
                let tx = msg_tx.clone();
                let key = req.key.clone();
                let prog = |p: f32, stage: &'static str| {
                    let _ = tx.send(ImportMsg::Progress { key: key.clone(), p, stage });
                };
                let result = import_audio(&req.src, &req.dest_root, req.in_place, &prog);
                let _ = msg_tx.send(ImportMsg::Done { key: req.key, result });
            }
        });

        let mut lib = Library {
            songs: Vec::new(),
            locked: Vec::new(),
            roots,
            import_root,
            jobs: Vec::new(),
            req_tx,
            msg_tx,
            msg_rx,
            user_root: user,
            player_root: {
                let p = data_dir().join("player-songs");
                let _ = std::fs::create_dir_all(&p);
                p
            },
            player_dl: Default::default(),
            player_previews: Default::default(),
            download: Download::new(),
            revision: 0,
            last_imported: None,
        };
        lib.rescan();
        // Song media (audio, covers, lyrics, videos) lives on the website, not in the build:
        // sync it into the user's song folder in the background (TOKI_NO_DOWNLOAD=1 skips it).
        if std::env::var("TOKI_NO_DOWNLOAD").map(|v| v != "0").unwrap_or(false) {
            lib.download.phase = DlPhase::Done;
            lib.download.essentials_done = true;
        } else {
            lib.start_download();
        }
        lib
    }

    /// Re-read every root; queue imports for new audio files.
    ///
    /// Precedence when the same id shows up twice: folders and packages in the dev / bundled
    /// roots (a level being worked on), then downloaded official packages
    /// (`<data>/levels`), then the user's song folder (where older plain downloads of the same
    /// song may still sit), then levels the player handed over (`<data>/levels/imported`), then
    /// player maps.
    pub fn rescan(&mut self) {
        let mut songs = Vec::new();
        let mut locked: Vec<SongEntry> = Vec::new();
        let mut roots: Vec<PathBuf> = self.roots.iter().filter(|r| **r != self.user_root).cloned().collect();
        let levels = crate::level::levels_dir();
        let levels = std::fs::canonicalize(&levels).unwrap_or(levels);
        if !roots.contains(&levels) {
            roots.push(levels.clone());
        }
        if !roots.contains(&self.user_root) {
            roots.push(self.user_root.clone());
        }
        let dev_mode = crate::dev::dev_machine();
        for root in &roots {
            let Ok(rd) = std::fs::read_dir(root) else { continue };
            let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            entries.sort();
            for p in entries {
                let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if name.starts_with('.') {
                    continue;
                }
                if crate::level::is_package_path(&p) {
                    if let Some(e) = SongEntry::load_package(&p) {
                        if (!e.meta.dev_only || dev_mode) && !songs.iter().any(|s: &SongEntry| s.id == e.id) {
                            songs.push(e);
                        }
                    } else if let Some(e) = SongEntry::locked_package(&p) {
                        if !locked.iter().any(|s| s.id == e.id) {
                            locked.push(e);
                        }
                    }
                    continue;
                }
                if *root == levels {
                    continue;
                }
                if p.is_dir() {
                    if p.join("song.json").exists() {
                        if let Some(e) = SongEntry::load(&p) {
                            if e.meta.dev_only && !dev_mode {
                                continue;
                            }
                            if e.audio_path().exists() && !songs.iter().any(|s: &SongEntry| s.id == e.id) {
                                songs.push(e);
                            }
                        }
                    } else if let Some(audio) = find_audio(&p) {
                        self.queue_import(audio, root.clone(), true);
                    }
                } else if is_audio(&p) {
                    self.queue_import(p, root.clone(), false);
                }
            }
        }
        // Levels the player handed over (opened with the game, dropped on the window): player
        // levels. An official level with the same id comes first.
        if let Ok(rd) = std::fs::read_dir(crate::level::imported_dir()) {
            let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            entries.sort();
            for p in entries {
                if p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(true) || !crate::level::is_package_path(&p) {
                    continue;
                }
                if let Some(mut e) = SongEntry::load_package(&p) {
                    e.player = true;
                    if (!e.meta.dev_only || dev_mode) && !songs.iter().any(|s: &SongEntry| s.id == e.id) {
                        songs.push(e);
                    }
                } else if let Some(e) = SongEntry::locked_package(&p) {
                    if !locked.iter().any(|s| s.id == e.id) {
                        locked.push(e);
                    }
                }
            }
        }
        // Downloaded player maps: packages (`<id>.toki`) and complete folders, never imported.
        if let Ok(rd) = std::fs::read_dir(&self.player_root) {
            for p in rd.filter_map(|e| e.ok().map(|e| e.path())) {
                if p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case(toki_level::EXT)).unwrap_or(false) {
                    let id = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    if safe_name(&id) && !self.player_dl.get(&id).map(|d| d.active()).unwrap_or(false) {
                        if let Some(e) = player_entry_at(&p, &id) {
                            if !songs.iter().any(|s: &SongEntry| s.id == e.id) {
                                songs.push(e);
                            }
                        }
                    }
                    continue;
                }
                if p.is_dir() && p.join("song.json").exists() && !self.player_dl.get(&dir_name(&p)).map(|d| d.active()).unwrap_or(false) {
                    if let Some(mut e) = SongEntry::load(&p) {
                        if e.meta.dev_only && !dev_mode {
                            continue;
                        }
                        e.player = true;
                        if !songs.iter().any(|s: &SongEntry| s.id == e.id) {
                            songs.push(e);
                        }
                    }
                }
            }
        }
        songs.sort_by(|a, b| {
            (a.meta.artist.to_lowercase(), a.meta.title.to_lowercase())
                .cmp(&(b.meta.artist.to_lowercase(), b.meta.title.to_lowercase()))
        });
        // A playable copy of the same level wins over one this build can't open.
        locked.retain(|l| !songs.iter().any(|s| s.id == l.id));
        self.songs = songs;
        self.locked = locked;
        self.revision += 1;
    }

    pub fn queue_import(&mut self, src: PathBuf, dest_root: PathBuf, in_place: bool) {
        let key = src.to_string_lossy().to_string();
        if self.jobs.iter().any(|j| j.key == key) {
            return;
        }
        let name = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        self.jobs.push(ImportJob { key: key.clone(), name, progress: 0.0, stage: t!("core.import.queued").into(), error: None, detail: String::new() });
        let _ = self.req_tx.send(ImportReq { key, src, dest_root, in_place });
    }

    /// Copy an external file into the library and import it.
    pub fn import_external(&mut self, src: &Path) -> Result<(), String> {
        let name = src.file_name().ok_or("bad file name")?;
        let dest = self.import_root.join(name);
        if dest != src {
            std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
        }
        self.queue_import(dest, self.import_root.clone(), false);
        Ok(())
    }

    /// Pump import progress; returns true if the song list changed.
    pub fn update(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.msg_rx.try_recv() {
            match msg {
                ImportMsg::Progress { key, p, stage } => {
                    if let Some(j) = self.jobs.iter_mut().find(|j| j.key == key) {
                        j.progress = p;
                        j.stage = stage.to_string();
                    }
                }
                ImportMsg::Done { key, result } => match result {
                    Ok(dir) => {
                        self.jobs.retain(|j| j.key != key);
                        self.last_imported = dir.file_name().map(|s| s.to_string_lossy().to_string());
                        changed = true;
                    }
                    Err(e) => {
                        elog!("[import] {key}: {e}");
                        if let Some(j) = self.jobs.iter_mut().find(|j| j.key == key) {
                            j.error = Some(e);
                            j.stage = t!("core.import.failed").into();
                        }
                    }
                },
                ImportMsg::Dl(st) => {
                    let finished = self.download.active() && !st.active();
                    self.on_download(st);
                    changed |= finished;
                }
                ImportMsg::DlSongReady => changed = true,
                ImportMsg::PlayerPreview { id, result } => {
                    let st = match result.ok().and_then(|p| player_entry_at(&p, &id)) {
                        Some(e) => PlayerPreview::Ready(e),
                        None => PlayerPreview::Failed,
                    };
                    self.player_previews.insert(id, st);
                }
                ImportMsg::Player { id, done, total, result } => {
                    let d = self.player_dl.entry(id.clone()).or_default();
                    d.done = done;
                    d.total = total;
                    if let Some(r) = result {
                        d.finished = true;
                        match r {
                            Ok(()) => {
                                self.player_dl.remove(&id);
                                changed = true;
                            }
                            Err(e) => {
                                elog!("[player maps] {id}: {e}");
                                d.error = Some(e);
                            }
                        }
                    }
                }
            }
        }
        if changed {
            // In-flight and failed jobs stay in `jobs`, so rescan won't queue them twice.
            self.rescan();
        }
        changed
    }

    pub fn busy(&self) -> bool {
        self.jobs.iter().any(|j| j.error.is_none())
    }

    pub fn find(&self, id: &str) -> Option<&SongEntry> {
        self.songs.iter().find(|s| s.id == id)
    }
    pub fn find_mut(&mut self, id: &str) -> Option<&mut SongEntry> {
        self.songs.iter_mut().find(|s| s.id == id)
    }
}

fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

fn find_audio(dir: &Path) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| is_audio(p)).collect();
    v.sort();
    v.into_iter().next()
}

fn split_artist_title(stem: &str) -> (String, String) {
    let clean = stem.replace('_', " ");
    for sep in [" - ", " – ", " — ", "-"] {
        if let Some((a, t)) = clean.split_once(sep) {
            let (a, t) = (a.trim(), t.trim());
            if !a.is_empty() && !t.is_empty() {
                return (a.to_string(), t.to_string());
            }
        }
    }
    (t!("core.song.unknown_artist").to_string(), clean.trim().to_string())
}

/// Clean typical download junk from titles: "[NCS Release]", "(Official ...)" etc.
fn tidy(s: &str) -> String {
    let mut out = s.to_string();
    for pat in ["[NCS Release]", "[NCS10 Release]", "(NCS Release)", "[NCS]", "| NCS", "NCS Release"] {
        out = out.replace(pat, "");
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(|c| c == '-' || c == ' ').to_string()
}

fn pick_preview(a: &Analysis, bpm: f64, offset: f64) -> f64 {
    let bar = 240.0 / bpm.max(30.0);
    let len = 14.0;
    let mut best = (f32::MIN, a.duration * 0.35);
    let mut t = offset;
    while t + len < a.duration - 2.0 {
        if t > 8.0 {
            let pos = (t / a.duration) as f32;
            let pos_pref = 1.0 - ((pos - 0.42).abs() * 1.3).min(1.0);
            let s = a.intensity_mean(t, t + len) + pos_pref * 0.25;
            if s > best.0 {
                best = (s, t);
            }
        }
        t += bar;
    }
    best.1.max(0.0)
}

pub fn fingerprint(a: &Analysis, start: f64, len: f64) -> Vec<u8> {
    use crate::analysis::BANDS;
    let mut acc = [0.0f32; BANDS];
    let mut tmp = [0.0f32; BANDS];
    let n = 64;
    for i in 0..n {
        a.spectrum_at(start + len * i as f64 / n as f64, &mut tmp);
        for b in 0..BANDS {
            acc[b] += tmp[b] / n as f32;
        }
    }
    let mx = acc.iter().cloned().fold(0.01f32, f32::max);
    acc.iter().map(|v| ((v / mx).powf(1.4) * 255.0) as u8).collect()
}

fn import_audio(src: &Path, dest_root: &Path, in_place: bool, prog: &dyn Fn(f32, &'static str)) -> Result<PathBuf, String> {
    prog(0.02, t!("core.import.decoding"));
    let (buf, tags) = decode_file(src)?;
    let analyzing = t!("core.import.analyzing");
    prog(0.1, analyzing);
    let a = analyze(&buf, &|p| prog(0.1 + p * 0.65, analyzing));

    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "song".into());
    let (fa, ft) = split_artist_title(&stem);
    let mut title = tidy(&tags.title.filter(|s| !s.trim().is_empty()).unwrap_or(ft));
    let artist = tidy(&tags.artist.filter(|s| !s.trim().is_empty()).unwrap_or(fa));
    // Tags often repeat the artist inside the title ("Artist - Title").
    if let Some((a, t)) = title.clone().split_once(" - ") {
        let a_l = a.to_lowercase();
        let first = artist.split([',', '&', 'x']).next().unwrap_or("").trim().to_lowercase();
        if !t.trim().is_empty() && (artist.to_lowercase().contains(&a_l) || (!first.is_empty() && a_l.contains(&first))) {
            title = t.trim().to_string();
        }
    }
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("mp3").to_lowercase();

    // Destination folder.
    let dir = if in_place {
        src.parent().ok_or("no parent")?.to_path_buf()
    } else {
        let base = slugify(&format!("{} {}", artist, title));
        let mut d = dest_root.join(&base);
        let mut n = 2;
        while d.exists() {
            d = dest_root.join(format!("{base}-{n}"));
            n += 1;
        }
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        d
    };
    let audio_name = if in_place {
        src.file_name().unwrap().to_string_lossy().to_string()
    } else {
        let name = format!("audio.{ext}");
        let dest = dir.join(&name);
        if std::fs::rename(src, &dest).is_err() {
            std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(src);
        }
        name
    };
    let id = dir.file_name().unwrap().to_string_lossy().to_string();

    let is_ncs = artist.to_lowercase().contains("ncs") || stem.to_lowercase().contains("ncs");
    let meta = SongMeta {
        title: title.clone(),
        artist: artist.clone(),
        audio: audio_name,
        bpm: (a.bpm * 100.0).round() / 100.0,
        offset: (a.offset * 10000.0).round() / 10000.0,
        preview_start: (pick_preview(&a, a.bpm, a.offset) * 1000.0).round() / 1000.0,
        preview_length: 16.0,
        duration: buf.duration(),
        hue: (hash_str(&title) % 1000) as f32 / 1000.0,
        credit: if is_ncs { "Music provided by NoCopyrightSounds".into() } else { String::new() },
        source: String::new(),
        fingerprint: Vec::new(),
        mode: String::new(),
        genre: String::new(),
        moods: Vec::new(),
        rights_confirmed: false,
        loop_start: None,
        dev_only: false,
    };
    let mut meta = meta;
    meta.fingerprint = fingerprint(&a, meta.preview_start, meta.preview_length);

    prog(0.8, t!("core.import.charting"));
    for (i, d) in Difficulty::ALL.iter().enumerate() {
        let path = dir.join(d.file());
        if path.exists() {
            continue;
        }
        let c = generate(&a, meta.bpm, meta.offset, *d, &id);
        c.save(&path)?;
        prog(0.8 + 0.05 * (i + 1) as f32, t!("core.import.charting"));
    }
    let s = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("song.json"), s).map_err(|e| e.to_string())?;
    prog(1.0, t!("core.import.done"));
    Ok(dir)
}

// ====================================================================== async load

pub struct LoadedSong {
    pub id: String,
    pub buffer: Arc<SoundBuffer>,
    pub analysis: Arc<Analysis>,
}

pub struct LoadHandle {
    rx: Receiver<Result<LoadedSong, String>>,
    pub progress: Arc<AtomicU32>,
    pub result: Option<Result<Arc<LoadedSong>, String>>,
}

impl LoadHandle {
    pub fn poll(&mut self) -> Option<&Result<Arc<LoadedSong>, String>> {
        if self.result.is_none() {
            if let Ok(r) = self.rx.try_recv() {
                self.result = Some(r.map(Arc::new));
            }
        }
        self.result.as_ref()
    }
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }
}

pub fn load_async(entry: &SongEntry) -> LoadHandle {
    let (tx, rx) = channel();
    let progress = Arc::new(AtomicU32::new(0f32.to_bits()));
    let p2 = progress.clone();
    let entry = entry.clone();
    let id = entry.id.clone();
    std::thread::spawn(move || {
        let set = |v: f32| p2.store(v.to_bits(), Ordering::Relaxed);
        set(0.05);
        let r = entry.decode_audio().map(|(buf, _)| {
            set(0.45);
            let a = analyze(&buf, &|p| set(0.45 + p * 0.55));
            LoadedSong { id, buffer: Arc::new(buf), analysis: Arc::new(a) }
        });
        set(1.0);
        let _ = tx.send(r);
    });
    LoadHandle { rx, progress, result: None }
}

/// Re-run analysis for an existing song: refresh tempo/offset/preview/fingerprint
/// and regenerate charts that are still auto-generated (hand-made charts are kept).
pub fn reanalyze(entry: &SongEntry) -> Result<SongMeta, String> {
    if entry.protected() {
        return Err(t!("core.song.read_only").into());
    }
    let (buf, _) = decode_file(&entry.audio_path())?;
    let a = analyze(&buf, &|_| {});
    let mut meta = entry.meta.clone();
    meta.bpm = (a.bpm * 100.0).round() / 100.0;
    meta.offset = (a.offset * 10000.0).round() / 10000.0;
    meta.duration = buf.duration();
    meta.preview_start = (pick_preview(&a, a.bpm, a.offset) * 1000.0).round() / 1000.0;
    meta.fingerprint = fingerprint(&a, meta.preview_start, meta.preview_length);
    for d in Difficulty::ALL {
        let path = entry.dir.join(d.file());
        let keep = Chart::load(&path).map(|c| !c.auto).unwrap_or(false);
        if keep {
            continue;
        }
        generate(&a, meta.bpm, meta.offset, d, &entry.id).save(&path)?;
    }
    let s = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    std::fs::write(entry.dir.join("song.json"), s).map_err(|e| e.to_string())?;
    Ok(meta)
}

/// Regenerate auto charts only (keeps tempo, offset and fingerprint). Returns a summary.
pub fn regen_charts(entry: &SongEntry) -> Result<String, String> {
    if entry.protected() {
        return Err(t!("core.song.read_only").into());
    }
    let (buf, _) = decode_file(&entry.audio_path())?;
    let a = analyze(&buf, &|_| {});
    let mut out = Vec::new();
    for d in Difficulty::ALL {
        let path = entry.dir.join(d.file());
        if Chart::load(&path).map(|c| !c.auto).unwrap_or(false) {
            out.push(format!("{}:hand", d.name().to_lowercase()));
            continue;
        }
        let c = generate(&a, entry.meta.bpm, entry.meta.offset, d, &entry.id);
        let count = |k: crate::chart::NoteKind| c.notes.iter().filter(|n| n.kind == k).count();
        out.push(format!(
            "{}:{} (P{} C{} E{})",
            d.name().to_lowercase(),
            c.notes.len(),
            count(crate::chart::NoteKind::Prism),
            count(crate::chart::NoteKind::Comet),
            count(crate::chart::NoteKind::Eclipse)
        ));
        c.save(&path)?;
    }
    Ok(out.join("  "))
}

// ====================================================================== previews

/// A short decoded clip around the song's hook, for instant menu previews.
pub struct Preview {
    pub id: String,
    pub buffer: Arc<SoundBuffer>,
    pub analysis: Arc<Analysis>,
    /// Song time at which `buffer` starts.
    pub start: f64,
    /// `buffer` is the song's prepared loop: it wraps seamlessly as a whole.
    pub seamless: bool,
}

pub fn load_preview_async(entry: &SongEntry) -> Receiver<Result<Preview, String>> {
    let (tx, rx) = channel();
    let entry = entry.clone();
    let id = entry.id.clone();
    let start = entry.meta.preview_start.max(0.0);
    let len = entry.meta.preview_length.clamp(6.0, 24.0) + 1.5;
    let looped = entry.meta.loop_start.filter(|_| entry.has_loop());
    std::thread::spawn(move || {
        let r = match looped {
            Some(ls) => entry.decode_loop().unwrap_or_else(|| Err("no loop".into())).map(|buf| {
                let a = analyze(&buf, &|_| {});
                Preview { id, buffer: Arc::new(buf), analysis: Arc::new(a), start: ls, seamless: true }
            }),
            None => entry.decode_clip(start, len).map(|(buf, actual)| {
                let a = analyze(&buf, &|_| {});
                Preview { id, buffer: Arc::new(buf), analysis: Arc::new(a), start: actual, seamless: false }
            }),
        };
        let _ = tx.send(r);
    });
    rx
}

// ====================================================================== lyrics

/// Parse the song's synced `.lrc` lyrics (`[mm:ss.xx] line`), if it has any.
pub fn load_lyrics(entry: &SongEntry) -> Vec<(f64, String)> {
    let Some(text) = entry.files_with_ext("lrc").first().and_then(|n| entry.read_text(n)) else { return Vec::new() };
    parse_lrc(&text)
}

pub fn parse_lrc(text: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            rest = rest[end + 1..].trim_start();
            if let Some((m, sec)) = tag.split_once(':') {
                if let (Ok(m), Ok(sec)) = (m.trim().parse::<f64>(), sec.trim().parse::<f64>()) {
                    stamps.push(m * 60.0 + sec);
                }
            }
        }
        for t in stamps {
            out.push((t, rest.to_string()));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    out
}

// ---------------------------------------------------------------- song downloads

const DL_KEY: &str = "__song_download__";
/// Where the song files are served (override with TOKI_SONGS_URL). Expects
/// `<base>manifest.json` (written by tools/make_manifest.py) and `<base><id>/<file>`.
const SONGS_URL: &str = "https://tokigame.com/api/downloads/songs/";
/// Played on the boot screen, so it is downloaded first (with the tutorial song).
pub const INTRO_SONG: &str = "tonytonychopper999-feel-the-rush";

#[derive(Clone, Debug, PartialEq)]
pub enum DlPhase {
    /// Fetching the manifest / comparing it with the files on disk.
    Checking,
    Downloading,
    Done,
    Failed(String),
}

/// Live state of the song download (boot screen + the corner card in menus).
#[derive(Clone, Debug)]
pub struct Download {
    pub phase: DlPhase,
    /// Songs that need files this run, and how many of them are finished.
    pub songs_total: usize,
    pub songs_done: usize,
    /// "Artist - Title" of the song being downloaded, and the file.
    pub current: String,
    pub file: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// Bytes per second (smoothed).
    pub speed: f64,
    /// The intro + tutorial songs are on disk (or weren't needed).
    pub essentials_done: bool,
    /// Songs that failed while the rest went through.
    pub failed_songs: usize,
}

impl Download {
    fn new() -> Download {
        Download {
            phase: DlPhase::Checking,
            songs_total: 0,
            songs_done: 0,
            current: String::new(),
            file: String::new(),
            bytes_done: 0,
            bytes_total: 0,
            speed: 0.0,
            essentials_done: false,
            failed_songs: 0,
        }
    }
    pub fn active(&self) -> bool {
        matches!(self.phase, DlPhase::Checking | DlPhase::Downloading)
    }
    pub fn fraction(&self) -> f32 {
        if self.bytes_total == 0 {
            0.0
        } else {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        }
    }
    /// "DOWNLOADING SONGS  3 / 18"
    pub fn headline(&self) -> String {
        match &self.phase {
            DlPhase::Checking => t!("core.dl.checking").into(),
            DlPhase::Downloading => t!("core.dl.downloading", done = (self.songs_done + 1).min(self.songs_total), total = self.songs_total),
            DlPhase::Done => t!("core.dl.done").into(),
            DlPhase::Failed(_) => t!("core.dl.failed").into(),
        }
    }
    /// "42.1 / 238.5 MB  ·  3.2 MB/s  ·  about 1 min left"
    pub fn bytes_line(&self) -> String {
        let mut s = format!("{} / {} MB", fmt_mb(self.bytes_done), fmt_mb(self.bytes_total));
        if self.speed > 1.0 {
            s += &format!("  ·  {} MB/s", fmt_mb(self.speed as u64));
            let left = (self.bytes_total.saturating_sub(self.bytes_done)) as f64 / self.speed;
            if left >= 1.0 {
                let left = if left < 60.0 { t!("core.dl.secs_left", n = format!("{:.0}", left.max(1.0))) } else { t!("core.dl.mins_left", n = format!("{:.0}", (left / 60.0).ceil())) };
                s += &format!("  ·  {left}");
            }
        }
        s
    }
}

pub fn fmt_mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_000_000.0)
}

impl Library {
    /// Start syncing song media from the website (no-op while a sync is running).
    pub fn start_download(&mut self) {
        if self.download.active() && self.jobs.iter().any(|j| j.key == DL_KEY) {
            return;
        }
        self.download = Download::new();
        self.jobs.retain(|j| j.key != DL_KEY);
        self.jobs.push(ImportJob { key: DL_KEY.into(), name: t!("core.dl.job").into(), progress: 0.0, stage: t!("core.dl.checking_short").into(), error: None, detail: String::new() });
        let tx = self.msg_tx.clone();
        let dest = self.user_root.clone();
        let player_root = self.player_root.clone();
        std::thread::spawn(move || {
            let mut st = Download::new();
            let r = sync_songs(&dest, &tx, &mut st);
            st.phase = match r {
                Ok(()) if st.failed_songs > 0 => DlPhase::Failed(tn!("core.dl.failed_songs", st.failed_songs)),
                Ok(()) => DlPhase::Done,
                Err(e) => DlPhase::Failed(e),
            };
            st.essentials_done = true;
            st.speed = 0.0;
            if let DlPhase::Failed(e) = &st.phase {
                elog!("[songs] download failed: {e}");
            }
            let _ = tx.send(ImportMsg::Dl(st));
            sync_player_songs(&player_root, &tx);
        });
    }

    /// While true the boot screen waits: the intro / tutorial songs are still on their way.
    pub fn download_blocking(&self) -> bool {
        self.download.active() && !self.download.essentials_done && !(self.find(INTRO_SONG).is_some() && self.songs.iter().any(|s| s.has_tutorial()))
    }

    fn on_download(&mut self, st: Download) {
        let done = !st.active();
        if done {
            self.jobs.retain(|j| j.key != DL_KEY);
        } else if let Some(j) = self.jobs.iter_mut().find(|j| j.key == DL_KEY) {
            j.progress = st.fraction();
            j.stage = match st.phase {
                DlPhase::Checking => t!("core.dl.checking_short").into(),
                _ => format!("{} / {}", (st.songs_done + 1).min(st.songs_total), st.songs_total),
            };
            j.detail = if st.current.is_empty() { String::new() } else { format!("{}  ·  {} / {} MB", st.current, fmt_mb(st.bytes_done), fmt_mb(st.bytes_total)) };
        }
        self.download = st;
    }
}

fn url_part(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Folder / file names from the manifest must stay inside the song folder.
pub(crate) fn safe_name(s: &str) -> bool {
    !s.is_empty() && !s.contains('/') && !s.contains('\\') && !s.contains("..") && !s.starts_with('.') && !s.contains(':')
}

struct PlanSong {
    id: String,
    files: Vec<(String, u64)>,
    essential: bool,
    /// A level package (`levels` in the manifest): the one file is `<base>levels/<name>`,
    /// stored as `<levels dir>/<id>.toki`.
    level: Option<PlannedLevel>,
}

struct PlannedLevel {
    label: String,
}

/// Which files of the manifest are missing or differ in size, essential songs first and,
/// within a song, metadata before media (so a song folder never holds audio without its
/// song.json, which would make the library import it as a new song).
///
/// Level packages (`levels`, added in 0.3.7; older versions don't read the key) come after
/// the songs. A level this build can open replaces the plain files of the same id, which are
/// then not downloaded at all.
fn plan(man: &serde_json::Value, dest: &Path, levels_dir: &Path, can_open: &dyn Fn(&str) -> bool) -> Vec<PlanSong> {
    let mut levels = Vec::new();
    let mut level_ids = std::collections::HashSet::new();
    for l in man["levels"].as_array().cloned().unwrap_or_default() {
        let (Some(id), Some(file), Some(size), Some(package), Some(kid)) = (l["id"].as_str(), l["file"].as_str(), l["size"].as_u64(), l["package"].as_str(), l["kid"].as_str()) else { continue };
        if !toki_level::valid_id(id) || !safe_name(file) || !file.to_lowercase().ends_with(".toki") || !can_open(kid) || crate::testbuild::excluded(id) {
            continue;
        }
        level_ids.insert(id.to_string());
        let local = levels_dir.join(format!("{id}.toki"));
        let have = std::fs::metadata(&local).map(|m| m.len()).ok() == Some(size) && crate::level::package_id(&local).as_deref() == Some(package);
        if have {
            continue;
        }
        let label = match (l["artist"].as_str(), l["title"].as_str()) {
            (Some(a), Some(t)) => format!("{a} - {t}"),
            _ => id.to_string(),
        };
        levels.push(PlanSong { id: id.to_string(), files: vec![(file.to_string(), size)], essential: false, level: Some(PlannedLevel { label }) });
    }
    let mut out = Vec::new();
    for song in man["songs"].as_array().cloned().unwrap_or_default() {
        let Some(id) = song["id"].as_str().filter(|id| safe_name(id)) else { continue };
        if level_ids.contains(id) || crate::testbuild::excluded(id) {
            continue;
        }
        let mut files = Vec::new();
        let mut tutorial = false;
        for f in song["files"].as_array().cloned().unwrap_or_default() {
            let (Some(name), Some(size)) = (f["name"].as_str(), f["size"].as_u64()) else { continue };
            if !safe_name(name) {
                continue;
            }
            tutorial |= name == "tutorial.json";
            let have = std::fs::metadata(dest.join(id).join(name)).map(|m| m.len()).ok();
            if have != Some(size) {
                files.push((name.to_string(), size));
            }
        }
        if files.is_empty() {
            continue;
        }
        let rank = |n: &str| if n == "song.json" { 0 } else if n.ends_with(".json") { 1 } else { 2 };
        files.sort_by(|a, b| (rank(&a.0), a.1).cmp(&(rank(&b.0), b.1)));
        out.push(PlanSong { id: id.to_string(), files, essential: tutorial || id == INTRO_SONG, level: None });
    }
    // Stable: manifest order otherwise.
    out.sort_by_key(|s| !s.essential);
    out.extend(levels);
    out
}

fn song_label(dir: &Path, id: &str) -> String {
    std::fs::read_to_string(dir.join("song.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<SongMeta>(&s).ok())
        .map(|m| format!("{} - {}", m.artist, m.title))
        .unwrap_or_else(|| id.to_string())
}

enum FetchErr {
    /// Couldn't talk to the server (worth retrying; if it persists the whole sync stops).
    Net(String),
    /// The server answered with an error for this file / the file can't be written.
    File(String),
}

fn dl_agent() -> ureq::Agent {
    use std::time::Duration;
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        // A stalled connection errors out (and resumes) instead of hanging forever.
        .timeout_per_read(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(crate::online::api::user_agent())
        .tls_config(crate::online::api::tls())
        .build()
        .into()
}

/// Download `url` into `part`, resuming a previous partial download. `on` gets the number
/// of bytes of the file on disk so far.
fn fetch(agent: &ureq::Agent, url: &str, part: &Path, size: u64, on: &mut dyn FnMut(u64)) -> Result<(), FetchErr> {
    use std::io::{Read, Write};
    let mut have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if have >= size {
        let _ = std::fs::remove_file(part);
        have = 0;
    }
    let mut req = agent.get(url);
    if have > 0 {
        req = req.header("Range", format!("bytes={have}-"));
    }
    let mut resp = req.call().map_err(|e| FetchErr::Net(e.to_string()))?;
    let status = resp.status().as_u16();
    let io = |e: std::io::Error| FetchErr::File(e.to_string());
    let mut file = match status {
        206 if have > 0 => std::fs::OpenOptions::new().append(true).open(part).map_err(io)?,
        200 => {
            have = 0;
            std::fs::File::create(part).map_err(io)?
        }
        416 => {
            let _ = std::fs::remove_file(part);
            return Err(FetchErr::Net("range not satisfiable, restarting".into()));
        }
        s if s >= 500 => return Err(FetchErr::Net(format!("server error {s}"))),
        s => return Err(FetchErr::File(format!("HTTP {s}"))),
    };
    let mut pos = have;
    on(pos);
    let mut reader = resp.body_mut().as_reader();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| FetchErr::Net(e.to_string()))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(io)?;
        pos += n as u64;
        on(pos);
        if pos > size {
            break;
        }
    }
    file.flush().map_err(io)?;
    drop(file);
    if pos != size {
        if pos > size {
            let _ = std::fs::remove_file(part);
        }
        return Err(FetchErr::Net(format!("got {pos} of {size} bytes")));
    }
    Ok(())
}

/// Download every song file the manifest lists that is missing locally or has a different
/// size into `dest`, reporting progress on `tx`.
fn sync_songs(dest: &Path, tx: &Sender<ImportMsg>, st: &mut Download) -> Result<(), String> {
    use std::time::{Duration, Instant};
    let base = std::env::var("TOKI_SONGS_URL").unwrap_or_else(|_| SONGS_URL.into());
    let base = if base.ends_with('/') { base } else { format!("{base}/") };
    let agent = dl_agent();
    let _ = tx.send(ImportMsg::Dl(st.clone()));

    let man_url = format!("{base}manifest.json");
    let mut resp = agent.get(&man_url).call().map_err(|e| t!("core.dl.unreachable", error = e))?;
    if resp.status().as_u16() != 200 {
        return Err(t!("core.dl.server_status", status = resp.status().as_u16()));
    }
    let text = resp.body_mut().with_config().limit(16 << 20).read_to_string().map_err(|e| format!("manifest: {e}"))?;
    let man: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("manifest: {e}"))?;
    let levels_dir = crate::level::levels_dir();
    let todo = plan(&man, dest, &levels_dir, &crate::level::can_open);

    st.songs_total = todo.len();
    st.bytes_total = todo.iter().flat_map(|s| s.files.iter().map(|f| f.1)).sum();
    st.essential_check(&todo, 0);
    if todo.is_empty() {
        return Ok(());
    }
    elog!("[songs] downloading {} songs ({} MB) into {}", todo.len(), fmt_mb(st.bytes_total), dest.display());
    st.phase = DlPhase::Downloading;
    let _ = tx.send(ImportMsg::Dl(st.clone()));

    let mut base_bytes = 0u64;
    let mut last_send = Instant::now() - Duration::from_secs(1);
    let mut speed_t = Instant::now();
    let mut speed_bytes = 0u64;
    for (si, song) in todo.iter().enumerate() {
        let dir = if song.level.is_some() { levels_dir.clone() } else { dest.join(&song.id) };
        std::fs::create_dir_all(&dir).map_err(|e| t!("core.dl.cant_write", path = dir.display(), error = e))?;
        st.current = match &song.level {
            Some(l) => l.label.clone(),
            None => song_label(&dir, &song.id),
        };
        let mut song_ok = true;
        for (name, size) in &song.files {
            st.file = name.clone();
            let (part, url, target) = match &song.level {
                Some(_) => (dir.join(format!("{}.toki.part", song.id)), format!("{base}levels/{}", url_part(name)), dir.join(format!("{}.toki", song.id))),
                None => (dir.join(format!("{name}.part")), format!("{base}{}/{}", url_part(&song.id), url_part(name)), dir.join(name)),
            };
            let mut attempt = 0;
            let result = loop {
                attempt += 1;
                let mut on = |pos: u64| {
                    st.bytes_done = base_bytes + pos;
                    let now = Instant::now();
                    let dt = now.duration_since(speed_t).as_secs_f64();
                    if dt >= 0.5 {
                        let inst = st.bytes_done.saturating_sub(speed_bytes) as f64 / dt;
                        st.speed = if st.speed <= 0.0 { inst } else { st.speed * 0.6 + inst * 0.4 };
                        speed_t = now;
                        speed_bytes = st.bytes_done;
                    }
                    if now.duration_since(last_send) >= Duration::from_millis(100) {
                        last_send = now;
                        let _ = tx.send(ImportMsg::Dl(st.clone()));
                    }
                };
                match fetch(&agent, &url, &part, *size, &mut on) {
                    Ok(()) => break Ok(()),
                    Err(FetchErr::Net(e)) if attempt < 4 => {
                        elog!("[songs] {}/{name}: {e} (retrying)", song.id);
                        std::thread::sleep(Duration::from_secs(1 << (attempt - 1)));
                    }
                    Err(e) => break Err(e),
                }
            };
            match result {
                Ok(()) => {
                    std::fs::rename(&part, &target).map_err(|e| t!("core.dl.cant_write", path = name, error = e))?;
                    base_bytes += size;
                    st.bytes_done = base_bytes;
                    if name == "song.json" {
                        st.current = song_label(&dir, &song.id);
                    }
                }
                Err(FetchErr::Net(e)) => return Err(t!("core.dl.interrupted", error = e)),
                Err(FetchErr::File(e)) => {
                    elog!("[songs] {}/{name}: {e}, skipping this song", song.id);
                    song_ok = false;
                    break;
                }
            }
        }
        if song_ok {
            st.songs_done += 1;
        } else {
            st.failed_songs += 1;
            // Keep the byte count honest for the rest of the run.
            base_bytes = st.bytes_done;
            st.bytes_total = st.bytes_total.max(base_bytes);
        }
        st.essential_check(&todo, si + 1);
        let _ = tx.send(ImportMsg::Dl(st.clone()));
        let _ = tx.send(ImportMsg::DlSongReady);
    }
    st.current.clear();
    st.file.clear();
    Ok(())
}

impl Download {
    /// Essential songs come first in the plan: once `done` songs are through, are they all?
    fn essential_check(&mut self, todo: &[PlanSong], done: usize) {
        self.essentials_done = todo.iter().skip(done).all(|s| !s.essential);
    }
}

#[cfg(test)]
mod download_tests {
    use super::*;

    #[test]
    fn plan_orders_essentials_and_metadata_first() {
        let dir = std::env::temp_dir().join(format!("toki-plan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("have-all")).unwrap();
        std::fs::write(dir.join("have-all/song.json"), "12345").unwrap();
        let man = serde_json::json!({"songs": [
            {"id": "a-song", "files": [{"name": "audio.mp3", "size": 100}, {"name": "song.json", "size": 5}, {"name": "cover.png", "size": 50}, {"name": "easy.json", "size": 9}]},
            {"id": "have-all", "files": [{"name": "song.json", "size": 5}]},
            {"id": "the-tutorial", "files": [{"name": "audio.mp3", "size": 10}, {"name": "tutorial.json", "size": 3}]},
            {"id": INTRO_SONG, "files": [{"name": "audio.mp3", "size": 10}]},
            {"id": "../evil", "files": [{"name": "x", "size": 1}]},
            {"id": "sneaky", "files": [{"name": "../../x", "size": 1}, {"name": ".hidden", "size": 1}]}
        ]});
        let p = plan(&man, &dir, &dir.join("levels"), &|_| true);
        let ids: Vec<&str> = p.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["the-tutorial", INTRO_SONG, "a-song"]);
        let names: Vec<&str> = p[2].files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, vec!["song.json", "easy.json", "cover.png", "audio.mp3"]);
        assert_eq!(p[0].files[0].0, "tutorial.json");
        let mut d = Download::new();
        d.essential_check(&p, 0);
        assert!(!d.essentials_done);
        d.essential_check(&p, 2);
        assert!(d.essentials_done);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn levels_replace_plain_songs_and_skip_what_this_build_cant_open() {
        let dir = std::env::temp_dir().join(format!("toki-plan-levels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("levels")).unwrap();
        let man = serde_json::json!({
            "songs": [
                {"id": "packed", "files": [{"name": "audio.mp3", "size": 100}, {"name": "song.json", "size": 5}]},
                {"id": "plain", "files": [{"name": "song.json", "size": 5}]}
            ],
            "levels": [
                {"id": "packed", "file": "packed.toki", "size": 900, "package": "00112233445566778899aabbccddeeff", "kid": "k1", "title": "Packed", "artist": "Someone"},
                {"id": "newer-key", "file": "newer-key.toki", "size": 900, "package": "00112233445566778899aabbccddeeff", "kid": "k9"},
                {"id": "../evil", "file": "x.toki", "size": 1, "package": "00112233445566778899aabbccddeeff", "kid": "k1"},
                {"id": "not-a-level", "file": "audio.mp3", "size": 1, "package": "00112233445566778899aabbccddeeff", "kid": "k1"},
                {"id": "missing-fields", "file": "m.toki"}
            ]
        });
        let p = plan(&man, &dir, &dir.join("levels"), &|kid| kid == "k1");
        let ids: Vec<(&str, bool)> = p.iter().map(|s| (s.id.as_str(), s.level.is_some())).collect();
        // "packed" comes as a level only (its mp3 is never fetched); "newer-key" is skipped.
        assert_eq!(ids, vec![("plain", false), ("packed", true)]);
        assert_eq!(p[1].files, vec![("packed.toki".to_string(), 900)]);
        assert_eq!(p[1].level.as_ref().unwrap().label, "Someone - Packed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn url_parts_are_escaped() {
        assert_eq!(url_part("Nxdia - She Likes a Boy.lrc"), "Nxdia%20-%20She%20Likes%20a%20Boy.lrc");
        assert_eq!(url_part("a-b_c.d~e"), "a-b_c.d~e");
    }
}

// ---------------------------------------------------------------- player maps

/// Where player maps are listed / served (override with TOKI_PLAYER_SONGS_URL).
const PLAYER_SONGS_PATH: &str = "/api/downloads/player-songs/";

fn player_base() -> String {
    std::env::var("TOKI_PLAYER_SONGS_URL").unwrap_or_else(|_| format!("{}{PLAYER_SONGS_PATH}", crate::online::api::base_url()))
}

fn dir_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

#[derive(Clone, Debug, Default)]
pub struct PlayerDl {
    pub done: u64,
    pub total: u64,
    pub finished: bool,
    pub error: Option<String>,
}

impl PlayerDl {
    pub fn active(&self) -> bool {
        !self.finished
    }
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

impl Library {
    pub fn is_downloading_player(&self, id: &str) -> bool {
        self.player_dl.get(id).map(|d| d.active()).unwrap_or(false)
    }

    /// Download one player map (files from the catalog entry, or the player manifest).
    /// A player song's preview: its song.json and audio into the preview cache (once), so song
    /// select can play it before the whole song is downloaded.
    pub fn fetch_player_preview(&mut self, song: &crate::online::types::RemoteSong) {
        let id = song.id.clone();
        if !safe_name(&id) || self.player_previews.contains_key(&id) {
            return;
        }
        let Some(dl) = song.download.as_ref() else {
            self.player_previews.insert(id, PlayerPreview::Failed);
            return;
        };
        let base = Some(dl.base.clone()).filter(|b| !b.is_empty()).map(|b| crate::online::api::absolute(&b)).unwrap_or_else(|| format!("{}{}/", player_base(), url_part(&id)));
        let base = if base.ends_with('/') { base } else { format!("{base}/") };
        // A packaged song: its audio is inside the encrypted package, so the preview is the
        // whole package (PLAY then just copies it over).
        if let Some(pkg) = dl.package.clone().filter(|p| !p.is_empty()) {
            if !package_name_ok(&pkg) {
                self.player_previews.insert(id, PlayerPreview::Failed);
                return;
            }
            let target = preview_root().join(&pkg);
            if let Some(e) = target.is_file().then(|| player_entry_at(&target, &id)).flatten() {
                self.player_previews.insert(id, PlayerPreview::Ready(e));
                return;
            }
            let size = dl.files.iter().find(|f| f.name == pkg).map(|f| f.size).unwrap_or(0);
            self.player_previews.insert(id.clone(), PlayerPreview::Loading);
            let tx = self.msg_tx.clone();
            std::thread::spawn(move || {
                let r = (|| -> Result<PathBuf, String> {
                    std::fs::create_dir_all(preview_root()).map_err(|e| e.to_string())?;
                    let part = preview_root().join(format!("{pkg}.part"));
                    fetch(&dl_agent(), &format!("{base}{}", url_part(&pkg)), &part, size, &mut |_| {}).map_err(|e| match e {
                        FetchErr::Net(e) | FetchErr::File(e) => format!("{pkg}: {e}"),
                    })?;
                    std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
                    Ok(target)
                })();
                if let Err(e) = &r {
                    elog!("[player preview] {id}: {e}");
                }
                let _ = tx.send(ImportMsg::PlayerPreview { id, result: r });
            });
            return;
        }
        let dest = preview_root().join(&id);
        if let Some(e) = player_entry_at(&dest, &id) {
            self.player_previews.insert(id, PlayerPreview::Ready(e));
            return;
        }
        // song.json, and the audio (the biggest file that isn't JSON or an image).
        let mut want: Vec<(String, u64)> = dl.files.iter().filter(|f| f.name == "song.json").map(|f| (f.name.clone(), f.size)).collect();
        let audio = dl.files.iter().filter(|f| safe_name(&f.name)).filter(|f| [".mp3", ".ogg", ".wav", ".flac", ".m4a"].iter().any(|x| f.name.to_lowercase().ends_with(x))).max_by_key(|f| f.size);
        if let Some(a) = audio {
            want.push((a.name.clone(), a.size));
        }
        if want.len() < 2 {
            self.player_previews.insert(id, PlayerPreview::Failed);
            return;
        }
        self.player_previews.insert(id.clone(), PlayerPreview::Loading);
        let tx = self.msg_tx.clone();
        std::thread::spawn(move || {
            let r = (|| -> Result<PathBuf, String> {
                std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                let agent = dl_agent();
                for (name, size) in &want {
                    if std::fs::metadata(dest.join(name)).map(|m| m.len()).ok() == Some(*size) {
                        continue;
                    }
                    let part = dest.join(format!("{name}.part"));
                    let url = format!("{base}{}", url_part(name));
                    fetch(&agent, &url, &part, *size, &mut |_| {}).map_err(|e| match e {
                        FetchErr::Net(e) | FetchErr::File(e) => format!("{name}: {e}"),
                    })?;
                    std::fs::rename(&part, dest.join(name)).map_err(|e| e.to_string())?;
                }
                Ok(dest)
            })();
            if let Err(e) = &r {
                elog!("[player preview] {id}: {e}");
            }
            let _ = tx.send(ImportMsg::PlayerPreview { id, result: r });
        });
    }

    /// The preview entry of a player song, once it's in the cache.
    pub fn player_preview(&self, id: &str) -> Option<&SongEntry> {
        match self.player_previews.get(id) {
            Some(PlayerPreview::Ready(e)) => Some(e),
            _ => None,
        }
    }

    /// A packaged player song: `<player songs>/<id>.toki` from the preview cache if it's there,
    /// else from `download.base + package`. A plain folder of an older version goes once it's in.
    fn download_player_package(&mut self, song: &crate::online::types::RemoteSong, pkg: &str) {
        let id = song.id.clone();
        let tx = self.msg_tx.clone();
        if !package_name_ok(pkg) {
            let _ = tx.send(ImportMsg::Player { id, done: 0, total: 0, result: Some(Err("this song's package has an unexpected name".into())) });
            return;
        }
        let dl = song.download.clone().unwrap_or_default();
        let size = dl.files.iter().find(|f| f.name == pkg).map(|f| f.size).unwrap_or(0);
        let base = Some(dl.base.clone()).filter(|b| !b.is_empty()).map(|b| crate::online::api::absolute(&b)).unwrap_or_else(|| format!("{}{}/", player_base(), url_part(&id)));
        let base = if base.ends_with('/') { base } else { format!("{base}/") };
        let root = self.player_root.clone();
        let pkg = pkg.to_string();
        std::thread::spawn(move || {
            let send = |done: u64, total: u64, result: Option<Result<(), String>>| {
                let _ = tx.send(ImportMsg::Player { id: id.clone(), done, total, result });
            };
            let dest = root.join(format!("{id}.toki"));
            let part = root.join(format!("{id}.toki.part"));
            let r = (|| -> Result<(), String> {
                std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                let cached = preview_root().join(&pkg);
                if cached.is_file() && (size == 0 || std::fs::metadata(&cached).map(|m| m.len()).ok() == Some(size)) {
                    std::fs::copy(&cached, &part).map_err(|e| e.to_string())?;
                } else {
                    let mut last = std::time::Instant::now();
                    let url = format!("{base}{}", url_part(&pkg));
                    let mut attempt = 0;
                    loop {
                        attempt += 1;
                        let mut on = |pos: u64| {
                            if last.elapsed().as_millis() >= 100 {
                                last = std::time::Instant::now();
                                send(pos, size, None);
                            }
                        };
                        match fetch(&dl_agent(), &url, &part, size, &mut on) {
                            Ok(()) => break,
                            Err(FetchErr::Net(e)) if attempt < 4 => {
                                elog!("[player maps] {pkg}: {e} (retrying)");
                                std::thread::sleep(std::time::Duration::from_secs(1 << (attempt - 1)));
                            }
                            Err(FetchErr::Net(e)) | Err(FetchErr::File(e)) => return Err(format!("{pkg}: {e}")),
                        }
                    }
                }
                std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
                // It must open here (a key this build lacks, a damaged file): else say so now.
                if SongEntry::load_package(&dest).is_none() {
                    let _ = std::fs::remove_file(&dest);
                    return Err("this song's package can't be opened by this version of Euphonia".into());
                }
                let old = root.join(&id);
                if old.is_dir() {
                    let _ = std::fs::remove_dir_all(&old);
                }
                Ok(())
            })();
            let _ = std::fs::remove_file(&part);
            send(size, size, None);
            send(0, 0, Some(r));
        });
    }

    pub fn download_player_song(&mut self, song: &crate::online::types::RemoteSong) {
        let id = song.id.clone();
        if !safe_name(&id) || self.is_downloading_player(&id) {
            return;
        }
        self.player_dl.insert(id.clone(), PlayerDl::default());
        if let Some(pkg) = song.download.as_ref().and_then(|d| d.package.clone()).filter(|p| !p.is_empty()) {
            self.download_player_package(song, &pkg);
            return;
        }
        // What the preview already fetched doesn't come down twice.
        let cached = preview_root().join(&id);
        if cached.is_dir() {
            let dest = self.player_root.join(&id);
            let _ = std::fs::create_dir_all(&dest);
            if let Ok(rd) = std::fs::read_dir(&cached) {
                for f in rd.flatten().filter(|f| !f.file_name().to_string_lossy().ends_with(".part")) {
                    let _ = std::fs::copy(f.path(), dest.join(f.file_name()));
                }
            }
        }
        let files: Vec<(String, u64)> = song.download.as_ref().map(|d| d.files.iter().map(|f| (f.name.clone(), f.size)).collect()).unwrap_or_default();
        let base = song
            .download
            .as_ref()
            .map(|d| d.base.clone())
            .filter(|b| !b.is_empty())
            .map(|b| crate::online::api::absolute(&b))
            .unwrap_or_else(|| format!("{}{}/", player_base(), url_part(&id)));
        let base = if base.ends_with('/') { base } else { format!("{base}/") };
        let dest = self.player_root.join(&id);
        let tx = self.msg_tx.clone();
        std::thread::spawn(move || {
            let send = |done: u64, total: u64, result: Option<Result<(), String>>| {
                let _ = tx.send(ImportMsg::Player { id: id.clone(), done, total, result });
            };
            let r = (|| -> Result<(), String> {
                let agent = dl_agent();
                let mut files = files;
                if files.is_empty() {
                    let man = fetch_manifest(&agent, &format!("{}manifest.json", player_base()))?;
                    files = man["songs"]
                        .as_array()
                        .and_then(|a| a.iter().find(|s| s["id"].as_str() == Some(id.as_str())))
                        .and_then(|s| s["files"].as_array())
                        .map(|a| a.iter().filter_map(|f| Some((f["name"].as_str()?.to_string(), f["size"].as_u64()?))).collect())
                        .unwrap_or_default();
                    if files.is_empty() {
                        return Err("this map isn't available for download".into());
                    }
                }
                files.retain(|f| safe_name(&f.0));
                let rank = |n: &str| if n == "song.json" { 0 } else if n.ends_with(".json") { 1 } else { 2 };
                files.sort_by(|a, b| (rank(&a.0), a.1).cmp(&(rank(&b.0), b.1)));
                let total: u64 = files.iter().map(|f| f.1).sum();
                std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                let mut base_bytes = 0u64;
                let mut last = std::time::Instant::now();
                for (name, size) in &files {
                    if std::fs::metadata(dest.join(name)).map(|m| m.len()).ok() == Some(*size) {
                        base_bytes += size;
                        continue;
                    }
                    let part = dest.join(format!("{name}.part"));
                    let url = format!("{base}{}", url_part(name));
                    let mut attempt = 0;
                    loop {
                        attempt += 1;
                        let mut on = |pos: u64| {
                            if last.elapsed().as_millis() >= 100 {
                                last = std::time::Instant::now();
                                send(base_bytes + pos, total, None);
                            }
                        };
                        match fetch(&agent, &url, &part, *size, &mut on) {
                            Ok(()) => break,
                            Err(FetchErr::Net(e)) if attempt < 4 => {
                                elog!("[player maps] {name}: {e} (retrying)");
                                std::thread::sleep(std::time::Duration::from_secs(1 << (attempt - 1)));
                            }
                            Err(FetchErr::Net(e)) | Err(FetchErr::File(e)) => return Err(format!("{name}: {e}")),
                        }
                    }
                    std::fs::rename(&part, dest.join(name)).map_err(|e| e.to_string())?;
                    base_bytes += size;
                }
                send(total, total, None);
                Ok(())
            })();
            if r.is_err() {
                // A half map would show up broken: remove it (finished files are cheap to refetch).
                let _ = std::fs::remove_dir_all(&dest);
            }
            send(0, 0, Some(r));
        });
    }

}

fn fetch_manifest(agent: &ureq::Agent, url: &str) -> Result<serde_json::Value, String> {
    let mut resp = agent.get(url).call().map_err(|e| t!("core.dl.unreachable", error = e))?;
    if resp.status().as_u16() != 200 {
        return Err(t!("core.dl.server_status", status = resp.status().as_u16()));
    }
    let text = resp.body_mut().with_config().limit(32 << 20).read_to_string().map_err(|e| format!("manifest: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("manifest: {e}"))
}

/// Startup housekeeping for downloaded player maps: delete local copies that vanished from the
/// player manifest, update files that changed. Errors are ignored (offline = keep everything).
fn sync_player_songs(root: &Path, tx: &Sender<ImportMsg>) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    // Local songs: folders (plain) and `<id>.toki` files (packaged), by id.
    let mut folders: Vec<String> = Vec::new();
    let mut packages: Vec<String> = Vec::new();
    for p in rd.filter_map(|e| e.ok()).map(|e| e.path()) {
        if p.is_dir() {
            folders.push(dir_name(&p));
        } else if p.extension().map(|x| x.eq_ignore_ascii_case(toki_level::EXT)).unwrap_or(false) {
            packages.push(p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        }
    }
    folders.retain(|n| safe_name(n));
    packages.retain(|n| safe_name(n));
    if folders.is_empty() && packages.is_empty() {
        return;
    }
    let agent = dl_agent();
    let Ok(man) = fetch_manifest(&agent, &format!("{}manifest.json", player_base())) else { return };
    let Some(listed) = man["songs"].as_array() else { return };
    let ids: std::collections::HashSet<&str> = listed.iter().filter_map(|s| s["id"].as_str()).collect();
    let mut changed = false;
    // An empty manifest is more likely a server hiccup than every map being deleted.
    if !ids.is_empty() {
        for id in folders.iter().chain(packages.iter()) {
            if !ids.contains(id.as_str()) {
                elog!("[player maps] {id} was removed from tokigame.com, deleting the local copy");
                let _ = std::fs::remove_dir_all(root.join(id));
                let _ = std::fs::remove_file(root.join(format!("{id}.toki")));
                changed = true;
            }
        }
    }
    let base = player_base();
    // Packaged songs: a new version is a new package (a new file name): fetch it when the local
    // copy is a different build, or still the old plain folder.
    let mut plain: Vec<serde_json::Value> = Vec::new();
    for s in listed {
        let Some(id) = s["id"].as_str().filter(|i| safe_name(i)) else { continue };
        let have_pkg = packages.iter().any(|p| p == id);
        let have_dir = folders.iter().any(|f| f == id);
        if !have_pkg && !have_dir {
            continue;
        }
        match s["package"].as_str().filter(|p| package_name_ok(p)) {
            Some(pkg) => {
                let dest = root.join(format!("{id}.toki"));
                if have_pkg && package_matches(&dest, pkg) {
                    continue;
                }
                let size = s["files"].as_array().and_then(|a| a.iter().find(|f| f["name"].as_str() == Some(pkg))).and_then(|f| f["size"].as_u64()).unwrap_or(0);
                let part = root.join(format!("{id}.toki.part"));
                let url = format!("{base}{}/{}", url_part(id), url_part(pkg));
                if fetch(&agent, &url, &part, size, &mut |_| {}).is_ok() && std::fs::rename(&part, &dest).is_ok() {
                    if have_dir {
                        let _ = std::fs::remove_dir_all(root.join(id));
                    }
                    changed = true;
                } else {
                    let _ = std::fs::remove_file(&part);
                }
            }
            None if have_dir => plain.push(s.clone()),
            None => {}
        }
    }
    // Plain folders: files the author updated since we downloaded them.
    let todo = plan(&serde_json::json!({ "songs": plain }), root, root, &|_| false);
    for song in &todo {
        let dir = root.join(&song.id);
        for (name, size) in &song.files {
            let part = dir.join(format!("{name}.part"));
            let url = format!("{base}{}/{}", url_part(&song.id), url_part(name));
            if fetch(&agent, &url, &part, *size, &mut |_| {}).is_ok() && std::fs::rename(&part, dir.join(name)).is_ok() {
                changed = true;
            }
        }
    }
    if changed {
        let _ = tx.send(ImportMsg::DlSongReady);
    }
}

#[cfg(test)]
mod package_names {
    #[test]
    fn tags() {
        assert_eq!(super::package_tag("my-song.0a1b2c3d.toki").as_deref(), Some("0a1b2c3d"));
        assert_eq!(super::package_tag("my.song.v2.DEADBEEF.toki").as_deref(), Some("deadbeef"));
        assert_eq!(super::package_tag("my-song.toki"), None);
        assert!(super::package_name_ok("a.0a1b2c3d.toki"));
        assert!(!super::package_name_ok("../a.toki"));
        assert!(!super::package_name_ok("a.mp3"));
    }
}

#[cfg(test)]
mod load_timing {
    /// How long PLAY waits on a song: decode + beat analysis (run with --ignored --nocapture).
    #[test]
    #[ignore]
    fn time_load() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("songs/south-arcade-splitscreen");
        let e = super::SongEntry::load(&dir).expect("song");
        let t0 = std::time::Instant::now();
        let (buf, _) = e.decode_audio().expect("decode");
        let t1 = std::time::Instant::now();
        let _a = crate::analysis::analyze(&buf, &|_| {});
        let t2 = std::time::Instant::now();
        println!("decode {:?}  analyze {:?}", t1 - t0, t2 - t1);
    }
}
