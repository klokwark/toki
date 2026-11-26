//! The Song Builder explorer's model: places (the library, its smart folders, genres), what
//! the explorer knows about each song, search, sorting and the Modified column. No drawing.

use std::cmp::Ordering;

use crate::scenes::studio::icons::Icon;
use crate::song::SongEntry;

/// A folder in the explorer's tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Every song the Song Builder can open.
    Library,
    /// Toki's own songs (shipped with the game or in tokigame.com's catalog).
    Studio,
    /// Audio the player imported.
    Mine,
    /// Maps downloaded from tokigame.com's PLAYER MAPS.
    Player,
    /// Sealed level packages (`.toki`): listed, read-only.
    Packages,
    /// Songs with at least one hand-made chart.
    HandMade,
    /// Songs whose charts are all still auto-generated.
    Auto,
    /// The genre folders.
    Genres,
    /// One genre ("" = songs without one).
    Genre(String),
}

impl Place {
    /// The name in the player's language (a genre folder is the genre itself).
    pub fn name(&self) -> String {
        match self {
            Place::Library => t!("editor.place.library").into(),
            Place::Studio => t!("editor.place.studio").into(),
            Place::Mine => t!("editor.place.mine").into(),
            Place::Player => t!("editor.place.player").into(),
            Place::Packages => t!("editor.place.packages").into(),
            Place::HandMade => t!("editor.place.hand").into(),
            Place::Auto => t!("editor.place.auto").into(),
            Place::Genres => t!("editor.place.genres").into(),
            Place::Genre(g) if g.is_empty() => t!("editor.place.no_genre").into(),
            Place::Genre(g) => g.clone(),
        }
    }

    pub fn icon(&self) -> Icon {
        match self {
            Place::Library => Icon::Layers,
            Place::Studio => Icon::Star,
            Place::Mine => Icon::Wave,
            Place::Player => Icon::Ball,
            Place::Packages => Icon::Lock,
            Place::HandMade => Icon::Pen,
            Place::Auto => Icon::Wand,
            Place::Genres | Place::Genre(_) => Icon::Folder,
        }
    }

    /// One level up (Alt+↑), None at the top.
    pub fn parent(&self) -> Option<Place> {
        match self {
            Place::Library => None,
            Place::Genre(_) => Some(Place::Genres),
            _ => Some(Place::Library),
        }
    }

    /// The breadcrumb, from the library down to this place.
    pub fn trail(&self) -> Vec<Place> {
        let mut t = vec![self.clone()];
        while let Some(p) = t.last().and_then(|p| p.parent()) {
            t.push(p);
        }
        t.reverse();
        t
    }

    /// Whether this place lists folders (genres) instead of songs.
    pub fn has_folders(&self) -> bool {
        *self == Place::Genres
    }

    /// QA name (`TOKI_SHOT_PLACE`): library, studio, mine, player, packages, hand, auto,
    /// genres, genre:<name>.
    pub fn parse(s: &str) -> Option<Place> {
        Some(match s {
            "library" => Place::Library,
            "studio" => Place::Studio,
            "mine" => Place::Mine,
            "player" => Place::Player,
            "packages" => Place::Packages,
            "hand" => Place::HandMade,
            "auto" => Place::Auto,
            "genres" => Place::Genres,
            _ => Place::Genre(s.strip_prefix("genre:")?.to_string()),
        })
    }
}

/// Where a song comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Studio,
    Mine,
    Player,
    Package,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Origin::Studio => t!("editor.origin.studio"),
            Origin::Mine => t!("editor.origin.mine"),
            Origin::Player => t!("editor.origin.player"),
            Origin::Package => t!("editor.origin.package"),
        }
    }
}

/// A chart's state, per difficulty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Chart {
    None,
    Auto,
    Hand,
}

/// What the explorer knows about one song of the library (rebuilt when the library changes).
#[derive(Clone, Debug)]
pub struct Facts {
    /// Index into `ctx.lib.songs`.
    pub lib: usize,
    pub id: String,
    pub origin: Origin,
    /// EASY..EXPERT.
    pub charts: [Chart; 4],
    pub genre: String,
    pub bpm: f64,
    pub length: f64,
    /// Newest file in the song's folder (unix seconds).
    pub modified: u64,
    /// It has a background video / it was published to tokigame.com from here.
    pub video: bool,
    pub published: bool,
    title: String,
    artist: String,
    /// Lower-case title, artist, genre and moods (search).
    hay: String,
}

impl Facts {
    /// Reads the song's folder (dates, video, publish id): built once per library change.
    pub fn new(lib: usize, e: &SongEntry, origin: Origin) -> Facts {
        let mut charts = [Chart::None; 4];
        for (d, c) in charts.iter_mut().enumerate() {
            *c = match (&e.charts[d], &e.authors[d]) {
                (_, Some(_)) => Chart::Hand,
                (Some(_), None) => Chart::Auto,
                (None, None) => Chart::None,
            };
        }
        let m = &e.meta;
        Facts {
            lib,
            id: e.id.clone(),
            origin,
            charts,
            genre: m.genre.trim().to_string(),
            bpm: m.bpm,
            length: m.duration,
            modified: modified(e),
            video: !e.protected() && crate::video::find_in(&e.dir).is_some(),
            published: !e.protected() && crate::online::publish::saved_id(&e.dir).is_some(),
            title: m.title.to_lowercase(),
            artist: m.artist.to_lowercase(),
            // Moods match in English and in the player's language.
            hay: format!("{} {} {} {} {} {}", m.title, m.artist, m.genre, m.moods.join(" "), m.moods.iter().map(|x| super::mood_name(x)).collect::<Vec<_>>().join(" "), e.id).to_lowercase(),
        }
    }

    pub fn hand(&self) -> usize {
        self.charts.iter().filter(|c| **c == Chart::Hand).count()
    }

    pub fn auto(&self) -> usize {
        self.charts.iter().filter(|c| **c == Chart::Auto).count()
    }

    pub fn in_place(&self, p: &Place) -> bool {
        let open = self.origin != Origin::Package;
        match p {
            Place::Library => open,
            Place::Studio => self.origin == Origin::Studio,
            Place::Mine => self.origin == Origin::Mine,
            Place::Player => self.origin == Origin::Player,
            Place::Packages => self.origin == Origin::Package,
            Place::HandMade => open && self.hand() > 0,
            Place::Auto => open && self.hand() == 0,
            Place::Genres => false,
            Place::Genre(g) => open && self.genre.to_lowercase() == g.to_lowercase(),
        }
    }

    /// Every word of the query is in the title, artist, genre, moods or folder name.
    pub fn matches(&self, query: &str) -> bool {
        query.to_lowercase().split_whitespace().all(|w| self.hay.contains(w))
    }
}

/// The genre folders: (genre, songs), A–Z, songs without a genre ("") last. Spelling of the
/// first song wins when the same genre is typed differently ("drumstep" / "Drumstep").
pub fn genres(facts: &[Facts]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for f in facts.iter().filter(|f| f.origin != Origin::Package) {
        match out.iter_mut().find(|(g, _)| g.to_lowercase() == f.genre.to_lowercase()) {
            Some((_, n)) => *n += 1,
            None => out.push((f.genre.clone(), 1)),
        }
    }
    out.sort_by(|a, b| a.0.is_empty().cmp(&b.0.is_empty()).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    out
}

/// A column of the details view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    Name,
    Artist,
    Bpm,
    Length,
    Charts,
    Modified,
}

impl Col {
    pub const ALL: [Col; 6] = [Col::Name, Col::Artist, Col::Bpm, Col::Length, Col::Charts, Col::Modified];

    pub fn label(self) -> &'static str {
        match self {
            Col::Name => t!("editor.col.name"),
            Col::Artist => t!("editor.col.artist"),
            Col::Bpm => "BPM",
            Col::Length => t!("editor.col.length"),
            Col::Charts => t!("editor.col.charts"),
            Col::Modified => t!("editor.col.modified"),
        }
    }

    /// Numbers and dates start with the biggest / newest first.
    pub fn starts_desc(self) -> bool {
        matches!(self, Col::Charts | Col::Modified)
    }
}

/// Sorts by `col` (ties by name, then artist).
pub fn sort(items: &mut [&Facts], col: Col, desc: bool) {
    let by_name = |a: &Facts, b: &Facts| a.title.cmp(&b.title).then_with(|| a.artist.cmp(&b.artist));
    items.sort_by(|a, b| {
        let o = match col {
            Col::Name => Ordering::Equal,
            Col::Artist => a.artist.cmp(&b.artist),
            Col::Bpm => a.bpm.total_cmp(&b.bpm),
            Col::Length => a.length.total_cmp(&b.length),
            Col::Charts => (a.hand(), a.auto()).cmp(&(b.hand(), b.auto())),
            Col::Modified => a.modified.cmp(&b.modified),
        };
        let o = o.then_with(|| by_name(a, b));
        if desc {
            o.reverse()
        } else {
            o
        }
    });
}

/// "Today, 14:02", "Yesterday, 09:15", "12 Nov, 18:40" this year, "3 Mar 2025" before.
pub fn modified_label(secs: u64, now: u64) -> String {
    if secs == 0 {
        return "—".into();
    }
    let months = [
        t!("editor.date.m1"),
        t!("editor.date.m2"),
        t!("editor.date.m3"),
        t!("editor.date.m4"),
        t!("editor.date.m5"),
        t!("editor.date.m6"),
        t!("editor.date.m7"),
        t!("editor.date.m8"),
        t!("editor.date.m9"),
        t!("editor.date.m10"),
        t!("editor.date.m11"),
        t!("editor.date.m12"),
    ];
    let s = crate::share::local_stamp(secs as i64);
    let n = crate::share::local_stamp(now as i64);
    let y = crate::share::local_stamp(now as i64 - 86400);
    let day = |a: &crate::share::Stamp| (a.y, a.mo, a.d);
    let month = months[(s.mo.clamp(1, 12) - 1) as usize];
    let time = format!("{:02}:{:02}", s.h, s.mi);
    if day(&s) == day(&n) {
        t!("editor.date.today", time = time)
    } else if day(&s) == day(&y) {
        t!("editor.date.yesterday", time = time)
    } else if s.y == n.y {
        t!("editor.date.this_year", d = s.d, month = month, time = time)
    } else {
        t!("editor.date.older", d = s.d, month = month, y = s.y)
    }
}

/// Newest modification time of the files in a song's folder (charts, song.json, lyrics,
/// video…); a package's own file date (or when the song arrived, if neither is known).
pub fn modified(e: &SongEntry) -> u64 {
    if e.protected() {
        return e.added;
    }
    let secs = |m: std::fs::Metadata| m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let newest = std::fs::read_dir(&e.dir).map(|rd| rd.filter_map(|f| f.ok()?.metadata().ok()).filter(|m| m.is_file()).map(secs).max().unwrap_or(0)).unwrap_or(0);
    if newest == 0 {
        e.added
    } else {
        newest
    }
}

/// "3:07"
pub fn length_label(secs: f64) -> String {
    if secs <= 0.0 {
        return "—".into();
    }
    let s = secs.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(title: &str, origin: Origin, charts: [Chart; 4], genre: &str) -> Facts {
        Facts {
            lib: 0,
            id: title.to_lowercase(),
            origin,
            charts,
            genre: genre.into(),
            bpm: 120.0,
            length: 180.0,
            modified: 0,
            video: false,
            published: false,
            title: title.to_lowercase(),
            artist: String::new(),
            hay: format!("{title} {genre}").to_lowercase(),
        }
    }

    const AUTO: [Chart; 4] = [Chart::Auto; 4];
    const ONE_HAND: [Chart; 4] = [Chart::Auto, Chart::Hand, Chart::Auto, Chart::None];

    #[test]
    fn places_hold_the_right_songs() {
        let a = facts("A", Origin::Studio, ONE_HAND, "Drumstep");
        let b = facts("B", Origin::Mine, AUTO, "");
        let c = facts("C", Origin::Package, ONE_HAND, "Drumstep");
        assert!(a.in_place(&Place::Library) && b.in_place(&Place::Library) && !c.in_place(&Place::Library));
        assert!(a.in_place(&Place::HandMade) && !b.in_place(&Place::HandMade) && !c.in_place(&Place::HandMade));
        assert!(!a.in_place(&Place::Auto) && b.in_place(&Place::Auto));
        assert!(c.in_place(&Place::Packages) && !a.in_place(&Place::Packages));
        assert!(a.in_place(&Place::Genre("drumstep".into())) && !c.in_place(&Place::Genre("Drumstep".into())));
        assert!(b.in_place(&Place::Genre(String::new())));
        assert!(!a.in_place(&Place::Genres));
    }

    #[test]
    fn genre_folders_merge_spellings_and_put_untagged_last() {
        let list = [facts("A", Origin::Studio, AUTO, ""), facts("B", Origin::Mine, AUTO, "drumstep"), facts("C", Origin::Mine, AUTO, "Drumstep"), facts("D", Origin::Mine, AUTO, "Ambient")];
        assert_eq!(genres(&list), vec![("Ambient".to_string(), 1), ("drumstep".to_string(), 2), (String::new(), 1)]);
    }

    #[test]
    fn breadcrumbs_and_parents() {
        let g = Place::Genre("Jersey Club".into());
        assert_eq!(g.trail(), vec![Place::Library, Place::Genres, g.clone()]);
        assert_eq!(Place::Studio.trail(), vec![Place::Library, Place::Studio]);
        assert_eq!(Place::Library.parent(), None);
        assert_eq!(Place::parse("genre:Jersey Club"), Some(g));
        assert_eq!(Place::parse("nope"), None);
    }

    #[test]
    fn search_needs_every_word() {
        let a = facts("Sky High", Origin::Studio, AUTO, "Electro House");
        assert!(a.matches("sky"));
        assert!(a.matches("HIGH electro"));
        assert!(!a.matches("sky dubstep"));
        assert!(a.matches("  "));
    }

    #[test]
    fn sorting_by_column_and_direction() {
        let mut a = facts("Alpha", Origin::Mine, AUTO, "");
        let mut b = facts("Bravo", Origin::Mine, ONE_HAND, "");
        a.bpm = 170.0;
        b.bpm = 90.0;
        let mut v = vec![&b, &a];
        sort(&mut v, Col::Name, false);
        assert_eq!(v[0].id, "alpha");
        sort(&mut v, Col::Bpm, false);
        assert_eq!(v[0].id, "bravo");
        sort(&mut v, Col::Charts, true);
        assert_eq!(v[0].id, "bravo");
    }

    #[test]
    fn lengths() {
        assert_eq!(length_label(187.4), "3:07");
        assert_eq!(length_label(0.0), "—");
    }
}
