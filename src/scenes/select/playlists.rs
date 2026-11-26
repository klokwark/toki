//! PLAYLISTS tab: the grid of playlist tiles (Your playlists · Featured · Genres · Moods), the
//! header of an opened playlist, editing own playlists, the add-to-playlist picker and the
//! small name / delete dialogs.

use super::*;
use crate::online::types::{Playlist, FAVORITES};

/// One tile of the grid: a playlist, or the "+ NEW PLAYLIST" tile (None).
pub(super) struct Tile {
    pub section: &'static str,
    pub pl: Option<Playlist>,
}

const TILE_W: f32 = 196.0;
const TILE_GAP: f32 = 24.0;
const NAME_MAX: usize = 60;

impl Select {
    /// Tiles in grid order, filtered by the search box.
    pub(super) fn tiles(&self, ctx: &Ctx) -> Vec<Tile> {
        let q = view::fold(self.q_applied.trim());
        let hit = |p: &Playlist| q.is_empty() || view::fold(&p.title).contains(&q);
        let idx = &ctx.online.playlists.index;
        let mut out = Vec::new();
        let sections: [(&'static str, &dyn Fn(&Playlist) -> bool); 4] =
            [("own", &|p: &Playlist| p.is_own()), ("featured", &|p: &Playlist| p.kind == "curated"), ("genres", &|p: &Playlist| p.kind == "genre"), ("moods", &|p: &Playlist| p.kind == "mood")];
        for (name, pick) in sections {
            for p in idx.iter().filter(|p| pick(p) && hit(p)) {
                out.push(Tile { section: name, pl: Some(p.clone()) });
            }
            if name == "own" && ctx.account.token().is_some() && q.is_empty() {
                out.push(Tile { section: name, pl: None });
            }
        }
        out
    }

    /// The playlist the grid selection / the open playlist points at.
    pub(super) fn focused_playlist(&self, ctx: &Ctx) -> Option<Playlist> {
        match &self.open_pl {
            Some(id) => ctx.online.playlists.find(id).cloned().or_else(|| ctx.online.playlists.opened.get(id).map(|d| d.playlist.clone())),
            None => self.tiles(ctx).into_iter().nth(self.grid_sel).and_then(|t| t.pl),
        }
    }

    /// Edits need the session online; otherwise a toast says why.
    fn can_edit(ctx: &mut Ctx) -> Option<crate::online::api::Token> {
        match (ctx.account.status, ctx.account.token().cloned()) {
            (Status::Online, Some(t)) => Some(t),
            (Status::Offline, _) => {
                ctx.online.toast(t!("menus.select.pl.toast_offline"), false);
                ctx.play(Sfx::UiError);
                None
            }
            _ => {
                ctx.online.toast(t!("menus.select.pl.toast_login"), false);
                ctx.play(Sfx::UiError);
                None
            }
        }
    }

    fn open_playlist(&mut self, ctx: &mut Ctx, id: &str) {
        self.open_pl = Some(id.to_string());
        ctx.online.playlists.open(id, ctx.account.token(), ctx.time as f64, false);
        self.filters = Filters::default();
        self.q_edit.clear();
        self.q_applied.clear();
        self.sel = 0;
        self.scroll = 0.0;
        self.rebuild(ctx);
        ctx.play(Sfx::UiSelect);
    }

    pub(super) fn playlist_act(&mut self, ctx: &mut Ctx, a: Act) {
        match a {
            Act::Tile(i) => match self.tiles(ctx).into_iter().nth(i) {
                Some(Tile { pl: Some(p), .. }) => {
                    self.grid_sel = i;
                    self.open_playlist(ctx, &p.id);
                }
                Some(Tile { pl: None, .. }) => self.playlist_act(ctx, Act::NewPlaylist),
                None => {}
            },
            Act::NewPlaylist => {
                if Self::can_edit(ctx).is_some() {
                    self.open_dialog(ctx, DialogKind::NewPlaylist(None), String::new());
                }
            }
            Act::ClosePlaylist => {
                self.open_pl = None;
                self.q_edit.clear();
                self.q_applied.clear();
                self.filters = Filters::default();
                self.rebuild(ctx);
            }
            Act::Rename => {
                let Some(p) = self.focused_playlist(ctx).filter(|p| p.kind == "user") else { return };
                if Self::can_edit(ctx).is_some() {
                    self.open_dialog(ctx, DialogKind::Rename(p.id.clone()), p.title.clone());
                }
            }
            Act::Delete => {
                let Some(p) = self.focused_playlist(ctx).filter(|p| p.kind == "user") else { return };
                if Self::can_edit(ctx).is_some() {
                    self.open_dialog(ctx, DialogKind::Delete(p.id.clone()), p.title.clone());
                }
            }
            Act::Public => {
                let Some(p) = self.focused_playlist(ctx).filter(|p| p.is_own()) else { return };
                if let Some(t) = Self::can_edit(ctx) {
                    let on = !p.is_public.unwrap_or(false);
                    ctx.online.playlists.set_public(&p.id, on, &t);
                    ctx.online.toast(if on { t!("menus.select.pl.toast_public", name = p.title) } else { t!("menus.select.pl.toast_hidden", name = p.title) }, true);
                    ctx.play(Sfx::UiToggle);
                }
            }
            Act::RemoveSong(i) => {
                let Some(id) = self.open_pl.clone() else { return };
                if !ctx.online.playlists.find(&id).map(|p| p.is_own()).unwrap_or(false) {
                    return;
                }
                let Some(e) = self.items.get(i).cloned() else { return };
                if let Some(t) = Self::can_edit(ctx) {
                    let r = self.remote_of(ctx, &e);
                    if id == FAVORITES {
                        ctx.online.playlists.set_favorite(&e.id, false, r, Some(&t));
                    } else {
                        ctx.online.playlists.set_song(&id, r, false, &t);
                    }
                    ctx.play(Sfx::UiBack);
                    self.rebuild(ctx);
                }
            }
            Act::MoveSong(i, dir) => {
                let Some(id) = self.open_pl.clone() else { return };
                if !ctx.online.playlists.find(&id).map(|p| p.is_own()).unwrap_or(false) {
                    return;
                }
                // Reordering works on the playlist order (no sort / search / filters on top).
                if self.sort != view::SORT_DEFAULT || self.filters.active() || !self.q_applied.is_empty() {
                    ctx.online.toast(t!("menus.select.pl.toast_reorder"), false);
                    ctx.play(Sfx::UiError);
                    return;
                }
                if let Some(t) = Self::can_edit(ctx) {
                    if let Some(to) = ctx.online.playlists.move_song(&id, i, dir, &t) {
                        self.rebuild(ctx);
                        self.sel = to;
                        ctx.play(Sfx::UiScroll);
                    }
                }
            }
            Act::DialogOk => self.dialog_ok(ctx),
            Act::DialogCancel => {
                self.dialog = None;
                ctx.ui.focus = 0;
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ grid

    /// Arrows move between tiles (by position), Space / Enter open, N new, R / V / Del edit.
    pub(super) fn grid_keys(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let n = self.grid_rects.len();
        if n > 0 {
            let cur = self.grid_rects[self.grid_sel.min(n - 1)];
            let pick = |dir: (i32, i32)| -> Option<usize> {
                let c = cur.center();
                let mut best: Option<(f32, usize)> = None;
                for (i, r) in self.grid_rects.iter().enumerate() {
                    let d = r.center() - c;
                    let ok = match dir {
                        (1, 0) => d.x > 1.0 && d.y.abs() < 2.0,
                        (-1, 0) => d.x < -1.0 && d.y.abs() < 2.0,
                        (0, 1) => d.y > 1.0,
                        _ => d.y < -1.0,
                    };
                    if ok {
                        // Rows first, then the closest column.
                        let score = if dir.1 != 0 { d.y.abs() * 10.0 + d.x.abs() } else { d.x.abs() };
                        if best.map(|b| score < b.0).unwrap_or(true) {
                            best = Some((score, i));
                        }
                    }
                }
                best.map(|b| b.1)
            };
            let mut to = None;
            if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) {
                to = pick((1, 0)).or(Some((self.grid_sel + 1).min(n - 1)));
            }
            if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) {
                to = pick((-1, 0)).or(Some(self.grid_sel.saturating_sub(1)));
            }
            if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S) {
                to = pick((0, 1));
            }
            if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W) {
                to = pick((0, -1));
            }
            if let Some(t) = to.filter(|t| *t != self.grid_sel) {
                self.grid_sel = t;
                ctx.play(Sfx::UiScroll);
            }
        }
        if is_key_pressed(KeyCode::Space) {
            self.acts.push(Act::Tile(self.grid_sel));
        }
        if is_key_pressed(KeyCode::N) {
            self.acts.push(Act::NewPlaylist);
        }
        if is_key_pressed(KeyCode::R) {
            self.acts.push(Act::Rename);
        }
        if is_key_pressed(KeyCode::V) {
            self.acts.push(Act::Public);
        }
        if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) {
            self.acts.push(Act::Delete);
        }
        None
    }

    /// 2×2 cover collage (local covers when we have the song, else the server image).
    fn collage(&self, ctx: &mut Ctx, p: &Playlist, r: Rect, acc: Color) {
        let mut texs: Vec<Option<Texture2D>> = Vec::new();
        for url in p.covers.iter().take(4) {
            // "/api/downloads/songs/<slug>/cover.png" -> the local cover of <slug>.
            let slug = url.split("/songs/").nth(1).and_then(|s| s.split('/').next()).map(str::to_string);
            let local = slug.and_then(|s| ctx.lib.find(&s).cloned());
            texs.push(match local {
                Some(e) => ctx.cover(&e),
                None => ctx.online.images.get(url),
            });
        }
        let h = (r.w / 2.0).floor();
        let tint = match p.kind.as_str() {
            "favorites" => FUCHSIA,
            "genre" => CYAN,
            "mood" => IRIS,
            "curated" => AMBER,
            _ => acc,
        };
        draw_rectangle(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0, alpha(WHITE, 0.85));
        for i in 0..4 {
            let cell = Rect::new(r.x + (i % 2) as f32 * h, r.y + (i / 2) as f32 * h, h, h);
            match texs.get(i).cloned().flatten() {
                Some(t) => draw_texture_ex(&t, cell.x, cell.y, WHITE, DrawTextureParams { dest_size: Some(vec2(h, h)), ..Default::default() }),
                None => {
                    let k = 0.25 + 0.12 * i as f32;
                    draw_rectangle(cell.x, cell.y, h, h, mix(BG1, tint, k));
                }
            }
        }
        if p.is_favorites() {
            draw_rectangle(r.x, r.y + r.h - 46.0, r.w, 46.0, alpha(BG0, 0.55));
            super::heart(vec2(r.x + 26.0, r.y + r.h - 23.0), 22.0, FUCHSIA, true);
        }
    }

    pub(super) fn draw_grid(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (lx, lw) = Self::geom(ctx);
        let top = 196.0;
        let bottom = ctx.gfx.vh - 130.0;
        let pls = &ctx.online.playlists;
        // Nothing to show yet: loading / failed / offline.
        if !pls.index_loaded {
            let loading = pls.loading_index();
            let err = pls.index_err.clone();
            if loading || err.is_none() {
                // Skeleton tiles.
                let g = &ctx.gfx;
                let cols = ((lw + TILE_GAP) / (TILE_W + TILE_GAP)).floor().max(1.0) as usize;
                let pulse = 0.5 + 0.5 * (ctx.time * 3.0).sin();
                for i in 0..cols.min(8) * 2 {
                    let r = Rect::new(lx + (i % cols) as f32 * (TILE_W + TILE_GAP), top + 40.0 + (i / cols) as f32 * 300.0, TILE_W, TILE_W);
                    draw::chamfer(r, 12.0, alpha(BG2, 0.5 + 0.2 * pulse));
                    draw_rectangle(r.x, r.y + r.h + 18.0, r.w * 0.7, 14.0, alpha(BG2, 0.6));
                }
                draw::text_t(g, F::UiBold, t!("menus.select.pl.loading"), lx, top + 10.0, 14.0, 0.24, TEXT_DIM, Align::Left);
            } else {
                let offline = !Self::online(ctx);
                let g = &ctx.gfx;
                let (head, sub) = if offline { (t!("menus.select.pl.need_online"), t!("menus.select.pl.need_online_sub").to_string()) } else { (t!("menus.select.pl.cant_load"), err.map(|e| e.message()).unwrap_or_default()) };
                let head = draw::fit(g, F::Hero, head, 40.0, 0.0, lw - 40.0);
                let sub = draw::fit(g, F::UiSemi, &sub, 19.0, 0.02, lw - 40.0);
                draw::text_t(g, F::Hero, &head, lx + 30.0, top + 90.0, 40.0, 0.0, TEXT, Align::Left);
                draw::text_t(g, F::UiSemi, &sub, lx + 32.0, top + 136.0, 19.0, 0.02, TEXT_DIM, Align::Left);
                if !offline && ctx.ui.button(&ctx.gfx, "pl_retry", Rect::new(lx + 30.0, top + 170.0, 220.0, 54.0), t!("menus.retry"), true) {
                    ctx.online.playlists.refresh(ctx.account.token(), ctx.time as f64, true);
                }
            }
            self.grid_rects.clear();
            return;
        }
        let tiles = self.tiles(ctx);
        if tiles.is_empty() {
            let g = &ctx.gfx;
            let q = crate::i18n::upper(self.q_applied.trim());
            let head = draw::fit(g, F::Hero, &t!("menus.select.pl.no_match", q = q), 40.0, 0.0, lw - 40.0);
            draw::text_t(g, F::Hero, &head, lx + 30.0, top + 90.0, 40.0, 0.0, TEXT, Align::Left);
            let bw = (draw::measure(g, F::UiBold, t!("menus.select.pl.clear_search"), 54.0 * 0.4, 0.14) + 70.0).max(260.0);
            if ctx.ui.button(&ctx.gfx, "pl_clearq", Rect::new(lx + 30.0, top + 130.0, bw, 54.0), t!("menus.select.pl.clear_search"), true) {
                self.acts.push(Act::ClearSearch);
            }
            self.grid_rects.clear();
            return;
        }
        self.grid_sel = self.grid_sel.min(tiles.len() - 1);
        // Layout: sections of tile rows.
        let cols = ((lw + TILE_GAP) / (TILE_W + TILE_GAP)).floor().max(1.0) as usize;
        let tile_h = TILE_W + 62.0;
        let mut rects = Vec::with_capacity(tiles.len());
        let mut heads: Vec<(f32, &'static str)> = Vec::new();
        let mut y = 0.0;
        let mut col = 0;
        let mut last = "";
        for t in &tiles {
            if t.section != last {
                if !last.is_empty() {
                    y += tile_h + 16.0;
                }
                heads.push((y, t.section));
                y += 40.0;
                col = 0;
                last = t.section;
            } else if col == cols {
                col = 0;
                y += tile_h + 10.0;
            }
            rects.push(Rect::new(lx + col as f32 * (TILE_W + TILE_GAP), y, TILE_W, tile_h));
            col += 1;
        }
        let content_h = y + tile_h;
        // Keep the selected tile in view.
        let sel_r = rects[self.grid_sel];
        let view_h = bottom - top;
        if sel_r.y - self.grid_scroll + sel_r.h > view_h {
            self.grid_scroll = sel_r.y + sel_r.h - view_h + 10.0;
        }
        if sel_r.y - 40.0 < self.grid_scroll {
            self.grid_scroll = (sel_r.y - 40.0).max(0.0);
        }
        self.grid_scroll = self.grid_scroll.clamp(0.0, (content_h - view_h).max(0.0));
        let off = top - self.grid_scroll;
        self.grid_rects = rects.iter().map(|r| Rect::new(r.x, r.y + off, r.w, r.h)).collect();
        let fade_at = |y: f32| clamp01(((y - (top - 30.0)) / 40.0).min((bottom - y) / 40.0));
        for (hy, name) in heads {
            let y = hy + off + 12.0;
            if y > top - 20.0 && y < bottom {
                let name = match name {
                    "own" => t!("menus.select.pl.sec_own"),
                    "featured" => t!("menus.select.pl.sec_featured"),
                    "genres" => t!("menus.select.pl.sec_genres"),
                    _ => t!("menus.select.pl.sec_moods"),
                };
                ui::header(&ctx.gfx, lx, y, lw, name, alpha(acc, fade_at(y)));
            }
        }
        if ctx.online.playlists.stale && !Self::online(ctx) {
            draw::text_t(&ctx.gfx, F::UiBold, t!("menus.select.pl.offline_saved"), lx + lw, 180.0, 12.0, 0.24, AMBER, Align::Right);
        }
        let k_in = ease_out_cubic(clamp01(self.intro * 2.0));
        for (i, t) in tiles.iter().enumerate() {
            let r = self.grid_rects[i];
            if r.y < top - 12.0 || r.y + r.h > bottom + 4.0 {
                continue;
            }
            let fade = fade_at(r.y + 60.0).min(fade_at(r.y + r.h - 40.0).max(0.3)) * k_in;
            let cover = Rect::new(r.x, r.y, TILE_W, TILE_W);
            let over = r.contains(ctx.ui.mouse) && r.y > top - 40.0;
            let selected = i == self.grid_sel;
            if over {
                ctx.ui.hot = ui::id(&format!("tile{i}"));
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    if selected {
                        self.acts.push(Act::Tile(i));
                    } else {
                        self.grid_sel = i;
                        ctx.ui.sounds.push(Sfx::UiScroll);
                    }
                }
            }
            let lift = if selected { 6.0 } else if over { 3.0 } else { 0.0 };
            let cover = Rect::new(cover.x, cover.y - lift, cover.w, cover.h);
            match &t.pl {
                Some(p) => {
                    self.collage(ctx, p, cover, acc);
                    let g = &ctx.gfx;
                    let title = draw::fit(g, F::UiBold, &crate::i18n::upper(&p.title), 18.0, 0.06, TILE_W);
                    draw::text_t(g, F::UiBold, &title, r.x, r.y + TILE_W + 24.0 - lift, 18.0, 0.06, alpha(if selected { WHITE } else { TEXT }, fade), Align::Left);
                    let mut sub = tn!("menus.select.pl.n_songs", p.song_count);
                    if p.kind == "user" || p.is_favorites() {
                        if p.is_public == Some(true) {
                            sub += &format!(" · {}", t!("menus.select.pl.on_profile_lower"));
                        }
                    } else if let Some(o) = p.owner.as_ref().filter(|_| p.kind == "user") {
                        sub += &format!(" · @{}", o.username);
                    }
                    let sub = draw::fit(g, F::UiSemi, &sub, 14.0, 0.04, TILE_W);
                    draw::text_t(g, F::UiSemi, &sub, r.x, r.y + TILE_W + 46.0 - lift, 14.0, 0.04, alpha(TEXT_DIM, fade), Align::Left);
                }
                None => {
                    let g = &ctx.gfx;
                    draw::chamfer(cover, 14.0, alpha(mix(BG1, acc, if over { 0.25 } else { 0.12 }), 0.9 * fade));
                    draw::chamfer_line(cover, 14.0, 1.5, alpha(acc, 0.7 * fade));
                    super::glyph(cover.center(), 46.0, super::Glyph::Plus, alpha(WHITE, fade));
                    let head = draw::fit(g, F::UiBold, t!("menus.select.pl.new_playlist"), 18.0, 0.06, TILE_W);
                    draw::text_t(g, F::UiBold, &head, r.x, r.y + TILE_W + 24.0 - lift, 18.0, 0.06, alpha(TEXT, fade), Align::Left);
                    draw::text_t(g, F::UiSemi, t!("menus.select.pl.press_n"), r.x, r.y + TILE_W + 46.0 - lift, 14.0, 0.04, alpha(TEXT_DIM, fade), Align::Left);
                }
            }
            if selected {
                // Keyboard focus ring.
                draw::chamfer_line(Rect::new(cover.x - 9.0, cover.y - 9.0, cover.w + 18.0, cover.h + 18.0), 14.0, 2.5, alpha(WHITE, 0.9 * fade));
                draw::sparkle(vec2(cover.x + cover.w + 2.0, cover.y - 2.0), 12.0, ctx.time, alpha(WHITE, fade));
            }
        }
    }

    // ------------------------------------------------------------ opened playlist

    pub(super) fn draw_playlist_header(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (lx, lw) = Self::geom(ctx);
        let Some(id) = self.open_pl.clone() else { return };
        let p = self.focused_playlist(ctx);
        let loading = ctx.online.playlists.loading(&id);
        let y = 208.0;
        let title = p.as_ref().map(|p| crate::i18n::upper(&p.title)).unwrap_or_else(|| t!("menus.select.pl.playlist").into());
        let count = p.as_ref().map(|p| p.song_count).unwrap_or(self.items.len() as u64);
        // ◂ back.
        let br = Rect::new(lx - 6.0, y - 22.0, 40.0, 44.0);
        let over = br.contains(ctx.ui.mouse);
        if over {
            ctx.ui.hot = ui::id("pl_back");
            if ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.acts.push(Act::ClosePlaylist);
                ctx.ui.sounds.push(Sfx::UiBack);
            }
        }
        let g = &ctx.gfx;
        crate::icons::draw(crate::icons::Icon::Left, vec2(lx + 12.0, y), 30.0, if over { WHITE } else { acc });
        let own = p.as_ref().map(|p| p.is_own()).unwrap_or(false);
        let tools_w = if own { 470.0 } else { 0.0 };
        let head = draw::fit(g, F::Hero, &title, 30.0, 0.02, lw - tools_w - 220.0);
        draw::text_t(g, F::Hero, &head, lx + 34.0, y, 30.0, 0.02, WHITE, Align::Left);
        let hw = draw::measure(g, F::Hero, &head, 30.0, 0.02);
        let mut sub = format!("·  {}", tn!("menus.select.pl.n_songs", count));
        if let Some(o) = p.as_ref().and_then(|p| p.owner.clone()).filter(|_| !own) {
            sub += &format!("  ·  {}", t!("menus.select.pl.by", name = crate::i18n::upper(&o.username)));
        }
        if loading {
            sub += &format!("  ·  {}", t!("menus.select.pl.updating"));
        }
        draw::text_t(g, F::UiBold, &sub, lx + 48.0 + hw, y + 2.0, 15.0, 0.16, TEXT_DIM, Align::Left);
        if let Some(d) = p.as_ref().map(|p| p.description.clone()).filter(|d| !d.is_empty()) {
            let d = draw::fit(g, F::UiSemi, &d, 14.0, 0.02, lw - tools_w - 40.0);
            draw::text_t(g, F::UiSemi, &d, lx + 34.0, y + 26.0, 14.0, 0.02, TEXT_FAINT, Align::Left);
        }
        // Someone else's playlist: report it.
        if let Some(pp) = p.as_ref().filter(|p| p.kind == "user" && !p.is_own()) {
            let rw = (draw::measure(&ctx.gfx, F::UiBold, t!("menus.report"), 36.0 * 0.42, 0.08) + 30.0).max(120.0);
            if !pp.owner.as_ref().is_some_and(|o| crate::scenes::report::is_me(ctx, &o.username)) && ctx.ui.chip(&ctx.gfx, "pl_report", Rect::new(lx + lw - rw, y - 18.0, rw, 36.0), t!("menus.report"), false, CORAL) {
                self.acts.push(Act::Report);
            }
        }
        // Own playlist tools.
        let Some(p) = p.filter(|p| p.is_own()) else { return };
        let online = Self::online(ctx);
        let mut x = lx + lw;
        let fav = p.is_favorites();
        let public = p.is_public.unwrap_or(false);
        let items: Vec<(&str, String, Act, bool)> = vec![
            ("pl_del", t!("menus.delete").into(), Act::Delete, !fav),
            ("pl_ren", t!("menus.rename").into(), Act::Rename, !fav),
            ("pl_pub", if public { t!("menus.select.pl.on_profile").into() } else { t!("menus.select.pl.show_on_profile").into() }, Act::Public, true),
        ];
        for (key, label, act, show) in items {
            if !show {
                continue;
            }
            let on = key == "pl_pub" && public;
            let w = draw::measure(&ctx.gfx, F::UiBold, &label, 15.0, 0.08) + if on { 52.0 } else { 30.0 };
            x -= w;
            let r = Rect::new(x, y - 18.0, w, 36.0);
            if online {
                let col = if key == "pl_del" { CORAL } else { acc };
                let hit = if on { super::glyph_chip(ctx, key, r, &label, super::Glyph::Check, true, col) } else { ctx.ui.chip(&ctx.gfx, key, r, &label, false, col) };
                if hit {
                    self.acts.push(act);
                }
            } else {
                draw::chamfer(r, 6.0, alpha(BG1, 0.6));
                draw::text_t(&ctx.gfx, F::UiBold, &label, r.x + r.w / 2.0, r.y + r.h / 2.0, 14.0, 0.08, TEXT_FAINT, Align::Center);
            }
            x -= 10.0;
        }
        if !online {
            draw::text_t(&ctx.gfx, F::UiBold, t!("menus.select.pl.offline_readonly"), lx + lw, y + 30.0, 12.0, 0.24, AMBER, Align::Right);
        }
    }

    /// Up / down / remove on the selected row of an own playlist.
    pub(super) fn draw_row_tools(&mut self, ctx: &mut Ctx, top: f32, rh: f32) {
        if self.items.is_empty() || !Self::online(ctx) {
            return;
        }
        let acc = ctx.stage.accent;
        let (lx, lw) = Self::geom(ctx);
        let wide = lw >= 760.0;
        let y = top + (self.sel as f32 - self.scroll) * rh + rh / 2.0;
        if y < top || y > Self::list_bottom(ctx) {
            return;
        }
        let heart_x = lx + lw - if wide { 510.0 } else { 340.0 };
        let reorder = self.sort == view::SORT_DEFAULT && !self.filters.active() && self.q_applied.is_empty();
        let mut x = heart_x - 30.0;
        let sel = self.sel;
        let tools: Vec<(&str, super::Glyph, Act)> = if reorder {
            vec![("rt_x", super::Glyph::Cross, Act::RemoveSong(sel)), ("rt_dn", super::Glyph::Down, Act::MoveSong(sel, 1)), ("rt_up", super::Glyph::Up, Act::MoveSong(sel, -1))]
        } else {
            vec![("rt_x", super::Glyph::Cross, Act::RemoveSong(sel))]
        };
        for (key, gl, act) in tools {
            x -= 36.0;
            if super::glyph_chip(ctx, key, Rect::new(x, y - 15.0, 32.0, 30.0), "", gl, false, if key == "rt_x" { CORAL } else { acc }) {
                self.acts.push(act);
            }
        }
    }

    // ------------------------------------------------------------ add-to-playlist picker

    /// (playlist id or "" for "New playlist…", label, contains: Some(bool) / None = unknown).
    pub(super) fn picker_rows(&self, ctx: &Ctx) -> Vec<(String, String, Option<bool>)> {
        let Some(e) = self.current() else { return Vec::new() };
        let pls = &ctx.online.playlists;
        let mut v: Vec<(String, String, Option<bool>)> = pls.own().into_iter().map(|p| (p.id.clone(), p.title.clone(), pls.contains(&p.id, &e.id))).collect();
        v.push((String::new(), t!("menus.select.pl.new_playlist_item").into(), None));
        v
    }

    pub(super) fn open_picker(&mut self, ctx: &mut Ctx) {
        let Some(e) = self.current().cloned() else { return };
        if !Self::online_song(ctx, &e) {
            ctx.online.toast(t!("menus.select.pl.toast_online_only"), false);
            ctx.play(Sfx::UiError);
            return;
        }
        if Self::can_edit(ctx).is_none() {
            return;
        }
        ctx.online.playlists.load_own(ctx.account.token());
        let (lx, _) = Self::geom(ctx);
        let y = (self.list_top() + (self.sel as f32 - self.scroll + 1.0) * Self::row_h()).min(ctx.gfx.vh - 520.0);
        self.pop = Some(Popover { kind: PopKind::Picker, sel: 0, scroll: 0.0, t: 0.0, anchor: Rect::new(lx + 120.0, y - 46.0, 10.0, 40.0), rect: Rect::default() });
        ctx.play(Sfx::UiToggle);
    }

    pub(super) fn picker_pick(&mut self, ctx: &mut Ctx, i: usize) {
        let rows = self.picker_rows(ctx);
        let Some((id, title, has)) = rows.get(i).cloned() else { return };
        let Some(e) = self.current().cloned() else { return };
        let Some(t) = Self::can_edit(ctx) else { return };
        if id.is_empty() {
            self.pop = None;
            self.open_dialog(ctx, DialogKind::NewPlaylist(Some(e.id.clone())), String::new());
            return;
        }
        let Some(has) = has else { return }; // still loading
        let r = self.remote_of(ctx, &e);
        if id == FAVORITES {
            ctx.online.playlists.set_favorite(&e.id, !has, r, Some(&t));
        } else {
            ctx.online.playlists.set_song(&id, r, !has, &t);
        }
        ctx.online.toast(if has { t!("menus.select.pl.toast_removed", name = title) } else { t!("menus.select.pl.toast_added", name = title) }, true);
        ctx.play(if has { Sfx::UiBack } else { Sfx::UiSelect });
        if self.open_pl.as_deref() == Some(id.as_str()) {
            self.rebuild(ctx);
        }
    }

    pub(super) fn draw_picker(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let rows = self.picker_rows(ctx);
        let title = self.current().map(|e| e.meta.title.clone()).unwrap_or_default();
        let loading = ctx.online.playlists.loading_own();
        let p = self.pop.as_mut().unwrap();
        let k = ease_out_cubic(clamp01(p.t / 0.15));
        let row = 42.0;
        let list_h = (rows.len() as f32).min(9.0) * row;
        let r = Rect::new(p.anchor.x, p.anchor.y + p.anchor.h + 6.0 - (1.0 - k) * 10.0, 380.0, list_h + 62.0);
        p.rect = r;
        if p.sel >= rows.len() {
            p.sel = rows.len().saturating_sub(1);
        }
        let sel_y = p.sel as f32 * row;
        if sel_y - p.scroll > list_h - row {
            p.scroll = sel_y - list_h + row;
        }
        if sel_y < p.scroll {
            p.scroll = sel_y;
        }
        p.scroll = p.scroll.clamp(0.0, (rows.len() as f32 * row - list_h).max(0.0));
        let (scroll, sel) = (p.scroll, p.sel);
        let g = &ctx.gfx;
        draw::chamfer(Rect::new(r.x + 6.0, r.y + 8.0, r.w, r.h), 12.0, alpha(BLACK, 0.4 * k));
        draw::chamfer(r, 12.0, alpha(hex(0x0d0a1e), 0.97 * k));
        draw::chamfer_line(r, 12.0, 1.5, alpha(acc, 0.8 * k));
        let head = draw::fit(g, F::UiBold, &t!("menus.select.pl.add_to", name = crate::i18n::upper(&title)), 12.0, 0.2, r.w - 30.0);
        draw::text_t(g, F::UiBold, &head, r.x + 16.0, r.y + 24.0, 12.0, 0.2, TEXT_DIM, Align::Left);
        let mut picks = Vec::new();
        for (i, (id, label, has)) in rows.iter().enumerate() {
            let y = r.y + 44.0 + i as f32 * row - scroll;
            if y < r.y + 38.0 || y + row > r.y + r.h - 4.0 {
                continue;
            }
            let rr = Rect::new(r.x + 8.0, y, r.w - 16.0, row - 4.0);
            let over = rr.contains(ctx.ui.mouse);
            if over {
                ctx.ui.hot = ui::id(&format!("pick{id}"));
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    picks.push(i);
                }
            }
            let g = &ctx.gfx;
            if i == sel || over {
                draw::chamfer(rr, 6.0, alpha(acc, if i == sel { 0.28 } else { 0.16 }));
            }
            if i == sel {
                draw::chamfer_line(rr, 6.0, 1.2, alpha(WHITE, 0.6));
            }
            let cb = Rect::new(rr.x + 10.0, rr.y + rr.h / 2.0 - 9.0, 18.0, 18.0);
            if id.is_empty() {
                super::glyph(cb.center(), 14.0, super::Glyph::Plus, acc);
            } else {
                match has {
                    Some(true) => {
                        draw::chamfer(cb, 3.0, acc);
                        super::glyph(cb.center(), 13.0, super::Glyph::Check, WHITE);
                    }
                    Some(false) => draw::chamfer_line(cb, 3.0, 1.2, alpha(TEXT_DIM, 0.8)),
                    None => {
                        let a = if loading { 0.4 + 0.4 * (ctx.time * 6.0).sin().abs() } else { 0.4 };
                        draw::diamond(cb.center(), 4.0, alpha(TEXT_DIM, a));
                    }
                }
            }
            if id == FAVORITES {
                super::heart(vec2(rr.x + 46.0, rr.y + rr.h / 2.0), 16.0, FUCHSIA, true);
            }
            let lx = if id == FAVORITES { rr.x + 62.0 } else { rr.x + 40.0 };
            let l = draw::fit(g, F::UiSemi, label, 17.0, 0.02, rr.x + rr.w - lx - 10.0);
            draw::text_t(g, F::UiSemi, &l, lx, rr.y + rr.h / 2.0, 17.0, 0.02, if id.is_empty() { acc } else { TEXT }, Align::Left);
        }
        for i in picks {
            if let Some(p) = self.pop.as_mut() {
                p.sel = i;
            }
            self.acts.push(Act::PopPick(i));
        }
    }

    // ------------------------------------------------------------ dialogs

    fn open_dialog(&mut self, ctx: &mut Ctx, kind: DialogKind, text: String) {
        let delete = matches!(kind, DialogKind::Delete(_));
        self.dialog = Some(Dialog { kind, text, t: 0.0 });
        ctx.ui.focus = if delete { 1 } else { ui::id("pl_dialog_name") };
        ctx.ui.chars.clear();
    }

    pub(super) fn dialog_keys(&mut self, ctx: &mut Ctx) {
        if is_key_pressed(KeyCode::Escape) {
            self.dialog = None;
            ctx.ui.focus = 0;
            ctx.play(Sfx::UiBack);
        } else if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            // After the text field took this frame's typing.
            self.acts.push(Act::DialogOk);
        }
    }

    fn dialog_ok(&mut self, ctx: &mut Ctx) {
        let Some(d) = self.dialog.take() else { return };
        ctx.ui.focus = 0;
        let Some(t) = Self::can_edit(ctx) else { return };
        let name: String = d.text.trim().chars().take(NAME_MAX).collect();
        match d.kind.clone() {
            DialogKind::NewPlaylist(song) => {
                if name.is_empty() {
                    ctx.online.toast(t!("menus.select.pl.toast_need_name"), false);
                    ctx.play(Sfx::UiError);
                    self.dialog = Some(Dialog { text: d.text, ..d });
                    ctx.ui.focus = ui::id("pl_dialog_name");
                    return;
                }
                let first = song.and_then(|id| self.items.iter().find(|e| e.id == id).cloned()).map(|e| self.remote_of(ctx, &e));
                let with_song = first.is_some();
                ctx.online.playlists.create(&name, first, &t);
                ctx.online.toast(if with_song { t!("menus.select.pl.toast_made_with_song", name = name) } else { t!("menus.select.pl.toast_made", name = name) }, true);
                ctx.play(Sfx::UiSelect);
            }
            DialogKind::Rename(id) => {
                if !name.is_empty() {
                    ctx.online.playlists.rename(&id, &name, &t);
                    ctx.play(Sfx::UiSelect);
                }
            }
            DialogKind::Delete(id) => {
                ctx.online.playlists.delete(&id, &t);
                ctx.online.toast(t!("menus.select.pl.toast_deleted", name = d.text), true);
                ctx.play(Sfx::UiBack);
                if self.open_pl.as_deref() == Some(id.as_str()) {
                    self.playlist_act(ctx, Act::ClosePlaylist);
                }
                self.grid_sel = self.grid_sel.saturating_sub(1);
            }
        }
        self.rebuild(ctx);
    }

    pub(super) fn draw_dialog(&mut self, ctx: &mut Ctx) {
        let Some(d) = self.dialog.as_mut() else { return };
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let k = ease_out_cubic(clamp01(d.t / 0.18));
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.7 * k));
        let w = 640.0;
        let r = Rect::new((vw - w) / 2.0, vh / 2.0 - 150.0 + (1.0 - k) * 20.0, w, 280.0);
        draw::chamfer(r, 22.0, alpha(hex(0x0d0a1e), 0.98));
        draw::chamfer_line(r, 22.0, 1.5, alpha(acc, 0.8));
        let (head, ok) = match &d.kind {
            DialogKind::NewPlaylist(_) => (t!("menus.select.pl.new_playlist"), t!("menus.select.pl.create")),
            DialogKind::Rename(_) => (t!("menus.select.pl.rename_playlist"), t!("menus.rename")),
            DialogKind::Delete(_) => (t!("menus.select.pl.delete_playlist"), t!("menus.delete")),
        };
        let head = draw::fit(&ctx.gfx, F::Hero, head, 36.0, 0.02, w - 80.0);
        draw::text_t(&ctx.gfx, F::Hero, &head, r.x + 40.0, r.y + 52.0, 36.0, 0.02, WHITE, Align::Left);
        if matches!(d.kind, DialogKind::Delete(_)) {
            let line = draw::fit(&ctx.gfx, F::UiSemi, &t!("menus.select.pl.delete_line", name = d.text), 19.0, 0.02, w - 80.0);
            draw::text_t(&ctx.gfx, F::UiSemi, &line, r.x + 40.0, r.y + 120.0, 19.0, 0.02, TEXT, Align::Left);
        } else {
            ctx.ui.text_field_ex(&ctx.gfx, "pl_dialog_name", Rect::new(r.x + 40.0, r.y + 96.0, w - 80.0, 56.0), "", &mut d.text, &FieldOpts { max_chars: NAME_MAX, placeholder: t!("menus.select.pl.name_placeholder"), scene_keys: true, ..FieldOpts::default() });
            let n = d.text.chars().count();
            draw::text_t(&ctx.gfx, F::Ui, &format!("{n}/{NAME_MAX}"), r.x + w - 40.0, r.y + 170.0, 13.0, 0.04, TEXT_FAINT, Align::Right);
        }
        let danger = matches!(d.kind, DialogKind::Delete(_));
        if ctx.ui.button(&ctx.gfx, "pl_dialog_ok", Rect::new(r.x + 40.0, r.y + r.h - 82.0, 220.0, 56.0), ok, !danger) {
            self.acts.push(Act::DialogOk);
        }
        if danger {
            let br = Rect::new(r.x + 40.0, r.y + r.h - 82.0, 220.0, 56.0);
            draw::skew_line(Rect::new(br.x - 4.0, br.y - 4.0, br.w + 8.0, br.h + 8.0), br.h * 0.28, 1.5, alpha(CORAL, 0.8));
        }
        if ctx.ui.button(&ctx.gfx, "pl_dialog_cancel", Rect::new(r.x + 280.0, r.y + r.h - 82.0, 200.0, 56.0), t!("menus.cancel"), false) {
            self.acts.push(Act::DialogCancel);
        }
    }
}
