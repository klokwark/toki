//! The game's own log. Every line Toki prints to stderr goes through `elog!`, which also keeps
//! it in a small ring buffer (the last ~20 KB), and a panic hook adds the panic message. REPORT
//! A BUG can attach that text: nothing else, never a file from the player's disk. Before it's
//! sent the player's home folder becomes `~` and anything that looks like a session token is
//! blanked (none is logged; keep it that way, this is only a backstop).

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::Instant;

/// Bytes of log kept in memory.
const KEEP: usize = 20 * 1024;
/// Characters of log a bug report may carry (the server takes up to 20 000).
pub const REPORT_MAX: usize = 20_000;

/// `eprintln!` that also keeps the line for bug reports.
macro_rules! elog {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        eprintln!("{line}");
        $crate::log::record(&line);
    }};
}

struct Ring {
    lines: VecDeque<String>,
    bytes: usize,
}

static RING: Mutex<Ring> = Mutex::new(Ring { lines: VecDeque::new(), bytes: 0 });
static START: OnceLock<Instant> = OnceLock::new();

fn push(r: &mut Ring, line: String, keep: usize) {
    // One huge line keeps its end.
    let line = if line.len() > keep { tail_chars(&line, keep / 4) } else { line };
    r.bytes += line.len() + 1;
    r.lines.push_back(line);
    while r.bytes > keep {
        match r.lines.pop_front() {
            Some(old) => r.bytes -= old.len() + 1,
            None => break,
        }
    }
}

fn stamp(line: &str) -> String {
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    format!("[{t:8.2}] {line}")
}

/// Keep a line (with the seconds since launch). `elog!` calls this.
pub fn record(line: &str) {
    let s = stamp(line);
    let mut r = RING.lock().unwrap_or_else(|e| e.into_inner());
    push(&mut r, s, KEEP);
}

/// Start the clock and keep panic messages too (the default hook still prints them).
pub fn install_panic_hook() {
    START.get_or_init(Instant::now);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let s = stamp(&format!("[panic] thread '{thread}' {info}"));
        // Never wait inside a panic: a panic while the log is locked just isn't kept.
        let guard = match RING.try_lock() {
            Ok(g) => Some(g),
            Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        if let Some(mut r) = guard {
            push(&mut r, s, KEEP);
        }
        prev(info);
    }));
}

/// The kept log, oldest line first.
pub fn snapshot() -> String {
    let r = RING.lock().unwrap_or_else(|e| e.into_inner());
    r.lines.iter().map(String::as_str).collect::<Vec<_>>().join("\n")
}

/// What a bug report sends: the kept log with the home folder as `~`, `secrets` (the session
/// token) and bearer headers blanked, at most `REPORT_MAX` characters (the newest lines).
pub fn for_report(secrets: &[&str]) -> String {
    let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string());
    clean(&snapshot(), home.as_deref(), secrets, REPORT_MAX)
}

fn clean(text: &str, home: Option<&str>, secrets: &[&str], max: usize) -> String {
    let mut s = text.to_string();
    for sec in secrets.iter().map(|s| s.trim()).filter(|s| s.len() >= 8) {
        s = s.replace(sec, "<redacted>");
    }
    s = redact_bearer(&s);
    if let Some(h) = home.map(|h| h.trim_end_matches(['/', '\\'])).filter(|h| h.len() > 1) {
        s = replace_path(&s, h);
        // Windows paths show up with either slash.
        let alt = h.replace('\\', "/");
        if alt != h {
            s = replace_path(&s, &alt);
        }
    }
    tail_lines(&s, max)
}

/// `home` -> `~`, only as a whole path component (`/home/al` leaves `/home/alice` alone).
fn replace_path(s: &str, home: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(home) {
        let after = &rest[i + home.len()..];
        let whole = after.chars().next().map(|c| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))).unwrap_or(true);
        out.push_str(&rest[..i]);
        out.push_str(if whole { "~" } else { home });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// "Bearer <anything>" -> "Bearer <redacted>".
fn redact_bearer(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("Bearer ") {
        out.push_str(&rest[..i + 7]);
        let after = &rest[i + 7..];
        let end = after.find(|c: char| c.is_whitespace() || c == '"' || c == '\'').unwrap_or(after.len());
        if end > 0 {
            out.push_str("<redacted>");
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// The newest characters that fit in `n` UTF-16 units.
fn tail_chars(s: &str, n: usize) -> String {
    let mut u = 0;
    let mut kept: Vec<char> = Vec::new();
    for c in s.chars().rev() {
        u += c.len_utf16();
        if u > n {
            break;
        }
        kept.push(c);
    }
    kept.into_iter().rev().collect()
}

/// The newest whole lines that fit in `max` characters (marked with "…" when cut).
fn tail_lines(s: &str, max: usize) -> String {
    // UTF-16 units (what the server's limit counts), so this also bounds the characters.
    if s.encode_utf16().count() <= max {
        return s.to_string();
    }
    let t = tail_chars(s, max.saturating_sub(2));
    match t.find('\n') {
        Some(i) => format!("…\n{}", &t[i + 1..]),
        None => format!("…{}", tail_chars(s, max.saturating_sub(1))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_the_newest_lines_within_its_size() {
        let mut r = Ring { lines: VecDeque::new(), bytes: 0 };
        for i in 0..1000 {
            push(&mut r, format!("line {i:04} {}", "x".repeat(40)), 2000);
        }
        assert!(r.bytes <= 2000);
        assert_eq!(r.bytes, r.lines.iter().map(|l| l.len() + 1).sum::<usize>());
        assert!(r.lines.back().unwrap().starts_with("line 0999"));
        assert!(!r.lines.iter().any(|l| l.starts_with("line 0000")));
        push(&mut r, "y".repeat(10_000), 2000);
        assert!(r.bytes <= 2000 && r.lines.back().unwrap().len() <= 500);
    }

    #[test]
    fn report_text_hides_home_and_secrets() {
        let log = "[account] loaded /home/al/.local/share/Euphonia/settings.json\nsee /home/alice/x and /home/al\nAuthorization: Bearer tok_abc123 sent\nsecret tok_live_0123456789 here";
        let c = clean(log, Some("/home/al/"), &["tok_live_0123456789", "short"], 10_000);
        assert!(c.contains("loaded ~/.local/share/Euphonia/settings.json"), "{c}");
        assert!(c.contains("/home/alice/x and ~"), "{c}");
        assert!(c.contains("Bearer <redacted> sent") && !c.contains("tok_abc123"), "{c}");
        assert!(c.contains("secret <redacted> here"), "{c}");
        // Windows: either slash.
        let w = clean(r"C:\Users\Zoe\AppData\Roaming\Euphonia and C:/Users/Zoe/Music", Some(r"C:\Users\Zoe"), &[], 10_000);
        assert_eq!(w, r"~\AppData\Roaming\Euphonia and ~/Music");
        // No home folder known: untouched.
        assert_eq!(clean("a /x b", None, &[], 100), "a /x b");
    }

    #[test]
    fn report_text_keeps_the_newest_whole_lines() {
        let log: String = (0..3000).map(|i| format!("line {i}\n")).collect();
        let c = clean(&log, None, &[], REPORT_MAX);
        assert!(c.chars().count() <= REPORT_MAX);
        assert!(c.starts_with("…\nline "), "{}", &c[..20]);
        assert!(c.trim_end().ends_with("line 2999"));
        assert_eq!(clean("short", None, &[], REPORT_MAX), "short");
        // Multi-byte text is cut on characters.
        let wide = "ü".repeat(50);
        assert_eq!(tail_lines(&wide, 10).chars().count(), 10);
    }

    #[test]
    fn elog_and_panics_end_up_in_the_log() {
        install_panic_hook();
        elog!("[test] hello {} from elog", 42);
        let r = std::panic::catch_unwind(|| panic!("boom-for-the-log"));
        assert!(r.is_err());
        let s = snapshot();
        assert!(s.contains("[test] hello 42 from elog"), "{s}");
        assert!(s.contains("[panic]") && s.contains("boom-for-the-log"), "{s}");
    }
}
