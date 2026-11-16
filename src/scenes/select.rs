//! Song select: big tilted cover, thumbnail list, LEVEL dial with diamonds.

use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::settings::Scores;
use crate::sfx::Sfx;
use crate::online::hub::{diff_key, BoardKey, PLAYER_SORTS};
use crate::online::types::{thousands, RemoteSong};
use crate::song::{load_async, ChartInfo, LoadHandle, LoadedSong, SongEntry, SongMeta};
use std::collections::HashMap;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar, FieldOpts};
use crate::util::*;
use macroquad::prelude::*;

use super::game::{Game, Launch, Mods};

const SORTS: [&str; 5] = ["ALL MUSIC", "A-Z", "BPM", "LEVEL", "PLAYER MAPS"];
/// Index of the PLAYER MAPS tab: songs other players published on tokigame.com.
const PLAYER_TAB: usize = 4;

pub struct Select {
    /// Songs in list order (PLAYER MAPS: downloaded maps are real entries, the rest are
    /// stand-ins built from the catalog, with an empty `dir`).
    items: Vec<SongEntry>,
    sel: usize,
    scroll: f32,
    diff: usize,
    sort: usize,
    mods: Mods,
    loading: Option<(LoadHandle, SongEntry, usize)>,
    intro: f32,
    sel_anim: f32,
    diff_anim: [f32; 4],
    lib_rev: u64,
    hover_preview: f32,
    next_clicked: bool,

    back_clicked: bool,
    mod_clicked: Option<usize>,
    row_clicked: Option<usize>,
    diff_clicked: Option<usize>,
    wheel_acc: f32,
    wheel_cool: f32,

    /// PLAYER MAPS catalog entries by id.
    remote: HashMap<String, RemoteSong>,
    player_rev: u64,
    /// Search box text; applied 300 ms after the last keystroke.
    q_edit: String,
    q_seen: String,
    q_t: f32,
    sort_clicked: bool,
    tab_clicked: Option<usize>,
    /// Leaderboard: friends scope, the board we want, seconds since it changed (debounce).
    board_friends: bool,
    board_key: Option<BoardKey>,
    board_t: f32,
    board_tab_clicked: Option<bool>,
    /// Catalog + online bests requested with a live session.
    asked_online: bool,
    update_click: Option<u8>,
}

/// Catalog entry -> a song entry the list can draw (no files yet).
fn stand_in(r: &RemoteSong) -> SongEntry {
    let charts = Difficulty::ALL.map(|d| r.has_difficulty(diff_key(d)).then_some(ChartInfo { level: 0, notes: 0, fingerprint: 0 }));
    SongEntry {
        id: r.id.clone(),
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
        },
        charts,
        authors: Default::default(),
        player: true,
        added: crate::online::types::parse_iso(&r.created_at).unwrap_or(0).max(0) as u64,
    }
}

fn is_stand_in(e: &SongEntry) -> bool {
    e.dir.as_os_str().is_empty()
}

impl Select {
    pub fn new(ctx: &mut Ctx) -> Select {
        let q = ctx.online.player.q.clone();
        let mut s = Select {
            items: Vec::new(),
            sel: 0,
            scroll: 0.0,
            diff: ctx.settings.last_difficulty.min(3),
            sort: 0,
            mods: Mods::default(),
            loading: None,
            intro: 0.0,
            sel_anim: 0.0,
            diff_anim: [0.0; 4],
            lib_rev: 0,
            hover_preview: 0.0,
            next_clicked: false,

            back_clicked: false,
            mod_clicked: None,
            row_clicked: None,
            diff_clicked: None,
            wheel_acc: 0.0,
            wheel_cool: 0.0,

            remote: HashMap::new(),
            player_rev: u64::MAX,
            q_edit: q.clone(),
            q_seen: q,
            q_t: 0.0,
            sort_clicked: false,
            tab_clicked: None,
            board_friends: false,
            board_key: None,
            board_t: 0.0,
            board_tab_clicked: None,
            asked_online: ctx.account.status == crate::online::Status::Online,
            update_click: None,
        };
        // Refresh which songs exist online + the player's online bests.
        ctx.online.refresh_catalog(ctx.account.token());
        // Coming back from a player map: reopen that tab.
        if ctx.settings.last_song.as_ref().and_then(|id| ctx.lib.find(id)).map(|e| e.player).unwrap_or(false) {
            s.sort = PLAYER_TAB;
            ctx.online.browse_players(ctx.account.token(), false);
        }
        // QA: TOKI_SELECT_TAB=4 opens PLAYER MAPS.
        if let Some(t) = std::env::var("TOKI_SELECT_TAB").ok().and_then(|v| v.parse::<usize>().ok()).filter(|t| *t < SORTS.len()) {
            s.sort = t;
            if t == PLAYER_TAB {
                ctx.online.browse_players(ctx.account.token(), false);
            }
        }
        s.rebuild(ctx);
        if let Some(last) = ctx.settings.last_song.clone() {
            if let Some(pos) = s.items.iter().position(|e| e.id == last) {
                s.sel = pos;
            }
        } else if let Some(pos) = s.items.iter().position(|e| e.id == "rezadead-pretend") {
            s.sel = pos;
        }
        s.scroll = s.sel as f32;
        s
    }

    fn rebuild(&mut self, ctx: &Ctx) {
        let cur_id = self.items.get(self.sel).map(|e| e.id.clone());
        let mut items: Vec<SongEntry> = Vec::new();
        if self.sort == PLAYER_TAB {
            self.remote.clear();
            for r in &ctx.online.player.songs {
                self.remote.insert(r.id.clone(), r.clone());
                items.push(ctx.lib.find(&r.id).cloned().unwrap_or_else(|| stand_in(r)));
            }
            // Downloaded maps the listing doesn't show (offline, not loaded yet) — unless searching.
            if ctx.online.player.q.trim().is_empty() {
                for e in ctx.lib.songs.iter().filter(|e| e.player) {
                    if !items.iter().any(|x| x.id == e.id) {
                        items.push(e.clone());
                    }
                }
            }
        } else {
            items = ctx.lib.songs.iter().filter(|e| !e.player).cloned().collect();
            match self.sort {
                1 => items.sort_by_key(|e| e.meta.title.to_lowercase()),
                2 => items.sort_by(|a, b| a.meta.bpm.partial_cmp(&b.meta.bpm).unwrap_or(std::cmp::Ordering::Equal)),
                3 => items.sort_by_key(|e| e.charts[self.diff].map(|c| c.level).unwrap_or(0)),
                _ => {}
            }
        }
        self.items = items;
        if let Some(id) = cur_id {
            if let Some(p) = self.items.iter().position(|e| e.id == id) {
                self.sel = p;
            }
        }
        self.sel = self.sel.min(self.items.len().saturating_sub(1));
        self.lib_rev = ctx.lib.revision;
        self.player_rev = ctx.online.player.rev;
    }

    fn current(&self, _ctx: &Ctx) -> Option<&SongEntry> {
        self.items.get(self.sel)
    }

    /// Does this song have a leaderboard on tokigame.com?
    fn online_song(&self, ctx: &Ctx, e: &SongEntry) -> bool {
        e.player || ctx.online.studio_known(&e.id) != Some(false)
    }

    fn start(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let e = self.current(ctx)?.clone();
        if is_stand_in(&e) {
            // A player map that isn't downloaded yet: GET it (it turns playable when done).
            if let Some(r) = self.remote.get(&e.id).cloned() {
                if !ctx.lib.is_downloading_player(&e.id) {
                    ctx.lib.download_player_song(&r);
                    ctx.play(Sfx::UiSelect);
                }
            }
            return None;
        }
        let d = Difficulty::from_index(self.diff);
        if e.charts[self.diff].is_none() {
            ctx.play(Sfx::UiError);
            return None;
        }
        ctx.settings.last_song = Some(e.id.clone());
        ctx.settings.last_difficulty = self.diff;
        ctx.settings.save();
        // Right on ENTER the preview goes under water and stays there through loading
        // and the READY card, until SPACE starts the song.
        ctx.audio.set_lowpass(420.0, 0.35);
        ctx.audio.set_music_gain(0.8, 0.35);
        if let Some(s) = ctx.cached(&e.id) {
            return self.launch(ctx, &e, d, s);
        }
        self.loading = Some((load_async(&e), e, self.diff));
        ctx.play(Sfx::Start);
        None
    }

    fn launch(&mut self, ctx: &mut Ctx, e: &SongEntry, d: Difficulty, s: Arc<LoadedSong>) -> Option<Box<dyn Scene>> {
        let chart = e.load_chart(d)?;
        ctx.play(Sfx::Start);
        Some(Box::new(Game::new(
            ctx,
            // Dev console `bot on`: the human-like bot plays; saved + uploaded like a normal run.
            Launch { entry: e.clone(), diff: d, chart, song: s, mods: Mods { bot: ctx.dev.bot || self.mods.bot, ..self.mods }, start_at: 0.0, return_to: None, tutorial: false },
        )))
    }

    /// Song list column (x, width) and the leaderboard panel next to it.
    fn geom(ctx: &Ctx) -> (f32, f32, Rect) {
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let lx = vw * 0.44;
        let region = vw - lx - 90.0;
        let bw = (region * 0.4).clamp(340.0, 440.0);
        let lw = region - bw - 40.0;
        (lx, lw, Rect::new(lx + lw + 40.0, 150.0, bw, vh - 150.0 - 262.0))
    }

    fn board_rect(&self, ctx: &Ctx) -> Rect {
        Self::geom(ctx).2
    }

    /// Cover art: local covers, or the catalog image for maps that aren't downloaded yet.
    fn cover_of(&self, ctx: &mut Ctx, e: &SongEntry) -> Option<Texture2D> {
        if is_stand_in(e) {
            let url = self.remote.get(&e.id).and_then(|r| r.cover_url.clone())?;
            ctx.online.images.get(&url)
        } else {
            ctx.cover(e)
        }
    }

    /// PLAYER MAPS: search box, sort chip, listing status.
    fn draw_player_controls(&mut self, ctx: &mut Ctx, lx: f32, lw: f32) {
        let acc = ctx.stage.accent;
        let fw = (lw - 240.0).clamp(200.0, 380.0);
        let r = Rect::new(lx, 116.0, fw, 42.0);
        ctx.ui.text_field_ex(&ctx.gfx, "pm_search", r, "", &mut self.q_edit, &FieldOpts { max_chars: 60, placeholder: "SEARCH MAPS…", ..FieldOpts::default() });
        let sort = PLAYER_SORTS[ctx.online.player.sort % PLAYER_SORTS.len()].1;
        if ctx.ui.chip(&ctx.gfx, "pm_sort", Rect::new(r.x + fw + 14.0, 116.0, 180.0, 42.0), &format!("SORT: {sort}"), false, acc) {
            self.sort_clicked = true;
        }
        let p = &ctx.online.player;
        let status = if p.loading() { "LOADING…".to_string() } else if p.loaded { format!("{} MAPS", p.songs.len()) } else { String::new() };
        draw::text_t(&ctx.gfx, F::UiBold, &status, r.x + fw + 210.0, 137.0, 13.0, 0.24, TEXT_DIM, Align::Left);
    }

    /// Leaderboard panel: GLOBAL / FRIENDS, top 10, and the player's own rank.
    fn draw_board(&mut self, ctx: &mut Ctx, r: Rect) {
        use crate::online::Status;
        let acc = ctx.stage.accent;
        let k = ease_out_cubic(clamp01(self.intro * 1.5));
        draw::chamfer(r, 16.0, alpha(hex(0x0d0a1e), 0.84 * k));
        draw::chamfer_line(r, 16.0, 1.2, alpha(mix(LINE, acc, 0.4), k));
        // Scope tabs.
        let tw = (r.w - 40.0) / 2.0;
        for (i, label) in ["GLOBAL", "FRIENDS"].iter().enumerate() {
            let tr = Rect::new(r.x + 20.0 + i as f32 * tw, r.y + 16.0, tw - 8.0, 36.0);
            let on = (i == 1) == self.board_friends;
            let over = tr.contains(ctx.ui.mouse);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.board_tab_clicked = Some(i == 1);
            }
            let g = &ctx.gfx;
            if on {
                draw::skew(tr, 10.0, acc);
            } else {
                draw::skew_line(tr, 10.0, 1.2, alpha(mix(LINE, acc, if over { 0.8 } else { 0.3 }), 1.0));
            }
            draw::text_t(g, F::HeroB, label, tr.x + tr.w / 2.0 + 4.0, tr.y + tr.h / 2.0, 17.0, 0.04, if on { WHITE } else { TEXT_DIM }, Align::Center);
        }
        let Some(cur) = self.current(ctx).cloned() else { return };
        let dname = Difficulty::from_index(self.diff).name();
        draw::text_t(&ctx.gfx, F::UiBold, &format!("LEADERBOARD  ·  {dname}"), r.x + 22.0, r.y + 74.0, 13.0, 0.3, TEXT_DIM, Align::Left);
        let body_y = r.y + 94.0;
        let me_h = 46.0;
        let msg = |ctx: &Ctx, m: &str| {
            let t = draw::fit(&ctx.gfx, F::UiBold, m, 15.0, 0.12, r.w - 44.0);
            draw::text_t(&ctx.gfx, F::UiBold, &t, r.x + 22.0, body_y + 30.0, 15.0, 0.12, TEXT_DIM, Align::Left);
        };
        if !self.online_song(ctx, &cur) {
            return msg(ctx, "LOCAL SONG  ·  NO LEADERBOARD");
        }
        match ctx.account.status {
            Status::Online => {}
            Status::Offline => return msg(ctx, "OFFLINE  ·  LEADERBOARDS NEED TOKIGAME.COM"),
            _ => return msg(ctx, "LOG IN TO SEE LEADERBOARDS"),
        }
        let Some(key) = self.board_key.clone() else { return };
        let (data, refreshing) = match ctx.online.board_cached(&key) {
            Some(slot) => (slot.data.clone(), slot.loading()),
            None => (None, true),
        };
        let board = match data {
            None => {
                let dots = ".".repeat(1 + (ctx.time * 3.0) as usize % 3);
                return msg(ctx, &format!("LOADING{dots}"));
            }
            Some(Err(e)) => return msg(ctx, &e.message().to_uppercase()),
            Some(Ok(b)) => b,
        };
        if refreshing {
            draw::diamond(vec2(r.x + r.w - 26.0, r.y + 74.0), 3.0 + 2.0 * (ctx.time * 6.0).sin().abs(), acc);
        }
        if board.entries.is_empty() {
            msg(ctx, if self.board_friends { "NO FRIEND SCORES YET" } else { "NO SCORES YET  ·  BE THE FIRST" });
        }
        let me = ctx.account.user.as_ref().map(|u| u.username.clone()).unwrap_or_default();
        let rows = ((r.h - 94.0 - me_h - 16.0) / 40.0).floor().clamp(0.0, 10.0) as usize;
        let row_h = 40.0;
        let shown: Vec<_> = board.entries.iter().take(rows).cloned().collect();
        let avatars: Vec<Option<Texture2D>> = shown.iter().map(|e| e.user.image.as_deref().and_then(|u| ctx.online.images.get(u))).collect();
        let g = &ctx.gfx;
        for (i, e) in shown.iter().enumerate() {
            let y = body_y + i as f32 * row_h + row_h / 2.0;
            let mine = !me.is_empty() && e.user.username == me;
            if mine {
                draw_rectangle(r.x + 10.0, y - row_h / 2.0 + 3.0, r.w - 20.0, row_h - 6.0, alpha(acc, 0.22));
            }
            let rc = match e.rank {
                1 => AMBER,
                2 => hex(0xd8dcf0),
                3 => hex(0xe0a070),
                _ => TEXT_DIM,
            };
            draw::text_t(g, F::Mono, &format!("{}", e.rank), r.x + 40.0, y, 16.0, 0.0, rc, Align::Right);
            let ax = r.x + 52.0;
            match &avatars[i] {
                Some(t) => draw_texture_ex(t, ax, y - 13.0, WHITE, DrawTextureParams { dest_size: Some(vec2(26.0, 26.0)), ..Default::default() }),
                None => {
                    draw::chamfer(Rect::new(ax, y - 13.0, 26.0, 26.0), 5.0, alpha(mix(BG2, acc, 0.3), 1.0));
                    let init: String = e.user.username.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    draw::text_t(g, F::UiBold, &init, ax + 13.0, y, 13.0, 0.0, TEXT, Align::Center);
                }
            }
            let name = draw::fit(g, F::UiSemi, &e.user.username, 16.0, 0.0, r.w - 250.0);
            draw::text_t(g, F::UiSemi, &name, ax + 36.0, y, 16.0, 0.0, if mine { WHITE } else { TEXT }, Align::Left);
            draw::text_t(g, F::Mono, &thousands(e.score), r.x + r.w - 62.0, y, 16.0, 0.0, WHITE, Align::Right);
            let gc = super::grade_color(&e.grade);
            draw::text_t(g, F::HeroB, &e.grade, r.x + r.w - 36.0, y, 16.0, 0.0, gc, Align::Center);
            if e.full_combo {
                draw::diamond(vec2(r.x + r.w - 18.0, y), 3.5, MINT);
            }
        }
        // You.
        let yr = Rect::new(r.x + 12.0, r.y + r.h - me_h - 10.0, r.w - 24.0, me_h);
        draw::chamfer(yr, 8.0, alpha(mix(BG1, acc, 0.18), 0.95));
        draw::text_t(g, F::UiBold, "YOU", yr.x + 14.0, yr.y + yr.h / 2.0, 14.0, 0.3, acc, Align::Left);
        let line = match &board.me {
            Some(m) => format!("#{}   ·   {}", thousands(m.rank), thousands(m.score)),
            None => "NOT RANKED YET".to_string(),
        };
        draw::text_t(g, F::Mono, &line, yr.x + yr.w - 14.0, yr.y + yr.h / 2.0, 16.0, 0.0, TEXT, Align::Right);
        if board.total > 0 {
            draw::text_t(g, F::Ui, &format!("{} players", thousands(board.total)), r.x + r.w - 22.0, r.y + 74.0, 13.0, 0.04, TEXT_FAINT, Align::Right);
        }
    }

    fn set_sort(&mut self, ctx: &mut Ctx, sort: usize) {
        self.sort = sort;
        if sort == PLAYER_TAB {
            ctx.online.browse_players(ctx.account.token(), false);
        }
        self.rebuild(ctx);
        ctx.play(Sfx::UiToggle);
    }
}

impl Scene for Select {
    fn name(&self) -> &'static str {
        "select"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        self.intro = (self.intro + ctx.dt * 1.6).min(1.0);
        if ctx.lib.revision != self.lib_rev || (self.sort == PLAYER_TAB && ctx.online.player.rev != self.player_rev) {
            self.rebuild(ctx);
        }
        let typing = ctx.ui.typing();
        if let Some(c) = self.update_click.take() {
            super::update_banner_click(ctx, c);
        }
        super::finish_update(ctx);
        if ctx.quit {
            return None;
        }
        // Session came online while we're here (or after a re-login): fetch bests + catalog now.
        if !self.asked_online && ctx.account.status == crate::online::Status::Online {
            self.asked_online = true;
            ctx.online.refresh_catalog(ctx.account.token());
            if self.sort == PLAYER_TAB {
                ctx.online.browse_players(ctx.account.token(), true);
            }
        }
        // Loading a song to play.
        if let Some((h, e, diff)) = &mut self.loading {
            let (e, diff) = (e.clone(), *diff);
            if let Some(res) = h.poll().cloned() {
                self.loading = None;
                match res {
                    Ok(s) => {
                        ctx.put_cache(s.clone());
                        return self.launch(ctx, &e, Difficulty::from_index(diff), s);
                    }
                    Err(e) => {
                        eprintln!("load failed: {e}");
                        ctx.play(Sfx::UiError);
                    }
                }
            }
            return None;
        }
        if std::mem::take(&mut self.back_clicked) {
            return Some(Box::new(super::title::Title::with_selection(ctx, 0)));
        }
        // Tabs, PLAYER MAPS search + sort.
        if let Some(t) = self.tab_clicked.take() {
            if t != self.sort {
                self.set_sort(ctx, t);
            }
        }
        if self.sort == PLAYER_TAB {
            if std::mem::take(&mut self.sort_clicked) {
                ctx.online.player.sort = (ctx.online.player.sort + 1) % PLAYER_SORTS.len();
                ctx.online.browse_players(ctx.account.token(), false);
            }
            if self.q_edit != self.q_seen {
                self.q_seen = self.q_edit.clone();
                self.q_t = 0.0;
            } else {
                self.q_t += ctx.dt;
            }
            if self.q_t >= 0.3 && self.q_seen.trim() != ctx.online.player.q.trim() {
                ctx.online.player.q = self.q_seen.clone();
                ctx.online.browse_players(ctx.account.token(), false);
            }
        }
        let n = self.items.len();
        if n > 0 {
            let mut moved = false;
            // The list stops at both ends (no wrap-around).
            if !typing && (is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S)) && self.sel + 1 < n {
                self.sel += 1;
                moved = true;
            }
            if !typing && (is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W)) && self.sel > 0 {
                self.sel -= 1;
                moved = true;
            }
            // Trackpads fire lots of tiny wheel events: accumulate and rate-limit.
            let over_list = ctx.ui.mouse.x > ctx.gfx.vw * 0.42 && ctx.ui.mouse.x < self.board_rect(ctx).x;
            self.wheel_cool = (self.wheel_cool - ctx.dt).max(0.0);
            if over_list {
                self.wheel_acc += ctx.ui.wheel;
            }
            if self.wheel_acc.abs() >= 2.0 && self.wheel_cool <= 0.0 {
                let next = if self.wheel_acc > 0.0 { self.sel.saturating_sub(1) } else { (self.sel + 1).min(n - 1) };
                self.wheel_acc = 0.0;
                self.wheel_cool = 0.11;
                if next != self.sel {
                    self.sel = next;
                    moved = true;
                }
            }
            self.wheel_acc *= 0.9;
            if let Some(i) = self.row_clicked.take() {
                if i == self.sel {
                    self.next_clicked = true;
                } else {
                    self.sel = i;
                    moved = true;
                }
            }
            if moved {
                ctx.play(Sfx::UiScroll);
                self.sel_anim = 0.0;
                self.hover_preview = 0.0;
                // Colours follow the selection immediately; warm up the neighbours.
                if let Some(e) = self.current(ctx).cloned() {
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
        }
        let old_diff = self.diff;
        if let Some(d) = self.diff_clicked.take() {
            self.diff = d;
        }
        if !typing && (is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D)) {
            self.diff = (self.diff + 1).min(3);
        }
        if !typing && (is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A)) {
            self.diff = self.diff.saturating_sub(1);
        }
        if self.diff != old_diff {
            ctx.play(Sfx::UiToggle);
            if self.sort == 3 {
                self.rebuild(ctx);
            }
        }
        if !typing && (is_key_pressed(KeyCode::E) || is_key_pressed(KeyCode::Q)) {
            let n = SORTS.len();
            let next = if is_key_pressed(KeyCode::E) { (self.sort + 1) % n } else { (self.sort + n - 1) % n };
            self.set_sort(ctx, next);
        }
        // Leaderboard: GLOBAL / FRIENDS (Tab), fetched 300 ms after the selection settles.
        if let Some(f) = self.board_tab_clicked.take() {
            if f != self.board_friends {
                self.board_friends = f;
                ctx.play(Sfx::UiToggle);
            }
        }
        if !typing && is_key_pressed(KeyCode::Tab) {
            self.board_friends = !self.board_friends;
            ctx.play(Sfx::UiToggle);
        }
        let want = self.current(ctx).filter(|e| self.online_song(ctx, e)).map(|e| BoardKey {
            song: e.id.clone(),
            diff: diff_key(Difficulty::from_index(self.diff)).to_string(),
            friends: self.board_friends,
        });
        if want != self.board_key {
            self.board_key = want;
            self.board_t = 0.0;
        } else {
            self.board_t += ctx.dt;
        }
        if let Some(k) = self.board_key.clone() {
            if self.board_t >= 0.3 && ctx.account.status == crate::online::Status::Online {
                ctx.online.board(&k, ctx.time as f64, ctx.account.token());
            }
        }
        if let Some(m) = self.mod_clicked.take() {
            match m {
                0 => self.mods.no_fail = !self.mods.no_fail,
                1 => self.mods.auto = !self.mods.auto,
                _ => self.mods.mirror = !self.mods.mirror,
            }
        }
        // Preview after a short dwell; also revive music if it died.
        self.hover_preview += ctx.dt;
        if self.hover_preview > 1.0 {
            let cur = self.current(ctx).cloned().filter(|e| !is_stand_in(e));
            ctx.keep_music_alive(cur.as_ref());
        }
        self.sel_anim = (self.sel_anim + ctx.dt * 4.0).min(1.0);
        if self.hover_preview > 0.15 {
            if let Some(e) = self.current(ctx).cloned() {
                if is_stand_in(&e) {
                    ctx.stage.set_colors(e.accent(), e.accent2());
                } else {
                    ctx.preview(&e);
                }
            }
        }
        for i in 0..4 {
            self.diff_anim[i] = damp(self.diff_anim[i], if i == self.diff { 1.0 } else { 0.0 }, 14.0, ctx.dt);
        }
        if std::mem::take(&mut self.next_clicked) || (!typing && is_key_pressed(KeyCode::Space)) {
            return self.start(ctx);
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let beat = ctx.beat();
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;

        // Smooth list scroll.
        self.scroll = damp(self.scroll, self.sel as f32, 12.0, ctx.dt);

        let cur = self.current(ctx).cloned();
        let cover = cur.as_ref().and_then(|e| self.cover_of(ctx, e));

        // ---------------------------------------------------- left: cover
        let cx = vw * 0.21 + 20.0;
        let cy = 400.0;
        let cs = 420.0;
        let pop = ease_out_back(self.sel_anim);
        {
            let g = &ctx.gfx;
            // Frame brackets with side equalizer bars.
            let fr = Rect::new(cx - cs / 2.0 - 46.0, cy - cs / 2.0 - 46.0, cs + 92.0, cs + 92.0);
            draw::chamfer_line(fr, 34.0, 5.0, alpha(acc, 0.9));
            draw::chamfer_line(Rect::new(fr.x - 12.0, fr.y - 12.0, fr.w + 24.0, fr.h + 24.0), 40.0, 1.5, alpha(acc, 0.35));
            for side in [-1.0f32, 1.0] {
                for k in 0..5 {
                    let v = ctx.music.spectrum[2 + k * 3];
                    let hgt = 40.0 + v * 150.0 + k as f32 * 6.0;
                    let x = cx + side * (cs / 2.0 + 74.0 + k as f32 * 16.0);
                    draw_rectangle(x - 3.0, cy + 60.0 - hgt, 6.0, hgt, alpha(brighten(acc, 0.3), 0.5 + 0.5 * v));
                }
            }
            g.additive(true);
            draw::glow_ellipse_raw(g, vec2(cx, cy), cs * 0.9, cs * 0.9, alpha(acc, 0.18 + 0.12 * beat.pulse));
            g.additive(false);
            if let Some(tex) = &cover {
                let s = cs * (0.92 + 0.08 * pop);
                // Stacked tilted copies behind.
                for (rot, off, tint) in [(-0.09f32, vec2(-22.0, 14.0), 0.35f32), (0.06, vec2(18.0, 10.0), 0.55)] {
                    let r = Rect::new(cx - s / 2.0 + off.x, cy - s / 2.0 + off.y, s, s);
                    draw_texture_ex(
                        tex,
                        r.x,
                        r.y,
                        Color::new(tint, tint, tint * 1.1, 0.9),
                        DrawTextureParams { dest_size: Some(vec2(s, s)), rotation: rot, ..Default::default() },
                    );
                }
                draw_rectangle(cx - s / 2.0 - 5.0, cy - s / 2.0 - 5.0, s + 10.0, s + 10.0, WHITE);
                draw_texture_ex(tex, cx - s / 2.0, cy - s / 2.0, WHITE, DrawTextureParams { dest_size: Some(vec2(s, s)), ..Default::default() });
            } else {
                draw::chamfer(Rect::new(cx - cs / 2.0, cy - cs / 2.0, cs, cs), 20.0, alpha(BG2, 0.9));
                draw::text_t(g, F::UiBold, "LOADING ART", cx, cy, 18.0, 0.3, TEXT_DIM, Align::Center);
            }
        }

        // Title block.
        if let Some(e) = &cur {
            let g = &ctx.gfx;
            let title = draw::fit(g, F::Hero, &e.meta.title.to_uppercase(), 58.0, 0.0, cs + 120.0);
            draw::text_fancy(g, F::Hero, &title, cx, cy + cs / 2.0 + 92.0, 58.0, 0.0, WHITE, brighten(acc, 0.5), scale_rgb(acc, 0.35), 0.0, Align::Center);
            let artist = draw::fit(g, F::UiBold, &e.meta.artist.to_uppercase(), 22.0, 0.16, cs + 120.0);
            draw::text_t(g, F::UiBold, &artist, cx, cy + cs / 2.0 + 140.0, 22.0, 0.16, TEXT, Align::Center);
            let mut info = format!("{:.0} BPM   ·   {}", e.meta.bpm, fmt_time(e.meta.duration));
            if let Some(r) = self.remote.get(&e.id) {
                if let Some(c) = &r.charter {
                    info += &format!("   ·   MAP BY {}", c.username.to_uppercase());
                }
                info += &format!("   ·   {} PLAYS", thousands(r.plays));
            }
            draw::text_t(g, F::UiSemi, &info, cx, cy + cs / 2.0 + 172.0, 17.0, 0.2, TEXT_DIM, Align::Center);
            if let Some(d) = ctx.lib.player_dl.get(&e.id) {
                let line = match &d.error {
                    Some(err) => format!("DOWNLOAD FAILED: {}", err.to_uppercase()),
                    None => format!("DOWNLOADING  {:.0}%", d.fraction() * 100.0),
                };
                let line = draw::fit(g, F::UiBold, &line, 15.0, 0.2, cs + 160.0);
                draw::text_t(g, F::UiBold, &line, cx, cy + cs / 2.0 + 196.0, 15.0, 0.2, if d.error.is_some() { CORAL } else { acc }, Align::Center);
            }
        }

        // ---------------------------------------------------- difficulty tiles
        {
            let g = &ctx.gfx;
            let tw = 132.0;
            let th = 100.0;
            let gap = 12.0;
            let total = tw * 4.0 + gap * 3.0;
            let x0 = cx - total / 2.0;
            let y0 = cy + cs / 2.0 + 214.0;
            for i in 0..4 {
                let d = Difficulty::from_index(i);
                let a = self.diff_anim[i];
                let info = cur.as_ref().and_then(|e| e.charts[i]);
                let col = d.color();
                let r0 = Rect::new(x0 + i as f32 * (tw + gap), y0 - a * 10.0, tw, th);
                let over = r0.contains(ctx.ui.mouse);
                if over && ctx.ui.pressed && !ctx.ui.consumed && info.is_some() {
                    self.diff_clicked = Some(i);
                    ctx.ui.consumed = true;
                }
                let hov = if over { 1.0 } else { 0.0 };
                if a > 0.02 {
                    g.additive(true);
                    draw::glow_ellipse_raw(g, r0.center(), tw * 0.9, th * 0.8, alpha(col, 0.35 * a));
                    g.additive(false);
                }
                let base = mix(alpha(hex(0x0d0a1e), 0.88), col, a);
                draw::chamfer(r0, 14.0, base);
                draw::chamfer_line(r0, 14.0, 1.5, alpha(mix(col, WHITE, 0.3 * hov), 0.35 + 0.65 * a.max(hov)));
                draw_rectangle(r0.x + 14.0, r0.y, r0.w - 14.0, 4.0, alpha(col, 1.0 - a * 0.6));
                let fg = mix(col, BG0, a);
                let name_col = if info.is_some() { mix(mix(col, WHITE, 0.15), BG0, a) } else { alpha(TEXT_FAINT, 1.0) };
                draw::text_t(g, F::Hero, d.name(), r0.x + tw / 2.0 + 4.0, r0.y + th / 2.0 + 2.0, 24.0 + 4.0 * a, 0.02, name_col, Align::Center);
                let _ = fg;
                if a > 0.5 {
                    draw::sparkle(vec2(r0.x + r0.w - 10.0, r0.y + 6.0), 10.0 + beat.pulse * 4.0, ctx.time, WHITE);
                }
            }
            // Arrows hint at keyboard control.
            let ay = y0 + th / 2.0;
            for (side, glyph) in [(-1.0f32, "◀"), (1.0, "▶")] {
                let _ = glyph;
                let x = cx + side * (total / 2.0 + 26.0);
                draw::poly(&[vec2(x + side * 9.0, ay), vec2(x - side * 7.0, ay - 11.0), vec2(x - side * 7.0, ay + 11.0)], alpha(TEXT_DIM, 0.8));
            }
        }

        // ---------------------------------------------------- right: list
        let (lx, lw, board_r) = Self::geom(ctx);
        // Tabs (shrink to fit narrow windows).
        {
            let g = &ctx.gfx;
            let full = board_r.x + board_r.w - lx;
            let natural: f32 = SORTS.iter().map(|t| draw::measure(g, F::Hero, t, 28.0, 0.02) + 44.0 + 8.0).sum();
            let k = (full / natural).min(1.0);
            let mut x = lx;
            let y = 70.0;
            for (i, t) in SORTS.iter().enumerate() {
                let w = (draw::measure(g, F::Hero, t, 28.0, 0.02) + 44.0) * k;
                let r = Rect::new(x, y - 26.0, w, 52.0);
                if r.contains(ctx.ui.mouse) && ctx.ui.pressed && !ctx.ui.consumed && self.loading.is_none() {
                    ctx.ui.consumed = true;
                    self.tab_clicked = Some(i);
                }
                let col = if i == PLAYER_TAB { mix(acc, AMBER, 0.6) } else { acc };
                if i == self.sort {
                    draw::skew(r, 12.0, col);
                    draw::text_t(g, F::Hero, t, r.x + w / 2.0 + 6.0, y, 28.0 * k, 0.02, WHITE, Align::Center);
                } else {
                    let hov = if r.contains(ctx.ui.mouse) { 0.9 } else { 0.65 };
                    draw::text_t(g, F::Hero, t, r.x + w / 2.0 + 6.0, y, 26.0 * k, 0.02, alpha(brighten(col, 0.3), hov), Align::Center);
                }
                x += w + 8.0 * k;
            }
            draw_rectangle(lx, y + 30.0, full, 3.0, alpha(acc, 0.6));
        }
        if self.sort == PLAYER_TAB {
            self.draw_player_controls(ctx, lx, lw);
        }

        let row_h = 100.0;
        let list_cy = 470.0;
        let n = self.items.len();
        let mut thumbs = Vec::new();
        for (pos, e) in self.items.iter().enumerate() {
            let rel = pos as f32 - self.scroll;
            if rel.abs() > 2.75 {
                continue;
            }
            thumbs.push((pos, rel, e.clone()));
        }
        let thumb_tex: Vec<Option<Texture2D>> = thumbs.iter().map(|(_, _, e)| self.cover_of(ctx, e)).collect();
        {
            let g = &ctx.gfx;
            for (k, (pos, rel, e)) in thumbs.iter().enumerate() {
                let selected = *pos == self.sel;
                let gap = if rel.abs() < 1.0 { rel * 1.25 } else { rel.signum() * (1.25 + (rel.abs() - 1.0)) };
                let y = list_cy + gap * row_h;
                let fade = clamp01(1.0 - (rel.abs() - 1.9) / 0.85) * ease_out_cubic(clamp01(self.intro * 2.0 - k as f32 * 0.05));
                let x = lx + rel.abs() * 10.0;
                let r = Rect::new(x, y - row_h * 0.42, lw - rel.abs() * 10.0, row_h * 0.84);
                if r.contains(ctx.ui.mouse) && ctx.ui.pressed && !ctx.ui.consumed && self.loading.is_none() {
                    self.row_clicked = Some(*pos);
                    ctx.ui.consumed = true;
                }
                let ts = if selected { 108.0 } else { 80.0 };
                if selected {
                    let a = e.accent();
                    let br = Rect::new(r.x + 40.0, y - 50.0, r.w - 40.0, 100.0);
                    draw::skew_grad(br, 0.0, alpha(a, 0.95), alpha(a, 0.0));
                    draw::hatch(Rect::new(br.x, br.y, br.w * 0.7, br.h), 9.0, 1.0, alpha(WHITE, 0.07));
                    draw_rectangle(br.x, br.y + br.h - 3.0, br.w * 0.8, 3.0, alpha(WHITE, 0.6));
                } else {
                    draw::skew_grad(Rect::new(r.x + 40.0, y - 36.0, r.w * 0.55, 72.0), 0.0, alpha(WHITE, 0.07 * fade), alpha(WHITE, 0.0));
                }
                // Thumbnail.
                let tx = r.x;
                if let Some(t) = &thumb_tex[k] {
                    if selected {
                        draw_rectangle(tx - 10.0, y - ts / 2.0 - 8.0, ts + 6.0, ts + 6.0, alpha(WHITE, 0.4));
                    }
                    draw_rectangle(tx - 3.0, y - ts / 2.0 - 3.0, ts + 6.0, ts + 6.0, alpha(WHITE, 0.9 * fade));
                    draw_texture_ex(
                        t,
                        tx,
                        y - ts / 2.0,
                        alpha(WHITE, fade),
                        DrawTextureParams { dest_size: Some(vec2(ts, ts)), rotation: if selected { -0.05 } else { 0.0 }, ..Default::default() },
                    );
                } else {
                    draw_rectangle(tx, y - ts / 2.0, ts, ts, alpha(BG2, fade));
                }
                let text_x = tx + ts + 28.0;
                let title = e.meta.title.to_uppercase();
                if selected {
                    let t = draw::fit(g, F::Hero, &title, 42.0, 0.0, r.w - ts - 120.0);
                    draw::text_t(g, F::Hero, &t, text_x, y - 12.0, 42.0, 0.0, WHITE, Align::Left);
                    draw::text_t(g, F::UiBold, &e.meta.artist.to_uppercase(), text_x + 2.0, y + 28.0, 18.0, 0.14, alpha(WHITE, 0.92), Align::Left);
                } else {
                    let t = draw::fit(g, F::UiBold, &title, 32.0, 0.06, r.w - ts - 120.0);
                    draw::text_t(g, F::UiBold, &t, text_x, y, 32.0, 0.06, alpha(mix(TEXT_DIM, TEXT, 0.4), fade), Align::Left);
                }
                // Difficulty dots.
                for d in 0..4 {
                    if let Some(c) = e.charts[d] {
                        let _ = c;
                        let p = vec2(r.x + r.w - 110.0 + d as f32 * 24.0, y + if selected { 30.0 } else { 0.0 });
                        draw::diamond(p, if d == self.diff { 8.0 } else { 5.0 }, alpha(Difficulty::from_index(d).color(), fade * if d == self.diff { 1.0 } else { 0.5 }));
                    }
                }
            }
            // Scrollbar.
            let sx = lx + lw + 16.0;
            draw_line(sx, 150.0, sx, vh - 170.0, 1.5, alpha(acc, 0.5));
            draw::diamond_line(vec2(sx, 136.0), 10.0, 2.0, acc);
            draw::diamond_line(vec2(sx, vh - 156.0), 10.0, 2.0, acc);
            if n > 1 {
                let k = self.scroll / (n - 1) as f32;
                let y = lerp(170.0, vh - 190.0, k);
                draw_rectangle(sx - 3.0, y - 24.0, 6.0, 48.0, acc);
            }
            if n == 0 && self.sort == PLAYER_TAB {
                let p = &ctx.online.player;
                let (head, sub) = if p.loading() {
                    ("LOADING MAPS…", String::new())
                } else if let Some(e) = &p.error {
                    ("CAN'T LOAD PLAYER MAPS", e.message())
                } else if !p.q.trim().is_empty() {
                    ("NO MAPS MATCH", "Try another search.".to_string())
                } else if ctx.account.status != crate::online::Status::Online {
                    ("PLAYER MAPS ARE ONLINE", "Connect to tokigame.com to browse them.".to_string())
                } else {
                    ("NO PLAYER MAPS YET", "Publish yours from the SONG BUILDER.".to_string())
                };
                draw::text_t(g, F::Hero, head, lx + 40.0, 400.0, 44.0, 0.0, TEXT, Align::Left);
                draw::text_t(g, F::UiSemi, &sub, lx + 42.0, 450.0, 20.0, 0.02, TEXT_DIM, Align::Left);
            } else if n == 0 {
                draw::text_t(g, F::Hero, "NO SONGS YET", lx + 40.0, 400.0, 48.0, 0.0, TEXT, Align::Left);
                draw::text_t(g, F::UiSemi, "Drop mp3 / ogg / wav files into the songs folder", lx + 42.0, 450.0, 20.0, 0.02, TEXT_DIM, Align::Left);
                draw::text_t(g, F::UiSemi, "or import them in the SONG BUILDER.", lx + 42.0, 478.0, 20.0, 0.02, TEXT_DIM, Align::Left);
            }
        }

        // ---------------------------------------------------- best score card + mods
        if let Some(e) = &cur {
            let key = e.charts[self.diff].map(|c| Scores::key(&e.id, self.diff, c.fingerprint));
            let mut best = key.and_then(|k| ctx.scores.get(&k).cloned());
            // Online best (any device) when it beats the local one.
            let mut online_best = false;
            if let Some(ob) = ctx.online.best(&e.id, diff_key(Difficulty::from_index(self.diff))) {
                if best.as_ref().map(|b| ob.score > b.score).unwrap_or(true) && ob.score > 0 {
                    online_best = true;
                    best = Some(crate::settings::ScoreRecord {
                        score: ob.score,
                        accuracy: (ob.accuracy / 100.0) as f32,
                        max_combo: ob.max_combo as u32,
                        grade: ob.grade.clone(),
                        full_combo: ob.full_combo,
                        ..Default::default()
                    });
                }
            }
            let g = &ctx.gfx;
            let r = Rect::new(lx + 40.0, vh - 226.0, 520.0, 96.0);
            draw::poly(&[vec2(r.x, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w - 26.0, r.y + r.h), vec2(r.x, r.y + r.h)], alpha(hex(0xeeeaf6), 0.94));
            let dark = hex(0x2c2742);
            draw::text_t(g, F::Hero, "BEST", r.x + 24.0, r.y + 30.0, 26.0, 0.0, scale_rgb(acc, 0.6), Align::Left);
            if online_best {
                draw::text_t(g, F::UiBold, "ONLINE", r.x + 96.0, r.y + 30.0, 12.0, 0.24, scale_rgb(acc, 0.6), Align::Left);
            }
            match best {
                Some(b) => {
                    draw::text_t(g, F::Hero, &format!("{}", b.score), r.x + 24.0, r.y + 66.0, 34.0, 0.0, dark, Align::Left);
                    draw::text_t(g, F::UiBold, &format!("{:.2}%   x{}", b.accuracy * 100.0, b.max_combo), r.x + 230.0, r.y + 66.0, 18.0, 0.06, dark, Align::Left);
                    let gc = super::grade_color(&b.grade);
                    draw::text_fancy(g, F::Hero, &b.grade, r.x + r.w - 80.0, r.y + 48.0, 64.0, 0.0, WHITE, gc, scale_rgb(gc, 0.4), 0.0, Align::Center);
                    if b.full_combo {
                        draw::text_t(g, F::UiBold, "FULL COMBO", r.x + 230.0, r.y + 30.0, 14.0, 0.2, scale_rgb(acc, 0.7), Align::Left);
                    }
                }
                None => {
                    draw::text_t(g, F::UiBold, "NO PLAYS YET", r.x + 24.0, r.y + 66.0, 20.0, 0.16, alpha(dark, 0.6), Align::Left);
                }
            }
            if let Some(c) = &e.authors[self.diff] {
                draw::text_t(g, F::UiSemi, &format!("CHART BY {}", c.to_uppercase()), r.x + r.w + 24.0, r.y + 30.0, 14.0, 0.2, TEXT_DIM, Align::Left);
            }
            // Mods.
            let names = [("NO FAIL", self.mods.no_fail), ("AUTO", self.mods.auto), ("MIRROR", self.mods.mirror)];
            for (i, (name, on)) in names.iter().enumerate() {
                let mr = Rect::new(r.x + r.w + 24.0 + i as f32 * 120.0, r.y + 50.0, 110.0, 40.0);
                let over = mr.contains(ctx.ui.mouse);
                if over && ctx.ui.pressed && !ctx.ui.consumed {
                    self.mod_clicked = Some(i);
                    ctx.ui.consumed = true;
                    ctx.ui.sounds.push(Sfx::UiToggle);
                }
                draw::chamfer(mr, 8.0, if *on { acc } else { alpha(BG1, 0.8) });
                draw::chamfer_line(mr, 8.0, 1.5, if *on { WHITE } else { alpha(mix(LINE, acc, if over { 1.0 } else { 0.0 }), 1.0) });
                draw::text_t(g, F::UiBold, name, mr.x + mr.w / 2.0, mr.y + mr.h / 2.0, 15.0, 0.14, if *on { WHITE } else { TEXT_DIM }, Align::Center);
            }
        }

        // ---------------------------------------------------- chrome
        if ui::esc_back(&mut ctx.ui, &ctx.gfx, "BACK") && self.loading.is_none() {
            self.back_clicked = true;
        }
        {
            let g = &ctx.gfx;
            hint_bar(g, vw - 290.0, vh - 56.0, &[("TAB", "BOARD"), ("Q E", "TABS"), ("↑ ↓", "SONG"), ("← →", "LEVEL")]);
        }
        let play_label = match &cur {
            Some(e) if is_stand_in(e) => match ctx.lib.player_dl.get(&e.id) {
                Some(d) if d.active() => format!("{:.0}%", d.fraction() * 100.0),
                Some(d) if d.error.is_some() => "RETRY".to_string(),
                _ => "GET MAP".to_string(),
            },
            _ => "PLAY".to_string(),
        };
        if ui::next_button(&mut ctx.ui, &ctx.gfx, &play_label, acc) && self.loading.is_none() {
            self.next_clicked = true;
        }
        self.draw_board(ctx, board_r);
        if self.loading.is_none() {
            if let Some(c) = super::update_banner(ctx, vec2(170.0, 14.0), (ctx.gfx.vw * 0.44 - 200.0).clamp(560.0, 680.0)) {
                self.update_click = Some(c);
            }
        }
        super::import_status(ctx);

        if let Some((h, _, _)) = &self.loading {
            let g = &ctx.gfx;
            draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.6));
            let p = h.progress();
            draw::text_fancy(g, F::Hero, "GET READY", vw / 2.0, vh / 2.0 - 20.0, 72.0, 0.0, WHITE, brighten(acc, 0.4), scale_rgb(acc, 0.3), 0.0, Align::Center);
            let bar = Rect::new(vw / 2.0 - 220.0, vh / 2.0 + 40.0, 440.0, 8.0);
            draw::skew(bar, 6.0, alpha(WHITE, 0.15));
            draw::skew(Rect::new(bar.x, bar.y, bar.w * p, bar.h), 6.0, acc);
            draw::text_t(g, F::UiBold, "LOADING TRACK", vw / 2.0, vh / 2.0 + 74.0, 16.0, 0.36, TEXT_DIM, Align::Center);
        }
    }
}
