//! Publishing a Song Builder song as a player map: POST /api/game/songs (or PUT .../<id> to
//! update) as multipart/form-data, one file part per bundle file. The bundle is checked here
//! first with the server's rules, so most mistakes show up before any upload.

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
    let song_json = std::fs::read_to_string(dir.join("song.json")).map_err(|_| "song.json is missing".to_string())?;
    let mut meta: serde_json::Value = serde_json::from_str(&song_json).map_err(|e| format!("song.json is broken: {e}"))?;
    let has = |k: &str| meta.get(k).and_then(|v| v.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false);
    if !has("title") || !has("artist") {
        return Err("song.json needs a title and an artist".into());
    }
    let audio_file = meta.get("audio").and_then(|a| a.as_str()).unwrap_or("").to_string();
    // Only a file that really is in the song folder: a plain name (no "..", no other folder,
    // no absolute path) and not a link to somewhere else.
    if !audio_file.is_empty() && !crate::song::safe_name(&audio_file) {
        return Err("the audio file has to be in the song's folder".into());
    }
    let audio_path = dir.join(&audio_file);
    let aext = ext(&audio_file);
    if audio_file.is_empty() || !regular_file(&audio_path) {
        return Err("the song's audio file is missing".into());
    }
    if !AUDIO_EXTS.contains(&aext.as_str()) {
        return Err(format!("audio must be mp3, wav, ogg or flac (this is .{aext})"));
    }
    let audio_size = std::fs::metadata(&audio_path).map(|m| m.len()).unwrap_or(0);
    if audio_size > MAX_AUDIO {
        return Err(format!("the audio file is {} (50 MB max) — try an mp3", mb(audio_size)));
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
            return Err(format!("{n} is {} (max {})", mb(size), mb(limit)));
        }
        if e == "json" {
            let txt = std::fs::read_to_string(&p).map_err(|e| format!("{n}: {e}"))?;
            if serde_json::from_str::<serde_json::Value>(&txt).is_err() {
                return Err(format!("{n} is not valid JSON"));
            }
        }
        // Bundle names are lower-case (CHARTS / cover.* / video.mp4 checks above).
        let bundle = if e == "lrc" { n.clone() } else { lower.clone() };
        parts.push(Part { name: bundle, source: Source::File(p, size) });
    }
    if !parts.iter().any(|p| CHARTS.contains(&p.name.as_str())) {
        return Err("the song needs at least one chart (easy / normal / hard / expert)".into());
    }
    let total: u64 = parts.iter().map(|p| p.size()).sum();
    if total > MAX_TOTAL {
        return Err(format!("the song is {} (95 MB max) — drop the video or use an mp3", mb(total)));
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

/// Upload the song in `dir` (update `id` if it was published before). `progress` gets
/// (bytes sent, total bytes).
pub fn publish(dir: &Path, id: Option<&str>, token: &Token, sent: Arc<AtomicU64>, total: Arc<AtomicU64>) -> Result<RemoteSong, PublishError> {
    let parts = collect(dir).map_err(PublishError::Local)?;
    if !rights_confirmed(&parts) {
        return Err(PublishError::Local("confirm you're allowed to share this music first".into()));
    }
    let boundary = format!("----TokiBoundary{:016x}", crate::util::hash_str(&format!("{:?}{}", std::time::SystemTime::now(), dir.display())));
    let body = multipart(&parts, &boundary).map_err(PublishError::Local)?;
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
