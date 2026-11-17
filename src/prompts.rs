//! Controller button prompts for hint bars and buttons, shown while the controller is the
//! device in use (`input::last_device`). Keyboard hints are translated ("ENTER" -> A, "ESC" ->
//! B, "Q E" -> LB RB …); hints with no controller equivalent are left out.
//!
//! Glyphs from Kenney's Input Prompts (CC0): Xbox, Switch or Steam Deck buttons by the pad in
//! use, and the keyboard keys for keycaps.

use crate::gfx::Gfx;
use crate::util::*;
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    LT,
    RT,
    View,
    Menu,
    DUpDown,
    DLeftRight,
    DPad,
    LS,
    RS,
}

/// Controller glyphs for a hint's key string (empty = no controller equivalent).
pub fn for_keys(keys: &str) -> Vec<Glyph> {
    let k = keys.trim();
    match k {
        "↑ ↓" | "↑↓" => return vec![Glyph::DUpDown],
        "← →" | "←→" => return vec![Glyph::DLeftRight],
        "↑ ↓ ← →" | "← → ↑ ↓" => return vec![Glyph::DPad],
        _ => {}
    }
    // Modifier combos (Shift+↑ to reorder …) have no controller equivalent.
    if k.split_whitespace().any(|t| matches!(t, "SHIFT" | "CTRL" | "CMD" | "ALT" | "⇧")) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for t in k.split_whitespace() {
        let g = match t {
            "ENTER" | "↵" => Some(Glyph::A),
            "ESC" => Some(Glyph::B),
            "TAB" => Some(Glyph::View),
            "Q" => Some(Glyph::LB),
            "E" => Some(Glyph::RB),
            "F" => Some(Glyph::X),
            "P" => Some(Glyph::Y),
            "O" => Some(Glyph::LS),
            "G" => Some(Glyph::RS),
            "PGUP" => Some(Glyph::LT),
            "PGDN" => Some(Glyph::RT),
            "↑" | "↓" => Some(Glyph::DUpDown),
            "←" | "→" => Some(Glyph::DLeftRight),
            _ => None,
        };
        if let Some(g) = g {
            if !out.contains(&g) {
                out.push(g);
            }
        }
    }
    out
}

/// Which controller's glyphs to show (Kenney's pack has no PlayStation glyphs in the CC0
/// edition Toki ships: those pads get Xbox's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Xbox,
    Switch,
    Deck,
}

pub fn family() -> Family {
    // QA: TOKI_PAD_NAME="Nintendo Switch Pro Controller" pretends that pad is in use.
    let qa = std::env::var("TOKI_PAD_NAME").ok();
    family_of(&qa.or_else(crate::input::pad_name).unwrap_or_default())
}

fn family_of(name: &str) -> Family {
    let n = name.to_lowercase();
    if n.contains("steam deck") || n.contains("steamdeck") {
        Family::Deck
    } else if n.contains("nintendo") || n.contains("switch") || n.contains("joy-con") || n.contains("pro controller") {
        Family::Switch
    } else {
        Family::Xbox
    }
}

/// The sprite for a glyph. Glyphs are named after the Xbox button in that position, so on a
/// Switch pad A (bottom) shows Nintendo's B, and so on.
fn sprite(g: Glyph, f: Family) -> &'static str {
    use Glyph::*;
    match f {
        Family::Xbox => match g {
            A => "xbox_button_color_a",
            B => "xbox_button_color_b",
            X => "xbox_button_color_x",
            Y => "xbox_button_color_y",
            LB => "xbox_lb",
            RB => "xbox_rb",
            LT => "xbox_lt",
            RT => "xbox_rt",
            View => "xbox_button_view",
            Menu => "xbox_button_menu",
            DUpDown => "xbox_dpad_vertical",
            DLeftRight => "xbox_dpad_horizontal",
            DPad => "xbox_dpad",
            LS => "xbox_ls",
            RS => "xbox_rs",
        },
        Family::Switch => match g {
            A => "switch_button_b",
            B => "switch_button_a",
            X => "switch_button_y",
            Y => "switch_button_x",
            LB => "switch_button_l",
            RB => "switch_button_r",
            LT => "switch_button_zl",
            RT => "switch_button_zr",
            View => "switch_button_minus",
            Menu => "switch_button_plus",
            DUpDown => "switch_dpad_vertical",
            DLeftRight => "switch_dpad_horizontal",
            DPad => "switch_dpad",
            LS => "switch_stick_l_press",
            RS => "switch_stick_r_press",
        },
        Family::Deck => match g {
            A => "steamdeck_button_a",
            B => "steamdeck_button_b",
            X => "steamdeck_button_x",
            Y => "steamdeck_button_y",
            LB => "steamdeck_button_l1",
            RB => "steamdeck_button_r1",
            LT => "steamdeck_button_l2",
            RT => "steamdeck_button_r2",
            View => "steamdeck_button_view",
            Menu => "steamdeck_button_options",
            DUpDown => "steamdeck_dpad_vertical",
            DLeftRight => "steamdeck_dpad_horizontal",
            DPad => "steamdeck_dpad",
            LS => "steamdeck_stick_l_press",
            RS => "steamdeck_stick_r_press",
        },
    }
}

/// Kenney's Input Prompts (1.5A, CC0), the glyphs Toki uses (tools/input_prompts.py copies
/// them): 128 px tiles, each glyph inside the same 96 px box in the middle.
macro_rules! glyph_files {
    ($($n:literal),* $(,)?) => { &[$(($n, include_bytes!(concat!("../assets/prompts/", $n, ".png")) as &[u8])),*] };
}
static FILES: &[(&str, &[u8])] = glyph_files![
    "keyboard_0", "keyboard_1", "keyboard_2", "keyboard_3", "keyboard_4", "keyboard_5",
    "keyboard_6", "keyboard_7", "keyboard_8", "keyboard_9", "keyboard_a", "keyboard_alt",
    "keyboard_any", "keyboard_apostrophe", "keyboard_arrow_down", "keyboard_arrow_left",
    "keyboard_arrow_right", "keyboard_arrow_up",
    "keyboard_asterisk", "keyboard_b", "keyboard_backspace_icon", "keyboard_bracket_close",
    "keyboard_bracket_greater", "keyboard_bracket_less", "keyboard_bracket_open", "keyboard_c",
    "keyboard_capslock_icon", "keyboard_caret", "keyboard_colon", "keyboard_comma", "keyboard_command",
    "keyboard_ctrl", "keyboard_d", "keyboard_delete", "keyboard_e", "keyboard_equals",
    "keyboard_escape", "keyboard_exclamation", "keyboard_f", "keyboard_f1", "keyboard_f10",
    "keyboard_f11", "keyboard_f12", "keyboard_f2", "keyboard_f3", "keyboard_f4", "keyboard_f5",
    "keyboard_f6", "keyboard_f7", "keyboard_f8", "keyboard_f9", "keyboard_g", "keyboard_h",
    "keyboard_i", "keyboard_j", "keyboard_k", "keyboard_l", "keyboard_m", "keyboard_minus",
    "keyboard_n", "keyboard_o", "keyboard_p", "keyboard_period", "keyboard_plus", "keyboard_q",
    "keyboard_question", "keyboard_r", "keyboard_return", "keyboard_s", "keyboard_semicolon",
    "keyboard_shift_icon", "keyboard_slash_back", "keyboard_slash_forward", "keyboard_space_icon",
    "keyboard_t", "keyboard_tab_icon", "keyboard_tilde", "keyboard_u", "keyboard_underscore",
    "keyboard_v", "keyboard_w", "keyboard_x", "keyboard_y", "keyboard_z", "steamdeck_button_a",
    "steamdeck_button_b", "steamdeck_button_l1", "steamdeck_button_l2", "steamdeck_button_options",
    "steamdeck_button_r1", "steamdeck_button_r2", "steamdeck_button_view", "steamdeck_button_x",
    "steamdeck_button_y", "steamdeck_dpad", "steamdeck_dpad_horizontal", "steamdeck_dpad_vertical",
    "steamdeck_stick_l_press", "steamdeck_stick_r_press", "switch_button_a", "switch_button_b",
    "switch_button_l", "switch_button_minus", "switch_button_plus", "switch_button_r",
    "switch_button_x", "switch_button_y", "switch_button_zl", "switch_button_zr", "switch_dpad",
    "switch_dpad_horizontal", "switch_dpad_vertical", "switch_stick_l_press", "switch_stick_r_press",
    "xbox_button_color_a", "xbox_button_color_b", "xbox_button_color_x", "xbox_button_color_y",
    "xbox_button_menu", "xbox_button_view", "xbox_dpad", "xbox_dpad_horizontal", "xbox_dpad_vertical",
    "xbox_lb", "xbox_ls", "xbox_lt", "xbox_rb", "xbox_rs", "xbox_rt",
];

thread_local! {
    static TEX: std::cell::RefCell<std::collections::HashMap<&'static str, Texture2D>> = Default::default();
}

/// The texture for a glyph file (decoded with mipmaps the first time it's drawn).
fn tex(name: &str) -> Option<Texture2D> {
    let (key, bytes) = FILES.iter().find(|(n, _)| *n == name)?;
    Some(TEX.with(|t| t.borrow_mut().entry(*key).or_insert_with(|| crate::gfx::mipmapped_png(bytes)).clone()))
}

/// Draw glyph file `name` with its box `h` tall, left edge at `x`, centred on `y`. Returns the
/// width (= h), or None when there's no such file.
pub fn draw_sprite(name: &str, x: f32, y: f32, h: f32, tint: Color) -> Option<f32> {
    let t = tex(name)?;
    let d = h * 128.0 / 96.0;
    draw_texture_ex(&t, x - (d - h) / 2.0, y - d / 2.0, tint, DrawTextureParams { dest_size: Some(vec2(d, d)), ..Default::default() });
    Some(h)
}

/// The key sprite for a keycap label, if the pack has one that stays readable small (long
/// words like PGUP keep the drawn keycap).
pub fn key_sprite(label: &str) -> Option<&'static str> {
    let l = label.trim();
    let mut cs = l.chars();
    if let (Some(c), None) = (cs.next(), cs.next()) {
        if c.is_ascii_alphanumeric() {
            let c = c.to_ascii_lowercase();
            return FILES.iter().map(|(n, _)| *n).find(|n| n.strip_prefix("keyboard_").is_some_and(|r| r.len() == 1 && r.starts_with(c)));
        }
    }
    Some(match l {
        "ESC" => "keyboard_escape",
        "ENTER" | "↵" | "RETURN" => "keyboard_return",
        "TAB" => "keyboard_tab_icon",
        "SPACE" => "keyboard_space_icon",
        "SHIFT" | "⇧" => "keyboard_shift_icon",
        "BACKSPACE" | "BKSP" | "⌫" => "keyboard_backspace_icon",
        "CAPS" => "keyboard_capslock_icon",
        "CTRL" => "keyboard_ctrl",
        "ALT" => "keyboard_alt",
        "CMD" | "⌘" => "keyboard_command",
        "DEL" => "keyboard_delete",
        "ANY" => "keyboard_any",
        "↑" => "keyboard_arrow_up",
        "↓" => "keyboard_arrow_down",
        "←" => "keyboard_arrow_left",
        "→" => "keyboard_arrow_right",
        "/" => "keyboard_slash_forward",
        "\\" => "keyboard_slash_back",
        "-" => "keyboard_minus",
        "+" => "keyboard_plus",
        "=" => "keyboard_equals",
        "," => "keyboard_comma",
        "." => "keyboard_period",
        ";" => "keyboard_semicolon",
        ":" => "keyboard_colon",
        "'" => "keyboard_apostrophe",
        "[" => "keyboard_bracket_open",
        "]" => "keyboard_bracket_close",
        "<" => "keyboard_bracket_less",
        ">" => "keyboard_bracket_greater",
        "~" | "`" => "keyboard_tilde",
        "?" => "keyboard_question",
        "!" => "keyboard_exclamation",
        "*" => "keyboard_asterisk",
        "_" => "keyboard_underscore",
        "^" => "keyboard_caret",
        "F1" => "keyboard_f1",
        "F2" => "keyboard_f2",
        "F3" => "keyboard_f3",
        "F4" => "keyboard_f4",
        "F5" => "keyboard_f5",
        "F6" => "keyboard_f6",
        "F7" => "keyboard_f7",
        "F8" => "keyboard_f8",
        "F9" => "keyboard_f9",
        "F10" => "keyboard_f10",
        "F11" => "keyboard_f11",
        "F12" => "keyboard_f12",
        _ => return None,
    })
}

/// Bumpers and triggers are short, wide glyphs: drawn bigger so their letters read.
fn scale(g: Glyph) -> f32 {
    if matches!(g, Glyph::LB | Glyph::RB | Glyph::LT | Glyph::RT) {
        1.4
    } else {
        1.0
    }
}

/// Width of a glyph drawn at text size `size` (its box is 1.75 × size, square).
pub fn width(g: Glyph, size: f32) -> f32 {
    size * 1.75 * scale(g)
}

/// Draw `g` (the pad in use's version) with its left edge at `x`, centred on `y`. Returns its
/// width.
pub fn draw(_gfx: &Gfx, g: Glyph, x: f32, y: f32, size: f32, a: f32) -> f32 {
    let h = width(g, size);
    draw_sprite(sprite(g, family()), x, y, h, alpha(WHITE, a)).unwrap_or(h)
}

/// Several glyphs side by side; returns the total width.
pub fn draw_all(gfx: &Gfx, gs: &[Glyph], x: f32, y: f32, size: f32, a: f32) -> f32 {
    let mut cx = x;
    for (i, g) in gs.iter().enumerate() {
        if i > 0 {
            cx += 5.0;
        }
        cx += draw(gfx, *g, cx, y, size, a);
    }
    cx - x
}

pub fn width_all(gs: &[Glyph], size: f32) -> f32 {
    gs.iter().map(|g| width(*g, size)).sum::<f32>() + 5.0 * gs.len().saturating_sub(1) as f32
}

/// Controller prompts are wanted right now.
pub fn active() -> bool {
    crate::input::last_device() == crate::input::Device::Pad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_has_a_sprite() {
        for f in [Family::Xbox, Family::Switch, Family::Deck] {
            for g in [Glyph::A, Glyph::B, Glyph::X, Glyph::Y, Glyph::LB, Glyph::RB, Glyph::LT, Glyph::RT, Glyph::View, Glyph::Menu, Glyph::DUpDown, Glyph::DLeftRight, Glyph::DPad, Glyph::LS, Glyph::RS] {
                let n = sprite(g, f);
                assert!(FILES.iter().any(|(k, _)| *k == n), "{n}");
            }
        }
        for k in ["ESC", "ENTER", "TAB", "Q", "7", "/", "↑", "F5", "SPACE", "DEL"] {
            let n = key_sprite(k).unwrap_or_else(|| panic!("{k}"));
            assert!(FILES.iter().any(|(f, _)| *f == n), "{n}");
        }
        assert_eq!(key_sprite("PGUP"), None);
        assert_eq!(family_of("Nintendo Switch Pro Controller"), Family::Switch);
        assert_eq!(family_of("Steam Deck"), Family::Deck);
        assert_eq!(family_of("Xbox Wireless Controller"), Family::Xbox);
    }

    #[test]
    fn keyboard_hints_translate() {
        assert_eq!(for_keys("ENTER"), vec![Glyph::A]);
        assert_eq!(for_keys("Q E"), vec![Glyph::LB, Glyph::RB]);
        assert_eq!(for_keys("↑ ↓"), vec![Glyph::DUpDown]);
        assert_eq!(for_keys("G M"), vec![Glyph::RS]);
        assert!(for_keys("/").is_empty());
        assert!(for_keys("SHIFT ↑ ↓").is_empty());
    }
}
