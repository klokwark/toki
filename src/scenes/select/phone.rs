//! Song select on a phone (mobile.rs): tabs, search, the song list, and the selected song's
//! card with difficulty, mods, your best and PLAY. Upright the card sits at the bottom under
//! the list; sideways the list is on the left and the card on the right. Same actions as the
//! desktop layout (`Act`), so picking, downloading and starting work the same.

use super::*;
use crate::scenes::mui;

const ROW_H: f32 = 118.0;
const ROW_GAP: f32 = 10.0;

impl Select {
    pub(super) fn draw_mobile(&mut self, ctx: &mut Ctx) {
        // Playlists are desktop only for now: phones show songs and player maps.
        if self.tab == Tab::Playlists {
            self.acts.push(Act::Tab(Tab::Songs));
        }
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let port = vh > vw;
        let pad = mui::PAD;
        let modal = self.dialog.is_some() || self.report.is_some() || self.ultra_warn.is_some();
        let real = ctx.ui.mouse;
        if modal {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        // Columns: list (left / top) and the song card (right / bottom).
        let card_h = 560.0f32.min(vh * 0.44);
        let (list_x, list_w, card) = if port {
            (pad, vw - 2.0 * pad, Rect::new(pad, vh - card_h - 24.0, vw - 2.0 * pad, card_h))
        } else {
            let lw = vw * 0.55;
            (pad, lw - pad * 1.5, Rect::new(lw + pad * 0.5, 24.0, vw - lw - pad * 1.5, vh - 48.0))
        };
        let top = 248.0;
        let list_bottom = if port { card.y - 16.0 } else { vh - 16.0 };
        let area = Rect::new(list_x, top, list_w, list_bottom - top);
        self.draw_mobile_list(ctx, area);

        // Header over the list's top: back, tabs, search.
        mui::mask(ctx, Rect::new(0.0, 0.0, if port { vw } else { list_x + list_w + pad * 0.5 }, top - 8.0));
        let n = self.items.len();
        let count = if self.tab == Tab::Players { tn!("menus.select.n_maps", n) } else { tn!("menus.select.n_songs", n) };
        if mui::top_bar(ctx, t!("menus.select.title"), &count) {
            self.acts.push(Act::Back);
        }
        let tabs = [Tab::Songs, Tab::Players];
        let ti = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
        let seg_w = if port { list_w * 0.5 } else { list_w * 0.5 };
        if let Some(i) = mui::segmented(ctx, "m_tabs", Rect::new(list_x, 132.0, seg_w - 8.0, 70.0), &[t!("menus.select.tab_songs"), t!("menus.select.tab_player_maps")], ti) {
            self.acts.push(Act::Tab(tabs[i]));
        }
        let sr = Rect::new(list_x + seg_w + 8.0, 132.0, list_w - seg_w - 8.0, 70.0);
        let ph = if self.tab == Tab::Players { t!("menus.select.search_maps") } else { t!("menus.select.search_songs") };
        ctx.ui.text_field_ex(&ctx.gfx, SEARCH, sr, "", &mut self.q_edit, &FieldOpts { max_chars: 60, placeholder: ph, scene_keys: true, ..FieldOpts::default() });
        if !self.q_edit.is_empty() {
            let cr = Rect::new(sr.x + sr.w - 62.0, sr.y + 8.0, 54.0, 54.0);
            if mui::tap(ctx, "m_qclear", cr) {
                self.acts.push(Act::ClearSearch);
            }
            crate::icons::draw(crate::icons::Icon::Cross, cr.center(), 26.0, TEXT_DIM);
        } else if ctx.ui.focus != ui::id(SEARCH) {
            crate::icons::draw(crate::icons::Icon::Search, vec2(sr.x + sr.w - 34.0, sr.center().y), 28.0, alpha(TEXT_DIM, 0.8));
        }
        // Tapping outside the search box closes the keyboard.
        if ctx.ui.focus == ui::id(SEARCH) && ctx.ui.pressed && !sr.contains(ctx.ui.mouse) {
            ctx.ui.focus = 0;
        }

        if port {
            mui::mask(ctx, Rect::new(0.0, card.y - 12.0, vw, vh - card.y + 12.0));
        }
        self.draw_mobile_card(ctx, card);
        ctx.ui.mouse = real;
        // Dialogs (ULTRA warning, playlists, reports) keep their own layout.
        self.draw_dialog(ctx);
        self.draw_ultra_warn(ctx);
        if let Some(r) = &mut self.report {
            r.draw(ctx);
        }
        super::super::import_status(ctx);
    }

    /// The song list: rows with cover, title, artist, length, difficulty dots and your grade.
    fn draw_mobile_list(&mut self, ctx: &mut Ctx, area: Rect) {
        let n = self.items.len();
        let content = n as f32 * (ROW_H + ROW_GAP);
        // Follow the selection when it changes from elsewhere (keys, a rebuilt list).
        if self.m_seen != self.sel {
            self.m_seen = self.sel;
            let top = self.sel as f32 * (ROW_H + ROW_GAP);
            self.m_scroll.reveal(top, top + ROW_H, area.h);
        }
        self.m_scroll.update(ctx, area, content);
        if n == 0 {
            let msg = if self.tab == Tab::Players { t!("menus.select.phone_no_maps") } else { t!("menus.select.phone_no_songs") };
            mui::label(ctx, F::UiBold, msg, area.center().x, area.y + 80.0, 22.0, area.w, TEXT_DIM, Align::Center);
            return;
        }
        let first = ((self.m_scroll.y / (ROW_H + ROW_GAP)).floor() as usize).min(n - 1);
        let acc = ctx.stage.accent;
        for i in first..n {
            let y = area.y + i as f32 * (ROW_H + ROW_GAP) - self.m_scroll.y;
            if y > area.y + area.h {
                break;
            }
            let e = self.items[i].clone();
            let r = Rect::new(area.x, y, area.w, ROW_H);
            let visible = Rect::new(r.x, r.y.max(area.y), r.w, (r.y + r.h).min(area.y + area.h) - r.y.max(area.y));
            if visible.h > 20.0 && mui::tap(ctx, &format!("m_row{i}"), visible) {
                self.acts.push(Act::Row(e.id.clone()));
                ctx.ui.sounds.push(crate::sfx::Sfx::UiScroll);
            }
            let sel = i == self.sel;
            let locked = e.locked.is_some();
            let ea = if locked { greyed(e.accent()) } else { e.accent() };
            let fade = if locked { 0.6 } else { 1.0 };
            draw::chamfer(r, 16.0, alpha(if sel { mix(BG1, ea, 0.28) } else { hex(0x0d0a1e) }, if sel { 0.95 } else { 0.8 }));
            if sel {
                draw::chamfer_line(r, 16.0, 2.5, ea);
            }
            let cs = ROW_H - 20.0;
            match self.cover_of(ctx, &e) {
                Some(t) => draw_texture_ex(&t, r.x + 10.0, r.y + 10.0, alpha(WHITE, fade), DrawTextureParams { dest_size: Some(vec2(cs, cs)), ..Default::default() }),
                None => {
                    draw::chamfer(Rect::new(r.x + 10.0, r.y + 10.0, cs, cs), 10.0, alpha(ea, 0.25));
                    if locked {
                        crate::icons::draw(crate::icons::Icon::Lock, vec2(r.x + 10.0 + cs / 2.0, r.y + 10.0 + cs / 2.0), 36.0, TEXT_DIM);
                    }
                }
            }
            let tx = r.x + cs + 30.0;
            let right_w = 150.0;
            let tw = r.w - cs - 40.0 - right_w;
            let title_col = if sel { WHITE } else { mix(TEXT_DIM, TEXT, 0.7) };
            mui::label(ctx, F::Hero, &crate::i18n::upper(&e.meta.title), tx, r.y + 40.0, 32.0, tw, alpha(title_col, fade.max(0.7)), Align::Left);
            match e.locked {
                Some(l) => mui::label(ctx, F::UiBold, l.message(), tx, r.y + 82.0, 18.0, tw + right_w - 20.0, mix(TEXT_DIM, TEXT, 0.45), Align::Left),
                None => mui::label(ctx, F::UiSemi, &e.meta.artist, tx, r.y + 82.0, 22.0, tw, TEXT_DIM, Align::Left),
            }
            // Right: length, difficulty dots, best grade.
            let rx = r.x + r.w - 22.0;
            draw::text_t(&ctx.gfx, F::UiBold, &fmt_time(e.meta.duration), rx, r.y + 36.0, 20.0, 0.1, alpha(TEXT_DIM, fade), Align::Right);
            for d in 0..5 {
                if e.charts[d].is_none() {
                    continue;
                }
                let col = if locked { greyed(Difficulty::from_index(d).color()) } else { Difficulty::from_index(d).color() };
                draw::diamond(vec2(rx - (4 - d) as f32 * 22.0 - 6.0, r.y + 78.0), if d == self.diff { 8.0 } else { 5.5 }, alpha(col, fade * if d == self.diff { 1.0 } else { 0.6 }));
            }
            if let Some((b, _)) = Self::best_of(ctx, &e, self.diff) {
                draw::grade(&ctx.gfx, &b.grade, vec2(r.x + cs + 30.0 + tw + 46.0, r.y + ROW_H / 2.0), 30.0, 1.0);
            }
            let _ = acc;
        }
    }

    /// The selected song: cover, title, difficulty, mods, best, PLAY.
    fn draw_mobile_card(&mut self, ctx: &mut Ctx, r: Rect) {
        let Some(e) = self.current().cloned() else {
            mui::card(r);
            return;
        };
        let locked = e.locked.is_some();
        let acc = if locked { LOCKED_BUTTON } else { ctx.stage.accent };
        mui::card(r);
        let port = ctx.gfx.vh > ctx.gfx.vw;
        let inner = Rect::new(r.x + 24.0, r.y + 24.0, r.w - 48.0, r.h - 48.0);
        // Cover + title block.
        let cs = if port { 150.0 } else { (inner.h * 0.3).clamp(120.0, 190.0) };
        match self.cover_of(ctx, &e) {
            Some(t) => draw_texture_ex(&t, inner.x, inner.y, if locked { Color::new(0.6, 0.6, 0.62, 1.0) } else { WHITE }, DrawTextureParams { dest_size: Some(vec2(cs, cs)), ..Default::default() }),
            None => {
                draw::chamfer(Rect::new(inner.x, inner.y, cs, cs), 14.0, alpha(BG2, 0.9));
                if locked {
                    crate::icons::draw(crate::icons::Icon::Lock, vec2(inner.x + cs / 2.0, inner.y + cs / 2.0), 52.0, Color::new(0.6, 0.6, 0.64, 0.9));
                }
            }
        }
        let tx = inner.x + cs + 24.0;
        let tw = inner.w - cs - 24.0;
        mui::label(ctx, F::Hero, &crate::i18n::upper(&e.meta.title), tx, inner.y + 34.0, 44.0, tw - 60.0, WHITE, Align::Left);
        mui::label(ctx, F::UiBold, &crate::i18n::upper(&e.meta.artist), tx, inner.y + 80.0, 22.0, tw - 60.0, TEXT, Align::Left);
        let mut meta = vec![format!("{:.0} BPM", e.meta.bpm), fmt_time(e.meta.duration)];
        if !e.meta.genre.is_empty() {
            meta.push(crate::i18n::upper(&e.meta.genre));
        }
        mui::label(ctx, F::UiSemi, &meta.join("  ·  "), tx, inner.y + 116.0, 19.0, tw, TEXT_DIM, Align::Left);
        // ♥ (online songs).
        if Self::online_song(ctx, &e) && !locked {
            let hc = vec2(inner.x + inner.w - 26.0, inner.y + 30.0);
            let fav = ctx.online.playlists.is_favorite(&e.id);
            if mui::tap(ctx, "m_fav", Rect::new(hc.x - 34.0, hc.y - 34.0, 68.0, 68.0)) {
                self.acts.push(Act::Fav);
            }
            heart(hc, 26.0, if fav { FUCHSIA } else { alpha(TEXT_DIM, 0.8) }, fav);
        }
        if let Some(l) = e.locked {
            mui::label(ctx, F::UiBold, l.message(), tx, inner.y + cs - 10.0, 18.0, tw, Color::new(0.75, 0.75, 0.78, 1.0), Align::Left);
        }
        let mut y = inner.y + cs + 24.0;

        // Difficulty chips.
        let nd = self.max_diff() + 1;
        let dw = (inner.w - 10.0 * (nd as f32 - 1.0)) / nd as f32;
        for d in 0..nd {
            let dif = Difficulty::from_index(d);
            let col = if locked { greyed(dif.color()) } else { dif.color() };
            let has = e.charts[d].is_some() && !locked;
            if mui::diff_chip(ctx, &format!("m_diff{d}"), Rect::new(inner.x + d as f32 * (dw + 10.0), y, dw, 76.0), dif.name(), col, d == self.diff, has) {
                self.acts.push(Act::Diff(d));
            }
        }
        y += 92.0;

        // Mods: NO FAIL, AUTO, MIRROR, PRACTICE (greyed and inert when locked).
        let names = self.mod_names();
        let widths = [0.24f32, 0.18, 0.22, 0.36];
        let mut mx = inner.x;
        for (i, (name, on)) in names.iter().enumerate() {
            let w = inner.w * widths[i] - 8.0;
            let mr = Rect::new(mx, y, w, 64.0);
            mx += w + 10.0;
            let col = if locked { LOCKED_BUTTON } else if i == 3 { AMBER } else { acc };
            if ctx.ui.chip(&ctx.gfx, &format!("m_mod{i}"), mr, name, *on && !locked, col) && !locked {
                self.acts.push(Act::Mod(i));
            }
        }
        y += 80.0;

        // Best on this difficulty (hidden for a level that can't be played).
        if !locked {
            let best = Self::best_of(ctx, &e, self.diff);
            let line = match &best {
                Some((b, online)) => {
                    let mut line = format!("{}  {}  ·  {:.2}%", t!("menus.select.best"), thousands(b.score), b.accuracy * 100.0);
                    if b.full_combo {
                        line += &format!("  ·  {}", t!("menus.full_combo"));
                    }
                    if *online {
                        line += &format!("  ·  {}", t!("menus.select.online"));
                    }
                    line
                }
                None => t!("menus.no_plays_yet").to_string(),
            };
            if let Some((b, _)) = &best {
                draw::grade(&ctx.gfx, &b.grade, vec2(inner.x + 26.0, y + 22.0), 34.0, 1.0);
            }
            let lx = if best.is_some() { inner.x + 64.0 } else { inner.x };
            mui::label(ctx, F::UiBold, &line, lx, y + 22.0, 20.0, inner.w - (lx - inner.x), TEXT_DIM, Align::Left);
        }

        // PLAY (or GET MAP / LOCKED), at the bottom of the card.
        let label = self.play_label(ctx);
        let pr = Rect::new(inner.x, inner.y + inner.h - 116.0, inner.w, 116.0);
        let col = if locked { LOCKED_BUTTON } else { ctx.stage.accent };
        if mui::button_col(ctx, "m_play", pr, &label, true, col) && self.loading.is_none() {
            self.acts.push(Act::Play);
        }
        if let Some((h, _, _)) = &self.loading {
            let p = h.progress();
            draw::skew(Rect::new(pr.x, pr.y + pr.h - 8.0, pr.w * p, 8.0), 4.0, WHITE);
        }
    }
}
