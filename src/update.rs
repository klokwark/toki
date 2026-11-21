//! Self-updater. Updates come ONLY from tokigame.com, over plain public HTTPS (no login, no
//! tokens, no keys in the game):
//!
//! 1. On start (worker thread) and every 6 h while on menus:
//!    `GET <base>/api/game/updates?platform=macos|windows&current=<version>[&channel=beta]`
//! 2. UPDATE downloads `<base><download.url>` next to the install (resumable with `Range`),
//!    then checks size + SHA-256 against the answer. Any mismatch → deleted, never installed.
//! 3. macOS: copy Toki.app out of the DMG to `.Toki.app.new`, clear quarantine, swap with the
//!    running bundle (→ `.Toki.app.old`), `open -n`, quit. Windows: `Toki.exe.new` → swap with the
//!    running exe (→ `Toki.exe.old`), start it with the same arguments, quit. Leftovers are
//!    deleted on the next start.
//!
//! Steam / Microsoft Store / itch.io / dev builds never self-update. Network errors are silent; nothing blocks a
//! frame; nothing happens during a song.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::Deserialize;

use crate::online::net::{poll, spawn, Job};

/// Seconds between automatic checks while on menus.
const CHECK_EVERY: f64 = 6.0 * 3600.0;
/// Where players get a new copy by hand.
pub const SITE: &str = "https://tokigame.com";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn platform() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("macos")
    } else if cfg!(target_os = "windows") {
        Some("windows")
    } else {
        None
    }
}

// ---------------------------------------------------------------- semver

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// "beta.1" in 0.2.0-beta.1 (empty for releases).
    pub pre: String,
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.to_string()),
            None => (s, String::new()),
        };
        let mut it = core.split('.');
        let v = Version { major: it.next()?.parse().ok()?, minor: it.next()?.parse().ok()?, patch: it.next().unwrap_or("0").parse().ok()?, pre };
        if it.next().is_some() {
            return None;
        }
        Some(v)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre)?;
        }
        Ok(())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Version {
    /// SemVer precedence: 1.0.0-alpha < 1.0.0-alpha.1 < 1.0.0-beta.2 < 1.0.0-rc.1 < 1.0.0.
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        let c = (self.major, self.minor, self.patch).cmp(&(o.major, o.minor, o.patch));
        if c != Equal {
            return c;
        }
        match (self.pre.is_empty(), o.pre.is_empty()) {
            (true, true) => return Equal,
            (true, false) => return Greater,
            (false, true) => return Less,
            _ => {}
        }
        let (a, b): (Vec<&str>, Vec<&str>) = (self.pre.split('.').collect(), o.pre.split('.').collect());
        for (x, y) in a.iter().zip(b.iter()) {
            let c = match (x.parse::<u64>(), y.parse::<u64>()) {
                (Ok(n), Ok(m)) => n.cmp(&m),
                (Ok(_), Err(_)) => Less,
                (Err(_), Ok(_)) => Greater,
                _ => x.cmp(y),
            };
            if c != Equal {
                return c;
            }
        }
        a.len().cmp(&b.len())
    }
}

// ---------------------------------------------------------------- where we run

/// Why this copy doesn't update itself (None = it does).
pub fn disabled_reason() -> Option<&'static str> {
    if std::env::var("TOKI_DISABLE_UPDATER").map(|v| v == "1").unwrap_or(false) {
        return Some("updates are turned off for this copy (TOKI_DISABLE_UPDATER)");
    }
    platform()?;
    if std::env::var_os("SteamAppId").is_some() || std::env::var_os("SteamGameId").is_some() {
        return Some("updates via Steam");
    }
    let exe = std::env::current_exe().ok();
    let exe_dir = exe.as_ref().and_then(|e| e.parent());
    if exe_dir.map(|d| d.join("steam_appid.txt").exists()).unwrap_or(false) {
        return Some("updates via Steam");
    }
    // Store / Steam packages (scripts/windows/package.ps1) put a distribution.txt next to the
    // exe, so a copy started straight from its folder still leaves updates to the store.
    if let Some(why) = exe_dir.and_then(|d| std::fs::read_to_string(d.join("distribution.txt")).ok()).and_then(|t| distribution_reason(&t)) {
        return Some(why);
    }
    // MSIX packages (Microsoft Store) are installed read-only under ...\WindowsApps\.
    if cfg!(target_os = "windows") && exe.as_ref().is_some_and(|e| e.to_string_lossy().to_ascii_lowercase().contains("\\windowsapps\\")) {
        return Some("updates via the Microsoft Store");
    }
    if cfg!(target_os = "macos") && running_bundle().is_none() {
        return Some("dev build — not running from Toki.app");
    }
    if install_dir().map(|d| d.join(".itch").is_dir()).unwrap_or(false) {
        return Some("updates via itch");
    }
    None
}

/// The store named in a `distribution.txt` next to the exe ("steam", "msstore", "itch"); a
/// direct download has no such file, and an unknown name changes nothing.
fn distribution_reason(text: &str) -> Option<&'static str> {
    match text.trim().to_ascii_lowercase().as_str() {
        "steam" => Some("updates via Steam"),
        "msstore" | "microsoft-store" => Some("updates via the Microsoft Store"),
        "itch" => Some("updates via itch"),
        _ => None,
    }
}

/// macOS: …/Toki.app (from …/Toki.app/Contents/MacOS/<bin>).
fn running_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let b = exe.parent()?.parent()?.parent()?.to_path_buf();
    let is_app = b.extension().map(|e| e == "app").unwrap_or(false);
    is_app.then_some(b)
}

/// The folder holding Toki.app (macOS) or Toki.exe (Windows).
fn install_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        running_bundle()?.parent().map(Path::to_path_buf)
    } else {
        std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
    }
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".toki-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"x").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

// ---------------------------------------------------------------- the server's answer

#[allow(dead_code)] // mirrors the server's answer; not every field is shown yet
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Latest {
    pub version: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default, rename = "publishedAt")]
    pub published_at: Option<String>,
}

#[allow(dead_code)] // mirrors the server's answer; not every field is shown yet
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Asset {
    pub url: String,
    #[serde(default)]
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub latest: Option<Latest>,
    #[serde(default, rename = "updateAvailable")]
    pub update_available: bool,
    #[serde(default)]
    pub download: Option<Asset>,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    pub notes: String,
    pub asset: Asset,
}

pub fn parse_answer(text: &str) -> Result<Answer, String> {
    serde_json::from_str(text).map_err(|e| format!("updates: {e}"))
}

/// The update to offer from the server's answer (None = nothing, or skipped / not newer).
pub fn pick(a: &Answer, current: &Version, skip: Option<&str>) -> Option<Release> {
    if !a.update_available {
        return None;
    }
    let l = a.latest.as_ref()?;
    let d = a.download.as_ref()?;
    let v = Version::parse(&l.version)?;
    if v <= *current || skip == Some(v.to_string().as_str()) {
        return None;
    }
    // A test build only moves to other pre-releases, never to a stable release.
    if crate::testbuild::ACTIVE && v.pre.is_empty() {
        return None;
    }
    if d.url.is_empty() || d.size == 0 || d.sha256.len() != 64 || !d.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(Release { version: v, notes: l.notes.clone().unwrap_or_default(), asset: d.clone() })
}

fn base() -> String {
    crate::online::api::base_url()
}

fn agent(global: Option<u64>) -> ureq::Agent {
    use std::time::Duration;
    ureq::Agent::config_builder()
        .timeout_global(global.map(Duration::from_secs))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(crate::online::api::user_agent())
        .tls_config(crate::online::api::tls())
        .build()
        .into()
}

/// Ask tokigame.com (worker thread). Ok(None) = up to date.
pub fn check(beta: bool, skip: Option<String>) -> Result<Option<Release>, String> {
    let Some(p) = platform() else { return Ok(None) };
    check_platform(p, beta, skip)
}

fn check_platform(p: &str, beta: bool, skip: Option<String>) -> Result<Option<Release>, String> {
    let mut url = format!("{}/api/game/updates?platform={p}&current={}", base(), crate::online::api::enc(current_version()));
    if beta {
        url += "&channel=beta";
    }
    let mut r = agent(Some(20)).get(&url).header("Accept", "application/json").call().map_err(|e| e.to_string())?;
    if r.status().as_u16() != 200 {
        return Err(format!("HTTP {}", r.status().as_u16()));
    }
    let text = r.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| e.to_string())?;
    let cur = Version::parse(current_version()).unwrap_or(Version { major: 0, minor: 0, patch: 0, pre: String::new() });
    Ok(pick(&parse_answer(&text)?, &cur, skip.as_deref()))
}

// ---------------------------------------------------------------- download + verify

pub fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::Digest;
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Size + SHA-256 check of a downloaded file.
pub fn verify(path: &Path, a: &Asset) -> Result<(), String> {
    let size = std::fs::metadata(path).map(|m| m.len()).map_err(|e| e.to_string())?;
    if size != a.size {
        return Err(format!("size mismatch ({size} bytes, expected {})", a.size));
    }
    if sha256_file(path)? != a.sha256.to_lowercase() {
        return Err("checksum mismatch".into());
    }
    Ok(())
}

/// Where the download goes: next to the install (same disk, so the final renames are atomic).
fn download_path(r: &Release) -> Result<PathBuf, String> {
    let dir = match std::env::var_os("TOKI_UPDATE_TEST_DIR") {
        Some(d) if cfg!(test) => PathBuf::from(d),
        _ => install_dir().ok_or("no install folder")?,
    };
    if !writable(&dir) {
        return Err(format!("can't write to the game's folder — download the new version from {SITE}"));
    }
    Ok(if cfg!(target_os = "windows") { dir.join("Toki.exe.new") } else { dir.join(format!(".Toki-{}.dmg", r.version)) })
}

/// Download (resuming a partial file) and verify (worker thread). Returns the verified file.
pub fn download(r: &Release, done: Arc<AtomicU64>) -> Result<PathBuf, String> {
    use std::io::{Read, Write};
    if cfg!(target_os = "macos") && running_bundle().map(|b| b.to_string_lossy().contains("/AppTranslocation/")).unwrap_or(false) {
        return Err("move Toki to Applications to enable updates".into());
    }
    let path = download_path(r)?;
    let url = if r.asset.url.starts_with("http") { r.asset.url.clone() } else { format!("{}/{}", base(), r.asset.url.trim_start_matches('/')) };
    let mut attempt = 0;
    loop {
        attempt += 1;
        let mut have = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if have > r.asset.size {
            let _ = std::fs::remove_file(&path);
            have = 0;
        }
        let result: Result<(), String> = (|| {
            if have < r.asset.size {
                let mut req = agent(None).get(&url);
                if have > 0 {
                    req = req.header("Range", format!("bytes={have}-"));
                }
                let mut resp = req.call().map_err(|e| e.to_string())?;
                let mut file = match resp.status().as_u16() {
                    206 if have > 0 => std::fs::OpenOptions::new().append(true).open(&path).map_err(|e| e.to_string())?,
                    200 => {
                        have = 0;
                        std::fs::File::create(&path).map_err(|e| e.to_string())?
                    }
                    s => return Err(format!("HTTP {s}")),
                };
                let mut reader = resp.body_mut().as_reader();
                let mut buf = vec![0u8; 64 * 1024];
                let mut pos = have;
                done.store(pos, Ordering::Relaxed);
                loop {
                    let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    pos += n as u64;
                    done.store(pos, Ordering::Relaxed);
                    if pos > r.asset.size {
                        return Err("download is larger than announced".into());
                    }
                }
                file.flush().map_err(|e| e.to_string())?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => break,
            Err(e) if attempt < 4 && !e.starts_with("HTTP 4") => {
                elog!("[update] download: {e} (resuming)");
                std::thread::sleep(std::time::Duration::from_secs(1 << attempt));
            }
            Err(e) => return Err(format!("download failed: {e}")),
        }
    }
    if let Err(e) = verify(&path, &r.asset) {
        let _ = std::fs::remove_file(&path);
        return Err(format!("rejected the download: {e}"));
    }
    Ok(path)
}

// ---------------------------------------------------------------- install

pub enum Installed {
    /// Quit now: the new version is starting (macOS and Windows only).
    #[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
    Restarting,
    /// This copy can't be replaced: show this.
    Message(String),
}

/// Install the verified file (from a menu; the caller quits on Restarting).
pub fn install(file: &Path, r: &Release) -> Result<Installed, String> {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let _ = r;
        let Some(bundle) = running_bundle() else { return Ok(Installed::Message(format!("download the new version from {SITE}"))) };
        if bundle.to_string_lossy().contains("/AppTranslocation/") {
            return Ok(Installed::Message("move Toki to Applications to enable updates".into()));
        }
        let dir = bundle.parent().ok_or("no install folder")?.to_path_buf();
        if !writable(&dir) {
            return Ok(Installed::Message(format!("download the new version from {SITE}")));
        }
        let new_app = dir.join(".Toki.app.new");
        let old_app = dir.join(".Toki.app.old");
        let _ = std::fs::remove_dir_all(&new_app);
        let mnt = std::env::temp_dir().join(format!("toki-update-mnt-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&mnt);
        let attached = Command::new("hdiutil").args(["attach", "-nobrowse", "-noautoopen", "-readonly", "-mountpoint"]).arg(&mnt).arg(file).status().map(|s| s.success()).unwrap_or(false);
        if !attached {
            return Err("couldn't open the update disk image".into());
        }
        let copied = Command::new("ditto").arg(mnt.join("Toki.app")).arg(&new_app).status().map(|s| s.success()).unwrap_or(false);
        let _ = Command::new("hdiutil").args(["detach", "-quiet", "-force"]).arg(&mnt).status();
        let _ = std::fs::remove_dir(&mnt);
        if !copied || !new_app.join("Contents").is_dir() {
            let _ = std::fs::remove_dir_all(&new_app);
            return Err("the update disk image has no Toki.app".into());
        }
        let _ = Command::new("xattr").args(["-dr", "com.apple.quarantine"]).arg(&new_app).status();
        let _ = std::fs::remove_dir_all(&old_app);
        std::fs::rename(&bundle, &old_app).map_err(|e| format!("couldn't move the old app: {e}"))?;
        if let Err(e) = std::fs::rename(&new_app, &bundle) {
            let _ = std::fs::rename(&old_app, &bundle);
            return Err(format!("couldn't move the new app: {e}"));
        }
        let _ = std::fs::remove_file(file);
        Command::new("open").arg("-n").arg(&bundle).spawn().map_err(|e| e.to_string())?;
        Ok(Installed::Restarting)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = r;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = exe.parent().ok_or("no folder")?.to_path_buf();
        if !writable(&dir) {
            return Ok(Installed::Message(format!("download the new version from {SITE}")));
        }
        let old = dir.join("Toki.exe.old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).map_err(|e| format!("couldn't move the old game: {e}"))?;
        if let Err(e) = std::fs::rename(file, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(format!("couldn't move the new game: {e}"));
        }
        let args: Vec<String> = std::env::args().skip(1).collect();
        std::process::Command::new(&exe).args(&args).current_dir(&dir).spawn().map_err(|e| format!("couldn't start the new version: {e}"))?;
        Ok(Installed::Restarting)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (file, r);
        Ok(Installed::Message(format!("download the new version from {SITE}")))
    }
}

/// On every start: delete leftovers of an earlier update (background thread).
pub fn cleanup_old() {
    std::thread::spawn(|| {
        let Some(dir) = install_dir() else { return };
        if cfg!(target_os = "macos") {
            for n in [".Toki.app.old", ".Toki.app.new"] {
                let _ = std::fs::remove_dir_all(dir.join(n));
            }
        } else if cfg!(target_os = "windows") {
            let _ = std::fs::remove_file(dir.join("Toki.exe.old"));
        }
    });
}

/// QA (`TOKI_FAKE_UPDATE=1 toki --shot title ...`): pretend an update is on offer.
pub fn qa_fake() -> Option<State> {
    std::env::var("TOKI_FAKE_UPDATE").ok()?;
    let asset = Asset { url: "/x".into(), name: "Toki.dmg".into(), size: 1, sha256: "0".repeat(64) };
    Some(State::Available(Release { version: Version::parse("0.2.0").unwrap(), notes: "- Friends, leaderboards and player maps\n- Faster loading\n- Dev console".into(), asset }))
}

// ---------------------------------------------------------------- state for the menus

pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    /// Verified and ready to install.
    Ready(Release, PathBuf),
    Failed(String),
}

pub struct Updater {
    pub state: State,
    check_job: Option<Job<Result<Option<Release>, String>>>,
    dl_job: Option<Job<Result<PathBuf, String>>>,
    pub done: Arc<AtomicU64>,
    last_check: Option<f64>,
    /// The check was started from Settings (show "up to date" / errors).
    pub manual: bool,
    /// LATER on the banner: hidden until the next check finds something.
    pub later: bool,
    /// The banner's notes panel is open.
    pub notes_open: bool,
}

impl Updater {
    pub fn new() -> Updater {
        Updater { state: State::Idle, check_job: None, dl_job: None, done: Arc::new(AtomicU64::new(0)), last_check: None, manual: false, later: false, notes_open: false }
    }

    pub fn busy(&self) -> bool {
        self.check_job.is_some() || self.dl_job.is_some()
    }

    pub fn check_now(&mut self, s: &crate::settings::Settings, manual: bool, now: f64) {
        if self.busy() || disabled_reason().is_some() {
            return;
        }
        self.manual = manual;
        self.last_check = Some(now);
        if manual {
            self.state = State::Checking;
        }
        // Test builds: the pre-release channel, always.
        let beta = s.update_beta || crate::testbuild::ACTIVE;
        let skip = if manual { None } else { s.update_skip.clone() };
        self.check_job = Some(spawn(move || check(beta, skip)));
    }

    /// Per frame. `menu`: the player is on a menu (automatic checks only happen there).
    pub fn poll(&mut self, s: &crate::settings::Settings, now: f64, menu: bool) {
        if let Some(r) = poll(&mut self.check_job) {
            match r {
                Ok(Some(rel)) => {
                    elog!("[update] v{} available", rel.version);
                    self.later = false;
                    self.state = State::Available(rel);
                }
                Ok(None) => self.state = State::UpToDate,
                Err(e) => {
                    elog!("[update] check failed: {e}");
                    self.state = if self.manual { State::Failed(format!("couldn't reach {}", crate::online::api::host_label())) } else { State::Idle };
                }
            }
        }
        if let Some(r) = poll(&mut self.dl_job) {
            let State::Downloading(rel) = std::mem::replace(&mut self.state, State::Idle) else { return };
            self.state = match r {
                Ok(p) => State::Ready(rel, p),
                Err(e) => {
                    elog!("[update] {e}");
                    State::Failed(e)
                }
            };
        }
        let due = self.last_check.map(|t| now - t > CHECK_EVERY).unwrap_or(true);
        if menu && due && s.update_auto_check && !self.busy() && matches!(self.state, State::Idle | State::UpToDate) {
            self.check_now(s, false, now);
        }
    }

    /// UPDATE pressed: download + verify in the background.
    pub fn start_download(&mut self) {
        if self.dl_job.is_some() {
            return;
        }
        if let State::Available(rel) = std::mem::replace(&mut self.state, State::Idle) {
            self.done.store(0, Ordering::Relaxed);
            let (r, d) = (rel.clone(), self.done.clone());
            self.dl_job = Some(spawn(move || download(&r, d)));
            self.state = State::Downloading(rel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn version_order() {
        assert!(v("0.1.10") > v("0.1.9"));
        assert!(v("1.0.0") > v("1.0.0-beta.2"));
        assert!(v("1.0.0-beta.2") > v("1.0.0-beta.1"));
        assert!(v("1.0.0-beta.10") > v("1.0.0-beta.2"));
        assert!(v("1.0.0-rc.1") > v("1.0.0-beta.9"));
        assert!(v("0.2.0") > v("0.1.99"));
        assert_eq!(v("v0.1.2"), v("0.1.2"));
        assert_eq!(v("1.2.3+build.5"), v("1.2.3"));
        assert_eq!(v("0.2.0-beta.1").to_string(), "0.2.0-beta.1");
        assert!(Version::parse("x.y.z").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
        assert!(Version::parse(current_version()).is_some());
    }

    #[test]
    fn distribution_file() {
        assert_eq!(distribution_reason("steam\r\n"), Some("updates via Steam"));
        assert_eq!(distribution_reason(" MSStore "), Some("updates via the Microsoft Store"));
        assert_eq!(distribution_reason("itch"), Some("updates via itch"));
        assert_eq!(distribution_reason("direct"), None);
        assert_eq!(distribution_reason(""), None);
    }

    const SHA: &str = "a2546cad00000000000000000000000000000000000000000000000000000000";

    #[test]
    fn server_answer() {
        let body = format!(
            r#"{{"latest":{{"version":"0.1.2","tag":"v0.1.2","name":"Toki 0.1.2","notes":"- faster","prerelease":false,"publishedAt":"2026-11-16T07:00:00Z"}},
            "updateAvailable":true,"download":{{"url":"/api/downloads/releases/v0.1.2/Toki.dmg","name":"Toki.dmg","size":17699390,"sha256":"{SHA}"}}}}"#
        );
        let a = parse_answer(&body).unwrap();
        assert_eq!(a.latest.as_ref().unwrap().tag, "v0.1.2");
        let r = pick(&a, &v("0.1.1"), None).unwrap();
        assert_eq!(r.version, v("0.1.2"));
        assert_eq!(r.asset.size, 17699390);
        assert_eq!(r.notes, "- faster");
        assert!(pick(&a, &v("0.1.2"), None).is_none(), "same version");
        assert!(pick(&a, &v("0.1.1"), Some("0.1.2")).is_none(), "skipped");
        let none = parse_answer(r#"{"latest":null,"updateAvailable":false,"download":null}"#).unwrap();
        assert!(pick(&none, &v("0.1.1"), None).is_none());
        let no_file = parse_answer(r#"{"latest":{"version":"0.2.0","tag":"v0.2.0"},"updateAvailable":true,"download":null}"#).unwrap();
        assert!(pick(&no_file, &v("0.1.1"), None).is_none());
        let bad_sha = body.replace(SHA, "nothex");
        assert!(pick(&parse_answer(&bad_sha).unwrap(), &v("0.1.1"), None).is_none());
        assert!(parse_answer("<html>").is_err());
    }

    /// Against the local stand-in server (scratch mock_api.py):
    /// TOKI_API_URL=http://127.0.0.1:8765 cargo test update_server -- --ignored
    #[test]
    #[ignore]
    fn update_server_roundtrip() {
        let dir = std::env::temp_dir().join(format!("toki-upd-srv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("TOKI_UPDATE_TEST_DIR", &dir);
        let r = check_platform("windows", false, None).unwrap().expect("update offered");
        assert_eq!(r.version, v("9.9.9"));
        assert!(check_platform("windows", false, Some("9.9.9".into())).unwrap().is_none(), "skip");
        // An interrupted earlier download: the first bytes are already there -> Range resume.
        let part = download_path(&r).unwrap();
        let full = reqwest_like(&format!("{}{}", base(), r.asset.url));
        std::fs::write(&part, &full[..1000]).unwrap();
        let done = Arc::new(AtomicU64::new(0));
        let p = download(&r, done.clone()).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), full);
        assert_eq!(done.load(Ordering::Relaxed), r.asset.size);
        // Corrupted on the server -> rejected and deleted.
        let mut bad = r.clone();
        bad.asset.sha256 = "0".repeat(64);
        let _ = std::fs::remove_file(&p);
        assert!(download(&bad, Arc::new(AtomicU64::new(0))).unwrap_err().contains("rejected"));
        assert!(!download_path(&bad).unwrap().exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn reqwest_like(url: &str) -> Vec<u8> {
        let mut r = agent(Some(20)).get(url).call().unwrap();
        r.body_mut().with_config().limit(64 << 20).read_to_vec().unwrap()
    }

    #[test]
    fn corrupted_download_is_rejected() {
        let dir = std::env::temp_dir().join(format!("toki-upd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Toki.dmg");
        std::fs::write(&p, b"abc").unwrap();
        let good = Asset { url: "/x".into(), name: "Toki.dmg".into(), size: 3, sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into() };
        assert_eq!(verify(&p, &good), Ok(()));
        std::fs::write(&p, b"abd").unwrap();
        assert!(verify(&p, &good).unwrap_err().contains("checksum"));
        std::fs::write(&p, b"ab").unwrap();
        assert!(verify(&p, &good).unwrap_err().contains("size"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
