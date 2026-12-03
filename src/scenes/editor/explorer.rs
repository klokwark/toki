//! The explorer's frame and file views: title bar, toolbar (history, breadcrumb, search,
//! view), the places tree, the details and large-icons views, the context menu and the status
//! bar. Clicks select and navigate right away; anything that needs the scene (opening the
//! Studio, file dialogs) goes through `acts` to the next update.

use super::places::{self, Chart, Col, Facts, Origin, Place};
use super::{Act, EditorHub, View, MENU_ID, SEARCH_FIELD};
use crate::app::Ctx;
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::online::Status;
use crate::scenes::studio::icons::{self, Icon};
use crate::scenes::studio::kit::{self, MenuItem, FIELD, FIELD_HI, HAIR, HAIR_HI, PANEL, PANEL_HEAD, PANEL_HI};
use crate::sfx::Sfx;
use crate::ui::id as uid;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

/// Where everything goes, for a virtual screen of `vw` x `vh`.
pub(super) struct Layout {
    title: Rect,
    tools: Rect,
    tree: Rect,
    list: Rect,
    pub(super) pane: Rect,
    status: Rect,
}

impl Layout {
    fn of(g: &Gfx) -> Layout {
        let (vw, vh) = (g.vw, g.vh);
        let title = Rect::new(0.0, 0.0, vw, 30.0);
        let tools = Rect::new(0.0, title.h, vw, 52.0);
        let status = Rect::new(0.0, vh - 26.0, vw, 26.0);
        let top = tools.y + tools.h;
        let h = status.y - top;
        let tw = 292.0;
        let pw = 452.0;
        Layout { title, tools, tree: Rect::new(0.0, top, tw, h), list: Rect::new(tw, top, vw - tw - pw, h), pane: Rect::new(vw - pw, top, pw, h), status }
    }
}

/// Context menu items.
const M_EDIT: u32 = 0; // + difficulty
const M_REVEAL: u32 = 10;
const M_VIDEO: u32 = 11;
const M_VIDEO_CLEAR: u32 = 12;
const M_PUBLISH: u32 = 13;
const M_UNPUBLISH: u32 = 14;
const M_MAPS: u32 = 15;
const M_GENRE: u32 = 16;
const M_MOODS: u32 = 17;
const M_IMPORT: u32 = 18;
const M_FOLDER: u32 = 19;
const M_DETAILS: u32 = 20;
const M_ICONS: u32 = 21;
const M_OPEN: u32 = 22;
const M_REFRESH: u32 = 23;
const M_UNSEAL: u32 = 24;

/// Details view: header and row heights, the fixed columns' widths (Name takes the rest).
const HEAD_H: f32 = 32.0;
const ROW_H: f32 = 40.0;
const COL_W: [(Col, f32); 5] = [(Col::Artist, 230.0), (Col::Bpm, 76.0), (Col::Length, 84.0), (Col::Charts, 116.0), (Col::Modified, 168.0)];
/// Icons view: the smallest tile and the gap between tiles.
const TILE_MIN: f32 = 176.0;
const TILE_GAP: f32 = 14.0;

/// One thing in the file list.
#[derive(Clone)]
enum Item {
    /// A library song (index into `ctx.lib.songs`).
    Song(usize),
    /// A genre folder and its song count.
    Folder(String, usize),
    /// An audio file being imported (index into `ctx.lib.jobs`).
    Job(usize),
}

/// An import job's stage ("ANALYZING", from song.rs) in the player's language.
fn stage_label(s: &str) -> String {
    match s {
        "QUEUED" => t!("editor.ex.stage_queued").into(),
        "DECODING" => t!("editor.ex.stage_decoding").into(),
        "ANALYZING" => t!("editor.ex.stage_analyzing").into(),
        "CHARTING" => t!("editor.ex.stage_charting").into(),
        "DONE" => t!("editor.ex.stage_done").into(),
        "FAILED" => t!("editor.ex.stage_failed").into(),
        "CHECKING" => t!("editor.ex.stage_checking").into(),
        s => s.to_string(),
    }
}

pub(super) fn fmt_bpm(b: f64) -> String {
    if (b - b.round()).abs() < 0.01 {
        format!("{b:.0}")
    } else {
        format!("{b:.1}")
    }
}

/// The four chart pips: filled = hand-made, outline = auto-generated, dot = none yet.
pub(super) fn pips(c: Vec2, charts: &[Chart; 4], r: f32, gap: f32, dim: f32) {
    for (d, ch) in charts.iter().enumerate() {
        let p = vec2(c.x + (d as f32 - 1.5) * gap, c.y);
        let col = alpha(Difficulty::from_index(d).color(), dim);
        match ch {
            Chart::Hand => draw::diamond(p, r, col),
            Chart::Auto => draw::diamond_line(p, r - 0.5, 1.6, alpha(col, 0.85 * dim)),
            Chart::None => draw::aa_disc(p, 1.6, alpha(TEXT_FAINT, dim)),
        }
    }
}

/// A song's cover in `r` (generated art while the real one loads).
pub(super) fn cover(ctx: &mut Ctx, e: &crate::song::SongEntry, r: Rect, dim: f32) {
    match ctx.cover(e) {
        Some(t) => draw_texture_ex(&t, r.x, r.y, alpha(WHITE, dim), DrawTextureParams { dest_size: Some(vec2(r.w, r.h)), ..Default::default() }),
        None => {
            draw::grad_v(r, alpha(mix(e.accent(), BLACK, 0.35), dim), alpha(mix(e.accent2(), BLACK, 0.7), dim));
            icons::draw(Icon::Wave, vec2(r.x + r.w / 2.0, r.y + r.h / 2.0), r.w * 0.4, alpha(WHITE, 0.7 * dim));
        }
    }
    kit::hair(r, alpha(BLACK, 0.35 * dim));
}

impl EditorHub {
    pub(super) fn draw_explorer(&mut self, ctx: &mut Ctx) {
        self.menu_picked();
        let l = Layout::of(&ctx.gfx);
        self.kit.begin(&mut ctx.ui, ctx.stage.accent);
        let items = self.items(ctx);
        self.draw_titlebar(ctx, l.title);
        self.draw_toolbar(ctx, l.tools);
        self.draw_tree(ctx, l.tree);
        match self.view {
            View::Details => self.draw_details(ctx, l.list, &items),
            View::Icons => self.draw_icons(ctx, l.list, &items),
        }
        if items.is_empty() {
            self.draw_empty(ctx, l.list);
        }
        self.draw_pane(ctx, l.pane);
        self.draw_status(ctx, l.status, &items);
        self.context_menu_key(ctx, l.list);
        self.kit.end(&mut ctx.ui, &ctx.gfx);
    }

    /// The current place's list: imports in progress first (where new songs will appear),
    /// then the songs or the genre folders.
    fn items(&self, ctx: &Ctx) -> Vec<Item> {
        let place = self.place();
        let mut v: Vec<Item> = Vec::new();
        if matches!(place, Place::Library | Place::Mine) && self.query.is_empty() {
            v.extend((0..ctx.lib.jobs.len()).map(Item::Job));
        }
        if place.has_folders() {
            v.extend(self.folders().into_iter().map(|(g, n)| Item::Folder(g, n)));
        } else {
            v.extend(self.shown().into_iter().map(Item::Song));
        }
        v
    }

    fn is_selected(&self, it: &Item) -> bool {
        match it {
            Item::Song(i) => *i == self.sel,
            Item::Folder(g, _) => self.place().has_folders() && *g == self.sel_folder,
            Item::Job(_) => false,
        }
    }

    // ------------------------------------------------------------ clicks

    /// A press on an item: select it; a second press soon after opens it; a right-click
    /// selects it and opens the context menu.
    fn item_clicks(&mut self, ctx: &mut Ctx, it: &Item, r: Rect) {
        let (left, right) = (ctx.ui.pressed && !ctx.ui.consumed, ctx.ui.rpressed);
        if !(left || right) || !r.contains(ctx.ui.mouse) || matches!(it, Item::Job(_)) {
            return;
        }
        ctx.ui.consumed = true;
        let key = match it {
            Item::Song(i) => {
                if *i != self.sel {
                    ctx.ui.sounds.push(Sfx::UiScroll);
                }
                self.sel = *i;
                self.sel_id = ctx.lib.songs.get(*i).map(|e| e.id.clone()).unwrap_or_default();
                uid(&format!("song:{}", self.sel_id))
            }
            Item::Folder(g, _) => {
                self.sel_folder = g.clone();
                uid(&format!("folder:{g}"))
            }
            Item::Job(_) => return,
        };
        self.tree_focus = false;
        if right {
            self.open_context_menu(ctx, ctx.ui.mouse + vec2(2.0, 2.0), Some(it.clone()));
            return;
        }
        if self.last_click.0 == key && ctx.time - self.last_click.1 < 0.4 {
            self.acts.push(Act::Open(None));
            self.last_click = (0, -10.0);
        } else {
            self.last_click = (key, ctx.time);
        }
    }

    /// Right-click on empty space in the list.
    fn background_clicks(&mut self, ctx: &mut Ctx, r: Rect) {
        if ctx.ui.rpressed && r.contains(ctx.ui.mouse) && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            self.open_context_menu(ctx, ctx.ui.mouse + vec2(2.0, 2.0), None);
        }
    }

    // ------------------------------------------------------------ context menu

    fn open_context_menu(&mut self, ctx: &Ctx, at: Vec2, it: Option<Item>) {
        let items = match it {
            Some(Item::Song(i)) => self.song_menu(ctx, i),
            Some(Item::Folder(g, _)) => vec![MenuItem::new(M_OPEN, t!("editor.ex.open_folder", name = Place::Genre(g).name())).icon(Icon::Folder).keys("Enter")],
            _ => self.list_menu(),
        };
        self.kit.open_menu(uid(MENU_ID), at, items);
    }

    fn song_menu(&self, ctx: &Ctx, i: usize) -> Vec<MenuItem> {
        let Some(e) = ctx.lib.songs.get(i) else { return Vec::new() };
        let open = !e.protected();
        let f = self.facts(i);
        let mut v: Vec<MenuItem> = Difficulty::ALL
            .iter()
            .enumerate()
            .map(|(d, dd)| {
                let state = match f.map(|f| f.charts[d]) {
                    Some(Chart::Hand) => t!("editor.ex.state_hand"),
                    Some(Chart::Auto) => t!("editor.ex.state_auto"),
                    _ => t!("editor.ex.state_new"),
                };
                MenuItem::new(M_EDIT + d as u32, t!("editor.ex.edit_chart", diff = dd.name())).icon(Icon::Pen).keys(state).checked(d == self.diff).enabled(open)
            })
            .collect();
        if super::unseal::allowed(e) {
            v.push(MenuItem::new(M_UNSEAL, t!("editor.ex.unseal")).icon(Icon::Unlock).sep());
        }
        v.push(MenuItem::new(M_REVEAL, t!("editor.ex.reveal")).icon(Icon::Folder).enabled(open).sep());
        let video = f.is_some_and(|f| f.video);
        v.push(MenuItem::new(M_VIDEO, if video { t!("editor.ex.video_change") } else { t!("editor.ex.video_set") }).icon(Icon::Image).enabled(open));
        if video {
            v.push(MenuItem::new(M_VIDEO_CLEAR, t!("editor.ex.video_remove")).icon(Icon::Trash).enabled(open));
        }
        let published = f.is_some_and(|f| f.published);
        let busy = self.online.job.is_some() || self.online.unpublish_job.is_some();
        v.push(MenuItem::new(M_PUBLISH, if published { t!("editor.ex.update_online") } else { t!("editor.ex.publish") }).icon(Icon::Export).enabled(open && !busy).sep());
        if published {
            v.push(MenuItem::new(M_UNPUBLISH, t!("editor.ex.unpublish")).icon(Icon::Close).enabled(!busy));
        }
        v.push(MenuItem::new(M_MAPS, t!("editor.ex.my_maps")).icon(Icon::Layers));
        let tags = !Self::tags_locked(ctx, e);
        v.push(MenuItem::new(M_GENRE, t!("editor.ex.genre")).icon(Icon::Text).keys("Ctrl+G").enabled(tags).sep());
        v.push(MenuItem::new(M_MOODS, t!("editor.ex.moods")).icon(Icon::Palette).keys("Ctrl+M").enabled(tags));
        v
    }

    fn list_menu(&self) -> Vec<MenuItem> {
        vec![
            MenuItem::new(M_IMPORT, t!("editor.ex.import")).icon(Icon::Plus),
            MenuItem::new(M_FOLDER, t!("editor.ex.songs_folder")).icon(Icon::Folder),
            MenuItem::new(M_DETAILS, t!("editor.ex.details")).icon(Icon::Menu).keys("Ctrl+1").checked(self.view == View::Details).sep(),
            MenuItem::new(M_ICONS, t!("editor.ex.icons")).icon(Icon::Grid).keys("Ctrl+2").checked(self.view == View::Icons),
            MenuItem::new(M_REFRESH, t!("editor.ex.refresh")).icon(Icon::Loop).keys("F5").sep(),
        ]
    }

    /// The context menu's pick from last frame.
    fn menu_picked(&mut self) {
        let Some(m) = self.kit.menu_pick(uid(MENU_ID)) else { return };
        let act = match m {
            d if d < M_EDIT + 4 => Some(Act::Open(Some((d - M_EDIT) as usize))),
            M_REVEAL => Some(Act::Reveal),
            M_VIDEO => Some(Act::Video),
            M_VIDEO_CLEAR => Some(Act::VideoClear),
            M_GENRE => Some(Act::Genre),
            M_MOODS => Some(Act::Moods),
            M_IMPORT => Some(Act::Import),
            M_FOLDER => Some(Act::SongsFolder),
            M_DETAILS => Some(Act::View(View::Details)),
            M_ICONS => Some(Act::View(View::Icons)),
            M_OPEN => Some(Act::Open(None)),
            M_REFRESH => Some(Act::Refresh),
            M_UNSEAL => Some(Act::Unseal),
            M_PUBLISH => {
                self.online.click_publish = true;
                None
            }
            M_UNPUBLISH => {
                self.online.click_unpublish = true;
                None
            }
            M_MAPS => {
                self.online.click_maps = true;
                None
            }
            _ => None,
        };
        if let Some(a) = act {
            self.acts.push(a);
        }
    }

    /// Shift+F10 / Menu / X: the context menu on the selection (or the list's own).
    fn context_menu_key(&mut self, ctx: &mut Ctx, list: Rect) {
        if !std::mem::take(&mut self.menu_key) || self.kit.overlay_open() {
            return;
        }
        let it = if self.place().has_folders() {
            self.folders().into_iter().find(|(g, _)| *g == self.sel_folder).map(|(g, n)| Item::Folder(g, n))
        } else {
            ctx.lib.songs.get(self.sel).map(|_| Item::Song(self.sel))
        };
        let at = match (&it, self.sel_rect) {
            (Some(_), Some(r)) => vec2(r.x + 48.0, r.y + r.h - 4.0),
            _ => vec2(list.x + 24.0, list.y + HEAD_H + 8.0),
        };
        self.open_context_menu(ctx, at, it);
    }

    // ------------------------------------------------------------ title bar, toolbar

    fn draw_titlebar(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        draw::grad_v(r, hex(0x2a2e33), hex(0x212529));
        draw_rectangle(r.x, r.y + r.h - 1.0, r.w, 1.0, HAIR);
        let g = &ctx.gfx;
        let cy = r.y + r.h / 2.0;
        draw::aa_disc(vec2(r.x + 18.0, cy), 7.0, acc);
        draw::aa_disc(vec2(r.x + 16.0, cy - 2.0), 2.4, alpha(WHITE, 0.8));
        draw::text_t(g, F::UiBold, "STUDIO", r.x + 32.0, cy + 1.0, 12.0, 0.3, TEXT, Align::Left);
        draw_rectangle(r.x + 104.0, r.y + 8.0, 1.0, r.h - 16.0, HAIR_HI);
        draw::text_t(g, F::UiSemi, "Song Builder", r.x + 118.0, cy + 1.0, 14.0, 0.02, TEXT_DIM, Align::Left);
        // Right: the account (publishing needs it) and the way back to the main menu.
        let bw = (draw::measure(g, F::UiSemi, t!("editor.ex.main_menu"), 14.0, 0.02) + 72.0).max(144.0);
        let back = Rect::new(r.x + r.w - bw - 6.0, r.y + 3.0, bw, r.h - 6.0);
        let over = ctx.ui.hover(back);
        if over {
            draw_rectangle(back.x, back.y, back.w, back.h, PANEL_HI);
            self.kit.tip(uid("ex_menu"), back, t!("editor.ex.back_menu_tip"), "Esc");
        }
        icons::draw(Icon::Left, vec2(back.x + 14.0, cy), 13.0, if over { TEXT } else { TEXT_DIM });
        draw::text_t(g, F::UiSemi, t!("editor.ex.main_menu"), back.x + 28.0, cy + 1.0, 14.0, 0.02, if over { WHITE } else { TEXT_DIM }, Align::Left);
        kit::keys_text(g, "Esc", back.x + back.w - 10.0, cy + 1.0, TEXT_FAINT);
        if over && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            ctx.ui.sounds.push(Sfx::UiBack);
            self.back = true;
        }
        let (label, col) = match ctx.account.status {
            Status::Online => (format!("tokigame.com · {}", ctx.account.user.as_ref().map(|u| u.username.as_str()).unwrap_or(t!("editor.ex.signed_in"))), MINT),
            Status::Offline => (format!("tokigame.com · {}", t!("editor.ex.offline")), AMBER),
            _ => (format!("tokigame.com · {}", t!("editor.ex.logged_out")), TEXT_FAINT),
        };
        let x = back.x - 20.0;
        let w = draw::measure(g, F::Ui, &label, 13.0, 0.0);
        draw::text_t(g, F::Ui, &label, x, cy + 1.0, 13.0, 0.0, TEXT_DIM, Align::Right);
        draw::aa_disc(vec2(x - w - 10.0, cy), 3.5, col);
    }

    fn draw_toolbar(&mut self, ctx: &mut Ctx, r: Rect) {
        draw::grad_v(r, PANEL_HEAD, PANEL);
        draw_rectangle(r.x, r.y + r.h - 1.0, r.w, 1.0, HAIR);
        let b = 36.0;
        let by = r.y + (r.h - b) / 2.0;
        let mut x = r.x + 10.0;
        let place = self.place();
        let (can_back, can_fwd, up) = (self.at > 0, self.at + 1 < self.nav.len(), place.parent());
        let ui = &mut ctx.ui;
        let g = &ctx.gfx;
        if self.kit.icon_button(ui, g, "ex_back", Rect::new(x, by, b, b), Icon::Left, t!("editor.ex.back"), "Alt+←", false, can_back) {
            self.acts.push(Act::Back);
        }
        x += b + 2.0;
        if self.kit.icon_button(ui, g, "ex_fwd", Rect::new(x, by, b, b), Icon::Right, t!("editor.ex.forward"), "Alt+→", false, can_fwd) {
            self.acts.push(Act::Forward);
        }
        x += b + 2.0;
        let up_tip = up.as_ref().map(|p| t!("editor.ex.up_to", name = p.name())).unwrap_or_else(|| t!("editor.ex.up").into());
        if self.kit.icon_button(ui, g, "ex_up", Rect::new(x, by, b, b), Icon::Up, &up_tip, "Alt+↑", false, up.is_some()) {
            self.acts.push(Act::Up);
        }
        x += b + 2.0;
        if self.kit.icon_button(ui, g, "ex_refresh", Rect::new(x, by, b, b), Icon::Loop, t!("editor.ex.refresh"), "F5", false, true) {
            self.acts.push(Act::Refresh);
        }
        x += b + 12.0;
        // Right cluster: view switch, search.
        let vx = r.x + r.w - 10.0 - b * 2.0 - 2.0;
        if self.kit.icon_button(ui, g, "ex_details", Rect::new(vx, by, b, b), Icon::Menu, t!("editor.ex.details"), "Ctrl+1", self.view == View::Details, true) {
            self.acts.push(Act::View(View::Details));
        }
        if self.kit.icon_button(ui, g, "ex_icons", Rect::new(vx + b + 2.0, by, b, b), Icon::Grid, t!("editor.ex.icons"), "Ctrl+2", self.view == View::Icons, true) {
            self.acts.push(Act::View(View::Icons));
        }
        let sw = 340.0;
        let sr = Rect::new(vx - 14.0 - sw, by, sw, b);
        let ph = t!("editor.ex.search_in", place = place.name());
        if self.kit.search(ui, g, SEARCH_FIELD, sr, &mut self.query, &ph) {
            self.reveal = true;
            self.scroll = 0.0;
        }
        // The breadcrumb, in an address bar between the two.
        let ar = Rect::new(x, by, sr.x - 12.0 - x, b);
        draw_rectangle(ar.x, ar.y, ar.w, ar.h, FIELD);
        kit::hair(ar, HAIR);
        let cy = ar.y + ar.h / 2.0;
        icons::draw(place.icon(), vec2(ar.x + 18.0, cy), 15.0, ctx.stage.accent);
        let mut cx = ar.x + 34.0;
        let trail = place.trail();
        for (i, p) in trail.iter().enumerate() {
            let last = i + 1 == trail.len();
            let name = p.name();
            let w = draw::measure(g, F::UiSemi, &name, 14.0, 0.02) + 14.0;
            let seg = Rect::new(cx, ar.y + 4.0, w, ar.h - 8.0);
            let over = ui.hover(seg) && !last;
            if over {
                draw_rectangle(seg.x, seg.y, seg.w, seg.h, PANEL_HI);
                if ui.pressed && !ui.consumed {
                    ui.consumed = true;
                    self.acts.push(Act::Go(p.clone()));
                }
            }
            draw::text_t(
                g,
                F::UiSemi,
                &name,
                cx + 7.0,
                cy + 1.0,
                14.0,
                0.02,
                if last {
                    TEXT
                } else if over {
                    WHITE
                } else {
                    TEXT_DIM
                },
                Align::Left,
            );
            cx += w;
            if !last {
                icons::draw(Icon::Right, vec2(cx + 6.0, cy), 12.0, TEXT_FAINT);
                cx += 12.0;
            }
        }
        if !self.query.trim().is_empty() {
            icons::draw(Icon::Right, vec2(cx + 6.0, cy), 12.0, TEXT_FAINT);
            let q = draw::fit(g, F::UiSemi, &t!("editor.ex.search_for", query = self.query.trim()), 14.0, 0.02, ar.x + ar.w - cx - 30.0);
            draw::text_t(g, F::UiSemi, &q, cx + 19.0, cy + 1.0, 14.0, 0.02, ctx.stage.accent, Align::Left);
        }
    }

    // ------------------------------------------------------------ places

    fn draw_tree(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        draw_rectangle(r.x, r.y, r.w, r.h, PANEL);
        draw_rectangle(r.x + r.w - 1.0, r.y, 1.0, r.h, HAIR);
        let count = |p: &Place| self.index.iter().filter(|f| f.in_place(p)).count();
        let genres = places::genres(&self.index);
        // (header, [(place, indent, count)])
        let mut rows: Vec<(Option<&str>, Option<(Place, f32, usize)>)> = vec![(Some(t!("editor.ex.tree_library")), None)];
        rows.push((None, Some((Place::Library, 0.0, count(&Place::Library)))));
        for p in [Place::Studio, Place::Mine, Place::Player] {
            let n = count(&p);
            rows.push((None, Some((p, 1.0, n))));
        }
        rows.push((None, Some((Place::Packages, 0.0, count(&Place::Packages)))));
        rows.push((Some(t!("editor.ex.tree_smart")), None));
        for p in [Place::HandMade, Place::Auto] {
            let n = count(&p);
            rows.push((None, Some((p, 0.0, n))));
        }
        rows.push((Some(t!("editor.ex.tree_genres")), None));
        rows.push((None, Some((Place::Genres, 0.0, genres.len()))));
        for (gname, n) in &genres {
            rows.push((None, Some((Place::Genre(gname.clone()), 1.0, *n))));
        }
        let head_h = 34.0;
        let row_h = 30.0;
        let content: f32 = rows.iter().map(|(h, _)| if h.is_some() { head_h } else { row_h }).sum::<f32>() + 16.0;
        let view = Rect::new(r.x, r.y + 6.0, r.w - 1.0, r.h - 12.0);
        // Keep the current place in view while the keyboard walks the tree.
        if self.tree_focus {
            let mut y = 0.0;
            for (h, p) in &rows {
                let rh = if h.is_some() { head_h } else { row_h };
                if p.as_ref().is_some_and(|(p, _, _)| *p == self.place()) {
                    if y < self.tree_scroll {
                        self.tree_scroll = y;
                    } else if y + rh > self.tree_scroll + view.h {
                        self.tree_scroll = y + rh - view.h;
                    }
                }
                y += rh;
            }
        }
        self.kit.scroll(&mut ctx.ui, view, &mut self.tree_scroll, content);
        let place = self.place();
        let mut y = view.y - self.tree_scroll;
        for (head, row) in rows {
            let rh = if head.is_some() { head_h } else { row_h };
            let rr = Rect::new(view.x + 6.0, y, view.w - 12.0, rh);
            y += rh;
            if rr.y < view.y - 0.5 || rr.y + rr.h > view.y + view.h + 0.5 {
                continue;
            }
            let g = &ctx.gfx;
            if let Some(h) = head {
                draw::text_t(g, F::UiBold, h, rr.x + 8.0, rr.y + rr.h - 11.0, 11.0, 0.2, TEXT_FAINT, Align::Left);
                continue;
            }
            let Some((p, indent, n)) = row else { continue };
            let on = p == place;
            let over = ctx.ui.hover(rr);
            if on {
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, alpha(acc, if self.tree_focus { 0.30 } else { 0.18 }));
                draw_rectangle(rr.x, rr.y, 2.0, rr.h, acc);
                if self.tree_focus {
                    kit::hair(rr, alpha(acc, 0.9));
                }
            } else if over {
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, PANEL_HI);
            }
            let x = rr.x + 12.0 + indent * 18.0;
            if indent > 0.0 {
                // Tree guide.
                draw_rectangle(rr.x + 19.0, rr.y, 1.0, rr.h, HAIR_HI);
            }
            let ic = if on { brighten(acc, 0.3) } else { TEXT_DIM };
            icons::draw(p.icon(), vec2(x + 7.0, rr.y + rr.h / 2.0), 15.0, ic);
            let label = draw::fit(g, F::UiSemi, &p.name(), 14.0, 0.02, rr.x + rr.w - x - 70.0);
            let empty = n == 0 && p != Place::Library;
            let tc = if on {
                WHITE
            } else if empty {
                TEXT_FAINT
            } else {
                TEXT
            };
            draw::text_t(g, F::UiSemi, &label, x + 22.0, rr.y + rr.h / 2.0 + 1.0, 14.0, 0.02, tc, Align::Left);
            draw::text_t(g, F::Ui, &n.to_string(), rr.x + rr.w - 10.0, rr.y + rr.h / 2.0 + 1.0, 12.0, 0.0, if on { TEXT } else { TEXT_FAINT }, Align::Right);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.acts.push(Act::Go(p));
            }
        }
    }

    // ------------------------------------------------------------ details view

    /// x and width of each details column inside `r`.
    fn columns(r: Rect) -> Vec<(Col, f32, f32)> {
        let fixed: f32 = COL_W.iter().map(|(_, w)| w).sum();
        let pad = 12.0;
        let room = r.w - pad * 2.0 - 8.0;
        // A narrow window (a square one) squeezes the other columns before the name.
        let k = ((room - 260.0) / fixed).clamp(0.6, 1.0);
        let name_w = room - fixed * k;
        let mut x = r.x + pad;
        let mut v = vec![(Col::Name, x, name_w)];
        x += name_w;
        for (c, w) in COL_W {
            v.push((c, x, w * k));
            x += w * k;
        }
        v
    }

    fn draw_details(&mut self, ctx: &mut Ctx, r: Rect, items: &[Item]) {
        let acc = ctx.stage.accent;
        let cols = Self::columns(r);
        // Header.
        let hr = Rect::new(r.x, r.y, r.w, HEAD_H);
        draw_rectangle(hr.x, hr.y, hr.w, hr.h, PANEL_HEAD);
        draw_rectangle(hr.x, hr.y + hr.h - 1.0, hr.w, 1.0, HAIR);
        let folders = self.place().has_folders();
        for (i, (c, x, w)) in cols.iter().enumerate() {
            let cr = Rect::new(*x, hr.y, *w, hr.h);
            let sortable = !folders || matches!(c, Col::Name);
            let over = sortable && ctx.ui.hover(cr);
            if over {
                draw_rectangle(cr.x, cr.y, cr.w, cr.h - 1.0, PANEL_HI);
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    ctx.ui.sounds.push(Sfx::UiToggle);
                    self.acts.push(Act::Sort(*c));
                }
            }
            if i > 0 {
                draw_rectangle(cr.x, cr.y + 8.0, 1.0, cr.h - 16.0, HAIR_HI);
            }
            // Folders have a name, a song count and a date.
            let label = match c {
                Col::Artist if folders => t!("editor.col.songs"),
                Col::Bpm | Col::Length | Col::Charts if folders => "",
                _ => c.label(),
            };
            let on = self.sort == *c;
            let g = &ctx.gfx;
            let (tx, align) = Self::cell_text_x(*c, *x, *w);
            let col = if on { TEXT } else { TEXT_DIM };
            draw::text_t(g, F::UiBold, label, tx, cr.y + cr.h / 2.0 + 1.0, 11.0, 0.16, col, align);
            if on && sortable {
                let lw = draw::measure(g, F::UiBold, label, 11.0, 0.16);
                let ax = if align == Align::Right { tx - lw - 10.0 } else { tx + lw + 10.0 };
                icons::draw(if self.desc { Icon::Down } else { Icon::Up }, vec2(ax, cr.y + cr.h / 2.0), 12.0, acc);
            }
        }
        // Rows.
        let body = Rect::new(r.x, r.y + HEAD_H, r.w, r.h - HEAD_H);
        let visible = ((body.h - 4.0) / ROW_H).floor().max(1.0) as usize;
        self.page = visible.saturating_sub(1).max(1);
        self.grid_cols = 1;
        let sel_i = items.iter().position(|it| self.is_selected(it));
        self.scroll_rows(ctx, body, items.len(), visible, sel_i);
        let first = self.scroll as usize;
        self.sel_rect = None;
        for (k, it) in items.iter().enumerate().skip(first).take(visible) {
            let rr = Rect::new(body.x, body.y + (k - first) as f32 * ROW_H, body.w - 8.0, ROW_H);
            self.item_clicks(ctx, it, rr);
            let sel = self.is_selected(it);
            let over = ctx.ui.hover(rr) && !self.kit.overlay_open();
            if sel {
                self.sel_rect = Some(rr);
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, alpha(acc, if self.tree_focus { 0.10 } else { 0.20 }));
                draw_rectangle(rr.x, rr.y, 2.0, rr.h, if self.tree_focus { alpha(acc, 0.5) } else { acc });
            } else if over {
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, alpha(PANEL_HI, 0.7));
            } else if k % 2 == 1 {
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, alpha(WHITE, 0.018));
            }
            match it {
                Item::Song(i) => self.song_row(ctx, *i, rr, &cols, sel),
                Item::Folder(g, n) => self.folder_row(ctx, g, *n, rr, &cols, sel),
                Item::Job(j) => Self::job_row(ctx, *j, rr, &cols),
            }
        }
        self.background_clicks(ctx, body);
    }

    /// Where a column's text goes: numbers right-aligned, the rest from the left.
    fn cell_text_x(c: Col, x: f32, w: f32) -> (f32, Align) {
        match c {
            Col::Bpm | Col::Length => (x + w - 14.0, Align::Right),
            Col::Charts => (x + 14.0, Align::Left),
            Col::Name => (x + 8.0, Align::Left),
            _ => (x + 12.0, Align::Left),
        }
    }

    /// Wheel scrolling by whole rows; keyboard moves keep the selection in view.
    fn scroll_rows(&mut self, ctx: &mut Ctx, body: Rect, rows: usize, visible: usize, sel: Option<usize>) {
        let max = rows.saturating_sub(visible) as f32;
        if ctx.ui.hover(body) && ctx.ui.wheel != 0.0 && !self.kit.overlay_open() {
            self.scroll -= ctx.ui.wheel.signum() * if self.view == View::Icons { 1.0 } else { 3.0 };
        }
        if std::mem::take(&mut self.reveal) {
            if let Some(s) = sel {
                let s = s as f32;
                if s < self.scroll {
                    self.scroll = s;
                } else if s >= self.scroll + visible as f32 {
                    self.scroll = s + 1.0 - visible as f32;
                }
            }
        }
        self.scroll = self.scroll.clamp(0.0, max).round();
        if max > 0.0 {
            // Scrollbar.
            let k = visible as f32 / rows as f32;
            let bh = (body.h * k).max(28.0);
            let by = body.y + (body.h - bh) * (self.scroll / max);
            draw_rectangle(body.x + body.w - 6.0, by + 2.0, 3.0, bh - 4.0, alpha(TEXT_DIM, 0.45));
        }
    }

    fn song_row(&mut self, ctx: &mut Ctx, i: usize, r: Rect, cols: &[(Col, f32, f32)], sel: bool) {
        let Some(e) = ctx.lib.songs.get(i).cloned() else { return };
        let Some(f) = self.facts(i).cloned() else { return };
        let sealed = f.origin == Origin::Package;
        let dim = if sealed { 0.55 } else { 1.0 };
        let cy = r.y + r.h / 2.0;
        for (c, x, w) in cols {
            let (tx, align) = Self::cell_text_x(*c, *x, *w);
            match c {
                Col::Name => {
                    cover(ctx, &e, Rect::new(x + 6.0, cy - 14.0, 28.0, 28.0), dim);
                    let g = &ctx.gfx;
                    let badges = Self::badges(&f);
                    let bw = badges.len() as f32 * 20.0;
                    let t = draw::fit(g, F::UiSemi, &e.meta.title, 15.0, 0.01, w - 64.0 - bw);
                    draw::text_t(g, F::UiSemi, &t, x + 46.0, cy + 1.0, 15.0, 0.01, alpha(if sel { WHITE } else { TEXT }, dim), Align::Left);
                    let mut bx = x + 46.0 + draw::measure(g, F::UiSemi, &t, 15.0, 0.01) + 14.0;
                    for (icon, tip) in badges {
                        let br = Rect::new(bx - 9.0, cy - 9.0, 18.0, 18.0);
                        icons::draw(icon, vec2(bx, cy), 13.0, TEXT_FAINT);
                        if ctx.ui.hover(br) {
                            self.kit.tip(uid(&format!("badge:{}:{tip}", f.id)), br, tip, "");
                        }
                        bx += 20.0;
                    }
                }
                Col::Artist => {
                    let g = &ctx.gfx;
                    let a = draw::fit(g, F::Ui, &e.meta.artist, 14.0, 0.0, w - 20.0);
                    draw::text_t(g, F::Ui, &a, tx, cy + 1.0, 14.0, 0.0, alpha(if sel { TEXT } else { TEXT_DIM }, dim), align);
                }
                Col::Bpm => draw::text_t(&ctx.gfx, F::Mono, &fmt_bpm(f.bpm), tx, cy + 1.0, 13.0, 0.0, alpha(TEXT_DIM, dim), align),
                Col::Length => draw::text_t(&ctx.gfx, F::Mono, &places::length_label(f.length), tx, cy + 1.0, 13.0, 0.0, alpha(TEXT_DIM, dim), align),
                Col::Charts => {
                    let gap = ((w - 28.0) / 3.0).min(22.0);
                    pips(vec2(x + 14.0 + gap * 1.5, cy), &f.charts, 6.0, gap, dim)
                }
                Col::Modified => {
                    let m = places::modified_label(f.modified, now_unix());
                    draw::text_t(&ctx.gfx, F::Ui, &m, tx, cy + 1.0, 13.0, 0.0, alpha(TEXT_DIM, dim), align);
                }
            }
        }
    }

    /// Small marks after a song's name: sealed, video, published.
    fn badges(f: &Facts) -> Vec<(Icon, &'static str)> {
        let mut v = Vec::new();
        if f.origin == Origin::Package {
            v.push((Icon::Lock, t!("editor.ex.badge_sealed")));
        }
        if f.video {
            v.push((Icon::Image, t!("editor.ex.badge_video")));
        }
        if f.published {
            v.push((Icon::Link, t!("editor.ex.badge_published")));
        }
        v
    }

    fn folder_row(&mut self, ctx: &mut Ctx, genre: &str, n: usize, r: Rect, cols: &[(Col, f32, f32)], sel: bool) {
        let g = &ctx.gfx;
        let cy = r.y + r.h / 2.0;
        let place = Place::Genre(genre.to_string());
        let newest = self.index.iter().filter(|f| f.in_place(&place)).map(|f| f.modified).max().unwrap_or(0);
        for (c, x, w) in cols {
            let (tx, align) = Self::cell_text_x(*c, *x, *w);
            match c {
                Col::Name => {
                    icons::draw(Icon::Folder, vec2(x + 20.0, cy), 22.0, if sel { brighten(ctx.stage.accent, 0.3) } else { TEXT_DIM });
                    let t = draw::fit(g, F::UiSemi, &place.name(), 15.0, 0.01, w - 60.0);
                    draw::text_t(g, F::UiSemi, &t, x + 46.0, cy + 1.0, 15.0, 0.01, if sel { WHITE } else { TEXT }, Align::Left);
                }
                Col::Artist => draw::text_t(g, F::Ui, &tn!("editor.ex.n_songs", n), tx, cy + 1.0, 14.0, 0.0, TEXT_DIM, align),
                Col::Modified => draw::text_t(g, F::Ui, &places::modified_label(newest, now_unix()), tx, cy + 1.0, 13.0, 0.0, TEXT_DIM, align),
                _ => {}
            }
        }
    }

    fn job_row(ctx: &mut Ctx, j: usize, r: Rect, cols: &[(Col, f32, f32)]) {
        let Some(job) = ctx.lib.jobs.get(j) else { return };
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        let cy = r.y + r.h / 2.0;
        let (name_x, name_w) = (cols[0].1, cols[0].2);
        let cr = Rect::new(name_x + 6.0, cy - 14.0, 28.0, 28.0);
        draw_rectangle(cr.x, cr.y, cr.w, cr.h, FIELD_HI);
        kit::hair(cr, HAIR_HI);
        icons::draw(Icon::Wave, vec2(cr.x + 14.0, cy), 15.0, TEXT_DIM);
        let t = draw::fit(g, F::UiSemi, &job.name, 15.0, 0.01, name_w - 60.0);
        draw::text_t(g, F::UiSemi, &t, name_x + 46.0, cy + 1.0, 15.0, 0.01, TEXT_DIM, Align::Left);
        let (ax, rest) = (cols[1].1, cols.last().map(|c| c.1 + c.2).unwrap_or(r.x + r.w) - cols[1].1);
        match &job.error {
            Some(e) => {
                draw::text_t(g, F::UiBold, t!("editor.ex.import_failed"), ax + 12.0, cy + 1.0, 11.0, 0.16, CORAL, Align::Left);
                let e = draw::fit(g, F::Ui, e, 13.0, 0.0, rest - 150.0);
                draw::text_t(g, F::Ui, &e, ax + 140.0, cy + 1.0, 13.0, 0.0, TEXT_DIM, Align::Left);
            }
            None => {
                let label = t!("editor.ex.importing", stage = stage_label(&job.stage), pct = format!("{:.0}", job.progress * 100.0));
                draw::text_t(g, F::UiBold, &label, ax + 12.0, cy + 1.0, 11.0, 0.16, acc, Align::Left);
                let bar = Rect::new(ax + 260.0, cy - 2.0, rest - 290.0, 4.0);
                draw_rectangle(bar.x, bar.y, bar.w, bar.h, alpha(WHITE, 0.08));
                draw_rectangle(bar.x, bar.y, bar.w * clamp01(job.progress), bar.h, acc);
            }
        }
    }

    // ------------------------------------------------------------ icons view

    fn draw_icons(&mut self, ctx: &mut Ctx, r: Rect, items: &[Item]) {
        let acc = ctx.stage.accent;
        let pad = 18.0;
        let avail = r.w - pad * 2.0 - 8.0;
        let cols = ((avail + TILE_GAP) / (TILE_MIN + TILE_GAP)).floor().max(1.0) as usize;
        let tw = (avail - (cols - 1) as f32 * TILE_GAP) / cols as f32;
        let cs = tw - 24.0;
        let th = cs + 92.0;
        let body = Rect::new(r.x, r.y, r.w, r.h);
        let rows_visible = ((body.h - pad) / (th + TILE_GAP)).floor().max(1.0) as usize;
        self.grid_cols = cols;
        self.page = rows_visible;
        let rows = items.len().div_ceil(cols);
        let sel_row = items.iter().position(|it| self.is_selected(it)).map(|i| i / cols);
        self.scroll_rows(ctx, body, rows, rows_visible, sel_row);
        let first = self.scroll as usize;
        self.sel_rect = None;
        for (k, it) in items.iter().enumerate().skip(first * cols).take(rows_visible * cols) {
            let (row, col) = (k / cols - first, k % cols);
            let tr = Rect::new(r.x + pad + col as f32 * (tw + TILE_GAP), r.y + pad + row as f32 * (th + TILE_GAP), tw, th);
            self.item_clicks(ctx, it, tr);
            let sel = self.is_selected(it);
            let over = ctx.ui.hover(tr) && !self.kit.overlay_open();
            if sel {
                self.sel_rect = Some(tr);
                draw_rectangle(tr.x, tr.y, tr.w, tr.h, alpha(acc, if self.tree_focus { 0.08 } else { 0.16 }));
                kit::hair(tr, alpha(acc, if self.tree_focus { 0.45 } else { 0.9 }));
            } else if over {
                draw_rectangle(tr.x, tr.y, tr.w, tr.h, alpha(PANEL_HI, 0.7));
            }
            let cr = Rect::new(tr.x + 12.0, tr.y + 12.0, cs, cs);
            let tx = tr.x + tr.w / 2.0;
            let ty = cr.y + cr.h + 22.0;
            match it {
                Item::Song(i) => {
                    let Some(e) = ctx.lib.songs.get(*i).cloned() else { continue };
                    let Some(f) = self.facts(*i).cloned() else { continue };
                    let dim = if f.origin == Origin::Package { 0.55 } else { 1.0 };
                    cover(ctx, &e, cr, dim);
                    // Badges on the cover's corner.
                    let badges = Self::badges(&f);
                    if !badges.is_empty() {
                        let bw = badges.len() as f32 * 22.0 + 6.0;
                        let br = Rect::new(cr.x + cr.w - bw - 6.0, cr.y + 6.0, bw, 26.0);
                        draw_rectangle(br.x, br.y, br.w, br.h, alpha(BLACK, 0.6));
                        for (n, (icon, _)) in badges.iter().enumerate() {
                            icons::draw(*icon, vec2(br.x + 14.0 + n as f32 * 22.0, br.y + 13.0), 14.0, TEXT);
                        }
                    }
                    let g = &ctx.gfx;
                    let t = draw::fit(g, F::UiSemi, &e.meta.title, 15.0, 0.01, tw - 16.0);
                    draw::text_t(g, F::UiSemi, &t, tx, ty, 15.0, 0.01, alpha(if sel { WHITE } else { TEXT }, dim), Align::Center);
                    let a = draw::fit(g, F::Ui, &e.meta.artist, 13.0, 0.0, tw - 16.0);
                    draw::text_t(g, F::Ui, &a, tx, ty + 21.0, 13.0, 0.0, alpha(TEXT_DIM, dim), Align::Center);
                    pips(vec2(tx, ty + 46.0), &f.charts, 5.0, 18.0, dim);
                }
                Item::Folder(gname, n) => {
                    draw_rectangle(cr.x, cr.y, cr.w, cr.h, alpha(FIELD, 0.7));
                    icons::draw(Icon::Folder, vec2(cr.x + cr.w / 2.0, cr.y + cr.h / 2.0), cs * 0.5, if sel { brighten(acc, 0.2) } else { TEXT_DIM });
                    let g = &ctx.gfx;
                    let t = draw::fit(g, F::UiSemi, &Place::Genre(gname.clone()).name(), 15.0, 0.01, tw - 16.0);
                    draw::text_t(g, F::UiSemi, &t, tx, ty, 15.0, 0.01, if sel { WHITE } else { TEXT }, Align::Center);
                    draw::text_t(g, F::Ui, &tn!("editor.ex.n_songs", *n), tx, ty + 21.0, 13.0, 0.0, TEXT_DIM, Align::Center);
                }
                Item::Job(j) => {
                    let Some(job) = ctx.lib.jobs.get(*j) else { continue };
                    draw_rectangle(cr.x, cr.y, cr.w, cr.h, FIELD_HI);
                    kit::hair(cr, HAIR_HI);
                    icons::draw(Icon::Wave, vec2(cr.x + cr.w / 2.0, cr.y + cr.h / 2.0 - 10.0), cs * 0.3, TEXT_DIM);
                    let bar = Rect::new(cr.x + 16.0, cr.y + cr.h - 30.0, cr.w - 32.0, 4.0);
                    draw_rectangle(bar.x, bar.y, bar.w, bar.h, alpha(WHITE, 0.08));
                    let failed = job.error.is_some();
                    draw_rectangle(bar.x, bar.y, bar.w * if failed { 1.0 } else { clamp01(job.progress) }, bar.h, if failed { CORAL } else { acc });
                    let g = &ctx.gfx;
                    let t = draw::fit(g, F::UiSemi, &job.name, 15.0, 0.01, tw - 16.0);
                    draw::text_t(g, F::UiSemi, &t, tx, ty, 15.0, 0.01, TEXT_DIM, Align::Center);
                    let s = if failed { t!("editor.ex.import_failed").to_string() } else { format!("{} {:.0}%", stage_label(&job.stage), job.progress * 100.0) };
                    draw::text_t(g, F::UiBold, &s, tx, ty + 21.0, 11.0, 0.16, if failed { CORAL } else { acc }, Align::Center);
                }
            }
        }
        self.background_clicks(ctx, body);
    }

    // ------------------------------------------------------------ empty list

    fn draw_empty(&mut self, ctx: &mut Ctx, r: Rect) {
        let place = self.place();
        let q = self.query.trim().to_string();
        let (icon, head, body): (Icon, String, &str) = if !q.is_empty() {
            (Icon::Search, t!("editor.ex.no_match", place = place.name(), query = q), t!("editor.ex.no_match_body"))
        } else {
            match place {
                Place::Library | Place::Mine => {
                    (Icon::Wave, t!("editor.ex.empty_mine").into(), t!("editor.ex.empty_mine_body"))
                }
                Place::Studio => (Icon::Star, t!("editor.ex.empty_studio").into(), t!("editor.ex.empty_studio_body")),
                Place::Player => (Icon::Ball, t!("editor.ex.empty_player").into(), t!("editor.ex.empty_player_body")),
                Place::Packages => (Icon::Lock, t!("editor.ex.empty_packages").into(), t!("editor.ex.empty_packages_body")),
                Place::HandMade => (Icon::Pen, t!("editor.ex.empty_hand").into(), t!("editor.ex.empty_hand_body")),
                Place::Auto => (Icon::Wand, t!("editor.ex.empty_auto").into(), t!("editor.ex.empty_auto_body")),
                Place::Genres | Place::Genre(_) => (Icon::Folder, t!("editor.ex.empty_genres").into(), t!("editor.ex.empty_genres_body")),
            }
        };
        let cx = r.x + r.w / 2.0;
        let cy = r.y + r.h * 0.4;
        let g = &ctx.gfx;
        icons::draw(icon, vec2(cx, cy - 64.0), 44.0, TEXT_FAINT);
        let head = draw::fit(g, F::UiBold, &head, 20.0, 0.02, r.w - 80.0);
        draw::text_t(g, F::UiBold, &head, cx, cy, 20.0, 0.02, TEXT, Align::Center);
        for (i, l) in crate::ui::wrap_text(g, F::Ui, body, 15.0, 0.0, 560.0).iter().enumerate() {
            draw::text_t(g, F::Ui, l, cx, cy + 34.0 + i as f32 * 22.0, 15.0, 0.0, TEXT_DIM, Align::Center);
        }
        let br = Rect::new(cx - 130.0, cy + 96.0, 260.0, 40.0);
        if !q.is_empty() {
            if self.kit.button(&mut ctx.ui, &ctx.gfx, "ex_clear", br, t!("editor.ex.clear_search"), Some(Icon::Close), false, true) {
                self.query.clear();
            }
        } else if matches!(place, Place::Library | Place::Mine) && self.kit.button(&mut ctx.ui, &ctx.gfx, "ex_import_empty", br, t!("editor.ex.import_button"), Some(Icon::Plus), true, true) {
            self.acts.push(Act::Import);
        }
    }

    // ------------------------------------------------------------ status bar

    fn draw_status(&mut self, ctx: &mut Ctx, r: Rect, items: &[Item]) {
        let g = &ctx.gfx;
        draw_rectangle(r.x, r.y, r.w, r.h, hex(0x1a1d20));
        draw_rectangle(r.x, r.y, r.w, 1.0, HAIR);
        let cy = r.y + r.h / 2.0 + 1.0;
        let place = self.place();
        let n = items.iter().filter(|i| !matches!(i, Item::Job(_))).count();
        let what = if place.has_folders() { tn!("editor.ex.n_folders", n) } else { tn!("editor.ex.n_songs", n) };
        let mut parts: Vec<(String, Color)> = vec![(what, TEXT_DIM)];
        if !self.query.trim().is_empty() {
            parts[0].0 = tn!("editor.ex.found_in", n, place = place.name());
        }
        if let Some((h, id, d)) = &self.loading {
            let title = ctx.lib.find(id).map(|e| e.meta.title.clone()).unwrap_or_default();
            parts.push((t!("editor.ex.opening", title = title, diff = Difficulty::from_index(*d).name(), pct = format!("{:.0}", h.progress() * 100.0)), ctx.stage.accent));
        } else if let Some(e) = ctx.lib.songs.get(self.sel) {
            let d = Difficulty::from_index(self.diff);
            let state = match self.facts(self.sel).map(|f| f.charts[self.diff]) {
                Some(Chart::Hand) => t!("editor.ex.state_hand"),
                Some(Chart::Auto) => t!("editor.ex.state_auto_long"),
                _ => t!("editor.ex.state_none"),
            };
            parts.push((t!("editor.ex.selected_song", title = e.meta.title, diff = d.name(), state = state), TEXT));
        } else if place.has_folders() && !items.is_empty() {
            parts.push((t!("editor.ex.selected", name = Place::Genre(self.sel_folder.clone()).name()), TEXT));
        }
        let mut x = r.x + 12.0;
        for (i, (t, c)) in parts.iter().enumerate() {
            if i > 0 {
                draw_rectangle(x, r.y + 7.0, 1.0, r.h - 14.0, HAIR_HI);
                x += 12.0;
            }
            let t = draw::fit(g, F::Ui, t, 12.0, 0.0, r.w * 0.42);
            draw::text_t(g, F::Ui, &t, x, cy, 12.0, 0.0, *c, Align::Left);
            x += draw::measure(g, F::Ui, &t, 12.0, 0.0) + 12.0;
        }
        // Keys, right-aligned (controller buttons while a controller is in use).
        let pad = crate::prompts::active();
        let hints: Vec<(&str, &str)> = if self.tree_focus {
            if pad {
                vec![("↑ ↓", t!("editor.ex.key_places")), ("TAB", t!("editor.ex.key_files")), ("ESC", t!("editor.ex.main_menu"))]
            } else {
                vec![("↑↓", t!("editor.ex.key_places")), ("Tab", t!("editor.ex.key_files")), ("Esc", t!("editor.ex.main_menu"))]
            }
        } else if place.has_folders() {
            if pad {
                vec![("↑ ↓ ← →", t!("editor.ex.key_select")), ("ENTER", t!("editor.ex.key_open")), ("TAB", t!("editor.ex.key_places")), ("ESC", t!("editor.ex.main_menu"))]
            } else {
                vec![(if self.view == View::Icons { "↑↓←→" } else { "↑↓" }, t!("editor.ex.key_select")), ("Enter", t!("editor.ex.key_open")), ("Alt+↑", t!("editor.ex.up")), ("Tab", t!("editor.ex.key_places")), ("Esc", t!("editor.ex.main_menu"))]
            }
        } else if pad {
            vec![("↑ ↓ ← →", t!("editor.ex.key_select")), ("Q E", t!("editor.ex.key_diff")), ("ENTER", t!("editor.ex.key_edit")), ("F", t!("editor.ex.key_options")), ("P", t!("editor.ex.key_view")), ("TAB", t!("editor.ex.key_places")), ("ESC", t!("editor.ex.main_menu"))]
        } else {
            let icons_view = self.view == View::Icons;
            vec![
                (if icons_view { "↑↓←→" } else { "↑↓" }, t!("editor.ex.key_select")),
                (if icons_view { "Shift+←→" } else { "←→" }, t!("editor.ex.key_diff")),
                ("Enter", t!("editor.ex.key_edit")),
                ("Ctrl+F", t!("editor.ex.key_search")),
                ("Tab", t!("editor.ex.key_places")),
                ("Esc", t!("editor.ex.main_menu")),
            ]
        };
        let mut x = r.x + r.w - 12.0;
        for (keys, label) in hints.iter().rev() {
            let lw = draw::measure(g, F::Ui, label, 12.0, 0.0);
            draw::text_t(g, F::Ui, label, x, cy, 12.0, 0.0, TEXT_DIM, Align::Right);
            x -= lw + 7.0;
            x -= if pad { Self::pad_keys(g, keys, x, cy) } else { Self::key_hint(g, keys, x, cy) };
            x -= 18.0;
        }
    }

    /// A shortcut in the status bar, right-aligned at `right`: the text in mono, arrows as
    /// icons. Returns its width.
    fn key_hint(g: &Gfx, keys: &str, right: f32, cy: f32) -> f32 {
        let mut x = right;
        let mut text = String::new();
        let flush = |x: &mut f32, text: &mut String| {
            if !text.is_empty() {
                *x -= draw::measure(g, F::Mono, text, 12.0, 0.0);
                draw::text_t(g, F::Mono, text, *x, cy, 12.0, 0.0, TEXT, Align::Left);
                text.clear();
            }
        };
        for c in keys.chars().rev() {
            let icon = match c {
                '↑' => Some(Icon::Up),
                '↓' => Some(Icon::Down),
                '←' => Some(Icon::Left),
                '→' => Some(Icon::Right),
                _ => None,
            };
            match icon {
                Some(i) => {
                    flush(&mut x, &mut text);
                    x -= 12.0;
                    icons::draw(i, vec2(x + 6.0, cy - 1.0), 13.0, TEXT);
                }
                None => text.insert(0, c),
            }
        }
        flush(&mut x, &mut text);
        right - x
    }

    /// The controller's buttons for a hint, right-aligned at `right`. Returns their width.
    fn pad_keys(g: &Gfx, keys: &str, right: f32, cy: f32) -> f32 {
        let gs = crate::prompts::for_keys(keys);
        let w = crate::prompts::width_all(&gs, 9.0);
        crate::prompts::draw_all(g, &gs, right - w, cy - 1.0, 9.0, 1.0);
        w
    }
}
