//! Keyboard + game controller (Xbox and anything SDL-mapped, via gilrs).
//!
//! Controller buttons become the keys the game already reads, so every screen works with a pad
//! without its own code: modules import `is_key_pressed` / `is_key_down` from here instead of
//! the macroquad prelude. While a song is being played the left stick X is the paddle position
//! 1:1 (stick fully right = paddle at its rightmost spot) and A bounces / smashes.
//!
//! | Pad          | Menus              | Playing          |
//! |--------------|--------------------|------------------|
//! | A            | Enter (confirm)    | Space (smash)    |
//! | B            | Esc (back)         | —                |
//! | X / Y        | F / P              | Space            |
//! | LB / RB      | Q / E (tabs)       | Space            |
//! | LT / RT      | Page Up / Down     | Space            |
//! | View         | Tab (drawer)       | L (practice loop) |
//! | Menu         | Enter              | Esc (pause)      |
//! | D-pad, stick | arrows (repeat)    | D-pad: ← →       |
//! | L3 / R3      | O (sort) / G (genre) | —              |

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use gilrs::ff::{BaseEffect, BaseEffectType, Effect, EffectBuilder, Repeat, Replay, Ticks};
use gilrs::{Axis, Button, EventType, Gilrs};
use macroquad::prelude::{KeyCode, Vec2};

/// Stick values inside this are treated as centred (worn sticks rest a little off).
const DEADZONE: f32 = 0.10;
/// Menu navigation with the stick: press past this, release under the second.
const NAV_ON: f32 = 0.55;
const NAV_OFF: f32 = 0.35;
/// Held direction: first repeat after this, then every REPEAT seconds.
const REPEAT_DELAY: f32 = 0.38;
const REPEAT: f32 = 0.085;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Pad,
}

struct Pad {
    gilrs: Option<Gilrs>,
    /// Keys the pad pressed this frame / holds.
    pressed: HashSet<KeyCode>,
    held: HashSet<KeyCode>,
    /// Which keys each held button produced (released together).
    by_button: HashMap<Button, Vec<KeyCode>>,
    /// Seconds each held direction has been down (for auto-repeat).
    repeat: HashMap<KeyCode, f32>,
    stick: Vec2,
    /// Stick directions currently "pressed" for menu navigation.
    nav: HashSet<KeyCode>,
    last: Device,
    playing: bool,
    /// The stick took over the paddle (until the D-pad / keyboard / mouse moves it).
    stick_paddle: bool,
    connected: usize,
    /// Stick tuning from settings: centre dead zone, and the deflection that reaches the edge.
    deadzone: f32,
    reach: f32,
    /// Rumble effects still playing (dropping one stops it), with the time they end.
    effects: Vec<(Effect, f64)>,
    clock: f64,
    /// A controller was plugged in since the last `take_connected` (menus may offer the
    /// controller tutorial).
    just_connected: bool,
}

thread_local! {
    /// Set by the game scene every frame: a song is running (not READY / paused / results).
    static SONG_RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LAST_MOUSE: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) };
    static PAD: RefCell<Pad> = RefCell::new(Pad {
        gilrs: Gilrs::new().map_err(|e| elog!("[input] no controller support: {e}")).ok(),
        pressed: HashSet::new(),
        held: HashSet::new(),
        by_button: HashMap::new(),
        repeat: HashMap::new(),
        stick: Vec2::ZERO,
        nav: HashSet::new(),
        last: Device::Keyboard,
        playing: false,
        stick_paddle: false,
        connected: 0,
        deadzone: DEADZONE,
        reach: 0.98,
        effects: Vec::new(),
        clock: 0.0,
        // QA: TOKI_QA_PAD_CONNECT=1 acts as if a controller was plugged in at launch.
        just_connected: std::env::var("TOKI_QA_PAD_CONNECT").is_ok(),
    });
}

/// Keys a button stands for right now.
fn keys_for(b: Button, playing: bool) -> Vec<KeyCode> {
    use Button::*;
    use KeyCode as K;
    if playing {
        return match b {
            South | West | North | LeftTrigger | RightTrigger | LeftTrigger2 | RightTrigger2 => vec![K::Space],
            Start => vec![K::Escape],
            Select => vec![K::L],
            DPadLeft => vec![K::Left],
            DPadRight => vec![K::Right],
            DPadUp => vec![K::Up],
            DPadDown => vec![K::Down],
            _ => vec![],
        };
    }
    match b {
        South | Start => vec![K::Enter],
        East => vec![K::Escape],
        West => vec![K::F],
        North => vec![K::P],
        LeftTrigger => vec![K::Q],
        RightTrigger => vec![K::E],
        LeftTrigger2 => vec![K::PageUp],
        RightTrigger2 => vec![K::PageDown],
        Select => vec![K::Tab],
        LeftThumb => vec![K::O],
        RightThumb => vec![K::G],
        DPadUp => vec![K::Up],
        DPadDown => vec![K::Down],
        DPadLeft => vec![K::Left],
        DPadRight => vec![K::Right],
        _ => vec![],
    }
}

fn is_dir(k: KeyCode) -> bool {
    matches!(k, KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right)
}

pub fn set_song_running(on: bool) {
    SONG_RUNNING.with(|c| c.set(on));
}

pub fn song_running() -> bool {
    SONG_RUNNING.with(|c| c.get())
}

/// Per frame, before the scene: read the controller. `playing`: a song is being played.
pub fn begin_frame(dt: f32, playing: bool) {
    BLOCKED.with(|b| b.set(false));
    // Keyboard / mouse use switches the prompts back to keys.
    let m = macroquad::input::mouse_position();
    let moved = LAST_MOUSE.with(|c| {
        let (x, y) = c.replace(m);
        (m.0 - x).abs() + (m.1 - y).abs() > 3.0
    });
    let kb = moved || macroquad::input::get_last_key_pressed().is_some() || macroquad::input::is_mouse_button_pressed(macroquad::input::MouseButton::Left);
    PAD.with(|p| {
        let mut p = p.borrow_mut();
        let p = &mut *p;
        p.pressed.clear();
        p.playing = playing;
        if kb {
            p.last = Device::Keyboard;
            p.stick_paddle = false;
        }
        p.clock += dt as f64;
        let now = p.clock;
        p.effects.retain(|e| e.1 > now);
        let Some(g) = p.gilrs.as_mut() else { return };
        let mut events = Vec::new();
        while let Some(ev) = g.next_event() {
            events.push(ev.event);
        }
        let before = p.connected;
        p.connected = g.gamepads().filter(|(_, pad)| pad.is_connected()).count();
        // Plugged in now, or already there when the game started.
        if p.connected > before {
            p.just_connected = true;
        }
        for ev in events {
            match ev {
                EventType::ButtonPressed(b, _) => {
                    let keys = keys_for(b, playing);
                    if !keys.is_empty() {
                        p.last = Device::Pad;
                    }
                    if matches!(b, Button::DPadLeft | Button::DPadRight) {
                        p.stick_paddle = false;
                    }
                    for k in &keys {
                        p.pressed.insert(*k);
                        p.held.insert(*k);
                        p.repeat.insert(*k, 0.0);
                    }
                    p.by_button.insert(b, keys);
                }
                EventType::ButtonReleased(b, _) => {
                    for k in p.by_button.remove(&b).unwrap_or_default() {
                        p.held.remove(&k);
                        p.repeat.remove(&k);
                    }
                }
                EventType::AxisChanged(Axis::LeftStickX, v, _) => {
                    p.stick.x = v;
                    if v.abs() > p.deadzone {
                        p.last = Device::Pad;
                        p.stick_paddle = true;
                    }
                }
                EventType::AxisChanged(Axis::LeftStickY, v, _) => {
                    p.stick.y = v;
                    if v.abs() > DEADZONE {
                        p.last = Device::Pad;
                    }
                }
                EventType::Connected => {
                    p.just_connected = true;
                    p.last = Device::Pad;
                }
                EventType::Disconnected => {
                    p.held.clear();
                    p.by_button.clear();
                    p.repeat.clear();
                    p.nav.clear();
                    p.stick = Vec2::ZERO;
                    p.stick_paddle = false;
                }
                _ => {}
            }
        }
        // Menus: the stick as arrow keys (with hysteresis), outside songs only.
        let want: Vec<(KeyCode, f32)> = vec![(KeyCode::Right, p.stick.x), (KeyCode::Left, -p.stick.x), (KeyCode::Up, p.stick.y), (KeyCode::Down, -p.stick.y)];
        for (k, v) in want {
            let on = p.nav.contains(&k);
            if !playing && !on && v > NAV_ON {
                p.nav.insert(k);
                p.pressed.insert(k);
                p.repeat.insert(k, 0.0);
            } else if on && (v < NAV_OFF || playing) {
                p.nav.remove(&k);
                if !p.held.contains(&k) {
                    p.repeat.remove(&k);
                }
            }
        }
        // Auto-repeat held directions (D-pad and stick) in menus.
        if !playing {
            let held: Vec<KeyCode> = p.repeat.keys().copied().filter(|k| is_dir(*k) && (p.held.contains(k) || p.nav.contains(k))).collect();
            for k in held {
                let t = p.repeat.get(&k).copied().unwrap_or(0.0);
                let nt = t + dt;
                if t < REPEAT_DELAY && nt >= REPEAT_DELAY || (nt > REPEAT_DELAY && ((nt - REPEAT_DELAY) / REPEAT).floor() > ((t - REPEAT_DELAY) / REPEAT).floor()) {
                    p.pressed.insert(k);
                }
                p.repeat.insert(k, nt);
            }
        }
    });
}

thread_local! {
    /// The controller tutorial shows controller prompts whatever was used last.
    static FORCED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn force_pad_prompts(on: bool) {
    FORCED.with(|f| f.set(on));
}

thread_local! {
    /// This frame's input is withheld from the scene (it is on its way out).
    static BLOCKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Withhold keys and buttons from the scene for the rest of this frame (`begin_frame` lifts it).
/// The main loop does this for a scene that already handed over its next one, so a key pressed
/// while the transition covers it can't start a second way out.
pub fn block_frame() {
    BLOCKED.with(|b| b.set(true));
}

/// Undo `block_frame` for the rest of this frame (the dev console takes its keys back).
pub fn unblock_frame() {
    BLOCKED.with(|b| b.set(false));
}

pub fn blocked() -> bool {
    BLOCKED.with(|b| b.get())
}

thread_local! {
    /// Keys a recording script presses this frame (main.rs, `TOKI_REC_MENU`).
    static SCRIPTED: std::cell::RefCell<Vec<KeyCode>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Recording from the menu: press `k` this frame (cleared by `script_clear`).
pub fn script_press(k: KeyCode) {
    SCRIPTED.with(|s| s.borrow_mut().push(k));
}

pub fn script_clear() {
    SCRIPTED.with(|s| s.borrow_mut().clear());
}

/// Keyboard or controller.
pub fn is_key_pressed(k: KeyCode) -> bool {
    !blocked() && (macroquad::input::is_key_pressed(k) || PAD.with(|p| p.borrow().pressed.contains(&k)) || SCRIPTED.with(|s| s.borrow().contains(&k)))
}

pub fn is_key_down(k: KeyCode) -> bool {
    !blocked() && (macroquad::input::is_key_down(k) || PAD.with(|p| p.borrow().held.contains(&k) || p.borrow().nav.contains(&k)))
}

/// What the player used last (prompts show keys or pad buttons).
pub fn last_device() -> Device {
    // QA: TOKI_PROMPTS=pad shows controller prompts without a controller.
    static FORCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *FORCE.get_or_init(|| std::env::var("TOKI_PROMPTS").map(|v| v == "pad").unwrap_or(false)) || FORCED.with(|f| f.get()) {
        return Device::Pad;
    }
    PAD.with(|p| {
        let p = p.borrow();
        if p.connected == 0 {
            Device::Keyboard
        } else {
            p.last
        }
    })
}

pub fn pad_connected() -> bool {
    PAD.with(|p| p.borrow().connected > 0)
}

/// Name of the (first) connected controller, e.g. "Xbox Wireless Controller" (bug reports).
pub fn pad_name() -> Option<String> {
    PAD.with(|p| {
        let p = p.borrow();
        let g = p.gilrs.as_ref()?;
        let name = g.gamepads().find(|(_, pad)| pad.is_connected()).map(|(_, pad)| pad.name().trim().to_string());
        name.filter(|n| !n.is_empty())
    })
}

/// Paddle position from the left stick, -1 (far left) .. 1 (far right), while the stick drives
/// the paddle; None when the D-pad, keyboard or mouse took over.
pub fn paddle_axis() -> Option<f32> {
    PAD.with(|p| {
        let p = p.borrow();
        (p.stick_paddle && p.connected > 0).then(|| stick_to_paddle(p.stick.x, p.deadzone, p.reach))
    })
}

/// Dead zone in the middle; deflection `reach` (or more) is the edge.
pub fn stick_to_paddle(x: f32, deadzone: f32, reach: f32) -> f32 {
    let a = x.abs();
    if a <= deadzone {
        0.0
    } else {
        (x.signum() * (a - deadzone) / (reach - deadzone).max(0.05)).clamp(-1.0, 1.0)
    }
}

/// Settings → CONTROLS: stick dead zone and reach.
pub fn configure(deadzone: f32, reach: f32) {
    PAD.with(|p| {
        let mut p = p.borrow_mut();
        p.deadzone = deadzone.clamp(0.0, 0.4);
        p.reach = reach.clamp(p.deadzone + 0.1, 1.0);
    });
}

/// The controller alone (keyboard bindings live in keybinds.rs).
pub fn pad_pressed(k: KeyCode) -> bool {
    !blocked() && PAD.with(|p| p.borrow().pressed.contains(&k))
}

pub fn pad_down(k: KeyCode) -> bool {
    !blocked() && PAD.with(|p| p.borrow().held.contains(&k))
}

/// A controller was plugged in (once per plug-in).
pub fn take_connected() -> bool {
    PAD.with(|p| std::mem::take(&mut p.borrow_mut().just_connected))
}

/// Rumble every connected pad that supports it: `strength` 0..1 for `ms`. Only while the
/// controller is the device in use. (No force feedback for gamepads on macOS.)
pub fn rumble(strength: f32, ms: u32) {
    PAD.with(|p| {
        let mut p = p.borrow_mut();
        let p = &mut *p;
        if p.last != Device::Pad {
            return;
        }
        let Some(g) = p.gilrs.as_mut() else { return };
        let ids: Vec<_> = g.gamepads().filter(|(_, pad)| pad.is_connected() && pad.is_ff_supported()).map(|(id, _)| id).collect();
        if ids.is_empty() {
            return;
        }
        let mag = (strength.clamp(0.0, 1.0) * u16::MAX as f32) as u16;
        let rep = Replay { after: Ticks::from_ms(0), play_for: Ticks::from_ms(ms), with_delay: Ticks::from_ms(0) };
        let effect = EffectBuilder::new()
            .add_effect(BaseEffect { kind: BaseEffectType::Strong { magnitude: mag }, scheduling: rep, envelope: Default::default() })
            .add_effect(BaseEffect { kind: BaseEffectType::Weak { magnitude: mag / 2 }, scheduling: rep, envelope: Default::default() })
            .repeat(Repeat::For(Ticks::from_ms(ms)))
            .gamepads(&ids)
            .finish(g);
        if let Ok(e) = effect {
            if e.play().is_ok() {
                let end = p.clock + ms as f64 / 1000.0 + 0.25;
                p.effects.push((e, end));
            }
        }
    });
}

/// A keyboard / mouse action outside this module (e.g. the mouse moved the paddle).
pub fn stick_released() {
    PAD.with(|p| p.borrow_mut().stick_paddle = false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_maps_one_to_one_with_a_small_deadzone() {
        let f = |x| stick_to_paddle(x, DEADZONE, 0.98);
        assert_eq!(f(0.0), 0.0);
        assert_eq!(f(0.08), 0.0);
        assert_eq!(f(1.0), 1.0);
        assert_eq!(f(-1.0), -1.0);
        assert_eq!(f(0.99), 1.0); // worn sticks still reach the edge
        let mid = f(0.55);
        assert!(mid > 0.45 && mid < 0.55, "{mid}");
        assert!(f(-0.3) < 0.0);
        // Shorter reach: three-quarters of the way already hits the edge.
        assert_eq!(stick_to_paddle(0.75, DEADZONE, 0.75), 1.0);
    }

    #[test]
    fn buttons_map_by_context() {
        assert_eq!(keys_for(Button::South, true), vec![KeyCode::Space]);
        assert_eq!(keys_for(Button::South, false), vec![KeyCode::Enter]);
        assert_eq!(keys_for(Button::Start, true), vec![KeyCode::Escape]);
        assert_eq!(keys_for(Button::East, true), Vec::<KeyCode>::new()); // B never pauses mid-song
        assert_eq!(keys_for(Button::East, false), vec![KeyCode::Escape]);
        assert_eq!(keys_for(Button::LeftTrigger, false), vec![KeyCode::Q]);
        assert_eq!(keys_for(Button::Select, false), vec![KeyCode::Tab]);
    }
}
