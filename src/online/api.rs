//! tokigame.com game API: typed requests/responses and error mapping.
//!
//! Every call here is blocking (ureq, 10 s timeout) and must run on a worker thread —
//! see `session.rs`, which never lets the frame loop wait on the network.

use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "https://tokigame.com";
const TIMEOUT: Duration = Duration::from_secs(10);

/// API root, e.g. `https://tokigame.com` (override with `TOKI_API_URL` for local testing).
pub fn base_url() -> String {
    std::env::var("TOKI_API_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
}

/// Host name for messages: "tokigame.com".
pub fn host_label() -> String {
    host_of(&base_url())
}

fn host_of(url: &str) -> String {
    let s = url.split("://").nth(1).unwrap_or(url);
    s.split('/').next().unwrap_or(s).to_string()
}

/// A page on the website (guidelines, terms, copyright…), opened in the browser.
pub fn site_url(path: &str) -> String {
    format!("{}{path}", base_url())
}

pub fn register_url() -> String {
    format!("{}/register", base_url())
}

/// The codename of the road to the next major version: everything up to 1.0 is Zarya (заря,
/// "dawn"); then Molniya, then Vremya for 2.0.
pub const CODENAME: &str = "Zarya";

/// "0.1" for 0.1.0, "0.1.3" for 0.1.3.
pub fn game_version() -> String {
    version_label(env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"), env!("CARGO_PKG_VERSION_PATCH"))
}

fn version_label(major: &str, minor: &str, patch: &str) -> String {
    if patch == "0" {
        format!("{major}.{minor}")
    } else {
        format!("{major}.{minor}.{patch}")
    }
}

pub fn os_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        "unknown"
    }
}

/// `Toki/0.1 (macOS)` — the website shows it in the player's active sessions.
pub fn user_agent() -> String {
    format!("Toki/{} ({})", game_version(), os_name())
}

// ---------------------------------------------------------------- token

/// A session token. Deliberately has no `Display` and a redacted `Debug`, so it can't end
/// up in logs or panic messages by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// Rejects empty strings and anything that couldn't go into an HTTP header.
    pub fn new(s: &str) -> Option<Token> {
        let s = s.trim();
        if s.is_empty() || s.len() > 4096 || s.chars().any(|c| c.is_whitespace() || c.is_control() || !c.is_ascii()) {
            return None;
        }
        Some(Token(s.to_string()))
    }
    pub(crate) fn secret(&self) -> &str {
        &self.0
    }
    fn bearer(&self) -> String {
        format!("Bearer {}", self.0)
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

// ---------------------------------------------------------------- types

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    /// Site-relative avatar path (`/media/avatars/...`), see [`User::image_url`].
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default, rename = "friendCode")]
    pub friend_code: Option<String>,
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
}

impl User {
    #[allow(dead_code)]
    pub fn image_url(&self) -> Option<String> {
        let p = self.image.as_deref()?.trim();
        if p.is_empty() {
            None
        } else if p.starts_with("http://") || p.starts_with("https://") {
            Some(p.to_string())
        } else {
            Some(format!("{}/{}", base_url(), p.trim_start_matches('/')))
        }
    }
}

#[derive(Debug)]
pub struct LoginOk {
    pub token: Token,
    pub user: User,
}

#[derive(Deserialize)]
struct LoginBody {
    token: String,
    user: User,
}

#[derive(Deserialize)]
struct MeBody {
    user: User,
}

#[derive(Deserialize, Default)]
struct ErrorBody {
    #[serde(default)]
    error: String,
    #[serde(default)]
    details: serde_json::Value,
}

/// `details.file` of an error body (publishing names the offending file), or `details.detail`
/// (what's wrong with an uploaded package).
fn detail_file(v: &serde_json::Value) -> Option<String> {
    v.get("file").or_else(|| v.get("detail")).and_then(|f| f.as_str()).map(str::to_string)
}

#[derive(Serialize)]
struct LoginRequest<'a> {
    login: &'a str,
    password: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// 401 invalid_credentials (login).
    InvalidCredentials,
    /// 403 account_banned.
    Banned,
    /// 429 too_many_attempts.
    RateLimited,
    /// 401 on an authenticated call: the token is dead.
    Unauthorized,
    /// 400 invalid_request; the server's `details`, flattened to readable lines.
    InvalidRequest(Vec<String>),
    /// DNS / connect / TLS / timeout: the server couldn't be reached.
    Network(String),
    /// A 4xx with an error code we pass on (not_found, already_friends, file_too_large ...),
    /// plus the file the server blamed, if any.
    Rejected { status: u16, code: String, file: Option<String> },
    /// Any other HTTP status (5xx, or a 4xx without a code).
    Server(u16),
    /// 2xx with a body we couldn't understand (captive portal page, API change ...).
    BadResponse(String),
}

impl ApiError {
    /// One line for the login screen.
    pub fn message(&self) -> String {
        match self {
            ApiError::InvalidCredentials => t!("core.api.invalid_credentials").into(),
            ApiError::Banned => t!("core.api.banned").into(),
            ApiError::RateLimited => t!("core.api.rate_limited").into(),
            ApiError::Unauthorized => t!("core.api.unauthorized").into(),
            ApiError::InvalidRequest(d) => match d.first() {
                // The server's own words (English).
                Some(m) => t!("core.api.check_input", detail = m),
                None => t!("core.api.check_login").into(),
            },
            ApiError::Network(_) => t!("core.api.network", host = host_label()),
            ApiError::Rejected { code, file, .. } => {
                let m = code_message(code);
                match file {
                    Some(f) => format!("{m} ({f})"),
                    None => m,
                }
            }
            ApiError::Server(code) if *code >= 500 => t!("core.api.server_trouble", host = host_label(), code = code),
            ApiError::Server(code) => t!("core.api.unexpected_code", host = host_label(), code = code),
            ApiError::BadResponse(_) => t!("core.api.unexpected", host = host_label()),
        }
    }

    /// The error code from the body, if the server sent one we kept.
    pub fn code(&self) -> Option<&str> {
        match self {
            ApiError::Rejected { code, .. } => Some(code),
            _ => None,
        }
    }

    /// The server couldn't be reached or is broken (vs. it answered and said no).
    pub fn is_unreachable(&self) -> bool {
        match self {
            ApiError::Network(_) | ApiError::BadResponse(_) => true,
            ApiError::Server(code) => *code >= 500,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Endpoint {
    Login,
    Authed,
}

fn error_for(status: u16, body: &str, ep: Endpoint) -> ApiError {
    let b: ErrorBody = serde_json::from_str(body).unwrap_or_default();
    match (status, b.error.as_str()) {
        (_, "invalid_credentials") => ApiError::InvalidCredentials,
        (_, "account_banned") => ApiError::Banned,
        (_, "too_many_attempts") | (429, "") => ApiError::RateLimited,
        (_, "unauthorized") => ApiError::Unauthorized,
        (_, "invalid_request") | (400, "") => ApiError::InvalidRequest(detail_lines(&b.details)),
        (401, _) if ep == Endpoint::Login => ApiError::InvalidCredentials,
        (401, _) => ApiError::Unauthorized,
        (403, "") if ep == Endpoint::Login => ApiError::Banned,
        (400..=499, c) if !c.is_empty() => ApiError::Rejected { status, code: c.to_string(), file: detail_file(&b.details) },
        _ => ApiError::Server(status),
    }
}

/// Player-facing text for the error codes of the game API.
pub fn code_message(code: &str) -> String {
    match code {
        "not_found" => t!("core.api.code.not_found").into(),
        "self" => t!("core.api.code.self").into(),
        "already_friends" => t!("core.api.code.already_friends").into(),
        "already_requested" => t!("core.api.code.already_requested").into(),
        "file_not_allowed" => t!("core.api.code.file_not_allowed").into(),
        "duplicate_file" => t!("core.api.code.duplicate_file").into(),
        "invalid_json" => t!("core.api.code.invalid_json").into(),
        "song_json_required" => t!("core.api.code.song_json_required").into(),
        "song_json_needs_title_and_artist" => t!("core.api.code.song_json_needs_title_and_artist").into(),
        "exactly_one_audio_file" => t!("core.api.code.exactly_one_audio_file").into(),
        "audio_does_not_match_extension" => t!("core.api.code.audio_does_not_match_extension").into(),
        "image_does_not_match_extension" => t!("core.api.code.image_does_not_match_extension").into(),
        "not_an_mp4" => t!("core.api.code.not_an_mp4").into(),
        "at_least_one_chart" => t!("core.api.code.at_least_one_chart").into(),
        "file_too_large" => t!("core.api.code.file_too_large").into(),
        "bundle_too_large" => t!("core.api.code.bundle_too_large").into(),
        "too_many_uploads" => t!("core.api.code.too_many_uploads").into(),
        "exactly_one_package" => t!("ui.api.exactly_one_package").into(),
        "file_not_allowed_with_package" => t!("ui.api.file_not_allowed_with_package").into(),
        "invalid_package" => t!("ui.api.invalid_package").into(),
        "package_needs_title_and_artist" => t!("ui.api.package_needs_title_and_artist").into(),
        "song_hidden_by_moderators" => t!("core.api.code.song_hidden_by_moderators").into(),
        "forbidden" => t!("core.api.code.forbidden").into(),
        "too_many_reports" => t!("core.api.code.too_many_reports").into(),
        "target_not_found" => t!("core.api.code.target_not_found").into(),
        other => other.replace('_', " "),
    }
}

/// `details` may be strings, `{message, path}` objects (zod style) or anything else.
fn detail_lines(v: &serde_json::Value) -> Vec<String> {
    let one = |x: &serde_json::Value| -> Option<String> {
        if let Some(s) = x.as_str() {
            return Some(s.to_string());
        }
        let msg = x.get("message").and_then(|m| m.as_str())?;
        let path: Vec<String> = x
            .get("path")
            .and_then(|p| p.as_array())
            .map(|a| a.iter().map(|p| p.as_str().map(str::to_string).unwrap_or_else(|| p.to_string())).collect())
            .unwrap_or_default();
        Some(if path.is_empty() { msg.to_string() } else { format!("{}: {msg}", path.join(".")) })
    };
    match v {
        serde_json::Value::Array(a) => a.iter().filter_map(one).collect(),
        serde_json::Value::Null => Vec::new(),
        other => one(other).into_iter().collect(),
    }
}

fn ok(status: u16) -> bool {
    (200..300).contains(&status)
}

pub(crate) fn parse_login(status: u16, body: &str) -> Result<LoginOk, ApiError> {
    if !ok(status) {
        return Err(error_for(status, body, Endpoint::Login));
    }
    let b: LoginBody = serde_json::from_str(body).map_err(|e| ApiError::BadResponse(format!("login: {e}")))?;
    let token = Token::new(&b.token).ok_or_else(|| ApiError::BadResponse("login: unusable token".into()))?;
    Ok(LoginOk { token, user: b.user })
}

pub(crate) fn parse_me(status: u16, body: &str) -> Result<User, ApiError> {
    if !ok(status) {
        return Err(error_for(status, body, Endpoint::Authed));
    }
    let b: MeBody = serde_json::from_str(body).map_err(|e| ApiError::BadResponse(format!("me: {e}")))?;
    Ok(b.user)
}

pub(crate) fn parse_logout(status: u16, body: &str) -> Result<(), ApiError> {
    if !ok(status) {
        return Err(error_for(status, body, Endpoint::Authed));
    }
    Ok(())
}

/// Unauthenticated GET /api/game/me: a 401 means the server is up.
pub(crate) fn parse_ping(status: u16, body: &str) -> Result<(), ApiError> {
    if status == 401 || ok(status) {
        return Ok(());
    }
    Err(error_for(status, body, Endpoint::Authed))
}

// ---------------------------------------------------------------- HTTP

/// TLS checked against the OS trust store (works behind corporate / antivirus TLS proxies).
pub(crate) fn tls() -> ureq::tls::TlsConfig {
    use ureq::tls::{RootCerts, TlsConfig};
    // Android: Mozilla's root list bundled with the game (the OS verifier needs extra Java).
    #[cfg(target_os = "android")]
    let roots = RootCerts::WebPki;
    #[cfg(not(target_os = "android"))]
    let roots = RootCerts::PlatformVerifier;
    TlsConfig::builder().root_certs(roots).build()
}

fn agent() -> ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::Agent::config_builder()
                .timeout_global(Some(TIMEOUT))
                .http_status_as_error(false)
                .user_agent(user_agent())
                .tls_config(tls())
                .build()
                .into()
        })
        .clone()
}

/// JSON body of a 2xx answer, or the API error.
pub(crate) fn parse_json<T: serde::de::DeserializeOwned>(status: u16, body: &str) -> Result<T, ApiError> {
    if !ok(status) {
        return Err(error_for(status, body, Endpoint::Authed));
    }
    let what = std::any::type_name::<T>().rsplit("::").next().unwrap_or("response");
    serde_json::from_str(body).map_err(|e| ApiError::BadResponse(format!("{what}: {e}")))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// Any JSON call: `json` is the request body (POST / PUT / PATCH).
pub fn call(method: Method, path: &str, token: Option<&Token>, json: Option<String>) -> Result<(u16, String), ApiError> {
    let url = format!("{}{path}", base_url());
    let a = agent();
    let auth = token.map(|t| t.bearer());
    let res = match method {
        Method::Get | Method::Delete => {
            let mut r = if method == Method::Get { a.get(&url) } else { a.delete(&url) };
            r = r.header("Accept", "application/json");
            if let Some(h) = &auth {
                r = r.header("Authorization", h);
            }
            r.call()
        }
        Method::Post | Method::Put | Method::Patch => {
            let mut r = match method {
                Method::Post => a.post(&url),
                Method::Put => a.put(&url),
                _ => a.patch(&url),
            };
            r = r.header("Accept", "application/json").header("Content-Type", "application/json");
            if let Some(h) = &auth {
                r = r.header("Authorization", h);
            }
            r.send(json.unwrap_or_else(|| "{}".into()))
        }
    };
    finish(res)
}

/// `call` + `parse_json`.
pub fn call_json<T: serde::de::DeserializeOwned>(method: Method, path: &str, token: Option<&Token>, json: Option<String>) -> Result<T, ApiError> {
    let (status, body) = call(method, path, token, json)?;
    parse_json(status, &body)
}

/// Percent-encode one query / path component.
pub fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// A site-relative path ("/media/x.png") as a full URL.
pub fn absolute(path: &str) -> String {
    let p = path.trim();
    if p.starts_with("http://") || p.starts_with("https://") {
        p.to_string()
    } else {
        format!("{}/{}", base_url(), p.trim_start_matches('/'))
    }
}

pub(crate) fn agent_for_uploads() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .timeout_per_write(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .user_agent(user_agent())
        .tls_config(tls())
        .build()
        .into()
}

pub(crate) fn bearer_of(t: &Token) -> String {
    t.bearer()
}

fn finish(res: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<(u16, String), ApiError> {
    let mut resp = res.map_err(|e| ApiError::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    let body = resp.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
    Ok((status, body))
}

fn get(path: &str, token: Option<&Token>) -> Result<(u16, String), ApiError> {
    let mut req = agent().get(format!("{}{path}", base_url())).header("Accept", "application/json");
    if let Some(t) = token {
        req = req.header("Authorization", t.bearer());
    }
    finish(req.call())
}

fn post(path: &str, token: Option<&Token>, json: String) -> Result<(u16, String), ApiError> {
    let mut req = agent()
        .post(format!("{}{path}", base_url()))
        .header("Accept", "application/json")
        .header("Content-Type", "application/json");
    if let Some(t) = token {
        req = req.header("Authorization", t.bearer());
    }
    finish(req.send(json))
}

/// POST /api/game/login
pub fn login(login: &str, password: &str) -> Result<LoginOk, ApiError> {
    let body = serde_json::to_string(&LoginRequest { login, password }).map_err(|e| ApiError::BadResponse(e.to_string()))?;
    let (status, text) = post("/api/game/login", None, body)?;
    parse_login(status, &text)
}

/// GET /api/game/me
pub fn me(token: &Token) -> Result<User, ApiError> {
    let (status, text) = get("/api/game/me", Some(token))?;
    parse_me(status, &text)
}

/// POST /api/game/logout (the token stops working immediately).
pub fn logout(token: &Token) -> Result<(), ApiError> {
    let (status, text) = post("/api/game/logout", Some(token), "{}".into())?;
    parse_logout(status, &text)
}

/// Is the API reachable at all? (used when there is no saved session)
pub fn ping() -> Result<(), ApiError> {
    let (status, text) = get("/api/game/me", None)?;
    parse_ping(status, &text)
}

// ---------------------------------------------------------------- input checks

pub const LOGIN_MIN: usize = 2;
pub const LOGIN_MAX: usize = 254;
pub const PASSWORD_MAX: usize = 128;

/// Client-side checks only: lengths, nothing about username rules (the login may be an email).
pub fn validate(login: &str, password: &str) -> Result<(), &'static str> {
    let n = login.trim().chars().count();
    if n == 0 {
        return Err(t!("core.api.enter_login"));
    }
    if n < LOGIN_MIN {
        return Err(t!("core.api.login_short"));
    }
    if n > LOGIN_MAX {
        return Err(t!("core.api.login_long"));
    }
    let p = password.chars().count();
    if p == 0 {
        return Err(t!("core.api.enter_password"));
    }
    if p > PASSWORD_MAX {
        return Err(t!("core.api.password_long"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = r#"{"id":"u_1","username":"starlit","image":"/media/avatars/a.png"}"#;

    #[test]
    fn login_ok() {
        let body = format!(r#"{{"token":"tok_abc123","user":{USER}}}"#);
        let r = parse_login(200, &body).unwrap();
        assert_eq!(r.token.secret(), "tok_abc123");
        assert_eq!(r.user.username, "starlit");
        assert_eq!(r.user.id, "u_1");
        assert_eq!(r.user.image.as_deref(), Some("/media/avatars/a.png"));
        assert_eq!(r.user.friend_code, None);
    }

    #[test]
    fn login_ok_null_image_and_extra_fields() {
        let body = r#"{"token":"t","user":{"id":"9","username":"x_y","image":null,"extra":1},"more":true}"#;
        let r = parse_login(200, body).unwrap();
        assert_eq!(r.user.image, None);
        assert_eq!(r.user.username, "x_y");
    }

    #[test]
    fn login_ok_but_garbage() {
        assert!(matches!(parse_login(200, "<html>captive portal</html>"), Err(ApiError::BadResponse(_))));
        assert!(matches!(parse_login(200, r#"{"token":"","user":{"id":"1","username":"a"}}"#), Err(ApiError::BadResponse(_))));
        assert!(matches!(parse_login(200, r#"{"token":"has space","user":{"id":"1","username":"a"}}"#), Err(ApiError::BadResponse(_))));
    }

    #[test]
    fn login_errors() {
        assert_eq!(parse_login(401, r#"{"error":"invalid_credentials"}"#).unwrap_err(), ApiError::InvalidCredentials);
        assert_eq!(parse_login(403, r#"{"error":"account_banned"}"#).unwrap_err(), ApiError::Banned);
        assert_eq!(parse_login(429, r#"{"error":"too_many_attempts"}"#).unwrap_err(), ApiError::RateLimited);
        assert_eq!(
            parse_login(400, r#"{"error":"invalid_request","details":[{"path":["login"],"message":"Too short"}, "x"]}"#).unwrap_err(),
            ApiError::InvalidRequest(vec!["login: Too short".into(), "x".into()])
        );
        assert_eq!(parse_login(400, r#"{"error":"invalid_request"}"#).unwrap_err(), ApiError::InvalidRequest(vec![]));
        // Status codes alone (proxy / empty bodies).
        assert_eq!(parse_login(401, "").unwrap_err(), ApiError::InvalidCredentials);
        assert_eq!(parse_login(403, "Forbidden").unwrap_err(), ApiError::Banned);
        assert_eq!(parse_login(429, "slow down").unwrap_err(), ApiError::RateLimited);
        assert_eq!(parse_login(400, "").unwrap_err(), ApiError::InvalidRequest(vec![]));
        assert_eq!(parse_login(500, "oops").unwrap_err(), ApiError::Server(500));
        assert_eq!(parse_login(503, r#"{"error":"maintenance"}"#).unwrap_err(), ApiError::Server(503));
        assert_eq!(parse_login(404, "").unwrap_err(), ApiError::Server(404));
    }

    #[test]
    fn coded_errors() {
        assert_eq!(
            parse_json::<serde_json::Value>(409, r#"{"error":"already_friends"}"#).unwrap_err(),
            ApiError::Rejected { status: 409, code: "already_friends".into(), file: None }
        );
        assert_eq!(
            parse_json::<serde_json::Value>(404, r#"{"error":"not_found"}"#).unwrap_err().code(),
            Some("not_found")
        );
        let e = parse_json::<serde_json::Value>(400, r#"{"error":"file_too_large","details":{"file":"video.mp4"}}"#).unwrap_err();
        assert_eq!(e, ApiError::Rejected { status: 400, code: "file_too_large".into(), file: Some("video.mp4".into()) });
        assert_eq!(e.message(), "a file is too large (video.mp4)");
        assert_eq!(
            parse_json::<serde_json::Value>(429, r#"{"error":"too_many_uploads"}"#).unwrap_err().code(),
            Some("too_many_uploads")
        );
        assert_eq!(parse_json::<serde_json::Value>(429, "").unwrap_err(), ApiError::RateLimited);
        assert_eq!(parse_json::<serde_json::Value>(404, "nope").unwrap_err(), ApiError::Server(404));
        assert_eq!(parse_json::<serde_json::Value>(500, r#"{"error":"boom"}"#).unwrap_err(), ApiError::Server(500));
        assert!(!ApiError::Rejected { status: 409, code: "self".into(), file: None }.is_unreachable());
        assert_eq!(code_message("some_new_code"), "some new code");
        assert_eq!(code_message("too_many_reports"), "too many reports — try again in an hour");
        assert_eq!(enc("a b/ü"), "a%20b%2F%C3%BC");
    }

    #[test]
    fn me_ok() {
        let body = r#"{"user":{"id":"u_1","username":"starlit","image":null,"friendCode":"ABCD-1234"}}"#;
        let u = parse_me(200, body).unwrap();
        assert_eq!(u.username, "starlit");
        assert_eq!(u.friend_code.as_deref(), Some("ABCD-1234"));
        assert_eq!(u.image, None);
    }

    #[test]
    fn me_errors() {
        assert_eq!(parse_me(401, r#"{"error":"unauthorized"}"#).unwrap_err(), ApiError::Unauthorized);
        assert_eq!(parse_me(401, "").unwrap_err(), ApiError::Unauthorized);
        assert_eq!(parse_me(403, r#"{"error":"account_banned"}"#).unwrap_err(), ApiError::Banned);
        assert_eq!(parse_me(403, "").unwrap_err(), ApiError::Server(403));
        assert_eq!(parse_me(502, "<html>bad gateway</html>").unwrap_err(), ApiError::Server(502));
        assert!(matches!(parse_me(200, r#"{"ok":true}"#), Err(ApiError::BadResponse(_))));
    }

    #[test]
    fn logout_and_ping() {
        assert_eq!(parse_logout(200, r#"{"ok":true}"#), Ok(()));
        assert_eq!(parse_logout(401, r#"{"error":"unauthorized"}"#), Err(ApiError::Unauthorized));
        assert_eq!(parse_ping(401, r#"{"error":"unauthorized"}"#), Ok(()));
        assert_eq!(parse_ping(500, ""), Err(ApiError::Server(500)));
    }

    #[test]
    fn unreachable_classification() {
        assert!(ApiError::Network("timeout".into()).is_unreachable());
        assert!(ApiError::Server(500).is_unreachable());
        assert!(ApiError::Server(503).is_unreachable());
        assert!(ApiError::BadResponse("html".into()).is_unreachable());
        assert!(!ApiError::Server(404).is_unreachable());
        assert!(!ApiError::Unauthorized.is_unreachable());
        assert!(!ApiError::InvalidCredentials.is_unreachable());
        assert!(!ApiError::RateLimited.is_unreachable());
    }

    #[test]
    fn messages() {
        assert_eq!(ApiError::InvalidCredentials.message(), "wrong email/player name or password");
        assert_eq!(ApiError::Banned.message(), "this account is banned");
        assert_eq!(ApiError::RateLimited.message(), "too many tries — wait a minute");
    }

    #[test]
    fn token_is_redacted_and_checked() {
        let t = Token::new("  secret-value  ").unwrap();
        assert_eq!(t.secret(), "secret-value");
        assert!(!format!("{t:?}").contains("secret"));
        assert!(Token::new("").is_none());
        assert!(Token::new("a b").is_none());
        assert!(Token::new("a\nb").is_none());
        assert!(Token::new("tök").is_none());
    }

    #[test]
    fn validation() {
        assert!(validate("ab", "x").is_ok());
        assert!(validate("someone@example.com", "pw").is_ok());
        // Usernames rules don't apply: emails, dots, plus signs, unicode are all fine.
        assert!(validate("first.last+toki@example.co.uk", "pw").is_ok());
        assert!(validate("Zoë", "pw").is_ok());
        assert!(validate("", "pw").is_err());
        assert!(validate("   ", "pw").is_err());
        assert!(validate("a", "pw").is_err());
        assert!(validate(" a ", "pw").is_err());
        assert!(validate(&"a".repeat(254), "pw").is_ok());
        assert!(validate(&"a".repeat(255), "pw").is_err());
        assert!(validate("ab", "").is_err());
        assert!(validate("ab", &"p".repeat(128)).is_ok());
        assert!(validate("ab", &"p".repeat(129)).is_err());
        // A password made of spaces is still a password.
        assert!(validate("ab", " ").is_ok());
    }

    #[test]
    fn version_and_agent() {
        assert_eq!(version_label("0", "1", "0"), "0.1");
        assert_eq!(version_label("1", "2", "3"), "1.2.3");
        let ua = user_agent();
        assert!(ua.starts_with("Toki/"));
        assert!(ua.ends_with(&format!("({})", os_name())));
    }

    /// Live check against the real server: `cargo test --bin toki live_api -- --ignored`.
    #[test]
    #[ignore]
    fn live_api() {
        assert_eq!(ping(), Ok(()));
        let bogus = Token::new("not-a-real-session-token").unwrap();
        assert_eq!(me(&bogus), Err(ApiError::Unauthorized));
        let r = login("toki-client-selftest", "definitely-wrong-password");
        assert!(matches!(r, Err(ApiError::InvalidCredentials) | Err(ApiError::RateLimited)), "{r:?}");
    }

    #[test]
    fn urls() {
        assert_eq!(host_of("https://tokigame.com"), "tokigame.com");
        assert_eq!(host_of("http://localhost:3000/x"), "localhost:3000");
        let u = User { id: "1".into(), username: "a".into(), image: Some("/media/avatars/a.png".into()), friend_code: None, display_name: None };
        assert!(u.image_url().unwrap().ends_with("/media/avatars/a.png"));
        assert!(!u.image_url().unwrap().contains("//media"));
    }
}
