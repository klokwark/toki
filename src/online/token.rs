//! Where the session token lives: the macOS Keychain / Windows Credential Manager
//! (service "com.klokwark.toki", account "session"), or — if that store fails — a file in
//! the app's config dir readable only by the user (0600). The password is never stored.
//!
//! These calls can block (the Keychain may show an access prompt), so only call them from
//! worker threads.

use std::path::PathBuf;
use std::sync::Mutex;

use super::api::Token;

#[cfg(any(target_os = "macos", target_os = "windows"))]
const SERVICE: &str = "com.klokwark.toki";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const ACCOUNT: &str = "session";

/// Serializes save / delete, so a logout that is still deleting can't race a new login's save.
static STORE: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Fallback file: `<config dir>/Toki/session` (overridable with TOKI_TOKEN_FILE for tests).
fn file_path() -> PathBuf {
    if let Ok(p) = std::env::var("TOKI_TOKEN_FILE") {
        return PathBuf::from(p);
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Toki").join("session")
}

pub fn load() -> Option<Token> {
    let _g = lock();
    if let Some(t) = keychain::get() {
        return Some(t);
    }
    std::fs::read_to_string(file_path()).ok().and_then(|s| Token::new(&s))
}

/// Store the token; returns where it went (for the log — never the token itself).
pub fn save(t: &Token) -> Result<&'static str, String> {
    let _g = lock();
    match keychain::set(t) {
        Ok(()) => {
            // An older fallback file must not outlive the keychain entry.
            let _ = std::fs::remove_file(file_path());
            Ok("keychain")
        }
        Err(e) => {
            eprintln!("[account] keychain unavailable ({e}), using the config dir");
            write_private(&file_path(), t.secret()).map(|_| "file")
        }
    }
}

pub fn delete() {
    let _g = lock();
    keychain::delete();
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

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod keychain {
    use super::*;

    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| e.to_string())
    }

    pub fn get() -> Option<Token> {
        match entry().and_then(|e| e.get_password().map_err(|e| e.to_string())) {
            Ok(s) => Token::new(&s),
            Err(_) => None,
        }
    }

    pub fn set(t: &Token) -> Result<(), String> {
        let e = entry()?;
        e.set_password(t.secret()).map_err(|e| e.to_string())?;
        // Read it back: some setups accept the write but can't return it later.
        match e.get_password() {
            Ok(s) if s == t.secret() => Ok(()),
            Ok(_) => Err("read-back mismatch".into()),
            Err(err) => Err(err.to_string()),
        }
    }

    pub fn delete() {
        if let Ok(e) = entry() {
            let _ = e.delete_credential();
        }
    }
}

/// Linux (dev builds only): no keyring integration, always the 0600 file.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod keychain {
    use super::*;

    pub fn get() -> Option<Token> {
        None
    }
    pub fn set(_t: &Token) -> Result<(), String> {
        Err("no keychain on this platform".into())
    }
    pub fn delete() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn private_file_is_0600_and_replaced() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("toki-token-test-{}", std::process::id()));
        let p = dir.join("session");
        write_private(&p, "first").unwrap();
        write_private(&p, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "second");
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
