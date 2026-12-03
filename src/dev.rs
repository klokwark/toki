//! Developer console: Cmd+Shift+D (macOS) / Ctrl+Shift+D (Windows), or F12.
//!
//! `bot on` makes every song you start from song select play itself with the human-like bot
//! (real judging, a few misses, ~97 % accuracy). Bot styles set the outcome instead:
//! `bot perfect` (all PERFECT), `bot fc` (no misses), `bot sloppy`, `bot acc 96.5` (about that
//! accuracy) or `bot mix 90 6 3 1` (shares of PERFECT / GREAT / GOOD / MISS). Bot runs look and
//! count like normal runs: no marker anywhere, saved locally and uploaded like any other score.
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
    /// The bot's style: shares of PERFECT / GREAT / GOOD / MISS, None = human-like.
    pub bot_mix: Option<[f32; 4]>,
    /// Every paddle / trail style is unlocked (this session only; nothing is saved).
    pub unlock_styles: bool,
    /// Enter pressed: run after the field took this frame's typing.
    submit: bool,
    /// Checked once: may this machine open the console at all.
    unlocked: Option<bool>,
}

/// `bot <style> [numbers]`: Ok(Some(style)) for a style (None inside = human-like), Ok(None)
/// for on / off / toggle, Err for a style it can't read.
fn bot_style(arg: Option<&str>, rest: &[&str]) -> Result<Option<Option<[f32; 4]>>, String> {
    let nums = || rest.iter().map(|n| n.trim_end_matches('%').parse::<f32>()).collect::<Result<Vec<f32>, _>>().map_err(|_| "numbers, please".to_string());
    Ok(Some(match arg {
        None | Some("on") | Some("off") => return Ok(None),
        Some("human") => None,
        Some("perfect") | Some("ap") | Some("max") => Some([1.0, 0.0, 0.0, 0.0]),
        Some("fc") | Some("nomiss") | Some("no-miss") => Some([0.9, 0.08, 0.02, 0.0]),
        Some("sloppy") => Some([0.62, 0.2, 0.1, 0.08]),
        Some("acc") => {
            let a = *nums()?.first().ok_or("bot acc <accuracy>, e.g. bot acc 96.5")?;
            if !(40.0..=100.0).contains(&a) {
                return Err("accuracy between 40 and 100".into());
            }
            Some(mix_for(a / 100.0))
        }
        Some("mix") => {
            let v = nums()?;
            if v.len() != 4 || v.iter().any(|x| *x < 0.0) || v.iter().sum::<f32>() <= 0.0 {
                return Err("bot mix <perfect> <great> <good> <miss>, e.g. bot mix 90 6 3 1".into());
            }
            let t: f32 = v.iter().sum();
            Some([v[0] / t, v[1] / t, v[2] / t, v[3] / t])
        }
        Some(other) => return Err(format!("unknown bot style `{other}` — human, perfect, fc, sloppy, acc <n>, mix <P G D M>")),
    }))
}

/// Shares that land near accuracy `a` (0..1; PERFECT 1, GREAT 0.7, GOOD 0.4, MISS 0): no misses
/// down to 79 %, then misses on top.
fn mix_for(a: f32) -> [f32; 4] {
    // GREATs with a fifth as many GOODs: accuracy = 1 - 0.42 * great.
    let great = (1.0 - a) / 0.42;
    if great <= 0.5 {
        return [1.0 - great * 1.2, great, great * 0.2, 0.0];
    }
    let miss = (0.79 - a).max(0.0);
    [(0.4 - miss).max(0.0), 0.5, 0.1, miss]
}

fn style_name(mix: Option<[f32; 4]>) -> String {
    match mix {
        None => "human-like, ~97 %".into(),
        Some([p, g, d, m]) => {
            let acc = (p + 0.7 * g + 0.4 * d) / (p + g + d + m).max(1e-6) * 100.0;
            let pc = |x: f32| (x * 1000.0).round() / 10.0;
            format!("{} PERFECT · {} GREAT · {} GOOD · {} MISS %, ~{:.1} % acc", pc(p), pc(g), pc(d), pc(m), acc)
        }
    }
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
                self.say("bot [on|off]   the bot plays songs you start (saved + uploaded, no marker)", TEXT_DIM);
                self.say("bot human | perfect | fc | sloppy    how it plays (fc = full combo, no miss)", TEXT_DIM);
                self.say("bot acc <90-100>   about that accuracy  ·  bot mix <P G D M>  shares of each judgement", TEXT_DIM);
                self.say("unlock [on|off]  unlock every paddle + trail style (this session, nothing saved)", TEXT_DIM);
                self.say("status         show what's on", TEXT_DIM);
                self.say("clear          clear this log      ·  Esc closes", TEXT_DIM);
            }
            ("bot", arg) => {
                let rest: Vec<&str> = parts.collect();
                match bot_style(arg, &rest) {
                    Ok(Some(style)) => {
                        self.bot = true;
                        self.bot_mix = style;
                    }
                    Ok(None) => {
                        self.bot = match arg {
                            Some("on") => true,
                            Some("off") => false,
                            _ => !self.bot,
                        };
                    }
                    Err(e) => {
                        self.say(e, CORAL);
                        return;
                    }
                }
                let m = if self.bot { format!("bot ON ({}) — start a song from song select", style_name(self.bot_mix)) } else { "bot off".to_string() };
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
                let bot = if self.bot { format!("on ({})", style_name(self.bot_mix)) } else { "off".into() };
                let m = format!("bot: {bot} · styles: {}", if self.unlock_styles { "all unlocked" } else { "by S-ranks" });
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

#[cfg(test)]
mod tests {
    use super::*;

    fn acc(m: [f32; 4]) -> f32 {
        (m[0] + 0.7 * m[1] + 0.4 * m[2]) / m.iter().sum::<f32>()
    }

    #[test]
    fn accuracy_targets_land() {
        for a in [1.0, 0.99, 0.965, 0.9, 0.8, 0.7, 0.5] {
            let m = mix_for(a);
            assert!((acc(m) - a).abs() < 0.005, "{a}: {m:?} gives {}", acc(m));
            assert!(m.iter().all(|x| *x >= 0.0));
        }
        assert_eq!(mix_for(1.0), [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn styles_parse() {
        assert_eq!(bot_style(Some("perfect"), &[]), Ok(Some(Some([1.0, 0.0, 0.0, 0.0]))));
        assert_eq!(bot_style(Some("human"), &[]), Ok(Some(None)));
        assert_eq!(bot_style(Some("on"), &[]), Ok(None));
        assert_eq!(bot_style(Some("mix"), &["50", "50", "0", "0"]), Ok(Some(Some([0.5, 0.5, 0.0, 0.0]))));
        assert!(bot_style(Some("mix"), &["1", "2"]).is_err());
        assert!(bot_style(Some("acc"), &["120"]).is_err());
        assert!(bot_style(Some("wobbly"), &[]).is_err());
        assert_eq!(bot_style(Some("fc"), &[]).unwrap().unwrap().unwrap()[3], 0.0);
    }
}
