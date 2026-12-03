//! Claude in the Studio: an MCP (Model Context Protocol) server inside the game, dev machines
//! only. Claude Code / Claude Desktop connect to it and build levels with the same data and
//! commands the Studio's own UI uses: balls, timing, sections, the level document (layers,
//! camera / lane / stage / post tracks, modulators, triggers, lyric style), lyrics, song info,
//! screenshots of the live preview, play-tests.
//!
//! * Transport: MCP's Streamable HTTP (JSON-RPC 2.0 POSTed to `http://127.0.0.1:<port>/mcp`,
//!   plain JSON answers, no server-sent events), localhost only, `Authorization: Bearer <token>`.
//!   Port and token live in `<data dir>/mcp.json` (created once). `Euphonia --mcp` is a stdio bridge
//!   to it, which is what the Claude menu sets up: Claude Desktop and Claude Code start the bridge
//!   and the bridge finds the running game, so no token ever goes into a config file.
//! * Threads: the server answers on its own threads; every tool call is queued for the main
//!   thread (`take_call`), where the open scene runs it (the Studio, `Scene::mcp_call`) or the
//!   app does (`app.rs`: library, opening songs). A call can take several frames (screenshots,
//!   loading a song) and answers when it's done.
//! * Every change Claude makes is one named undo step in the Studio ("Claude: …").

pub mod app;
pub mod tools;

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The MCP revision we speak (clients asking for another known one get theirs echoed).
const PROTOCOL: &str = "2025-06-18";
const KNOWN_PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// How long a tool call may wait for the main thread.
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
const DEFAULT_PORT: u16 = 47821;

// ---------------------------------------------------------------- config

/// `<data dir>/mcp.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub port: u16,
    pub token: String,
    /// Start the server with the game (the Claude menu's MCP SERVER switch).
    pub enabled: bool,
    /// Claude may change the level (off: it can only look).
    pub allow_edits: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config { port: DEFAULT_PORT, token: String::new(), enabled: false, allow_edits: true }
    }
}

fn config_path() -> PathBuf {
    crate::song::data_dir().join("mcp.json")
}

fn new_token() -> String {
    let mut b = [0u8; 24];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The saved config; a missing token is made (and saved) on first use.
pub fn config() -> Config {
    let mut c: Config = std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if c.token.len() < 16 {
        c.token = new_token();
        save_config(&c);
    }
    c
}

pub fn save_config(c: &Config) {
    let _ = std::fs::create_dir_all(crate::song::data_dir());
    if let Ok(s) = serde_json::to_string_pretty(c) {
        let p = config_path();
        let _ = std::fs::write(&p, s);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
        }
    }
}

/// May Claude change things right now (the menu toggle, read live).
pub fn edits_allowed() -> bool {
    EDITS.load(Ordering::Relaxed)
}

pub fn set_edits_allowed(on: bool) {
    EDITS.store(on, Ordering::Relaxed);
    let mut c = config();
    c.allow_edits = on;
    save_config(&c);
}

static EDITS: AtomicBool = AtomicBool::new(true);

// ---------------------------------------------------------------- tool calls

/// One tool call waiting for the main thread.
pub struct Call {
    pub tool: String,
    pub args: Value,
    reply: Sender<ToolResult>,
}

impl Call {
    pub fn reply(self, r: ToolResult) {
        log(&format!("{} → {}", self.tool, if r.is_error { "error" } else { "ok" }));
        let _ = self.reply.send(r);
    }
    pub fn str(&self, k: &str) -> Option<&str> {
        self.args.get(k).and_then(Value::as_str)
    }
    pub fn f64(&self, k: &str) -> Option<f64> {
        self.args.get(k).and_then(Value::as_f64)
    }
    pub fn bool(&self, k: &str) -> Option<bool> {
        self.args.get(k).and_then(Value::as_bool)
    }
}

pub enum Content {
    Text(String),
    /// PNG bytes.
    Image(Vec<u8>),
}

pub struct ToolResult {
    pub content: Vec<Content>,
    pub is_error: bool,
}

impl ToolResult {
    pub fn text(s: impl Into<String>) -> ToolResult {
        ToolResult { content: vec![Content::Text(s.into())], is_error: false }
    }
    /// Pretty JSON as text (what Claude reads best).
    pub fn json(v: &Value) -> ToolResult {
        ToolResult::text(serde_json::to_string_pretty(v).unwrap_or_default())
    }
    pub fn error(s: impl Into<String>) -> ToolResult {
        ToolResult { content: vec![Content::Text(s.into())], is_error: true }
    }
    pub fn image(png: Vec<u8>, caption: impl Into<String>) -> ToolResult {
        ToolResult { content: vec![Content::Image(png), Content::Text(caption.into())], is_error: false }
    }
    fn to_json(&self) -> Value {
        use base64_lite::encode;
        let content: Vec<Value> = self
            .content
            .iter()
            .map(|c| match c {
                Content::Text(t) => json!({ "type": "text", "text": t }),
                Content::Image(png) => json!({ "type": "image", "data": encode(png), "mimeType": "image/png" }),
            })
            .collect();
        json!({ "content": content, "isError": self.is_error })
    }
}

static QUEUE: Mutex<VecDeque<Call>> = Mutex::new(VecDeque::new());

/// Main thread, every frame: the next call to run.
pub fn take_call() -> Option<Call> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
}

fn submit(tool: &str, args: Value) -> ToolResult {
    let (tx, rx): (Sender<ToolResult>, Receiver<ToolResult>) = channel();
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push_back(Call { tool: tool.to_string(), args, reply: tx });
    match rx.recv_timeout(CALL_TIMEOUT) {
        Ok(r) => r,
        Err(_) => ToolResult::error("Euphonia didn't answer in time (is it stuck on a loading screen?)."),
    }
}

// ---------------------------------------------------------------- activity log

static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static CLIENT: Mutex<String> = Mutex::new(String::new());

fn log(s: &str) {
    let mut l = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let stamp = chrono_like_now();
    l.push_back(format!("{stamp}  {s}"));
    while l.len() > 60 {
        l.pop_front();
    }
}

/// Newest last.
pub fn log_lines() -> Vec<String> {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
}

/// The last client that said hello ("claude-code", "claude-ai", …).
pub fn client() -> String {
    CLIENT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// HH:MM:SS (UTC is fine for a log that lives a session).
fn chrono_like_now() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{:02}:{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

// ---------------------------------------------------------------- server

struct Running {
    stop: Arc<AtomicBool>,
    port: u16,
}

static SERVER: Mutex<Option<Running>> = Mutex::new(None);

pub fn running() -> Option<u16> {
    SERVER.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|r| r.port)
}

/// Start listening (dev machines only). Saves `enabled` so it comes back with the game.
pub fn start() -> Result<u16, String> {
    if !crate::dev::dev_machine() {
        return Err("the MCP server is for dev machines only".into());
    }
    if let Some(p) = running() {
        return Ok(p);
    }
    let mut cfg = config();
    EDITS.store(cfg.allow_edits, Ordering::Relaxed);
    let listener = TcpListener::bind(("127.0.0.1", cfg.port)).or_else(|_| TcpListener::bind(("127.0.0.1", 0))).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    cfg.port = port;
    cfg.enabled = true;
    save_config(&cfg);
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let token = cfg.token.clone();
    std::thread::Builder::new()
        .name("euphonia-mcp".into())
        .spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((s, _)) => {
                        let token = token.clone();
                        let _ = std::thread::Builder::new().name("euphonia-mcp-conn".into()).spawn(move || serve_conn(s, &token));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(25)),
                }
            }
        })
        .map_err(|e| e.to_string())?;
    *SERVER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { stop, port });
    log(&format!("server on 127.0.0.1:{port}"));
    Ok(port)
}

pub fn stop() {
    if let Some(r) = SERVER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        r.stop.store(true, Ordering::Relaxed);
        log("server stopped");
    }
    let mut cfg = config();
    cfg.enabled = false;
    save_config(&cfg);
}

/// At start-up: bring the server back if it was on last time.
pub fn autostart() {
    let c = config();
    EDITS.store(c.allow_edits, Ordering::Relaxed);
    if c.enabled && crate::dev::dev_machine() {
        if let Err(e) = start() {
            elog!("[mcp] {e}");
        }
    }
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

fn read_request(s: &TcpStream) -> Option<Request> {
    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
        if headers.len() > 100 {
            return None;
        }
    }
    let len: usize = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    if len > 32 << 20 {
        return None;
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).ok()?;
    Some(Request { method, path, headers, body })
}

fn respond(mut s: &TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
    let _ = s.flush();
}

fn serve_conn(s: TcpStream, token: &str) {
    let Some(req) = read_request(&s) else { return };
    // DNS rebinding: browsers send an Origin; only local pages may talk to us.
    if let Some(o) = req.header("origin") {
        let local = ["http://localhost", "http://127.0.0.1", "https://localhost", "https://127.0.0.1"].iter().any(|p| o == *p || o.starts_with(&format!("{p}:")));
        if !local {
            return respond(&s, "403 Forbidden", "text/plain", b"origin not allowed");
        }
    }
    let auth_ok = req.header("authorization").and_then(|a| a.strip_prefix("Bearer ")).is_some_and(|t| constant_eq(t.trim(), token));
    if !auth_ok {
        return respond(&s, "401 Unauthorized", "text/plain", b"missing or wrong token (see mcp.json in Euphonia's data folder)");
    }
    if req.path.split('?').next() != Some("/mcp") {
        return respond(&s, "404 Not Found", "text/plain", b"not found");
    }
    match req.method.as_str() {
        "POST" => {}
        "DELETE" => return respond(&s, "200 OK", "text/plain", b""),
        _ => return respond(&s, "405 Method Not Allowed", "text/plain", b"POST only"),
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&req.body) else {
        let e = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "parse error" } });
        return respond(&s, "400 Bad Request", "application/json", e.to_string().as_bytes());
    };
    let out = match &msg {
        Value::Array(batch) => {
            let rs: Vec<Value> = batch.iter().filter_map(|m| handle(m, true)).collect();
            (!rs.is_empty()).then(|| Value::Array(rs))
        }
        m => handle(m, true),
    };
    match out {
        Some(v) => respond(&s, "200 OK", "application/json", v.to_string().as_bytes()),
        None => respond(&s, "202 Accepted", "text/plain", b""),
    }
}

fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// One JSON-RPC message. `online`: the game is here to run tools (false in the bridge when the
/// game isn't running: it still introduces itself and lists its tools).
fn handle(msg: &Value, online: bool) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    // Notifications (no id) and stray responses get no answer.
    let id = id?;
    let ok = |result: Value| Some(json!({ "jsonrpc": "2.0", "id": id.clone(), "result": result }));
    let err = |code: i64, message: &str| Some(json!({ "jsonrpc": "2.0", "id": id.clone(), "error": { "code": code, "message": message } }));
    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL);
            let version = if KNOWN_PROTOCOLS.contains(&asked) { asked } else { PROTOCOL };
            if let Some(name) = params.pointer("/clientInfo/name").and_then(Value::as_str) {
                *CLIENT.lock().unwrap_or_else(|e| e.into_inner()) = name.to_string();
                log(&format!("{name} connected"));
            }
            ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false }, "resources": { "listChanged": false }, "prompts": { "listChanged": false } },
                "serverInfo": { "name": "euphonia", "title": "Euphonia Studio", "version": env!("CARGO_PKG_VERSION") },
                "instructions": tools::INSTRUCTIONS,
            }))
        }
        "ping" => ok(json!({})),
        "tools/list" => ok(json!({ "tools": tools::list() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let Some(def) = tools::find(name) else { return err(-32602, &format!("unknown tool {name}")) };
            let r = if !online {
                ToolResult::error("Euphonia isn't running, or its MCP server is off. Start Euphonia on the dev machine, open the Studio and turn on Claude → MCP server.")
            } else if def.edits && !edits_allowed() {
                ToolResult::error("Editing is off: in Euphonia's Studio, Claude → Let Claude edit.")
            } else {
                submit(name, args)
            };
            ok(r.to_json())
        }
        "resources/list" => ok(json!({ "resources": tools::resources() })),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            match tools::read_resource(uri) {
                Some((mime, text)) => ok(json!({ "contents": [{ "uri": uri, "mimeType": mime, "text": text }] })),
                None => err(-32002, &format!("no resource {uri}")),
            }
        }
        "resources/templates/list" => ok(json!({ "resourceTemplates": [] })),
        "prompts/list" => ok(json!({ "prompts": tools::prompts() })),
        "prompts/get" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match tools::prompt(name, &args) {
                Some(p) => ok(p),
                None => err(-32602, &format!("no prompt {name}")),
            }
        }
        _ => err(-32601, &format!("method not found: {method}")),
    }
}

// ---------------------------------------------------------------- stdio bridge

/// `Euphonia --mcp`: what Claude Desktop / Claude Code start. Reads JSON-RPC lines on stdin, passes
/// them to the running game, prints the answers. Without a running game it still answers
/// `initialize` / `tools/list` (and says so on tool calls), so the client shows Euphonia's tools.
pub fn bridge() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match forward(&line) {
            Some(Ok(body)) => (!body.trim().is_empty()).then_some(body),
            // Game not reachable: answer here.
            _ => serde_json::from_str::<Value>(&line).ok().and_then(|m| handle(&m, false)).map(|v| v.to_string()),
        };
        if let Some(r) = reply {
            let _ = writeln!(out, "{}", r.trim());
            let _ = out.flush();
        }
    }
}

/// POST one message to the game. None: nobody listening (or no config yet).
fn forward(body: &str) -> Option<Result<String, String>> {
    let c: Config = std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok())?;
    let addr = SocketAddr::from(([127, 0, 0, 1], c.port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    let _ = s.set_read_timeout(Some(CALL_TIMEOUT + Duration::from_secs(10)));
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        c.port,
        c.token,
        body.len()
    );
    s.write_all(req.as_bytes()).ok()?;
    let mut resp = Vec::new();
    let started = Instant::now();
    if s.read_to_end(&mut resp).is_err() && resp.is_empty() {
        return Some(Err(format!("no answer after {:.0} s", started.elapsed().as_secs_f32())));
    }
    let text = String::from_utf8_lossy(&resp).to_string();
    let (head, body) = text.split_once("\r\n\r\n")?;
    let status = head.lines().next().unwrap_or("");
    if status.contains(" 401 ") {
        return Some(Err("token mismatch".into()));
    }
    Some(Ok(body.to_string()))
}

/// Tiny base64 (standard alphabet, padded) for screenshots.
mod base64_lite {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    pub fn encode(b: &[u8]) -> String {
        let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
        for c in b.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            s.push(A[(n >> 18) as usize & 63] as char);
            s.push(A[(n >> 12) as usize & 63] as char);
            s.push(if c.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
            s.push(if c.len() > 2 { A[n as usize & 63] as char } else { '=' });
        }
        s
    }

    pub fn decode(s: &str) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(s.len() / 4 * 3);
        let mut buf = 0u32;
        let mut bits = 0;
        for ch in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
            let v = A.iter().position(|a| *a == ch)? as u32;
            buf = buf << 6 | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buf >> bits) as u8);
            }
        }
        Some(out)
    }

    #[cfg(test)]
    #[test]
    fn round_trip() {
        for s in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            assert_eq!(decode(&encode(s)).unwrap(), s);
        }
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
    }
}

pub use base64_lite::decode as base64_decode;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_and_list_without_the_game() {
        let init = handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26", "clientInfo": { "name": "test" } } }), false).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], "euphonia");
        let list = handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }), false).unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.len() > 20);
        for t in tools {
            assert!(t["inputSchema"]["type"] == "object", "{}", t["name"]);
        }
        // Notifications get no answer.
        assert!(handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), false).is_none());
        // A call while the game is away explains itself.
        let call = handle(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "status", "arguments": {} } }), false).unwrap();
        assert_eq!(call["result"]["isError"], true);
        let unknown = handle(&json!({ "jsonrpc": "2.0", "id": 4, "method": "nope" }), false).unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[test]
    fn resources_and_prompts_resolve() {
        for r in tools::resources() {
            assert!(tools::read_resource(r["uri"].as_str().unwrap()).is_some());
        }
        for p in tools::prompts() {
            assert!(tools::prompt(p["name"].as_str().unwrap(), &json!({})).is_some());
        }
    }
}
