//! One game for opened levels and links: double-clicking a `.toki` (or a `euphonia://` link)
//! while the game is running hands it to the running game (it imports the level / takes the
//! link and comes to the front) instead of starting a second copy at the intro and loading
//! screen.
//!
//! The running game listens on a localhost port it picks itself and writes it, with a random
//! token, to `<data dir>/instance.json`; a new copy started with level files or links connects, sends
//! the token and the paths / links, and quits once the running one answers. Nothing else on the machine can
//! push files at the game without the token, and a stale file (the game crashed) just means the
//! connection fails and the new copy starts normally.
//! (The `TOKI-OPEN` hello stays as it was, so copies from before the rename still find each other.)

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static RAISE: AtomicBool = AtomicBool::new(false);

fn file() -> PathBuf {
    crate::song::data_dir().join("instance.json")
}

/// Start-up, before the window opens: when another copy is running, give it these files and
/// links and return true (this process then quits). False: start normally.
pub fn hand_over(paths: &[PathBuf], links: &[String]) -> bool {
    let Ok(text) = std::fs::read_to_string(file()) else { return false };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return false };
    let (Some(port), Some(token)) = (v["port"].as_u64().and_then(|p| u16::try_from(p).ok()), v["token"].as_str()) else { return false };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    // Windows only lets the foreground app hand the foreground on.
    crate::window_mode::allow_raise();
    let mut msg = format!("TOKI-OPEN {token}\n");
    for p in paths {
        msg.push_str(&format!("{}\n", absolute(p).display()));
    }
    for l in links {
        if !l.contains(['\r', '\n']) {
            msg.push_str(&format!("{l}\n"));
        }
    }
    msg.push('\n');
    if s.write_all(msg.as_bytes()).is_err() {
        return false;
    }
    let mut reply = String::new();
    BufReader::new(s).read_line(&mut reply).is_ok() && reply.trim() == "OK"
}

fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// The running game: accept hand-overs from now on (once, at start-up).
pub fn serve() {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else { return };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    let mut b = [0u8; 16];
    if getrandom::fill(&mut b).is_err() {
        return;
    }
    let token: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let _ = std::fs::create_dir_all(crate::song::data_dir());
    let info = serde_json::json!({ "port": port, "token": token, "pid": std::process::id() });
    if std::fs::write(file(), info.to_string()).is_err() {
        return;
    }
    let hello = format!("TOKI-OPEN {token}");
    std::thread::Builder::new()
        .name("euphonia-instance".into())
        .spawn(move || {
            for c in listener.incoming().flatten() {
                let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
                let mut r = BufReader::new(&c);
                let mut first = String::new();
                if r.read_line(&mut first).is_err() || first.trim_end() != hello {
                    continue;
                }
                let mut n = 0;
                loop {
                    let mut line = String::new();
                    match r.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    let line = line.trim_end_matches(['\r', '\n']);
                    if line.is_empty() {
                        break;
                    }
                    if crate::links::is_link(line) {
                        crate::links::queue(line);
                    } else {
                        crate::level::queue_open(PathBuf::from(line));
                    }
                    n += 1;
                }
                if n > 0 {
                    RAISE.store(true, Ordering::SeqCst);
                }
                let _ = (&c).write_all(b"OK\n");
            }
        })
        .ok();
}

/// Main loop: a hand-over arrived since the last call (bring the window to the front).
pub fn take_raise() -> bool {
    RAISE.swap(false, Ordering::SeqCst)
}
