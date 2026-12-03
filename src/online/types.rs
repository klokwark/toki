//! Typed requests / responses of the online features (songs, scores, leaderboards, friends,
//! profiles, player maps) and the blocking calls for them. Run them through `net::spawn`.

use serde::{Deserialize, Deserializer, Serialize};

use super::api::{call_json, enc, ApiError, Method, Token};

/// Ids may come as strings or numbers; keep them as strings.
fn de_id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(match v {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    })
}

fn de_opt_str<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        _ => None,
    })
}

/// A string that may be null / missing.
fn de_str<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(de_opt_str(d)?.unwrap_or_default())
}

/// A list of strings that may be null / missing; non-strings are skipped.
fn de_strs<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(match v {
        Some(serde_json::Value::Array(a)) => a.into_iter().filter_map(|x| x.as_str().map(str::to_string)).filter(|x| !x.trim().is_empty()).collect(),
        _ => Vec::new(),
    })
}

/// Numbers that may arrive as floats ("score": 1234.0) or be missing.
fn de_u64<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0).round() as u64))).unwrap_or(0))
}

fn de_opt_u64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0).round() as u64))))
}

// ---------------------------------------------------------------- songs

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct FileEntry {
    pub name: String,
    #[serde(default, deserialize_with = "de_u64")]
    pub size: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct DownloadInfo {
    #[serde(default)]
    pub manifest: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub files: Vec<FileEntry>,
    /// The song as one encrypted `.toki` (its file name under `base`), or None for a plain
    /// folder of files.
    #[serde(default)]
    pub package: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct UserRef {
    #[serde(default, deserialize_with = "de_id", skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub image: Option<String>,
    #[serde(default, rename = "displayName", deserialize_with = "de_opt_str")]
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RemoteSong {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub bpm: f64,
    #[serde(default, rename = "durationMs", deserialize_with = "de_u64")]
    pub duration_ms: u64,
    #[serde(default, rename = "coverUrl", deserialize_with = "de_opt_str")]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub difficulties: Vec<String>,
    #[serde(default, deserialize_with = "de_u64")]
    pub plays: u64,
    #[serde(default)]
    pub showcase: bool,
    #[serde(default)]
    pub charter: Option<UserRef>,
    #[serde(default)]
    pub download: Option<DownloadInfo>,
    #[serde(default, deserialize_with = "de_str")]
    pub genre: String,
    #[serde(default, deserialize_with = "de_strs")]
    pub moods: Vec<String>,
    #[serde(default, rename = "createdAt", deserialize_with = "de_str")]
    pub created_at: String,
    /// Player maps are reviewed: "pending", "public", "rejected" or "hidden" (taken down).
    /// Empty for songs the server says nothing about (studio songs, older answers).
    #[serde(default, deserialize_with = "de_str")]
    pub status: String,
    /// Why a map was rejected / taken down.
    #[serde(default, rename = "reviewNote", deserialize_with = "de_str")]
    pub review_note: String,
    #[serde(default, rename = "submittedAt", deserialize_with = "de_str")]
    pub submitted_at: String,
}

impl RemoteSong {
    /// Local folder name: studio songs use the slug, player songs their id.
    pub fn folder(&self) -> String {
        if let Some(f) = self.download.as_ref().map(|d| d.folder.clone()).filter(|f| !f.is_empty()) {
            return f;
        }
        if self.kind == "player" || self.slug.is_empty() {
            self.id.clone()
        } else {
            self.slug.clone()
        }
    }
    pub fn has_difficulty(&self, d: &str) -> bool {
        self.difficulties.iter().any(|x| x.eq_ignore_ascii_case(d))
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SongsResponse {
    #[serde(default)]
    pub songs: Vec<RemoteSong>,
}

/// GET /api/songs?kind=&sort=&q=
pub fn songs(kind: &str, sort: &str, q: &str, token: Option<&Token>) -> Result<Vec<RemoteSong>, ApiError> {
    songs_filtered(kind, sort, q, "", "", token)
}

/// GET /api/songs?kind=&sort=&q=&genre=&mood=
pub fn songs_filtered(kind: &str, sort: &str, q: &str, genre: &str, mood: &str, token: Option<&Token>) -> Result<Vec<RemoteSong>, ApiError> {
    let mut path = format!("/api/songs?kind={}", enc(kind));
    for (k, v) in [("sort", sort), ("q", q.trim()), ("genre", genre), ("mood", mood)] {
        if !v.is_empty() {
            path += &format!("&{k}={}", enc(v));
        }
    }
    call_json::<SongsResponse>(Method::Get, &path, token, None).map(|r| r.songs)
}

// ---------------------------------------------------------------- scores

/// Body of POST /api/game/scores (also what the offline queue stores).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScoreSubmit {
    pub song: String,
    pub difficulty: String,
    pub score: u64,
    /// Percent, 0–100.
    pub accuracy: f64,
    #[serde(rename = "maxCombo")]
    pub max_combo: u32,
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub miss: u32,
    pub failed: bool,
    /// One id per finished run (8–64 chars): the server stores a run with the same id once,
    /// so a retry after a lost answer can't add it twice. Queue entries from older versions
    /// have none and get one before they're sent.
    #[serde(rename = "runId", default, skip_serializing_if = "String::is_empty")]
    pub run_id: String,
}

#[allow(dead_code)] // mirrors the server's answer; not every field is shown yet
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ScoreResult {
    #[serde(default)]
    pub grade: String,
    #[serde(default, rename = "newBest")]
    pub new_best: bool,
    /// The best score on record (number or object, depending on the server).
    #[serde(default)]
    pub best: serde_json::Value,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub rank: Option<u64>,
    #[serde(default, rename = "previousRank", deserialize_with = "de_opt_u64")]
    pub previous_rank: Option<u64>,
}

impl ScoreResult {
    #[cfg(test)]
    pub fn best_score(&self) -> Option<u64> {
        self.best.as_u64().or_else(|| self.best.get("score").and_then(|s| s.as_u64()))
    }
}

pub fn submit_score(s: &ScoreSubmit, token: &Token) -> Result<ScoreResult, ApiError> {
    let body = serde_json::to_string(s).map_err(|e| ApiError::BadResponse(e.to_string()))?;
    call_json(Method::Post, "/api/game/scores", Some(token), Some(body))
}

// ---------------------------------------------------------------- leaderboards

#[derive(Clone, Debug, Default, Deserialize)]
pub struct MeRank {
    #[serde(default, deserialize_with = "de_u64")]
    pub rank: u64,
    #[serde(default, deserialize_with = "de_u64")]
    pub score: u64,
}

#[allow(dead_code)] // mirrors the server's answer; not every field is shown yet
#[derive(Clone, Debug, Default, Deserialize)]
pub struct BoardEntry {
    #[serde(default, deserialize_with = "de_u64")]
    pub rank: u64,
    #[serde(default)]
    pub user: UserRef,
    #[serde(default, deserialize_with = "de_u64")]
    pub score: u64,
    #[serde(default)]
    pub accuracy: f64,
    #[serde(default, rename = "maxCombo", deserialize_with = "de_u64")]
    pub max_combo: u64,
    #[serde(default)]
    pub grade: String,
    #[serde(default, rename = "fullCombo")]
    pub full_combo: bool,
    #[serde(default, rename = "createdAt")]
    pub created_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Board {
    #[serde(default, deserialize_with = "de_u64")]
    pub total: u64,
    #[serde(default)]
    pub me: Option<MeRank>,
    #[serde(default)]
    pub entries: Vec<BoardEntry>,
}

pub fn leaderboard(song: &str, difficulty: &str, friends: bool, limit: u32, token: Option<&Token>) -> Result<Board, ApiError> {
    let mut path = format!("/api/leaderboards/{}?difficulty={}&limit={limit}&offset=0", enc(song), enc(difficulty));
    if friends {
        path += "&scope=friends";
    }
    call_json(Method::Get, &path, token, None)
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SongRef {
    #[serde(default, deserialize_with = "de_id")]
    pub id: String,
    #[serde(default)]
    pub slug: String,
}

#[allow(dead_code)] // mirrors the server's answer; not every field is shown yet
#[derive(Clone, Debug, Default, Deserialize)]
pub struct OnlineBest {
    #[serde(default)]
    pub song: SongRef,
    #[serde(default)]
    pub difficulty: String,
    #[serde(default, deserialize_with = "de_u64")]
    pub score: u64,
    #[serde(default)]
    pub accuracy: f64,
    #[serde(default)]
    pub grade: String,
    #[serde(default, rename = "fullCombo")]
    pub full_combo: bool,
    #[serde(default, rename = "maxCombo", deserialize_with = "de_u64")]
    pub max_combo: u64,
    #[serde(default)]
    pub at: String,
}

#[derive(Deserialize)]
struct BestsResponse {
    #[serde(default)]
    bests: Vec<OnlineBest>,
}

pub fn bests(token: &Token) -> Result<Vec<OnlineBest>, ApiError> {
    call_json::<BestsResponse>(Method::Get, "/api/game/bests", Some(token), None).map(|r| r.bests)
}

// ---------------------------------------------------------------- friends

#[allow(dead_code)] // mirrors the server's answer; not every field is shown yet
#[derive(Clone, Debug, Default, Deserialize)]
pub struct SongBrief {
    #[serde(default, deserialize_with = "de_id")]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default, rename = "coverUrl", deserialize_with = "de_opt_str")]
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct LastPlayed {
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub song: SongBrief,
    #[serde(default, deserialize_with = "de_u64")]
    pub score: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Friend {
    #[serde(default, deserialize_with = "de_id")]
    pub id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub image: Option<String>,
    #[serde(default, rename = "lastPlayed")]
    pub last_played: Option<LastPlayed>,
    #[serde(default, rename = "displayName", deserialize_with = "de_opt_str")]
    pub display_name: Option<String>,
    /// Has an open live-events stream right now.
    #[serde(default)]
    pub online: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Incoming {
    #[serde(default, deserialize_with = "de_id")]
    pub id: String,
    #[serde(default, rename = "createdAt")]
    pub created_at: String,
    #[serde(default)]
    pub from: UserRef,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Outgoing {
    #[serde(default, deserialize_with = "de_id")]
    pub id: String,
    #[serde(default, rename = "createdAt")]
    pub created_at: String,
    #[serde(default)]
    pub to: UserRef,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Friends {
    #[serde(default)]
    pub friends: Vec<Friend>,
    #[serde(default)]
    pub incoming: Vec<Incoming>,
    #[serde(default)]
    pub outgoing: Vec<Outgoing>,
}

pub fn friends(token: &Token) -> Result<Friends, ApiError> {
    call_json(Method::Get, "/api/friends", Some(token), None)
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AddFriend {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub username: String,
}

/// `target`: a player name or a friend code (ABCD-1234).
pub fn add_friend(target: &str, token: &Token) -> Result<AddFriend, ApiError> {
    let body = serde_json::json!({ "target": target.trim() }).to_string();
    call_json(Method::Post, "/api/friends", Some(token), Some(body))
}

/// accept / decline an incoming request.
pub fn answer_friend(id: &str, accept: bool, token: &Token) -> Result<(), ApiError> {
    let body = serde_json::json!({ "action": if accept { "accept" } else { "decline" } }).to_string();
    call_json::<serde_json::Value>(Method::Patch, &format!("/api/friends/{}", enc(id)), Some(token), Some(body)).map(|_| ())
}

/// Unfriend, or cancel an outgoing request.
pub fn remove_friend(id: &str, token: &Token) -> Result<(), ApiError> {
    call_json::<serde_json::Value>(Method::Delete, &format!("/api/friends/{}", enc(id)), Some(token), None).map(|_| ())
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct FeedItem {
    #[serde(default)]
    pub user: UserRef,
    #[serde(default)]
    pub song: SongBrief,
    #[serde(default)]
    pub difficulty: String,
    #[serde(default, deserialize_with = "de_u64")]
    pub score: u64,
    #[serde(default)]
    pub grade: String,
    #[serde(default, rename = "fullCombo")]
    pub full_combo: bool,
    #[serde(default, rename = "createdAt")]
    pub created_at: String,
    #[serde(default, rename = "beatMeBy")]
    pub beat_me_by: Option<i64>,
}

#[derive(Deserialize)]
struct FeedResponse {
    #[serde(default)]
    feed: Vec<FeedItem>,
}

pub fn feed(token: &Token) -> Result<Vec<FeedItem>, ApiError> {
    call_json::<FeedResponse>(Method::Get, "/api/friends/feed", Some(token), None).map(|r| r.feed)
}

// ---------------------------------------------------------------- playlists

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Playlist {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    /// favorites | user | curated | genre | mood
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, deserialize_with = "de_str")]
    pub description: String,
    #[serde(default, rename = "songCount", deserialize_with = "de_u64")]
    pub song_count: u64,
    /// Up to 4 cover URLs for the collage.
    #[serde(default, deserialize_with = "de_strs")]
    pub covers: Vec<String>,
    /// Only on the player's own playlists.
    #[serde(default, rename = "isPublic", skip_serializing_if = "Option::is_none")]
    pub is_public: Option<bool>,
    #[serde(default)]
    pub owner: Option<UserRef>,
    #[serde(default, deserialize_with = "de_str")]
    pub url: String,
}

impl Playlist {
    pub fn is_favorites(&self) -> bool {
        self.kind == "favorites" || self.id == FAVORITES
    }
    /// The player's own (favorites or one they made).
    pub fn is_own(&self) -> bool {
        self.is_favorites() || self.kind == "user"
    }
}

pub const FAVORITES: &str = "favorites";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PlaylistsResponse {
    #[serde(default)]
    pub playlists: Vec<Playlist>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PlaylistDetail {
    #[serde(default)]
    pub playlist: Playlist,
    #[serde(default)]
    pub songs: Vec<RemoteSong>,
}

#[derive(Deserialize)]
struct PlaylistResponse {
    playlist: Playlist,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SongCount {
    #[serde(default, rename = "songCount", deserialize_with = "de_u64")]
    pub song_count: u64,
}

/// GET /api/playlists (with a token it adds the player's own).
pub fn playlists(token: Option<&Token>) -> Result<Vec<Playlist>, ApiError> {
    call_json::<PlaylistsResponse>(Method::Get, "/api/playlists", token, None).map(|r| r.playlists)
}

/// GET /api/playlists/{id}: the playlist and its songs in order.
pub fn playlist(id: &str, token: Option<&Token>) -> Result<PlaylistDetail, ApiError> {
    call_json(Method::Get, &format!("/api/playlists/{}", enc(id)), token, None)
}

/// POST /api/playlists
pub fn create_playlist(title: &str, songs: &[String], token: &Token) -> Result<Playlist, ApiError> {
    let body = serde_json::json!({ "title": title.trim(), "isPublic": false, "songs": songs }).to_string();
    call_json::<PlaylistResponse>(Method::Post, "/api/playlists", Some(token), Some(body)).map(|r| r.playlist)
}

/// PATCH /api/playlists/{id} with any of title / isPublic / songs (full new order).
pub fn patch_playlist(id: &str, patch: serde_json::Value, token: &Token) -> Result<Playlist, ApiError> {
    call_json::<PlaylistResponse>(Method::Patch, &format!("/api/playlists/{}", enc(id)), Some(token), Some(patch.to_string())).map(|r| r.playlist)
}

pub fn delete_playlist(id: &str, token: &Token) -> Result<(), ApiError> {
    call_json::<serde_json::Value>(Method::Delete, &format!("/api/playlists/{}", enc(id)), Some(token), None).map(|_| ())
}

/// PUT (add at the end) or DELETE a song in a playlist. Returns the new song count.
pub fn playlist_song(id: &str, song: &str, add: bool, token: &Token) -> Result<u64, ApiError> {
    let path = format!("/api/playlists/{}/songs/{}", enc(id), enc(song));
    let m = if add { Method::Put } else { Method::Delete };
    call_json::<SongCount>(m, &path, Some(token), if add { Some("{}".into()) } else { None }).map(|r| r.song_count)
}

// ---------------------------------------------------------------- rankings

#[allow(dead_code)] // mirrors the server's answer; not every field is shown yet
#[derive(Clone, Debug, Default, Deserialize)]
pub struct RankedPlayer {
    #[serde(default, deserialize_with = "de_u64")]
    pub rank: u64,
    #[serde(default)]
    pub user: UserRef,
    #[serde(default, rename = "totalScore", deserialize_with = "de_u64")]
    pub total_score: u64,
    #[serde(default, rename = "sRanks", deserialize_with = "de_u64")]
    pub s_ranks: u64,
    #[serde(default, rename = "fullCombos", deserialize_with = "de_u64")]
    pub full_combos: u64,
    #[serde(default, rename = "songsPlayed", deserialize_with = "de_u64")]
    pub songs_played: u64,
    #[serde(default, rename = "avgAccuracy")]
    pub avg_accuracy: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Rankings {
    #[serde(default)]
    pub players: Vec<RankedPlayer>,
    #[serde(default)]
    pub me: Option<RankedPlayer>,
    #[serde(default, deserialize_with = "de_u64")]
    pub total: u64,
}

/// GET /api/rankings?scope=global|friends&limit=&offset=
pub fn rankings(friends: bool, limit: u32, offset: u64, token: Option<&Token>) -> Result<Rankings, ApiError> {
    let scope = if friends { "friends" } else { "global" };
    call_json(Method::Get, &format!("/api/rankings?scope={scope}&limit={limit}&offset={offset}"), token, None)
}

// ---------------------------------------------------------------- live events

/// `event: friend` — something changed between the player and `user`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct FriendEvent {
    /// request | accepted | declined | cancelled | removed
    #[serde(default, rename = "type")]
    pub kind: String,
    /// "me": done by the player (another device / the website), "them": by the other player.
    #[serde(default)]
    pub by: String,
    #[serde(default, rename = "friendshipId", deserialize_with = "de_id")]
    pub friendship_id: String,
    #[serde(default)]
    pub user: UserRef,
}

/// `event: presence`
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Presence {
    #[serde(default, rename = "userId", deserialize_with = "de_id")]
    pub user_id: String,
    #[serde(default)]
    pub online: bool,
}

// ---------------------------------------------------------------- players / profiles

#[derive(Deserialize)]
struct PlayersResponse {
    #[serde(default)]
    players: Vec<UserRef>,
}

pub fn search_players(q: &str, token: Option<&Token>) -> Result<Vec<UserRef>, ApiError> {
    call_json::<PlayersResponse>(Method::Get, &format!("/api/players?q={}", enc(q.trim())), token, None).map(|r| r.players)
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Stats {
    #[serde(default, rename = "globalRank", deserialize_with = "de_opt_u64")]
    pub global_rank: Option<u64>,
    #[serde(default, rename = "totalScore", deserialize_with = "de_u64")]
    pub total_score: u64,
    #[serde(default, rename = "sRanks", deserialize_with = "de_u64")]
    pub s_ranks: u64,
    #[serde(default, rename = "fullCombos", deserialize_with = "de_u64")]
    pub full_combos: u64,
    #[serde(default, rename = "songsPlayed", deserialize_with = "de_u64")]
    pub songs_played: u64,
    #[serde(default, rename = "avgAccuracy")]
    pub avg_accuracy: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub username: String,
    #[serde(default, rename = "displayName", deserialize_with = "de_opt_str")]
    pub display_name: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub image: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub bio: Option<String>,
    #[serde(default, rename = "joinedAt")]
    pub joined_at: String,
    /// A slug, or an object with title / slug.
    #[serde(default, rename = "favoriteSong")]
    pub favorite_song: serde_json::Value,
    #[serde(default)]
    pub stats: Stats,
    #[serde(default, rename = "friendCount", deserialize_with = "de_u64")]
    pub friend_count: u64,
    #[serde(default, rename = "recentClears")]
    pub recent_clears: Vec<serde_json::Value>,
    #[serde(default)]
    pub maps: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Relationship {
    #[serde(default)]
    pub state: String,
    #[serde(default, rename = "friendshipId", deserialize_with = "de_opt_str")]
    pub friendship_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ProfileResponse {
    #[serde(default)]
    pub player: Profile,
    #[serde(default)]
    pub relationship: Option<Relationship>,
}

pub fn profile(username: &str, token: Option<&Token>) -> Result<ProfileResponse, ApiError> {
    call_json(Method::Get, &format!("/api/players/{}", enc(username)), token, None)
}

/// PATCH /api/me/profile
pub fn edit_profile(display_name: &str, bio: &str, token: &Token) -> Result<(), ApiError> {
    let body = serde_json::json!({ "displayName": display_name.trim(), "bio": bio.trim() }).to_string();
    call_json::<serde_json::Value>(Method::Patch, "/api/me/profile", Some(token), Some(body)).map(|_| ())
}

/// A readable title for loosely typed song values (`favoriteSong`, `recentClears[i].song`).
pub fn song_title(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
        serde_json::Value::Object(o) => o
            .get("title")
            .and_then(|t| t.as_str())
            .or_else(|| o.get("song").and_then(|s| s.get("title")).and_then(|t| t.as_str()))
            .or_else(|| o.get("slug").and_then(|t| t.as_str()))
            .map(str::to_string),
        _ => None,
    }
}

// ---------------------------------------------------------------- my maps

#[derive(Deserialize)]
struct SongResponse {
    song: RemoteSong,
    /// POST / PUT answer the review state next to the song.
    #[serde(default, deserialize_with = "de_str")]
    status: String,
    #[serde(default, rename = "reviewNote", deserialize_with = "de_str")]
    review_note: String,
    #[serde(default, rename = "submittedAt", deserialize_with = "de_str")]
    submitted_at: String,
}

/// `event: map` — a moderator acted on one of the player's maps.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct MapEvent {
    #[serde(default, deserialize_with = "de_id")]
    pub id: String,
    #[serde(default, deserialize_with = "de_str")]
    pub title: String,
    #[serde(default, deserialize_with = "de_str")]
    pub status: String,
    #[serde(default, deserialize_with = "de_str")]
    pub note: String,
}

pub fn my_songs(token: &Token) -> Result<Vec<RemoteSong>, ApiError> {
    call_json::<SongsResponse>(Method::Get, "/api/game/songs", Some(token), None).map(|r| r.songs)
}

pub fn delete_song(id: &str, token: &Token) -> Result<(), ApiError> {
    call_json::<serde_json::Value>(Method::Delete, &format!("/api/game/songs/{}", enc(id)), Some(token), None).map(|_| ())
}

pub(crate) fn parse_song_response(status: u16, body: &str) -> Result<RemoteSong, ApiError> {
    super::api::parse_json::<SongResponse>(status, body).map(|r| {
        let mut s = r.song;
        if s.status.is_empty() {
            s.status = r.status;
        }
        if s.review_note.is_empty() {
            s.review_note = r.review_note;
        }
        if s.submitted_at.is_empty() {
            s.submitted_at = r.submitted_at;
        }
        s
    })
}

/// The counter-notice page for a map that was taken down or suspended.
pub fn counter_notice_url(song_id: &str) -> String {
    super::api::site_url(&format!("/dmca?song={}#counter", super::api::enc(song_id)))
}

/// Where rights holders file a copyright notice (a legal process: a page, not an in-game form).
pub fn copyright_notice_url() -> String {
    super::api::site_url("/dmca#notice")
}

/// Offline for everyone and open to a counter-notice: taken down for good ("hidden"), or
/// "suspended" after a copyright notice while a moderator checks it.
pub fn disputable(status: &str) -> bool {
    matches!(status, "hidden" | "suspended")
}

// ---------------------------------------------------------------- time

/// "2026-11-15T21:45:31.123Z" -> unix seconds.
pub fn parse_iso(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, time) = s.split_once(['T', ' '])?;
    let mut d = date.split('-');
    let (y, m, dd): (i64, i64, i64) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?, d.next()?.parse().ok()?);
    let t = time.trim_end_matches('Z');
    let (t, off) = match t.rfind(['+', '-']) {
        Some(i) if i >= 5 => {
            let (a, b) = t.split_at(i);
            let sign = if b.starts_with('-') { -1 } else { 1 };
            let b = &b[1..];
            let (oh, om) = b.split_once(':').unwrap_or((b.get(..2).unwrap_or("0"), b.get(2..).unwrap_or("0")));
            (a, sign * (oh.parse::<i64>().unwrap_or(0) * 3600 + om.parse::<i64>().unwrap_or(0) * 60))
        }
        _ => (t, 0),
    };
    let mut p = t.split(':');
    let hh: i64 = p.next()?.parse().ok()?;
    let mm: i64 = p.next()?.parse().ok()?;
    let ss: f64 = p.next().unwrap_or("0").parse().ok()?;
    // Days from civil (Howard Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss as i64 - off)
}

/// Unix seconds -> "2026-11-16T08:30:00Z" (for items made locally from live events).
pub fn iso_from_unix(t: i64) -> String {
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    // Civil from days (Howard Hinnant).
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

/// "just now", "5 min ago", "3 h ago", "2 d ago", "4 w ago".
pub fn ago(iso: &str, now: i64) -> String {
    let Some(t) = parse_iso(iso) else { return String::new() };
    let d = (now - t).max(0);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86399 => format!("{} h ago", d / 3600),
        86400..=1_209_599 => format!("{} d ago", d / 86400),
        _ => format!("{} w ago", d / 604800),
    }
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// 1234567 -> "1,234,567"
pub fn thousands(n: u64) -> String {
    use crate::i18n::Lang;
    // Each language's group separator: 1,234 · 1.234 · 1 234 (a no-break space).
    let sep = match crate::i18n::current() {
        Lang::De | Lang::Es | Lang::Tr => '.',
        Lang::Ru | Lang::Fr | Lang::Pl => '\u{a0}',
        Lang::En | Lang::Ja => ',',
    };
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {

    /// The logged-in 0.3.2 endpoints on the real server. Needs a session token of a (test)
    /// account; every change is undone at the end:
    /// `TOKI_TEST_TOKEN=<token> cargo test --bin toki live_contract_authed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_contract_authed() {
        let t = Token::new(&std::env::var("TOKI_TEST_TOKEN").expect("set TOKI_TEST_TOKEN")).expect("token");
        // Live events: the stream opens and says hello.
        let live = crate::online::live::Live::start(t.clone());
        let (mut connected, mut hello) = (false, false);
        for _ in 0..150 {
            while let Some(m) = live.try_recv() {
                match m {
                    crate::online::live::LiveMsg::Connected => connected = true,
                    crate::online::live::LiveMsg::Event(n, d) => {
                        println!("event {n}: {d}");
                        hello |= n == "hello";
                    }
                    crate::online::live::LiveMsg::Down(why, _) => println!("stream down: {why}"),
                    crate::online::live::LiveMsg::Unauthorized => panic!("events: 401 — token not valid"),
                }
            }
            if hello {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(connected && hello, "events stream: connected={connected} hello={hello}");
        drop(live);
        let f = friends(&t).expect("friends");
        println!("friends: {} ({} online), {} in, {} out", f.friends.len(), f.friends.iter().filter(|x| x.online).count(), f.incoming.len(), f.outgoing.len());
        let r = rankings(true, 10, 0, Some(&t)).expect("friends rankings");
        println!("friends rankings: {} of {}, me: {:?}", r.players.len(), r.total, r.me.as_ref().map(|m| m.rank));
        // Index with the player's own lists first.
        let list = playlists(Some(&t)).expect("playlists");
        assert!(list.first().map(|p| p.is_favorites()).unwrap_or(false), "favorites first");
        // Favorites: toggle one song and put it back.
        let studio = songs("studio", "", "", None).expect("songs");
        let (a, b) = (&studio[0], &studio[1]);
        let fav = playlist(FAVORITES, Some(&t)).expect("favorites");
        let had = fav.songs.iter().any(|s| s.id == a.id);
        playlist_song(FAVORITES, &a.slug, !had, &t).expect("favorite toggle (slug in the path)");
        let now = playlist(FAVORITES, Some(&t)).unwrap().songs.iter().any(|s| s.id == a.id);
        assert_eq!(now, !had);
        playlist_song(FAVORITES, &a.id, had, &t).expect("favorite restore");
        let public = fav.playlist.is_public.unwrap_or(false);
        patch_playlist(FAVORITES, serde_json::json!({ "isPublic": !public }), &t).expect("favorites show on profile");
        patch_playlist(FAVORITES, serde_json::json!({ "isPublic": public }), &t).expect("favorites restore");
        assert!(delete_playlist(FAVORITES, &t).is_err(), "favorites can't be deleted");
        // Own playlist: create, add, reorder, remove, rename, delete.
        let p = create_playlist("toki-selftest", &[a.id.clone()], &t).expect("create");
        assert_eq!(p.kind, "user");
        assert_eq!(playlist_song(&p.id, &b.id, true, &t).expect("add"), 2);
        assert_eq!(playlist_song(&p.id, &b.id, true, &t).expect("add again = no-op"), 2);
        patch_playlist(&p.id, serde_json::json!({ "songs": [b.id, a.id] }), &t).expect("reorder");
        let d = playlist(&p.id, Some(&t)).expect("open own");
        assert_eq!(d.songs.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), vec![b.id.clone(), a.id.clone()]);
        assert_eq!(playlist_song(&p.id, &a.id, false, &t).expect("remove"), 1);
        let renamed = patch_playlist(&p.id, serde_json::json!({ "title": "toki-selftest 2", "isPublic": true }), &t).expect("rename");
        assert_eq!((renamed.title.as_str(), renamed.is_public), ("toki-selftest 2", Some(true)));
        delete_playlist(&p.id, &t).expect("delete");
        assert!(playlist(&p.id, Some(&t)).is_err(), "deleted playlist still opens");
        println!("playlists: create / add / reorder / remove / rename / delete OK, favorites restored");
    }

    /// The 0.3.2 endpoints on the real server, through the game's own calls and parsers:
    /// `cargo test --bin toki live_contract -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_contract() {
        let studio = songs("studio", "", "", None).expect("songs");
        assert!(!studio.is_empty());
        let tagged = studio.iter().filter(|s| !s.genre.is_empty() || !s.moods.is_empty()).count();
        println!("studio: {} songs, {tagged} tagged", studio.len());
        for s in &studio {
            for m in &s.moods {
                assert!(crate::song::MOODS.contains(&m.as_str()), "{}: unknown mood {m:?}", s.slug);
            }
            assert!(super::parse_iso(&s.created_at).is_some(), "{}: createdAt {:?}", s.slug, s.created_at);
        }
        // Server-side filters.
        let g = studio.iter().find(|s| !s.genre.is_empty()).unwrap().genre.clone();
        let by_genre = songs_filtered("studio", "", "", &g, "", None).expect("genre filter");
        assert!(!by_genre.is_empty() && by_genre.iter().all(|s| s.genre == g), "genre={g}");
        let m = studio.iter().find(|s| !s.moods.is_empty()).unwrap().moods[0].clone();
        let by_mood = songs_filtered("studio", "", "", "", &m, None).expect("mood filter");
        assert!(!by_mood.is_empty() && by_mood.iter().all(|s| s.moods.contains(&m)), "mood={m}");
        // Playlists: index, then every kind opened once.
        let list = playlists(None).expect("playlists");
        println!("playlists: {} ({:?})", list.len(), list.iter().map(|p| p.kind.as_str()).collect::<std::collections::BTreeSet<_>>());
        let mut kinds = std::collections::HashSet::new();
        for p in &list {
            if kinds.insert(p.kind.clone()) {
                let d = playlist(&p.id, None).expect("playlist");
                assert_eq!(d.playlist.id, p.id);
                assert_eq!(d.songs.len() as u64, d.playlist.song_count, "{}", p.id);
                println!("  {} {:?}: {} songs", p.kind, p.title, d.songs.len());
            }
        }
        assert_eq!(playlist(FAVORITES, None).map(|_| ()), Err(ApiError::Unauthorized));
        let r = rankings(false, 5, 0, None).expect("rankings");
        println!("rankings: {} of {}", r.players.len(), r.total);
        assert_eq!(rankings(true, 5, 0, None).map(|_| ()), Err(ApiError::Unauthorized));
        // Auth is optional on the index: a dead token is treated as no token (public lists only).
        let bogus = Token::new("not-a-real-session-token").unwrap();
        let anon = playlists(Some(&bogus)).expect("playlists with a dead token");
        assert!(anon.iter().all(|p| !p.is_own()));
    }

    use super::*;
    use crate::online::api::parse_json;

    #[test]
    fn songs_list() {
        let body = r#"{"songs":[{"id":"7c1e8a2e-1111-4a5b-9c0d-123456789abc","slug":"rezadead-pretend","kind":"studio","title":"pretend",
            "artist":"RezaDead","bpm":110,"durationMs":104000,"coverUrl":"/media/covers/p.png","difficulties":["easy","normal","hard","expert"],
            "plays":42,"showcase":true,"charter":null,"download":{"manifest":"/api/downloads/songs/manifest.json","folder":"rezadead-pretend",
            "base":"/api/downloads/songs/rezadead-pretend/","files":[{"name":"audio.mp3","size":3800000}]}},
            {"id":"b2","slug":"my-map","kind":"player","title":"Mine","artist":"Me","bpm":128.5,"durationMs":90000.0,"coverUrl":null,
             "difficulties":["hard"],"plays":0,"charter":{"username":"vexa","image":null}}]}"#;
        let r: SongsResponse = parse_json(200, body).unwrap();
        assert_eq!(r.songs.len(), 2);
        let a = &r.songs[0];
        assert_eq!(a.folder(), "rezadead-pretend");
        assert_eq!(a.duration_ms, 104000);
        assert!(a.has_difficulty("EXPERT"));
        assert_eq!(a.download.as_ref().unwrap().files[0].size, 3800000);
        let b = &r.songs[1];
        assert_eq!(b.folder(), "b2");
        assert_eq!(b.charter.as_ref().unwrap().username, "vexa");
        assert_eq!(b.duration_ms, 90000);
        assert!(b.cover_url.is_none());
    }

    #[test]
    fn score_body_and_result() {
        let s = ScoreSubmit { song: "rezadead-pretend".into(), difficulty: "hard".into(), score: 1_284_550, accuracy: 96.32, max_combo: 188, perfect: 261, great: 31, good: 21, miss: 7, failed: false, run_id: String::new() };
        let v: serde_json::Value = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(v["maxCombo"], 188);
        assert_eq!(v["miss"], 7);
        assert_eq!(v["failed"], false);
        assert!(v.get("max_combo").is_none());
        let r: ScoreResult = parse_json(201, r#"{"grade":"S","newBest":true,"best":1284550,"rank":12,"previousRank":40}"#).unwrap();
        assert!(r.new_best);
        assert_eq!((r.rank, r.previous_rank, r.best_score()), (Some(12), Some(40), Some(1284550)));
        let r: ScoreResult = parse_json(201, r#"{"grade":"F","newBest":false,"best":{"score":5},"rank":null,"previousRank":null}"#).unwrap();
        assert_eq!((r.rank, r.best_score()), (None, Some(5)));
    }

    #[test]
    fn board_and_bests() {
        let b: Board = parse_json(200, r#"{"total":120,"me":{"rank":7,"score":900000},"entries":[{"rank":1,"user":{"username":"vexa","image":"/a.png"},
            "score":1300000,"accuracy":99.1,"maxCombo":500,"grade":"SS","fullCombo":true,"createdAt":"2026-11-10T10:00:00Z"}]}"#).unwrap();
        assert_eq!(b.total, 120);
        assert_eq!(b.me.as_ref().unwrap().rank, 7);
        assert_eq!(b.entries[0].user.username, "vexa");
        assert!(b.entries[0].full_combo);
        let b: Board = parse_json(200, r#"{"total":0,"me":null,"entries":[]}"#).unwrap();
        assert!(b.me.is_none());
        let r: BestsResponse = parse_json(200, r#"{"bests":[{"song":{"id":"x","slug":"rezadead-pretend"},"difficulty":"hard","score":10,
            "accuracy":91.5,"grade":"A","fullCombo":false,"maxCombo":3,"at":"2026-11-01T00:00:00Z"}]}"#).unwrap();
        assert_eq!(r.bests[0].song.slug, "rezadead-pretend");
    }

    #[test]
    fn friends_feed_players_profile() {
        let f: Friends = parse_json(200, r#"{"friends":[{"id":5,"username":"vexa","image":null,"lastPlayed":{"at":"2026-11-15T20:00:00Z",
            "song":{"title":"pretend","slug":"rezadead-pretend"},"score":12345}},{"id":"6","username":"nolast","image":null,"lastPlayed":null}],
            "incoming":[{"id":"r1","createdAt":"2026-11-15T19:00:00Z","from":{"username":"kai","image":null}}],
            "outgoing":[{"id":"r2","createdAt":"2026-11-15T19:00:00Z","to":{"username":"mo","image":"/m.png"}}]}"#).unwrap();
        assert_eq!(f.friends[0].id, "5");
        assert_eq!(f.friends[0].last_played.as_ref().unwrap().song.title, "pretend");
        assert!(f.friends[1].last_played.is_none());
        assert_eq!(f.incoming[0].from.username, "kai");
        assert_eq!(f.outgoing[0].to.image.as_deref(), Some("/m.png"));
        let a: AddFriend = parse_json(201, r#"{"status":"requested","username":"vexa"}"#).unwrap();
        assert_eq!(a.status, "requested");
        let fe: FeedResponse = parse_json(200, r#"{"feed":[{"user":{"username":"vexa","image":null},"song":{"id":"s1","title":"X","slug":"x",
            "coverUrl":"/c.png"},"difficulty":"hard","score":500000,"grade":"S","fullCombo":false,"createdAt":"2026-11-15T21:00:00Z","beatMeBy":12400}]}"#).unwrap();
        assert_eq!(fe.feed[0].beat_me_by, Some(12400));
        let p: PlayersResponse = parse_json(200, r#"{"players":[{"username":"vexa","displayName":"Vexa","image":null}]}"#).unwrap();
        assert_eq!(p.players[0].display_name.as_deref(), Some("Vexa"));
        let pr: ProfileResponse = parse_json(200, r#"{"player":{"username":"vexa","displayName":"Vexa","image":null,"bio":"hi","joinedAt":"2026-01-01T00:00:00Z",
            "favoriteSong":"rezadead-pretend","stats":{"globalRank":3,"totalScore":99999999,"sRanks":10,"fullCombos":4,"songsPlayed":30,"avgAccuracy":95.5},
            "friendCount":12,"recentClears":[{"song":{"title":"pretend"},"score":1,"grade":"S"}],"maps":[]},
            "relationship":{"state":"incoming","friendshipId":"r9"}}"#).unwrap();
        assert_eq!(pr.player.stats.global_rank, Some(3));
        assert_eq!(pr.relationship.as_ref().unwrap().friendship_id.as_deref(), Some("r9"));
        assert_eq!(song_title(&pr.player.favorite_song).as_deref(), Some("rezadead-pretend"));
        assert_eq!(song_title(&pr.player.recent_clears[0]).as_deref(), Some("pretend"));
        let pr: ProfileResponse = parse_json(200, r#"{"player":{"username":"x"},"relationship":null}"#).unwrap();
        assert!(pr.relationship.is_none());
    }

    /// Every call against the local stand-in API (scratch/mock_api.py):
    /// TOKI_API_URL=http://127.0.0.1:8765 TOKI_TEST_TOKEN=<token of starlit> cargo test mock_api -- --ignored
    #[test]
    #[ignore]
    fn mock_api_roundtrip() {
        let t = Token::new(&std::env::var("TOKI_TEST_TOKEN").unwrap()).unwrap();
        let studio = songs("studio", "", "", Some(&t)).unwrap();
        assert!(studio.iter().any(|s| s.slug == "rezadead-pretend"));
        let player = songs("player", "new", "pretend", None).unwrap();
        assert_eq!(player.len(), 1);
        assert!(player[0].download.as_ref().unwrap().files.iter().any(|f| f.name == "song.json"));
        let s = ScoreSubmit { song: "rezadead-pretend".into(), difficulty: "hard".into(), score: 777, accuracy: 90.0, max_combo: 1, perfect: 1, great: 0, good: 0, miss: 0, failed: false, run_id: crate::online::scores::new_run_id() };
        let r = submit_score(&s, &t).unwrap();
        assert_eq!(r.rank, Some(4));
        let gone = submit_score(&ScoreSubmit { song: "unknown-song".into(), ..s.clone() }, &t).unwrap_err();
        assert_eq!(gone.code(), Some("not_found"));
        let b = leaderboard("rezadead-pretend", "hard", false, 50, Some(&t)).unwrap();
        assert!(b.me.is_some());
        let fb = leaderboard("rezadead-pretend", "hard", true, 50, Some(&t)).unwrap();
        assert!(fb.entries.iter().all(|e| ["starlit", "vexa", "kai"].contains(&e.user.username.as_str())));
        assert!(bests(&t).unwrap().iter().any(|b| b.song.slug == "rezadead-pretend"));
        let f = friends(&t).unwrap();
        assert!(!f.friends.is_empty());
        assert_eq!(add_friend("nosuchplayer", &t).unwrap_err().code(), Some("not_found"));
        assert_eq!(add_friend("starlit", &t).unwrap_err().code(), Some("self"));
        assert_eq!(add_friend("vexa", &t).unwrap_err().code(), Some("already_friends"));
        if let Some(inc) = f.incoming.first() {
            answer_friend(&inc.id, true, &t).unwrap();
        }
        assert!(!feed(&t).unwrap().is_empty());
        assert!(search_players("ve", Some(&t)).unwrap().iter().any(|p| p.username == "vexa"));
        let p = profile("vexa", Some(&t)).unwrap();
        assert_eq!(p.relationship.unwrap().state, "friends");
        edit_profile("Starlit", "hi", &t).unwrap();
        remove_friend("f_vexa", &t).unwrap();
        assert_eq!(profile("vexa", Some(&t)).unwrap().relationship.unwrap().state, "none");
        assert_eq!(add_friend("vexa", &t).unwrap().status, "requested");
        let mine = my_songs(&t).unwrap();
        for m in &mine {
            delete_song(&m.id, &t).unwrap();
        }
        assert!(my_songs(&t).unwrap().is_empty());
    }

    #[test]
    fn time_helpers() {
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2026-11-15T21:45:31.500Z"), Some(1794779131));
        assert_eq!(parse_iso("2026-11-15T22:45:31+01:00"), Some(1794779131));
        assert_eq!(parse_iso("garbage"), None);
        for t in [0, 1794779131, 951782400, 4102444799] {
            assert_eq!(parse_iso(&iso_from_unix(t)), Some(t));
        }
        assert_eq!(iso_from_unix(1794779131), "2026-11-15T21:45:31Z");
        let now = 1794779131;
        assert_eq!(ago("2026-11-15T21:45:00Z", now), "just now");
        assert_eq!(ago("2026-11-15T21:40:31Z", now), "5 min ago");
        assert_eq!(ago("2026-11-15T18:45:31Z", now), "3 h ago");
        assert_eq!(ago("2026-11-13T21:45:31Z", now), "2 d ago");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(12), "12");
        assert_eq!(thousands(100), "100");
        assert_eq!(thousands(1000), "1,000");
    }

    #[test]
    fn review_status_comes_with_publish_answers_and_my_maps() {
        let s = parse_song_response(201, r#"{"song":{"id":"m1","title":"Mine","kind":"player"},"status":"pending","reviewNote":null,"submittedAt":"2026-11-16T10:00:00.000Z"}"#).unwrap();
        assert_eq!((s.status.as_str(), s.review_note.as_str(), s.submitted_at.as_str()), ("pending", "", "2026-11-16T10:00:00.000Z"));
        let s = parse_song_response(200, r#"{"song":{"id":"m1","title":"Mine"}}"#).unwrap();
        assert_eq!(s.status, "", "older answers: no status");
        let list: SongsResponse = parse_json(200, r#"{"songs":[{"id":"a","title":"A","status":"rejected","reviewNote":"credit missing"},{"id":"b","title":"B","status":"public"}]}"#).unwrap();
        assert_eq!(list.songs[0].review_note, "credit missing");
        assert_eq!(list.songs[1].status, "public");
        let e = parse_song_response(403, r#"{"error":"song_hidden_by_moderators"}"#).unwrap_err();
        assert_eq!(e.code(), Some("song_hidden_by_moderators"));
        assert!(counter_notice_url("a b").ends_with("/dmca?song=a%20b#counter"));
        assert!(disputable("suspended") && disputable("hidden") && !disputable("rejected") && !disputable("public"));
    }
}
