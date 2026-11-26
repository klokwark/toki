//! The explorer's details pane: the selected song (cover, title, facts), its four charts as
//! difficulty chips and EDIT CHART, then the file actions and tokigame.com (publish, MY MAPS,
//! genre, moods). A genre folder or an empty place gets a short summary instead.

use super::explorer::{cover, fmt_bpm};
use super::places::{self, Chart, Origin, Place};
use super::{Act, EditorHub, GENRE_FIELD};
use crate::app::Ctx;
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::online::publish;
use crate::scenes::studio::icons::{self, Icon};
use crate::scenes::studio::kit::{self, FIELD, HAIR, HAIR_HI, PANEL, PANEL_HI};
use crate::sfx::Sfx;
use crate::ui::id as uid;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;
use std::sync::atomic::Ordering;

/// A section title with its icon and a hairline under it; returns the y below it.
fn section(g: &Gfx, x: f32, y: f32, w: f32, icon: Icon, title: &str, acc: Color) -> f32 {
    icons::draw(icon, vec2(x + 7.0, y + 12.0), 14.0, acc);
    draw::text_t(g, F::UiBold, title, x + 22.0, y + 13.0, 12.0, 0.2, TEXT, Align::Left);
    draw_rectangle(x, y + 27.0, w, 1.0, HAIR);
    y + 36.0
}

/// "Label ........ value" on one line.
fn info(g: &Gfx, x: f32, y: f32, w: f32, label: &str, value: &str, col: Color) {
    draw::text_t(g, F::Ui, label, x, y, 13.0, 0.0, TEXT_DIM, Align::Left);
    let v = draw::fit(g, F::UiSemi, value, 13.0, 0.02, w - 130.0);
    draw::text_t(g, F::UiSemi, &v, x + w, y, 13.0, 0.02, col, Align::Right);
}

impl EditorHub {
    pub(super) fn draw_pane(&mut self, ctx: &mut Ctx, r: Rect) {
        draw_rectangle(r.x, r.y, r.w, r.h, PANEL);
        draw_rectangle(r.x, r.y, 1.0, r.h, HAIR);
        let (x, w) = (r.x + 20.0, r.w - 40.0);
        let y = r.y + 18.0;
        if self.place().has_folders() {
            let y = self.pane_folder(ctx, x, y, w);
            self.pane_files(ctx, x, y, w, None);
            return;
        }
        let Some(e) = ctx.lib.songs.get(self.sel).cloned() else {
            let g = &ctx.gfx;
            icons::draw(Icon::Info, vec2(x + 12.0, y + 14.0), 18.0, TEXT_FAINT);
            draw::text_t(g, F::UiSemi, t!("editor.pane.nothing"), x + 30.0, y + 15.0, 15.0, 0.02, TEXT_DIM, Align::Left);
            self.pane_files(ctx, x, y + 50.0, w, None);
            return;
        };
        let Some(f) = self.facts(self.sel).cloned() else { return };
        let acc = ctx.stage.accent;
        // Cover, title, artist, where it comes from.
        let cs = 124.0;
        cover(ctx, &e, Rect::new(x, y, cs, cs), 1.0);
        let g = &ctx.gfx;
        let tx = x + cs + 18.0;
        let tw = w - cs - 18.0;
        let lines = crate::ui::wrap_text(g, F::HeroB, &crate::i18n::upper(&e.meta.title), 24.0, 0.0, tw);
        let mut ty = y + 18.0;
        for (i, l) in lines.iter().take(2).enumerate() {
            let l = if i == 1 && lines.len() > 2 { draw::fit(g, F::HeroB, &format!("{l}…"), 24.0, 0.0, tw) } else { l.clone() };
            draw::text_t(g, F::HeroB, &l, tx, ty, 24.0, 0.0, WHITE, Align::Left);
            ty += 28.0;
        }
        let artist = draw::fit(g, F::UiSemi, &e.meta.artist, 15.0, 0.02, tw);
        draw::text_t(g, F::UiSemi, &artist, tx, ty, 15.0, 0.02, TEXT_DIM, Align::Left);
        let badge = f.origin.label();
        let bw = draw::measure(g, F::UiBold, badge, 10.0, 0.16) + 18.0;
        let br = Rect::new(tx, y + cs - 22.0, bw, 22.0);
        let bc = if f.origin == Origin::Package { TEXT_DIM } else { acc };
        draw_rectangle(br.x, br.y, br.w, br.h, alpha(bc, 0.14));
        kit::hair(br, alpha(bc, 0.6));
        draw::text_t(g, F::UiBold, badge, br.x + br.w / 2.0, br.y + br.h / 2.0 + 1.0, 10.0, 0.16, brighten(bc, 0.3), Align::Center);

        // Facts.
        let mut y = section(g, x, y + cs + 22.0, w, Icon::Info, t!("editor.pane.info"), acc);
        let genre = if f.genre.is_empty() { "—".to_string() } else { f.genre.clone() };
        let moods = if e.meta.moods.is_empty() { "—".to_string() } else { e.meta.moods.iter().map(|m| super::mood_name(m)).collect::<Vec<_>>().join(" · ") };
        let video = if f.video { crate::video::find_in(&e.dir).and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_default() } else { t!("editor.pane.none").into() };
        let rows = [("BPM", fmt_bpm(f.bpm)), (t!("editor.ins.length"), places::length_label(f.length)), (t!("editor.pane.genre"), genre), (t!("editor.pane.moods"), moods), (t!("editor.pane.video"), video)];
        for (label, value) in rows {
            info(g, x, y + 8.0, w, label, &value, TEXT);
            y += 24.0;
        }
        // The folder: a link that shows it in Finder / Explorer.
        let folder = e.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let sealed = f.origin == Origin::Package;
        let fv = draw::fit(g, F::UiSemi, &folder, 13.0, 0.02, w - 150.0);
        let fw = draw::measure(g, F::UiSemi, &fv, 13.0, 0.02);
        let link = Rect::new(x + w - fw - 22.0, y - 2.0, fw + 22.0, 20.0);
        let over = !sealed && ctx.ui.hover(link);
        draw::text_t(g, F::Ui, t!("editor.ins.folder"), x, y + 8.0, 13.0, 0.0, TEXT_DIM, Align::Left);
        draw::text_t(
            g,
            F::UiSemi,
            &fv,
            x + w - 18.0,
            y + 8.0,
            13.0,
            0.02,
            if sealed {
                TEXT_DIM
            } else if over {
                WHITE
            } else {
                brighten(acc, 0.35)
            },
            Align::Right,
        );
        if !sealed {
            icons::draw(Icon::Export, vec2(x + w - 6.0, y + 7.0), 12.0, if over { WHITE } else { TEXT_DIM });
            if over {
                draw_rectangle(link.x, link.y + 19.0, link.w - 18.0, 1.0, alpha(WHITE, 0.6));
                self.kit.tip(uid("pane_folder"), link, t!("editor.ex.reveal"), "");
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    self.acts.push(Act::Reveal);
                }
            }
        }
        y += 24.0;

        // Charts: one chip per difficulty, then EDIT CHART.
        let g = &ctx.gfx;
        let mut y = section(g, x, y + 14.0, w, Icon::Chart, t!("editor.ins.charts"), acc);
        let gap = 6.0;
        let cw = (w - gap * 3.0) / 4.0;
        for (d, dd) in Difficulty::ALL.iter().enumerate() {
            let cr = Rect::new(x + d as f32 * (cw + gap), y + 4.0, cw, 54.0);
            let col = dd.color();
            let on = d == self.diff;
            let over = ctx.ui.hover(cr);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                ctx.ui.sounds.push(Sfx::UiToggle);
                self.diff = d;
            }
            let fill = if on {
                alpha(col, 0.2)
            } else if over {
                PANEL_HI
            } else {
                FIELD
            };
            draw_rectangle(cr.x, cr.y, cr.w, cr.h, fill);
            kit::hair(
                cr,
                if on {
                    col
                } else if over {
                    HAIR_HI
                } else {
                    HAIR
                },
            );
            if on {
                draw_rectangle(cr.x, cr.y + cr.h - 2.0, cr.w, 2.0, col);
            }
            let g = &ctx.gfx;
            let ch = f.charts[d];
            let p = vec2(cr.x + 14.0, cr.y + 18.0);
            match ch {
                Chart::Hand => draw::diamond(p, 5.5, col),
                Chart::Auto => draw::diamond_line(p, 5.0, 1.6, alpha(col, 0.85)),
                Chart::None => draw::aa_disc(p, 1.8, TEXT_FAINT),
            }
            draw::text_t(g, F::UiBold, dd.name(), cr.x + 26.0, cr.y + 19.0, 12.0, 0.12, if on { brighten(col, 0.3) } else { col }, Align::Left);
            let (state, sc) = match ch {
                Chart::Hand => (t!("editor.pane.hand"), TEXT),
                Chart::Auto => (t!("editor.ins.bank_auto"), TEXT_DIM),
                Chart::None => (t!("editor.pane.no_chart"), TEXT_FAINT),
            };
            draw::text_t(g, F::Ui, state, cr.x + 10.0, cr.y + 39.0, 12.0, 0.0, sc, Align::Left);
        }
        y += 68.0;
        let g = &ctx.gfx;
        let dd = Difficulty::from_index(self.diff);
        let line = match (&e.charts[self.diff], &e.authors[self.diff]) {
            (Some(c), Some(a)) => tn!("editor.pane.line_by", c.notes, diff = dd.name(), author = a, level = c.level),
            (Some(c), None) => tn!("editor.pane.line_auto", c.notes, diff = dd.name(), level = c.level),
            _ => t!("editor.pane.line_none", diff = dd.name()),
        };
        let line = draw::fit(g, F::Ui, &line, 13.0, 0.0, w);
        draw::text_t(g, F::Ui, &line, x, y + 4.0, 13.0, 0.0, TEXT_DIM, Align::Left);
        y += 20.0;
        let er = Rect::new(x, y, w, 44.0);
        if sealed && super::unseal::allowed(&e) {
            // Dev machine with the Toki Editor's keys: the package can become a song folder.
            if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_unseal", er, t!("editor.pane.unseal"), Some(Icon::Unlock), true, true) {
                self.acts.push(Act::Unseal);
            }
            if ctx.ui.hover(er) {
                self.kit.tip(uid("pane_unseal_tip"), er, t!("editor.pane.unseal_tip"), "");
            }
        } else if sealed {
            self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_edit", er, t!("editor.pane.sealed"), Some(Icon::Lock), false, false);
        } else if let Some((h, _, _)) = &self.loading {
            let k = h.progress();
            self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_edit", er, &t!("editor.pane.opening", pct = format!("{:.0}", k * 100.0)), None, true, false);
            draw_rectangle(er.x + 2.0, er.y + er.h - 4.0, (er.w - 4.0) * k, 2.0, acc);
        } else {
            let label = t!("editor.pane.edit_chart", diff = dd.name());
            if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_edit", er, &label, Some(Icon::Pen), true, true) {
                self.acts.push(Act::Open(None));
            }
            if ctx.ui.hover(er) {
                self.kit.tip(uid("pane_edit_tip"), er, t!("editor.pane.edit_tip"), "Enter");
            }
        }
        self.pane_files(ctx, x, y + 58.0, w, Some(&e));
    }

    /// A genre folder: what's in it.
    fn pane_folder(&mut self, ctx: &mut Ctx, x: f32, y: f32, w: f32) -> f32 {
        let acc = ctx.stage.accent;
        let folders = self.folders();
        let Some((gname, n)) = folders.into_iter().find(|(g, _)| *g == self.sel_folder) else { return y };
        let place = Place::Genre(gname.clone());
        let cs = 124.0;
        draw_rectangle(x, y, cs, cs, FIELD);
        kit::hair(Rect::new(x, y, cs, cs), HAIR);
        icons::draw(Icon::Folder, vec2(x + cs / 2.0, y + cs / 2.0), 64.0, brighten(acc, 0.2));
        let g = &ctx.gfx;
        let tx = x + cs + 18.0;
        let t = draw::fit(g, F::HeroB, &crate::i18n::upper(&place.name()), 24.0, 0.0, w - cs - 18.0);
        draw::text_t(g, F::HeroB, &t, tx, y + 18.0, 24.0, 0.0, WHITE, Align::Left);
        draw::text_t(g, F::UiSemi, &tn!("editor.pane.genre_folder", n), tx, y + 46.0, 15.0, 0.02, TEXT_DIM, Align::Left);
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_open_folder", Rect::new(tx, y + cs - 36.0, w - cs - 18.0, 36.0), t!("editor.pane.open"), Some(Icon::Folder), true, true) {
            self.acts.push(Act::Open(None));
        }
        let g = &ctx.gfx;
        let mut y = section(g, x, y + cs + 22.0, w, Icon::Layers, t!("editor.col.songs"), acc);
        let songs: Vec<usize> = self.index.iter().filter(|f| f.in_place(&place)).map(|f| f.lib).collect();
        for i in songs.iter().take(8) {
            let Some(e) = ctx.lib.songs.get(*i).cloned() else { continue };
            cover(ctx, &e, Rect::new(x, y + 4.0, 24.0, 24.0), 1.0);
            let g = &ctx.gfx;
            let t = draw::fit(g, F::UiSemi, &format!("{} · {}", e.meta.title, e.meta.artist), 13.0, 0.02, w - 36.0);
            draw::text_t(g, F::UiSemi, &t, x + 34.0, y + 16.0, 13.0, 0.02, TEXT, Align::Left);
            y += 30.0;
        }
        if songs.len() > 8 {
            draw::text_t(&ctx.gfx, F::Ui, &t!("editor.pane.more", n = songs.len() - 8), x + 34.0, y + 12.0, 13.0, 0.0, TEXT_DIM, Align::Left);
            y += 26.0;
        }
        y + 12.0
    }

    /// FILES (import, the songs folder, the background video) and, for a song, TOKIGAME.COM.
    fn pane_files(&mut self, ctx: &mut Ctx, x: f32, y: f32, w: f32, e: Option<&crate::song::SongEntry>) {
        let acc = ctx.stage.accent;
        let mut y = section(&ctx.gfx, x, y, w, Icon::Folder, t!("editor.pane.files"), acc);
        let bh = 34.0;
        let half = (w - 8.0) / 2.0;
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_import", Rect::new(x, y + 2.0, half, bh), t!("editor.ex.import_button"), Some(Icon::Plus), false, true) {
            self.acts.push(Act::Import);
        }
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_songs", Rect::new(x + half + 8.0, y + 2.0, half, bh), t!("editor.pane.songs_folder"), Some(Icon::Folder), false, true) {
            self.acts.push(Act::SongsFolder);
        }
        y += bh + 10.0;
        let Some(e) = e else { return };
        let sealed = e.protected();
        let video = self.facts(self.sel).is_some_and(|f| f.video);
        let vw = if video { w - 118.0 } else { w };
        let label = if video { t!("editor.pane.video_change") } else { t!("editor.pane.video_set") };
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_video", Rect::new(x, y, vw, bh), label, Some(Icon::Image), false, !sealed) {
            self.acts.push(Act::Video);
        }
        if video && self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_vclear", Rect::new(x + vw + 8.0, y, 110.0, bh), t!("editor.pane.remove"), Some(Icon::Trash), false, !sealed) {
            self.acts.push(Act::VideoClear);
        }
        y += bh + 22.0;
        self.pane_online(ctx, x, y, w, e);
    }

    /// TOKIGAME.COM: publish / update / unpublish, MY MAPS, the review state, genre and moods.
    fn pane_online(&mut self, ctx: &mut Ctx, x: f32, y: f32, w: f32, e: &crate::song::SongEntry) {
        let acc = ctx.stage.accent;
        let saved = publish::saved_id(&e.dir);
        let busy = self.online.job.is_some() || self.online.unpublish_job.is_some();
        let mut y = section(&ctx.gfx, x, y, w, Icon::Export, "TOKIGAME.COM", acc);
        if saved.is_some() && !busy {
            let confirm = self.online.confirm_id.is_some() && self.online.confirm > 0.0 && self.online.confirm_id == saved;
            if self.kit.pill(&mut ctx.ui, &ctx.gfx, "pane_unpublish", Rect::new(x + w - 96.0, y - 33.0, 96.0, 22.0), if confirm { t!("editor.pane.sure") } else { t!("editor.pane.unpublish") }, confirm) {
                self.online.click_unpublish = true;
            }
        }
        let bh = 34.0;
        let label = if self.online.job.is_some() {
            if self.online.updating {
                t!("editor.pane.updating")
            } else {
                t!("editor.pane.publishing")
            }
        } else if saved.is_some() {
            t!("editor.pane.update_online")
        } else {
            t!("editor.pane.publish")
        };
        let pw = w - 128.0;
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_publish", Rect::new(x, y + 2.0, pw, bh), label, Some(Icon::Export), false, !busy && !e.protected()) {
            self.online.click_publish = true;
        }
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_maps", Rect::new(x + pw + 8.0, y + 2.0, 120.0, bh), t!("editor.pane.my_maps"), Some(Icon::Layers), false, true) {
            self.online.click_maps = true;
        }
        y += bh + 20.0;
        // Where the map stands.
        let g = &ctx.gfx;
        let say = |g: &Gfx, text: &str, col: Color, y: &mut f32| {
            for l in crate::ui::wrap_text(g, F::Ui, text, 13.0, 0.0, w).iter().take(2) {
                draw::text_t(g, F::Ui, l, x, *y, 13.0, 0.0, col, Align::Left);
                *y += 19.0;
            }
        };
        // The publishing code's own messages are written as status labels.
        let label = |g: &Gfx, text: &str, col: Color, y: &mut f32| {
            for l in crate::ui::wrap_text(g, F::UiBold, text, 11.0, 0.12, w).iter().take(2) {
                draw::text_t(g, F::UiBold, l, x, *y, 11.0, 0.12, col, Align::Left);
                *y += 18.0;
            }
        };
        if self.online.job.is_some() {
            let (s, t) = (self.online.sent.load(Ordering::Relaxed), self.online.total.load(Ordering::Relaxed).max(1));
            let k = (s as f64 / t as f64).clamp(0.0, 1.0) as f32;
            draw_rectangle(x, y - 4.0, w, 4.0, alpha(WHITE, 0.08));
            draw_rectangle(x, y - 4.0, w * k, 4.0, acc);
            y += 12.0;
            let line = if s >= t { t!("editor.pane.waiting").to_string() } else { t!("editor.pane.uploading", sent = format!("{:.1}", s as f64 / 1048576.0), total = format!("{:.1}", t as f64 / 1048576.0)) };
            say(g, &line, TEXT_DIM, &mut y);
        } else if let Some(why) = Self::publish_blocker(ctx, e) {
            label(g, why, TEXT_DIM, &mut y);
        } else if let Some(id) = saved.as_deref() {
            let (st, note) = self.map_state(ctx, id);
            let note = note.trim().to_string();
            match st.as_str() {
                "pending" => say(g, t!("editor.pane.pending"), AMBER, &mut y),
                "rejected" => {
                    let head = if note.is_empty() { t!("editor.pane.rejected").to_string() } else { t!("editor.pane.rejected_note", note = note) };
                    say(g, &t!("editor.pane.rejected_fix", head = head), CORAL, &mut y);
                }
                "hidden" | "suspended" => {
                    let head = match (st == "hidden", note.is_empty()) {
                        (true, true) => t!("editor.pane.taken_down").to_string(),
                        (true, false) => t!("editor.pane.taken_down_note", note = note),
                        (false, true) => t!("editor.pane.suspended").to_string(),
                        (false, false) => t!("editor.pane.suspended_note", note = note),
                    };
                    say(g, &head, CORAL, &mut y);
                    if self.kit.pill(&mut ctx.ui, &ctx.gfx, "pub_wrong", Rect::new(x, y - 2.0, 190.0, 22.0), t!("editor.pane.wrong"), false) {
                        self.online.click_wrong = Some(id.to_string());
                    }
                    y += 26.0;
                }
                _ => say(g, t!("editor.pane.published"), TEXT_DIM, &mut y),
            }
        } else {
            say(g, t!("editor.pane.share"), TEXT_DIM, &mut y);
        }
        if let Some((m, c, t)) = &self.online.msg {
            label(&ctx.gfx, m, alpha(*c, clamp01(*t / 0.4)), &mut y);
        }
        // Tags for PLAYER MAPS: genre (free text) and up to 5 moods.
        y += 6.0;
        let locked = busy || Self::tags_locked(ctx, e);
        let gw = w - 158.0;
        let gr = Rect::new(x, y, gw, bh);
        if locked {
            draw_rectangle(gr.x, gr.y, gr.w, gr.h, FIELD);
            kit::hair(gr, HAIR);
            let g = &ctx.gfx;
            let (t, c) = if e.meta.genre.is_empty() { (t!("editor.place.no_genre"), TEXT_FAINT) } else { (e.meta.genre.as_str(), TEXT_DIM) };
            let t = draw::fit(g, F::UiSemi, t, 13.0, 0.02, gr.w - 40.0);
            draw::text_t(g, F::UiSemi, &t, gr.x + 9.0, gr.y + gr.h / 2.0 + 1.0, 13.0, 0.02, c, Align::Left);
            icons::draw(Icon::Lock, vec2(gr.x + gr.w - 16.0, gr.y + gr.h / 2.0), 13.0, TEXT_FAINT);
            if ctx.ui.hover(gr) {
                self.kit.tip(uid("pane_genre_lock"), gr, t!("editor.pane.tags_locked"), "");
            }
        } else {
            self.kit.text(&mut ctx.ui, &ctx.gfx, GENRE_FIELD, gr, "", &mut self.genre, t!("editor.pane.genre_ph"));
        }
        let mood_label = if e.meta.moods.is_empty() { t!("editor.pane.moods_button").to_string() } else { t!("editor.pane.moods_n", n = e.meta.moods.len()) };
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "pane_moods", Rect::new(x + gw + 8.0, y, 150.0, bh), &mood_label, Some(Icon::Palette), false, !locked) {
            self.acts.push(Act::Moods);
        }
        if !e.meta.moods.is_empty() {
            let g = &ctx.gfx;
            let line = draw::fit(g, F::Ui, &e.meta.moods.iter().map(|m| super::mood_name(m)).collect::<Vec<_>>().join(" · "), 12.0, 0.0, w);
            draw::text_t(g, F::Ui, &line, x + 1.0, y + bh + 14.0, 12.0, 0.0, TEXT_DIM, Align::Left);
        }
    }
}
