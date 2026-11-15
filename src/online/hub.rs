//! Online state shared by the menus (lives in `Ctx`): song catalog, leaderboards, online bests,
//! the score queue, the player-map browser and the image cache. `poll` runs once per frame and
//! only collects finished jobs.

use std::collections::HashMap;

use super::api::{ApiError, Token};
use super::net::{poll, spawn, Images, Job};
use super::scores;
use super::session::{Account, Status};
use super::types::{self, Board, OnlineBest, RemoteSong};

/// Leaderboards stay fresh this long (seconds).
pub const BOARD_TTL: f64 = 60.0;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BoardKey {
    pub song: String,
    /// easy / normal / hard / expert
    pub diff: String,
    pub friends: bool,
}

#[derive(Default)]
pub struct BoardSlot {
    pub at: f64,
    pub data: Option<Result<Board, ApiError>>,
    job: Option<Job<Result<Board, ApiError>>>,
}

impl BoardSlot {
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }
}

pub const PLAYER_SORTS: [(&str, &str); 4] = [("popular", "POPULAR"), ("new", "NEW"), ("az", "A-Z"), ("bpm", "BPM")];

/// PLAYER MAPS tab: the current listing.
#[derive(Default)]
pub struct PlayerBrowse {
    /// Bumped whenever a listing arrives.
    pub rev: u64,
    pub sort: usize,
    pub q: String,
    pub songs: Vec<RemoteSong>,
    pub loaded: bool,
    pub error: Option<ApiError>,
    job: Option<Job<Result<Vec<RemoteSong>, ApiError>>>,
    /// (sort, query) of the listing on screen / being fetched.
    shown: Option<(usize, String)>,
}

impl PlayerBrowse {
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }
    pub fn find(&self, id: &str) -> Option<&RemoteSong> {
        self.songs.iter().find(|s| s.id == id)
    }
}

pub struct Online {
    pub images: Images,
    /// Studio songs known to the server (slug == local folder name).
    pub studio: Vec<RemoteSong>,
    pub studio_loaded: bool,
    studio_job: Option<Job<Result<Vec<RemoteSong>, ApiError>>>,
    boards: HashMap<BoardKey, BoardSlot>,
    /// (song slug or id, difficulty) -> best on the server.
    bests: HashMap<(String, String), OnlineBest>,
    bests_job: Option<Job<Result<Vec<OnlineBest>, ApiError>>>,
    pub bests_loaded: bool,
    /// Scores waiting in the offline queue.
    pub pending_scores: usize,
    flush_job: Option<Job<scores::FlushReport>>,
    count_job: Option<Job<usize>>,
    /// Queue already flushed since the session went online.
    flushed: bool,
    pub player: PlayerBrowse,
}

fn studio_cache() -> std::path::PathBuf {
    crate::song::data_dir().join("cache").join("songs-studio.json")
}

impl Online {
    pub fn new() -> Online {
        // Last known catalog, so offline play still knows which songs exist online.
        let studio: Vec<RemoteSong> = std::fs::read_to_string(studio_cache())
            .ok()
            .and_then(|s| serde_json::from_str::<types::SongsResponse>(&s).ok())
            .map(|r| r.songs)
            .unwrap_or_default();
        Online {
            images: Images::new(),
            studio_loaded: !studio.is_empty(),
            studio,
            studio_job: None,
            boards: HashMap::new(),
            bests: HashMap::new(),
            bests_job: None,
            bests_loaded: false,
            pending_scores: 0,
            flush_job: None,
            count_job: Some(scores::count_async()),
            flushed: false,
            player: PlayerBrowse::default(),
        }
    }

    pub fn poll(&mut self, account: &mut Account, now: f64) {
        self.images.poll();
        if let Some(r) = poll(&mut self.studio_job) {
            match r {
                Ok(list) => {
                    if let Ok(s) = serde_json::to_string(&serde_json::json!({ "songs": list.iter().map(remote_to_json).collect::<Vec<_>>() })) {
                        let _ = std::fs::create_dir_all(studio_cache().parent().unwrap());
                        let _ = std::fs::write(studio_cache(), s);
                    }
                    self.studio = list;
                    self.studio_loaded = true;
                }
                Err(e) => self.on_error(account, &e),
            }
        }
        if let Some(r) = poll(&mut self.bests_job) {
            match r {
                Ok(list) => {
                    self.bests.clear();
                    for b in list {
                        let d = b.difficulty.to_lowercase();
                        if !b.song.slug.is_empty() {
                            self.bests.insert((b.song.slug.clone(), d.clone()), b.clone());
                        }
                        if !b.song.id.is_empty() {
                            self.bests.insert((b.song.id.clone(), d), b);
                        }
                    }
                    self.bests_loaded = true;
                }
                Err(e) => self.on_error(account, &e),
            }
        }
        let mut errs = Vec::new();
        for slot in self.boards.values_mut() {
            if let Some(r) = poll(&mut slot.job) {
                if let Err(e) = &r {
                    errs.push(e.clone());
                }
                slot.at = now;
                slot.data = Some(r);
            }
        }
        for e in errs {
            self.on_error(account, &e);
        }
        if let Some(r) = poll(&mut self.player.job) {
            match r {
                Ok(list) => {
                    self.player.songs = list;
                    self.player.loaded = true;
                    self.player.error = None;
                }
                Err(e) => {
                    self.on_error(account, &e);
                    self.player.error = Some(e);
                }
            }
            self.player.rev += 1;
        }
        if let Some(n) = poll(&mut self.count_job) {
            self.pending_scores = n;
        }
        if let Some(rep) = poll(&mut self.flush_job) {
            self.pending_scores = rep.left;
            if rep.needs_login {
                account.on_unauthorized();
            }
        }
        // Retry the queue once per online session (start, back from offline, after a login).
        if account.status != Status::Online {
            self.flushed = false;
        } else if !self.flushed && self.flush_job.is_none() && self.count_job.is_none() {
            self.flushed = true;
            if self.pending_scores > 0 {
                if let Some(t) = account.token().cloned() {
                    self.flush_job = Some(scores::flush_async(t));
                }
            }
        }
    }

    /// A 401 from any online call ends the session.
    fn on_error(&mut self, account: &mut Account, e: &ApiError) {
        if *e == ApiError::Unauthorized && account.status == Status::Online {
            account.on_unauthorized();
        }
    }

    /// Song select opened: refresh the studio list and the online bests.
    pub fn refresh_catalog(&mut self, token: Option<&Token>) {
        if self.studio_job.is_none() {
            let t = token.cloned();
            self.studio_job = Some(spawn(move || types::songs("studio", "", "", t.as_ref())));
        }
        if let (Some(t), None) = (token, &self.bests_job) {
            let t = t.clone();
            self.bests_job = Some(spawn(move || types::bests(&t)));
        }
    }

    /// Is this local song (folder name) on tokigame.com? None while we don't know yet.
    pub fn studio_known(&self, id: &str) -> Option<bool> {
        if !self.studio_loaded {
            return None;
        }
        Some(self.studio.iter().any(|s| s.slug == id || s.id == id || s.folder() == id))
    }

    pub fn best(&self, song: &str, diff: &str) -> Option<&OnlineBest> {
        self.bests.get(&(song.to_string(), diff.to_string()))
    }

    /// Remember a fresh upload result as the online best (until the next refresh).
    pub fn note_best(&mut self, song: &str, diff: &str, score: u64, accuracy: f64, grade: &str) {
        let k = (song.to_string(), diff.to_string());
        let better = self.bests.get(&k).map(|b| score > b.score).unwrap_or(true);
        if better {
            let mut b = OnlineBest { difficulty: diff.to_string(), score, accuracy, grade: grade.to_string(), ..Default::default() };
            b.song.slug = song.to_string();
            self.bests.insert(k, b);
        }
        // Boards for this song are out of date now.
        self.boards.retain(|key, _| key.song != song);
    }

    /// The leaderboard slot for `key` (fetches when missing or older than BOARD_TTL).
    pub fn board(&mut self, key: &BoardKey, now: f64, token: Option<&Token>) -> &BoardSlot {
        let slot = self.boards.entry(key.clone()).or_default();
        let stale = slot.data.is_none() || now - slot.at > BOARD_TTL;
        if stale && slot.job.is_none() && !(key.friends && token.is_none()) {
            let (k, t) = (key.clone(), token.cloned());
            slot.job = Some(spawn(move || types::leaderboard(&k.song, &k.diff, k.friends, 50, t.as_ref())));
        }
        &self.boards[key]
    }

    /// A new score on this song: its leaderboards must be fetched again.
    pub fn invalidate_boards(&mut self, song: &str) {
        self.boards.retain(|key, _| key.song != song);
    }

    pub fn board_cached(&self, key: &BoardKey) -> Option<&BoardSlot> {
        self.boards.get(key)
    }

    /// PLAYER MAPS listing for the browser's sort + query (no-op if already shown / loading).
    pub fn browse_players(&mut self, token: Option<&Token>, force: bool) {
        let want = (self.player.sort, self.player.q.trim().to_string());
        if !force && self.player.shown.as_ref() == Some(&want) {
            return;
        }
        self.player.shown = Some(want.clone());
        let t = token.cloned();
        let sort = PLAYER_SORTS[want.0 % PLAYER_SORTS.len()].0.to_string();
        self.player.job = Some(spawn(move || types::songs("player", &sort, &want.1, t.as_ref())));
    }

    /// Note a score result (from the results screen) and the queue size it reported.
    pub fn after_upload(&mut self, left: usize) {
        self.pending_scores = left;
    }
}

/// Minimal JSON of a catalog entry for the offline cache (only what the game reads).
fn remote_to_json(s: &RemoteSong) -> serde_json::Value {
    serde_json::json!({
        "id": s.id, "slug": s.slug, "kind": s.kind, "title": s.title, "artist": s.artist, "bpm": s.bpm,
        "durationMs": s.duration_ms, "coverUrl": s.cover_url, "difficulties": s.difficulties, "plays": s.plays,
        "download": s.download.as_ref().map(|d| serde_json::json!({"folder": d.folder, "base": d.base, "manifest": d.manifest,
            "files": d.files.iter().map(|f| serde_json::json!({"name": f.name, "size": f.size})).collect::<Vec<_>>()})),
    })
}

/// "easy" for Difficulty::Easy, ...
pub fn diff_key(d: crate::chart::Difficulty) -> &'static str {
    match d {
        crate::chart::Difficulty::Easy => "easy",
        crate::chart::Difficulty::Normal => "normal",
        crate::chart::Difficulty::Hard => "hard",
        crate::chart::Difficulty::Expert => "expert",
    }
}
