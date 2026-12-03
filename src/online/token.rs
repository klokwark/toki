//! Where the session token lives: a file in the app's config dir readable only by the user
//! (0600; the per-user AppData folder on Windows). Not the macOS Keychain any more: its access
//! prompt kept coming back after every update. The password is never stored.

use std::path::PathBuf;
use std::sync::Mutex;

use super::api::Token;

/// Serializes save / delete, so a logout that is still deleting can't race a new login's save.
static STORE: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `<config dir>/Euphonia/session` (overridable with TOKI_TOKEN_FILE for tests; the first start
/// after the rename moves `<config dir>/Toki` there).
fn file_path() -> PathBuf {
    if let Ok(p) = std::env::var("TOKI_TOKEN_FILE") {
        return PathBuf::from(p);
    }
    crate::song::app_dir(&dirs::config_dir().unwrap_or_else(|| PathBuf::from("."))).join("session")
}

pub fn load() -> Option<Token> {
    let _g = lock();
    std::fs::read_to_string(file_path()).ok().and_then(|s| Token::new(&s))
}

/// Store the token; returns where it went (for the log — never the token itself).
pub fn save(t: &Token) -> Result<&'static str, String> {
    let _g = lock();
    write_private(&file_path(), t.secret()).map(|_| "file")
}

pub fn delete() {
    let _g = lock();
    let _ = std::fs::remove_file(file_path());
}

/// Write `data` to `path` so that only the current user can read it (0600 on Unix; on Windows
/// the per-user AppData folder is already private).
fn write_private(path: &std::path::Path, data: &str) -> Result<(), String> {
    use std::io::Write;
    let dir = path.parent().ok_or("bad token path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp).map_err(|e| e.to_string())?;
    f.write_all(data.as_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    drop(f);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}
