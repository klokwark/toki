//! `euphonia://` links: the website's "Play in Euphonia" buttons (docs/WEBSITE_KIT.md).
//!
//! The scheme is registered with the OS (macOS: CFBundleURLTypes in scripts/bundle_macos.sh;
//! Windows: HKCU\Software\Classes\euphonia, winassoc.rs). A click starts the game, or, with the
//! game already running, hands the link to it (macOS: AppKit's `application:openURLs:`,
//! macos_open.rs; Windows: a second copy starts with the link and passes it on, instance.rs),
//! and the running game comes to the front. Links wait here until the game takes them.
//!
//! Shapes: `euphonia://song/<slug>`, `euphonia://playlist/<id>`, `euphonia://user/<username>`.
//! For now the game only comes to the front; opening the song / playlist / profile follows with
//! the new API.

use std::sync::Mutex;

pub const SCHEME: &str = "euphonia";

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Where a link points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Song(String),
    Playlist(String),
    User(String),
    /// `euphonia://` alone, or a shape this version doesn't know.
    Open,
}

/// `euphonia://…` (any letter case in the scheme).
pub fn is_link(s: &str) -> bool {
    let p = format!("{SCHEME}://");
    s.len() >= p.len() && s.is_char_boundary(p.len()) && s[..p.len()].eq_ignore_ascii_case(&p)
}

pub fn parse(s: &str) -> Option<Link> {
    if !is_link(s) {
        return None;
    }
    let rest = &s[SCHEME.len() + 3..];
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let (kind, id) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    // Ids are slugs, uuids and usernames: keep it to what those can contain.
    let ok = id.len() <= 128 && id.starts_with(|c: char| c.is_ascii_alphanumeric()) && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    Some(match (kind.to_ascii_lowercase().as_str(), ok) {
        ("song", true) => Link::Song(id.to_string()),
        ("playlist", true) => Link::Playlist(id.to_string()),
        ("user", true) => Link::User(id.to_string()),
        _ => Link::Open,
    })
}

pub fn queue(s: &str) {
    if let Some(l) = parse(s) {
        elog!("[links] {l:?}");
        PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(s.to_string());
    }
}

/// Links that arrived since the last call.
#[allow(dead_code)] // read by the menus once they open songs / playlists / profiles
pub fn take() -> Vec<Link> {
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner())).iter().filter_map(|s| parse(s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_website_links() {
        assert_eq!(parse("euphonia://song/nasko-definite"), Some(Link::Song("nasko-definite".into())));
        assert_eq!(parse("EUPHONIA://Song/nasko-definite/?ref=site#top"), Some(Link::Song("nasko-definite".into())));
        assert_eq!(parse("euphonia://playlist/6f1c2a"), Some(Link::Playlist("6f1c2a".into())));
        assert_eq!(parse("euphonia://user/vexa"), Some(Link::User("vexa".into())));
        assert_eq!(parse("euphonia://"), Some(Link::Open));
        assert_eq!(parse("euphonia://song/../../etc"), Some(Link::Open));
        assert_eq!(parse("euphonia://song/a b"), Some(Link::Open));
        assert_eq!(parse("toki://song/x"), None);
        assert_eq!(parse("/Users/x/level.toki"), None);
        assert!(!is_link("euphoni"));
    }
}
