//! PLAY: the second menu, in the main menu's look (home.rs in its PLAY mode) while the camera
//! drifts further over the level. OFFICIAL SONGS opens song select, PLAYER SONGS the loading
//! screen that fetches the community's songs (playerload.rs), MULTIPLAYER is coming soon,
//! CONTINUE jumps back into the last song. Esc / BACK: the main menu.

use super::home::{Home, Item, Out};
use super::shell::{self, Bar};
use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::sfx::Sfx;
use macroquad::prelude::*;

pub struct PlayMenu {
    home: Home,
    bar_click: Option<Bar>,
    back: bool,
    flash: Option<(String, f32)>,
}

/// How far the level is pushed right behind this menu (the main menu: 0.17).
pub const SHIFT: f32 = 0.27;

impl PlayMenu {
    pub fn new(ctx: &mut Ctx) -> PlayMenu {
        Self::with(ctx, false)
    }

    /// Back from the player songs: that plate selected.
    pub fn with(ctx: &mut Ctx, player: bool) -> PlayMenu {
        super::title::ensure_menu_music(ctx);
        let has_last = last_song(ctx).is_some();
        PlayMenu { home: Home::play_menu(has_last, player), bar_click: None, back: false, flash: None }
    }

    fn open(&mut self, ctx: &mut Ctx, it: Item) -> Option<Box<dyn Scene>> {
        match it {
            Item::Official => Some(Box::new(super::select::Select::new(ctx))),
            Item::PlayerSongs => Some(Box::new(super::playerload::PlayerLoad::new(ctx))),
            Item::Continue => {
                let (e, d) = last_song(ctx)?;
                match super::game::LoadThenPlay::song(ctx, &e, d) {
                    Some(s) => {
                        ctx.play(Sfx::Start);
                        ctx.start_loading_music();
                        Some(Box::new(s))
                    }
                    None => {
                        ctx.play(Sfx::UiError);
                        self.flash = Some((t!("menus.title.song_not_ready").into(), 4.0));
                        None
                    }
                }
            }
            _ => None,
        }
    }
}

/// The last song played and its difficulty, if it's still there.
fn last_song(ctx: &Ctx) -> Option<(crate::song::SongEntry, Difficulty)> {
    let e = ctx.settings.last_song.as_ref().and_then(|id| ctx.lib.find(id)).cloned()?;
    let d = ctx.settings.last_difficulty.min(4);
    let d = if e.charts.get(d).is_some_and(|c| c.is_some()) { d } else { d.min(3) };
    e.charts[d]?;
    Some((e, Difficulty::from_index(d)))
}

impl Scene for PlayMenu {
    fn name(&self) -> &'static str {
        "playmenu"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        super::title::ensure_menu_music(ctx);
        super::world::tick(ctx);
        shell::ease_world(ctx, SHIFT);
        if let Some((_, t)) = &mut self.flash {
            *t -= ctx.dt;
            if *t <= 0.0 {
                self.flash = None;
            }
        }
        if std::mem::take(&mut self.back) {
            return Some(Box::new(super::title::Title::with_selection(ctx, 0)));
        }
        if let Some(b) = self.bar_click.take() {
            match b {
                Bar::Home => return Some(Box::new(super::title::Title::with_selection(ctx, 0))),
                Bar::Settings => return Some(Box::new(super::settings::SettingsScene::new(ctx))),
                Bar::Friends => return Some(Box::new(super::friends::Friends::new(ctx))),
                Bar::Account if matches!(ctx.account.status, crate::online::Status::LoggedOut | crate::online::Status::Idle) => return Some(Box::new(super::login::Login::new(ctx))),
                Bar::Account => return Some(Box::new(super::settings::SettingsScene::new(ctx))),
                Bar::Prev => shell::skip_song(ctx, -1),
                Bar::Next => shell::skip_song(ctx, 1),
                Bar::PlayPause => shell::toggle_music(ctx),
            }
        }
        match self.home.update(ctx)? {
            Out::Open(it) => self.open(ctx, it),
            Out::Back => Some(Box::new(super::title::Title::with_selection(ctx, 0))),
        }
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = super::menu_look(ctx, 0);
        ctx.stage.draw(&ctx.gfx, &look);
        super::world::render(ctx);
        if super::world::ready(ctx) < 1.0 {
            shell::decor(ctx, 1.0);
        }
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        super::world::draw(ctx, ctx.shell.world_shift);
        self.home.draw(ctx, 0, None);
        if let Some(b) = shell::topbar(ctx, self.home.chrome(), t!("ui.bar.play")) {
            if !self.home.leaving() {
                self.bar_click = Some(b);
            }
        }
        if shell::back_button(ctx, self.home.chrome()) && !self.home.leaving() {
            self.back = true;
        }
        if let Some((m, t)) = &self.flash {
            use crate::gfx::draw::{self, Align, F};
            use crate::ui::theme::*;
            use crate::util::*;
            draw::text_t(&ctx.gfx, F::UiBold, m, vw / 2.0, vh - 150.0, 15.0, 0.2, alpha(AMBER, clamp01(*t / 0.4)), Align::Center);
        }
    }
}
