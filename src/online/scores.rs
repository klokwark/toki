//! Score upload with an offline queue.
//!
//! Rules: network errors / 5xx / anything unexpected → the score waits in
//! `<data>/pending-scores-<player>.json` and is retried on the next start and after each
//! successful upload; 401 → kept, the player is asked to log in again; 400 / 404 → dropped
//! (logged). Each account has its own file so a run never goes up under someone else's name;
//! `pending-scores.json` holds runs played logged out (and queues from older versions) and goes
//! up with whoever logs in next.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::api::{ApiError, Token};
use super::net::{spawn, Job};
use super::types::{submit_score, ScoreResult, ScoreSubmit};

/// At most this many scores wait offline (the oldest go first).
const MAX_QUEUE: usize = 500;

static QUEUE: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The queue file of one player ("" = nobody logged in).
pub fn queue_path_for(owner: &str) -> PathBuf {
    let base = match std::env::var("TOKI_SCORE_QUEUE") {
        Ok(p) => PathBuf::from(p),
        Err(_) => crate::song::data_dir().join("pending-scores.json"),
    };
    let key = file_key(owner);
    if key.is_empty() {
        return base;
    }
    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("pending-scores").to_string();
    base.with_file_name(format!("{stem}-{key}.json"))
}

/// A player name as a file name part: lowercase, only `a-z 0-9 _ -`.
fn file_key(owner: &str) -> String {
    owner
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(64)
        .collect()
}

/// The files a flush for `owner` empties: theirs, then the logged-out one.
fn flush_paths(owner: &str) -> Vec<PathBuf> {
    let mut v = vec![queue_path_for(owner)];
    let shared = queue_path_for("");
    if !v.contains(&shared) {
        v.push(shared);
    }
    v
}

fn flush_files(owner: &str, token: &Token) -> FlushReport {
    let mut all = FlushReport::default();
    for p in flush_paths(owner) {
        if all.needs_login {
            all.left += {
                let _g = lock();
                load_queue(&p).len()
            };
            continue;
        }
        let r = flush_file(&p, token);
        all.uploaded += r.uploaded;
        all.dropped += r.dropped;
        all.left += r.left;
        all.needs_login |= r.needs_login;
    }
    all
}

pub fn load_queue(path: &Path) -> Vec<ScoreSubmit> {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_queue(path: &Path, q: &[ScoreSubmit]) {
    if q.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    if let Ok(s) = serde_json::to_string_pretty(q) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// A fresh run id: 32 random hex chars.
pub fn new_run_id() -> String {
    let mut b = [0u8; 16];
    if getrandom::fill(&mut b).is_err() {
        // No OS randomness (practically never): std's randomly keyed hasher over the clock.
        use std::hash::{BuildHasher, Hasher};
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        for (i, chunk) in b.chunks_mut(8).enumerate() {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(now);
            h.write_usize(i);
            chunk.copy_from_slice(&h.finish().to_le_bytes());
        }
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Give every entry without a usable run id one. True if any changed (the caller saves, so a
/// retry later sends the same id).
pub fn fill_run_ids(q: &mut [ScoreSubmit]) -> bool {
    let mut changed = false;
    for s in q.iter_mut().filter(|s| !(8..=64).contains(&s.run_id.len())) {
        s.run_id = new_run_id();
        changed = true;
    }
    changed
}

/// Add one score to the queue file.
pub fn enqueue_at(path: &Path, mut s: ScoreSubmit) -> usize {
    fill_run_ids(std::slice::from_mut(&mut s));
    let mut q = load_queue(path);
    q.push(s);
    if q.len() > MAX_QUEUE {
        let extra = q.len() - MAX_QUEUE;
        q.drain(..extra);
    }
    save_queue(path, &q);
    q.len()
}

/// Server answered "this entry will never be accepted": drop it instead of retrying forever.
fn drop_worthy(e: &ApiError) -> bool {
    // Any 4xx the server won't change its mind about (400, 403, 404, 409, 410, 422…); a retry
    // can only help after 401 (log in), 408 (timeout) and 429 (slow down).
    let final_4xx = |s: u16| (400..500).contains(&s) && !matches!(s, 401 | 408 | 429);
    match e {
        ApiError::InvalidRequest(_) => true,
        ApiError::Rejected { status, .. } => final_4xx(*status),
        ApiError::Server(s) => final_4xx(*s),
        _ => false,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlushReport {
    pub uploaded: usize,
    pub dropped: usize,
    /// Still waiting.
    pub left: usize,
    /// A 401 stopped the flush.
    pub needs_login: bool,
}

/// Send queued scores in order; keeps what can't go now. `send` is the HTTP call (tests fake it).
pub fn flush_with(q: &mut Vec<ScoreSubmit>, mut send: impl FnMut(&ScoreSubmit) -> Result<ScoreResult, ApiError>) -> FlushReport {
    let mut rep = FlushReport::default();
    while let Some(s) = q.first() {
        match send(s) {
            Ok(_) => {
                q.remove(0);
                rep.uploaded += 1;
            }
            Err(ApiError::Unauthorized) => {
                rep.needs_login = true;
                break;
            }
            Err(e) if drop_worthy(&e) => {
                elog!("[scores] dropping queued score for {} ({}): {}", s.song, s.difficulty, e.message());
                q.remove(0);
                rep.dropped += 1;
            }
            Err(_) => break,
        }
    }
    rep.left = q.len();
    rep
}

fn flush_file(path: &Path, token: &Token) -> FlushReport {
    let _g = lock();
    let mut q = load_queue(path);
    if q.is_empty() {
        return FlushReport::default();
    }
    // Scores queued by older versions: fix their ids on disk before the first try.
    if fill_run_ids(&mut q) {
        save_queue(path, &q);
    }
    let rep = flush_with(&mut q, |s| submit_score(s, token));
    save_queue(path, &q);
    if rep.uploaded + rep.dropped > 0 {
        elog!("[scores] queue: {} uploaded, {} dropped, {} waiting", rep.uploaded, rep.dropped, rep.left);
    }
    rep
}

/// Upload everything waiting for `owner` (and the logged-out runs).
pub fn flush_async(token: Token, owner: String) -> Job<FlushReport> {
    spawn(move || flush_files(&owner, &token))
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Uploaded(ScoreResult),
    /// Saved for later (offline / server trouble); the message says why.
    Queued(String),
    /// Kept in the queue; the session is dead.
    NeedsLogin,
    /// The server refused this score for good (unknown song ...).
    Dropped(String),
}

/// Decide what a failed upload means for this score (pure: tested).
pub fn classify(e: &ApiError) -> Outcome {
    match e {
        ApiError::Unauthorized => Outcome::NeedsLogin,
        e if drop_worthy(e) => Outcome::Dropped(e.message()),
        e => Outcome::Queued(e.message()),
    }
}

/// Upload one score (results screen). No token = offline: straight into `owner`'s queue.
/// After a successful upload the queue is flushed too.
pub fn submit_async(mut s: ScoreSubmit, token: Option<Token>, owner: String) -> Job<(Outcome, usize)> {
    fill_run_ids(std::slice::from_mut(&mut s));
    spawn(move || {
        let path = queue_path_for(&owner);
        let Some(t) = token else {
            let _g = lock();
            let n = enqueue_at(&path, s);
            return (Outcome::Queued("offline".into()), n);
        };
        match submit_score(&s, &t) {
            Ok(r) => {
                let rep = flush_files(&owner, &t);
                (Outcome::Uploaded(r), rep.left)
            }
            Err(e) => {
                let out = classify(&e);
                match &out {
                    Outcome::Dropped(m) => {
                        elog!("[scores] not uploaded ({} {}): {m}", s.song, s.difficulty);
                        let _g = lock();
                        (out, load_queue(&path).len())
                    }
                    _ => {
                        let _g = lock();
                        let n = enqueue_at(&path, s);
                        (out, n)
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(song: &str, score: u64) -> ScoreSubmit {
        ScoreSubmit { song: song.into(), difficulty: "hard".into(), score, accuracy: 95.0, max_combo: 10, perfect: 9, great: 1, good: 0, miss: 0, failed: false, run_id: String::new() }
    }

    fn ok() -> Result<ScoreResult, ApiError> {
        Ok(ScoreResult::default())
    }

    #[test]
    fn every_player_has_their_own_queue_file() {
        let base = queue_path_for("");
        let a = queue_path_for("Alice");
        assert_eq!(a, queue_path_for(" alice "), "same player, same file");
        assert_ne!(a, base);
        assert_ne!(a, queue_path_for("bob"));
        assert_eq!(a.parent(), base.parent());
        let name = queue_path_for("../x y").file_name().unwrap().to_string_lossy().to_string();
        assert!(name.ends_with("-___x_y.json") && !name.contains('/'), "{name}");
        assert_eq!(flush_paths("alice"), vec![a, base.clone()]);
        assert_eq!(flush_paths(""), vec![base]);
    }

    #[test]
    fn queue_file_roundtrip_and_cap() {
        let dir = std::env::temp_dir().join(format!("toki-queue-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("pending.json");
        let _ = std::fs::remove_file(&p);
        assert!(load_queue(&p).is_empty());
        assert_eq!(enqueue_at(&p, entry("a", 1)), 1);
        assert_eq!(enqueue_at(&p, entry("b", 2)), 2);
        let q = load_queue(&p);
        assert_eq!(q.iter().map(|s| (s.song.as_str(), s.score)).collect::<Vec<_>>(), vec![("a", 1), ("b", 2)]);
        assert!(q.iter().all(|s| s.run_id.len() == 32), "queued scores get a run id");
        save_queue(&p, &[]);
        assert!(!p.exists());
        for i in 0..(MAX_QUEUE + 3) {
            enqueue_at(&p, entry("s", i as u64));
        }
        let q = load_queue(&p);
        assert_eq!(q.len(), MAX_QUEUE);
        assert_eq!(q[0].score, 3);
        // A broken file is treated as empty, not a crash.
        std::fs::write(&p, "{not json").unwrap();
        assert!(load_queue(&p).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flush_uploads_in_order_and_stops_on_network_error() {
        let mut q = vec![entry("a", 1), entry("b", 2), entry("c", 3)];
        let mut sent = Vec::new();
        let rep = flush_with(&mut q, |s| {
            sent.push(s.song.clone());
            if s.song == "b" {
                Err(ApiError::Network("timeout".into()))
            } else {
                ok()
            }
        });
        assert_eq!(sent, vec!["a", "b"]);
        assert_eq!(rep, FlushReport { uploaded: 1, dropped: 0, left: 2, needs_login: false });
        assert_eq!(q.iter().map(|s| s.song.as_str()).collect::<Vec<_>>(), vec!["b", "c"]);
    }

    #[test]
    fn flush_keeps_on_5xx_and_401_and_drops_400_404() {
        let mut q = vec![entry("gone", 1), entry("bad", 2), entry("ok", 3), entry("later", 4)];
        let rep = flush_with(&mut q, |s| match s.song.as_str() {
            "gone" => Err(ApiError::Rejected { status: 404, code: "not_found".into(), file: None }),
            "bad" => Err(ApiError::InvalidRequest(vec![])),
            "ok" => ok(),
            _ => Err(ApiError::Server(503)),
        });
        assert_eq!(rep, FlushReport { uploaded: 1, dropped: 2, left: 1, needs_login: false });
        assert_eq!(q[0].song, "later");

        let mut q = vec![entry("a", 1), entry("b", 2)];
        let rep = flush_with(&mut q, |_| Err(ApiError::Unauthorized));
        assert!(rep.needs_login);
        assert_eq!(q.len(), 2);
    }

    #[test]
    fn classify_outcomes() {
        assert!(matches!(classify(&ApiError::Unauthorized), Outcome::NeedsLogin));
        assert!(matches!(classify(&ApiError::Network("x".into())), Outcome::Queued(_)));
        assert!(matches!(classify(&ApiError::Server(500)), Outcome::Queued(_)));
        assert!(matches!(classify(&ApiError::Server(404)), Outcome::Dropped(_)));
        assert!(matches!(classify(&ApiError::Rejected { status: 400, code: "invalid_request".into(), file: None }), Outcome::Dropped(_)));
        assert!(matches!(classify(&ApiError::RateLimited), Outcome::Queued(_)));
    }

    #[test]
    fn run_ids_are_random_hex_and_survive_the_queue() {
        let a = new_run_id();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        let many: std::collections::HashSet<String> = (0..2000).map(|_| new_run_id()).collect();
        assert_eq!(many.len(), 2000);

        // Sent as "runId"; omitted when empty; old queue files without it still load.
        let mut s = entry("a", 1);
        assert!(!serde_json::to_string(&s).unwrap().contains("runId"));
        s.run_id = a.clone();
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(&format!("\"runId\":\"{a}\"")), "{json}");
        let old: ScoreSubmit = serde_json::from_str(r#"{"song":"x","difficulty":"hard","score":1,"accuracy":90.0,"maxCombo":1,"perfect":1,"great":0,"good":0,"miss":0,"failed":false}"#).unwrap();
        assert!(old.run_id.is_empty());

        // The queue keeps an entry's id, so every retry sends the same one; entries from older
        // versions get one, once.
        let dir = std::env::temp_dir().join(format!("toki-runid-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("q.json");
        enqueue_at(&p, entry("b", 2));
        let first = load_queue(&p)[0].run_id.clone();
        assert_eq!(first.len(), 32);
        assert_eq!(load_queue(&p)[0].run_id, first);
        let mut q = vec![old, s.clone()];
        assert!(fill_run_ids(&mut q));
        assert_eq!(q[0].run_id.len(), 32);
        assert_eq!(q[1].run_id, a, "an existing id is never replaced");
        assert!(!fill_run_ids(&mut q));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
