//! The lyrics a player pastes into the Studio: plain text (with optional `[Verse 1]` style
//! section tags, as lyric sites write them) or LRC (`[mm:ss.xx]` line stamps). Both become
//! the same list of lines, in the order they're sung, with the words exactly as written.

/// One sung line of the pasted lyrics.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    /// The words as they will be shown, one per whitespace-separated token of the line, so
    /// they line up with the `.lrc` the game reads (word k of line l). A line written wholly
    /// in parentheses is a backing line: its parentheses are dropped here and `backing` says so.
    pub words: Vec<String>,
    /// The LRC stamp this line starts at, in song seconds (plain text has none).
    pub t: Option<f64>,
    /// Section from the last `[Section]` tag above the line: lower case, number dropped,
    /// spaces as dashes ("Pre-Chorus 2" -> "pre-chorus"), like tools/lyrics_whisper_words.py.
    pub section: String,
    pub backing: bool,
}

/// Everything usable from the pasted text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserText {
    pub lines: Vec<LyricLine>,
    /// Stamps of empty LRC lines: where the singer rests, so the line before ends by then.
    pub rests: Vec<f64>,
}

impl UserText {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    /// Words of all lines in order, with their line index.
    pub fn flat(&self) -> Vec<(usize, &str)> {
        self.lines.iter().enumerate().flat_map(|(l, line)| line.words.iter().map(move |w| (l, w.as_str()))).collect()
    }
}

/// Lower-case letters and digits only, so "D'you," matches "d'you" and "dyou". Works for any
/// script (Arabic, Cyrillic, accented Latin).
pub fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Rough syllable count (vowel groups, a silent final e), used to spread words over time
/// where Whisper gave no times: a long word gets more of the gap than "a".
pub fn syllables(w: &str) -> f64 {
    let n = norm(w);
    if n.is_empty() {
        return 0.5;
    }
    let mut count = 0;
    let mut prev = false;
    let mut ascii = true;
    for c in n.chars() {
        ascii &= c.is_ascii();
        let v = "aeiouy".contains(c);
        if v && !prev {
            count += 1;
        }
        prev = v;
    }
    if !ascii {
        // No vowel letters to count in most other scripts: length is a fair stand-in.
        return (n.chars().count() as f64 / 3.0).max(1.0);
    }
    if n.ends_with('e') && !n.ends_with("le") && !n.ends_with("ee") && count > 1 {
        count -= 1;
    }
    count.max(1) as f64
}

/// `mm:ss.xx` (also `m:ss`, `mm:ss.xxx`, `hh:mm:ss.xx`) in seconds.
fn parse_stamp(tag: &str) -> Option<f64> {
    let parts: Vec<&str> = tag.trim().split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let mut t = 0.0;
    for (i, p) in parts.iter().enumerate() {
        let p = p.trim();
        let ok = !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == '.') && (i + 1 == parts.len() || !p.contains('.'));
        if !ok {
            return None;
        }
        t = t * 60.0 + p.parse::<f64>().ok()?;
    }
    Some(t)
}

/// "Pre-Chorus 2" -> "pre-chorus"; "Verse 1: Artist" -> "verse".
fn section_name(tag: &str) -> String {
    let tag = tag.split(':').next().unwrap_or("").trim();
    let tag = tag.trim_end_matches(|c: char| c.is_ascii_digit()).trim();
    tag.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-")
}

/// Drops enhanced-LRC word stamps (`<00:12.34>`) from a line's text.
fn strip_word_stamps(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(a) = rest.find('<') {
        match rest[a..].find('>') {
            Some(b) if parse_stamp(&rest[a + 1..a + b]).is_some() => {
                out.push_str(&rest[..a]);
                rest = &rest[a + b + 1..];
            }
            _ => {
                out.push_str(&rest[..a + 1]);
                rest = &rest[a + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Reads pasted lyrics. Lines with LRC stamps are put in time order (a line with several
/// stamps, as LRC writes repeated choruses, is sung once per stamp); lines without a stamp
/// keep their place after the line above them.
pub fn parse(text: &str) -> UserText {
    // (sort time, line); unstamped lines inherit the time of the line above.
    let mut rows: Vec<(f64, LyricLine)> = Vec::new();
    let mut rests = Vec::new();
    let mut section: Option<String> = None;
    let mut any_section = false;
    let mut offset = 0.0;
    let mut last_t = f64::NEG_INFINITY;
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        let mut tag_only = None;
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            let after = rest[end + 1..].trim_start();
            if let Some(t) = parse_stamp(tag) {
                stamps.push(t);
            } else if let Some((key, val)) = tag.split_once(':').filter(|(k, _)| k.trim().len() <= 8 && k.trim().chars().all(|c| c.is_ascii_alphabetic() || c == '#')) {
                // LRC header ([ar:...], [ti:...], [offset:+120] ...). A positive offset
                // means the lyrics come earlier.
                if key.trim().eq_ignore_ascii_case("offset") {
                    offset = val.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
                }
            } else if after.is_empty() && stamps.is_empty() {
                tag_only = Some(tag);
            } else {
                // Not a tag we know: part of the lyric.
                break;
            }
            rest = after;
        }
        if let Some(tag) = tag_only {
            section = Some(section_name(tag));
            any_section = true;
            continue;
        }
        let body = strip_word_stamps(rest);
        let body = body.trim();
        if body.is_empty() {
            rests.extend(stamps.iter().map(|t| (t - offset).max(0.0)));
            continue;
        }
        let backing = body.starts_with('(') && body.ends_with(')');
        let words: Vec<String> = body
            .split_whitespace()
            .map(|w| if backing { w.replace(['(', ')'], "") } else { w.to_string() })
            .collect();
        let sec = section.clone().unwrap_or_default();
        if stamps.is_empty() {
            rows.push((last_t, LyricLine { words, t: None, section: sec, backing }));
        } else {
            for &t in &stamps {
                let t = (t - offset).max(0.0);
                rows.push((t, LyricLine { words: words.clone(), t: Some(t), section: sec.clone(), backing }));
            }
            // An unstamped line below follows this line's first singing.
            last_t = (stamps.iter().copied().fold(f64::INFINITY, f64::min) - offset).max(0.0);
        }
    }
    // Stable: unstamped lines stay right after the stamped line they followed.
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut lines: Vec<LyricLine> = rows.into_iter().map(|r| r.1).collect();
    // Lines above the first tag are the intro; text with no tags at all is one long verse
    // (what the game's readers assume when there's no section).
    for l in lines.iter_mut() {
        if l.section.is_empty() {
            l.section = if any_section { "intro".into() } else { "verse".into() };
        }
    }
    rests.sort_by(f64::total_cmp);
    UserText { lines, rests }
}

/// Whisper's prompt for the window `a..b` (song seconds): the LRC lines stamped inside it,
/// whole lines up to about `max_chars`. Whisper takes a prompt as the text it has just heard,
/// and copies from it freely where the audio is unclear, so it only gets lines that really are
/// sung in that window; there they turn its guesses into the right words, and the attention
/// alignment then finds each one in the audio. Plain lyrics give no prompt: measured on
/// SplitScreen against hand-checked times, every prompt built without times (the opening lines,
/// the whole lyrics, the song's distinct words) made Whisper write prompt lines into windows
/// where they aren't sung, and the result was worse than none.
pub fn window_prompt(lines: &[LyricLine], a: f64, b: f64, max_chars: usize) -> String {
    let mut out = String::new();
    for l in lines.iter().filter(|l| l.t.is_some_and(|t| t >= a && t < b)) {
        let text = l.words.join(" ");
        if !out.is_empty() && out.len() + text.len() + 1 > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_with_sections() {
        let u = parse("[Verse 1]\n(Oh-ah-oh, oh-ah-oh)\nAnd I've been tryna\n\n[Pre-Chorus]\nLosing all my grip\n[Verse 2: Someone]\nNow\n");
        assert_eq!(u.lines.len(), 4);
        assert_eq!(u.lines[0].words, vec!["Oh-ah-oh,", "oh-ah-oh"]);
        assert!(u.lines[0].backing);
        assert_eq!(u.lines[0].section, "verse");
        assert_eq!(u.lines[1].words, vec!["And", "I've", "been", "tryna"]);
        assert!(!u.lines[1].backing);
        assert_eq!(u.lines[2].section, "pre-chorus");
        assert_eq!(u.lines[3].section, "verse");
        assert!(u.lines.iter().all(|l| l.t.is_none()));
    }

    #[test]
    fn untagged_text_is_verse_and_intro_before_first_tag() {
        let u = parse("one two\nthree");
        assert!(u.lines.iter().all(|l| l.section == "verse"));
        let u = parse("hey\n[Chorus]\nla la");
        assert_eq!(u.lines[0].section, "intro");
        assert_eq!(u.lines[1].section, "chorus");
    }

    #[test]
    fn inline_parentheses_are_kept_outside_backing_lines() {
        let u = parse("Like that (That, that)");
        assert_eq!(u.lines[0].words, vec!["Like", "that", "(That,", "that)"]);
        assert!(!u.lines[0].backing);
    }

    #[test]
    fn lrc_stamps_headers_rests_and_repeats() {
        let lrc = "[ar:Someone]\n[ti:Song]\n[00:01.50]First line\n[00:10.00][00:30.25]Chorus line here\n[00:20.00]Second <00:20.50>verse\n[00:25.00]\n[01:02.5]Last";
        let u = parse(lrc);
        let got: Vec<(Option<f64>, String)> = u.lines.iter().map(|l| (l.t, l.words.join(" "))).collect();
        assert_eq!(
            got,
            vec![
                (Some(1.5), "First line".to_string()),
                (Some(10.0), "Chorus line here".to_string()),
                (Some(20.0), "Second verse".to_string()),
                (Some(30.25), "Chorus line here".to_string()),
                (Some(62.5), "Last".to_string()),
            ]
        );
        assert_eq!(u.rests, vec![25.0]);
    }

    #[test]
    fn lrc_offset_and_unstamped_lines() {
        let u = parse("[offset:+500]\n[00:10.00]a b\nno stamp here\n[00:05.00]earlier");
        assert_eq!(u.lines[0].t, Some(4.5));
        assert_eq!(u.lines[1].t, Some(9.5));
        assert_eq!(u.lines[2].words, vec!["no", "stamp", "here"]);
        assert_eq!(u.lines[2].t, None);
    }

    #[test]
    fn stamp_forms() {
        assert_eq!(parse_stamp("01:02.50"), Some(62.5));
        assert_eq!(parse_stamp("1:02"), Some(62.0));
        assert_eq!(parse_stamp("01:00:01.5"), Some(3601.5));
        assert_eq!(parse_stamp("ar:x"), None);
        assert_eq!(parse_stamp("Verse 1"), None);
        assert_eq!(parse_stamp("1.5:20"), None);
    }

    #[test]
    fn norm_and_syllables() {
        assert_eq!(norm("D'you,"), "dyou");
        assert_eq!(norm("Ça"), "ça");
        assert_eq!(syllables("untouchable"), 4.0);
        assert_eq!(syllables("the"), 1.0);
        assert_eq!(syllables("time"), 1.0);
        assert_eq!(syllables("-"), 0.5);
    }

    #[test]
    fn window_prompt_takes_the_lines_stamped_inside() {
        let u = parse("[00:01.00]a b\n[00:20.00]c d\n[00:31.00]e f\n[00:40.00]g h");
        assert_eq!(window_prompt(&u.lines, 0.0, 30.0, 100), "a b c d");
        assert_eq!(window_prompt(&u.lines, 25.0, 55.0, 100), "e f g h");
        assert_eq!(window_prompt(&u.lines, 25.0, 55.0, 5), "e f");
        // Plain lyrics have no stamps: no prompt.
        assert_eq!(window_prompt(&parse("a b\nc d").lines, 0.0, 30.0, 100), "");
    }
}
