//! Reports to the tokigame.com moderators (`POST /api/reports`): a bug in the game, or a player
//! map, a player or a shared playlist that breaks the rules. Sent with the session token when
//! there is one (then the website skips its bot check). Copyright isn't reported here: notices
//! are a legal process on the website (`types::copyright_notice_url`).

use serde::{Deserialize, Serialize};

use super::api::{call_json, ApiError, Method, Token};

pub const SUMMARY_MAX: usize = 120;
pub const BUG_DETAILS_MAX: usize = 5000;
pub const CONTENT_DETAILS_MAX: usize = 2000;
pub const LOG_MAX: usize = crate::log::REPORT_MAX;

/// Why something is reported: (API value, what the player reads in English; `reason_label`
/// gives it in the current language).
pub const REASONS: [(&str, &str); 10] = [
    ("hateful", "hate or discrimination"),
    ("harassment", "harassment or bullying"),
    ("sexual", "sexual content"),
    ("violent", "violence or gore"),
    ("ai_music", "AI-generated music"),
    ("spam", "spam or junk map"),
    ("cheating", "cheated score"),
    ("impersonation", "pretends to be someone else"),
    ("broken", "broken / unplayable map"),
    ("other", "something else"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetType {
    /// A player map (target: its song id).
    Song,
    /// A player (target: the username).
    User,
    /// A shared playlist (target: its id).
    Playlist,
}

/// Body of `POST /api/reports`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Report {
    Bug {
        summary: String,
        #[serde(skip_serializing_if = "String::is_empty")]
        details: String,
        #[serde(rename = "gameVersion")]
        game_version: String,
        platform: String,
        os: String,
        /// The game's own log, only when the player ticked "include the game log".
        #[serde(skip_serializing_if = "Option::is_none")]
        log: Option<String>,
    },
    Content {
        #[serde(rename = "targetType")]
        target_type: TargetType,
        target: String,
        reason: String,
        #[serde(skip_serializing_if = "String::is_empty")]
        details: String,
    },
}

/// The server's limits count UTF-16 units (JavaScript string length): an emoji counts twice.
#[cfg(test)]
fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

fn cap(s: &str, n: usize) -> String {
    let mut out = String::new();
    let mut u = 0;
    for c in s.trim().chars() {
        u += c.len_utf16();
        if u > n {
            break;
        }
        out.push(c);
    }
    out
}

/// The newest characters that fit in `n` UTF-16 units.
fn tail(s: &str, n: usize) -> String {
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

impl Report {
    /// A bug report with this build's version and platform filled in.
    pub fn bug(summary: &str, details: &str, os: &str, log: Option<String>) -> Report {
        Report::Bug {
            summary: cap(summary, SUMMARY_MAX),
            details: cap(details, BUG_DETAILS_MAX),
            game_version: env!("CARGO_PKG_VERSION").to_string(),
            platform: super::api::os_name().to_string(),
            os: cap(os, 200),
            log: log.map(|l| tail(&l, LOG_MAX)),
        }
    }

    pub fn content(target_type: TargetType, target: &str, reason: &str, details: &str) -> Report {
        Report::Content { target_type, target: target.trim().to_string(), reason: reason.to_string(), details: cap(details, CONTENT_DETAILS_MAX) }
    }

    /// What the server would refuse anyway, in words.
    pub fn check(&self) -> Result<(), &'static str> {
        match self {
            Report::Bug { summary, .. } if summary.is_empty() => Err(t!("core.report.need_summary")),
            Report::Content { target, .. } if target.is_empty() => Err(t!("core.report.nothing")),
            Report::Content { reason, .. } if !REASONS.iter().any(|r| r.0 == reason) => Err(t!("core.report.need_reason")),
            _ => Ok(()),
        }
    }
}

/// 201 `{ ok, id }`
#[derive(Debug, Deserialize)]
struct Sent {
    #[serde(default)]
    id: serde_json::Value,
}

/// POST /api/reports. Returns the report's id.
pub fn send(r: &Report, token: Option<&Token>) -> Result<String, ApiError> {
    let body = serde_json::to_string(r).map_err(|e| ApiError::BadResponse(e.to_string()))?;
    call_json::<Sent>(Method::Post, "/api/reports", token, Some(body)).map(|s| id_of(s.id))
}

fn id_of(v: serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A failed report, in words.
/// What the player reads for reason `REASONS[i]`, in the current language.
#[allow(dead_code)] // for the report form as the menus move to t!
pub fn reason_label(i: usize) -> &'static str {
    match REASONS.get(i).map(|r| r.0).unwrap_or("other") {
        "hateful" => t!("core.report.hateful"),
        "harassment" => t!("core.report.harassment"),
        "sexual" => t!("core.report.sexual"),
        "violent" => t!("core.report.violent"),
        "ai_music" => t!("core.report.ai_music"),
        "spam" => t!("core.report.spam"),
        "cheating" => t!("core.report.cheating"),
        "impersonation" => t!("core.report.impersonation"),
        "broken" => t!("core.report.broken"),
        _ => t!("core.report.other"),
    }
}

pub fn error_line(e: &ApiError) -> String {
    match e {
        ApiError::InvalidRequest(d) => match d.first() {
            Some(m) => t!("core.report.not_taken_why", detail = m),
            None => t!("core.report.not_taken").into(),
        },
        // 429 without a code (a proxy): still the hourly report limit.
        ApiError::RateLimited => super::api::code_message("too_many_reports"),
        other => other.message(),
    }
}

/// The OS and its version where that's cheap to ask, plus the connected controller's name:
/// "Windows 11 (build 22631) · x86_64 · Xbox Wireless Controller".
pub fn os_line(controller: Option<String>) -> String {
    let arch = std::env::consts::ARCH;
    let mut s = match os_version() {
        Some(v) => format!("{v} · {arch}"),
        None => format!("{} · {arch}", super::api::os_name()),
    };
    if let Some(c) = controller.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()) {
        s += &format!(" · {c}");
    }
    s
}

#[cfg(target_os = "windows")]
fn os_version() -> Option<String> {
    // RtlGetVersion tells the truth (GetVersionEx says 8 to apps without a manifest entry).
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }
    let mut v = OsVersionInfoW { size: std::mem::size_of::<OsVersionInfoW>() as u32, major: 0, minor: 0, build: 0, platform: 0, csd: [0; 128] };
    if unsafe { RtlGetVersion(&mut v) } != 0 || v.major == 0 {
        return None;
    }
    let name = match (v.major, v.minor) {
        (10, 0) if v.build >= 22000 => "11".to_string(),
        (10, 0) => "10".to_string(),
        (a, b) => format!("{a}.{b}"),
    };
    Some(format!("Windows {name} (build {})", v.build))
}

#[cfg(target_os = "macos")]
fn os_version() -> Option<String> {
    use macroquad::miniquad::native::apple::frameworks::*;
    // "Version 14.5 (Build 23F79)"
    unsafe {
        let info: ObjcId = msg_send![class!(NSProcessInfo), processInfo];
        if info.is_null() {
            return None;
        }
        let s: ObjcId = msg_send![info, operatingSystemVersionString];
        if s.is_null() {
            return None;
        }
        let p: *const std::os::raw::c_char = msg_send![s, UTF8String];
        if p.is_null() {
            return None;
        }
        let v = std::ffi::CStr::from_ptr(p).to_string_lossy().to_string();
        Some(format!("macOS {}", v.trim_start_matches("Version ").trim()))
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn os_version() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::api::parse_json;

    fn json(r: &Report) -> serde_json::Value {
        serde_json::from_str(&serde_json::to_string(r).unwrap()).unwrap()
    }

    #[test]
    fn bug_body() {
        let r = Report::bug("  Paddle froze after pause  ", "", "Linux · x86_64 · Xbox Wireless Controller", Some("[    0.10] hi".into()));
        let v = json(&r);
        assert_eq!(v["kind"], "bug");
        assert_eq!(v["summary"], "Paddle froze after pause");
        assert_eq!(v["gameVersion"], env!("CARGO_PKG_VERSION"));
        assert!(["macOS", "Windows", "Linux"].contains(&v["platform"].as_str().unwrap()));
        assert_eq!(v["os"], "Linux · x86_64 · Xbox Wireless Controller");
        assert_eq!(v["log"], "[    0.10] hi");
        assert!(v.get("details").is_none(), "empty details are left out");
        assert!(v.get("game_version").is_none() && v.get("targetType").is_none());
        // No log ticked: no "log" key at all.
        let v = json(&Report::bug("x", "it broke", "Linux", None));
        assert!(v.get("log").is_none());
        assert_eq!(v["details"], "it broke");
        // Limits: 120 / 5000 / 20 000 characters (the newest log lines win).
        let long = Report::bug(&"s".repeat(300), &"d".repeat(6000), "Linux", Some(format!("{}END", "l".repeat(30_000))));
        let v = json(&long);
        assert_eq!(v["summary"].as_str().unwrap().chars().count(), 120);
        assert_eq!(v["details"].as_str().unwrap().chars().count(), 5000);
        let log = v["log"].as_str().unwrap();
        assert_eq!(log.chars().count(), 20_000);
        assert!(log.ends_with("END"));
        assert_eq!(Report::bug("   ", "", "Linux", None).check(), Err("write a short summary first"));
        assert_eq!(long.check(), Ok(()));
    }

    #[test]
    fn content_body() {
        let r = Report::content(TargetType::Song, "7c1e8a2e-1111-4a5b-9c0d-123456789abc", "ai_music", "");
        assert_eq!(json(&r), serde_json::json!({ "kind": "content", "targetType": "song", "target": "7c1e8a2e-1111-4a5b-9c0d-123456789abc", "reason": "ai_music" }));
        let r = Report::content(TargetType::User, "vexa", "cheating", " 3 SS in a row on a map released today ");
        assert_eq!(json(&r), serde_json::json!({ "kind": "content", "targetType": "user", "target": "vexa", "reason": "cheating", "details": "3 SS in a row on a map released today" }));
        let r = Report::content(TargetType::Playlist, "p-vexa", "spam", &"x".repeat(2500));
        let v = json(&r);
        assert_eq!(v["targetType"], "playlist");
        assert_eq!(v["details"].as_str().unwrap().chars().count(), 2000);
        assert_eq!(Report::content(TargetType::User, "vexa", "rude", "").check(), Err("pick a reason"));
        assert_eq!(Report::content(TargetType::User, " ", "spam", "").check(), Err("nothing to report"));
        assert_eq!(r.check(), Ok(()));
    }

    #[test]
    fn reasons_are_the_servers() {
        let values: Vec<&str> = REASONS.iter().map(|r| r.0).collect();
        assert_eq!(values, ["hateful", "harassment", "sexual", "violent", "ai_music", "spam", "cheating", "impersonation", "broken", "other"]);
        assert_eq!(REASONS[4].1, "AI-generated music");
        assert_eq!(REASONS[8].1, "broken / unplayable map");
    }

    #[test]
    fn answers_and_errors() {
        let ok: Sent = parse_json(201, r#"{"ok":true,"id":"r_42"}"#).unwrap();
        assert_eq!(id_of(ok.id), "r_42");
        let ok: Sent = parse_json(201, r#"{"ok":true,"id":42}"#).unwrap();
        assert_eq!(id_of(ok.id), "42");
        let ok: Sent = parse_json(201, r#"{"ok":true}"#).unwrap();
        assert_eq!(id_of(ok.id), "");
        let e = parse_json::<Sent>(429, r#"{"error":"too_many_reports"}"#).unwrap_err();
        assert_eq!(e.code(), Some("too_many_reports"));
        assert_eq!(error_line(&e), "too many reports — try again in an hour");
        assert_eq!(error_line(&ApiError::RateLimited), "too many reports — try again in an hour");
        let e = parse_json::<Sent>(404, r#"{"error":"target_not_found"}"#).unwrap_err();
        assert_eq!(e.code(), Some("target_not_found"));
        assert_eq!(error_line(&e), "it's not there anymore — maybe it was removed already");
        let e = parse_json::<Sent>(400, r#"{"error":"invalid_request","details":[{"path":["summary"],"message":"Too long"}]}"#).unwrap_err();
        assert_eq!(error_line(&e), "the server didn't take it: summary: Too long");
        let e = parse_json::<Sent>(400, r#"{"error":"invalid_request"}"#).unwrap_err();
        assert_eq!(error_line(&e), "the server didn't take it — check the text and try again");
        assert_eq!(error_line(&ApiError::Unauthorized), "your session expired — log in again");
    }

    #[test]
    fn os_line_names_the_controller() {
        let s = os_line(Some(" Xbox Wireless Controller ".into()));
        assert!(s.ends_with(" · Xbox Wireless Controller"), "{s}");
        assert!(s.contains(std::env::consts::ARCH));
        assert_eq!(os_line(Some("  ".into())).matches('·').count(), 1);
        assert_eq!(os_line(None).matches('·').count(), 1);
    }

    /// Against the local stand-in API (scratchpad mock3.py, 429 after 8 reports):
    /// TOKI_API_URL=http://127.0.0.1:8790 TOKI_TEST_TOKEN=<token> cargo test --release mock_reports -- --ignored
    #[test]
    #[ignore]
    fn mock_reports() {
        let t = Token::new(&std::env::var("TOKI_TEST_TOKEN").unwrap()).unwrap();
        let id = send(&Report::bug("from the test", "", &os_line(None), Some(crate::log::for_report(&[]))), Some(&t)).unwrap();
        assert!(!id.is_empty());
        assert!(send(&Report::content(TargetType::User, "vexa", "spam", ""), None).is_ok());
        let gone = send(&Report::content(TargetType::Song, "missing", "broken", ""), Some(&t)).unwrap_err();
        assert_eq!(gone.code(), Some("target_not_found"));
    }

    #[test]
    fn limits_count_like_the_server() {
        let emoji = "🎵".repeat(100); // 200 UTF-16 units
        let r = Report::bug(&emoji, "", "os", Some("🎵".repeat(15_000)));
        let Report::Bug { summary, log, .. } = r else { panic!() };
        assert_eq!(units(&summary), 120);
        assert!(units(log.as_deref().unwrap()) <= LOG_MAX);
    }
}
