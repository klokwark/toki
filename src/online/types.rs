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

#[derive(Clone, Debug, Default, Deserialize)]
pub struct FileEntry {
    pub name: String,
    #[serde(default, deserialize_with = "de_u64")]
    pub size: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DownloadInfo {
    #[serde(default)]
    pub manifest: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub files: Vec<FileEntry>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct UserRef {
    #[serde(default)]
    pub username: String,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub image: Option<String>,
    #[serde(default, rename = "displayName", deserialize_with = "de_opt_str")]
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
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

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SongsResponse {
    #[serde(default)]
    pub songs: Vec<RemoteSong>,
}

/// GET /api/songs?kind=&sort=&q=
pub fn songs(kind: &str, sort: &str, q: &str, token: Option<&Token>) -> Result<Vec<RemoteSong>, ApiError> {
    let mut path = format!("/api/songs?kind={}", enc(kind));
    if !sort.is_empty() {
        path += &format!("&sort={}", enc(sort));
    }
    if !q.trim().is_empty() {
        path += &format!("&q={}", enc(q.trim()));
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
}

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
}

pub fn my_songs(token: &Token) -> Result<Vec<RemoteSong>, ApiError> {
    call_json::<SongsResponse>(Method::Get, "/api/game/songs", Some(token), None).map(|r| r.songs)
}

pub fn delete_song(id: &str, token: &Token) -> Result<(), ApiError> {
    call_json::<serde_json::Value>(Method::Delete, &format!("/api/game/songs/{}", enc(id)), Some(token), None).map(|_| ())
}

pub(crate) fn parse_song_response(status: u16, body: &str) -> Result<RemoteSong, ApiError> {
    super::api::parse_json::<SongResponse>(status, body).map(|r| r.song)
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
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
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
        let s = ScoreSubmit { song: "rezadead-pretend".into(), difficulty: "hard".into(), score: 1_284_550, accuracy: 96.32, max_combo: 188, perfect: 261, great: 31, good: 21, miss: 7, failed: false };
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
        let s = ScoreSubmit { song: "rezadead-pretend".into(), difficulty: "hard".into(), score: 777, accuracy: 90.0, max_combo: 1, perfect: 1, great: 0, good: 0, miss: 0, failed: false };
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
}
