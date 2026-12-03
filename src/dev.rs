//! Developer console: Cmd+Shift+D (macOS) / Ctrl+Shift+D (Windows), or F12.
//!
//! `bot on` makes every song you start from song select play itself with the human-like bot
//! (real judging, a few misses, ~97 % accuracy). Bot runs look and count like normal runs: no
//! marker anywhere, saved locally and uploaded like any other score.
//!
//! Because of that the console only opens on the dev's machine: a debug build, `TOKI_DEV=1`,
//! or an empty file named `dev-console` in the game's data folder
//! (macOS `~/Library/Application Support/Euphonia/`, Windows `%APPDATA%\Euphonia\`).

use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::ui::theme::*;
use crate::ui::FieldOpts;
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_down, is_key_pressed};

const INPUT: &str = "dev_console_input";

#[derive(Default)]
pub struct DevConsole {
    pub open: bool,
    input: String,
    log: Vec<(String, Color)>,
    /// Songs started from song select are played by the bot.
    pub bot: bool,
    /// Every paddle / trail style is unlocked (this session only; nothing is saved).
    pub unlock_styles: bool,
    /// Enter pressed: run after the field took this frame's typing.
    submit: bool,
    /// Checked once: may this machine open the console at all.
    unlocked: Option<bool>,
}

/// Debug build, `TOKI_DEV=1`, or `<data dir>/dev-console` exists.
pub fn dev_machine() -> bool {
    // Test builds: no dev console (it can record and unlock dev-only songs).
    cfg!(debug_assertions) || (!crate::testbuild::ACTIVE && (std::env::var("TOKI_DEV").is_ok_and(|v| v == "1") || crate::song::data_dir().join("dev-console").exists()))
}

impl DevConsole {
    /// Per frame, before the scene. Returns true while the console is open (scene input paused).
    pub fn update(ctx: &mut Ctx) -> bool {
        let mods = |a: KeyCode, b: KeyCode| is_key_down(a) || is_key_down(b);
        let cmd = mods(KeyCode::LeftSuper, KeyCode::RightSuper) || mods(KeyCode::LeftControl, KeyCode::RightControl);
        let shift = mods(KeyCode::LeftShift, KeyCode::RightShift);
        if is_key_pressed(KeyCode::F12) || (cmd && shift && is_key_pressed(KeyCode::D)) {
            let d = &mut ctx.dev;
            if !*d.unlocked.get_or_insert_with(dev_machine) {
                return false;
            }
            d.open = !d.open;
            ctx.ui.focus = if d.open { crate::ui::id(INPUT) } else { 0 };
            if d.open && d.log.is_empty() {
                d.say("Euphonia dev console — type `help`", TEXT_DIM);
            }
            return d.open;
        }
        if !ctx.dev.open {
            return false;
        }
        if is_key_pressed(KeyCode::Escape) {
            ctx.dev.open = false;
            ctx.ui.focus = 0;
        } else if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            ctx.dev.submit = true;
        }
        ctx.ui.focus = if ctx.dev.open { crate::ui::id(INPUT) } else { 0 };
        true
    }

    fn say(&mut self, s: impl Into<String>, c: Color) {
        self.log.push((s.into(), c));
        let n = self.log.len();
        if n > 14 {
            self.log.drain(..n - 14);
        }
    }

    fn run(&mut self, line: &str) {
        if line.is_empty() {
            return;
        }
        self.say(format!("> {line}"), TEXT);
        let mut parts = line.split_whitespace();
        match (parts.next().unwrap_or(""), parts.next()) {
            ("help", _) => {
                self.say("bot [on|off]   human-like bot plays songs you start (saved + uploaded, no marker)", TEXT_DIM);
                self.say("unlock [on|off]  unlock every paddle + trail style (this session, nothing saved)", TEXT_DIM);
                self.say("status         show what's on", TEXT_DIM);
                self.say("clear          clear this log      ·  Esc closes", TEXT_DIM);
            }
            ("bot", arg) => {
                self.bot = match arg {
                    Some("on") => true,
                    Some("off") => false,
                    _ => !self.bot,
                };
                let m = if self.bot { "bot ON — start a song from song select" } else { "bot off" };
                self.say(m, if self.bot { MINT } else { TEXT_DIM });
            }
            ("unlock", arg) => {
                self.unlock_styles = match arg {
                    Some("on") | Some("all") => true,
                    Some("off") => false,
                    _ => !self.unlock_styles,
                };
                let m = if self.unlock_styles { "all styles unlocked — Settings → STYLE (until you quit)" } else { "styles back to your S-ranks" };
                self.say(m, if self.unlock_styles { MINT } else { TEXT_DIM });
            }
            ("status", _) => {
                let m = format!("bot: {} · styles: {}", if self.bot { "on" } else { "off" }, if self.unlock_styles { "all unlocked" } else { "by S-ranks" });
                self.say(m, TEXT_DIM);
            }
            ("clear", _) => self.log.clear(),
            (other, _) => self.say(format!("unknown command `{other}` — try `help`"), CORAL),
        }
    }

    /// Drawn on top of everything.
    pub fn draw(ctx: &mut Ctx) {
        let g = &ctx.gfx;
        if !ctx.dev.open {
            return;
        }
        let r = Rect::new(0.0, 0.0, g.vw, 420.0);
        draw_rectangle(r.x, r.y, r.w, r.h, alpha(BG0, 0.93));
        draw_rectangle(0.0, r.h, g.vw, 2.0, alpha(ctx.stage.accent, 0.8));
        for (i, (l, c)) in ctx.dev.log.iter().enumerate() {
            draw::text_t(g, F::Mono, l, 30.0, 30.0 + i as f32 * 24.0, 17.0, 0.0, *c, Align::Left);
        }
        let mut input = std::mem::take(&mut ctx.dev.input);
        ctx.ui.text_field_ex(&ctx.gfx, INPUT, Rect::new(24.0, r.h - 64.0, g.vw - 48.0, 48.0), "", &mut input, &FieldOpts { max_chars: 120, placeholder: "type a command — help", scene_keys: true, ..FieldOpts::default() });
        ctx.dev.input = input;
        if std::mem::take(&mut ctx.dev.submit) {
            let line = std::mem::take(&mut ctx.dev.input);
            ctx.dev.run(line.trim());
        }
    }
}
