//! Credits: pages that snap in line by line (each with a soft tick), hold, and snap out again,
//! one after the other, ending on THANKS FOR PLAYING. No loop: the last page stays until you
//! leave. → / Space / click: next page, ←: previous, Esc / BACK: main menu.

use crate::app::{Ctx, Scene};
use crate::gfx::draw::{self, Align, F};
use crate::input::is_key_pressed;
use crate::sfx::Sfx;
use crate::ui;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

const STUDIO: &str = "My Unpaid Intern Games";

enum Line {
    Logo,
    /// Small caps label above a block (the role).
    Role(String),
    /// Thin, big: the names.
    Name(String),
    /// A plain line.
    Text(String),
    /// Dim small print.
    Small(String),
    Gap(f32),
}

impl Line {
    fn h(&self) -> f32 {
        match self {
            Line::Logo => 230.0,
            Line::Role(_) => 30.0,
            Line::Name(_) => 64.0,
            Line::Text(_) => 36.0,
            Line::Small(_) => 26.0,
            Line::Gap(h) => *h,
        }
    }
    fn visible(&self) -> bool {
        !matches!(self, Line::Gap(_))
    }
}

struct Page {
    lines: Vec<Line>,
    /// Seconds it stays before the next one comes.
    hold: f32,
}

pub struct Credits {
    pages: Vec<Page>,
    page: usize,
    /// Time on the current page; negative while the previous page is still leaving.
    t: f32,
    /// The page leaving (index, time since it started leaving).
    leaving: Option<(usize, f32)>,
    /// Lines of the current page that already ticked in.
    ticked: usize,
    back: bool,
    next_click: bool,
}

/// How long a page takes to leave.
const OUT: f32 = 0.32;
/// Delay between lines coming in.
const STAGGER: f32 = 0.07;

impl Credits {
    pub fn new(ctx: &mut Ctx) -> Credits {
        let both = "Liliya & Jannik".to_string();
        let mut pages = vec![
            Page {
                lines: vec![
                    Line::Logo,
                    Line::Gap(30.0),
                    Line::Role(t!("core.credits.a_game_by").into()),
                    Line::Name(STUDIO.into()),
                    Line::Gap(10.0),
                    Line::Small(format!("© 2026 {STUDIO}. {}", t!("ui.credits.rights"))),
                ],
                hold: 4.5,
            },
            Page {
                lines: vec![
                    Line::Role(t!("ui.credits.game_design").into()),
                    Line::Name(both.clone()),
                    Line::Gap(26.0),
                    Line::Role(t!("ui.credits.programming").into()),
                    Line::Name("Liliya".into()),
                    Line::Gap(26.0),
                    Line::Role(t!("ui.credits.level_design").into()),
                    Line::Name("Jannik".into()),
                    Line::Small(t!("ui.credits.with", name = "Liliya")),
                ],
                hold: 5.0,
            },
            Page {
                lines: vec![
                    Line::Role(t!("ui.credits.direction").into()),
                    Line::Name(both.clone()),
                    Line::Gap(26.0),
                    Line::Role(t!("ui.credits.art").into()),
                    Line::Name(both.clone()),
                    Line::Gap(26.0),
                    Line::Role(t!("core.credits.sound").into()),
                    Line::Name(both.clone()),
                    Line::Gap(26.0),
                    Line::Role(t!("ui.credits.testing").into()),
                    Line::Name(both),
                ],
                hold: 5.0,
            },
        ];
        // Music: a page per eight songs.
        // Each with its licence line where the song has one (CC BY asks for it).
        let songs: Vec<(String, String)> = ctx.lib.songs.iter().map(|s| (format!("{} — {}", s.meta.artist, s.meta.title), s.meta.credit.clone())).collect();
        for chunk in songs.chunks(6) {
            let mut lines = vec![Line::Role(t!("core.credits.music").into()), Line::Gap(14.0)];
            for (name, credit) in chunk {
                lines.push(Line::Text(name.clone()));
                if !credit.is_empty() {
                    lines.push(Line::Small(credit.clone()));
                }
            }
            pages.push(Page { lines, hold: 3.0 + chunk.len() as f32 * 0.45 });
        }
        pages.extend([
            Page {
                lines: vec![
                    Line::Role(t!("core.credits.sound").into()),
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
                ],
                hold: 6.0,
            },
            Page {
                lines: vec![
                    Line::Role(t!("core.credits.type").into()),
                    Line::Text("Exo 2 — Natanael Gama".into()),
                    Line::Text("M PLUS 1p — M+ FONTS Project".into()),
                    Line::Text("Dela Gothic One — artakana".into()),
                    Line::Text("Share Tech Mono — Carrois Apostrophe · JetBrains Mono — JetBrains".into()),
                    Line::Small("SIL Open Font License".into()),
                    Line::Gap(30.0),
                    Line::Role(t!("core.credits.icons").into()),
                    Line::Text("Game Icons · Cursor Pack · Input Prompts — Kenney (kenney.nl)".into()),
                    Line::Small("CC0".into()),
                    Line::Gap(30.0),
                    Line::Role(t!("core.credits.built_with").into()),
                    Line::Text("Rust · macroquad · cpal · symphonia · rustfft · serde".into()),
                    Line::Small(t!("core.credits.video", lib = "OpenH264 (Cisco, BSD)")),
                ],
                hold: 6.0,
            },
            Page { lines: vec![Line::Logo, Line::Gap(20.0), Line::Name(t!("core.credits.thanks").into()), Line::Small(STUDIO.into())], hold: f32::INFINITY },
        ]);
        super::title::ensure_menu_music(ctx);
        Credits { pages, page: 0, t: 0.0, leaving: None, ticked: 0, back: false, next_click: false }
    }

    fn go_to(&mut self, ctx: &mut Ctx, page: usize) {
        if page == self.page || page >= self.pages.len() {
            return;
        }
        ctx.play(Sfx::UiSwipe);
        self.leaving = Some((self.page, 0.0));
        self.page = page;
        self.t = -OUT * 0.6;
        self.ticked = 0;
    }

    /// When line `i` of a page starts coming in.
    fn line_start(page: &Page, i: usize) -> f32 {
        page.lines[..i].iter().filter(|l| l.visible()).count() as f32 * STAGGER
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
        super::title::ensure_menu_music(ctx);
        self.t += ctx.dt;
        if let Some((_, lt)) = &mut self.leaving {
            *lt += ctx.dt;
            if *lt > OUT {
                self.leaving = None;
            }
        }
        // A soft tick as each line lands, rising down the page.
        let page = &self.pages[self.page];
        let vis: Vec<usize> = (0..page.lines.len()).filter(|i| page.lines[*i].visible()).collect();
        while self.ticked < vis.len() && self.t >= Self::line_start(page, vis[self.ticked]) + 0.05 {
            ctx.hover_sfx(self.ticked);
            self.ticked += 1;
        }
        if std::mem::take(&mut self.back) || is_key_pressed(KeyCode::Escape) {
            if !self.back {
                ctx.play(Sfx::UiBack);
            }
            return Some(Box::new(super::title::Title::with_selection(ctx, 5)));
        }
        let last = self.pages.len() - 1;
        let next = std::mem::take(&mut self.next_click) || is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Enter);
        if next && self.page < last {
            self.go_to(ctx, self.page + 1);
        } else if is_key_pressed(KeyCode::Left) && self.page > 0 {
            self.go_to(ctx, self.page - 1);
        } else if self.page < last && self.t > self.pages[self.page].hold {
            self.go_to(ctx, self.page + 1);
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = super::menu_look(ctx, 0);
        ctx.stage.draw(&ctx.gfx, &look);
        super::shell::decor(ctx, 0.8);
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        // A dark veil so the type reads over the stage.
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.55));
        if let Some((i, lt)) = self.leaving {
            self.draw_page(ctx, i, None, Some(lt / OUT));
        }
        self.draw_page(ctx, self.page, Some(self.t), None);

        // Page markers: small diamonds, the current one lit.
        let n = self.pages.len();
        let acc = ctx.stage.accent;
        for i in 0..n {
            let x = vw / 2.0 + (i as f32 - (n as f32 - 1.0) / 2.0) * 26.0;
            let on = i == self.page;
            draw::diamond(vec2(x, vh - 70.0), if on { 7.0 } else { 4.5 }, if on { acc } else { alpha(TEXT_DIM, 0.6) });
        }
        if super::shell::back_button(ctx, 1.0) {
            self.back = true;
        }
        let hints: Vec<(&str, &str)> = if self.page + 1 < n { vec![("←  →", t!("ui.credits.pages")), ("ESC", t!("ui.back"))] } else { vec![("ESC", t!("ui.back"))] };
        ui::hint_bar(&ctx.gfx, vw - 60.0, vh - 34.0, &hints);
        // Click anywhere (but BACK) for the next page.
        if ctx.ui.pressed && !ctx.ui.consumed && ctx.ui.mouse.y < vh - 90.0 {
            ctx.ui.consumed = true;
            self.next_click = true;
        }
    }
}

impl Credits {
    /// `t_in`: time since the page started coming in; `out`: 0..1 while it leaves.
    fn draw_page(&self, ctx: &Ctx, i: usize, t_in: Option<f32>, out: Option<f32>) {
        let page = &self.pages[i];
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let (acc, acc2) = (ctx.stage.accent, ctx.stage.accent2);
        let beat = ctx.beat();
        let total: f32 = page.lines.iter().map(|l| l.h()).sum();
        let mut y = (vh - total) / 2.0 - 20.0;
        let cx = vw / 2.0;
        let fit = |f: F, s: &str, size: f32, tr: f32| draw::fit(g, f, s, size, tr, vw - 120.0);
        let mut k_vis = 0usize;
        for (li, l) in page.lines.iter().enumerate() {
            let h = l.h();
            let mid = y + h / 2.0;
            y += h;
            if !l.visible() {
                continue;
            }
            // In: each line rises into place with a little overshoot. Out: they lift away and
            // fade, top lines first.
            let (a, dy, sc) = match (t_in, out) {
                (Some(t), _) => {
                    let k = clamp01((t - Self::line_start(page, li)) / 0.42);
                    if k <= 0.0 {
                        k_vis += 1;
                        continue;
                    }
                    (clamp01(k * 2.2), (1.0 - ease_out_back(k)) * 34.0, 0.96 + 0.04 * ease_out_back(k))
                }
                (None, Some(o)) => {
                    let k = clamp01(o * 1.6 - k_vis as f32 * 0.05);
                    (1.0 - ease_in_cubic(k), -ease_in_cubic(k) * 40.0, 1.0)
                }
                _ => (1.0, 0.0, 1.0),
            };
            k_vis += 1;
            let my = mid + dy;
            match l {
                Line::Logo => crate::logo::draw_logo(g, 0, vec2(cx, my), (if g.mobile_ui { 0.42 } else { 0.5 }) * sc, a, ctx.time, beat.pulse, acc, acc2),
                Line::Role(s) => {
                    let s = fit(F::UiBold, s, 15.0, 0.42);
                    let w = draw::measure(g, F::UiBold, &s, 15.0, 0.42);
                    draw::diamond(vec2(cx - w / 2.0 - 16.0, my), 4.0, alpha(acc, a));
                    draw::diamond(vec2(cx + w / 2.0 + 16.0, my), 4.0, alpha(acc, a));
                    draw::text_t(g, F::UiBold, &s, cx, my, 15.0, 0.42, alpha(acc, a), Align::Center);
                }
                Line::Name(s) => draw::text_t(g, F::Light, &fit(F::Light, s, 54.0 * sc, 0.0), cx, my, 54.0 * sc, 0.0, alpha(WHITE, a), Align::Center),
                Line::Text(s) => draw::text_t(g, F::UiSemi, &fit(F::UiSemi, s, 24.0, 0.03), cx, my, 24.0, 0.03, alpha(TEXT, a), Align::Center),
                Line::Small(s) => draw::text_t(g, F::Ui, &fit(F::Ui, s, 16.0, 0.06), cx, my, 16.0, 0.06, alpha(TEXT_DIM, a), Align::Center),
                Line::Gap(_) => {}
            }
        }
    }
}
