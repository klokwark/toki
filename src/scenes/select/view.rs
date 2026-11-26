//! Song select list logic without any drawing: search (case- and accent-insensitive), genre /
//! mood filters with counts, and the sort orders.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::song::SongEntry;

/// Sort orders of the SORT chip. Level numbers are deliberately not shown anywhere in song
/// select (the owner's call; they came back in 0.3.2 and were removed again in 0.3.3), so
/// there is no LEVEL sort either.
/// What settings store (`select_sort_key`), so the list can change without shifting choices;
/// `sort_name` is what the chip says.
pub const SORT_KEYS: [&str; 6] = ["default", "az", "artist", "bpm", "length", "newest"];

/// The chip's name for sort `i` (index into SORT_KEYS).
pub fn sort_name(i: usize) -> &'static str {
    match i {
        0 => t!("menus.select.sort.default"),
        1 => t!("menus.select.sort.az"),
        2 => t!("menus.select.sort.artist"),
        3 => t!("menus.select.sort.bpm"),
        4 => t!("menus.select.sort.length"),
        _ => t!("menus.select.sort.newest"),
    }
}
pub const SORT_DEFAULT: usize = 0;
pub const SORT_NEWEST: usize = 5;

/// The sort to start with: the saved key, or the 0.3.2 index (which still had LEVEL at 4).
pub fn saved_sort(key: &str, old_index: usize) -> usize {
    if let Some(i) = SORT_KEYS.iter().position(|k| *k == key) {
        return i;
    }
    match old_index {
        1..=3 => old_index,
        5 => 4,
        6 => 5,
        _ => SORT_DEFAULT,
    }
}

/// Lowercase without accents: "Jéja" -> "jeja", "ÆON" -> "aeon".
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let r: &str = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ď' | 'đ' | 'ð' => "d",
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ĥ' | 'ħ' => "h",
            'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
            'ĵ' => "j",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
            'œ' => "oe",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
            'ß' => "ss",
            'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
            'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
            'ŵ' => "w",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push_str(r);
    }
    out
}

/// Every word of the query appears in title, artist, genre or moods.
pub fn matches(e: &SongEntry, q: &str) -> bool {
    let q = fold(q.trim());
    if q.is_empty() {
        return true;
    }
    let hay = fold(&format!("{} {} {} {}", e.meta.title, e.meta.artist, e.meta.genre, e.meta.moods.join(" ")));
    q.split_whitespace().all(|w| hay.contains(w))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    pub genre: Option<String>,
    /// A song must have all of them.
    pub moods: Vec<String>,
}

impl Filters {
    pub fn active(&self) -> bool {
        self.genre.is_some() || !self.moods.is_empty()
    }
    pub fn genre_ok(&self, e: &SongEntry) -> bool {
        self.genre.as_ref().map(|g| e.meta.genre.eq_ignore_ascii_case(g)).unwrap_or(true)
    }
    pub fn moods_ok(&self, e: &SongEntry) -> bool {
        self.moods.iter().all(|m| e.meta.moods.iter().any(|x| x.eq_ignore_ascii_case(m)))
    }
    pub fn ok(&self, e: &SongEntry) -> bool {
        self.genre_ok(e) && self.moods_ok(e)
    }
    /// "dark + House" for the empty state.
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = self.moods.iter().map(|m| m.to_lowercase()).collect();
        if let Some(g) = &self.genre {
            parts.push(g.clone());
        }
        parts.join(" + ")
    }
}

/// Genre options with counts: songs that pass the search and the mood filter.
pub fn genre_counts(songs: &[SongEntry], f: &Filters) -> Vec<(String, usize)> {
    count(songs.iter().filter(|e| f.moods_ok(e)).filter(|e| !e.meta.genre.trim().is_empty()).map(|e| vec![e.meta.genre.trim().to_string()]))
}

/// Mood options with counts: how many songs would remain with that mood added.
pub fn mood_counts(songs: &[SongEntry], f: &Filters) -> Vec<(String, usize)> {
    count(songs.iter().filter(|e| f.ok(e)).map(|e| e.meta.moods.clone()))
}

fn count(groups: impl Iterator<Item = Vec<String>>) -> Vec<(String, usize)> {
    let mut m: HashMap<String, (String, usize)> = HashMap::new();
    for g in groups {
        for t in g {
            let k = t.to_lowercase();
            m.entry(k).or_insert((t, 0)).1 += 1;
        }
    }
    let mut v: Vec<(String, usize)> = m.into_values().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    v
}

/// Sort in place. `rank`: position in the server order (Default); `newest`: unix seconds.
pub fn sort(items: &mut [SongEntry], key: usize, rank: &dyn Fn(&SongEntry) -> usize, newest: &dyn Fn(&SongEntry) -> u64) {
    let title = |e: &SongEntry| fold(&e.meta.title);
    let by_title = |a: &SongEntry, b: &SongEntry| title(a).cmp(&title(b));
    let f64cmp = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(Ordering::Equal);
    match key {
        1 => items.sort_by(by_title),
        2 => items.sort_by(|a, b| fold(&a.meta.artist).cmp(&fold(&b.meta.artist)).then_with(|| by_title(a, b))),
        3 => items.sort_by(|a, b| f64cmp(a.meta.bpm, b.meta.bpm).then_with(|| by_title(a, b))),
        4 => items.sort_by(|a, b| f64cmp(a.meta.duration, b.meta.duration).then_with(|| by_title(a, b))),
        5 => items.sort_by(|a, b| newest(b).cmp(&newest(a)).then_with(|| by_title(a, b))),
        _ => items.sort_by_key(|e| rank(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{ChartInfo, SongMeta};

    fn song(id: &str, title: &str, artist: &str, genre: &str, moods: &[&str], bpm: f64, len: f64, level: u8) -> SongEntry {
        SongEntry {
            id: id.into(),
            dir: std::path::PathBuf::from(id),
            meta: SongMeta {
                title: title.into(),
                artist: artist.into(),
                audio: String::new(),
                bpm,
                offset: 0.0,
                preview_start: 0.0,
                preview_length: 16.0,
                duration: len,
                hue: 0.0,
                credit: String::new(),
                source: String::new(),
                fingerprint: Vec::new(),
                mode: String::new(),
                genre: genre.into(),
                moods: moods.iter().map(|m| m.to_string()).collect(),
                rights_confirmed: false,
                loop_start: None,
                dev_only: false,
            },
            charts: [Some(ChartInfo { level, notes: 1, fingerprint: 0 }), None, None, None, None],
            authors: Default::default(),
            player: false,
            added: 0,
            pkg: None,
            locked: None,
        }
    }

    fn lib() -> Vec<SongEntry> {
        vec![
            song("a", "On & On", "Cartoon, Jéja", "Drum & Bass", &["Happy", "Hopeful"], 174.0, 208.0, 5),
            song("b", "Hellcat", "Desmeon", "Drumstep", &["Dark", "Angry"], 174.0, 226.0, 9),
            song("c", "So Good", "More Plastic", "House", &["Happy", "Laid Back"], 87.5, 172.0, 2),
            song("d", "Feel Good", "Syn Cole", "House", &["Happy", "Positive"], 124.0, 182.0, 3),
            song("e", "BANE", "Emin Nilsen", "Phonk", &["Dark", "Heavy"], 140.0, 121.0, 0),
        ]
    }

    #[test]
    fn search_is_case_and_accent_insensitive() {
        let l = lib();
        let hit = |q: &str| l.iter().filter(|e| matches(e, q)).map(|e| e.id.as_str()).collect::<Vec<_>>();
        assert_eq!(hit("JEJA"), vec!["a"]);
        assert_eq!(hit("jéja on"), vec!["a"]);
        assert_eq!(hit("house"), vec!["c", "d"]);
        assert_eq!(hit("dark"), vec!["b", "e"]);
        assert_eq!(hit("good happy"), vec!["c", "d"]);
        assert_eq!(hit("  "), vec!["a", "b", "c", "d", "e"]);
        assert_eq!(fold("ÆON Øresund Straße"), "aeon oresund strasse");
    }

    #[test]
    fn filters_and_counts() {
        let l = lib();
        let mut f = Filters::default();
        assert_eq!(genre_counts(&l, &f)[0], ("House".to_string(), 2));
        assert_eq!(mood_counts(&l, &f)[0], ("Happy".to_string(), 3));
        f.moods.push("Happy".into());
        // With Happy active: only genres of happy songs, and what each extra mood would leave.
        assert_eq!(genre_counts(&l, &f), vec![("House".to_string(), 2), ("Drum & Bass".to_string(), 1)]);
        let m = mood_counts(&l, &f);
        assert!(m.contains(&("Laid Back".to_string(), 1)) && !m.iter().any(|x| x.0 == "Dark"));
        f.genre = Some("house".into());
        assert_eq!(l.iter().filter(|e| f.ok(e)).count(), 2);
        f.moods.push("Positive".into());
        assert_eq!(l.iter().filter(|e| f.ok(e)).map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["d"]);
        assert_eq!(f.describe(), "happy + positive + house");
    }

    #[test]
    fn saved_sort_survives_the_level_removal() {
        assert_eq!(saved_sort("newest", 0), SORT_NEWEST);
        assert_eq!(saved_sort("", 3), 3); // BPM
        assert_eq!(saved_sort("", 4), SORT_DEFAULT); // LEVEL is gone
        assert_eq!(saved_sort("", 5), 4); // LENGTH
        assert_eq!(saved_sort("", 6), SORT_NEWEST);
        assert_eq!(SORT_KEYS.len(), 6);
    }

    #[test]
    fn sort_orders() {
        let ids = |v: &[SongEntry]| v.iter().map(|e| e.id.as_str()).collect::<String>();
        let rank = |e: &SongEntry| match e.id.as_str() { "e" => 0, "c" => 1, _ => 9 };
        let newest = |e: &SongEntry| match e.id.as_str() { "d" => 50, "b" => 40, _ => 0 };
        let mut l = lib();
        sort(&mut l, 1, &rank, &newest);
        assert_eq!(ids(&l), "edbac"); // BANE, Feel Good, Hellcat, On & On, So Good
        sort(&mut l, 2, &rank, &newest);
        assert_eq!(ids(&l), "abecd"); // Cartoon, Desmeon, Emin, More Plastic, Syn Cole
        sort(&mut l, 3, &rank, &newest);
        assert_eq!(ids(&l), "cdeba"); // 87.5, 124, 140, 174 (Hellcat < On & On)
        sort(&mut l, 4, &rank, &newest);
        assert_eq!(ids(&l), "ecdab");
        sort(&mut l, 5, &rank, &newest);
        assert_eq!(&ids(&l)[..2], "db");
        sort(&mut l, 0, &rank, &newest);
        assert_eq!(&ids(&l)[..2], "ec");
    }
}
