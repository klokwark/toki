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
}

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
    pub charts: [Option<ChartInfo>; 4],
    /// Chart designer credits (hand-made charts).
    pub authors: [Option<String>; 4],
}

impl SongEntry {
    pub fn audio_path(&self) -> PathBuf {
        self.dir.join(&self.meta.audio)
    }
    pub fn chart_path(&self, d: Difficulty) -> PathBuf {
        self.dir.join(d.file())
    }
    pub fn accent(&self) -> Color {
        hsv(self.meta.hue, 0.72, 1.0)
    }
    pub fn accent2(&self) -> Color {
        hsv(self.meta.hue + 0.12, 0.8, 1.0)
    }
    pub fn load_chart(&self, d: Difficulty) -> Option<Chart> {
        Chart::load(&self.chart_path(d))
    }
    pub fn save_meta(&self) -> Result<(), String> {
        let s = serde_json::to_string_pretty(&self.meta).map_err(|e| e.to_string())?;
        std::fs::write(self.dir.join("song.json"), s).map_err(|e| e.to_string())
    }
    pub fn refresh_charts(&mut self) {
        for d in Difficulty::ALL {
            let c = self.load_chart(d);
            self.authors[d.index()] = c.as_ref().filter(|c| !c.author.is_empty()).map(|c| c.author.clone());
            self.charts[d.index()] = c.map(|c| ChartInfo {
                level: c.level,
                notes: c.notes.len(),
                fingerprint: c.fingerprint(),
            });
        }
    }
    pub fn has_tutorial(&self) -> bool {
        self.dir.join("tutorial.json").exists()
    }
    pub fn load(dir: &Path) -> Option<SongEntry> {
        let s = std::fs::read_to_string(dir.join("song.json")).ok()?;
        let meta: SongMeta = serde_json::from_str(&s).ok()?;
        let id = dir.file_name()?.to_string_lossy().to_string();
        let mut e = SongEntry { id, dir: dir.to_path_buf(), meta, charts: [None; 4], authors: Default::default() };
        if !e.audio_path().exists() {
            return None;
        }
        e.refresh_charts();
        Some(e)
    }
}

// ====================================================================== import

#[derive(Clone)]
pub struct ImportJob {
    pub key: String,
    pub name: String,
    pub progress: f32,
    pub stage: String,
    pub error: Option<String>,
}

enum ImportMsg {
    Progress { key: String, p: f32, stage: &'static str },
    Done { key: String, result: Result<PathBuf, String> },
}

struct ImportReq {
    key: String,
    src: PathBuf,
    dest_root: PathBuf,
    in_place: bool,
}

pub struct Library {
    pub songs: Vec<SongEntry>,
    pub roots: Vec<PathBuf>,
    pub import_root: PathBuf,
    pub jobs: Vec<ImportJob>,
    req_tx: Sender<ImportReq>,
    msg_rx: Receiver<ImportMsg>,
    /// Bumped whenever the song list changes.
    pub revision: u64,
    pub last_imported: Option<String>,
}

pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let d = base.join("Toki");
    // One-time migration from the working title.
    let old = base.join("Backbeat");
    if !d.exists() && old.exists() {
        let _ = std::fs::rename(&old, &d);
    }
    let _ = std::fs::create_dir_all(&d);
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
        let dl_tx = msg_tx.clone();
        std::thread::spawn(move || {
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
            roots,
            import_root,
            jobs: Vec::new(),
            req_tx,
            msg_rx,
            revision: 0,
            last_imported: None,
        };
        lib.rescan();
        // Song media (audio, covers, lyrics, videos) lives on the website, not in the build:
        // sync it into the user's song folder in the background.
        lib.jobs.push(ImportJob { key: DL_KEY.into(), name: "Song library".into(), progress: 0.0, stage: "CHECKING".into(), error: None });
        let tx = dl_tx;
        let dest = user;
        std::thread::spawn(move || {
            let prog = |p: f32, stage: &'static str| {
                let _ = tx.send(ImportMsg::Progress { key: DL_KEY.into(), p, stage });
            };
            let result = sync_songs(&dest, &prog).map(|_| dest.clone());
            let _ = tx.send(ImportMsg::Done { key: DL_KEY.into(), result });
        });
        lib
    }

    /// Re-read every root; queue imports for new audio files.
    pub fn rescan(&mut self) {
        let mut songs = Vec::new();
        let roots = self.roots.clone();
        for root in &roots {
            let Ok(rd) = std::fs::read_dir(root) else { continue };
            let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            entries.sort();
            for p in entries {
                let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if name.starts_with('.') {
                    continue;
                }
                if p.is_dir() {
                    if p.join("song.json").exists() {
                        if let Some(e) = SongEntry::load(&p) {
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
        songs.sort_by(|a, b| {
            (a.meta.artist.to_lowercase(), a.meta.title.to_lowercase())
                .cmp(&(b.meta.artist.to_lowercase(), b.meta.title.to_lowercase()))
        });
        self.songs = songs;
        self.revision += 1;
    }

    pub fn queue_import(&mut self, src: PathBuf, dest_root: PathBuf, in_place: bool) {
        let key = src.to_string_lossy().to_string();
        if self.jobs.iter().any(|j| j.key == key) {
            return;
        }
        let name = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        self.jobs.push(ImportJob { key: key.clone(), name, progress: 0.0, stage: "QUEUED".into(), error: None });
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
                    Err(e) if key == DL_KEY => {
                        eprintln!("[songs] download skipped: {e}");
                        self.jobs.retain(|j| j.key != key);
                        changed = true;
                    }
                    Err(e) => {
                        eprintln!("[import] {key}: {e}");
                        if let Some(j) = self.jobs.iter_mut().find(|j| j.key == key) {
                            j.error = Some(e);
                            j.stage = "FAILED".into();
                        }
                    }
                },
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
    ("Unknown Artist".to_string(), clean.trim().to_string())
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
    prog(0.02, "DECODING");
    let (buf, tags) = decode_file(src)?;
    prog(0.1, "ANALYZING");
    let a = analyze(&buf, &|p| prog(0.1 + p * 0.65, "ANALYZING"));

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
    };
    let mut meta = meta;
    meta.fingerprint = fingerprint(&a, meta.preview_start, meta.preview_length);

    prog(0.8, "CHARTING");
    for (i, d) in Difficulty::ALL.iter().enumerate() {
        let path = dir.join(d.file());
        if path.exists() {
            continue;
        }
        let c = generate(&a, meta.bpm, meta.offset, *d, &id);
        c.save(&path)?;
        prog(0.8 + 0.05 * (i + 1) as f32, "CHARTING");
    }
    let s = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("song.json"), s).map_err(|e| e.to_string())?;
    prog(1.0, "DONE");
    Ok(dir)
}

// ====================================================================== async load

pub struct LoadedSong {
    pub id: String,
    pub buffer: Arc<SoundBuffer>,
    pub analysis: Arc<Analysis>,
}

pub struct LoadHandle {
    pub id: String,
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
    let path = entry.audio_path();
    let id = entry.id.clone();
    let id2 = id.clone();
    std::thread::spawn(move || {
        let set = |v: f32| p2.store(v.to_bits(), Ordering::Relaxed);
        set(0.05);
        let r = decode_file(&path).map(|(buf, _)| {
            set(0.45);
            let a = analyze(&buf, &|p| set(0.45 + p * 0.55));
            LoadedSong { id: id2, buffer: Arc::new(buf), analysis: Arc::new(a) }
        });
        set(1.0);
        let _ = tx.send(r);
    });
    LoadHandle { id, rx, progress, result: None }
}

/// Re-run analysis for an existing song: refresh tempo/offset/preview/fingerprint
/// and regenerate charts that are still auto-generated (hand-made charts are kept).
pub fn reanalyze(entry: &SongEntry) -> Result<SongMeta, String> {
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
}

pub fn load_preview_async(entry: &SongEntry) -> Receiver<Result<Preview, String>> {
    let (tx, rx) = channel();
    let path = entry.audio_path();
    let id = entry.id.clone();
    let start = entry.meta.preview_start.max(0.0);
    let len = entry.meta.preview_length.clamp(6.0, 24.0) + 1.5;
    std::thread::spawn(move || {
        let r = crate::audio::decode_segment(&path, start, len).map(|(buf, actual)| {
            let a = analyze(&buf, &|_| {});
            Preview { id, buffer: Arc::new(buf), analysis: Arc::new(a), start: actual }
        });
        let _ = tx.send(r);
    });
    rx
}

// ====================================================================== lyrics

/// Parse a synced `.lrc` file (`[mm:ss.xx] line`) from the song folder, if present.
pub fn load_lyrics(dir: &Path) -> Vec<(f64, String)> {
    let Some(path) = std::fs::read_dir(dir).ok().and_then(|rd| {
        rd.filter_map(|e| e.ok().map(|e| e.path()))
            .find(|p| p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("lrc")).unwrap_or(false))
    }) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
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

fn curl(args: &[&str]) -> Result<std::process::Output, String> {
    let mut c = std::process::Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c.args(args).output().map_err(|e| format!("curl: {e}"))
}

fn url_part(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Download every song file the manifest lists that is missing locally or has a different size.
fn sync_songs(dest: &Path, prog: &dyn Fn(f32, &'static str)) -> Result<(), String> {
    let base = std::env::var("TOKI_SONGS_URL").unwrap_or_else(|_| SONGS_URL.into());
    let base = if base.ends_with('/') { base } else { format!("{base}/") };
    let out = curl(&["-sSfL", "--max-time", "20", &format!("{base}manifest.json")])?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let man: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("manifest: {e}"))?;
    let mut todo: Vec<(String, String, u64)> = Vec::new();
    for song in man["songs"].as_array().cloned().unwrap_or_default() {
        let Some(id) = song["id"].as_str() else { continue };
        if id.contains('/') || id.contains('\\') || id.contains("..") {
            continue;
        }
        for f in song["files"].as_array().cloned().unwrap_or_default() {
            let (Some(name), Some(size)) = (f["name"].as_str(), f["size"].as_u64()) else { continue };
            if name.contains('/') || name.contains('\\') || name.contains("..") {
                continue;
            }
            let have = std::fs::metadata(dest.join(id).join(name)).map(|m| m.len()).unwrap_or(u64::MAX);
            if have != size {
                todo.push((id.to_string(), name.to_string(), size));
            }
        }
    }
    let total: u64 = todo.iter().map(|t| t.2).sum::<u64>().max(1);
    let mut done = 0u64;
    prog(0.0, "DOWNLOADING");
    for (id, name, size) in todo {
        let dir = dest.join(&id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let part = dir.join(format!("{name}.part"));
        let url = format!("{base}{}/{}", url_part(&id), url_part(&name));
        let out = curl(&["-sSfL", "--retry", "2", "-o", &part.to_string_lossy(), &url])?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&part);
            return Err(format!("{id}/{name}: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        std::fs::rename(&part, dir.join(&name)).map_err(|e| e.to_string())?;
        done += size;
        prog(done as f32 / total as f32, "DOWNLOADING");
    }
    Ok(())
}
