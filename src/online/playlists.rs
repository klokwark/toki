//! Playlists: the index (`GET /api/playlists`), opened playlists, the player's favorites and
//! their own playlists. Edits are optimistic: the change shows at once, the request runs on a
//! worker thread, and a failure rolls the change back with a toast. Favorites toggled offline
//! wait in `<data>/pending-favorites.json` (like scores) and are sent once the session is back.
//! The index and opened playlists are cached on disk so the tab still works offline (read-only).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::api::{ApiError, Token};
use super::net::{poll, spawn, Job};
use super::types::{self, Playlist, PlaylistDetail, RemoteSong, FAVORITES};

/// The index / an opened playlist is fetched again after this long (seconds).
const TTL: f64 = 60.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FavOp {
    pub song: String,
    pub on: bool,
    /// Whose change it is (lowercase name; "" = from an older version, sent for anyone).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
}

impl FavOp {
    /// Goes up with `owner`'s session.
    pub fn belongs_to(&self, owner: &str) -> bool {
        self.user.is_empty() || self.user == owner
    }
}

#[derive(Default, Serialize, Deserialize)]
struct DiskCache {
    #[serde(default)]
    index: Vec<Playlist>,
    #[serde(default)]
    opened: HashMap<String, PlaylistDetail>,
}

fn cache_path() -> PathBuf {
    crate::song::data_dir().join("cache").join("playlists.json")
}

pub fn fav_queue_path() -> PathBuf {
    if let Ok(p) = std::env::var("TOKI_FAV_QUEUE") {
        return PathBuf::from(p);
    }
    crate::song::data_dir().join("pending-favorites.json")
}

pub fn load_fav_queue() -> Vec<FavOp> {
    std::fs::read_to_string(fav_queue_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_fav_queue(q: &[FavOp]) {
    let p = fav_queue_path();
    if q.is_empty() {
        let _ = std::fs::remove_file(&p);
        return;
    }
    if let Ok(s) = serde_json::to_string_pretty(q) {
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

/// Queue a favorite change; a later change of the same song replaces the earlier one.
pub fn queue_fav(q: &mut Vec<FavOp>, op: FavOp) {
    q.retain(|o| o.song != op.song || o.user != op.user);
    q.push(op);
}

/// Errors that mean "try again later" rather than "the server said no".
pub fn is_transient(e: &ApiError) -> bool {
    matches!(e, ApiError::Network(_) | ApiError::Server(_) | ApiError::BadResponse(_) | ApiError::RateLimited)
}

/// What to put back when an optimistic edit fails.
#[derive(Default)]
struct Undo {
    index: Option<Vec<Playlist>>,
    detail: Option<(String, Option<PlaylistDetail>)>,
    favorites: Option<HashSet<String>>,
}

enum Done {
    Created(Playlist),
    Updated(Playlist),
    Deleted,
    Count(String, u64),
    /// Favorite change sent (or queued: true).
    Fav(bool),
}

struct Action {
    job: Option<Job<Result<Done, ApiError>>>,
    undo: Undo,
    /// What failed, for the toast.
    what: &'static str,
    /// Playlist to refetch once done (reconcile).
    refetch: Option<String>,
    /// For a favorite change: queue it if the network failed.
    fav: Option<FavOp>,
}

pub struct Playlists {
    pub index: Vec<Playlist>,
    /// Index known (from the server or the disk cache).
    pub index_loaded: bool,
    pub index_err: Option<ApiError>,
    index_at: f64,
    index_job: Option<Job<Result<Vec<Playlist>, ApiError>>>,
    /// Index came from the disk cache, not the server (yet).
    pub stale: bool,
    pub opened: HashMap<String, PlaylistDetail>,
    opened_at: HashMap<String, f64>,
    open_jobs: HashMap<String, Job<Result<PlaylistDetail, ApiError>>>,
    pub open_err: HashMap<String, ApiError>,
    /// Song ids and slugs in the player's favorites.
    pub favorites: HashSet<String>,
    actions: Vec<Action>,
    /// Own playlists' songs, fetched for the add-to-playlist picker.
    own_job: Option<Job<Vec<(String, Result<PlaylistDetail, ApiError>)>>>,
    pub fav_queue: Vec<FavOp>,
    flush_job: Option<Job<(Vec<FavOp>, bool)>>,
    flushed: bool,
    /// Whose favorites changes get queued and sent (see `Account::queue_owner`).
    pub owner: String,
    /// Bumped on every change (screens rebuild their lists).
    pub rev: u64,
    /// Messages for the toast layer.
    pub toasts: Vec<String>,
    /// A 401 came back: the session is gone.
    pub unauthorized: bool,
}

impl Playlists {
    pub fn new() -> Playlists {
        let cache: DiskCache = std::fs::read_to_string(cache_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut p = Playlists {
            index_loaded: !cache.index.is_empty(),
            stale: true,
            index: cache.index,
            index_err: None,
            index_at: f64::MIN,
            index_job: None,
            opened: cache.opened,
            opened_at: HashMap::new(),
            open_jobs: HashMap::new(),
            open_err: HashMap::new(),
            favorites: HashSet::new(),
            actions: Vec::new(),
            own_job: None,
            fav_queue: load_fav_queue(),
            flush_job: None,
            flushed: false,
            owner: String::new(),
            rev: 1,
            toasts: Vec::new(),
            unauthorized: false,
        };
        p.rebuild_favorites();
        // Changes still waiting to be sent are already part of what the player sees.
        for op in p.fav_queue.clone() {
            p.apply_fav_local(&op.song, op.on, None);
        }
        p
    }

    fn save_cache(&self) {
        let c = DiskCache { index: self.index.clone(), opened: self.opened.clone() };
        if let Ok(s) = serde_json::to_string(&c) {
            let _ = std::fs::create_dir_all(cache_path().parent().unwrap());
            let tmp = cache_path().with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, cache_path());
            }
        }
    }

    fn rebuild_favorites(&mut self) {
        if let Some(d) = self.opened.get(FAVORITES) {
            self.favorites = d.songs.iter().flat_map(|s| [s.id.clone(), s.slug.clone()]).filter(|s| !s.is_empty()).collect();
        }
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.contains(id)
    }

    pub fn loading_index(&self) -> bool {
        self.index_job.is_some()
    }

    pub fn loading(&self, id: &str) -> bool {
        self.open_jobs.contains_key(id)
    }

    pub fn loading_own(&self) -> bool {
        self.own_job.is_some()
    }

    pub fn find(&self, id: &str) -> Option<&Playlist> {
        self.index.iter().find(|p| p.id == id)
    }

    /// The player's own playlists (favorites first), for the picker.
    pub fn own(&self) -> Vec<Playlist> {
        self.index.iter().filter(|p| p.is_own()).cloned().collect()
    }

    /// Fetch the index if it's missing or old. `token`: with it, the player's own come too.
    pub fn refresh(&mut self, token: Option<&Token>, now: f64, force: bool) {
        if self.index_job.is_none() && (force || now - self.index_at > TTL || self.stale) {
            self.index_at = now;
            let t = token.cloned();
            self.index_job = Some(spawn(move || types::playlists(t.as_ref())));
        }
        // Favorites membership (for the ♥ on every row).
        if token.is_some() && !self.open_jobs.contains_key(FAVORITES) && now - self.opened_at.get(FAVORITES).copied().unwrap_or(f64::MIN) > TTL {
            self.open(FAVORITES, token, now, true);
        }
    }

    /// Fetch a playlist's songs (if missing / old, or `force`).
    pub fn open(&mut self, id: &str, token: Option<&Token>, now: f64, force: bool) {
        if self.open_jobs.contains_key(id) {
            return;
        }
        let fresh = self.opened.contains_key(id) && now - self.opened_at.get(id).copied().unwrap_or(f64::MIN) < TTL;
        if fresh && !force {
            return;
        }
        if id == FAVORITES && token.is_none() {
            return;
        }
        self.opened_at.insert(id.to_string(), now);
        let (i, t) = (id.to_string(), token.cloned());
        self.open_jobs.insert(id.to_string(), spawn(move || types::playlist(&i, t.as_ref())));
    }

    /// Load the songs of every own playlist that isn't open yet (for the picker's checkmarks).
    pub fn load_own(&mut self, token: Option<&Token>) {
        let Some(t) = token.cloned() else { return };
        if self.own_job.is_some() {
            return;
        }
        let missing: Vec<String> = self.own().into_iter().map(|p| p.id).filter(|id| !self.opened.contains_key(id)).collect();
        if missing.is_empty() {
            return;
        }
        self.own_job = Some(spawn(move || missing.into_iter().map(|id| { let r = types::playlist(&id, Some(&t)); (id, r) }).collect()));
    }

    /// Does this own playlist contain the song? None while its songs aren't known.
    pub fn contains(&self, playlist: &str, song: &str) -> Option<bool> {
        if playlist == FAVORITES {
            return Some(self.is_favorite(song));
        }
        self.opened.get(playlist).map(|d| d.songs.iter().any(|s| s.id == song || s.slug == song))
    }

    pub fn poll(&mut self, now: f64) {
        let _ = now;
        let mut changed = false;
        if let Some(r) = poll(&mut self.index_job) {
            match r {
                Ok(list) => {
                    self.index = list;
                    self.index_loaded = true;
                    self.index_err = None;
                    self.stale = false;
                    changed = true;
                }
                Err(e) => {
                    self.note_err(&e);
                    self.index_err = Some(e);
                }
            }
            self.rev += 1;
        }
        let done: Vec<String> = self.open_jobs.keys().cloned().collect();
        for id in done {
            let mut slot = self.open_jobs.remove(&id);
            match poll(&mut slot) {
                Some(Ok(d)) => {
                    self.open_err.remove(&id);
                    self.opened.insert(id.clone(), d);
                    if id == FAVORITES {
                        self.rebuild_favorites();
                        let mine: Vec<FavOp> = self.fav_queue.iter().filter(|o| o.belongs_to(&self.owner)).cloned().collect();
                        for op in mine {
                            self.apply_fav_local(&op.song, op.on, None);
                        }
                    }
                    changed = true;
                    self.rev += 1;
                }
                Some(Err(e)) => {
                    self.note_err(&e);
                    self.open_err.insert(id.clone(), e);
                    self.rev += 1;
                }
                None => {
                    if let Some(j) = slot {
                        self.open_jobs.insert(id, j);
                    }
                }
            }
        }
        if let Some(list) = poll(&mut self.own_job) {
            for (id, r) in list {
                if let Ok(d) = r {
                    self.opened.insert(id, d);
                    changed = true;
                }
            }
            self.rev += 1;
        }
        // Finished edits.
        let mut i = 0;
        while i < self.actions.len() {
            match poll(&mut self.actions[i].job) {
                None if self.actions[i].job.is_some() => i += 1,
                r => {
                    let a = self.actions.remove(i);
                    match r {
                        Some(Ok(done)) => self.apply_done(done),
                        Some(Err(e)) => self.fail(a, &e),
                        // `what` is the action's message with a {reason} slot.
                        None => self.toasts.push(a.what.replace("{reason}", t!("core.playlists.unknown"))),
                    }
                    changed = true;
                    self.rev += 1;
                }
            }
        }
        if let Some((left, needs_login)) = poll(&mut self.flush_job) {
            // Changes made while the flush ran win over what's left of the old queue.
            let mut q = left;
            for op in std::mem::take(&mut self.fav_queue) {
                queue_fav(&mut q, op);
            }
            self.fav_queue = q;
            save_fav_queue(&self.fav_queue);
            if needs_login {
                self.unauthorized = true;
            }
            self.opened_at.remove(FAVORITES);
        }
        if changed {
            self.save_cache();
        }
    }

    fn note_err(&mut self, e: &ApiError) {
        if *e == ApiError::Unauthorized {
            self.unauthorized = true;
        }
    }

    fn apply_done(&mut self, done: Done) {
        match done {
            Done::Created(p) => {
                self.index.retain(|x| x.id != p.id && x.id != "new");
                let at = self.index.iter().position(|x| !x.is_favorites()).unwrap_or(self.index.len());
                let songs = self.opened.remove("new").map(|d| d.songs).unwrap_or_default();
                self.opened.insert(p.id.clone(), PlaylistDetail { playlist: p.clone(), songs });
                self.index.insert(at, p);
            }
            Done::Updated(p) => {
                if let Some(x) = self.index.iter_mut().find(|x| x.id == p.id) {
                    *x = p.clone();
                }
                if let Some(d) = self.opened.get_mut(&p.id) {
                    d.playlist = p;
                }
            }
            Done::Deleted => {}
            Done::Count(id, n) => {
                if let Some(x) = self.index.iter_mut().find(|x| x.id == id) {
                    x.song_count = n;
                }
                if let Some(d) = self.opened.get_mut(&id) {
                    d.playlist.song_count = n;
                }
            }
            Done::Fav(queued) => {
                if queued {
                    save_fav_queue(&self.fav_queue);
                }
            }
        }
    }

    fn fail(&mut self, a: Action, e: &ApiError) {
        self.note_err(e);
        // A favorite that couldn't reach the server waits in the queue instead.
        if let (Some(op), true) = (a.fav.clone(), is_transient(e)) {
            queue_fav(&mut self.fav_queue, op);
            save_fav_queue(&self.fav_queue);
            return;
        }
        if let Some(i) = a.undo.index {
            self.index = i;
        }
        if let Some((id, d)) = a.undo.detail {
            match d {
                Some(d) => {
                    self.opened.insert(id, d);
                }
                None => {
                    self.opened.remove(&id);
                }
            }
        }
        if let Some(f) = a.undo.favorites {
            self.favorites = f;
        }
        let why = match e.code() {
            Some("limit_reached") => t!("core.playlists.limit").to_string(),
            Some("forbidden") => t!("core.playlists.not_yours").to_string(),
            Some("not_found") | Some("song_not_found") => t!("core.playlists.not_found").to_string(),
            _ => e.message(),
        };
        self.toasts.push(a.what.replace("{reason}", &why));
        // Reconcile with the server.
        self.index_at = f64::MIN;
        if let Some(id) = a.refetch {
            self.opened_at.remove(&id);
        }
    }

    fn snapshot(&self, playlist: Option<&str>) -> Undo {
        Undo {
            index: Some(self.index.clone()),
            detail: playlist.map(|id| (id.to_string(), self.opened.get(id).cloned())),
            favorites: Some(self.favorites.clone()),
        }
    }

    fn push(&mut self, job: Job<Result<Done, ApiError>>, undo: Undo, what: &'static str, refetch: Option<String>, fav: Option<FavOp>) {
        self.actions.push(Action { job: Some(job), undo, what, refetch, fav });
        self.rev += 1;
    }

    /// Change membership in the favorites set + the opened favorites list + its count.
    fn apply_fav_local(&mut self, song: &str, on: bool, as_song: Option<RemoteSong>) {
        let had = self.favorites.contains(song);
        if on {
            self.favorites.insert(song.to_string());
        } else {
            let slug_or_id: Vec<String> = self.opened.get(FAVORITES).map(|d| d.songs.iter().filter(|s| s.id == song || s.slug == song).flat_map(|s| [s.id.clone(), s.slug.clone()]).collect()).unwrap_or_default();
            self.favorites.remove(song);
            for k in slug_or_id {
                self.favorites.remove(&k);
            }
        }
        if let Some(d) = self.opened.get_mut(FAVORITES) {
            if on && !d.songs.iter().any(|s| s.id == song || s.slug == song) {
                if let Some(s) = as_song {
                    d.songs.push(s);
                }
            } else if !on {
                d.songs.retain(|s| s.id != song && s.slug != song);
            }
            d.playlist.song_count = d.songs.len() as u64;
        }
        if had != on {
            if let Some(x) = self.index.iter_mut().find(|x| x.is_favorites()) {
                x.song_count = if on { x.song_count + 1 } else { x.song_count.saturating_sub(1) };
            }
        }
    }

    /// ♥ toggle. Optimistic; offline (no token) it goes straight into the queue.
    pub fn set_favorite(&mut self, song: &str, on: bool, as_song: RemoteSong, token: Option<&Token>) {
        let undo = self.snapshot(Some(FAVORITES));
        self.apply_fav_local(song, on, Some(as_song));
        self.rev += 1;
        let op = FavOp { song: song.to_string(), on, user: self.owner.clone() };
        match token {
            Some(t) => {
                let t = t.clone();
                let o = op.clone();
                let job = spawn(move || types::playlist_song(FAVORITES, &o.song, o.on, &t).map(|_| Done::Fav(false)));
                self.push(job, undo, if on { t!("core.playlists.fail_fav_add") } else { t!("core.playlists.fail_fav_remove") }, Some(FAVORITES.into()), Some(op));
            }
            None => {
                queue_fav(&mut self.fav_queue, op);
                save_fav_queue(&self.fav_queue);
            }
        }
        self.save_cache();
    }

    /// Send queued favorite changes once per online session.
    pub fn flush(&mut self, token: Option<&Token>, online: bool) {
        if !online {
            self.flushed = false;
            return;
        }
        if self.flushed || self.flush_job.is_some() || self.fav_queue.is_empty() {
            return;
        }
        let Some(t) = token.cloned() else { return };
        self.flushed = true;
        // Other players' changes stay queued for their next session.
        let (q, others): (Vec<FavOp>, Vec<FavOp>) = std::mem::take(&mut self.fav_queue).into_iter().partition(|o| o.belongs_to(&self.owner));
        self.fav_queue = others;
        if q.is_empty() {
            return;
        }
        self.flush_job = Some(spawn(move || {
            let mut left = Vec::new();
            let mut needs_login = false;
            let mut stop = false;
            for op in q {
                if stop {
                    left.push(op);
                    continue;
                }
                match types::playlist_song(FAVORITES, &op.song, op.on, &t) {
                    Ok(_) => {}
                    Err(ApiError::Unauthorized) => {
                        needs_login = true;
                        stop = true;
                        left.push(op);
                    }
                    Err(e) if is_transient(&e) => {
                        stop = true;
                        left.push(op);
                    }
                    Err(_) => {} // the server will never take this one (e.g. song gone)
                }
            }
            (left, needs_login)
        }));
    }

    pub fn create(&mut self, title: &str, first_song: Option<RemoteSong>, token: &Token) {
        let undo = self.snapshot(None);
        let songs: Vec<String> = first_song.iter().map(|s| s.id.clone()).collect();
        // Placeholder until the server answers.
        let p = Playlist { id: "new".into(), kind: "user".into(), title: title.to_string(), song_count: songs.len() as u64, is_public: Some(false), ..Default::default() };
        let at = self.index.iter().position(|x| !x.is_favorites()).unwrap_or(self.index.len());
        self.index.insert(at, p.clone());
        self.opened.insert("new".into(), PlaylistDetail { playlist: p, songs: first_song.into_iter().collect() });
        let (t, title) = (token.clone(), title.to_string());
        self.push(spawn(move || types::create_playlist(&title, &songs, &t).map(Done::Created)), undo, t!("core.playlists.fail_create"), None, None);
    }

    pub fn rename(&mut self, id: &str, title: &str, token: &Token) {
        let undo = self.snapshot(Some(id));
        for x in self.index.iter_mut().filter(|x| x.id == id) {
            x.title = title.to_string();
        }
        if let Some(d) = self.opened.get_mut(id) {
            d.playlist.title = title.to_string();
        }
        let (t, i, body) = (token.clone(), id.to_string(), serde_json::json!({ "title": title.trim() }));
        self.push(spawn(move || types::patch_playlist(&i, body, &t).map(Done::Updated)), undo, t!("core.playlists.fail_rename"), Some(id.into()), None);
    }

    pub fn set_public(&mut self, id: &str, public: bool, token: &Token) {
        let undo = self.snapshot(Some(id));
        for x in self.index.iter_mut().filter(|x| x.id == id) {
            x.is_public = Some(public);
        }
        if let Some(d) = self.opened.get_mut(id) {
            d.playlist.is_public = Some(public);
        }
        let (t, i, body) = (token.clone(), id.to_string(), serde_json::json!({ "isPublic": public }));
        self.push(spawn(move || types::patch_playlist(&i, body, &t).map(Done::Updated)), undo, t!("core.playlists.fail_public"), Some(id.into()), None);
    }

    pub fn delete(&mut self, id: &str, token: &Token) {
        let undo = self.snapshot(Some(id));
        self.index.retain(|x| x.id != id);
        self.opened.remove(id);
        let (t, i) = (token.clone(), id.to_string());
        self.push(spawn(move || types::delete_playlist(&i, &t).map(|_| Done::Deleted)), undo, t!("core.playlists.fail_delete"), None, None);
    }

    /// Add (at the end) or remove a song in an own playlist (favorites go through `set_favorite`).
    pub fn set_song(&mut self, id: &str, song: RemoteSong, add: bool, token: &Token) {
        let key = song.id.clone();
        if id == FAVORITES {
            return self.set_favorite(&key, add, song, Some(token));
        }
        let undo = self.snapshot(Some(id));
        if let Some(d) = self.opened.get_mut(id) {
            if add {
                if !d.songs.iter().any(|s| s.id == key || (!song.slug.is_empty() && s.slug == song.slug)) {
                    d.songs.push(song.clone());
                }
            } else {
                d.songs.retain(|s| s.id != key && (song.slug.is_empty() || s.slug != song.slug));
            }
            d.playlist.song_count = d.songs.len() as u64;
        }
        if let Some(x) = self.index.iter_mut().find(|x| x.id == id) {
            x.song_count = if add { x.song_count + 1 } else { x.song_count.saturating_sub(1) };
            if let Some(n) = self.opened.get(id).map(|d| d.songs.len() as u64) {
                x.song_count = n;
            }
        }
        let (t, i, s) = (token.clone(), id.to_string(), key);
        let job = spawn(move || types::playlist_song(&i, &s, add, &t).map(|n| Done::Count(i.clone(), n)));
        self.push(job, undo, if add { t!("core.playlists.fail_add") } else { t!("core.playlists.fail_remove") }, Some(id.into()), None);
    }

    /// Move a song one place up (-1) or down (+1); sends the full new order.
    pub fn move_song(&mut self, id: &str, index: usize, dir: i32, token: &Token) -> Option<usize> {
        let undo = self.snapshot(Some(id));
        let d = self.opened.get_mut(id)?;
        let to = index as i32 + dir;
        if to < 0 || to as usize >= d.songs.len() || index >= d.songs.len() {
            return None;
        }
        d.songs.swap(index, to as usize);
        let order: Vec<String> = d.songs.iter().map(|s| s.id.clone()).collect();
        let (t, i, body) = (token.clone(), id.to_string(), serde_json::json!({ "songs": order }));
        self.push(spawn(move || types::patch_playlist(&i, body, &t).map(Done::Updated)), undo, t!("core.playlists.fail_reorder"), Some(id.into()), None);
        Some(to as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fav_queue_keeps_last_change_per_song() {
        let mut q = Vec::new();
        let op = |song: &str, on: bool, user: &str| FavOp { song: song.into(), on, user: user.into() };
        queue_fav(&mut q, op("a", true, "x"));
        queue_fav(&mut q, op("b", true, "x"));
        queue_fav(&mut q, op("a", false, "x"));
        assert_eq!(q, vec![op("b", true, "x"), op("a", false, "x")]);
        // Another player's change of the same song is kept apart.
        queue_fav(&mut q, op("a", true, "y"));
        assert_eq!(q.len(), 3);
        assert!(op("a", true, "y").belongs_to("y") && !op("a", true, "y").belongs_to("x"));
        assert!(op("a", true, "").belongs_to("x"), "queues from older versions go up with anyone");
        // Old files without a user still load.
        let old: Vec<FavOp> = serde_json::from_str(r#"[{"song":"a","on":true}]"#).unwrap();
        assert_eq!(old, vec![op("a", true, "")]);
        assert!(!serde_json::to_string(&old).unwrap().contains("user"));
    }

    #[test]
    fn transient_errors() {
        assert!(is_transient(&ApiError::Network("x".into())));
        assert!(is_transient(&ApiError::Server(502)));
        assert!(!is_transient(&ApiError::Unauthorized));
        assert!(!is_transient(&ApiError::Rejected { status: 404, code: "song_not_found".into(), file: None }));
    }

    #[test]
    fn playlist_json() {
        let j = r#"{"playlists":[{"id":"favorites","kind":"favorites","title":"Favorites","description":"","songCount":3,
            "covers":["/a.png",null,"/b.png"],"isPublic":false,"owner":{"username":"liliya","displayName":"Liliya"},"url":"/api/playlists/favorites"},
            {"id":"genre-house","kind":"genre","title":"House","songCount":"7","owner":null}]}"#;
        let r: types::PlaylistsResponse = serde_json::from_str(j).unwrap();
        assert_eq!(r.playlists.len(), 2);
        assert!(r.playlists[0].is_favorites() && r.playlists[0].is_own());
        assert_eq!(r.playlists[0].covers, vec!["/a.png", "/b.png"]);
        assert_eq!(r.playlists[1].song_count, 0); // a string count isn't a number
        assert!(r.playlists[1].is_public.is_none() && !r.playlists[1].is_own());
    }
}
