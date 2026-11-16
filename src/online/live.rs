//! Live events from tokigame.com: `GET /api/game/events` (server-sent events) on a worker
//! thread. Lines are `event:` / `data:` pairs, a blank line ends an event, `:` lines are
//! keep-alives (every 20 s). The thread reconnects with backoff (1, 2, 5, 10, 30 s) until
//! stopped; a 401 ends it for good (the session is gone).

use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use super::api::{self, Token};

pub enum LiveMsg {
    /// The stream is open (resync now).
    Connected,
    /// One event: (name, data).
    Event(String, String),
    /// The stream dropped; it reconnects after this many seconds.
    Down(String, u64),
    /// 401: the session is gone. The thread has stopped.
    Unauthorized,
}

/// Backoff after the n-th failed attempt in a row.
pub fn backoff(fails: u32) -> u64 {
    [1, 2, 5, 10, 30][(fails.saturating_sub(1) as usize).min(4)]
}

/// Incremental SSE parser: feed it lines, get whole events.
#[derive(Default)]
pub struct Parser {
    event: String,
    data: Vec<String>,
}

impl Parser {
    /// One line without its line ending. Returns an event when a blank line ends one.
    pub fn line(&mut self, line: &str) -> Option<(String, String)> {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            let had = !self.data.is_empty() || !self.event.is_empty();
            let ev = (std::mem::take(&mut self.event), std::mem::take(&mut self.data).join("\n"));
            return if had { Some((if ev.0.is_empty() { "message".into() } else { ev.0 }, ev.1)) } else { None };
        }
        if line.starts_with(':') {
            return None; // keep-alive comment
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = value.to_string(),
            "data" => self.data.push(value.to_string()),
            _ => {} // id / retry: not used
        }
        None
    }
}

pub struct Live {
    rx: Receiver<LiveMsg>,
    stop: Arc<AtomicBool>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Live {
    pub fn start(token: Token) -> Live {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::spawn(move || run(token, tx, s));
        Live { rx, stop }
    }

    pub fn try_recv(&self) -> Option<LiveMsg> {
        match self.rx.try_recv() {
            Ok(m) => Some(m),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        // Keep-alives come every 20 s: a minute of silence means the connection is dead.
        .timeout_per_read(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .user_agent(api::user_agent())
        .tls_config(api::tls())
        .build()
        .into()
}

fn run(token: Token, tx: Sender<LiveMsg>, stop: Arc<AtomicBool>) {
    let a = agent();
    let url = format!("{}/api/game/events", api::base_url());
    let mut fails = 0u32;
    while !stop.load(Ordering::SeqCst) {
        let res = a.get(&url).header("Accept", "text/event-stream").header("Authorization", &api::bearer_of(&token)).call();
        let why = match res {
            Err(e) => e.to_string(),
            Ok(r) if r.status().as_u16() == 401 => {
                let _ = tx.send(LiveMsg::Unauthorized);
                return;
            }
            Ok(r) if r.status().as_u16() != 200 => format!("HTTP {}", r.status().as_u16()),
            Ok(r) => {
                if tx.send(LiveMsg::Connected).is_err() {
                    return;
                }
                let got_events = read_stream(r.into_body().into_reader(), &tx, &stop);
                if got_events {
                    fails = 0;
                }
                "stream closed".to_string()
            }
        };
        if stop.load(Ordering::SeqCst) {
            return;
        }
        fails += 1;
        let wait = backoff(fails);
        if tx.send(LiveMsg::Down(why, wait)).is_err() {
            return;
        }
        for _ in 0..wait * 10 {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Read events until the stream ends or `stop`. Returns whether anything arrived.
fn read_stream(body: impl Read, tx: &Sender<LiveMsg>, stop: &AtomicBool) -> bool {
    let mut r = BufReader::new(body);
    let mut p = Parser::default();
    let mut buf = Vec::new();
    let mut any = false;
    loop {
        if stop.load(Ordering::SeqCst) {
            return any;
        }
        buf.clear();
        // Lines are short; a runaway line (broken proxy) ends the stream.
        match (&mut r).take(64 * 1024).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return any,
            Ok(_) => {}
        }
        if buf.last() != Some(&b'\n') && buf.len() >= 64 * 1024 {
            return any;
        }
        any = true;
        let line = String::from_utf8_lossy(&buf);
        let line = line.strip_suffix('\n').unwrap_or(&line);
        if let Some((name, data)) = p.line(line) {
            if tx.send(LiveMsg::Event(name, data)).is_err() {
                return any;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_and_keepalives() {
        let mut p = Parser::default();
        let mut out = Vec::new();
        for l in [": ping", "event: hello", "data: {\"userId\":\"u1\"}", "", ":", "event: friend\r", "data: {\"a\":1,", "data: \"b\":2}", "", "", "data: x", ""] {
            if let Some(e) = p.line(l) {
                out.push(e);
            }
        }
        assert_eq!(
            out,
            vec![
                ("hello".to_string(), "{\"userId\":\"u1\"}".to_string()),
                ("friend".to_string(), "{\"a\":1,\n\"b\":2}".to_string()),
                ("message".to_string(), "x".to_string()),
            ]
        );
    }

    #[test]
    fn backoff_steps() {
        assert_eq!((1..=7).map(backoff).collect::<Vec<_>>(), vec![1, 2, 5, 10, 30, 30, 30]);
    }

    #[test]
    fn stream_reader() {
        let (tx, rx) = channel();
        let body = "event: presence\ndata: {\"userId\":\"7\",\"online\":true}\n\n: keep-alive\n\n".as_bytes();
        assert!(read_stream(body, &tx, &AtomicBool::new(false)));
        match rx.try_recv() {
            Ok(LiveMsg::Event(n, d)) => assert_eq!((n.as_str(), d.as_str()), ("presence", "{\"userId\":\"7\",\"online\":true}")),
            _ => panic!("no event"),
        }
        assert!(rx.try_recv().is_err());
    }
}
