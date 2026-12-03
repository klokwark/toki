//! Song select: SONGS · PLAYLISTS · PLAYER MAPS. A SORT chip, GENRE / MOOD filters and search
//! work on every tab; rows show artist, genre, BPM, length, difficulty dots, grade, ♥ and NEW.
//! No level numbers anywhere (deliberate; see view::SORT_KEYS). The left
//! panel shows the selected song; the right-edge drawer holds the song board, rankings and
//! friends. Keyboard and mouse drive everything.

mod backdrop;
mod drawer;
mod phone;
mod playlists;
pub mod view;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::online::hub::{diff_key, BoardKey};
use crate::online::types::{thousands, RemoteSong};
use crate::online::Status;
use crate::settings::Scores;
use crate::sfx::Sfx;
use crate::song::{load_async, ChartInfo, LoadHandle, LoadedSong, SongEntry, SongMeta};
use crate::ui::theme::*;
use crate::ui::{self, FieldOpts};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_down, is_key_pressed};

use super::game::{Game, Launch, Mods};
use super::report::{ReportDialog, Target};
use view::Filters;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Songs,
    Playlists,
    Players,
}

const TABS: [Tab; 3] = [Tab::Songs, Tab::Playlists, Tab::Players];

fn tab_name(t: Tab) -> &'static str {
    match t {
        Tab::Songs => t!("menus.select.tab_songs"),
        Tab::Playlists => t!("menus.select.tab_playlists"),
        Tab::Players => t!("menus.select.tab_player_maps"),
    }
}
const SEARCH: &str = "select_search";
/// PLAY and the option chips for a level that can't be played.
const LOCKED_BUTTON: Color = Color::new(0.36, 0.36, 0.41, 1.0);

/// `c` without its colour (same brightness): how a level that can't be played looks.
fn greyed(c: Color) -> Color {
    let l = 0.3 * c.r + 0.59 * c.g + 0.11 * c.b;
    Color::new(l, l, l * 1.04, c.a)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PopKind {
    Genre,
    Mood,
    /// Add the selected song to playlists.
    Picker,
}

struct Popover {
    kind: PopKind,
    sel: usize,
    scroll: f32,
    t: f32,
    /// Where it hangs from (the chip / the row).
    anchor: Rect,
    /// Last drawn panel (clicks outside close it).
    rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
enum DialogKind {
    /// Name a new playlist; with a song (entry id) to put in it right away.
    NewPlaylist(Option<String>),
    Rename(String),
    Delete(String),
}

struct Dialog {
    kind: DialogKind,
    text: String,
    t: f32,
}

/// Clicks collected while drawing, handled at the start of the next update.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    /// PLAY ALL: this song and the rest of the list after it.
    PlayAll,
    Tab(Tab),
    Sort,
    Pop(PopKind),
    PopPick(usize),
    ClearGenre,
    ClearMood(String),
    ClearFilters,
    ClearSearch,
    Row(String),
    Diff(usize),
    Mod(usize),
    Fav,
    Play,
    /// ULTRA warning: play anyway / back.
    UltraGo,
    UltraBack,
    Back,
    Update(u8),
    /// PLAYLISTS grid tile.
    Tile(usize),
    NewPlaylist,
    ClosePlaylist,
    Rename,
    Delete,
    Public,
    RemoveSong(usize),
    MoveSong(usize, i32),
    DialogOk,
    DialogCancel,
    /// Report the selected player map, or the open playlist if someone else made it.
    Report,
}

pub struct Select {
    /// Behind the menu: the stage, or the selected song's own level world.
    backdrop: backdrop::Backdrop,
    tab: Tab,
    /// PLAYLISTS: the playlist shown in the song list (None = the grid).
    open_pl: Option<String>,
    grid_sel: usize,
    grid_scroll: f32,
    /// Tiles from the last layout (index into `tiles`, rect) for keyboard navigation.
    grid_rects: Vec<Rect>,
    /// Songs in list order after search, filters and sort.
    items: Vec<SongEntry>,
    /// The current source after search only (filter popovers count from it).
    base: Vec<SongEntry>,
    sel: usize,
    scroll: f32,
    diff: usize,
    mods: Mods,
    sort: usize,
    filters: Filters,
    /// Search box; local tabs filter right away, PLAYER MAPS asks the server 300 ms later.
    q_edit: String,
    q_applied: String,
    q_t: f32,
    pop: Option<Popover>,
    dialog: Option<Dialog>,
    /// The ULTRA warning card (time since it opened); `ultra_ok` lets the next start through.
    ultra_warn: Option<f32>,
    ultra_ok: bool,
    drawer: drawer::Drawer,
    loading: Option<(LoadHandle, SongEntry, usize)>,
    /// PLAY on a player song that isn't downloaded: its id (it starts once it's in).
    dl_play: Option<String>,
    intro: f32,
    sel_anim: f32,
    diff_anim: [f32; 5],
    hover_preview: f32,
    /// Catalog entries by id for songs that aren't downloaded (player maps, playlist songs).
    remote: HashMap<String, RemoteSong>,
    lib_rev: u64,
    player_rev: u64,
    pl_rev: u64,
    /// Studio songs that appeared since the last visit.
    new_ids: HashSet<String>,
    acts: Vec<Act>,
    wheel_acc: f32,
    /// Phones: the song list's scroll (mobile.rs).
    m_scroll: super::mui::Scroll,
    /// Phones: the selection the list last scrolled to (follows taps and keys).
    m_seen: usize,
    wheel_cool: f32,
    /// Global board of the selected song (the BEST card shows your rank on it).
    board_key: Option<BoardKey>,
    board_t: f32,
    asked_online: bool,
    /// Rows area of the last frame (wheel routing).
    list_rect: Rect,
    /// An overlay (dialog, popover, drawer, search box) had the keyboard this frame.
    keys_eaten: bool,
    /// Reporting a player map or a shared playlist.
    report: Option<ReportDialog>,
}

/// Catalog entry -> a song entry the list can draw (no files yet).
fn stand_in(r: &RemoteSong) -> SongEntry {
    let mut charts = [None; 5];
    for d in Difficulty::WITH_ULTRA {
        charts[d.index()] = r.has_difficulty(diff_key(d)).then_some(ChartInfo { level: 0, notes: 0, fingerprint: 0 });
    }
    SongEntry {
        id: if r.kind == "player" { r.id.clone() } else { r.folder() },
        dir: std::path::PathBuf::new(),
        meta: SongMeta {
            title: r.title.clone(),
            artist: r.artist.clone(),
            audio: String::new(),
            bpm: r.bpm,
            offset: 0.0,
            preview_start: 0.0,
            preview_length: 16.0,
            duration: r.duration_ms as f64 / 1000.0,
            hue: (hash_str(&r.id) % 1000) as f32 / 1000.0,
            credit: String::new(),
            source: String::new(),
            fingerprint: Vec::new(),
            mode: String::new(),
            genre: r.genre.clone(),
            moods: r.moods.clone(),
            rights_confirmed: false,
            loop_start: None,
            dev_only: false,
        },
        charts,
        authors: Default::default(),
        player: r.kind != "studio",
        added: crate::online::types::parse_iso(&r.created_at).unwrap_or(0).max(0) as u64,
        pkg: None,
        locked: None,
    }
}

fn is_stand_in(e: &SongEntry) -> bool {
    e.dir.as_os_str().is_empty()
}

fn seen_path() -> std::path::PathBuf {
    crate::song::data_dir().join("seen-songs.json")
}

/// How many studio songs song select will mark NEW (read-only; song select remembers them).
pub fn new_song_count(ctx: &Ctx) -> usize {
    let Some(seen) = std::fs::read_to_string(seen_path()).ok().and_then(|s| serde_json::from_str::<HashSet<String>>(&s).ok()) else {
        return 0;
    };
    ctx.lib.songs.iter().filter(|e| !e.player && !seen.contains(&e.id)).count()
}

/// Studio songs not in the seen list (none on the very first visit); remembers all of them.
fn take_new_songs(ctx: &Ctx) -> HashSet<String> {
    let now: Vec<String> = ctx.lib.songs.iter().filter(|e| !e.player).map(|e| e.id.clone()).collect();
    let seen: Option<HashSet<String>> = std::fs::read_to_string(seen_path()).ok().and_then(|s| serde_json::from_str(&s).ok());
    let new = match &seen {
        Some(s) => now.iter().filter(|id| !s.contains(*id)).cloned().collect(),
        None => HashSet::new(),
    };
    let mut all = seen.unwrap_or_default();
    all.extend(now);
    if let Ok(s) = serde_json::to_string(&all) {
        let _ = std::fs::write(seen_path(), s);
    }
    new
}

/// A ♥ shape centred on `c`, `s` wide.
pub fn heart(c: Vec2, s: f32, col: Color, filled: bool) {
    let r = s * 0.27;
    let l = vec2(c.x - r * 0.95, c.y - r * 0.55);
    let rr = vec2(c.x + r * 0.95, c.y - r * 0.55);
    let pts = [vec2(c.x - s * 0.5, c.y - r * 0.35), vec2(c.x + s * 0.5, c.y - r * 0.35), vec2(c.x, c.y + s * 0.48)];
    if filled {
        draw::disc(l, r * 1.02, col, 16);
        draw::disc(rr, r * 1.02, col, 16);
        draw::poly(&pts, col);
    } else {
        draw::arc(l, r, 1.8, std::f32::consts::PI * 0.75, std::f32::consts::PI * 2.0, col, 14);
        draw::arc(rr, r, 1.8, std::f32::consts::PI, std::f32::consts::PI * 2.25, col, 14);
        draw_line(pts[0].x + 1.0, pts[0].y + 2.0, pts[2].x, pts[2].y, 1.8, col);
        draw_line(pts[1].x - 1.0, pts[1].y + 2.0, pts[2].x, pts[2].y, 1.8, col);
    }
}

/// Icon glyphs (the UI fonts have no ▾ ✕ ✓ ▲ ▼): Kenney's CC0 game icons, see `crate::icons`.
#[derive(Clone, Copy)]
pub enum Glyph {
    Down,
    Up,
    Cross,
    Check,
    Plus,
}

pub fn glyph(c: Vec2, s: f32, g: Glyph, col: Color) {
    use crate::icons::{draw, Icon};
    let i = match g {
        Glyph::Down => Icon::Down,
        Glyph::Up => Icon::Up,
        Glyph::Cross => Icon::Cross,
        Glyph::Check => Icon::Check,
        Glyph::Plus => Icon::Plus,
    };
    // The icons fill ~80 % of their square.
    draw(i, c, s * 1.25, col);
}

/// A chip whose label is followed by an icon (`label` may be empty: icon only).
pub fn glyph_chip(ctx: &mut Ctx, key: &str, r: Rect, label: &str, gl: Glyph, selected: bool, color: Color) -> bool {
    let clicked = ctx.ui.plate_chip(&ctx.gfx, key, r, "", selected, color);
    let g = &ctx.gfx;
    let over = r.contains(ctx.ui.mouse);
    let ink = if selected { if color.r * 0.3 + color.g * 0.59 + color.b * 0.11 > 0.6 { BG0 } else { WHITE } } else if over { TEXT } else { TEXT_DIM };
    let size = r.h * 0.42;
    if label.is_empty() {
        glyph(r.center(), size * 1.1, gl, ink);
    } else {
        let tw = draw::measure(g, F::UiBold, label, size, 0.08);
        let x0 = r.x + (r.w - tw - size * 1.6) / 2.0;
        draw::text_t(g, F::UiBold, label, x0, r.y + r.h / 2.0, size, 0.08, ink, Align::Left);
        glyph(vec2(x0 + tw + size * 1.0, r.y + r.h / 2.0), size * 0.9, gl, ink);
    }
    clicked
}

/// Small skewed tag ("NEW", genre).
fn tag(g: &crate::gfx::Gfx, x: f32, y: f32, text: &str, size: f32, fill: Color, ink: Color) -> f32 {
    let w = draw::measure(g, F::UiBold, text, size, 0.12) + size * 1.3;
    let r = Rect::new(x, y - size * 0.75, w, size * 1.5);
    draw::poly(&super::shell::slant(r, size * 0.4), fill);
    draw::text_t(g, F::UiBold, text, r.x + w / 2.0 + size * 0.15, y, size, 0.12, ink, Align::Center);
    w
}

impl Select {
    /// Song select opened on another tab (the main menu's PLAYLISTS / PLAYER MAPS).
    pub fn with_tab(ctx: &mut Ctx, t: Tab) -> Select {
        let mut s = Select::new(ctx);
        s.set_tab(ctx, t);
        s
    }

    pub fn new(ctx: &mut Ctx) -> Select {
        let mut s = Select {
            backdrop: backdrop::Backdrop::new(),
            tab: Tab::Songs,
            open_pl: None,
            grid_sel: 0,
            grid_scroll: 0.0,
            grid_rects: Vec::new(),
            items: Vec::new(),
            base: Vec::new(),
            sel: 0,
            scroll: 0.0,
            diff: ctx.settings.last_difficulty.min(4),
            mods: Mods::default(),
            sort: view::saved_sort(&ctx.settings.select_sort_key, ctx.settings.select_sort),
            filters: Filters::default(),
            q_edit: String::new(),
            q_applied: String::new(),
            q_t: 0.0,
            pop: None,
            dialog: None,
            ultra_warn: None,
            ultra_ok: false,
            drawer: drawer::Drawer::new(),
            loading: None,
            dl_play: None,
            intro: 0.0,
            sel_anim: 0.0,
            diff_anim: [0.0; 5],
            hover_preview: 0.0,
            remote: HashMap::new(),
            lib_rev: 0,
            player_rev: 0,
            pl_rev: 0,
            new_ids: take_new_songs(ctx),
            acts: Vec::new(),
            wheel_acc: 0.0,
            m_scroll: Default::default(),
            m_seen: usize::MAX,
            wheel_cool: 0.0,
            board_key: None,
            board_t: 0.0,
            asked_online: ctx.account.status == Status::Online,
            list_rect: Rect::default(),
            keys_eaten: false,
            report: None,
        };
        // Refresh the catalog, online bests and playlists.
        ctx.online.refresh_catalog(ctx.account.token());
        ctx.online.playlists.refresh(ctx.account.token(), ctx.time as f64, false);
        // Coming back from a player map: reopen that tab.
        if ctx.settings.last_song.as_ref().and_then(|id| ctx.lib.find(id)).map(|e| e.player).unwrap_or(false) {
            s.tab = Tab::Players;
        }
        // QA: TOKI_SELECT_TAB=0|1|2 (SONGS / PLAYLISTS / PLAYER MAPS), TOKI_SELECT_DRAWER=0|1|2.
        if let Some(t) = std::env::var("TOKI_SELECT_TAB").ok().and_then(|v| v.parse::<usize>().ok()).filter(|t| *t < TABS.len()) {
            s.tab = TABS[t];
        }
        if let Some(t) = std::env::var("TOKI_SELECT_DRAWER").ok().and_then(|v| v.parse::<usize>().ok()) {
            s.drawer.open_on(t.min(2));
        }
        if s.tab == Tab::Players {
            s.browse_players(ctx, false);
        }
        s.rebuild(ctx);
        let want = ctx.settings.last_song.clone().unwrap_or_else(|| "rezadead-pretend".into());
        if let Some(pos) = s.items.iter().position(|e| e.id == want) {
            s.sel = pos;
        }
        s.apply_prefs(ctx);
        s.scroll = s.scroll_target();
        s
    }

    fn token(ctx: &Ctx) -> Option<crate::online::api::Token> {
        ctx.account.token().cloned()
    }

    fn online(ctx: &Ctx) -> bool {
        ctx.account.status == Status::Online
    }

    /// PLAYER MAPS listing for the current sort / search / filters (server-side).
    fn browse_players(&mut self, ctx: &mut Ctx, force: bool) {
        // SORT chip -> the server's order where it has one.
        let server = match self.sort {
            1 => 2, // az
            3 => 3, // bpm
            view::SORT_NEWEST => 1,
            _ => 0, // popular
        };
        ctx.online.player.sort = server;
        ctx.online.player.q = self.q_applied.clone();
        ctx.online.player.genre = self.filters.genre.clone().unwrap_or_default();
        ctx.online.player.mood = self.filters.moods.first().cloned().unwrap_or_default();
        ctx.online.browse_players(ctx.account.token(), force);
    }

    /// Rebuild the list from its source, then search, filters and sort.
    fn rebuild(&mut self, ctx: &Ctx) {
        let cur_id = self.items.get(self.sel).map(|e| e.id.clone());
        let mut src: Vec<SongEntry> = Vec::new();
        match self.tab {
            Tab::Songs => {
                src = ctx.lib.songs.iter().filter(|e| !e.player).cloned().collect();
                // Levels this build can't open: listed (greyed out, last), not hidden.
                src.extend(ctx.lib.locked.iter().cloned());
            }
            Tab::Players => {
                for r in &ctx.online.player.songs {
                    self.remote.insert(r.id.clone(), r.clone());
                    src.push(ctx.lib.find(&r.id).cloned().unwrap_or_else(|| stand_in(r)));
                }
                // Downloaded maps the listing doesn't show (offline, not loaded yet) — unless searching.
                if ctx.online.player.q.trim().is_empty() && !self.filters.active() {
                    for e in ctx.lib.songs.iter().filter(|e| e.player) {
                        if !src.iter().any(|x| x.id == e.id) {
                            src.push(e.clone());
                        }
                    }
                }
            }
            Tab::Playlists => {
                if let Some(d) = self.open_pl.as_ref().and_then(|id| ctx.online.playlists.opened.get(id)) {
                    for r in &d.songs {
                        if [r.folder(), r.id.clone(), r.slug.clone()].iter().any(|i| crate::testbuild::excluded(i)) {
                            continue;
                        }
                        let local = ctx.lib.find(&r.folder()).or_else(|| ctx.lib.find(&r.id)).or_else(|| ctx.lib.find(&r.slug));
                        let e = match local {
                            Some(e) => e.clone(),
                            None => {
                                self.remote.insert(r.id.clone(), r.clone());
                                self.remote.insert(r.folder(), r.clone());
                                stand_in(r)
                            }
                        };
                        if !src.iter().any(|x| x.id == e.id) {
                            src.push(e);
                        }
                    }
                }
            }
        }
        // Local search (PLAYER MAPS: the server searched already).
        if self.tab != Tab::Players {
            src.retain(|e| view::matches(e, &self.q_applied));
        }
        let order: HashMap<String, usize> = src.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
        let studio_pos: HashMap<String, usize> = ctx.online.studio.iter().enumerate().flat_map(|(i, s)| [(s.slug.clone(), i), (s.folder(), i), (s.id.clone(), i)]).collect();
        let tab = self.tab;
        let rank = |e: &SongEntry| -> usize {
            let own = order.get(&e.id).copied().unwrap_or(usize::MAX / 2);
            match tab {
                // Server order; songs the server doesn't know after them, locked levels last.
                Tab::Songs if e.locked.is_some() => 200_000 + own,
                Tab::Songs => studio_pos.get(&e.id).copied().unwrap_or(100_000 + own),
                _ => own,
            }
        };
        let newest = |e: &SongEntry| -> u64 {
            ctx.online.studio_song(&e.id).and_then(|r| crate::online::types::parse_iso(&r.created_at)).map(|t| t.max(0) as u64).unwrap_or(e.added)
        };
        self.base = src.clone();
        let mut items: Vec<SongEntry> = src.into_iter().filter(|e| self.filters.ok(e)).collect();
        view::sort(&mut items, self.sort, &rank, &newest);
        self.items = items;
        if let Some(id) = cur_id {
            if let Some(p) = self.items.iter().position(|e| e.id == id) {
                self.sel = p;
            }
        }
        self.sel = self.sel.min(self.items.len().saturating_sub(1));
        self.lib_rev = ctx.lib.revision;
        self.player_rev = ctx.online.player.rev;
        self.pl_rev = ctx.online.playlists.rev;
    }

    fn current(&self) -> Option<&SongEntry> {
        if self.tab == Tab::Playlists && self.open_pl.is_none() {
            return None;
        }
        self.items.get(self.sel)
    }

    /// Does this song exist on tokigame.com (leaderboards, favorites, playlists)?
    fn online_song(ctx: &Ctx, e: &SongEntry) -> bool {
        e.player || ctx.online.studio_known(&e.id) != Some(false)
    }

    /// What the playlists API gets for a song: the catalog entry, or one built from the entry.
    fn remote_of(&self, ctx: &Ctx, e: &SongEntry) -> RemoteSong {
        if let Some(r) = self.remote.get(&e.id).or_else(|| ctx.online.studio_song(&e.id)).or_else(|| ctx.online.player.find(&e.id)) {
            return r.clone();
        }
        RemoteSong {
            id: e.id.clone(),
            slug: if e.player { String::new() } else { e.id.clone() },
            kind: if e.player { "player".into() } else { "studio".into() },
            title: e.meta.title.clone(),
            artist: e.meta.artist.clone(),
            bpm: e.meta.bpm,
            duration_ms: (e.meta.duration * 1000.0) as u64,
            genre: e.meta.genre.clone(),
            moods: e.meta.moods.clone(),
            ..Default::default()
        }
    }

    /// What R / the drawer's Y would report right now: a shared playlist that's open, else the
    /// selected player map. Never the player's own.
    fn report_target(&self, ctx: &Ctx) -> Option<Target> {
        if self.tab == Tab::Playlists {
            if let Some(p) = self.open_pl.as_ref().and_then(|id| ctx.online.playlists.find(id)) {
                if p.kind == "user" && !p.is_own() && !p.owner.as_ref().is_some_and(|o| super::report::is_me(ctx, &o.username)) {
                    return Some(Target::playlist(&p.id, &p.title));
                }
            }
        }
        let e = self.current()?;
        if !e.player {
            return None;
        }
        let r = self.remote_of(ctx, e);
        if r.charter.as_ref().is_some_and(|c| super::report::is_me(ctx, &c.username)) {
            return None;
        }
        Some(Target::song(&r.id, &e.meta.title))
    }

    fn report_label(&self, ctx: &Ctx) -> Option<&'static str> {
        self.report_target(ctx).map(|t| if t.kind == crate::online::reports::TargetType::Playlist { t!("menus.select.report_playlist") } else { t!("menus.select.report_map") })
    }

    fn open_report(&mut self, ctx: &mut Ctx) {
        match self.report_target(ctx) {
            Some(t) => {
                ctx.ui.focus = 0;
                self.report = Some(ReportDialog::content(t));
                ctx.play(Sfx::UiSelect);
            }
            None => {
                // Studio songs aren't reported here; your own maps and playlists can't be.
                if self.current().map(|e| e.player).unwrap_or(false) {
                    ctx.online.toast(t!("menus.select.toast_own_map"), false);
                }
            }
        }
    }

    fn toggle_favorite(&mut self, ctx: &mut Ctx) {
        let Some(e) = self.current().cloned() else { return };
        if !Self::online_song(ctx, &e) {
            ctx.online.toast(t!("menus.select.toast_fav_online_only"), false);
            ctx.play(Sfx::UiError);
            return;
        }
        // Logged in = online or offline with a saved session (offline changes are queued).
        if !matches!(ctx.account.status, Status::Online | Status::Offline) {
            ctx.online.toast(t!("menus.select.toast_fav_login"), false);
            ctx.play(Sfx::UiError);
            return;
        }
        let on = !ctx.online.playlists.is_favorite(&e.id);
        let r = self.remote_of(ctx, &e);
        // Offline: no token for the request -> straight into the queue.
        let t = if Self::online(ctx) { Self::token(ctx) } else { None };
        ctx.online.playlists.set_favorite(&e.id, on, r, t.as_ref());
        ctx.play(if on { Sfx::UiSelect } else { Sfx::UiToggle });
        if !Self::online(ctx) {
            ctx.online.toast(t!("menus.select.toast_fav_offline"), true);
        }
        if self.open_pl.as_deref() == Some(crate::online::types::FAVORITES) {
            self.rebuild(ctx);
        }
    }

    /// The selected song's remembered difficulty and modifiers (from the last time it was
    /// played), when it has them.
    fn apply_prefs(&mut self, ctx: &Ctx) {
        let Some(e) = self.current() else { return };
        let Some(p) = ctx.settings.song_prefs.get(&e.id).copied() else { return };
        if e.charts.get(p.diff).is_some_and(|c| c.is_some()) {
            self.diff = p.diff;
        }
        self.mods.no_fail = p.no_fail;
        self.mods.mirror = p.mirror;
        self.mods.practice = p.practice;
    }

    /// PLAY ALL: play the selected song, then every song after it in the list (that has this
    /// difficulty), the results moving on by themselves.
    fn play_all(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let d = self.diff;
        let n = self.items.len();
        let ok = |e: &SongEntry| !is_stand_in(e) && e.locked.is_none() && e.charts.get(d).is_some_and(|c| c.is_some());
        let rest: Vec<String> = (1..n).map(|k| (self.sel + k) % n).filter_map(|i| self.items.get(i)).filter(|e| ok(e)).map(|e| e.id.clone()).collect();
        ctx.play_queue = rest.into_iter().collect();
        ctx.queue_total = ctx.play_queue.len() + 1;
        let r = self.start(ctx);
        if r.is_none() && self.loading.is_none() {
            ctx.play_queue.clear();
        }
        r
    }

    fn start(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let e = self.current()?.clone();
        if let Some(l) = e.locked {
            ctx.online.toast(l.message(), false);
            ctx.play(Sfx::UiError);
            return None;
        }
        if is_stand_in(&e) {
            match self.remote.get(&e.id).cloned() {
                Some(r) if r.kind != "studio" => {
                    // A player song that isn't downloaded yet: GET it, and play it once it's in.
                    if !ctx.lib.is_downloading_player(&r.id) {
                        ctx.lib.download_player_song(&r);
                        ctx.play(Sfx::UiSelect);
                    }
                    self.dl_play = Some(r.id.clone());
                }
                _ => {
                    ctx.online.toast(t!("menus.select.toast_still_downloading"), false);
                    ctx.play(Sfx::UiError);
                }
            }
            return None;
        }
        let d = Difficulty::from_index(self.diff);
        if e.charts[self.diff].is_none() {
            ctx.play(Sfx::UiError);
            return None;
        }
        // ULTRA: say what's coming first (and that it has its own leaderboard).
        if d == Difficulty::Ultra && !std::mem::take(&mut self.ultra_ok) {
            self.ultra_warn = Some(0.0);
            ctx.play(Sfx::UiSelect);
            return None;
        }
        ctx.settings.last_song = Some(e.id.clone());
        ctx.settings.last_difficulty = self.diff;
        let m = self.mods;
        ctx.settings.song_prefs.insert(e.id.clone(), crate::settings::SongPref { diff: self.diff, no_fail: m.no_fail, mirror: m.mirror, practice: m.practice });
        ctx.settings.save();
        // Ready to play: the preview keeps going, muffled, behind the start prompt (no loading
        // music, no loading screen); it sinks away when the song starts.
        if let Some(s) = ctx.cached(&e.id) {
            ctx.audio.set_lowpass(900.0, 0.4);
            ctx.audio.set_music_gain(0.75, 0.4);
            return self.launch(ctx, &e, d, s);
        }
        // Still decoding: the loading loop bridges the wait.
        ctx.start_loading_music();
        self.loading = Some((load_async(&e), e, self.diff));
        ctx.play(Sfx::Start);
        None
    }

    fn launch(&mut self, ctx: &mut Ctx, e: &SongEntry, d: Difficulty, s: Arc<LoadedSong>) -> Option<Box<dyn Scene>> {
        let chart = e.load_chart(d)?;
        if let Some(off) = &ctx.audio.offline {
            println!("[rec] launch at {:.4} s", off.now);
        }
        ctx.play(Sfx::Start);
        Some(Box::new(Game::new(
            ctx,
            // Dev console `bot on`: the human-like bot plays; saved + uploaded like a normal run.
            Launch { entry: e.clone(), diff: d, chart, song: s, mods: Mods { bot: ctx.dev.bot || self.mods.bot, bot_mix: if ctx.dev.bot { ctx.dev.bot_mix } else { None }, ..self.mods }, start_at: 0.0, return_to: None, tutorial: false },
        )))
    }

    // ------------------------------------------------------------ layout

    /// Song list column (x, width) right of the left panel.
    fn geom(ctx: &Ctx) -> (f32, f32) {
        let vw = ctx.gfx.vw;
        let lx = vw * 0.44;
        (lx, vw - lx - 96.0)
    }

    /// Row height: more rows when the window has the pixels for them.
    fn row_h() -> f32 {
        if screen_height() * screen_dpi_scale() >= 1000.0 {
            72.0
        } else {
            84.0
        }
    }

    /// Top of the rows (below the tabs, filters and the playlist header).
    fn list_top(&self) -> f32 {
        if self.tab == Tab::Playlists && self.open_pl.is_some() {
            248.0
        } else {
            196.0
        }
    }

    fn list_bottom(ctx: &Ctx) -> f32 {
        ctx.gfx.vh - 246.0
    }

    fn visible_rows(&self, ctx: &Ctx) -> f32 {
        ((Self::list_bottom(ctx) - self.list_top()) / Self::row_h()).floor().max(1.0)
    }

    fn scroll_target(&self) -> f32 {
        // Keep the selection in the middle once the list is longer than the view.
        let vis: f32 = 7.0;
        (self.sel as f32 - (vis / 2.0).floor()).clamp(0.0, (self.items.len() as f32 - vis).max(0.0))
    }

    fn set_tab(&mut self, ctx: &mut Ctx, t: Tab) {
        if t == self.tab {
            return;
        }
        self.tab = t;
        self.pop = None;
        self.filters = Filters::default();
        if t == Tab::Players {
            self.browse_players(ctx, false);
        }
        if t == Tab::Playlists {
            ctx.online.playlists.refresh(ctx.account.token(), ctx.time as f64, false);
        }
        self.sel = 0;
        self.rebuild(ctx);
        let want = ctx.settings.last_song.clone();
        if let Some(p) = want.and_then(|id| self.items.iter().position(|e| e.id == id)) {
            self.sel = p;
        }
        self.scroll = self.scroll_target();
        ctx.play(Sfx::UiToggle);
    }

    fn cycle_sort(&mut self, ctx: &mut Ctx) {
        self.sort = (self.sort + 1) % view::SORT_KEYS.len();
        ctx.settings.select_sort_key = view::SORT_KEYS[self.sort].to_string();
        ctx.settings.save();
        if self.tab == Tab::Players {
            self.browse_players(ctx, false);
        }
        self.rebuild(ctx);
        self.scroll = self.scroll_target();
        ctx.play(Sfx::UiToggle);
    }

    fn filters_changed(&mut self, ctx: &mut Ctx) {
        if self.tab == Tab::Players {
            self.browse_players(ctx, false);
        }
        self.rebuild(ctx);
        self.scroll = self.scroll_target();
    }

    /// Options of the open GENRE / MOOD popover: (label, count, active).
    fn pop_options(&self) -> Vec<(String, usize, bool)> {
        match self.pop.as_ref().map(|p| p.kind) {
            Some(PopKind::Genre) => view::genre_counts(&self.base, &self.filters)
                .into_iter()
                .map(|(g, n)| {
                    let on = self.filters.genre.as_ref().map(|x| x.eq_ignore_ascii_case(&g)).unwrap_or(false);
                    (g, n, on)
                })
                .collect(),
            Some(PopKind::Mood) => {
                let mut v: Vec<(String, usize, bool)> = view::mood_counts(&self.base, &self.filters)
                    .into_iter()
                    .map(|(m, n)| {
                        let on = self.filters.moods.iter().any(|x| x.eq_ignore_ascii_case(&m));
                        (m, n, on)
                    })
                    .collect();
                // Active moods stay listed (to switch them off) even when nothing else matches.
                for m in &self.filters.moods {
                    if !v.iter().any(|x| x.0.eq_ignore_ascii_case(m)) {
                        v.insert(0, (m.clone(), 0, true));
                    }
                }
                v
            }
            _ => Vec::new(),
        }
    }

    fn open_pop(&mut self, kind: PopKind, anchor: Rect) {
        if self.pop.as_ref().map(|p| p.kind) == Some(kind) {
            self.pop = None;
            return;
        }
        self.pop = Some(Popover { kind, sel: 0, scroll: 0.0, t: 0.0, anchor, rect: Rect::default() });
    }

    fn pick_filter(&mut self, ctx: &mut Ctx, i: usize) {
        let Some(kind) = self.pop.as_ref().map(|p| p.kind) else { return };
        let opts = self.pop_options();
        let Some((label, _, on)) = opts.get(i).cloned() else { return };
        let label_kept = label.clone();
        match kind {
            PopKind::Genre => {
                self.filters.genre = if on { None } else { Some(label) };
                self.pop = None;
            }
            PopKind::Mood => {
                if on {
                    self.filters.moods.retain(|m| !m.eq_ignore_ascii_case(&label));
                } else {
                    self.filters.moods.push(label);
                }
            }
            PopKind::Picker => return,
        }
        ctx.play(Sfx::UiToggle);
        self.filters_changed(ctx);
        // The list re-sorts by count: keep the cursor on the mood just toggled.
        if let Some(j) = self.pop_options().iter().position(|o| o.0 == label_kept) {
            if let Some(p) = self.pop.as_mut() {
                p.sel = j;
            }
        }
    }

    // ------------------------------------------------------------ input

    /// Letters that do something in the current state (they don't start a search).
    fn hotkeys(&self) -> &'static [KeyCode] {
        use KeyCode as K;
        if self.tab == Tab::Playlists && self.open_pl.is_none() {
            &[K::W, K::A, K::S, K::D, K::Q, K::E, K::N, K::R, K::V]
        } else if self.tab == Tab::Playlists {
            &[K::W, K::A, K::S, K::D, K::Q, K::E, K::O, K::G, K::M, K::F, K::P, K::R, K::V]
        } else {
            &[K::W, K::A, K::S, K::D, K::Q, K::E, K::O, K::G, K::M, K::F, K::P, K::R]
        }
    }

    /// Keys while the list has focus. Returns a scene to switch to.
    fn list_keys(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
        let cmd = is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper) || is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        // Search: "/" or Ctrl+F (Cmd+F is fullscreen everywhere), or just start typing a letter
        // that isn't a shortcut.
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        if is_key_pressed(KeyCode::Slash) || (ctrl && is_key_pressed(KeyCode::F)) {
            ctx.ui.focus = ui::id(SEARCH);
            ctx.ui.chars.clear();
            return None;
        }
        if !cmd && !alt {
            let hot = self.hotkeys();
            let typed: Vec<char> = ctx.ui.chars.iter().copied().filter(|c| c.is_alphanumeric()).collect();
            let shortcut_down = hot.iter().any(|k| is_key_pressed(*k));
            if !typed.is_empty() && !shortcut_down {
                ctx.ui.focus = ui::id(SEARCH);
                self.q_edit.extend(typed);
                ctx.ui.chars.clear();
                return None;
            }
        }
        if is_key_pressed(KeyCode::Tab) {
            self.drawer.toggle();
            ctx.play(Sfx::UiToggle);
            return None;
        }
        if is_key_pressed(KeyCode::Q) || is_key_pressed(KeyCode::E) {
            let i = TABS.iter().position(|t| *t == self.tab).unwrap_or(0);
            let n = TABS.len();
            let next = if is_key_pressed(KeyCode::E) { (i + 1) % n } else { (i + n - 1) % n };
            self.set_tab(ctx, TABS[next]);
            return None;
        }
        if self.tab == Tab::Playlists && self.open_pl.is_none() {
            return self.grid_keys(ctx);
        }
        if is_key_pressed(KeyCode::O) {
            self.cycle_sort(ctx);
        }
        if is_key_pressed(KeyCode::G) {
            self.open_pop(PopKind::Genre, Rect::new(Self::geom(ctx).0, 150.0, 170.0, 40.0));
            ctx.play(Sfx::UiToggle);
        }
        if is_key_pressed(KeyCode::M) {
            self.open_pop(PopKind::Mood, Rect::new(Self::geom(ctx).0 + 184.0, 150.0, 170.0, 40.0));
            ctx.play(Sfx::UiToggle);
        }
        if is_key_pressed(KeyCode::F) {
            self.toggle_favorite(ctx);
        }
        if is_key_pressed(KeyCode::P) {
            self.open_picker(ctx);
        }
        // R: rename an own playlist, otherwise report (someone else's playlist or player map).
        let own_open = self.tab == Tab::Playlists && self.open_pl.as_ref().and_then(|id| ctx.online.playlists.find(id)).map(|p| p.is_own()).unwrap_or(false);
        if is_key_pressed(KeyCode::R) && !own_open {
            self.acts.push(Act::Report);
        }
        if self.tab == Tab::Playlists {
            if is_key_pressed(KeyCode::R) && own_open {
                self.acts.push(Act::Rename);
            }
            if is_key_pressed(KeyCode::V) {
                self.acts.push(Act::Public);
            }
            if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) {
                self.acts.push(Act::RemoveSong(self.sel));
            }
        }
        let n = self.items.len();
        let mut moved = false;
        if n > 0 {
            let down = is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S);
            let up = is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W);
            // Shift/Alt + ↑↓ reorders an own playlist.
            if (shift || alt) && self.tab == Tab::Playlists && (up || down) {
                self.acts.push(Act::MoveSong(self.sel, if up { -1 } else { 1 }));
            } else {
                if down && self.sel + 1 < n {
                    self.sel += 1;
                    moved = true;
                }
                // F2: a random song from what the list shows (filters and tab included).
                if is_key_pressed(KeyCode::F2) && n > 1 {
                    let mut r = crate::util::Rng::new((ctx.time * 1000.0) as u64 ^ 0x9e37);
                    let mut i = r.index(n);
                    if i == self.sel {
                        i = (i + 1) % n;
                    }
                    self.sel = i;
                    moved = true;
                    ctx.play(Sfx::UiSelect);
                }
                if up && self.sel > 0 {
                    self.sel -= 1;
                    moved = true;
                }
                if is_key_pressed(KeyCode::PageDown) || is_key_pressed(KeyCode::End) {
                    let to = if is_key_pressed(KeyCode::End) { n - 1 } else { (self.sel + 6).min(n - 1) };
                    moved |= to != self.sel;
                    self.sel = to;
                }
                if is_key_pressed(KeyCode::PageUp) || is_key_pressed(KeyCode::Home) {
                    let to = if is_key_pressed(KeyCode::Home) { 0 } else { self.sel.saturating_sub(6) };
                    moved |= to != self.sel;
                    self.sel = to;
                }
            }
        }
        if moved {
            self.on_moved(ctx);
        }
        let old_diff = self.diff;
        if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D) {
            self.diff = (self.diff + 1).min(self.max_diff());
        }
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A) {
            self.diff = self.diff.saturating_sub(1);
        }
        if self.diff != old_diff {
            self.on_diff(ctx);
        }
        if is_key_pressed(KeyCode::Space) {
            return self.start(ctx);
        }
        None
    }

    /// Highest difficulty the current song has (ULTRA only when it ships one).
    fn max_diff(&self) -> usize {
        if self.current().is_some_and(|e| e.charts[Difficulty::Ultra.index()].is_some()) {
            4
        } else {
            3
        }
    }

    fn on_moved(&mut self, ctx: &mut Ctx) {
        ctx.play(Sfx::UiScroll);
        self.apply_prefs(ctx);
        // Off an ULTRA song: back to EXPERT.
        if self.diff > self.max_diff() {
            self.diff = self.max_diff();
        }
        self.sel_anim = 0.0;
        self.hover_preview = 0.0;
        // Colours follow the selection immediately; warm up the neighbours.
        if let Some(e) = self.current().cloned() {
            ctx.stage.set_colors(e.accent(), e.accent2());
            if !is_stand_in(&e) {
                ctx.prefetch(&e);
            }
        }
        for j in [self.sel + 1, self.sel.wrapping_sub(1)] {
            if let Some(e) = self.items.get(j).cloned().filter(|e| !is_stand_in(e)) {
                ctx.prefetch(&e);
            }
        }
    }

    fn on_diff(&mut self, ctx: &mut Ctx) {
        ctx.play(Sfx::UiToggle);
    }

    /// Keys while a GENRE / MOOD / playlist popover is open.
    fn pop_keys(&mut self, ctx: &mut Ctx) {
        let Some(kind) = self.pop.as_ref().map(|p| p.kind) else { return };
        let n = if kind == PopKind::Picker { self.picker_rows(ctx).len() } else { self.pop_options().len() };
        let p = self.pop.as_mut().unwrap();
        if is_key_pressed(KeyCode::Escape) || (kind == PopKind::Genre && is_key_pressed(KeyCode::G)) || (kind == PopKind::Mood && is_key_pressed(KeyCode::M)) || (kind == PopKind::Picker && is_key_pressed(KeyCode::P)) {
            self.pop = None;
            ctx.play(Sfx::UiBack);
            return;
        }
        if n > 0 {
            if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S) {
                p.sel = (p.sel + 1).min(n - 1);
                ctx.play(Sfx::UiScroll);
            }
            if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W) {
                p.sel = p.sel.saturating_sub(1);
                ctx.play(Sfx::UiScroll);
            }
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Space) {
            let i = p.sel;
            if kind == PopKind::Picker {
                self.picker_pick(ctx, i);
            } else {
                self.pick_filter(ctx, i);
            }
        }
        if is_key_pressed(KeyCode::Backspace) && kind != PopKind::Picker {
            self.acts.push(if kind == PopKind::Genre { Act::ClearGenre } else { Act::ClearFilters });
        }
    }

    fn handle_acts(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        for a in std::mem::take(&mut self.acts) {
            match a {
                Act::Report => self.open_report(ctx),
                Act::Tab(t) => self.set_tab(ctx, t),
                Act::Sort => self.cycle_sort(ctx),
                Act::Pop(k) => {
                    let (lx, _) = Self::geom(ctx);
                    let anchor = if k == PopKind::Genre { Rect::new(lx, 150.0, 170.0, 40.0) } else { Rect::new(lx + 184.0, 150.0, 170.0, 40.0) };
                    self.open_pop(k, anchor);
                }
                Act::PopPick(i) => {
                    if self.pop.as_ref().map(|p| p.kind) == Some(PopKind::Picker) {
                        self.picker_pick(ctx, i);
                    } else {
                        self.pick_filter(ctx, i);
                    }
                }
                Act::ClearGenre => {
                    self.filters.genre = None;
                    self.filters_changed(ctx);
                }
                Act::ClearMood(m) => {
                    self.filters.moods.retain(|x| *x != m);
                    self.filters_changed(ctx);
                }
                Act::ClearFilters => {
                    self.filters = Filters::default();
                    self.filters_changed(ctx);
                }
                Act::ClearSearch => {
                    self.q_edit.clear();
                    ctx.ui.focus = 0;
                }
                Act::Row(id) => {
                    // By id: the list may have been rebuilt since the click (a server answer).
                    let Some(i) = self.items.iter().position(|e| e.id == id) else { continue };
                    if i == self.sel {
                        return self.start(ctx);
                    }
                    self.sel = i;
                    self.on_moved(ctx);
                }
                Act::Diff(d) => {
                    if d != self.diff {
                        self.diff = d;
                        self.on_diff(ctx);
                    }
                }
                Act::Mod(m) => match m {
                    0 => self.mods.no_fail = !self.mods.no_fail,
                    1 => self.mods.auto = !self.mods.auto,
                    2 => self.mods.mirror = !self.mods.mirror,
                    // PRACTICE: off -> 100 % -> 75 % -> 50 % -> off
                    _ => {
                        self.mods.practice = match self.mods.practice {
                            0 => 100,
                            100 => 75,
                            75 => 50,
                            _ => 0,
                        }
                    }
                },
                Act::Fav => self.toggle_favorite(ctx),
                Act::Play => {
                    ctx.play_queue.clear();
                    return self.start(ctx);
                }
                Act::PlayAll => return self.play_all(ctx),
                Act::UltraGo => {
                    if self.ultra_warn.is_some_and(|t| t > 0.15) {
                        self.ultra_warn = None;
                        self.ultra_ok = true;
                        return self.start(ctx);
                    }
                }
                Act::UltraBack => {
                    self.ultra_warn = None;
                    ctx.play(Sfx::UiBack);
                }
                Act::Back => return Some(Box::new(super::playmenu::PlayMenu::with(ctx, self.tab == Tab::Players))),
                Act::Update(c) => super::update_banner_click(ctx, c),
                other => self.playlist_act(ctx, other),
            }
        }
        None
    }
}

impl Select {
    /// What the PLAY button says for the selection.
    fn play_label(&self, ctx: &Ctx) -> String {
        match self.current() {
            Some(e) if e.locked.is_some() => t!("menus.select.locked").to_string(),
            Some(e) if is_stand_in(e) => match ctx.lib.player_dl.get(&e.id) {
                Some(d) if d.active() => format!("{:.0}%", d.fraction() * 100.0),
                Some(d) if d.error.is_some() => t!("menus.retry").to_string(),
                _ if self.remote.get(&e.id).map(|r| r.kind == "studio").unwrap_or(false) => t!("menus.select.wait").to_string(),
                _ => t!("menus.select.get_map").to_string(),
            },
            None if self.tab == Tab::Playlists && self.open_pl.is_none() => t!("menus.select.open").to_string(),
            _ => t!("menus.title.play").to_string(),
        }
    }
}

impl Scene for Select {
    fn mobile_ui(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "select"
    }
    fn portrait_split(&self) -> Option<(f32, f32)> {
        // Dialogs sit across the middle: upright layout while one is open.
        if self.dialog.is_some() || self.report.is_some() || self.ultra_warn.is_some() {
            None
        } else {
            crate::mobile::split_for("select")
        }
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let cur = self.current().filter(|e| !is_stand_in(e)).cloned();
        // The level world of the song playing (the selected one) behind everything; the old
        // backdrop until it's ready.
        super::world::render(ctx);
        if super::world::ready(ctx) < 1.0 || ctx.gfx.mobile_ui {
            self.backdrop.draw(ctx, cur.as_ref());
        }
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.intro = (self.intro + ctx.dt * 1.6).min(1.0);
        super::world::tick(ctx);
        if ctx.lib.revision != self.lib_rev || (self.tab == Tab::Players && ctx.online.player.rev != self.player_rev) || (self.tab == Tab::Playlists && ctx.online.playlists.rev != self.pl_rev) {
            self.rebuild(ctx);
        }
        super::finish_update(ctx);
        if ctx.quit {
            return None;
        }
        // Session came online while we're here (or after a re-login): fetch bests + catalog now.
        if !self.asked_online && Self::online(ctx) {
            self.asked_online = true;
            ctx.online.refresh_catalog(ctx.account.token());
            ctx.online.playlists.refresh(ctx.account.token(), ctx.time as f64, true);
            if self.tab == Tab::Players {
                self.browse_players(ctx, true);
            }
        }
        if !Self::online(ctx) {
            self.asked_online = false;
        }
        // Loading a song to play.
        if let Some((h, e, diff)) = &mut self.loading {
            let (e, diff) = (e.clone(), *diff);
            // Recording a second pass (TOKI_REC_LAUNCH_AT=video seconds): start the song at
            // exactly that moment, waiting for the load if it isn't done, so this pass lines up
            // frame for frame with an earlier one.
            if let (Some(at), Some(now)) = (std::env::var("TOKI_REC_LAUNCH_AT").ok().and_then(|v| v.parse::<f64>().ok()), ctx.audio.offline.as_ref().map(|o| o.now)) {
                if now + 1e-6 < at {
                    return None;
                }
                while h.poll().is_none() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            if let Some(res) = h.poll().cloned() {
                self.loading = None;
                match res {
                    Ok(s) => {
                        ctx.put_cache(s.clone());
                        return self.launch(ctx, &e, Difficulty::from_index(diff), s);
                    }
                    Err(e) => {
                        elog!("load failed: {e}");
                        ctx.play(Sfx::UiError);
                    }
                }
            }
            return None;
        }
        if let Some(next) = self.handle_acts(ctx) {
            return Some(next);
        }
        // Search text: local tabs apply at once, PLAYER MAPS 300 ms after the last key.
        if self.q_edit != self.q_applied {
            self.q_t += ctx.dt;
            if self.tab != Tab::Players || self.q_t >= 0.3 {
                self.q_applied = self.q_edit.clone();
                self.q_t = 0.0;
                if self.tab == Tab::Players {
                    self.browse_players(ctx, false);
                }
                self.rebuild(ctx);
                self.sel = 0;
                self.scroll = 0.0;
            }
        } else {
            self.q_t = 0.0;
        }
        if let Some(p) = &mut self.pop {
            p.t += ctx.dt;
        }
        if let Some(d) = &mut self.dialog {
            d.t += ctx.dt;
        }
        // A report dialog has the keyboard while it's open; dropped the update after it closes
        // (so the Esc that closed it doesn't also leave song select).
        if self.report.as_ref().is_some_and(|r| r.closed()) {
            self.report = None;
        }
        self.drawer.report_label = self.report_label(ctx);
        if let Some(r) = &mut self.report {
            self.keys_eaten = true;
            r.update(ctx);
            return None;
        }
        if let Some(t) = &mut self.ultra_warn {
            *t += ctx.dt;
            self.keys_eaten = true;
            // Keys here; the buttons go through handle_acts.
            let go = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Space);
            let back = is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Backspace);
            if go && *t > 0.15 {
                self.ultra_warn = None;
                self.ultra_ok = true;
                return self.start(ctx);
            }
            if back {
                self.ultra_warn = None;
                ctx.play(Sfx::UiBack);
            }
            return None;
        }
        if std::mem::take(&mut self.drawer.report_req) {
            self.acts.push(Act::Report);
        }
        if std::mem::take(&mut self.drawer.login_req) && self.loading.is_none() {
            ctx.play(Sfx::UiSelect);
            ctx.settings.save();
            return Some(Box::new(super::login::Login::new(ctx)));
        }
        // Keyboard: dialog > popover > drawer > search box > list. Whatever an overlay handled
        // this frame (Enter above all) must not also reach the PLAY button.
        let searching = ctx.ui.focus == ui::id(SEARCH);
        self.keys_eaten = self.dialog.is_some() || self.pop.is_some() || self.drawer.open || searching;
        if self.dialog.is_some() {
            self.dialog_keys(ctx);
        } else if self.pop.is_some() {
            self.pop_keys(ctx);
        } else if self.drawer.open {
            if let Some(s) = self.drawer.keys(ctx) {
                return Some(s);
            }
        } else if searching {
            if is_key_pressed(KeyCode::Escape) {
                self.q_edit.clear();
                ctx.ui.focus = 0;
                ctx.play(Sfx::UiBack);
            } else if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::Tab) {
                ctx.ui.focus = 0;
            }
        } else {
            if is_key_pressed(KeyCode::Escape) {
                if !self.q_edit.is_empty() {
                    self.q_edit.clear();
                    ctx.play(Sfx::UiBack);
                } else if self.open_pl.is_some() {
                    self.acts.push(Act::ClosePlaylist);
                    ctx.play(Sfx::UiBack);
                } else {
                    ctx.play(Sfx::UiBack);
                    return Some(Box::new(super::playmenu::PlayMenu::with(ctx, self.tab == Tab::Players)));
                }
            } else if let Some(s) = self.list_keys(ctx) {
                return Some(s);
            }
        }
        // Wheel: whatever is under the cursor.
        self.wheel_cool = (self.wheel_cool - ctx.dt).max(0.0);
        let m = ctx.ui.mouse;
        if self.dialog.is_none() {
            if let Some(p) = self.pop.as_mut().filter(|p| p.rect.contains(m)) {
                p.scroll = (p.scroll - ctx.ui.wheel * 40.0).max(0.0);
            } else if self.drawer.open && self.drawer.panel(&ctx.gfx).contains(m) {
                self.drawer.wheel(ctx.ui.wheel);
            } else if !self.drawer.open && self.list_rect.contains(m) {
                if self.tab == Tab::Playlists && self.open_pl.is_none() {
                    self.grid_scroll = (self.grid_scroll - ctx.ui.wheel * 60.0).max(0.0);
                } else {
                    // Trackpads fire lots of tiny wheel events: accumulate and rate-limit.
                    self.wheel_acc += ctx.ui.wheel;
                    let n = self.items.len();
                    if self.wheel_acc.abs() >= 2.0 && self.wheel_cool <= 0.0 && n > 0 {
                        let next = if self.wheel_acc > 0.0 { self.sel.saturating_sub(1) } else { (self.sel + 1).min(n - 1) };
                        self.wheel_acc = 0.0;
                        self.wheel_cool = 0.11;
                        if next != self.sel {
                            self.sel = next;
                            self.on_moved(ctx);
                        }
                    }
                }
            }
        }
        self.wheel_acc *= 0.9;
        // The global board of the selection (BEST card rank), fetched once the selection settles.
        let want = self.current().filter(|e| Self::online_song(ctx, e)).map(|e| BoardKey { song: e.id.clone(), diff: diff_key(Difficulty::from_index(self.diff)).to_string(), friends: false });
        if want != self.board_key {
            self.board_key = want;
            self.board_t = 0.0;
        } else {
            self.board_t += ctx.dt;
        }
        if let (Some(k), true) = (self.board_key.clone(), self.board_t >= 0.3 && Self::online(ctx)) {
            ctx.online.board(&k, ctx.time as f64, ctx.account.token());
        }
        let cur = self.current().cloned();
        self.drawer.update(ctx, cur.as_ref().filter(|e| Self::online_song(ctx, e)).map(|e| (e.id.clone(), self.diff)));
        if let Some(s) = self.drawer.take_scene(ctx) {
            return Some(s);
        }
        // PLAY on a player song: start it as soon as its download is in.
        if let Some(id) = self.dl_play.clone() {
            if let Some(err) = ctx.lib.player_dl.get(&id).and_then(|d| d.error.clone()) {
                self.dl_play = None;
                ctx.online.toast(&t!("menus.select.download_failed", why = crate::i18n::upper(&err)), false);
                ctx.play(Sfx::UiError);
            } else if !ctx.lib.is_downloading_player(&id) && ctx.lib.find(&id).is_some() {
                self.rebuild(ctx);
                if let Some(pos) = self.items.iter().position(|e| e.id == id && !is_stand_in(e)) {
                    self.dl_play = None;
                    self.sel = pos;
                    if let Some(next) = self.start(ctx) {
                        return Some(next);
                    }
                }
            } else if is_key_pressed(KeyCode::Escape) {
                self.dl_play = None;
                ctx.play(Sfx::UiBack);
                return None;
            }
        }
        // Preview after a short dwell; also revive music if it died.
        self.hover_preview += ctx.dt;
        if self.hover_preview > 1.0 {
            let c = cur.clone().filter(|e| !is_stand_in(e));
            ctx.keep_music_alive(c.as_ref());
        }
        self.sel_anim = (self.sel_anim + ctx.dt * 4.0).min(1.0);
        if self.hover_preview > 0.15 {
            if let Some(e) = cur {
                if is_stand_in(&e) {
                    ctx.stage.set_colors(e.accent(), e.accent2());
                    // A player song: fetch its preview (song.json + audio) and play that.
                    if let Some(r) = self.remote.get(&e.id).filter(|r| r.kind != "studio").cloned() {
                        ctx.lib.fetch_player_preview(&r);
                        if let Some(pe) = ctx.lib.player_preview(&e.id).cloned() {
                            ctx.preview(&pe);
                        }
                    }
                } else {
                    ctx.preview(&e);
                }
            }
        }
        for i in 0..5 {
            self.diff_anim[i] = damp(self.diff_anim[i], if i == self.diff { 1.0 } else { 0.0 }, 14.0, ctx.dt);
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        if ctx.gfx.mobile_ui {
            return self.draw_mobile(ctx);
        }
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        super::world::draw_dim(ctx, 0.0, 0.62);
        let acc = ctx.stage.accent;
        let target = self.scroll_target_for(ctx);
        self.scroll = damp(self.scroll, target, 12.0, ctx.dt);
        // Overlays get the mouse first: hide it from everything under them.
        let real = ctx.ui.mouse;
        let over_drawer = self.drawer.open && self.drawer.panel(&ctx.gfx).contains(real);
        let over_handle = self.drawer.handle(&ctx.gfx).contains(real);
        let over_pop = self.pop.as_ref().map(|p| p.rect.contains(real) || p.anchor.contains(real)).unwrap_or(false);
        let modal = self.dialog.is_some() || self.report.is_some() || self.ultra_warn.is_some();
        // Clicking outside an open popover / the drawer closes it (and does nothing else).
        if ctx.ui.pressed && !modal {
            if self.pop.is_some() && !over_pop && self.pop.as_ref().map(|p| p.t > 0.05).unwrap_or(false) {
                self.pop = None;
                ctx.ui.consumed = true;
            } else if self.pop.is_none() && self.drawer.open && !over_drawer && !over_handle {
                self.drawer.toggle();
                ctx.ui.consumed = true;
            }
        }
        let block = modal || over_pop || over_drawer || over_handle || self.drawer.open;
        if block {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }

        self.draw_left(ctx);
        self.draw_top(ctx);
        let (lx, lw) = Self::geom(ctx);
        let top = if self.tab == Tab::Playlists && self.open_pl.is_none() { 196.0 } else { self.list_top() };
        self.list_rect = Rect::new(lx - 20.0, top - 10.0, lw + 40.0, Self::list_bottom(ctx) - top + 20.0);
        if self.tab == Tab::Playlists && self.open_pl.is_none() {
            self.draw_grid(ctx);
        } else {
            if self.tab == Tab::Playlists {
                self.draw_playlist_header(ctx);
            }
            self.draw_list(ctx);
            self.draw_best(ctx);
        }

        // ---------------------------------------------------- chrome
        // BACK (Esc itself is handled in update).
        if super::shell::back_button(ctx, ease_out_cubic(self.intro)) && self.loading.is_none() && !block {
            self.acts.push(Act::Back);
        }
        let play_label = self.play_label(ctx);
        let enter_ok = self.dialog.is_none() && self.pop.is_none() && !self.drawer.open && ctx.ui.focus == 0 && !self.keys_eaten;
        let saved_focus = ctx.ui.focus;
        if !enter_ok && saved_focus == 0 {
            // next_button reacts to Enter only when nothing has focus: give it a dummy focus.
            ctx.ui.focus = 1;
        }
        let play_col = if self.current().is_some_and(|e| e.locked.is_some()) { LOCKED_BUTTON } else { acc };
        // PLAY ALL: the list from here on, one after another (Ctrl+Enter).
        let list = !(self.tab == Tab::Playlists && self.open_pl.is_none()) && self.items.len() > 1;
        if list && !ctx.gfx.mobile_ui {
            let g = &ctx.gfx;
            let pw = draw::measure(g, F::Hero, &play_label, 30.0, 0.1) + 120.0;
            let r = Rect::new(g.vw - 44.0 - pw - 230.0, g.vh - 90.0, 206.0, 52.0);
            let all = ctx.ui.plate_chip(&ctx.gfx, "sel_play_all", r, t!("menus.select.play_all"), false, acc);
            let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl) || is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper);
            if (all || (enter_ok && ctrl && is_key_pressed(KeyCode::Enter))) && self.loading.is_none() {
                self.acts.push(Act::PlayAll);
            }
        }
        if ui::next_button(&mut ctx.ui, &ctx.gfx, &play_label, play_col) && self.loading.is_none() && !self.acts.iter().any(|a| matches!(a, Act::PlayAll)) {
            if self.tab == Tab::Playlists && self.open_pl.is_none() {
                self.acts.push(Act::Tile(self.grid_sel));
            } else {
                self.acts.push(Act::Play);
            }
        }
        if ctx.ui.focus == 1 {
            ctx.ui.focus = saved_focus;
        }
        self.draw_hints(ctx);
        if self.loading.is_none() {
            if let Some(c) = super::update_banner(ctx, vec2(170.0, 14.0), (vw * 0.44 - 200.0).clamp(560.0, 680.0)) {
                self.acts.push(Act::Update(c));
            }
        }
        super::import_status(ctx);

        // ---------------------------------------------------- overlays
        ctx.ui.mouse = if modal { vec2(-1.0e5, -1.0e5) } else { real };
        let k = self.drawer.k();
        if k > 0.01 {

            draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.42 * k));
        }
        if !modal && over_pop {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        let cur = self.current().cloned();
        self.drawer.draw(ctx, cur.as_ref().filter(|e| Self::online_song(ctx, e)).map(|e| (e.clone(), self.diff)));
        ctx.online.toast_inset = (vw - self.drawer.panel(&ctx.gfx).x).max(0.0) + if self.drawer.k() > 0.0 { 20.0 } else { 0.0 };
        ctx.ui.mouse = if modal { vec2(-1.0e5, -1.0e5) } else { real };
        self.draw_pop(ctx);
        ctx.ui.mouse = real;
        self.draw_dialog(ctx);
        self.draw_ultra_warn(ctx);
        if let Some(r) = &mut self.report {
            r.draw(ctx);
        }

        if let Some(id) = &self.dl_play {
            let g = &ctx.gfx;
            let p = ctx.lib.player_dl.get(id).map(|d| d.fraction()).unwrap_or(1.0);
            draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.7));
            draw::text_t(g, F::Light, t!("ui.player.downloading"), vw / 2.0, vh / 2.0 - 30.0, 64.0, 0.0, WHITE, Align::Center);
            let bar = Rect::new(vw / 2.0 - 260.0, vh / 2.0 + 36.0, 520.0, 5.0);
            draw_rectangle(bar.x, bar.y, bar.w, bar.h, alpha(WHITE, 0.12));
            draw_rectangle(bar.x, bar.y, bar.w * p, bar.h, acc);
            draw::text_t(g, F::UiBold, &format!("{:.0}%  ·  ESC", p * 100.0), vw / 2.0, vh / 2.0 + 72.0, 15.0, 0.3, TEXT_DIM, Align::Center);
        }
        if let Some((h, _, _)) = &self.loading {
            let g = &ctx.gfx;
            draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.6));
            let p = h.progress();
            draw::text_fancy(g, F::Hero, t!("menus.select.get_ready"), vw / 2.0, vh / 2.0 - 20.0, 72.0, 0.0, WHITE, brighten(acc, 0.4), scale_rgb(acc, 0.3), 0.0, Align::Center);
            let bar = Rect::new(vw / 2.0 - 220.0, vh / 2.0 + 40.0, 440.0, 8.0);
            draw::skew(bar, 6.0, alpha(WHITE, 0.15));
            draw::skew(Rect::new(bar.x, bar.y, bar.w * p, bar.h), 6.0, acc);
            draw::text_t(g, F::UiBold, t!("menus.select.loading_track"), vw / 2.0, vh / 2.0 + 74.0, 16.0, 0.36, TEXT_DIM, Align::Center);
        }
    }
}

impl Select {
    fn scroll_target_for(&self, ctx: &Ctx) -> f32 {
        let vis = self.visible_rows(ctx);
        (self.sel as f32 - (vis / 2.0).floor()).clamp(0.0, (self.items.len() as f32 - vis).max(0.0))
    }

    /// Cover art: local covers, or the catalog image for songs that aren't downloaded.
    fn cover_of(&self, ctx: &mut Ctx, e: &SongEntry) -> Option<Texture2D> {
        if is_stand_in(e) {
            let url = self.remote.get(&e.id).and_then(|r| r.cover_url.clone())?;
            ctx.online.images.get(&url)
        } else {
            ctx.cover(e)
        }
    }

    /// Best local or online record for (song, difficulty): (record, from the server?).
    fn best_of(ctx: &Ctx, e: &SongEntry, diff: usize) -> Option<(crate::settings::ScoreRecord, bool)> {
        let key = e.charts[diff].map(|c| Scores::key(&e.id, diff, c.fingerprint));
        let local = key.and_then(|k| ctx.scores.get(&k).cloned());
        if let Some(ob) = ctx.online.best(&e.id, diff_key(Difficulty::from_index(diff))) {
            if ob.score > 0 && local.as_ref().map(|b| ob.score > b.score).unwrap_or(true) {
                return Some((
                    crate::settings::ScoreRecord {
                        score: ob.score,
                        accuracy: (ob.accuracy / 100.0) as f32,
                        max_combo: ob.max_combo as u32,
                        grade: ob.grade.clone(),
                        full_combo: ob.full_combo,
                        ..Default::default()
                    },
                    true,
                ));
            }
        }
        local.map(|b| (b, false))
    }

    // ------------------------------------------------------------ left panel

    fn draw_left(&mut self, ctx: &mut Ctx) {
        let beat = ctx.beat();
        let acc = ctx.stage.accent;
        let cur = self.current().cloned();
        let cover = cur.as_ref().and_then(|e| self.cover_of(ctx, e));
        let cx = ctx.gfx.vw * 0.21 + 20.0;
        let cy = 352.0;
        let cs = 372.0;
        let pop = ease_out_back(self.sel_anim);
        {
            let g = &ctx.gfx;
            // The cover: a clean white-rimmed square with a soft shadow, breathing on the beat.
            g.additive(true);
            draw::glow_ellipse_raw(g, vec2(cx, cy), cs * 0.85, cs * 0.85, alpha(acc, 0.14 + 0.1 * beat.pulse));
            g.additive(false);
            if let Some(tex) = &cover {
                let s = cs * (0.94 + 0.06 * pop);
                draw_rectangle(cx - s / 2.0 + 10.0, cy - s / 2.0 + 18.0, s, s, alpha(BLACK, 0.35));
                draw_rectangle(cx - s / 2.0 - 5.0, cy - s / 2.0 - 5.0, s + 10.0, s + 10.0, WHITE);
                draw_texture_ex(tex, cx - s / 2.0, cy - s / 2.0, WHITE, DrawTextureParams { dest_size: Some(vec2(s, s)), ..Default::default() });
            } else if let Some(l) = cur.as_ref().and_then(|e| e.locked) {
                super::shell::rrect(Rect::new(cx - cs / 2.0, cy - cs / 2.0, cs, cs), 8.0, super::shell::PLATE);
                crate::icons::draw(crate::icons::Icon::Lock, vec2(cx, cy - 34.0), 64.0, Color::new(0.6, 0.6, 0.64, 0.9));
                for (i, line) in crate::ui::wrap_text(g, F::UiBold, l.message(), 17.0, 0.2, cs - 60.0).iter().enumerate() {
                    draw::text_t(g, F::UiBold, line, cx, cy + 34.0 + i as f32 * 26.0, 17.0, 0.2, TEXT, Align::Center);
                }
            } else {
                super::shell::rrect(Rect::new(cx - cs / 2.0, cy - cs / 2.0, cs, cs), 8.0, super::shell::PLATE);
                let m = if self.tab == Tab::Playlists && self.open_pl.is_none() { t!("menus.select.pick_playlist") } else if cur.is_some() { t!("menus.select.loading_art") } else { t!("menus.select.no_song") };
                let m = draw::fit(g, F::UiBold, m, 18.0, 0.3, cs - 40.0);
                draw::text_t(g, F::UiBold, &m, cx, cy, 18.0, 0.3, TEXT_DIM, Align::Center);
            }
        }

        // Title, artist, one meta line, moods.
        let base_y = cy + cs / 2.0;
        if let Some(e) = &cur {
            let fav = ctx.online.playlists.is_favorite(&e.id);
            let g = &ctx.gfx;
            let tsize = {
                let w = draw::measure(g, F::Light, &e.meta.title, 60.0, 0.0);
                if w > cs + 110.0 { (60.0 * (cs + 110.0) / w).max(34.0) } else { 60.0 }
            };
            let title = draw::fit(g, F::Light, &e.meta.title, tsize, 0.0, cs + 110.0);
            draw::text_t(g, F::Light, &title, cx, base_y + 76.0, tsize, 0.0, WHITE, Align::Center);
            let artist = draw::fit(g, F::UiBold, &crate::i18n::upper(&e.meta.artist), 18.0, 0.24, cs + 60.0);
            let aw = draw::measure(g, F::UiBold, &artist, 18.0, 0.24);
            draw::text_t(g, F::UiBold, &artist, cx, base_y + 122.0, 18.0, 0.24, alpha(acc, 0.95), Align::Center);
            let mut parts = vec![format!("{:.0} BPM", e.meta.bpm), fmt_time(e.meta.duration)];
            if !e.meta.genre.is_empty() {
                parts.push(e.meta.genre.clone());
            }
            if let Some(r) = self.remote.get(&e.id) {
                if let Some(c) = r.charter.as_ref().filter(|_| r.kind != "studio") {
                    parts.push(t!("menus.select.map_by", name = crate::i18n::upper(&c.username)));
                }
            }
            let meta = draw::fit(g, F::UiSemi, &parts.join("  ·  "), 17.0, 0.12, cs + 120.0);
            draw::text_t(g, F::UiSemi, &meta, cx, base_y + 152.0, 17.0, 0.12, TEXT_DIM, Align::Center);
            // Moods as small chips (centred, as many as fit).
            let moods: Vec<&String> = e.meta.moods.iter().take(5).collect();
            if !moods.is_empty() {
                let widths: Vec<f32> = moods.iter().map(|m| draw::measure(g, F::UiBold, &crate::i18n::upper(m), 12.0, 0.14) + 22.0).collect();
                let mut total: f32 = widths.iter().sum::<f32>() + 8.0 * (moods.len() as f32 - 1.0);
                let mut n = moods.len();
                while total > cs + 120.0 && n > 1 {
                    n -= 1;
                    total -= widths[n] + 8.0;
                }
                let mut x = cx - total / 2.0;
                for i in 0..n {
                    let r = Rect::new(x, base_y + 172.0, widths[i], 24.0);
                    super::shell::rrect(r, 12.0, super::shell::PLATE);
                    draw::outline(&[vec2(r.x + 12.0, r.y), vec2(r.x + r.w - 12.0, r.y), vec2(r.x + r.w, r.y + 12.0), vec2(r.x + r.w - 12.0, r.y + r.h), vec2(r.x + 12.0, r.y + r.h), vec2(r.x, r.y + 12.0)], 1.0, alpha(WHITE, 0.14), true);
                    draw::text_t(g, F::UiBold, &crate::i18n::upper(moods[i]), r.x + r.w / 2.0, r.y + 12.0, 12.0, 0.14, TEXT, Align::Center);
                    x += widths[i] + 8.0;
                }
            }
            // ♥ next to the artist (click toggles).
            let hc = vec2(cx + aw / 2.0 + 26.0, base_y + 121.0);
            let hr = Rect::new(hc.x - 15.0, hc.y - 15.0, 30.0, 30.0);
            let over = hr.contains(ctx.ui.mouse);
            if over {
                ctx.ui.hot = ui::id("sel_heart");
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    self.acts.push(Act::Fav);
                }
            }
            if Self::online_song(ctx, e) {
                heart(hc, if over { 22.0 } else { 19.0 }, if fav { FUCHSIA } else { alpha(TEXT_DIM, if over { 1.0 } else { 0.7 }) }, fav);
            }
            if let Some(d) = ctx.lib.player_dl.get(&e.id) {
                let line = match &d.error {
                    Some(err) => t!("menus.select.download_failed", why = crate::i18n::upper(err)),
                    None => t!("menus.select.downloading", pct = format!("{:.0}", d.fraction() * 100.0)),
                };
                let g = &ctx.gfx;
                let line = draw::fit(g, F::UiBold, &line, 15.0, 0.2, cs + 160.0);
                draw::text_t(g, F::UiBold, &line, cx, base_y + 210.0, 15.0, 0.2, if d.error.is_some() { CORAL } else { acc }, Align::Center);
            }
        }

        // Difficulty tiles (names only); grey for a level that can't be played.
        let locked = cur.as_ref().is_some_and(|e| e.locked.is_some());
        let g = &ctx.gfx;
        let (tw, th, gap) = (128.0, 92.0, 12.0);
        let n = self.max_diff() + 1;
        let total = tw * n as f32 + gap * (n - 1) as f32;
        let x0 = cx - total / 2.0;
        let y0 = base_y + 226.0;
        for i in 0..n {
            let d = Difficulty::from_index(i);
            let a = self.diff_anim[i];
            let info = cur.as_ref().and_then(|e| e.charts[i]);
            let col = if locked { greyed(d.color()) } else { d.color() };
            let r0 = Rect::new(x0 + i as f32 * (tw + gap), y0 - a * 10.0, tw, th);
            let over = r0.contains(ctx.ui.mouse);
            if over && info.is_some() {
                ctx.ui.hot = ui::id(&format!("sel_diff{i}"));
                if ctx.ui.pressed && !ctx.ui.consumed {
                    self.acts.push(Act::Diff(i));
                    ctx.ui.consumed = true;
                }
            }
            let hov: f32 = if over { 1.0 } else { 0.0 };
            let pts = super::shell::slant(Rect::new(r0.x, r0.y, r0.w, r0.h - 18.0), 16.0);
            draw::poly(&pts.map(|p| p + vec2(4.0, 10.0)), alpha(BLACK, 0.3));
            draw::poly(&pts, mix(super::shell::PLATE, col, 0.9 * a));
            if hov > 0.0 || a > 0.5 {
                draw::outline(&pts, 1.5, alpha(WHITE, 0.5 * hov.max(a)), true);
            }
            draw::poly(&[vec2(r0.x + 8.0, r0.y + r0.h - 12.0), vec2(r0.x + r0.w - 22.0, r0.y + r0.h - 12.0), vec2(r0.x + r0.w - 23.0, r0.y + r0.h - 8.0), vec2(r0.x + 7.0, r0.y + r0.h - 8.0)], alpha(col, if info.is_some() { 0.9 } else { 0.3 }));
            // Names only: level numbers are deliberately not shown (see view::SORT_KEYS).
            let name_col = if info.is_some() { mix(mix(col, WHITE, 0.25), BG0, a) } else { alpha(TEXT_FAINT, 1.0) };
            draw::text_t(g, F::UiBold, d.name(), r0.x + tw / 2.0, r0.y + (th - 18.0) / 2.0 + 1.0, 18.0, 0.14, name_col, Align::Center);
            if a > 0.5 && !locked {
                draw::sparkle(vec2(r0.x + r0.w - 12.0, r0.y + 2.0), 9.0 + beat.pulse * 4.0, ctx.time, WHITE);
            }
        }
        let ay = y0 + th / 2.0;
        for side in [-1.0f32, 1.0] {
            let x = cx + side * (total / 2.0 + 24.0);
            draw::poly(&[vec2(x + side * 9.0, ay), vec2(x - side * 7.0, ay - 11.0), vec2(x - side * 7.0, ay + 11.0)], alpha(TEXT_DIM, 0.8));
        }
    }

    // ------------------------------------------------------------ tabs, sort, filters, search

    fn draw_top(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (lx, lw) = Self::geom(ctx);
        let full = lw + 60.0;
        // Tabs.
        let g = &ctx.gfx;
        let sort_label = t!("menus.select.sort", name = view::sort_name(self.sort));
        let sort_w = draw::measure(g, F::UiBold, &sort_label, 17.0, 0.08) + 54.0;
        let natural: f32 = TABS.iter().map(|t| draw::measure(g, F::Hero, tab_name(*t), 28.0, 0.02) + 44.0 + 8.0).sum();
        let k = ((full - sort_w - 20.0) / natural).min(1.0);
        let mut x = lx;
        let y = 70.0;
        for t in TABS {
            let label = tab_name(t);
            let w = (draw::measure(&ctx.gfx, F::Hero, label, 28.0, 0.02) + 44.0) * k;
            let r = Rect::new(x, y - 26.0, w, 52.0);
            let over = r.contains(ctx.ui.mouse);
            if over {
                ctx.ui.hot = ui::id(&format!("sel_tab{t:?}"));
                if ctx.ui.pressed && !ctx.ui.consumed && self.loading.is_none() {
                    ctx.ui.consumed = true;
                    self.acts.push(Act::Tab(t));
                }
            }
            let g = &ctx.gfx;
            let col = if t == Tab::Players { mix(acc, AMBER, 0.6) } else { acc };
            if t == self.tab {
                draw::text_t(g, F::Light, label, r.x + w / 2.0, y - 2.0, 34.0 * k, 0.0, WHITE, Align::Center);
                draw::poly(&super::shell::slant(Rect::new(r.x + 14.0, y + 22.0, w - 28.0, 5.0), 3.0), col);
            } else {
                draw::text_t(g, F::Light, label, r.x + w / 2.0, y - 2.0, 30.0 * k, 0.0, alpha(TEXT, if over { 0.9 } else { 0.5 }), Align::Center);
            }
            x += w + 8.0 * k;
        }
        draw_rectangle(lx, y + 30.0, full, 1.0, alpha(WHITE, 0.12));
        // SORT chip (not on the playlist grid).
        let grid = self.tab == Tab::Playlists && self.open_pl.is_none();
        if !grid && glyph_chip(ctx, "sel_sort", Rect::new(lx + full - sort_w, y - 20.0, sort_w, 40.0), &sort_label, Glyph::Down, self.sort != 0, acc) {
            self.acts.push(Act::Sort);
        }
        // Filter row: GENRE  MOOD  [pills]  ·  count  ·  search box.
        let fy = 150.0;
        let sw = (lw * 0.34).clamp(220.0, 340.0);
        let sr = Rect::new(lx + full - sw, fy - 21.0, sw, 42.0);
        if !grid {
            let open = self.pop.as_ref().map(|p| p.kind);
            let gsel = open == Some(PopKind::Genre) || self.filters.genre.is_some();
            if glyph_chip(ctx, "sel_genre", Rect::new(lx, fy - 20.0, 170.0, 40.0), t!("menus.select.genre"), Glyph::Down, gsel, acc) {
                self.acts.push(Act::Pop(PopKind::Genre));
            }
            let msel = open == Some(PopKind::Mood) || !self.filters.moods.is_empty();
            if glyph_chip(ctx, "sel_mood", Rect::new(lx + 184.0, fy - 20.0, 170.0, 40.0), t!("menus.select.mood"), Glyph::Down, msel, acc) {
                self.acts.push(Act::Pop(PopKind::Mood));
            }
            // Active filters as removable pills.
            let mut px = lx + 370.0;
            let limit = sr.x - 120.0;
            let mut pills: Vec<(String, Act)> = Vec::new();
            if let Some(gn) = &self.filters.genre {
                pills.push((gn.clone(), Act::ClearGenre));
            }
            for m in &self.filters.moods {
                pills.push((m.clone(), Act::ClearMood(m.clone())));
            }
            for (i, (label, act)) in pills.iter().enumerate() {
                let text = crate::i18n::upper(label);
                let w = draw::measure(&ctx.gfx, F::UiBold, &text, 14.0, 0.08) + 50.0;
                if px + w > limit {
                    let more = format!("+{}", pills.len() - i);
                    draw::text_t(&ctx.gfx, F::UiBold, &more, px + 4.0, fy, 15.0, 0.06, acc, Align::Left);
                    break;
                }
                if glyph_chip(ctx, &format!("sel_pill{i}"), Rect::new(px, fy - 17.0, w, 34.0), &text, Glyph::Cross, true, acc) {
                    self.acts.push(act.clone());
                }
                px += w + 8.0;
            }
            let count = if self.tab == Tab::Players { tn!("menus.select.n_maps", self.items.len()) } else { tn!("menus.select.n_songs", self.items.len()) };
            draw::text_t(&ctx.gfx, F::UiBold, &count, sr.x - 16.0, fy, 13.0, 0.24, TEXT_DIM, Align::Right);
        } else {
            let n = ctx.online.playlists.index.len();
            if n > 0 {
                draw::text_t(&ctx.gfx, F::UiBold, &tn!("menus.select.n_playlists", n), sr.x - 16.0, fy, 13.0, 0.24, TEXT_DIM, Align::Right);
            }
        }
        let ph = match self.tab {
            Tab::Players => t!("menus.select.search_maps_key"),
            Tab::Playlists if grid => t!("menus.select.search_playlists_key"),
            _ => t!("menus.select.search_songs_key"),
        };
        ctx.ui.text_field_ex(&ctx.gfx, SEARCH, sr, "", &mut self.q_edit, &FieldOpts { max_chars: 60, placeholder: ph, scene_keys: true, ..FieldOpts::default() });
        if self.q_edit.is_empty() && ctx.ui.focus != ui::id(SEARCH) {
            crate::icons::draw(crate::icons::Icon::Search, vec2(sr.x + sr.w - 22.0, sr.y + sr.h / 2.0), 20.0, alpha(TEXT_DIM, 0.8));
        }
        if !self.q_edit.is_empty() {
            let cr = Rect::new(sr.x + sr.w - 38.0, sr.y + 6.0, 30.0, 30.0);
            if glyph_chip(ctx, "sel_qclear", cr, "", Glyph::Cross, false, acc) {
                self.acts.push(Act::ClearSearch);
            }
        }
        if self.tab == Tab::Players && ctx.online.player.loading() {

            draw::diamond(vec2(sr.x - 120.0, fy), 3.0 + 2.0 * (ctx.time * 6.0).sin().abs(), acc);
        }
    }

    // ------------------------------------------------------------ rows

    fn draw_list(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (lx, lw) = Self::geom(ctx);
        let top = self.list_top();
        let bottom = Self::list_bottom(ctx);
        let rh = Self::row_h();
        let n = self.items.len();
        let vis = self.visible_rows(ctx);
        // Rows on screen (one extra at each end fades in / out).
        let first = (self.scroll.floor() as isize - 1).max(0) as usize;
        let last = ((self.scroll + vis).ceil() as usize + 1).min(n);
        let rows: Vec<(usize, SongEntry)> = (first..last).map(|i| (i, self.items[i].clone())).collect();
        let thumbs: Vec<Option<Texture2D>> = rows.iter().map(|(_, e)| self.cover_of(ctx, e)).collect();
        let wide = lw >= 760.0;
        let in_own = self.tab == Tab::Playlists && self.open_pl.as_ref().and_then(|id| ctx.online.playlists.find(id)).map(|p| p.is_own()).unwrap_or(false);
        for (k, (pos, e)) in rows.iter().enumerate() {
            let y = top + (*pos as f32 - self.scroll) * rh;
            // Fade rows that slide past the edges.
            let edge = (1.0 + (y - top) / (rh * 0.5)).min(1.0 + (bottom - (y + rh)) / (rh * 0.5));
            let fade = clamp01(edge) * ease_out_cubic(clamp01(self.intro * 2.0 - k as f32 * 0.04));
            if fade <= 0.01 {
                continue;
            }
            let selected = *pos == self.sel;
            let r = Rect::new(lx, y + 4.0, lw, rh - 8.0);
            let over = r.contains(ctx.ui.mouse) && fade > 0.5;
            if over {
                ctx.ui.hot = ui::id(&format!("row{}", e.id));
                if ctx.ui.pressed && !ctx.ui.consumed && self.loading.is_none() {
                    // The ♥ of the selected row toggles instead.
                    let heart_x = r.x + r.w - if wide { 510.0 } else { 340.0 };
                    if selected && (ctx.ui.mouse.x - heart_x).abs() < 16.0 {
                        self.acts.push(Act::Fav);
                    } else {
                        if let Some(e) = self.items.get(*pos) {
                            self.acts.push(Act::Row(e.id.clone()));
                        }
                    }
                    ctx.ui.consumed = true;
                }
            }
            let g = &ctx.gfx;
            // A level this build can't open: greyed out, with why under the title.
            let locked = e.locked;
            let ea = if locked.is_some() { mix(BG2, TEXT_DIM, 0.6) } else { e.accent() };
            let fade = if locked.is_some() { fade * 0.6 } else { fade };
            // A slanted plate per row; the selected one leans out, takes the song's colour and
            // gets the white rim and the diamond on its left.
            let lean = if selected { 18.0 } else if over { 8.0 } else { 0.0 };
            let r = Rect::new(r.x + lean, r.y, r.w - lean, r.h);
            let pts = super::shell::slant(r, 16.0);
            let plate = super::shell::PLATE;
            let fill = if selected { mix(plate, ea, 0.3) } else if over { mix(plate, WHITE, 0.06) } else { plate };
            draw::poly(&pts.map(|p| p + vec2(4.0, 8.0)), alpha(BLACK, 0.25 * fade));
            draw::poly(&pts, alpha(fill, (if selected { 0.96 } else { 0.82 }) * fade));
            if selected {
                draw::outline(&pts, 2.0, alpha(WHITE, 0.6 * fade), true);
                draw::diamond(vec2(r.x - 20.0, r.y + r.h / 2.0), 7.0, alpha(WHITE, fade));
                draw::poly(&[vec2(r.x + 8.0, r.y + r.h + 3.0), vec2(r.x + r.w * 0.6, r.y + r.h + 3.0), vec2(r.x + r.w * 0.6 - 2.0, r.y + r.h + 6.0), vec2(r.x + 6.0, r.y + r.h + 6.0)], alpha(ea, fade));
            }
            // Thumbnail.
            let ts = r.h - 6.0;
            let tx = r.x + 4.0;
            let ty = r.y + 3.0;
            draw_rectangle(tx - 2.0, ty - 2.0, ts + 4.0, ts + 4.0, alpha(WHITE, 0.85 * fade));
            match &thumbs[k] {
                Some(t) => draw_texture_ex(t, tx, ty, alpha(WHITE, fade), DrawTextureParams { dest_size: Some(vec2(ts, ts)), ..Default::default() }),
                None => draw_rectangle(tx, ty, ts, ts, alpha(mix(BG2, ea, 0.4), fade)),
            }
            // Right-hand columns: genre · BPM · length · difficulty dots · grade.
            let rx = r.x + r.w - 10.0;
            let cy = r.y + r.h / 2.0;
            let grade_x = rx - 24.0;
            let dots_x = rx - 132.0; // four difficulty dots, no level numbers
            let len_x = rx - 156.0;
            let bpm_x = rx - 242.0;
            let genre_r = rx - 292.0; // right edge of the genre tag
            if let Some((b, _)) = Self::best_of(ctx, e, self.diff) {
                draw::grade(g, &b.grade, vec2(grade_x, cy), 30.0 * 0.72, fade);
            }
            for d in 0..5 {
                if e.charts[d].is_some() {
                    let on = d == self.diff;
                    let p = vec2(dots_x + d as f32 * 20.0, cy);
                    draw::diamond(p, if on { 7.5 } else { 4.5 }, alpha(if locked.is_some() { greyed(Difficulty::from_index(d).color()) } else { Difficulty::from_index(d).color() }, fade * if on { 1.0 } else { 0.5 }));
                }
            }
            draw::text_t(g, F::Mono, &fmt_time(e.meta.duration), len_x, cy, 16.0, 0.0, alpha(TEXT, 0.8 * fade), Align::Right);
            let mut text_r = len_x - 70.0;
            if wide {
                draw::text_t(g, F::Mono, &format!("{:.0}", e.meta.bpm), bpm_x, cy - 1.0, 17.0, 0.0, alpha(TEXT, 0.8 * fade), Align::Right);
                draw::text_t(g, F::UiBold, "BPM", bpm_x + 4.0, cy, 11.0, 0.2, alpha(TEXT_DIM, fade), Align::Left);
                text_r = genre_r - 170.0;
                if !e.meta.genre.is_empty() {
                    let gt = draw::fit(g, F::UiBold, &crate::i18n::upper(&e.meta.genre), 12.0, 0.12, 150.0);
                    let w = draw::measure(g, F::UiBold, &gt, 12.0, 0.12) + 16.0;
                    tag(g, genre_r - w, cy, &gt, 12.0, alpha(mix(BG1, ea, 0.35), 0.9 * fade), alpha(TEXT, fade));
                }
            }
            // ♥ (favorites) left of the columns.
            let fav = ctx.online.playlists.is_favorite(&e.id);
            let heart_x = r.x + r.w - if wide { 510.0 } else { 340.0 };
            if fav {
                heart(vec2(heart_x, cy), 18.0, alpha(FUCHSIA, fade), true);
            } else if selected && Self::online_song(ctx, e) {
                heart(vec2(heart_x, cy), 18.0, alpha(WHITE, 0.45 * fade), false);
            }
            text_r = text_r.min(heart_x - 20.0);
            if selected && in_own && Self::online(ctx) {
                text_r = text_r.min(heart_x - 150.0); // room for the up / down / remove buttons
            }
            // Title + NEW, artist.
            let text_x = tx + ts + 18.0;
            let maxw = (text_r - text_x).max(80.0);
            let is_new = !e.player && self.new_ids.contains(&e.id);
            let new_w = if is_new { draw::measure(g, F::UiBold, t!("menus.select.new"), 11.0, 0.12) + 11.0 * 1.3 + 16.0 } else { 0.0 };
            let (tf, ts2) = if selected { (F::UiBold, 27.0) } else { (F::UiSemi, 24.0) };
            let title = draw::fit(g, tf, &e.meta.title, ts2, 0.02, maxw - new_w);
            let tw = draw::measure(g, tf, &title, ts2, 0.02);
            let title_col = if selected { WHITE } else { mix(TEXT_DIM, TEXT, 0.55) };
            draw::text_t(g, tf, &title, text_x, cy - rh * 0.14, ts2, 0.02, alpha(title_col, fade), Align::Left);
            if is_new {
                tag(g, text_x + tw + 12.0, cy - rh * 0.14, t!("menus.select.new"), 11.0, alpha(AMBER, fade), BG0);
            }
            if let Some(l) = locked {
                let msg = draw::fit(g, F::UiBold, l.message(), 14.0, 0.12, maxw);
                draw::text_t(g, F::UiBold, &msg, text_x + 1.0, cy + rh * 0.2, 14.0, 0.12, alpha(mix(TEXT_DIM, TEXT, 0.45), (0.95 * fade / 0.6).min(1.0)), Align::Left);
            } else {
                let artist = draw::fit(g, F::UiSemi, &e.meta.artist, 16.0, 0.04, maxw);
                draw::text_t(g, F::UiSemi, &artist, text_x + 1.0, cy + rh * 0.2, 16.0, 0.04, alpha(if selected { TEXT } else { TEXT_DIM }, 0.92 * fade), Align::Left);
            }
        }
        if in_own {
            self.draw_row_tools(ctx, top, rh);
        }
        // Scrollbar.

        let sx = lx + lw + 22.0;
        draw_line(sx, top, sx, bottom, 1.5, alpha(acc, 0.5));
        draw::diamond_line(vec2(sx, top - 14.0), 9.0, 2.0, acc);
        draw::diamond_line(vec2(sx, bottom + 14.0), 9.0, 2.0, acc);
        if n as f32 > vis {
            let k = self.scroll / (n as f32 - vis).max(1.0);
            let h = ((bottom - top) * vis / n as f32).max(36.0);
            let y = lerp(top, bottom - h, clamp01(k));
            draw_rectangle(sx - 3.0, y, 6.0, h, acc);
        }
        if n == 0 {
            self.draw_empty(ctx);
        }
    }

    /// Empty list: say why, and offer the way out.
    fn draw_empty(&mut self, ctx: &mut Ctx) {
        let (lx, _) = Self::geom(ctx);
        let y = self.list_top() + 90.0;
        let q = self.q_applied.trim().to_string();
        let filtered = self.filters.active() || !q.is_empty();
        let (head, sub): (String, String) = if filtered {
            let mut what = self.filters.describe();
            if !q.is_empty() {
                what = if what.is_empty() { format!("\"{q}\"") } else { format!("\"{q}\" + {what}") };
            }
            let what = crate::i18n::upper(&what);
            (if self.tab == Tab::Players { t!("menus.select.no_maps_match", what = what) } else { t!("menus.select.no_songs_match", what = what) }, t!("menus.select.fewer_filters").into())
        } else {
            match self.tab {
                Tab::Players => {
                    let p = &ctx.online.player;
                    if p.loading() {
                        (t!("menus.select.loading_maps").into(), String::new())
                    } else if let Some(e) = &p.error {
                        (t!("menus.select.cant_load_maps").into(), e.message())
                    } else if !Self::online(ctx) {
                        (t!("menus.select.maps_online").into(), t!("menus.select.maps_online_sub").into())
                    } else {
                        (t!("menus.select.no_maps_yet").into(), t!("menus.select.no_maps_yet_sub").into())
                    }
                }
                Tab::Playlists => {
                    let id = self.open_pl.clone().unwrap_or_default();
                    let pl = &ctx.online.playlists;
                    if pl.loading(&id) && !pl.opened.contains_key(&id) {
                        (t!("menus.select.loading_playlist").into(), String::new())
                    } else if let Some(e) = pl.open_err.get(&id).filter(|_| !pl.opened.contains_key(&id)) {
                        (t!("menus.select.cant_load_playlist").into(), if Self::online(ctx) { e.message() } else { t!("menus.select.you_offline").into() })
                    } else {
                        (t!("menus.select.playlist_empty").into(), t!("menus.select.playlist_empty_sub").into())
                    }
                }
                Tab::Songs => (t!("menus.select.no_songs_yet").into(), t!("menus.select.no_songs_yet_sub").into()),
            }
        };
        let g = &ctx.gfx;
        let head = draw::fit(g, F::Hero, &head, 40.0, 0.0, Self::geom(ctx).1 - 40.0);
        draw::text_t(g, F::Hero, &head, lx + 30.0, y, 40.0, 0.0, TEXT, Align::Left);
        let sub = draw::fit(g, F::UiSemi, &sub, 19.0, 0.02, Self::geom(ctx).1 - 40.0);
        draw::text_t(g, F::UiSemi, &sub, lx + 32.0, y + 46.0, 19.0, 0.02, TEXT_DIM, Align::Left);
        let clear_w = (draw::measure(&ctx.gfx, F::UiBold, t!("menus.select.clear_filters"), 54.0 * 0.4, 0.14) + 70.0).max(260.0);
        if filtered && ctx.ui.button(&ctx.gfx, "sel_clearall", Rect::new(lx + 30.0, y + 80.0, clear_w, 54.0), t!("menus.select.clear_filters"), true) {
            self.acts.push(Act::ClearFilters);
            self.acts.push(Act::ClearSearch);
        }
        let failed = self.tab == Tab::Players && ctx.online.player.error.is_some() && !filtered;
        if failed && ctx.ui.button(&ctx.gfx, "sel_retry", Rect::new(lx + 30.0, y + 80.0, 220.0, 54.0), t!("menus.retry"), true) {
            self.browse_players(ctx, true);
        }
    }

    // ------------------------------------------------------------ best card + mods

    fn draw_best(&mut self, ctx: &mut Ctx) {
        let Some(e) = self.current().cloned() else { return };
        let acc = ctx.stage.accent;
        let (lx, _) = Self::geom(ctx);
        let vh = ctx.gfx.vh;
        let r = Rect::new(lx + 40.0, vh - 226.0, 540.0, 96.0);
        if e.locked.is_some() {
            // Can't be played: no best / rank card, the options greyed out and inert.
            self.draw_mods(ctx, r, true);
            return;
        }
        let best = Self::best_of(ctx, &e, self.diff);
        let has_best = best.is_some();
        // Your rank on this board (online).
        let rank = self.board_key.as_ref().filter(|_| Self::online(ctx)).and_then(|k| ctx.online.board_cached(k)).and_then(|s| s.data.as_ref()).and_then(|d| d.as_ref().ok()).and_then(|b| b.me.clone());
        let g = &ctx.gfx;
        // A dark slanted plate with the song's colour line under it (0.4.1).
        let pts = super::shell::slant(r, 24.0);
        draw::poly(&pts.map(|p| p + vec2(5.0, 10.0)), alpha(BLACK, 0.3));
        draw::poly(&pts, super::shell::PLATE);
        draw::poly(&[vec2(r.x + 10.0, r.y + r.h + 4.0), vec2(r.x + r.w - 40.0, r.y + r.h + 4.0), vec2(r.x + r.w - 42.0, r.y + r.h + 8.0), vec2(r.x + 8.0, r.y + r.h + 8.0)], acc);
        let dark = TEXT;
        draw::diamond(vec2(r.x + 30.0, r.y + 30.0), 4.0, acc);
        draw::text_t(g, F::UiBold, t!("menus.select.best"), r.x + 42.0, r.y + 30.0, 15.0, 0.32, acc, Align::Left);
        let best_w = draw::measure(g, F::UiBold, t!("menus.select.best"), 15.0, 0.32) + 18.0;
        match best {
            Some((b, online)) => {
                if online {
                    draw::text_t(g, F::UiBold, t!("menus.select.online"), r.x + 24.0 + (best_w + 14.0).max(72.0), r.y + 30.0, 12.0, 0.24, scale_rgb(acc, 0.6), Align::Left);
                }
                draw::text_t(g, F::Light, &thousands(b.score), r.x + 24.0, r.y + 64.0, 36.0, 0.0, WHITE, Align::Left);
                draw::text_t(g, F::UiBold, &format!("{:.2}%", b.accuracy * 100.0), r.x + 240.0, r.y + 66.0, 18.0, 0.06, dark, Align::Left);
                draw::grade(g, &b.grade, vec2(r.x + r.w - 76.0, r.y + 48.0), 62.0 * 0.72, 1.0);
                if b.full_combo {
                    draw::text_t(g, F::UiBold, t!("menus.full_combo"), r.x + 240.0, r.y + 30.0, 14.0, 0.2, scale_rgb(acc, 0.7), Align::Left);
                }
            }
            None => draw::text_t(g, F::Light, t!("menus.no_plays_yet"), r.x + 26.0, r.y + 64.0, 28.0, 0.0, alpha(dark, 0.6), Align::Left),
        }
        // Rank on this board, reserved space (no jump when it arrives).
        let rank_line = match (&rank, Self::online_song(ctx, &e), Self::online(ctx)) {
            (Some(m), _, true) => t!("menus.select.worldwide", rank = thousands(m.rank)),
            (None, true, true) if has_best => t!("menus.not_ranked_yet").into(),
            _ => String::new(),
        };
        let rank_line = draw::fit(g, F::UiBold, &rank_line, 14.0, 0.16, r.w - 360.0 - 34.0);
        draw::text_t(g, F::UiBold, &rank_line, r.x + 360.0, r.y + 66.0, 14.0, 0.16, scale_rgb(acc, 0.6), Align::Left);
        if let Some(c) = &e.authors[self.diff] {
            draw::text_t(g, F::UiSemi, &t!("menus.select.chart_by", name = crate::i18n::upper(c)), r.x + r.w + 24.0, r.y + 30.0, 14.0, 0.2, TEXT_DIM, Align::Left);
        }
        self.draw_mods(ctx, r, false);
    }

    /// Mods (PRACTICE cycles its speed), right of the best card `r`. Chips shrink to fit narrow
    /// windows. `off`: grey, and clicks do nothing.
    fn draw_mods(&mut self, ctx: &mut Ctx, r: Rect, off: bool) {
        let acc = ctx.stage.accent;
        let names = self.mod_names();
        let x0 = r.x + r.w + 24.0;
        let room = ctx.gfx.vw - 30.0 - x0;
        // Each chip as wide as its label needs (at least the English widths); PRACTICE leaves
        // room for its speed.
        let mut widths = [96.0f32, 80.0, 96.0, 150.0];
        for (i, w) in widths.iter_mut().enumerate() {
            let label = if i == 3 { t!("menus.mods.practice_pct", p = 75) } else { names[i].0.clone() };
            *w = w.max(draw::measure(&ctx.gfx, F::UiBold, &label, 40.0 * 0.42, 0.08) + 22.0);
        }
        let k = (room / (widths.iter().sum::<f32>() + 8.0 * 3.0)).min(1.0);
        let mut mx = x0;
        for (i, (name, on)) in names.iter().enumerate() {
            let mr = Rect::new(mx, r.y + 50.0, widths[i] * k, 40.0);
            mx += widths[i] * k + 8.0;
            let col = if off { LOCKED_BUTTON } else if i == 3 { AMBER } else { acc };
            if ctx.ui.plate_chip(&ctx.gfx, &format!("sel_mod{i}"), mr, name, *on && !off, col) && !off {
                self.acts.push(Act::Mod(i));
            }
        }
        if self.mods.practice > 0 && !off {
            draw::text_t(&ctx.gfx, F::UiBold, t!("menus.select.practice_note"), x0, r.y + 106.0, 12.0, 0.2, AMBER, Align::Left);
        }
    }

    /// The mods' chip labels (PRACTICE with its speed) and whether each is on.
    pub(super) fn mod_names(&self) -> [(String, bool); 4] {
        let practice = match self.mods.practice {
            0 | 100 => t!("menus.mods.practice").to_string(),
            p => t!("menus.mods.practice_pct", p = p),
        };
        [(t!("menus.mods.no_fail").to_string(), self.mods.no_fail), (t!("menus.mods.auto").to_string(), self.mods.auto), (t!("menus.mods.mirror").to_string(), self.mods.mirror), (practice, self.mods.practice > 0)]
    }

    // ------------------------------------------------------------ ULTRA warning

    fn draw_ultra_warn(&mut self, ctx: &mut Ctx) {
        let Some(t) = self.ultra_warn else { return };
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let k = ease_out_cubic(clamp01(t / 0.25));
        let col = Difficulty::Ultra.color();
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BLACK, 0.72 * k));
        let w = 860.0f32.min(vw - 80.0);
        // Paragraphs (their lines as the text breaks them, wrapped further if too wide).
        let paras = [
            (t!("menus.select.ultra_head"), WHITE, F::UiBold, 20.0),
            (t!("menus.select.ultra_lane"), TEXT, F::UiSemi, 18.0),
            (t!("menus.select.ultra_board"), TEXT, F::UiSemi, 18.0),
            (t!("menus.select.ultra_dizzy"), TEXT_DIM, F::UiSemi, 18.0),
        ];
        let mut lines: Vec<(String, Color, F, f32, f32)> = Vec::new();
        let mut ly = 0.0;
        for (pi, (text, c, f, size)) in paras.iter().enumerate() {
            if pi >= 2 {
                ly += 12.0;
            }
            for part in text.split('\n') {
                for l in crate::ui::wrap_text(&ctx.gfx, *f, part, *size, 0.02, w - 60.0) {
                    lines.push((l, *c, *f, *size, ly));
                    ly += 34.0;
                }
            }
        }
        let h = 430.0f32.max(150.0 + ly + 86.0);
        let r = Rect::new(vw / 2.0 - w / 2.0, vh / 2.0 - h / 2.0 + (1.0 - k) * 30.0, w, h);
        let g = &ctx.gfx;
        g.additive(true);
        draw::glow_ellipse_raw(g, r.center(), w * 0.75, h * 0.7, alpha(col, 0.22 * k));
        g.additive(false);
        draw::chamfer(r, 18.0, alpha(hex(0x0b0716), 0.97 * k));
        draw::chamfer_line(r, 18.0, 2.0, alpha(col, k));
        // The title shakes a little: it's that kind of level.
        let jit = vec2((t * 37.0).sin() * 2.0, (t * 29.0).cos() * 1.5) * (0.5 + 0.5 * (t * 3.0).sin().abs());
        draw::text_fancy(g, F::Hero, "ULTRA", r.x + w / 2.0 + jit.x, r.y + 78.0 + jit.y, 84.0, 0.04, alpha(WHITE, k), alpha(col, k), alpha(scale_rgb(col, 0.3), k), 0.0, Align::Center);
        for (s, c, f, size, ly) in &lines {
            draw::text_t(g, *f, s, r.x + w / 2.0, r.y + 150.0 + ly, *size, 0.02, alpha(*c, k), Align::Center);
        }
        let bw = 220.0;
        let by = r.y + h - 72.0;
        if ctx.ui.button(&ctx.gfx, "ultra_back", Rect::new(r.x + w / 2.0 - bw - 12.0, by, bw, 48.0), t!("menus.back"), false) {
            self.acts.push(Act::UltraBack);
        }
        if ctx.ui.button(&ctx.gfx, "ultra_go", Rect::new(r.x + w / 2.0 + 12.0, by, bw, 48.0), t!("menus.select.play_ultra"), true) {
            self.acts.push(Act::UltraGo);
        }
    }

    // ------------------------------------------------------------ popovers

    fn draw_pop(&mut self, ctx: &mut Ctx) {
        let Some(kind) = self.pop.as_ref().map(|p| p.kind) else { return };
        if kind == PopKind::Picker {
            return self.draw_picker(ctx);
        }
        let acc = ctx.stage.accent;
        let opts = self.pop_options();
        let p = self.pop.as_mut().unwrap();
        let k = ease_out_cubic(clamp01(p.t / 0.15));
        let w = 300.0;
        let row = 40.0;
        let max_rows = 10.0;
        let h = (opts.len().max(1) as f32).min(max_rows) * row + 52.0;
        let r = Rect::new(p.anchor.x, p.anchor.y + p.anchor.h + 8.0 - (1.0 - k) * 10.0, w, h);
        p.rect = r;
        let g = &ctx.gfx;
        draw::chamfer(Rect::new(r.x + 6.0, r.y + 8.0, r.w, r.h), 12.0, alpha(BLACK, 0.4 * k));
        draw::chamfer(r, 12.0, alpha(hex(0x0d0a1e), 0.97 * k));
        draw::chamfer_line(r, 12.0, 1.5, alpha(acc, 0.8 * k));
        let head = if kind == PopKind::Genre { t!("menus.select.genre") } else { t!("menus.select.moods_all") };
        let head = draw::fit(g, F::UiBold, head, 12.0, 0.26, r.w - 32.0);
        draw::text_t(g, F::UiBold, &head, r.x + 16.0, r.y + 22.0, 12.0, 0.26, alpha(TEXT_DIM, k), Align::Left);
        if opts.is_empty() {
            draw::text_t(g, F::UiSemi, t!("menus.select.no_tags"), r.x + 16.0, r.y + 58.0, 16.0, 0.02, alpha(TEXT_DIM, k), Align::Left);
            return;
        }
        // Keep the keyboard selection visible.
        let list_h = h - 44.0;
        let sel_y = p.sel as f32 * row;
        if sel_y - p.scroll > list_h - row {
            p.scroll = sel_y - list_h + row;
        }
        if sel_y < p.scroll {
            p.scroll = sel_y;
        }
        p.scroll = p.scroll.clamp(0.0, (opts.len() as f32 * row - list_h).max(0.0));
        let (scroll, sel) = (p.scroll, p.sel);
        let mut picks = Vec::new();
        for (i, (label, n, on)) in opts.iter().enumerate() {
            let y = r.y + 40.0 + i as f32 * row - scroll;
            if y < r.y + 34.0 || y + row > r.y + h - 4.0 {
                continue;
            }
            let rr = Rect::new(r.x + 8.0, y, r.w - 16.0, row - 4.0);
            let over = rr.contains(ctx.ui.mouse);
            if over {
                ctx.ui.hot = ui::id(&format!("pop{label}"));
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
            // Checkbox.
            let cb = Rect::new(rr.x + 10.0, rr.y + rr.h / 2.0 - 8.0, 16.0, 16.0);
            if *on {
                draw::chamfer(cb, 3.0, acc);
                glyph(cb.center(), 12.0, Glyph::Check, WHITE);
            } else {
                draw::chamfer_line(cb, 3.0, 1.2, alpha(TEXT_DIM, 0.8));
            }
            let l = draw::fit(g, F::UiSemi, label, 17.0, 0.02, rr.w - 100.0);
            draw::text_t(g, F::UiSemi, &l, rr.x + 36.0, rr.y + rr.h / 2.0, 17.0, 0.02, if *on { WHITE } else { TEXT }, Align::Left);
            draw::text_t(g, F::Mono, &n.to_string(), rr.x + rr.w - 12.0, rr.y + rr.h / 2.0, 15.0, 0.0, TEXT_DIM, Align::Right);
        }
        for i in picks {
            if let Some(p) = self.pop.as_mut() {
                p.sel = i;
            }
            self.acts.push(Act::PopPick(i));
        }
    }

    // ------------------------------------------------------------ hints

    fn draw_hints(&self, ctx: &Ctx) {
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        let searching = ctx.ui.focus == ui::id(SEARCH);
        let hints: Vec<(&str, &str)> = if self.dialog.is_some() {
            vec![("ENTER", t!("menus.ok")), ("ESC", t!("menus.cancel"))]
        } else if let Some(p) = &self.pop {
            if p.kind == PopKind::Picker {
                vec![("↑ ↓", t!("menus.select.hint_playlist")), ("ENTER", t!("menus.select.hint_add_remove")), ("ESC", t!("menus.close"))]
            } else {
                vec![("↑ ↓", t!("menus.select.hint_tag")), ("ENTER", t!("menus.select.hint_toggle")), ("BKSP", t!("menus.select.hint_clear")), ("ESC", t!("menus.close"))]
            }
        } else if self.drawer.open {
            self.drawer.hints()
        } else if searching {
            vec![("ENTER", t!("menus.done")), ("ESC", t!("menus.select.hint_clear"))]
        } else if self.tab == Tab::Playlists && self.open_pl.is_none() {
            let own = self.focused_playlist(ctx).map(|p| p.kind == "user").unwrap_or(false);
            let mut v = vec![("TAB", t!("menus.select.hint_panel")), ("Q E", t!("menus.select.hint_tabs")), ("/", t!("menus.select.hint_search")), ("N", t!("menus.select.hint_new"))];
            if own {
                v.push(("R", t!("menus.rename")));
                v.push(("V", t!("menus.select.hint_profile")));
                v.push(("DEL", t!("menus.delete")));
            }
            v.push(("↑ ↓ ← →", t!("menus.select.hint_pick")));
            v
        } else {
            let mut v = vec![
                ("TAB", t!("menus.select.hint_panel")),
                ("Q E", t!("menus.select.hint_tabs")),
                ("O", t!("menus.select.hint_sort")),
                ("G M", t!("menus.select.hint_filter")),
                ("/", t!("menus.select.hint_search")),
                ("F2", t!("menus.select.hint_random")),
                ("F", t!("menus.select.hint_favorite")),
                ("P", t!("menus.select.hint_add_to")),
            ];
            let own = self.tab == Tab::Playlists && self.open_pl.as_ref().and_then(|id| ctx.online.playlists.find(id)).map(|p| p.is_own()).unwrap_or(false);
            if own {
                v.push(("SHIFT ↑ ↓", t!("menus.select.hint_move")));
                v.push(("DEL", t!("menus.select.hint_remove")));
            }
            v.push(("← →", t!("menus.select.hint_level")));
            v
        };
        // PLAY (and PLAY ALL left of it, when a list is showing) keep the bottom right.
        let list = !(self.tab == Tab::Playlists && self.open_pl.is_none()) && self.items.len() > 1;
        let play_w = 260.0 + if list && !g.mobile_ui { 250.0 } else { 0.0 };
        ui::hint_bar_fit(g, vw - play_w, vh - 40.0, vw - play_w - 60.0, &hints);
    }
}
