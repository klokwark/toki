//! Publishing a Song Builder song as a player map: POST /api/game/songs (or PUT .../<id> to
//! update) as multipart/form-data. The song goes up as one encrypted `.toki` level package
//! (sealed with the level key the game ships, so every copy of Toki can open it) plus its
//! public song.json (genre, moods, credit, source, rightsConfirmed) and the cover for the
//! website. A build without a level key sends the plain bundle instead, one part per file (the
//! server takes both). The bundle is checked here first with the server's rules, so most
//! mistakes show up before any upload.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use super::api::{self, ApiError, Token};
use super::types::{parse_song_response, RemoteSong};

const MB: u64 = 1024 * 1024;
pub const MAX_TOTAL: u64 = 95 * MB;
const MAX_AUDIO: u64 = 50 * MB;
const MAX_VIDEO: u64 = 40 * MB;
const MAX_COVER: u64 = 3 * MB;
const MAX_JSON: u64 = 5 * MB;
const AUDIO_EXTS: [&str; 4] = ["mp3", "wav", "ogg", "flac"];
const CHARTS: [&str; 4] = ["easy.json", "normal.json", "hard.json", "expert.json"];

/// One file of the upload: its name in the bundle, and where the bytes come from.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub source: Source,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    File(PathBuf, u64),
    Bytes(Vec<u8>),
}

impl Part {
    pub fn size(&self) -> u64 {
        match &self.source {
            Source::File(_, n) => *n,
            Source::Bytes(b) => b.len() as u64,
        }
    }
}

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

fn mb(n: u64) -> String {
    format!("{:.1} MB", n as f64 / MB as f64)
}

/// Collect + check the files of a song folder. song.json is rewritten so its `audio` field
/// names the bundle's audio file (`audio.<ext>`).
/// Genre: trimmed, at most 60 characters. Moods: only the fixed list, no repeats, at most 5.
fn normalize_tags(meta: &mut serde_json::Value) {
    use crate::song::{GENRE_MAX, MOODS, MOODS_MAX};
    if let Some(g) = meta.get("genre").and_then(|g| g.as_str()).map(|g| g.trim().chars().take(GENRE_MAX).collect::<String>()) {
        meta["genre"] = serde_json::Value::String(g);
    }
    if let Some(list) = meta.get("moods").and_then(|m| m.as_array()).cloned() {
        let mut out: Vec<String> = Vec::new();
        for m in list.iter().filter_map(|m| m.as_str()) {
            if let Some(known) = MOODS.iter().find(|k| k.eq_ignore_ascii_case(m.trim())) {
                if !out.iter().any(|x| x == known) && out.len() < MOODS_MAX {
                    out.push(known.to_string());
                }
            }
        }
        meta["moods"] = serde_json::json!(out);
    }
}

pub fn collect(dir: &Path) -> Result<Vec<Part>, String> {
    let song_json = std::fs::read_to_string(dir.join("song.json")).map_err(|_| t!("core.api.code.song_json_required").to_string())?;
    let mut meta: serde_json::Value = serde_json::from_str(&song_json).map_err(|e| t!("core.publish.song_json_broken", error = e))?;
    let has = |k: &str| meta.get(k).and_then(|v| v.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false);
    if !has("title") || !has("artist") {
        return Err(t!("core.api.code.song_json_needs_title_and_artist").into());
    }
    let audio_file = meta.get("audio").and_then(|a| a.as_str()).unwrap_or("").to_string();
    // Only a file that really is in the song folder: a plain name (no "..", no other folder,
    // no absolute path) and not a link to somewhere else.
    if !audio_file.is_empty() && !crate::song::safe_name(&audio_file) {
        return Err(t!("core.publish.audio_outside").into());
    }
    let audio_path = dir.join(&audio_file);
    let aext = ext(&audio_file);
    if audio_file.is_empty() || !regular_file(&audio_path) {
        return Err(t!("core.publish.audio_missing").into());
    }
    if !AUDIO_EXTS.contains(&aext.as_str()) {
        return Err(t!("core.publish.audio_format", ext = aext));
    }
    let audio_size = std::fs::metadata(&audio_path).map(|m| m.len()).unwrap_or(0);
    if audio_size > MAX_AUDIO {
        return Err(t!("core.publish.audio_large", size = mb(audio_size)));
    }
    let audio_name = format!("audio.{aext}");
    meta["audio"] = serde_json::Value::String(audio_name.clone());
    normalize_tags(&mut meta);
    let mut parts = vec![Part { name: "song.json".into(), source: Source::Bytes(serde_json::to_vec_pretty(&meta).unwrap_or_default()) }];
    parts.push(Part { name: audio_name, source: Source::File(audio_path, audio_size) });

    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        // Regular files only: a symlink could point anywhere on the disk.
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    let mut lrc = 0;
    let mut cover = false;
    for n in names {
        let lower = n.to_lowercase();
        let e = ext(&lower);
        let take = if CHARTS.contains(&lower.as_str()) || ["show.json", "lyrics.txt", "lyrics.words.json"].contains(&lower.as_str()) {
            true
        } else if lower.starts_with("cover.") && ["png", "jpg", "jpeg", "webp"].contains(&e.as_str()) {
            !std::mem::replace(&mut cover, true)
        } else if e == "lrc" {
            lrc += 1;
            lrc <= 3
        } else {
            lower == "video.mp4"
        };
        if !take {
            continue;
        }
        let p = dir.join(&n);
        let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        let limit = match e.as_str() {
            "json" => MAX_JSON,
            "mp4" => MAX_VIDEO,
            "png" | "jpg" | "jpeg" | "webp" => MAX_COVER,
            _ => MAX_JSON,
        };
        if size > limit {
            return Err(t!("core.publish.file_large", file = &n, size = mb(size), max = mb(limit)));
        }
        if e == "json" {
            let txt = std::fs::read_to_string(&p).map_err(|e| format!("{n}: {e}"))?;
            if serde_json::from_str::<serde_json::Value>(&txt).is_err() {
                return Err(t!("core.publish.bad_json", file = &n));
            }
        }
        // Bundle names are lower-case (CHARTS / cover.* / video.mp4 checks above).
        let bundle = if e == "lrc" { n.clone() } else { lower.clone() };
        parts.push(Part { name: bundle, source: Source::File(p, size) });
    }
    if !parts.iter().any(|p| CHARTS.contains(&p.name.as_str())) {
        return Err(t!("core.publish.no_chart").into());
    }
    let total: u64 = parts.iter().map(|p| p.size()).sum();
    if total > MAX_TOTAL {
        return Err(t!("core.publish.too_large", size = mb(total)));
    }
    Ok(parts)
}

/// A regular file, not a symlink (which could point outside the song folder).
fn regular_file(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_file()).unwrap_or(false)
}

/// The bundle's song.json says the uploader confirmed the music rights.
pub fn rights_confirmed(parts: &[Part]) -> bool {
    let Some(Part { source: Source::Bytes(b), .. }) = parts.iter().find(|p| p.name == "song.json") else { return false };
    serde_json::from_slice::<serde_json::Value>(b).ok().and_then(|v| v.get("rightsConfirmed").and_then(|r| r.as_bool())).unwrap_or(false)
}

fn content_type(name: &str) -> &'static str {
    match ext(name).as_str() {
        "json" => "application/json",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "toki" => "application/octet-stream",
        "lrc" | "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// The multipart/form-data body (one `files` part per file).
pub fn multipart(parts: &[Part], boundary: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(parts.iter().map(|p| p.size() as usize + 200).sum());
    for p in parts {
        let safe = p.name.replace(['"', '\r', '\n'], "_");
        out.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{safe}\"\r\nContent-Type: {}\r\n\r\n", content_type(&p.name)).as_bytes());
        match &p.source {
            Source::Bytes(b) => out.extend_from_slice(b),
            Source::File(path, _) => {
                let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", p.name))?;
                f.read_to_end(&mut out).map_err(|e| format!("{}: {e}", p.name))?;
            }
        }
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(out)
}

/// Counts bytes as the HTTP client reads the body (upload progress).
struct Counted {
    data: std::io::Cursor<Vec<u8>>,
    sent: Arc<AtomicU64>,
}

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let cap = buf.len().min(256 * 1024);
        let n = self.data.read(&mut buf[..cap])?;
        self.sent.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

pub enum PublishError {
    /// Found before uploading.
    Local(String),
    Api(ApiError),
}

impl PublishError {
    pub fn message(&self) -> String {
        match self {
            PublishError::Local(m) => m.clone(),
            PublishError::Api(e) => e.message(),
        }
    }
}

/// A level id from a folder or online id: lowercase letters, digits, `-` `_` `.`.
fn level_id(s: &str) -> String {
    let mut id: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    id.truncate(100);
    let id = id.trim_matches(|c| c == '-' || c == '.').to_string();
    if toki_level::valid_id(&id) {
        id
    } else {
        "song".into()
    }
}

/// The song as a sealed `.toki` (written to `out`) with `key`: every file the game reads goes
/// in (ULTRA, the menu loop, show, lyrics, cover ...), and the header's public info (title,
/// artist, bpm, duration; the difficulties fill in by themselves) comes from the song.
pub fn pack(dir: &Path, id: &str, key: &toki_level::LevelKey, out: &Path) -> Result<toki_level::Header, String> {
    let e = crate::song::SongEntry::load(dir).ok_or_else(|| t!("core.api.code.song_json_required").to_string())?;
    if e.meta.title.trim().is_empty() || e.meta.artist.trim().is_empty() {
        return Err(t!("ui.api.package_needs_title_and_artist").into());
    }
    let mut b = toki_level::Builder::new(id, "toki song builder").map_err(|e| e.to_string())?;
    b.info(toki_level::Info { title: e.meta.title.clone(), artist: e.meta.artist.clone(), duration: e.meta.duration, bpm: e.meta.bpm, hue: e.meta.hue, difficulties: Vec::new(), ..Default::default() });
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    let mut charts = 0;
    for n in names {
        if toki_level::packable(&n, &e.meta.audio).is_err() || !toki_level::valid_name(&n) {
            continue;
        }
        if ["easy.json", "normal.json", "hard.json", "expert.json"].contains(&n.as_str()) {
            charts += 1;
        }
        let bytes = std::fs::read(dir.join(&n)).map_err(|e| format!("{n}: {e}"))?;
        b.add(&n, bytes).map_err(|e| format!("{n}: {e}"))?;
    }
    if charts == 0 {
        return Err(t!("core.publish.no_chart").into());
    }
    let created = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    b.write(out, key, created).map_err(|e| e.to_string())
}

/// The upload as a package: the `.toki` (one file part), the public song.json and the cover.
/// None when this build has no level key to seal it with.
fn package_parts(dir: &Path, id: Option<&str>, bundle: &[Part]) -> Result<Option<(Vec<Part>, PathBuf)>, String> {
    let Some(key) = crate::level::keyring().0.first() else {
        return Ok(None);
    };
    let lid = level_id(id.unwrap_or_else(|| dir.file_name().and_then(|n| n.to_str()).unwrap_or("song")));
    let out = std::env::temp_dir().join(format!("toki-publish-{}-{lid}.toki", std::process::id()));
    pack(dir, &lid, key, &out)?;
    let size = std::fs::metadata(&out).map(|m| m.len()).map_err(|e| e.to_string())?;
    // Public info only: everything else is in the package.
    let full: serde_json::Value = bundle.iter().find(|p| p.name == "song.json").and_then(|p| match &p.source {
        Source::Bytes(b) => serde_json::from_slice(b).ok(),
        Source::File(..) => None,
    }).unwrap_or_default();
    let mut public = serde_json::Map::new();
    for k in ["genre", "moods", "credit", "source", "rightsConfirmed"] {
        if let Some(v) = full.get(k) {
            public.insert(k.into(), v.clone());
        }
    }
    let mut parts = vec![
        Part { name: format!("{lid}.toki"), source: Source::File(out.clone(), size) },
        Part { name: "song.json".into(), source: Source::Bytes(serde_json::to_vec_pretty(&serde_json::Value::Object(public)).unwrap_or_default()) },
    ];
    // The website's cover (the one inside the package stays encrypted).
    if let Some(c) = bundle.iter().find(|p| p.name.starts_with("cover.")) {
        parts.push(c.clone());
    }
    let total: u64 = parts.iter().map(|p| p.size()).sum();
    if total > MAX_TOTAL {
        let _ = std::fs::remove_file(&out);
        return Err(t!("core.publish.too_large", size = mb(total)));
    }
    Ok(Some((parts, out)))
}

/// Upload the song in `dir` (update `id` if it was published before). `progress` gets
/// (bytes sent, total bytes).
pub fn publish(dir: &Path, id: Option<&str>, token: &Token, sent: Arc<AtomicU64>, total: Arc<AtomicU64>) -> Result<RemoteSong, PublishError> {
    let bundle = collect(dir).map_err(PublishError::Local)?;
    if !rights_confirmed(&bundle) {
        return Err(PublishError::Local(t!("core.publish.rights").into()));
    }
    let (parts, temp) = match package_parts(dir, id, &bundle).map_err(PublishError::Local)? {
        Some((p, t)) => (p, Some(t)),
        None => (bundle, None),
    };
    let r = upload(dir, id, token, &parts, sent, total);
    if let Some(t) = temp {
        let _ = std::fs::remove_file(t);
    }
    r
}

fn upload(dir: &Path, id: Option<&str>, token: &Token, parts: &[Part], sent: Arc<AtomicU64>, total: Arc<AtomicU64>) -> Result<RemoteSong, PublishError> {
    let boundary = format!("----TokiBoundary{:016x}", crate::util::hash_str(&format!("{:?}{}", std::time::SystemTime::now(), dir.display())));
    let body = multipart(parts, &boundary).map_err(PublishError::Local)?;
    total.store(body.len() as u64, Ordering::Relaxed);
    let len = body.len();
    let reader = Counted { data: std::io::Cursor::new(body), sent };
    let agent = api::agent_for_uploads();
    let url = match id {
        Some(id) => format!("{}/api/game/songs/{}", api::base_url(), api::enc(id)),
        None => format!("{}/api/game/songs", api::base_url()),
    };
    let req = if id.is_some() { agent.put(&url) } else { agent.post(&url) };
    let res = req
        .header("Authorization", api::bearer_of(token))
        .header("Accept", "application/json")
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .header("Content-Length", len.to_string())
        .send(ureq::SendBody::from_owned_reader(reader));
    let mut resp = res.map_err(|e| PublishError::Api(ApiError::Network(e.to_string())))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| PublishError::Api(ApiError::Network(e.to_string())))?;
    let song = parse_song_response(status, &text).map_err(PublishError::Api)?;
    // Remembered here, not by the screen: leaving the Song Builder mid-upload must not lose it
    // (the next PUBLISH would make a second copy).
    save_id(dir, &song.id);
    Ok(song)
}

// ---------------------------------------------------------------- remembered id

/// The online id of a published song lives next to it (never uploaded: not a bundle name).
fn id_file(dir: &Path) -> PathBuf {
    dir.join(".tokigame.json")
}

pub fn saved_id(dir: &Path) -> Option<String> {
    let s = std::fs::read_to_string(id_file(dir)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&s).ok()?;
    v.get("id").and_then(|i| i.as_str()).map(str::to_string).filter(|s| !s.is_empty())
}

pub fn save_id(dir: &Path, id: &str) {
    let _ = std::fs::write(id_file(dir), serde_json::json!({ "id": id }).to_string());
}

pub fn forget_id(dir: &Path) {
    let _ = std::fs::remove_file(id_file(dir));
}

#[cfg(test)]
mod tests {
    #[test]
    fn level_ids() {
        assert_eq!(super::level_id("My Song (Remix)"), "my-song--remix");
        assert_eq!(super::level_id("abc_123.v2"), "abc_123.v2");
        assert_eq!(super::level_id("ÄÖÜ"), "song");
    }

    #[test]
    fn packs_everything_and_fills_the_header() {
        let d = std::env::temp_dir().join(format!("toki-pack-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("song.json"), r#"{"title":"T","artist":"A","audio":"audio.mp3","bpm":128,"offset":0.1,"duration":93.5,"genre":"House","rightsConfirmed":true}"#).unwrap();
        std::fs::write(d.join("audio.mp3"), [1u8; 64]).unwrap();
        std::fs::write(d.join("hard.json"), r#"{"difficulty":"hard","notes":[]}"#).unwrap();
        std::fs::write(d.join("ultra.json"), r#"{"difficulty":"ultra","notes":[]}"#).unwrap();
        std::fs::write(d.join("cover.png"), [0x89u8, b'P', b'N', b'G']).unwrap();
        std::fs::write(d.join("notes.txt"), "not for the game").unwrap();
        let key = toki_level::LevelKey::new("k1", [7u8; 32]).unwrap();
        let out = d.with_extension("toki");
        let h = super::pack(&d, "t-a", &key, &out).unwrap();
        assert_eq!(h.id, "t-a");
        assert_eq!((h.info.title.as_str(), h.info.artist.as_str(), h.info.bpm, h.info.duration), ("T", "A", 128.0, 93.5));
        assert_eq!(h.info.difficulties, vec!["hard", "ultra"]);
        assert!(h.has("ultra.json") && h.has("cover.png") && h.has("audio.mp3") && !h.has("notes.txt"));
        assert_eq!(h.key.kid, "k1");
        assert_eq!(h.package.len(), 32);
        let p = toki_level::Package::open(&out).unwrap();
        assert_eq!(p.header.package, h.package);
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn download_package_field() {
        let a: super::super::types::DownloadInfo = serde_json::from_str(r#"{"base":"/x/","files":[],"package":null}"#).unwrap();
        assert_eq!(a.package, None);
        let b: super::super::types::DownloadInfo = serde_json::from_str(r#"{"base":"/x/","files":[{"name":"s.0a1b2c3d.toki","size":9}],"package":"s.0a1b2c3d.toki"}"#).unwrap();
        assert_eq!(b.package.as_deref(), Some("s.0a1b2c3d.toki"));
        let c: super::super::types::DownloadInfo = serde_json::from_str(r#"{"base":"/x/","files":[]}"#).unwrap();
        assert_eq!(c.package, None);
    }

    #[test]
    fn package_upload_parts() {
        let parts = vec![
            super::Part { name: "t-a.toki".into(), source: super::Source::Bytes(vec![1, 2, 3]) },
            super::Part { name: "song.json".into(), source: super::Source::Bytes(br#"{"genre":"House","rightsConfirmed":true}"#.to_vec()) },
        ];
        assert!(super::rights_confirmed(&parts));
        let body = String::from_utf8_lossy(&super::multipart(&parts, "B").unwrap()).to_string();
        assert!(body.contains("filename=\"t-a.toki\"\r\nContent-Type: application/octet-stream"));
        assert_eq!(body.matches("filename=").count(), 2);
    }

    #[test]
    fn tags_are_normalized() {
        let mut m = serde_json::json!({ "genre": "  Jersey Club  ", "moods": ["epic", "Epic", "Nope", "Dark", "Sad", "Happy", "Weird", "Tense"] });
        super::normalize_tags(&mut m);
        assert_eq!(m["genre"], "Jersey Club");
        assert_eq!(m["moods"], serde_json::json!(["Epic", "Dark", "Sad", "Happy", "Weird"]));
        let mut long = serde_json::json!({ "genre": "x".repeat(80) });
        super::normalize_tags(&mut long);
        assert_eq!(long["genre"].as_str().unwrap().len(), 60);
    }

    use super::*;

    fn song_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("toki-publish-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("song.json"), r#"{"title":"T","artist":"A","audio":"My Track.MP3","bpm":120}"#).unwrap();
        std::fs::write(d.join("My Track.MP3"), vec![1u8; 1000]).unwrap();
        std::fs::write(d.join("hard.json"), "{}").unwrap();
        d
    }

    #[test]
    fn collects_allowed_files_and_renames_audio() {
        let d = song_dir("ok");
        std::fs::write(d.join("cover.png"), [0u8; 10]).unwrap();
        std::fs::write(d.join("tutorial.json"), "{}").unwrap();
        std::fs::write(d.join(".tokigame.json"), "{}").unwrap();
        std::fs::write(d.join("a.lrc"), "x").unwrap();
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        let parts = collect(&d).unwrap();
        let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["song.json", "audio.mp3", "a.lrc", "cover.png", "hard.json"]);
        let Source::Bytes(b) = &parts[0].source else { panic!() };
        let v: serde_json::Value = serde_json::from_slice(b).unwrap();
        assert_eq!(v["audio"], "audio.mp3");
        assert_eq!(v["bpm"], 120);
        assert!(!rights_confirmed(&parts), "no tick, no upload");
        let mut meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("song.json")).unwrap()).unwrap();
        meta["rightsConfirmed"] = serde_json::json!(true);
        std::fs::write(d.join("song.json"), meta.to_string()).unwrap();
        assert!(rights_confirmed(&collect(&d).unwrap()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rejects_bad_bundles() {
        let d = song_dir("bad");
        std::fs::remove_file(d.join("hard.json")).unwrap();
        assert!(collect(&d).unwrap_err().contains("at least one chart"));
        std::fs::write(d.join("easy.json"), "{broken").unwrap();
        assert!(collect(&d).unwrap_err().contains("not valid JSON"));
        std::fs::write(d.join("easy.json"), "{}").unwrap();
        std::fs::write(d.join("song.json"), r#"{"title":"","artist":"A","audio":"My Track.MP3"}"#).unwrap();
        assert!(collect(&d).unwrap_err().contains("title and an artist"));
        std::fs::write(d.join("song.json"), r#"{"title":"T","artist":"A","audio":"missing.mp3"}"#).unwrap();
        assert!(collect(&d).unwrap_err().contains("audio file is missing"));
        std::fs::write(d.join("song.json"), r#"{"title":"T","artist":"A","audio":"My Track.MP3"}"#).unwrap();
        std::fs::write(d.join("cover.png"), vec![0u8; 3 * 1024 * 1024 + 1]).unwrap();
        assert!(collect(&d).unwrap_err().contains("cover.png"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn multipart_layout() {
        let parts = vec![
            Part { name: "song.json".into(), source: Source::Bytes(b"{}".to_vec()) },
            Part { name: "audio.mp3".into(), source: Source::Bytes(vec![0xff, 0xfb]) },
        ];
        let body = multipart(&parts, "XyZ").unwrap();
        let s = String::from_utf8_lossy(&body);
        assert!(s.starts_with("--XyZ\r\nContent-Disposition: form-data; name=\"files\"; filename=\"song.json\"\r\nContent-Type: application/json\r\n\r\n{}\r\n"));
        assert!(s.contains("filename=\"audio.mp3\"\r\nContent-Type: audio/mpeg\r\n\r\n"));
        assert!(s.ends_with("\r\n--XyZ--\r\n"));
    }

    #[test]
    fn remembers_the_online_id() {
        let d = song_dir("id");
        assert_eq!(saved_id(&d), None);
        save_id(&d, "abc-123");
        assert_eq!(saved_id(&d).as_deref(), Some("abc-123"));
        forget_id(&d);
        assert_eq!(saved_id(&d), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_files_in_the_song_folder_go_out() {
        let d = song_dir("escape");
        std::fs::write(d.join("song.json"), r#"{"title":"T","artist":"A","audio":"../secret.mp3","bpm":120}"#).unwrap();
        assert!(collect(&d).unwrap_err().contains("song's folder"));
        std::fs::write(d.join("song.json"), r#"{"title":"T","artist":"A","audio":"/etc/passwd","bpm":120}"#).unwrap();
        assert!(collect(&d).is_err());
        #[cfg(unix)]
        {
            std::fs::write(d.join("song.json"), r#"{"title":"T","artist":"A","audio":"My Track.MP3","bpm":120}"#).unwrap();
            let outside = std::env::temp_dir().join(format!("toki-outside-{}.txt", std::process::id()));
            std::fs::write(&outside, "private").unwrap();
            std::os::unix::fs::symlink(&outside, d.join("lyrics.lrc")).unwrap();
            let names: Vec<String> = collect(&d).unwrap().iter().map(|p| p.name.clone()).collect();
            assert!(!names.iter().any(|n| n == "lyrics.lrc"), "a symlink is never uploaded: {names:?}");
            let _ = std::fs::remove_file(&outside);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
