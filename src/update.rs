//! In-game updates from GitHub Releases.
//!
//! On start (and at most every 6 h while on menus) a worker thread fetches
//! `https://github.com/<repo>/releases/latest/download/latest.json` (beta channel: the newest
//! release incl. pre-releases, via the GitHub API) and compares versions. Updating downloads the
//! platform asset, checks its size, SHA-256 and ed25519 signature (public key compiled in from
//! assets/update_key.pub) and only then installs:
//! - macOS: copy Toki.app out of Toki.dmg next to the running bundle, `codesign --verify --deep --strict`,
//!   swap the bundles (old one → Toki.app.old, deleted on next start), relaunch with `open -n`.
//! - Windows: the running Toki.exe is renamed to Toki.exe.old (deleted on next start), the new
//!   one takes its place and is started.
//! Network errors during checks are silent. Nothing here ever runs during a song.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::Deserialize;

use crate::online::net::{poll, spawn, Job};

/// Where releases are published: a public repo. CI can bake in another one
/// (TOKI_RELEASES_REPO at build time, from the RELEASES_REPO variable); TOKI_UPDATE_REPO overrides
/// at run time (testing).
pub const REPO: &str = match option_env!("TOKI_RELEASES_REPO") {
    Some(r) => r,
    None => "klokwark/toki",
};
/// base64 of the 32-byte ed25519 public key (`scripts/update_signing.py keygen` writes it).
const PUBLIC_KEY: &str = include_str!("../assets/update_key.pub");
/// Seconds between automatic checks while on menus.
const CHECK_EVERY: f64 = 6.0 * 3600.0;

pub fn repo() -> String {
    std::env::var("TOKI_UPDATE_REPO")
        .ok()
        .filter(|r| r.contains('/'))
        .or_else(|| Some(REPO.to_string()).filter(|r| r.contains('/')))
        .unwrap_or_else(|| "klokwark/toki".to_string())
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// latest.json key for this build, None where there are no updates (Linux dev builds).
pub fn platform_key() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("macos-universal")
    } else if cfg!(target_os = "windows") {
        Some("windows-x86_64")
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
    pub fn is_pre(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if self.is_pre() {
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
    /// SemVer precedence: 1.0.0-alpha < 1.0.0-alpha.1 < 1.0.0-beta < 1.0.0-rc.1 < 1.0.0.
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

// ---------------------------------------------------------------- latest.json

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// base64 ed25519 signature of the asset's bytes.
    pub signature: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub platforms: std::collections::HashMap<String, Asset>,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    pub notes: String,
    pub asset: Asset,
    /// Release page (for "open in browser" fallbacks).
    pub page: String,
}

pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let m: Manifest = serde_json::from_str(text).map_err(|e| format!("latest.json: {e}"))?;
    if Version::parse(&m.version).is_none() {
        return Err(format!("latest.json: bad version {:?}", m.version));
    }
    Ok(m)
}

/// The update this build should offer from `m`, if any.
pub fn pick(m: &Manifest, current: &Version, platform: &str, beta: bool, skip: Option<&str>) -> Option<Release> {
    let v = Version::parse(&m.version)?;
    if v <= *current || (v.is_pre() && !beta) || skip == Some(v.to_string().as_str()) {
        return None;
    }
    let asset = m.platforms.get(platform)?.clone();
    if asset.url.is_empty() || asset.sha256.len() != 64 || asset.signature.is_empty() || asset.size == 0 {
        return None;
    }
    Some(Release { page: format!("https://github.com/{}/releases/tag/v{}", repo(), v), version: v, notes: m.notes.clone(), asset })
}

// ---------------------------------------------------------------- verification

fn public_key() -> Option<ed25519_dalek::VerifyingKey> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY.trim()).ok()?;
    let arr: [u8; 32] = bytes.try_into().ok()?;
    ed25519_dalek::VerifyingKey::from_bytes(&arr).ok()
}

/// This build can verify updates (a real public key was compiled in).
pub fn enabled() -> bool {
    platform_key().is_some() && public_key().is_some()
}

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Size, SHA-256 and ed25519 signature of a downloaded asset. Any mismatch is an error.
pub fn verify(data: &[u8], asset: &Asset, key: &ed25519_dalek::VerifyingKey) -> Result<(), String> {
    use base64::Engine;
    if data.len() as u64 != asset.size {
        return Err(format!("size mismatch ({} bytes, expected {})", data.len(), asset.size));
    }
    if sha256_hex(data) != asset.sha256.to_lowercase() {
        return Err("checksum mismatch".into());
    }
    let sig = base64::engine::general_purpose::STANDARD.decode(asset.signature.trim()).map_err(|_| "bad signature encoding".to_string())?;
    let sig = ed25519_dalek::Signature::from_slice(&sig).map_err(|_| "bad signature".to_string())?;
    key.verify_strict(data, &sig).map_err(|_| "signature check failed".to_string())
}

// ---------------------------------------------------------------- network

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

fn get_text(url: &str) -> Result<String, String> {
    let mut r = agent(Some(20)).get(url).header("Accept", "application/json, application/vnd.github+json").call().map_err(|e| e.to_string())?;
    if r.status().as_u16() != 200 {
        return Err(format!("HTTP {}", r.status().as_u16()));
    }
    r.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// URL of latest.json of the newest release, pre-releases included (beta channel).
fn beta_manifest_url() -> Result<String, String> {
    let text = get_text(&format!("https://api.github.com/repos/{}/releases?per_page=20", repo()))?;
    let list: Vec<GhRelease> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    list.into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let v = Version::parse(&r.tag_name)?;
            let a = r.assets.into_iter().find(|a| a.name == "latest.json")?;
            Some((v, a.browser_download_url))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|x| x.1)
        .ok_or_else(|| "no releases".to_string())
}

/// Look for an update (worker thread). Ok(None) = up to date.
pub fn check(beta: bool, skip: Option<String>) -> Result<Option<Release>, String> {
    let Some(platform) = platform_key() else { return Ok(None) };
    let url = match std::env::var("TOKI_UPDATE_MANIFEST") {
        Ok(u) => u,
        Err(_) if beta => beta_manifest_url()?,
        Err(_) => format!("https://github.com/{}/releases/latest/download/latest.json", repo()),
    };
    let m = parse_manifest(&get_text(&url)?)?;
    let cur = Version::parse(current_version()).unwrap_or(Version { major: 0, minor: 0, patch: 0, pre: String::new() });
    Ok(pick(&m, &cur, platform, beta, skip.as_deref()))
}

/// Download + verify (worker thread). Returns the verified file.
pub fn download(r: &Release, done: Arc<AtomicU64>) -> Result<PathBuf, String> {
    use std::io::Read;
    let key = public_key().ok_or("this build has no update key")?;
    let name = r.asset.url.rsplit('/').next().filter(|n| !n.is_empty() && !n.contains("..")).unwrap_or("update.bin");
    let dir = std::env::temp_dir().join(format!("toki-update-{}", r.version));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut resp = agent(None).get(&r.asset.url).call().map_err(|e| format!("download failed: {e}"))?;
    if resp.status().as_u16() != 200 {
        return Err(format!("download failed: HTTP {}", resp.status().as_u16()));
    }
    let mut data = Vec::with_capacity(r.asset.size as usize);
    let mut reader = resp.body_mut().as_reader();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("download failed: {e}"))?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        done.store(data.len() as u64, Ordering::Relaxed);
        if data.len() as u64 > r.asset.size + 1024 {
            return Err("download is larger than announced".into());
        }
    }
    if let Err(e) = verify(&data, &r.asset, &key) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("rejected the download: {e}"));
    }
    let path = dir.join(name);
    std::fs::write(&path, &data).map_err(|e| e.to_string())?;
    Ok(path)
}

/// QA (`TOKI_FAKE_UPDATE=1 toki --shot title ...`): pretend an update is on offer.
pub fn qa_fake() -> Option<State> {
    std::env::var("TOKI_FAKE_UPDATE").ok()?;
    let asset = Asset { url: "https://example.invalid/Toki.dmg".into(), size: 1, sha256: "0".repeat(64), signature: "x".into() };
    Some(State::Available(Release { version: Version::parse("0.2.0").unwrap(), notes: "- Friends, leaderboards and player maps\n- Faster loading".into(), asset, page: String::new() }))
}

pub enum Installed {
    /// Quit now: the new version starts by itself.
    Restarting,
    /// Can't replace this copy (read-only folder, translocated app ...): open this page.
    OpenPage(String),
}

/// The running Toki.app (macOS), if we are inside one.
#[allow(dead_code)]
fn running_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let b = exe.parent()?.parent()?.parent()?.to_path_buf();
    let is_app = b.extension().map(|e| e == "app").unwrap_or(false);
    is_app.then_some(b)
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".toki-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"x").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// Install the verified file (main thread, from a menu; the caller quits on Restarting).
pub fn install(file: &Path, r: &Release) -> Result<Installed, String> {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let Some(bundle) = running_bundle() else { return Ok(Installed::OpenPage(r.page.clone())) };
        let parent = bundle.parent().ok_or("no parent folder")?.to_path_buf();
        if !writable(&parent) || bundle.to_string_lossy().contains("/AppTranslocation/") {
            return Ok(Installed::OpenPage(r.page.clone()));
        }
        let stage = parent.join(format!(".toki-update-{}", r.version));
        let _ = std::fs::remove_dir_all(&stage);
        std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
        // Mount the DMG read-only, copy Toki.app out, unmount.
        let mnt = stage.join("mnt");
        let attached = Command::new("hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&mnt).arg(file).status().map(|s| s.success()).unwrap_or(false);
        let new_app = stage.join("Toki.app");
        let copied = attached && Command::new("ditto").arg(mnt.join("Toki.app")).arg(&new_app).status().map(|s| s.success()).unwrap_or(false);
        if attached {
            let _ = Command::new("hdiutil").args(["detach", "-quiet", "-force"]).arg(&mnt).status();
        }
        if !copied || !new_app.is_dir() {
            let _ = std::fs::remove_dir_all(&stage);
            return Err("the update disk image is broken".into());
        }
        let signed = Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&new_app).status().map(|s| s.success()).unwrap_or(false);
        if !signed {
            let _ = std::fs::remove_dir_all(&stage);
            return Err("the new app's code signature is invalid".into());
        }
        let old = old_bundle_path(&bundle);
        let _ = std::fs::remove_dir_all(&old);
        std::fs::rename(&bundle, &old).map_err(|e| format!("couldn't move the old app: {e}"))?;
        if let Err(e) = std::fs::rename(&new_app, &bundle) {
            let _ = std::fs::rename(&old, &bundle);
            let _ = std::fs::remove_dir_all(&stage);
            return Err(format!("couldn't move the new app: {e}"));
        }
        let _ = std::fs::remove_dir_all(&stage);
        let _ = std::fs::remove_file(file);
        Command::new("open").arg("-n").arg(&bundle).spawn().map_err(|e| e.to_string())?;
        Ok(Installed::Restarting)
    }
    #[cfg(target_os = "windows")]
    {
        // A running .exe can't be overwritten but can be renamed: swap, start the new one, quit.
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = exe.parent().ok_or("no folder")?.to_path_buf();
        if !writable(&dir) {
            return Ok(Installed::OpenPage(r.page.clone()));
        }
        let old = exe.with_extension("exe.old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).map_err(|e| format!("couldn't move the old game: {e}"))?;
        if let Err(e) = std::fs::copy(file, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(format!("couldn't write the new game: {e}"));
        }
        let _ = std::fs::remove_file(file);
        std::process::Command::new(&exe).current_dir(&dir).spawn().map_err(|e| format!("couldn't start the new version: {e}"))?;
        Ok(Installed::Restarting)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (file, writable as fn(&Path) -> bool);
        Ok(Installed::OpenPage(r.page.clone()))
    }
}

#[allow(dead_code)]
fn old_bundle_path(bundle: &Path) -> PathBuf {
    let name = bundle.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Toki.app".into());
    bundle.with_file_name(format!("{name}.old"))
}

/// Delete the previous bundle left by an update (macOS; background thread).
pub fn cleanup_old() {
    #[cfg(target_os = "macos")]
    std::thread::spawn(|| {
        if let Some(b) = running_bundle() {
            let old = old_bundle_path(&b);
            if old.exists() {
                let _ = std::fs::remove_dir_all(old);
            }
        }
    });
    #[cfg(target_os = "windows")]
    std::thread::spawn(|| {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::remove_file(exe.with_extension("exe.old"));
        }
    });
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
}

impl Updater {
    pub fn new() -> Updater {
        Updater { state: State::Idle, check_job: None, dl_job: None, done: Arc::new(AtomicU64::new(0)), last_check: None, manual: false, later: false }
    }

    pub fn busy(&self) -> bool {
        self.check_job.is_some() || self.dl_job.is_some()
    }

    pub fn check_now(&mut self, s: &crate::settings::Settings, manual: bool, now: f64) {
        if self.busy() || !enabled() {
            if manual && !enabled() {
                self.state = State::Failed("this build can't update itself (no update key)".into());
            }
            return;
        }
        self.manual = manual;
        self.last_check = Some(now);
        if manual {
            self.state = State::Checking;
        }
        let (beta, skip) = (s.update_beta, if manual { None } else { s.update_skip.clone() });
        self.check_job = Some(spawn(move || check(beta, skip)));
    }

    /// Per frame. `menu`: the player is on a menu (automatic checks only happen there).
    pub fn poll(&mut self, s: &crate::settings::Settings, now: f64, menu: bool) {
        if let Some(r) = poll(&mut self.check_job) {
            match r {
                Ok(Some(rel)) => {
                    eprintln!("[update] v{} available", rel.version);
                    self.later = false;
                    self.state = State::Available(rel);
                }
                Ok(None) => self.state = State::UpToDate,
                Err(e) => {
                    eprintln!("[update] check failed: {e}");
                    self.state = if self.manual { State::Failed(format!("couldn't check: {e}")) } else { State::Idle };
                }
            }
        }
        if let Some(r) = poll(&mut self.dl_job) {
            let rel = match std::mem::replace(&mut self.state, State::Idle) {
                State::Downloading(rel) => rel,
                other => {
                    self.state = other;
                    return;
                }
            };
            self.state = match r {
                Ok(p) => State::Ready(rel, p),
                Err(e) => {
                    eprintln!("[update] {e}");
                    State::Failed(e)
                }
            };
        }
        let due = match self.last_check {
            None => true,
            Some(t) => now - t > CHECK_EVERY,
        };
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

    /// The release on offer (banner).
    pub fn offered(&self) -> Option<&Release> {
        match &self.state {
            State::Available(r) | State::Downloading(r) | State::Ready(r, _) => Some(r),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use ed25519_dalek::{Signer, SigningKey};

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn semver_order() {
        assert!(v("0.1.1") > v("0.1.0"));
        assert!(v("v0.2.0") > v("0.1.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.10.0") > v("0.9.0"));
        assert!(v("0.2.0") > v("0.2.0-beta.1"));
        assert!(v("0.2.0-beta.2") > v("0.2.0-beta.1"));
        assert!(v("0.2.0-beta.10") > v("0.2.0-beta.2"));
        assert!(v("0.2.0-rc.1") > v("0.2.0-beta.9"));
        assert!(v("0.2.0-beta") < v("0.2.0-beta.1"));
        assert!(v("0.2.0-alpha.beta") > v("0.2.0-alpha.1"));
        assert_eq!(v("1.2.3+build.5"), v("1.2.3"));
        assert_eq!(v("1.2").to_string(), "1.2.0");
        assert_eq!(v("0.2.0-beta.1").to_string(), "0.2.0-beta.1");
        assert!(Version::parse("x.y.z").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
        assert!(Version::parse(current_version()).is_some());
    }

    fn manifest(ver: &str) -> String {
        format!(
            r#"{{"version":"{ver}","notes":"Faster loading.","pub_date":"2026-11-20T10:00:00Z","platforms":{{
            "macos-universal":{{"url":"https://github.com/klokwark/toki/releases/download/v{ver}/Toki.dmg","size":10,"sha256":"{}","signature":"c2ln"}},
            "windows-x86_64":{{"url":"https://example.com/Toki.exe","size":20,"sha256":"{}","signature":"c2ln"}}}}}}"#,
            "a".repeat(64),
            "b".repeat(64)
        )
    }

    #[test]
    fn latest_json_and_pick() {
        let m = parse_manifest(&manifest("0.1.1")).unwrap();
        assert_eq!(m.notes, "Faster loading.");
        assert_eq!(m.platforms["windows-x86_64"].size, 20);
        let cur = v("0.1.0");
        let r = pick(&m, &cur, "macos-universal", false, None).unwrap();
        assert_eq!(r.version, v("0.1.1"));
        assert!(r.asset.url.ends_with("Toki.dmg"));
        assert!(pick(&m, &v("0.1.1"), "macos-universal", false, None).is_none(), "same version");
        assert!(pick(&m, &v("0.2.0"), "macos-universal", false, None).is_none(), "older");
        assert!(pick(&m, &cur, "linux", false, None).is_none(), "no asset for platform");
        assert!(pick(&m, &cur, "macos-universal", false, Some("0.1.1")).is_none(), "skipped");
        let beta = parse_manifest(&manifest("0.2.0-beta.1")).unwrap();
        assert!(pick(&beta, &cur, "windows-x86_64", false, None).is_none(), "betas need opt-in");
        assert!(pick(&beta, &cur, "windows-x86_64", true, None).is_some());
        assert!(parse_manifest(r#"{"version":"nope","platforms":{}}"#).is_err());
        assert!(parse_manifest("<html>").is_err());
    }

    /// Interop with scripts/update_signing.py (run by hand):
    /// TOKI_TEST_LATEST=latest.json TOKI_TEST_PUB=<base64> TOKI_TEST_FILE=<asset> cargo test python_signed -- --ignored
    #[test]
    #[ignore]
    fn python_signed_manifest_verifies() {
        let m = parse_manifest(&std::fs::read_to_string(std::env::var("TOKI_TEST_LATEST").unwrap()).unwrap()).unwrap();
        let pk: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(std::env::var("TOKI_TEST_PUB").unwrap().trim()).unwrap().try_into().unwrap();
        let key = ed25519_dalek::VerifyingKey::from_bytes(&pk).unwrap();
        let data = std::fs::read(std::env::var("TOKI_TEST_FILE").unwrap()).unwrap();
        let asset = &m.platforms["macos-universal"];
        assert_eq!(verify(&data, asset, &key), Ok(()));
        let mut bad = data.clone();
        bad[0] ^= 0xff;
        assert!(verify(&bad, asset, &key).is_err());
    }

    #[test]
    fn signature_verification_rejects_tampering() {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let key = sk.verifying_key();
        let data = b"Toki.dmg bytes".to_vec();
        let sig = base64::engine::general_purpose::STANDARD.encode(sk.sign(&data).to_bytes());
        let asset = Asset { url: "x".into(), size: data.len() as u64, sha256: sha256_hex(&data), signature: sig.clone() };
        assert_eq!(verify(&data, &asset, &key), Ok(()));
        // One flipped byte (same size): checksum fails.
        let mut bad = data.clone();
        bad[3] ^= 1;
        assert!(verify(&bad, &asset, &key).unwrap_err().contains("checksum"));
        // Tampered file with a matching checksum but no valid signature.
        let forged = Asset { sha256: sha256_hex(&bad), ..asset.clone() };
        assert!(verify(&bad, &forged, &key).unwrap_err().contains("signature"));
        // Signed by another key.
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let foreign = Asset { signature: base64::engine::general_purpose::STANDARD.encode(other.sign(&data).to_bytes()), ..asset.clone() };
        assert!(verify(&data, &foreign, &key).unwrap_err().contains("signature"));
        // Truncated / padded downloads.
        assert!(verify(&data[1..], &asset, &key).unwrap_err().contains("size"));
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
