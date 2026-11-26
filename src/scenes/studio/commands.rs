//! Every Studio action is a `Command`: the menu bar, the command palette (Ctrl+K), the shortcut
//! overlay (F1) and the keyboard all read this one list. Parts add their commands in
//! `all()`; a command runs during `update` with the whole Studio and the app context.

use macroquad::prelude::*;

use super::icons::Icon;
use super::Studio;
use crate::app::Ctx;
use crate::input::{is_key_down, is_key_pressed};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    File,
    Edit,
    Balls,
    Shape,
    Chart,
    Animate,
    View,
    Playback,
    /// Claude (MCP server), dev machines only.
    Claude,
    Help,
}

/// The menus in order, with their names in English (anchors, QA: `TOKI_SHOT_MENU`); the menu
/// bar shows `menu_label`.
pub const MENUS: [(Menu, &str); 10] = [(Menu::File, "File"), (Menu::Edit, "Edit"), (Menu::Balls, "Balls"), (Menu::Shape, "Shape"), (Menu::Chart, "Chart"), (Menu::Animate, "Animate"), (Menu::View, "View"), (Menu::Playback, "Playback"), (Menu::Claude, "Claude"), (Menu::Help, "Help")];

/// A menu's title in the player's language.
pub fn menu_label(m: Menu) -> &'static str {
    match m {
        Menu::File => t!("editor.menu.file"),
        Menu::Edit => t!("editor.menu.edit"),
        Menu::Balls => t!("editor.menu.balls"),
        Menu::Shape => t!("editor.menu.shape"),
        Menu::Chart => t!("editor.menu.chart"),
        Menu::Animate => t!("editor.menu.animate"),
        Menu::View => t!("editor.menu.view"),
        Menu::Playback => t!("editor.menu.playback"),
        Menu::Claude => "Claude",
        Menu::Help => t!("editor.menu.help"),
    }
}

#[derive(Clone, Copy)]
pub struct Command {
    pub id: &'static str,
    /// The English label (Claude's command list); menus, the palette and the shortcut sheet
    /// show `text()`.
    pub label: &'static str,
    pub menu: Menu,
    /// Shortcut ("Ctrl+Shift+Z"); several separated by " / ". Empty = none.
    pub keys: &'static str,
    pub icon: Option<Icon>,
    /// A separator above it in its menu.
    pub sep: bool,
    pub run: fn(&mut Studio, &mut Ctx),
    pub enabled: fn(&Studio) -> bool,
    /// Shows a check mark in menus while true.
    pub checked: Option<fn(&Studio) -> bool>,
    /// Hidden from menus (palette and keys only).
    pub hidden: bool,
}

fn always(_: &Studio) -> bool {
    true
}

impl Command {
    pub const fn new(id: &'static str, label: &'static str, menu: Menu, keys: &'static str, run: fn(&mut Studio, &mut Ctx)) -> Command {
        Command { id, label, menu, keys, icon: None, sep: false, run, enabled: always, checked: None, hidden: false }
    }
    pub const fn icon(mut self, i: Icon) -> Command {
        self.icon = Some(i);
        self
    }
    pub const fn sep(mut self) -> Command {
        self.sep = true;
        self
    }
    pub const fn when(mut self, f: fn(&Studio) -> bool) -> Command {
        self.enabled = f;
        self
    }
    pub const fn check(mut self, f: fn(&Studio) -> bool) -> Command {
        self.checked = Some(f);
        self
    }
    /// The label in the player's language: `editor.cmd.<id>` (commands without one, like
    /// Claude's, show their English label).
    pub fn text(&self) -> &'static str {
        let key = ["editor.cmd.", self.id].concat();
        if crate::i18n::table(crate::i18n::Lang::En).contains_key(key.as_str()) {
            crate::i18n::tr(&key)
        } else {
            self.label
        }
    }
    /// The first shortcut, for menus and tooltips.
    pub fn key_hint(&self) -> &'static str {
        self.keys.split(" / ").next().unwrap_or("")
    }
}

// ---------------------------------------------------------------- shortcuts

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: KeyCode,
}

pub fn parse_chord(s: &str) -> Option<Chord> {
    let mut c = Chord { ctrl: false, shift: false, alt: false, key: KeyCode::Unknown };
    for part in s.split('+') {
        match part.trim() {
            "Ctrl" | "Cmd" => c.ctrl = true,
            "Shift" => c.shift = true,
            "Alt" => c.alt = true,
            k => c.key = key_code(k)?,
        }
    }
    (c.key != KeyCode::Unknown).then_some(c)
}

fn key_code(k: &str) -> Option<KeyCode> {
    use KeyCode::*;
    let one = |ch: char| -> Option<KeyCode> {
        Some(match ch {
            'A' => A,
            'B' => B,
            'C' => C,
            'D' => D,
            'E' => E,
            'F' => F,
            'G' => G,
            'H' => H,
            'I' => I,
            'J' => J,
            'K' => K,
            'L' => L,
            'M' => M,
            'N' => N,
            'O' => O,
            'P' => P,
            'Q' => Q,
            'R' => R,
            'S' => S,
            'T' => T,
            'U' => U,
            'V' => V,
            'W' => W,
            'X' => X,
            'Y' => Y,
            'Z' => Z,
            '0' => Key0,
            '1' => Key1,
            '2' => Key2,
            '3' => Key3,
            '4' => Key4,
            '5' => Key5,
            '6' => Key6,
            '7' => Key7,
            '8' => Key8,
            '9' => Key9,
            '=' => Equal,
            '-' => Minus,
            '\\' => Backslash,
            '[' => LeftBracket,
            ']' => RightBracket,
            ',' => Comma,
            '.' => Period,
            '/' => Slash,
            _ => return None,
        })
    };
    if k.chars().count() == 1 {
        return one(k.chars().next()?);
    }
    Some(match k {
        "Space" => Space,
        "Enter" => Enter,
        "Esc" => Escape,
        "Tab" => Tab,
        "Delete" => Delete,
        "Backspace" => Backspace,
        "Home" => Home,
        "End" => End,
        "Left" => Left,
        "Right" => Right,
        "Up" => Up,
        "Down" => Down,
        "PageUp" => PageUp,
        "PageDown" => PageDown,
        "F1" => F1,
        "F2" => F2,
        "F3" => F3,
        "F4" => F4,
        "F5" => F5,
        "F6" => F6,
        "F7" => F7,
        "F8" => F8,
        _ => return None,
    })
}

fn mods() -> (bool, bool, bool) {
    let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl) || is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper);
    let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
    let alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
    (ctrl, shift, alt)
}

/// The command whose shortcut was pressed this frame (exact modifiers).
pub fn pressed(cmds: &[Command]) -> Option<usize> {
    let (ctrl, shift, alt) = mods();
    for (i, c) in cmds.iter().enumerate() {
        for k in c.keys.split(" / ").filter(|k| !k.is_empty()) {
            if let Some(ch) = parse_chord(k) {
                if ch.ctrl == ctrl && ch.shift == shift && ch.alt == alt && is_key_pressed(ch.key) {
                    return Some(i);
                }
            }
        }
    }
    None
}

/// Fuzzy match score of `query` in `text` (None = no match). Consecutive and word-start hits
/// score higher.
pub fn fuzzy(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let mut score = 0;
    let mut qi = 0;
    let mut prev: Option<usize> = None;
    for (i, c) in t.iter().enumerate() {
        if qi < q.len() && *c == q[qi] {
            score += 1;
            if prev == Some(i.wrapping_sub(1)) {
                score += 3;
            }
            if i == 0 || !t[i - 1].is_alphanumeric() {
                score += 4;
            }
            prev = Some(i);
            qi += 1;
        }
    }
    (qi == q.len()).then_some(score - t.len() as i32 / 10)
}

/// Every command of the Studio, in menu order.
pub fn all() -> Vec<Command> {
    let mut v = Vec::new();
    v.extend(super::actions::commands());
    v.extend(super::balls::commands());
    v.extend(super::viewport::commands());
    v.extend(super::timeline::commands());
    v.extend(super::claude::commands());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_parses_and_none_collide() {
        let cmds = all();
        let mut seen: Vec<(Chord, &str)> = Vec::new();
        for c in &cmds {
            for k in c.keys.split(" / ").filter(|k| !k.is_empty()) {
                let ch = parse_chord(k).unwrap_or_else(|| panic!("{}: can't parse {k}", c.id));
                if let Some((_, other)) = seen.iter().find(|(s, _)| *s == ch) {
                    panic!("{} and {} share {k}", c.id, other);
                }
                seen.push((ch, c.id));
            }
        }
        let mut ids: Vec<&str> = cmds.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), cmds.len(), "duplicate command ids");
    }

    /// Every command (but Claude's, dev machines only) has its label in the language files,
    /// and the English text is the label in the code.
    #[test]
    fn every_command_is_translated() {
        let en = crate::i18n::table(crate::i18n::Lang::En);
        for c in all().iter().filter(|c| c.menu != Menu::Claude) {
            let key = ["editor.cmd.", c.id].concat();
            match en.get(key.as_str()) {
                Some(crate::i18n::Entry::Text(s)) => assert_eq!(*s, c.label, "{key}: English differs from the label in the code"),
                _ => panic!("{key} isn't in lang/editor/en.json"),
            }
        }
    }

    #[test]
    fn fuzzy_prefers_word_starts() {
        assert!(fuzzy("pt", "Play-test").unwrap() > fuzzy("pt", "Export").unwrap_or(-100));
        assert!(fuzzy("xyz", "Save").is_none());
        assert_eq!(fuzzy("", "Anything"), Some(0));
    }
}
