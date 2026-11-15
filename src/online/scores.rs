//! Score upload with an offline queue.
//!
//! Rules: network errors / 5xx / anything unexpected → the score waits in
//! `<data>/pending-scores.json` and is retried on the next start and after each successful
//! upload; 401 → kept, the player is asked to log in again; 400 / 404 → dropped (logged).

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

pub fn queue_path() -> PathBuf {
    if let Ok(p) = std::env::var("TOKI_SCORE_QUEUE") {
        return PathBuf::from(p);
    }
    crate::song::data_dir().join("pending-scores.json")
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

/// Add one score to the queue file.
pub fn enqueue_at(path: &Path, s: ScoreSubmit) -> usize {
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
    match e {
        ApiError::InvalidRequest(_) => true,
        ApiError::Rejected { status, .. } => *status == 400 || *status == 404,
        ApiError::Server(s) => *s == 400 || *s == 404,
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
                eprintln!("[scores] dropping queued score for {} ({}): {}", s.song, s.difficulty, e.message());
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
    let rep = flush_with(&mut q, |s| submit_score(s, token));
    save_queue(path, &q);
    if rep.uploaded + rep.dropped > 0 {
        eprintln!("[scores] queue: {} uploaded, {} dropped, {} waiting", rep.uploaded, rep.dropped, rep.left);
    }
    rep
}

/// Upload everything waiting in the queue file.
pub fn flush_async(token: Token) -> Job<FlushReport> {
    spawn(move || flush_file(&queue_path(), &token))
}

/// How many scores wait (read on a worker thread).
pub fn count_async() -> Job<usize> {
    spawn(|| {
        let _g = lock();
        load_queue(&queue_path()).len()
    })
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

/// Upload one score (results screen). No token = offline: straight into the queue.
/// After a successful upload the queue is flushed too.
pub fn submit_async(s: ScoreSubmit, token: Option<Token>) -> Job<(Outcome, usize)> {
    spawn(move || {
        let path = queue_path();
        let Some(t) = token else {
            let _g = lock();
            let n = enqueue_at(&path, s);
            return (Outcome::Queued("offline".into()), n);
        };
        match submit_score(&s, &t) {
            Ok(r) => {
                let rep = flush_file(&path, &t);
                (Outcome::Uploaded(r), rep.left)
            }
            Err(e) => {
                let out = classify(&e);
                match &out {
                    Outcome::Dropped(m) => {
                        eprintln!("[scores] not uploaded ({} {}): {m}", s.song, s.difficulty);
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
        ScoreSubmit { song: song.into(), difficulty: "hard".into(), score, accuracy: 95.0, max_combo: 10, perfect: 9, great: 1, good: 0, miss: 0, failed: false }
    }

    fn ok() -> Result<ScoreResult, ApiError> {
        Ok(ScoreResult::default())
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
        assert_eq!(q, vec![entry("a", 1), entry("b", 2)]);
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
}
