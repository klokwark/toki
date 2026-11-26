//! Rebindable gameplay keys (Settings → CONTROLS). Each action has up to five keys; the
//! controller keeps its own buttons whatever the keyboard is bound to.

use macroquad::prelude::KeyCode;

use crate::settings::Settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Left,
    Right,
    Smash,
    Dash,
    Pause,
}

pub const MAX_KEYS: usize = 5;

/// (action, settings id, label (English; `action_name` gives it in the current language), default
/// keys, the key the controller sends for it)
pub const ACTIONS: [(Action, &str, &str, &[KeyCode], Option<KeyCode>); 5] = [
    (Action::Left, "left", "MOVE LEFT", &[KeyCode::A, KeyCode::Left], Some(KeyCode::Left)),
    (Action::Right, "right", "MOVE RIGHT", &[KeyCode::D, KeyCode::Right], Some(KeyCode::Right)),
    (Action::Smash, "smash", "SMASH", &[KeyCode::Space, KeyCode::J, KeyCode::K, KeyCode::Z, KeyCode::X], Some(KeyCode::Space)),
    (Action::Dash, "dash", "DASH", &[KeyCode::LeftShift, KeyCode::RightShift], None),
    (Action::Pause, "pause", "PAUSE", &[KeyCode::Escape, KeyCode::P], Some(KeyCode::Escape)),
];

/// Keys that can be bound, with their stored name and how they're shown.
const KEYS: &[(KeyCode, &str, &str)] = &[
    (KeyCode::A, "a", "A"), (KeyCode::B, "b", "B"), (KeyCode::C, "c", "C"), (KeyCode::D, "d", "D"), (KeyCode::E, "e", "E"),
    (KeyCode::F, "f", "F"), (KeyCode::G, "g", "G"), (KeyCode::H, "h", "H"), (KeyCode::I, "i", "I"), (KeyCode::J, "j", "J"),
    (KeyCode::K, "k", "K"), (KeyCode::L, "l", "L"), (KeyCode::M, "m", "M"), (KeyCode::N, "n", "N"), (KeyCode::O, "o", "O"),
    (KeyCode::P, "p", "P"), (KeyCode::Q, "q", "Q"), (KeyCode::R, "r", "R"), (KeyCode::S, "s", "S"), (KeyCode::T, "t", "T"),
    (KeyCode::U, "u", "U"), (KeyCode::V, "v", "V"), (KeyCode::W, "w", "W"), (KeyCode::X, "x", "X"), (KeyCode::Y, "y", "Y"),
    (KeyCode::Z, "z", "Z"),
    (KeyCode::Key0, "0", "0"), (KeyCode::Key1, "1", "1"), (KeyCode::Key2, "2", "2"), (KeyCode::Key3, "3", "3"), (KeyCode::Key4, "4", "4"),
    (KeyCode::Key5, "5", "5"), (KeyCode::Key6, "6", "6"), (KeyCode::Key7, "7", "7"), (KeyCode::Key8, "8", "8"), (KeyCode::Key9, "9", "9"),
    (KeyCode::Left, "left", "←"), (KeyCode::Right, "right", "→"), (KeyCode::Up, "up", "↑"), (KeyCode::Down, "down", "↓"),
    (KeyCode::Space, "space", "SPACE"), (KeyCode::Enter, "enter", "ENTER"), (KeyCode::Tab, "tab", "TAB"), (KeyCode::Escape, "escape", "ESC"),
    (KeyCode::LeftShift, "lshift", "L-SHIFT"), (KeyCode::RightShift, "rshift", "R-SHIFT"), (KeyCode::LeftControl, "lctrl", "L-CTRL"),
    (KeyCode::RightControl, "rctrl", "R-CTRL"), (KeyCode::LeftAlt, "lalt", "L-ALT"), (KeyCode::RightAlt, "ralt", "R-ALT"),
    (KeyCode::Comma, "comma", ","), (KeyCode::Period, "period", "."), (KeyCode::Slash, "slash", "/"), (KeyCode::Semicolon, "semicolon", ";"),
    (KeyCode::Apostrophe, "apostrophe", "'"), (KeyCode::LeftBracket, "lbracket", "["), (KeyCode::RightBracket, "rbracket", "]"),
    (KeyCode::Minus, "minus", "-"), (KeyCode::Equal, "equal", "="), (KeyCode::Backslash, "backslash", "\\"),
];

/// An action's name as Settings → CONTROLS shows it, in the current language.
#[allow(dead_code)] // for Settings → CONTROLS as the menus move to t!
pub fn action_name(a: Action) -> &'static str {
    match a {
        Action::Left => t!("core.action.left"),
        Action::Right => t!("core.action.right"),
        Action::Smash => t!("core.action.smash"),
        Action::Dash => t!("core.action.dash"),
        Action::Pause => t!("core.action.pause"),
    }
}

pub fn name(k: KeyCode) -> Option<&'static str> {
    KEYS.iter().find(|e| e.0 == k).map(|e| e.1)
}

pub fn from_name(n: &str) -> Option<KeyCode> {
    KEYS.iter().find(|e| e.1 == n).map(|e| e.0)
}

/// How a key is shown on a keycap.
pub fn label(k: KeyCode) -> &'static str {
    KEYS.iter().find(|e| e.0 == k).map(|e| e.2).unwrap_or("?")
}

/// L is the practice loop key (controller View), H shows / hides the HUD: not for gameplay
/// actions.
pub fn bindable(k: KeyCode) -> bool {
    name(k).is_some() && k != KeyCode::L && k != KeyCode::H
}

fn entry(a: Action) -> &'static (Action, &'static str, &'static str, &'static [KeyCode], Option<KeyCode>) {
    ACTIONS.iter().find(|e| e.0 == a).expect("action")
}

/// The keys bound to an action (settings, or the defaults).
pub fn keys(s: &Settings, a: Action) -> Vec<KeyCode> {
    let (_, id, _, defaults, _) = entry(a);
    match s.keys.get(*id) {
        Some(names) => names.iter().filter_map(|n| from_name(n)).collect(),
        None => defaults.to_vec(),
    }
}

pub fn set_keys(s: &mut Settings, a: Action, keys: &[KeyCode]) {
    let (_, id, _, defaults, _) = entry(a);
    if keys == *defaults {
        s.keys.remove(*id);
    } else {
        s.keys.insert(id.to_string(), keys.iter().filter_map(|k| name(*k)).map(str::to_string).collect());
    }
}

/// Is any key of the action held (keyboard) or its controller button?
pub fn down(s: &Settings, a: Action) -> bool {
    !crate::input::blocked() && (keys(s, a).into_iter().any(macroquad::input::is_key_down) || entry(a).4.map(crate::input::pad_down).unwrap_or(false))
}

pub fn pressed(s: &Settings, a: Action) -> bool {
    !crate::input::blocked() && (keys(s, a).into_iter().any(macroquad::input::is_key_pressed) || entry(a).4.map(crate::input::pad_pressed).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_rebinding_roundtrip() {
        let mut s = Settings::default();
        assert_eq!(keys(&s, Action::Smash)[0], KeyCode::Space);
        set_keys(&mut s, Action::Smash, &[KeyCode::L, KeyCode::Semicolon]);
        assert_eq!(s.keys.get("smash").unwrap(), &vec!["l".to_string(), "semicolon".to_string()]);
        assert_eq!(keys(&s, Action::Smash), vec![KeyCode::L, KeyCode::Semicolon]);
        set_keys(&mut s, Action::Smash, ACTIONS[2].3);
        assert!(s.keys.get("smash").is_none(), "back to defaults = nothing stored");
        for (k, n, _) in KEYS {
            assert_eq!(from_name(n), Some(*k));
        }
    }
}
