//! Online state shared by the menus (lives in `Ctx`): song catalog, leaderboards, online bests,
//! the score queue, the player-map browser and the image cache. `poll` runs once per frame and
//! only collects finished jobs.

use std::collections::HashMap;

use super::api::{ApiError, Token};
use super::net::{poll, spawn, Images, Job};
use super::playlists::Playlists;
use super::scores;
use super::session::{Account, Status};
use super::social::Social;
use super::types::{self, Board, OnlineBest, RankedPlayer, RemoteSong};

/// Leaderboards stay fresh this long (seconds).
pub const BOARD_TTL: f64 = 60.0;
/// How long a toast stays up.
pub const TOAST_SECS: f32 = 4.5;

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

/// (API value, label in English; `player_sort_name` gives it in the current language).
pub const PLAYER_SORTS: [(&str, &str); 4] = [("popular", "POPULAR"), ("new", "NEW"), ("az", "A-Z"), ("bpm", "BPM")];

/// The PLAYER MAPS sort `PLAYER_SORTS[i]` as the tab shows it, in the current language.
#[allow(dead_code)] // for song select as the menus move to t!
pub fn player_sort_name(i: usize) -> &'static str {
    match PLAYER_SORTS.get(i).map(|s| s.0).unwrap_or("") {
        "popular" => t!("core.player_sort.popular"),
        "new" => t!("core.player_sort.new"),
        "az" => "A-Z",
        _ => "BPM",
    }
}

/// PLAYER MAPS tab: the current listing.
#[derive(Default)]
pub struct PlayerBrowse {
    /// Bumped whenever a listing arrives.
    pub rev: u64,
    pub sort: usize,
    pub q: String,
    /// Server-side filters (more moods are applied in the list).
    pub genre: String,
    pub mood: String,
    pub songs: Vec<RemoteSong>,
    pub loaded: bool,
    pub error: Option<ApiError>,
    job: Option<Job<Result<Vec<RemoteSong>, ApiError>>>,
    /// (sort, query, genre, mood) of the listing on screen / being fetched.
    shown: Option<(usize, String, String, String)>,
}

impl PlayerBrowse {
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }
    pub fn find(&self, id: &str) -> Option<&RemoteSong> {
        self.songs.iter().find(|s| s.id == id)
    }
}

/// Player rankings (`GET /api/rankings`), one slot per scope, paged by scrolling.
#[derive(Default)]
pub struct RankSlot {
    pub players: Vec<RankedPlayer>,
    pub me: Option<RankedPlayer>,
    pub total: u64,
    pub loaded: bool,
    pub err: Option<ApiError>,
    at: f64,
    job: Option<Job<(u64, Result<types::Rankings, ApiError>)>>,
}

impl RankSlot {
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }
}

/// Rankings page size.
pub const RANK_PAGE: u32 = 50;

/// A message for the toast layer.
pub struct Toast {
    pub text: String,
    pub good: bool,
    pub t: f32,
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
    /// Queue already flushed since the session went online.
    flushed: bool,
    pub player: PlayerBrowse,
    /// Bumped when the studio catalog changes (song tags are applied to the library again).
    pub studio_rev: u64,
    pub playlists: Playlists,
    pub social: Social,
    /// [global, friends]
    pub rankings: [RankSlot; 2],
    pub toasts: Vec<Toast>,
    /// Space a screen keeps free on the right (song select's open drawer); reset every frame.
    pub toast_inset: f32,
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
            flushed: false,
            player: PlayerBrowse::default(),
            studio_rev: 1,
            playlists: Playlists::new(),
            social: Social::new(),
            rankings: Default::default(),
            toasts: Vec::new(),
            toast_inset: 0.0,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, good: bool) {
        let text = text.into();
        if self.toasts.iter().any(|t| t.text == text) {
            return;
        }
        self.toasts.push(Toast { text, good, t: 0.0 });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// Server genre + moods onto the local studio songs (the server can retag songs without a
    /// re-download). Only when the server actually has tags for the song.
    pub fn apply_tags(&self, lib: &mut crate::song::Library) -> bool {
        let mut changed = false;
        for e in lib.songs.iter_mut().filter(|e| !e.player) {
            let Some(r) = self.studio.iter().find(|s| s.slug == e.id || s.id == e.id || s.folder() == e.id) else { continue };
            if r.genre.is_empty() && r.moods.is_empty() {
                continue;
            }
            if e.meta.genre != r.genre || e.meta.moods != r.moods {
                e.meta.genre = r.genre.clone();
                e.meta.moods = r.moods.clone();
                changed = true;
            }
        }
        changed
    }

    /// The catalog entry for a local studio song (folder name / slug / id).
    pub fn studio_song(&self, id: &str) -> Option<&RemoteSong> {
        self.studio.iter().find(|s| s.slug == id || s.id == id || s.folder() == id)
    }

    /// Rankings for a scope: fetches the first page when missing or older than BOARD_TTL.
    pub fn ranking(&mut self, friends: bool, now: f64, token: Option<&Token>) -> &RankSlot {
        let i = friends as usize;
        let slot = &mut self.rankings[i];
        let stale = !slot.loaded || now - slot.at > BOARD_TTL;
        if stale && slot.job.is_none() && !(friends && token.is_none()) && !(slot.err.is_some() && now - slot.at < 10.0) {
            slot.at = now;
            let t = token.cloned();
            slot.job = Some(spawn(move || (0, types::rankings(friends, RANK_PAGE, 0, t.as_ref()))));
        }
        &self.rankings[i]
    }

    /// Next page (scrolled near the end).
    pub fn ranking_more(&mut self, friends: bool, token: Option<&Token>) {
        let slot = &mut self.rankings[friends as usize];
        // After an error: wait for RETRY (this is called every frame near the end of the list).
        if slot.job.is_some() || !slot.loaded || slot.err.is_some() || slot.players.len() as u64 >= slot.total {
            return;
        }
        let (t, off) = (token.cloned(), slot.players.len() as u64);
        slot.job = Some(spawn(move || (off, types::rankings(friends, RANK_PAGE, off, t.as_ref()))));
    }

    /// Retry after an error.
    pub fn ranking_retry(&mut self, friends: bool) {
        let slot = &mut self.rankings[friends as usize];
        slot.err = None;
        slot.at = f64::MIN;
    }

    /// `saved_name`: the remembered player name (whose queues fill while offline).
    pub fn poll(&mut self, account: &mut Account, saved_name: Option<&str>, now: f64, dt: f32) {
        self.images.poll();
        self.toast_inset = 0.0;
        for t in &mut self.toasts {
            t.t += dt;
        }
        self.toasts.retain(|t| t.t < TOAST_SECS);
        self.playlists.poll(now);
        // Only a request that carried the session can say it's dead (offline, requests go out
        // without it and a 401 means nothing about the saved login).
        if std::mem::take(&mut self.playlists.unauthorized) && account.status == Status::Online {
            account.on_unauthorized();
        }
        let online = account.status == Status::Online;
        let owner = account.queue_owner(saved_name);
        if self.playlists.owner != owner {
            self.playlists.owner = owner.clone();
        }
        self.playlists.flush(account.token(), online);
        for m in std::mem::take(&mut self.playlists.toasts) {
            self.toast(m, false);
        }
        self.social.poll(account, now);
        for (m, good) in std::mem::take(&mut self.social.notes) {
            self.toast(m, good);
        }
        let mut rank_err = None;
        for slot in &mut self.rankings {
            if let Some((off, r)) = poll(&mut slot.job) {
                match r {
                    Ok(page) => {
                        if off == 0 {
                            slot.players.clear();
                        }
                        // Pages may overlap if ranks moved in between: keep one row per player.
                        let before = slot.players.len();
                        let empty = page.players.is_empty();
                        for p in page.players {
                            if !slot.players.iter().any(|x| x.user.username == p.user.username) {
                                slot.players.push(p);
                            }
                        }
                        slot.me = page.me;
                        slot.total = page.total.max(slot.players.len() as u64);
                        // A later page that adds nobody: that's the end, whatever `total` says.
                        if off > 0 && (empty || slot.players.len() == before) {
                            slot.total = slot.players.len() as u64;
                        }
                        slot.loaded = true;
                        slot.err = None;
                    }
                    Err(e) => {
                        rank_err = Some(e.clone());
                        slot.err = Some(e);
                    }
                }
            }
        }
        if let Some(e) = rank_err {
            self.on_error(account, &e);
        }
        if let Some(r) = poll(&mut self.studio_job) {
            match r {
                Ok(list) => {
                    if let Ok(s) = serde_json::to_string(&types::SongsResponse { songs: list.clone() }) {
                        let _ = std::fs::create_dir_all(studio_cache().parent().unwrap());
                        let _ = std::fs::write(studio_cache(), s);
                    }
                    self.studio = list;
                    self.studio_loaded = true;
                    self.studio_rev += 1;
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
        if let Some(rep) = poll(&mut self.flush_job) {
            self.pending_scores = rep.left;
            if rep.needs_login {
                account.on_unauthorized();
            }
        }
        // Retry the queue once per online session (start, back from offline, after a login).
        if account.status != Status::Online {
            self.flushed = false;
        } else if !self.flushed && self.flush_job.is_none() {
            self.flushed = true;
            if let Some(t) = account.token().cloned() {
                self.flush_job = Some(scores::flush_async(t, owner));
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

    /// (song slug or id, difficulty, grade) of every online best.
    pub fn best_grades(&self) -> Vec<(String, String, String)> {
        self.bests
            .values()
            .map(|b| (if b.song.slug.is_empty() { b.song.id.clone() } else { b.song.slug.clone() }, b.difficulty.to_lowercase(), b.grade.clone()))
            .collect()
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
        let want = (self.player.sort, self.player.q.trim().to_string(), self.player.genre.clone(), self.player.mood.clone());
        if !force && self.player.shown.as_ref() == Some(&want) {
            return;
        }
        self.player.shown = Some(want.clone());
        let t = token.cloned();
        let sort = PLAYER_SORTS[want.0 % PLAYER_SORTS.len()].0.to_string();
        self.player.job = Some(spawn(move || types::songs_filtered("player", &sort, &want.1, &want.2, &want.3, t.as_ref())));
    }

    /// Note a score result (from the results screen) and the queue size it reported.
    pub fn after_upload(&mut self, left: usize) {
        self.pending_scores = left;
    }
}

/// "easy" for Difficulty::Easy, ...
pub fn diff_key(d: crate::chart::Difficulty) -> &'static str {
    match d {
        crate::chart::Difficulty::Easy => "easy",
        crate::chart::Difficulty::Normal => "normal",
        crate::chart::Difficulty::Hard => "hard",
        crate::chart::Difficulty::Expert => "expert",
        crate::chart::Difficulty::Ultra => "ultra",
    }
}
