//! Credits: a slow, music-driven scroll.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::ui;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_down;

enum Line {
    Logo,
    Head(String),
    Big(String),
    Text(String),
    Small(String),
    Gap(f32),
}

pub struct Credits {
    lines: Vec<Line>,
    scroll: f32,
    back: bool,
}

impl Credits {
    pub fn new(ctx: &mut Ctx) -> Credits {
        let mut lines = vec![
            Line::Gap(420.0),
            Line::Logo,
            Line::Gap(150.0),
            Line::Head(t!("core.credits.a_game_by").into()),
            Line::Big("LILIYA".into()),
            Line::Small("klokwark.com".into()),
            Line::Gap(110.0),
            Line::Head(t!("core.credits.design").into()),
            Line::Text("Liliya".into()),
            Line::Gap(110.0),
            Line::Head(t!("core.credits.music").into()),
        ];
        for s in &ctx.lib.songs {
            lines.push(Line::Text(format!("{} — {}", s.meta.artist, s.meta.title)));
            if !s.meta.credit.is_empty() {
                lines.push(Line::Small(s.meta.credit.clone()));
            }
            if !s.meta.source.is_empty() {
                lines.push(Line::Small(s.meta.source.clone()));
            }
            lines.push(Line::Gap(26.0));
        }
        lines.extend([
            Line::Gap(90.0),
            Line::Head(t!("core.credits.sound").into()),
            Line::Text(t!("core.credits.sound_line").into()),
            Line::Gap(18.0),
            Line::Small(t!("core.credits.freesound").into()),
            Line::Small("Tennis smash — gprosser · quick woosh — florianreichelt".into()),
            Line::Small("Whoosh stereo light — xkeril · Sliding Trailer Woosh — qubodup".into()),
            Line::Small("Distorted Whoosh Impactful — SoundEffectsForAll".into()),
            Line::Small("Noisy air whoosh — pryanic · Cinematic Woosh SFX-010 — AudioPapkin".into()),
            Line::Small("UI & game sounds — steaq · CS279 · Rob_Marion · KieranKeegan · Rudmer_Rotteveel".into()),
            Line::Small("Jofae · GameAudio · NoisyRedFox · jeckkech · suntemple".into()),
            Line::Gap(18.0),
            Line::Small(t!("core.credits.iowa_1").into()),
            Line::Small(t!("core.credits.iowa_2").into()),
            Line::Small(t!("core.credits.drums", authors = "phoenix1291 · Spring Spring")),
            Line::Gap(110.0),
            Line::Head(t!("core.credits.type").into()),
            Line::Text("Kanit — Cadson Demak".into()),
            Line::Text("Chakra Petch — Cadson Demak".into()),
            Line::Text("Share Tech Mono — Carrois Apostrophe".into()),
            Line::Text("Exo 2 — Natanael Gama".into()),
            Line::Text("JetBrains Mono — JetBrains".into()),
            Line::Text("M PLUS 1p — M+ FONTS Project".into()),
            Line::Text("Dela Gothic One — artakana".into()),
            Line::Small("SIL Open Font License".into()),
            Line::Gap(110.0),
            Line::Head(t!("core.credits.icons").into()),
            Line::Text("Game Icons — Kenney (kenney.nl)".into()),
            Line::Text("Cursor Pack — Kenney (kenney.nl)".into()),
            Line::Text("Input Prompts — Kenney (kenney.nl)".into()),
            Line::Small("CC0".into()),
            Line::Gap(110.0),
            Line::Head(t!("core.credits.built_with").into()),
            Line::Text("Rust · macroquad · cpal · symphonia · rustfft · serde".into()),
            Line::Small(t!("core.credits.video", lib = "OpenH264 (Cisco, BSD)")),
            Line::Gap(220.0),
            Line::Big(t!("core.credits.thanks").into()),
            Line::Gap(600.0),
        ]);
        super::title::ensure_menu_music(ctx);
        Credits { lines, scroll: 0.0, back: false }
    }
}

impl Scene for Credits {
    fn mobile_ui(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "credits"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let speed = if is_key_down(KeyCode::Space) || is_key_down(KeyCode::Down) { 420.0 } else { 70.0 };
        self.scroll += ctx.dt * speed - ctx.ui.wheel * 40.0;
        self.scroll = self.scroll.max(0.0);
        super::title::ensure_menu_music(ctx);
        if std::mem::take(&mut self.back) {
            return Some(Box::new(super::title::Title::with_selection(ctx, 5)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let beat = ctx.beat();
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        let acc2 = ctx.stage.accent2;
        let mut y = -self.scroll;
        let total: f32 = self
            .lines
            .iter()
            .map(|l| match l {
                Line::Logo => 260.0,
                Line::Head(_) => 44.0,
                Line::Big(_) => 86.0,
                Line::Text(_) => 40.0,
                Line::Small(_) => 26.0,
                Line::Gap(h) => *h,
            })
            .sum();
        if self.scroll > total {
            self.scroll = 0.0;
        }
        let g = &ctx.gfx;
        let cx = vw / 2.0;
        for l in &self.lines {
            let h = match l {
                Line::Logo => 260.0,
                Line::Head(_) => 44.0,
                Line::Big(_) => 86.0,
                Line::Text(_) => 40.0,
                Line::Small(_) => 26.0,
                Line::Gap(h) => *h,
            };
            let mid = y + h / 2.0;
            // Fade near the edges.
            let a = clamp01(mid / 160.0).min(clamp01((vh - mid) / 160.0));
            if mid > -200.0 && mid < vh + 200.0 && a > 0.0 {
                // Phones (phone canvas): a bit bigger, and every line fits the width.
                let ph = if g.mobile_ui { 1.25 } else { 1.0 };
                let fit = |f: F, s: &str, size: f32, tr: f32| draw::fit(g, f, s, size, tr, vw - 56.0);
                match l {
                    Line::Logo => crate::logo::draw_logo(g, 0, vec2(cx, mid), if g.mobile_ui { 0.42 } else { 0.55 }, 1.0, ctx.time, beat.pulse, acc, acc2),
                    Line::Head(s) => draw::text_t(g, F::UiBold, &fit(F::UiBold, s, 16.0 * ph, 0.5), cx, mid, 16.0 * ph, 0.5, alpha(acc, a), Align::Center),
                    Line::Big(s) => draw::text_stroke(g, F::Hero, &fit(F::Hero, s, 64.0, 0.02), cx, mid, 64.0, 0.02, alpha(WHITE, a), alpha(scale_rgb(acc, 0.3), a), 2.5, Align::Center),
                    Line::Text(s) => draw::text_t(g, F::UiSemi, &fit(F::UiSemi, s, 26.0, 0.04), cx, mid, 26.0, 0.04, alpha(TEXT, a), Align::Center),
                    Line::Small(s) => draw::text_t(g, F::Ui, &fit(F::Ui, s, 16.0 * ph, 0.08), cx, mid, 16.0 * ph, 0.08, alpha(TEXT_DIM, a), Align::Center),
                    Line::Gap(_) => {}
                }
            }
            y += h;
        }
        if ui::esc_back(&mut ctx.ui, &ctx.gfx, t!("core.common.back")) {
            self.back = true;
        }
        ui::hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &[("SPACE", t!("core.credits.fast"))]);
    }
}
