//! Song Builder: import audio, then chart it on a scrolling timeline.

use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::sfx::Sfx;
use crate::song::{load_async, LoadHandle, SongEntry};
use crate::ui::theme::*;
use crate::ui::{self, hint_bar, FieldOpts};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

use crate::online::net::{poll, spawn, Job};
use crate::online::publish::{self, PublishError};
use crate::online::types::{thousands, RemoteSong};
use crate::online::{ApiError, Status};
use std::sync::atomic::{AtomicU64, Ordering};

// ====================================================================== hub

pub struct EditorHub {
    sel: usize,
    diff: usize,
    loading: Option<(LoadHandle, String, usize)>,
    open: bool,
    back: bool,
    import: bool,
    folder: bool,
    scroll: f32,
    msg: Option<(String, f32)>,
    video_pick: bool,
    video_clear: bool,
    online: PublishUi,
    /// Genre being typed for `tags_for` (saved to song.json on Enter / leaving the field / publish).
    genre: String,
    tags_for: String,
    /// The mood picker overlay and its keyboard cursor.
    moods_open: bool,
    mood_sel: usize,
    /// Esc / Enter already used this frame (closing the picker / leaving the genre field).
    key_eaten: bool,
    /// The step before an upload (music rights, credit, source).
    confirm: Option<PublishConfirm>,
}

/// tokigame.com reviews player maps: before anything is uploaded the player confirms they may
/// share the music, and sees the credit and source right there.
struct PublishConfirm {
    song: String,
    title: String,
    updating: bool,
    tick: bool,
    credit: String,
    source: String,
    /// Keyboard / controller focus: tick, credit, source, guidelines, terms, publish, cancel.
    sel: usize,
    t: f32,
    /// PUBLISH without the tick: the tick row flashes.
    nudge: f32,
    act: Option<ConfirmAct>,
}

#[derive(Clone, Copy, PartialEq)]
enum ConfirmAct {
    Tick,
    Field(usize),
    Link(&'static str),
    Publish,
    Cancel,
}

const CREDIT_FIELD: &str = "pub_credit";
const SOURCE_FIELD: &str = "pub_source";
const RIGHTS_TEXT: &str = "I'm allowed to share this music: it's my own track, its license allows it, or I have permission. It's credited, and it's not AI-generated.";
/// Focus rows: [tick] [credit] [source] [guidelines, terms] [publish, cancel].
const CONFIRM_ROWS: [&[usize]; 5] = [&[0], &[1], &[2], &[3, 4], &[5, 6]];

fn confirm_act(sel: usize) -> ConfirmAct {
    match sel {
        0 => ConfirmAct::Tick,
        1 => ConfirmAct::Field(0),
        2 => ConfirmAct::Field(1),
        3 => ConfirmAct::Link("/guidelines"),
        4 => ConfirmAct::Link("/terms"),
        5 => ConfirmAct::Publish,
        _ => ConfirmAct::Cancel,
    }
}

/// Greedy word wrap to `max_w`.
fn wrap(g: &Gfx, f: F, s: &str, size: f32, tracking: f32, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for w in s.split_whitespace() {
        let next = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
        if !cur.is_empty() && draw::measure(g, f, &next, size, tracking) > max_w {
            lines.push(std::mem::replace(&mut cur, w.to_string()));
        } else {
            cur = next;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

const GENRE_FIELD: &str = "hub_genre";

/// Song Builder → tokigame.com: publish / update / unpublish, and the MY MAPS list.
#[derive(Default)]
struct PublishUi {
    job: Option<Job<Result<RemoteSong, PublishError>>>,
    job_dir: Option<std::path::PathBuf>,
    updating: bool,
    sent: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    unpublish_job: Option<Job<Result<String, ApiError>>>,
    /// Seconds left to confirm UNPUBLISH / a delete in MY MAPS.
    confirm: f32,
    confirm_id: Option<String>,
    msg: Option<(String, Color, f32)>,
    maps_open: bool,
    maps: Option<Result<Vec<RemoteSong>, ApiError>>,
    maps_job: Option<Job<Result<Vec<RemoteSong>, ApiError>>>,
    del_job: Option<Job<Result<String, ApiError>>>,
    click_publish: bool,
    click_unpublish: bool,
    click_maps: bool,
    click_close: bool,
    click_delete: Option<String>,
    /// "Think this is wrong?" on a taken-down map: open the counter-notice page.
    click_wrong: Option<String>,
    /// MY MAPS row under the keyboard / controller.
    map_sel: usize,
    /// MY MAPS was loaded once in the background (for the review state of the selected song).
    maps_tried: bool,
    /// MY MAPS scroll: the first row shown, and how many fit last frame.
    maps_first: usize,
    maps_shown: usize,
}

/// Badge for a map's review state.
fn review_badge(status: &str) -> Option<(&'static str, Color)> {
    match status {
        "pending" => Some(("IN REVIEW", AMBER)),
        "rejected" => Some(("REJECTED", CORAL)),
        "hidden" => Some(("TAKEN DOWN", CORAL)),
        "suspended" => Some(("SUSPENDED", AMBER)),
        "public" => Some(("PUBLIC", MINT)),
        _ => None,
    }
}


impl EditorHub {
    pub fn new(ctx: &mut Ctx) -> EditorHub {
        let listed = Self::listed(ctx);
        let last = ctx.settings.last_song.as_ref().and_then(|id| ctx.lib.songs.iter().position(|s| &s.id == id)).filter(|i| listed.contains(i));
        let sel = last.or(listed.first().copied()).unwrap_or(usize::MAX);
        EditorHub {
            sel,
            diff: ctx.settings.last_difficulty.min(3),
            loading: None,
            open: false,
            back: false,
            import: false,
            folder: false,
            scroll: listed.iter().position(|i| *i == sel).unwrap_or(0) as f32,
            msg: None,
            video_pick: false,
            video_clear: false,
            online: PublishUi::default(),
            genre: String::new(),
            tags_for: String::new(),
            moods_open: false,
            mood_sel: 0,
            key_eaten: false,
            confirm: None,
        }
    }

    /// The songs the builder lists, as indices into the library. Level packages are sealed
    /// (their charts are made in the Toki Editor), so they don't show up here at all.
    fn listed(ctx: &Ctx) -> Vec<usize> {
        ctx.lib.songs.iter().enumerate().filter(|(_, e)| !e.protected()).map(|(i, _)| i).collect()
    }

    /// Studio songs take their tags from tokigame.com, and downloaded player maps from their
    /// author: only the player's own songs are tagged here.
    fn tags_locked(ctx: &Ctx, e: &SongEntry) -> bool {
        e.protected() || e.player || (ctx.online.studio_known(&e.id) == Some(true) && publish::saved_id(&e.dir).is_none())
    }

    /// Keep the genre box on the selected song; write a pending genre to its song.json.
    fn sync_tags(&mut self, ctx: &mut Ctx) {
        let cur = ctx.lib.songs.get(self.sel).map(|e| e.id.clone()).unwrap_or_default();
        if cur != self.tags_for {
            self.save_genre(ctx);
            self.tags_for = cur.clone();
            self.genre = ctx.lib.find(&cur).map(|e| e.meta.genre.clone()).unwrap_or_default();
        }
    }

    fn save_genre(&mut self, ctx: &mut Ctx) {
        let id = self.tags_for.clone();
        let g: String = self.genre.trim().chars().take(crate::song::GENRE_MAX).collect();
        if let Some(e) = ctx.lib.find_mut(&id) {
            if e.meta.genre != g {
                e.meta.genre = g;
                if e.save_meta().is_ok() {
                    ctx.lib.revision += 1;
                }
            }
        }
    }

    /// Toggle a mood on the selected song (max 5), saved right away.
    fn toggle_mood(&mut self, ctx: &mut Ctx, m: &str) {
        let Some(e) = ctx.lib.songs.get_mut(self.sel) else { return };
        if let Some(i) = e.meta.moods.iter().position(|x| x == m) {
            e.meta.moods.remove(i);
        } else if e.meta.moods.len() >= crate::song::MOODS_MAX {
            ctx.play(Sfx::UiError);
            self.say("5 MOODS MAX · TURN ONE OFF FIRST", AMBER);
            return;
        } else {
            e.meta.moods.push(m.to_string());
        }
        let ok = e.save_meta().is_ok();
        if ok {
            ctx.lib.revision += 1;
        }
        ctx.play(Sfx::UiToggle);
    }
}

impl Scene for EditorHub {
    /// The Song Builder sits on the editor's matte black, not the menu stage.
    fn draw_bg(&mut self, _ctx: &mut Ctx) {
        clear_background(crate::scenes::studio::BG);
    }

    fn name(&self) -> &'static str {
        "builder"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        // The editor is silent: no menu music and no previews while you pick a song; the song
        // is heard once you press Play in the Studio.
        if ctx.preview_active() {
            ctx.stop_preview(0.3);
        }
        if let Some((h, id, d)) = &mut self.loading {
            let (id, d) = (id.clone(), *d);
            if let Some(r) = h.poll().cloned() {
                self.loading = None;
                if let (Ok(s), Some(e)) = (r, ctx.lib.find(&id).cloned()) {
                    ctx.put_cache(s.clone());
                    ctx.stop_preview(0.3);
                    return Some(Box::new(super::studio::Studio::new(ctx, e, Difficulty::from_index(d), s)));
                }
            }
            return None;
        }
        self.sync_tags(ctx);
        self.key_eaten = false;
        if self.confirm.is_some() {
            self.key_eaten = true;
            self.confirm_keys(ctx);
            self.confirm_acts(ctx);
            self.update_online(ctx);
            return None;
        }
        if self.online.maps_open {
            self.key_eaten = true;
            self.maps_keys(ctx);
            self.update_online(ctx);
            return None;
        }
        let in_genre = ctx.ui.focus == ui::id(GENRE_FIELD);
        if in_genre && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Tab)) {
            self.save_genre(ctx);
            ctx.ui.focus = 0;
            self.key_eaten = true;
            return None;
        }
        if self.moods_open {
            self.key_eaten = true;
            let n = crate::song::MOODS.len();
            let cols = 5;
            if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::M) {
                self.moods_open = false;
                ctx.play(Sfx::UiBack);
            }
            if is_key_pressed(KeyCode::Right) {
                self.mood_sel = (self.mood_sel + 1).min(n - 1);
            }
            if is_key_pressed(KeyCode::Left) {
                self.mood_sel = self.mood_sel.saturating_sub(1);
            }
            if is_key_pressed(KeyCode::Down) {
                self.mood_sel = (self.mood_sel + cols).min(n - 1);
            }
            if is_key_pressed(KeyCode::Up) {
                self.mood_sel = self.mood_sel.saturating_sub(cols);
            }
            if is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Enter) {
                let m = crate::song::MOODS[self.mood_sel];
                self.toggle_mood(ctx, m);
            }
            return None;
        }
        let locked = ctx.lib.songs.get(self.sel).map(|e| Self::tags_locked(ctx, e)).unwrap_or(true);
        if !ctx.ui.typing() && !locked && is_key_pressed(KeyCode::M) {
            self.moods_open = true;
            ctx.play(Sfx::UiToggle);
            return None;
        }
        if !ctx.ui.typing() && !locked && is_key_pressed(KeyCode::G) {
            ctx.ui.focus = ui::id(GENRE_FIELD);
            ctx.ui.chars.clear();
            return None;
        }
        if self.online.click_publish {
            self.save_genre(ctx);
        }
        self.update_online(ctx);
        let listed = Self::listed(ctx);
        let n = listed.len();
        let typing = ctx.ui.typing();
        if n > 0 {
            // `sel` is a library index; step through the listed songs (the library may have
            // changed under it since the last frame).
            let mut pos = listed.iter().position(|i| *i >= self.sel).unwrap_or(n - 1);
            if !typing && is_key_pressed(KeyCode::Down) && pos + 1 < n {
                pos += 1;
                ctx.play(Sfx::UiScroll);
            }
            if !typing && is_key_pressed(KeyCode::Up) && pos > 0 {
                pos -= 1;
                ctx.play(Sfx::UiScroll);
            }
            self.sel = listed[pos];
        } else {
            self.sel = usize::MAX;
        }
        if !typing && is_key_pressed(KeyCode::Right) {
            self.diff = (self.diff + 1).min(3);
            ctx.play(Sfx::UiToggle);
        }
        if !typing && is_key_pressed(KeyCode::Left) {
            self.diff = self.diff.saturating_sub(1);
            ctx.play(Sfx::UiToggle);
        }
        if let Some(e) = ctx.lib.songs.get(self.sel).cloned() {
            ctx.stage.set_colors(e.accent(), e.accent2());
        }
        if std::mem::take(&mut self.import) {
            let picked = crate::mobile::pick_file("Import a song into Toki", "Audio", &["mp3", "ogg", "wav", "flac"]);
            if let Some(p) = picked {
                match ctx.lib.import_external(&p) {
                    Ok(()) => self.msg = Some(("IMPORTING… IT WILL APPEAR IN THE LIST".into(), 3.0)),
                    Err(e) => self.msg = Some((format!("IMPORT FAILED: {e}"), 4.0)),
                }
            }
        }
        if std::mem::take(&mut self.video_pick) {
            if let Some(e) = ctx.lib.songs.get(self.sel).cloned().filter(|e| !e.protected()) {
                let picked = crate::mobile::pick_file("Background video for this song", "Video (H.264 MP4)", &crate::video::EXTS);
                if let Some(p) = picked {
                    self.msg = Some(match crate::video::probe(&p) {
                        Ok((w, h, _)) => {
                            for x in crate::video::EXTS {
                                let _ = std::fs::remove_file(e.dir.join(format!("video.{x}")));
                            }
                            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("mp4").to_lowercase();
                            match std::fs::copy(&p, e.dir.join(format!("video.{ext}"))) {
                                Ok(_) => (format!("VIDEO SET ({w}×{h}) — PLAYS BEHIND THIS SONG"), 4.0),
                                Err(err) => (format!("COPY FAILED: {err}"), 4.0),
                            }
                        }
                        Err(err) => (format!("CAN'T PLAY THAT FILE: {}", err.to_uppercase()), 5.0),
                    });
                }
            }
        }
        if std::mem::take(&mut self.video_clear) {
            if let Some(e) = ctx.lib.songs.get(self.sel).filter(|e| !e.protected()) {
                if let Some(v) = crate::video::find_in(&e.dir) {
                    let _ = std::fs::remove_file(v);
                    self.msg = Some(("VIDEO REMOVED".into(), 2.5));
                }
            }
        }
        if std::mem::take(&mut self.folder) {
            let _ = std::process::Command::new("open").arg(&ctx.lib.import_root).spawn();
        }
        if let Some((_, t)) = &mut self.msg {
            *t -= ctx.dt;
            if *t <= 0.0 {
                self.msg = None;
            }
        }
        if (std::mem::take(&mut self.open) || (!typing && is_key_pressed(KeyCode::Enter))) && n > 0 {
            // A genre still being typed is kept (the click on EDIT CHART doesn't commit it).
            self.save_genre(ctx);
            if ctx.ui.focus == ui::id(GENRE_FIELD) {
                ctx.ui.focus = 0;
            }
            let Some(e) = ctx.lib.songs.get(self.sel).cloned() else { return None };
            if e.protected() {
                // A level package is sealed: its charts are edited in the Toki Editor.
                ctx.play(Sfx::UiError);
                self.msg = Some(("PROTECTED LEVEL: IT CAN'T BE EDITED IN THE SONG BUILDER".into(), 3.0));
                return None;
            }
            ctx.settings.last_song = Some(e.id.clone());
            ctx.settings.last_difficulty = self.diff;
            if let Some(s) = ctx.cached(&e.id) {
                ctx.stop_preview(0.3);
                return Some(Box::new(super::studio::Studio::new(ctx, e, Difficulty::from_index(self.diff), s)));
            }
            self.loading = Some((load_async(&e), e.id.clone(), self.diff));
        }
        if std::mem::take(&mut self.back) {
            return Some(Box::new(super::title::Title::with_selection(ctx, 3)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        ctx.ui.neutral = true;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let acc = ctx.stage.accent;
        // Under an overlay the hub's own widgets must not see the mouse (a click on the
        // overlay would also press the button beneath it).
        let real_mouse = ctx.ui.mouse;
        let overlay = self.online.maps_open || self.moods_open || self.confirm.is_some();
        if overlay {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        super::screen_title(ctx, 120.0, 150.0, "SONG BUILDER", "IMPORT · CHART · TEST");
        let listed = Self::listed(ctx);
        let sel_pos = listed.iter().position(|i| *i == self.sel).unwrap_or(0);
        self.scroll = damp(self.scroll, sel_pos as f32, 12.0, ctx.dt);
        let songs: Vec<(usize, SongEntry)> = listed.iter().map(|i| (*i, ctx.lib.songs[*i].clone())).collect();
        let covers: Vec<Option<Texture2D>> = songs.iter().map(|(_, e)| ctx.cover(e)).collect();
        let g = &ctx.gfx;
        // Song list.
        let lx = 120.0;
        let lw = 760.0;
        let top = 260.0;
        let bottom = vh - 140.0;
        let row = 84.0;
        draw::chamfer(Rect::new(lx - 20.0, top - 20.0, lw + 40.0, bottom - top + 40.0), 20.0, alpha(hex(0x1b1e21), 0.82));
        for (k, (i, e)) in songs.iter().enumerate() {
            let i = *i;
            let y = (top + bottom) / 2.0 + (k as f32 - self.scroll) * row;
            if y < top + 20.0 || y > bottom - 20.0 {
                continue;
            }
            let r = Rect::new(lx, y - row / 2.0 + 6.0, lw, row - 12.0);
            let sel = i == self.sel;
            if r.contains(ctx.ui.mouse) && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                if sel {
                    self.open = true;
                } else {
                    self.sel = i;
                    ctx.ui.sounds.push(Sfx::UiScroll);
                }
            }
            if sel {
                draw::skew_grad(r, 0.0, alpha(e.accent(), 0.85), alpha(e.accent(), 0.05));
            }
            if let Some(c) = &covers[k] {
                draw_texture_ex(c, r.x + 6.0, r.y + 4.0, WHITE, DrawTextureParams { dest_size: Some(vec2(r.h - 8.0, r.h - 8.0)), ..Default::default() });
            }
            let t = draw::fit(g, F::UiBold, &e.meta.title.to_uppercase(), 26.0, 0.04, lw - 260.0);
            draw::text_t(g, F::UiBold, &t, r.x + r.h + 16.0, r.y + r.h * 0.38, 26.0, 0.04, if sel { WHITE } else { TEXT }, Align::Left);
            draw::text_t(g, F::Ui, &e.meta.artist, r.x + r.h + 16.0, r.y + r.h * 0.74, 15.0, 0.04, if sel { WHITE } else { TEXT_DIM }, Align::Left);
            for d in 0..4 {
                let has = e.charts[d].is_some();
                let hand = e.authors[d].is_some();
                let p = vec2(r.x + r.w - 120.0 + d as f32 * 26.0, r.y + r.h / 2.0);
                let col = Difficulty::from_index(d).color();
                if hand {
                    draw::diamond(p, 8.0, col);
                } else if has {
                    draw::diamond_line(p, 7.0, 2.0, alpha(col, 0.8));
                }
            }
        }
        if songs.is_empty() {
            let cy = (top + bottom) / 2.0;
            draw::text_t(g, F::UiBold, "NO SONGS OF YOUR OWN YET", lx + lw / 2.0, cy - 16.0, 24.0, 0.2, TEXT, Align::Center);
            draw::text_t(g, F::Ui, "IMPORT AN AUDIO FILE TO START A MAP", lx + lw / 2.0, cy + 20.0, 15.0, 0.12, TEXT_DIM, Align::Center);
        }
        draw::text_t(g, F::Ui, "FILLED DIAMOND = HAND-MADE CHART   ·   OUTLINE = AUTO-GENERATED", lx, bottom + 38.0, 14.0, 0.06, TEXT_DIM, Align::Left);

        // Right column: actions.
        let rx = lx + lw + 80.0;
        let mut y = top;
        draw::text_t(g, F::UiBold, "DIFFICULTY", rx, y, 15.0, 0.4, TEXT_DIM, Align::Left);
        y += 30.0;
        for d in 0..4 {
            let r = Rect::new(rx + d as f32 * 132.0, y, 120.0, 60.0);
            let dd = Difficulty::from_index(d);
            let on = d == self.diff;
            if r.contains(ctx.ui.mouse) && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.diff = d;
                ctx.ui.sounds.push(Sfx::UiToggle);
            }
            draw::chamfer(r, 10.0, if on { dd.color() } else { alpha(hex(0x1b1e21), 0.85) });
            draw::chamfer_line(r, 10.0, 1.5, alpha(dd.color(), 0.8));
            draw::text_t(g, F::HeroB, dd.name(), r.x + r.w / 2.0, r.y + r.h / 2.0, 18.0, 0.04, if on { BG0 } else { dd.color() }, Align::Center);
        }
        y += 110.0;
        let open = ctx.ui.button(g, "edit", Rect::new(rx, y, 520.0, 64.0), "EDIT CHART", true);
        let import = ctx.ui.button(g, "import", Rect::new(rx, y + 90.0, 520.0, 58.0), "IMPORT AUDIO FILE…", false);
        let folder = ctx.ui.button(g, "folder", Rect::new(rx, y + 168.0, 520.0, 58.0), "OPEN SONGS FOLDER", false);
        self.open |= open;
        self.import |= import;
        self.folder |= folder;
        let has_video = ctx.lib.songs.get(self.sel).map(|e| crate::video::find_in(&e.dir).is_some()).unwrap_or(false);
        let vw_ = if has_video { 380.0 } else { 520.0 };
        self.video_pick |= ctx.ui.button(g, "video", Rect::new(rx, y + 246.0, vw_, 58.0), if has_video { "CHANGE VIDEO…" } else { "SET BACKGROUND VIDEO…" }, false);
        if has_video {
            self.video_clear |= ctx.ui.button(g, "vclear", Rect::new(rx + 392.0, y + 246.0, 128.0, 58.0), "REMOVE", false);
        }
        if let Some((m, _)) = &self.msg {
            draw::text_t(g, F::UiBold, m, rx, y + 600.0, 16.0, 0.12, acc, Align::Left);
        }
        if self.loading.is_some() {
            draw::text_t(g, F::Hero, "LOADING…", rx, y + 640.0, 34.0, 0.02, WHITE, Align::Left);
        }
        self.draw_publish(ctx, rx, y + 330.0);
        super::import_status(ctx);
        ctx.ui.mouse = real_mouse;
        if self.confirm.is_some() {
            self.draw_confirm(ctx);
        } else if self.online.maps_open {
            self.draw_my_maps(ctx);
        } else if self.moods_open {
            self.draw_moods(ctx);
        } else if !ctx.ui.typing() && !self.key_eaten && ui::esc_back(&mut ctx.ui, &ctx.gfx, "BACK") {
            self.back = true;
        }
        if !overlay {
            hint_bar(&ctx.gfx, vw - 60.0, vh - 56.0, &[("↑ ↓", "SONG"), ("← →", "DIFFICULTY"), ("G", "GENRE"), ("M", "MOODS"), ("ENTER", "EDIT")]);
        }
    }
}

impl EditorHub {
    fn say(&mut self, m: impl Into<String>, c: Color) {
        self.online.msg = Some((m.into(), c, 6.0));
    }

    /// Review state of one of the player's maps: a live decision wins over MY MAPS as loaded.
    fn map_state(&self, ctx: &Ctx, id: &str) -> (String, String) {
        if let Some((s, n)) = ctx.online.social.map_status.get(id) {
            return (s.clone(), n.clone());
        }
        match &self.online.maps {
            Some(Ok(list)) => list.iter().find(|m| m.id == id).map(|m| (m.status.clone(), m.review_note.clone())).unwrap_or_default(),
            _ => Default::default(),
        }
    }

    /// MY MAPS keys: ↑↓ pick a map, Enter disputes a taken-down one, Delete / P (pad Y) deletes,
    /// Esc closes.
    fn maps_keys(&mut self, ctx: &mut Ctx) {
        if is_key_pressed(KeyCode::Escape) {
            self.online.maps_open = false;
            ctx.play(Sfx::UiBack);
            return;
        }
        let Some(Ok(list)) = &self.online.maps else { return };
        let n = list.len();
        if n == 0 {
            return;
        }
        let before = self.online.map_sel;
        if is_key_pressed(KeyCode::Down) {
            self.online.map_sel = (self.online.map_sel + 1).min(n - 1);
        }
        if is_key_pressed(KeyCode::Up) {
            self.online.map_sel = self.online.map_sel.saturating_sub(1);
        }
        self.online.map_sel = self.online.map_sel.min(n - 1);
        if self.online.map_sel != before {
            ctx.play(Sfx::UiScroll);
        }
        let m = &list[self.online.map_sel];
        let (st, _) = self.map_state(ctx, &m.id);
        let id = m.id.clone();
        if (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter)) && crate::online::types::disputable(&st) {
            self.online.click_wrong = Some(id.clone());
        }
        if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) || is_key_pressed(KeyCode::P) {
            self.online.click_delete = Some(id);
        }
    }

    /// Publish dialog keys: arrows / stick move, Enter / A picks, Esc / B cancels (or leaves a
    /// text field).
    fn confirm_keys(&mut self, ctx: &mut Ctx) {
        let Some(c) = self.confirm.as_mut() else { return };
        c.t += ctx.dt;
        c.nudge = (c.nudge - ctx.dt).max(0.0);
        let typing = ctx.ui.focus == ui::id(CREDIT_FIELD) || ctx.ui.focus == ui::id(SOURCE_FIELD);
        if typing {
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Tab) {
                ctx.ui.focus = 0;
                if is_key_pressed(KeyCode::Tab) || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                    c.sel = (c.sel + 1).min(6);
                }
            }
            return;
        }
        if is_key_pressed(KeyCode::Escape) {
            c.act = Some(ConfirmAct::Cancel);
            return;
        }
        let row = CONFIRM_ROWS.iter().position(|r| r.contains(&c.sel)).unwrap_or(0);
        let col = CONFIRM_ROWS[row].iter().position(|x| *x == c.sel).unwrap_or(0);
        let before = c.sel;
        if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::Tab) {
            let r = CONFIRM_ROWS[(row + 1).min(CONFIRM_ROWS.len() - 1)];
            c.sel = r[col.min(r.len() - 1)];
        }
        if is_key_pressed(KeyCode::Up) {
            let r = CONFIRM_ROWS[row.saturating_sub(1)];
            c.sel = r[col.min(r.len() - 1)];
        }
        if is_key_pressed(KeyCode::Right) && col + 1 < CONFIRM_ROWS[row].len() {
            c.sel = CONFIRM_ROWS[row][col + 1];
        }
        if is_key_pressed(KeyCode::Left) && col > 0 {
            c.sel = CONFIRM_ROWS[row][col - 1];
        }
        if c.sel != before {
            ctx.play(Sfx::UiScroll);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Space) {
            c.act = Some(confirm_act(c.sel));
        }
    }

    fn confirm_acts(&mut self, ctx: &mut Ctx) {
        let Some(act) = self.confirm.as_mut().and_then(|c| c.act.take()) else { return };
        let Some(c) = self.confirm.as_mut() else { return };
        match act {
            ConfirmAct::Tick => {
                c.tick = !c.tick;
                c.sel = 0;
                ctx.play(Sfx::UiToggle);
            }
            ConfirmAct::Field(i) => {
                c.sel = 1 + i;
                ctx.ui.focus = ui::id(if i == 0 { CREDIT_FIELD } else { SOURCE_FIELD });
                ctx.ui.chars.clear();
            }
            ConfirmAct::Link(path) => {
                ctx.play(Sfx::UiSelect);
                crate::online::open_in_browser(crate::online::api::site_url(path));
            }
            ConfirmAct::Cancel => {
                ctx.ui.focus = 0;
                self.confirm = None;
                ctx.play(Sfx::UiBack);
            }
            ConfirmAct::Publish if !c.tick => {
                c.sel = 0;
                c.nudge = 0.8;
                ctx.play(Sfx::UiError);
            }
            ConfirmAct::Publish => self.start_publish(ctx),
        }
    }

    /// Ticked and confirmed: save the credit, source and the confirmation into song.json, then
    /// upload.
    fn start_publish(&mut self, ctx: &mut Ctx) {
        let Some(c) = self.confirm.take() else { return };
        ctx.ui.focus = 0;
        let Some(t) = ctx.account.token().cloned() else {
            self.say("LOG IN TO PUBLISH", AMBER);
            return;
        };
        let Some(e) = ctx.lib.find_mut(&c.song) else { return };
        e.meta.credit = c.credit.trim().to_string();
        e.meta.source = c.source.trim().to_string();
        e.meta.rights_confirmed = true;
        if let Err(m) = e.save_meta() {
            ctx.play(Sfx::UiError);
            self.say(format!("COULDN'T SAVE SONG.JSON: {}", m.to_uppercase()), CORAL);
            return;
        }
        let dir = e.dir.clone();
        ctx.lib.revision += 1;
        let id = publish::saved_id(&dir);
        let (sent, total) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        self.online.sent = sent.clone();
        self.online.total = total.clone();
        self.online.updating = id.is_some();
        self.online.job_dir = Some(dir.clone());
        self.online.job = Some(spawn(move || publish::publish(&dir, id.as_deref(), &t, sent, total)));
        self.online.msg = None;
        ctx.play(Sfx::UiSelect);
    }

    fn draw_confirm(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let Some(c) = self.confirm.as_mut() else { return };
        let k = ease_out_cubic(clamp01(c.t / 0.25));
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.86 * k));
        let (w, h) = (1000.0, 700.0);
        let r = Rect::new((vw - w) / 2.0, (vh - h) / 2.0 + (1.0 - k) * 30.0, w, h);
        draw::chamfer(r, 24.0, alpha(hex(0x1b1e21), 0.98));
        draw::chamfer_line(r, 24.0, 1.5, alpha(acc, 0.8));
        let x = r.x + 50.0;
        let iw = w - 100.0;
        let g = &ctx.gfx;
        let head = if c.updating { "UPDATE MAP" } else { "PUBLISH MAP" };
        draw::text_t(g, F::UiBold, head, x, r.y + 52.0, 15.0, 0.4, acc, Align::Left);
        let title = draw::fit(g, F::Hero, &c.title.to_uppercase(), 40.0, 0.02, iw);
        draw::text_t(g, F::Hero, &title, x, r.y + 96.0, 40.0, 0.02, WHITE, Align::Left);
        let review = if c.updating {
            "Updating sends the map back to review (unless you're a trusted uploader)."
        } else {
            "A moderator checks every new map. Until it's approved, only you can play it."
        };
        draw::text_t(g, F::Ui, review, x, r.y + 134.0, 17.0, 0.02, TEXT_DIM, Align::Left);

        // Focus outline for keyboard / controller.
        let focus = |g: &Gfx, rr: Rect, on: bool| {
            if on {
                draw::chamfer_line(Rect::new(rr.x - 6.0, rr.y - 6.0, rr.w + 12.0, rr.h + 12.0), 10.0, 1.5, alpha(WHITE, 0.75));
            }
            let _ = g;
        };

        // The rights tick (required).
        let tr = Rect::new(x, r.y + 166.0, iw, 104.0);
        let over = ctx.ui.hover(tr);
        if over && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            c.act = Some(ConfirmAct::Tick);
        }
        let nudge = (c.nudge * 14.0).sin().abs() * clamp01(c.nudge / 0.3);
        draw::chamfer(tr, 12.0, alpha(mix(hex(0x2b3035), CORAL, nudge * 0.35), if over { 1.0 } else { 0.85 }));
        draw::chamfer_line(tr, 12.0, 1.5, if c.tick { alpha(acc, 0.9) } else { alpha(mix(LINE, CORAL, nudge), 1.0) });
        let bx = Rect::new(tr.x + 24.0, tr.y + tr.h / 2.0 - 20.0, 40.0, 40.0);
        draw::chamfer(bx, 6.0, if c.tick { acc } else { alpha(WHITE, 0.06) });
        draw::chamfer_line(bx, 6.0, 2.0, if c.tick { acc } else { alpha(WHITE, 0.5) });
        if c.tick {
            crate::icons::draw(crate::icons::Icon::Check, vec2(bx.x + bx.w / 2.0, bx.y + bx.h / 2.0), 30.0, BG0);
        }
        let lines = wrap(g, F::UiSemi, RIGHTS_TEXT, 19.0, 0.02, tr.w - 120.0);
        let ly0 = tr.y + tr.h / 2.0 - (lines.len() as f32 - 1.0) * 14.0;
        for (i, l) in lines.iter().enumerate() {
            draw::text_t(g, F::UiSemi, l, tr.x + 88.0, ly0 + i as f32 * 28.0, 19.0, 0.02, WHITE, Align::Left);
        }
        focus(g, tr, c.sel == 0);

        // Credit and source, saved into song.json.
        let fy = r.y + 318.0;
        draw::text_t(g, F::UiBold, "CREDIT", x, fy - 12.0, 14.0, 0.4, TEXT_DIM, Align::Left);
        draw::text_t(g, F::UiBold, "SOURCE", x + iw / 2.0 + 10.0, fy - 12.0, 14.0, 0.4, TEXT_DIM, Align::Left);
        let cr = Rect::new(x, fy, iw / 2.0 - 10.0, 54.0);
        let sr = Rect::new(x + iw / 2.0 + 10.0, fy, iw / 2.0 - 10.0, 54.0);
        let opts = |ph: &'static str| FieldOpts { max_chars: 200, placeholder: ph, scene_keys: true, ..FieldOpts::default() };
        if ctx.ui.text_field_ex(&ctx.gfx, CREDIT_FIELD, cr, "", &mut c.credit, &opts("artist · license")) {
            c.sel = 1;
        }
        if ctx.ui.text_field_ex(&ctx.gfx, SOURCE_FIELD, sr, "", &mut c.source, &opts("link to the song or its license")) {
            c.sel = 2;
        }
        if ctx.ui.focus == ui::id(CREDIT_FIELD) {
            c.sel = 1;
        } else if ctx.ui.focus == ui::id(SOURCE_FIELD) {
            c.sel = 2;
        }
        let g = &ctx.gfx;
        focus(g, cr, c.sel == 1);
        focus(g, sr, c.sel == 2);
        let empty = c.credit.trim().is_empty() || c.source.trim().is_empty();
        let (hint, hc) = if empty {
            ("Add the artist and where the song is from, or the map will likely be rejected.", AMBER)
        } else {
            ("Shown with your map on tokigame.com.", TEXT_DIM)
        };
        draw::text_t(g, F::UiSemi, hint, x, fy + 84.0, 16.0, 0.02, hc, Align::Left);

        // The rules, in the browser.
        let ly = r.y + 470.0;
        draw::text_t(g, F::UiBold, "THE RULES", x, ly - 12.0, 14.0, 0.4, TEXT_DIM, Align::Left);
        let gr = Rect::new(x, ly, 300.0, 46.0);
        let tr2 = Rect::new(x + 316.0, ly, 200.0, 46.0);
        if ctx.ui.chip(&ctx.gfx, "pub_guidelines", gr, "MAP GUIDELINES", false, acc) {
            c.act = Some(ConfirmAct::Link("/guidelines"));
            c.sel = 3;
        }
        if ctx.ui.chip(&ctx.gfx, "pub_terms", tr2, "TERMS", false, acc) {
            c.act = Some(ConfirmAct::Link("/terms"));
            c.sel = 4;
        }
        let g = &ctx.gfx;
        draw::text_t(g, F::Ui, "opens in your browser", x + 536.0, ly + 23.0, 15.0, 0.02, TEXT_FAINT, Align::Left);
        focus(g, gr, c.sel == 3);
        focus(g, tr2, c.sel == 4);

        // Publish / cancel.
        let by = r.y + h - 128.0;
        let pr = Rect::new(r.x + w - 50.0 - 560.0, by, 330.0, 62.0);
        let xr = Rect::new(r.x + w - 50.0 - 210.0, by, 210.0, 62.0);
        let label = if c.updating { "UPDATE" } else { "PUBLISH" };
        if ctx.ui.button_ex(&ctx.gfx, "pub_go", pr, label, true, c.tick) || (!c.tick && ctx.ui.hover(pr) && ctx.ui.pressed && !ctx.ui.consumed) {
            ctx.ui.consumed = true;
            c.act = Some(ConfirmAct::Publish);
        }
        if ctx.ui.button(&ctx.gfx, "pub_cancel", xr, "CANCEL", false) {
            c.act = Some(ConfirmAct::Cancel);
        }
        let g = &ctx.gfx;
        focus(g, pr, c.sel == 5);
        focus(g, xr, c.sel == 6);
        if !c.tick {
            let nc = mix(TEXT_DIM, CORAL, clamp01(c.nudge / 0.3));
            draw::text_t(g, F::UiSemi, "Tick the box above to publish.", x, by + 31.0, 16.0, 0.02, nc, Align::Left);
        }
        hint_bar(g, r.x + w - 50.0, r.y + h - 38.0, &[("↑ ↓", "MOVE"), ("ENTER", "SELECT"), ("ESC", "CANCEL")]);
    }

    /// Why the selected song can't be published (None = it can).
    fn publish_blocker(ctx: &Ctx, e: &SongEntry) -> Option<&'static str> {
        if e.protected() {
            return Some("PROTECTED LEVELS CAN'T BE PUBLISHED");
        }
        if e.player {
            return Some("DOWNLOADED PLAYER MAPS CAN'T BE PUBLISHED AGAIN");
        }
        if ctx.online.studio_known(&e.id) == Some(true) && publish::saved_id(&e.dir).is_none() {
            return Some("STUDIO SONGS ARE ALREADY ON TOKIGAME.COM");
        }
        match ctx.account.status {
            Status::Online => None,
            Status::Offline => Some("OFFLINE · CONNECT TO PUBLISH"),
            _ => Some("LOG IN TO PUBLISH"),
        }
    }

    fn update_online(&mut self, ctx: &mut Ctx) {
        let o = &mut self.online;
        o.confirm = (o.confirm - ctx.dt).max(0.0);
        if o.confirm <= 0.0 {
            o.confirm_id = None;
        }
        if let Some((_, _, t)) = &mut o.msg {
            *t -= ctx.dt;
            if *t <= 0.0 {
                o.msg = None;
            }
        }
        if let Some(r) = poll(&mut self.online.job) {
            let dir = self.online.job_dir.take();
            let updating = self.online.updating;
            match r {
                Ok(song) => {
                    if let Some(d) = &dir {
                        publish::save_id(d, &song.id);
                    }
                    ctx.play(Sfx::UiSelect);
                    let t = song.title.to_uppercase();
                    if song.status == "pending" {
                        self.say(format!("SENT FOR REVIEW · \"{t}\" GOES PUBLIC ONCE A MODERATOR APPROVES IT"), MINT);
                    } else {
                        let what = if updating { "UPDATED" } else { "PUBLISHED" };
                        self.say(format!("{what} · \"{t}\" IS LIVE ON TOKIGAME.COM"), MINT);
                    }
                    ctx.online.social.map_status.remove(&song.id);
                    self.online.maps = None;
                    self.online.maps_tried = false;
                }
                Err(PublishError::Api(e)) if updating && (e.code() == Some("not_found") || e == ApiError::Server(404)) => {
                    if let Some(d) = &dir {
                        publish::forget_id(d);
                    }
                    ctx.play(Sfx::UiError);
                    self.say("THE ONLINE COPY IS GONE · PRESS PUBLISH TO UPLOAD IT AGAIN", AMBER);
                }
                Err(PublishError::Api(e)) if e.code() == Some("song_hidden_by_moderators") => {
                    self.online.maps = None;
                    self.online.maps_tried = false;
                    ctx.play(Sfx::UiError);
                    self.say("THIS MAP WAS TAKEN DOWN BY THE MODERATORS · SEE MY MAPS", CORAL);
                }
                Err(e) => {
                    if let PublishError::Api(ApiError::Unauthorized) = &e {
                        ctx.account.on_unauthorized();
                    }
                    ctx.play(Sfx::UiError);
                    let m = e.message().to_uppercase();
                    self.say(format!("NOT PUBLISHED: {m}"), CORAL);
                }
            }
        }
        if let Some(r) = poll(&mut self.online.unpublish_job) {
            match r {
                Ok(id) => {
                    // The song that was unpublished, whichever one is selected now.
                    for e in &ctx.lib.songs {
                        if publish::saved_id(&e.dir).as_deref() == Some(id.as_str()) {
                            publish::forget_id(&e.dir);
                        }
                    }
                    self.say("UNPUBLISHED · THE MAP IS GONE FROM TOKIGAME.COM", MINT);
                    self.online.maps = None;
                    self.online.maps_tried = false;
                }
                Err(e) => {
                    let m = e.message().to_uppercase();
                    self.say(format!("COULDN'T UNPUBLISH: {m}"), CORAL);
                }
            }
        }
        if let Some(r) = poll(&mut self.online.maps_job) {
            // A fresh list is the truth: live review events from before it are done.
            if let Ok(list) = &r {
                for m in list {
                    ctx.online.social.map_status.remove(&m.id);
                }
            }
            self.online.maps = Some(r);
        }
        if let Some(r) = poll(&mut self.online.del_job) {
            match r {
                Ok(id) => {
                    for e in &ctx.lib.songs {
                        if publish::saved_id(&e.dir).as_deref() == Some(id.as_str()) {
                            publish::forget_id(&e.dir);
                        }
                    }
                    self.say("MAP DELETED FROM TOKIGAME.COM", MINT);
                }
                Err(e) => {
                    let m = e.message().to_uppercase();
                    self.say(format!("COULDN'T DELETE: {m}"), CORAL);
                }
            }
            if let Some(t) = ctx.account.token().cloned() {
                self.online.maps_job = Some(spawn(move || crate::online::types::my_songs(&t)));
            }
        }
        // Clicks from the last draw.
        let token = ctx.account.token().cloned();
        // The review state of published songs comes with MY MAPS: load it once, quietly.
        if !self.online.maps_tried && self.online.maps.is_none() && self.online.maps_job.is_none() && ctx.account.status == Status::Online {
            if let Some(t) = token.clone() {
                self.online.maps_tried = true;
                self.online.maps_job = Some(spawn(move || crate::online::types::my_songs(&t)));
            }
        }
        if let Some(id) = self.online.click_wrong.take() {
            ctx.play(Sfx::UiSelect);
            crate::online::open_in_browser(crate::online::types::counter_notice_url(&id));
        }
        if std::mem::take(&mut self.online.click_publish) {
            if let Some(e) = ctx.lib.songs.get(self.sel).cloned() {
                if let Some(why) = Self::publish_blocker(ctx, &e) {
                    ctx.play(Sfx::UiError);
                    self.say(why, AMBER);
                } else if let (Some(t), None) = (token.clone(), &self.online.job) {
                    let id = publish::saved_id(&e.dir);
                    // Check locally first: the most common mistakes never cost an upload.
                    match publish::collect(&e.dir) {
                        Err(m) => {
                            ctx.play(Sfx::UiError);
                            self.say(format!("CAN'T PUBLISH YET: {}", m.to_uppercase()), CORAL);
                        }
                        Ok(_) => {
                            let _ = t;
                            ctx.play(Sfx::UiToggle);
                            ctx.ui.focus = 0;
                            self.confirm = Some(PublishConfirm {
                                song: e.id.clone(),
                                title: e.meta.title.clone(),
                                updating: id.is_some(),
                                tick: false,
                                credit: e.meta.credit.clone(),
                                source: e.meta.source.clone(),
                                sel: 0,
                                t: 0.0,
                                nudge: 0.0,
                                act: None,
                            });
                        }
                    }
                }
            }
        }
        if std::mem::take(&mut self.online.click_unpublish) {
            let id = ctx.lib.songs.get(self.sel).and_then(|e| publish::saved_id(&e.dir));
            if let (Some(id), Some(t)) = (id, token.clone()) {
                if self.online.confirm_id.as_deref() == Some(id.as_str()) && self.online.confirm > 0.0 {
                    self.online.confirm_id = None;
                    self.online.unpublish_job = Some(spawn(move || crate::online::types::delete_song(&id, &t).map(|_| id)));
                } else {
                    self.online.confirm_id = Some(id);
                    self.online.confirm = 3.0;
                    self.say("CLICK UNPUBLISH AGAIN TO REMOVE THE MAP (AND ITS SCORES) FROM TOKIGAME.COM", AMBER);
                }
            }
        }
        if std::mem::take(&mut self.online.click_maps) {
            if let Some(t) = token.clone() {
                self.online.maps_open = true;
                self.online.maps_job = Some(spawn(move || crate::online::types::my_songs(&t)));
            } else {
                self.say("LOG IN TO SEE YOUR MAPS", AMBER);
            }
        }
        if std::mem::take(&mut self.online.click_close) {
            self.online.maps_open = false;
        }
        if let Some(id) = self.online.click_delete.take() {
            if let Some(t) = token {
                if self.online.confirm_id.as_deref() == Some(id.as_str()) && self.online.confirm > 0.0 {
                    self.online.confirm_id = None;
                    let id2 = id.clone();
                    self.online.del_job = Some(spawn(move || crate::online::types::delete_song(&id2, &t).map(|_| id2)));
                } else {
                    self.online.confirm_id = Some(id);
                    self.online.confirm = 3.0;
                }
            }
        }
    }

    fn draw_publish(&mut self, ctx: &mut Ctx, rx: f32, y: f32) {
        let acc = ctx.stage.accent;
        let Some(e) = ctx.lib.songs.get(self.sel).cloned() else { return };
        let saved = publish::saved_id(&e.dir);
        let busy = self.online.job.is_some() || self.online.unpublish_job.is_some();
        ui::header(&ctx.gfx, rx, y, 520.0, "TOKIGAME.COM", acc);
        let blocked = Self::publish_blocker(ctx, &e);
        let label = if self.online.job.is_some() {
            if self.online.updating { "UPDATING…" } else { "PUBLISHING…" }
        } else if saved.is_some() {
            "UPDATE ONLINE"
        } else {
            "PUBLISH MAP"
        };
        if ctx.ui.button_ex(&ctx.gfx, "publish", Rect::new(rx, y + 26.0, 330.0, 58.0), label, true, !busy) {
            self.online.click_publish = true;
        }
        if ctx.ui.button(&ctx.gfx, "mymaps", Rect::new(rx + 350.0, y + 26.0, 170.0, 58.0), "MY MAPS", false) {
            self.online.click_maps = true;
        }
        // Tags for PLAYER MAPS: genre (free text) and up to 5 moods.
        let ty = y + 100.0;
        let busy_tags = busy || Self::tags_locked(ctx, &e);
        ctx.ui.text_field_ex(
            &ctx.gfx,
            GENRE_FIELD,
            Rect::new(rx, ty, 330.0, 50.0),
            "",
            &mut self.genre,
            &FieldOpts { max_chars: crate::song::GENRE_MAX, placeholder: "GENRE  (G)  e.g. Jersey Club", enabled: !busy_tags, scene_keys: true, ..FieldOpts::default() },
        );
        let mood_label = if e.meta.moods.is_empty() { "MOODS (M)".to_string() } else { format!("MOODS {}/5", e.meta.moods.len()) };
        if ctx.ui.button_ex(&ctx.gfx, "moods", Rect::new(rx + 350.0, ty, 170.0, 50.0), &mood_label, false, !busy_tags) {
            self.moods_open = true;
        }
        if !e.meta.moods.is_empty() {
            let line = draw::fit(&ctx.gfx, F::UiSemi, &e.meta.moods.join(" · "), 14.0, 0.06, 520.0);
            draw::text_t(&ctx.gfx, F::UiSemi, &line, rx + 2.0, ty + 66.0, 14.0, 0.06, TEXT_DIM, Align::Left);
        }
        let g = &ctx.gfx;
        let mut ly = y + 200.0;
        if self.online.job.is_some() {
            let (s, t) = (self.online.sent.load(Ordering::Relaxed), self.online.total.load(Ordering::Relaxed).max(1));
            let k = (s as f64 / t as f64).clamp(0.0, 1.0) as f32;
            let bar = Rect::new(rx, ly - 6.0, 520.0, 8.0);
            draw::skew(bar, 6.0, alpha(WHITE, 0.12));
            draw::skew(Rect::new(bar.x, bar.y, bar.w * k, bar.h), 6.0, acc);
            let line = if s >= t { "WAITING FOR TOKIGAME.COM…".to_string() } else { format!("UPLOADING  {:.1} / {:.1} MB", s as f64 / 1048576.0, t as f64 / 1048576.0) };
            draw::text_t(g, F::UiBold, &line, rx, ly + 22.0, 14.0, 0.2, TEXT_DIM, Align::Left);
            ly += 50.0;
        } else if let Some(why) = blocked {
            draw::text_t(g, F::UiBold, why, rx, ly, 14.0, 0.2, TEXT_DIM, Align::Left);
            ly += 30.0;
        } else if let Some(id) = saved.as_deref() {
            let (st, note) = self.map_state(ctx, id);
            let note = note.trim().to_string();
            match st.as_str() {
                "pending" => {
                    draw::text_t(g, F::UiBold, "IN REVIEW", rx, ly, 14.0, 0.2, AMBER, Align::Left);
                    draw::text_t(g, F::Ui, "Only you can play it until a moderator approves it.", rx + 104.0, ly, 15.0, 0.02, TEXT_DIM, Align::Left);
                    ly += 30.0;
                }
                "rejected" => {
                    let head = if note.is_empty() { "REJECTED".to_string() } else { format!("REJECTED · {note}") };
                    let head = draw::fit(g, F::UiBold, &head, 14.0, 0.1, 620.0);
                    draw::text_t(g, F::UiBold, &head, rx, ly, 14.0, 0.1, CORAL, Align::Left);
                    draw::text_t(g, F::Ui, "Fix it and press UPDATE ONLINE to send it back to review.", rx, ly + 24.0, 15.0, 0.02, TEXT_DIM, Align::Left);
                    ly += 54.0;
                }
                "hidden" | "suspended" => {
                    let label = if st == "hidden" { "TAKEN DOWN" } else { "SUSPENDED" };
                    let head = if note.is_empty() { label.to_string() } else { format!("{label} · {note}") };
                    let head = draw::fit(g, F::UiBold, &head, 14.0, 0.1, 620.0);
                    draw::text_t(g, F::UiBold, &head, rx, ly, 14.0, 0.1, CORAL, Align::Left);
                    if ctx.ui.chip(&ctx.gfx, "pub_wrong", Rect::new(rx, ly + 12.0, 260.0, 34.0), "THINK THIS IS WRONG?", false, CORAL) {
                        self.online.click_wrong = Some(id.to_string());
                    }
                    ly += 62.0;
                }
                _ => {
                    draw::text_t(g, F::Ui, "Published. UPDATE ONLINE uploads your changes and keeps its scores.", rx, ly, 15.0, 0.02, TEXT_DIM, Align::Left);
                    ly += 30.0;
                }
            }
        } else {
            draw::text_t(g, F::Ui, "Share this chart: other players find it under PLAYER MAPS.", rx, ly, 15.0, 0.02, TEXT_DIM, Align::Left);
            ly += 30.0;
        }
        if let Some((m, c, t)) = &self.online.msg {
            let m = draw::fit(g, F::UiBold, m, 14.0, 0.1, 620.0);
            draw::text_t(g, F::UiBold, &m, rx, ly, 14.0, 0.1, alpha(*c, clamp01(*t / 0.4)), Align::Left);
        }
        if saved.is_some() && !busy {
            let confirm = self.online.confirm_id.is_some() && self.online.confirm > 0.0 && self.online.confirm_id == saved;
            if ctx.ui.chip(&ctx.gfx, "unpublish", Rect::new(rx + 360.0, y - 18.0, 160.0, 32.0), if confirm { "SURE?" } else { "UNPUBLISH" }, confirm, CORAL) {
                self.online.click_unpublish = true;
            }
        }
    }

    /// The 38 moods as toggle chips (max 5 on).
    fn draw_moods(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let Some(e) = ctx.lib.songs.get(self.sel).cloned() else { return };
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.82));
        let cols = 5;
        let (cw, ch, gap) = (200.0, 50.0, 12.0);
        let rows = crate::song::MOODS.len().div_ceil(cols);
        let w = cols as f32 * (cw + gap) - gap + 80.0;
        let h = rows as f32 * (ch + gap) + 190.0;
        let r = Rect::new((vw - w) / 2.0, (vh - h) / 2.0, w, h);
        draw::chamfer(r, 22.0, alpha(hex(0x1b1e21), 0.98));
        draw::chamfer_line(r, 22.0, 1.5, alpha(acc, 0.8));
        let title = draw::fit(&ctx.gfx, F::Hero, &format!("MOODS · {}", e.meta.title.to_uppercase()), 32.0, 0.02, w - 80.0);
        draw::text_t(&ctx.gfx, F::Hero, &title, r.x + 40.0, r.y + 50.0, 32.0, 0.02, WHITE, Align::Left);
        draw::text_t(&ctx.gfx, F::UiSemi, &format!("Pick up to 5 · {} picked · players filter PLAYER MAPS by these", e.meta.moods.len()), r.x + 40.0, r.y + 86.0, 16.0, 0.02, TEXT_DIM, Align::Left);
        let mut toggled = None;
        for (i, m) in crate::song::MOODS.iter().enumerate() {
            let c = Rect::new(r.x + 40.0 + (i % cols) as f32 * (cw + gap), r.y + 112.0 + (i / cols) as f32 * (ch + gap), cw, ch);
            let on = e.meta.moods.iter().any(|x| x == m);
            if ctx.ui.chip(&ctx.gfx, &format!("mood_{m}"), c, &m.to_uppercase(), on, acc) {
                self.mood_sel = i;
                toggled = Some(*m);
            }
            if i == self.mood_sel {
                draw::chamfer_line(Rect::new(c.x - 4.0, c.y - 4.0, c.w + 8.0, c.h + 8.0), 8.0, 1.5, alpha(WHITE, 0.7));
            }
        }
        if let Some(m) = toggled {
            self.toggle_mood(ctx, m);
        }
        if ctx.ui.button(&ctx.gfx, "moods_done", Rect::new(r.x + r.w - 260.0, r.y + r.h - 76.0, 220.0, 54.0), "DONE", true) {
            self.moods_open = false;
        }
        hint_bar(&ctx.gfx, r.x + r.w - 300.0, r.y + r.h - 49.0, &[("← → ↑ ↓", "MOVE"), ("SPACE", "TOGGLE"), ("ESC", "DONE")]);
    }

    fn draw_my_maps(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.82));
        let pr = Rect::new(vw / 2.0 - 520.0, 160.0, 1040.0, 760.0);
        draw::chamfer(pr, 24.0, alpha(hex(0x1b1e21), 0.97));
        draw::chamfer_line(pr, 24.0, 1.5, alpha(acc, 0.7));
        draw::text_t(&ctx.gfx, F::Hero, "MY MAPS", pr.x + 50.0, pr.y + 60.0, 48.0, 0.0, WHITE, Align::Left);
        let x = pr.x + 50.0;
        let mut y = pr.y + 130.0;
        match self.online.maps.clone() {
            None => draw::text_t(&ctx.gfx, F::UiBold, "LOADING…", x, y, 16.0, 0.2, TEXT_DIM, Align::Left),
            Some(Err(e)) => draw::text_t(&ctx.gfx, F::UiBold, &e.message().to_uppercase(), x, y, 16.0, 0.2, CORAL, Align::Left),
            Some(Ok(list)) if list.is_empty() => {
                draw::text_t(&ctx.gfx, F::UiSemi, "Nothing published yet — pick a song and press PUBLISH MAP.", x, y, 18.0, 0.02, TEXT_DIM, Align::Left)
            }
            Some(Ok(list)) => {
                let bottom = pr.y + pr.h - 130.0;
                // Scroll: wheel over the panel, and the keyboard selection stays in view.
                if pr.contains(ctx.ui.mouse) && ctx.ui.wheel != 0.0 {
                    let f = self.online.maps_first as i32 - ctx.ui.wheel.signum() as i32;
                    self.online.maps_first = f.clamp(0, list.len().saturating_sub(1) as i32) as usize;
                }
                self.online.map_sel = self.online.map_sel.min(list.len().saturating_sub(1));
                if self.online.map_sel < self.online.maps_first {
                    self.online.maps_first = self.online.map_sel;
                }
                let first = self.online.maps_first;
                if first > 0 {
                    draw::text_t(&ctx.gfx, F::UiSemi, &format!("{first} more above"), pr.x + pr.w - 60.0, pr.y + 66.0, 15.0, 0.02, TEXT_DIM, Align::Right);
                }
                let mut shown = 0;
                for (i, m) in list.iter().enumerate().skip(first) {
                    let (st, note) = self.map_state(ctx, &m.id);
                    let note = note.trim().to_string();
                    let (line, c) = match st.as_str() {
                        "pending" => ("Only you can play it until a moderator approves it.".to_string(), AMBER),
                        "rejected" if note.is_empty() => ("Fix it and upload it again from the Song Builder (UPDATE ONLINE).".to_string(), CORAL),
                        "rejected" => (format!("{note} · fix it and upload it again (UPDATE ONLINE)."), CORAL),
                        "hidden" if note.is_empty() => ("Taken down by the moderators.".to_string(), CORAL),
                        "hidden" => (note.clone(), CORAL),
                        "suspended" if note.is_empty() => ("Offline after a copyright notice while a moderator checks it.".to_string(), AMBER),
                        "suspended" => (note.clone(), AMBER),
                        _ => (String::new(), TEXT_DIM),
                    };
                    // The server's note can be a whole sentence: up to two lines.
                    let mut lines = if line.is_empty() { Vec::new() } else { wrap(&ctx.gfx, F::UiSemi, &line, 14.0, 0.02, 680.0) };
                    if lines.len() > 2 {
                        let rest = lines[1..].join(" ");
                        lines.truncate(1);
                        lines.push(draw::fit(&ctx.gfx, F::UiSemi, &rest, 14.0, 0.02, 680.0));
                    }
                    let rowh = 76.0 + 20.0 * lines.len().max(1) as f32;
                    if y - 32.0 + rowh > bottom && shown > 0 {
                        break;
                    }
                    shown += 1;
                    let row = Rect::new(x - 20.0, y - 32.0, pr.w - 60.0, rowh - 4.0);
                    if row.contains(ctx.ui.mouse) && ctx.ui.mouse_moved {
                        self.online.map_sel = i;
                    }
                    if i == self.online.map_sel {
                        draw::chamfer(row, 10.0, alpha(WHITE, 0.05));
                        draw::chamfer_line(row, 10.0, 1.5, alpha(acc, 0.5));
                    }
                    let g = &ctx.gfx;
                    let t = draw::fit(g, F::UiBold, &m.title.to_uppercase(), 22.0, 0.04, 480.0);
                    draw::text_t(g, F::UiBold, &t, x, y, 22.0, 0.04, WHITE, Align::Left);
                    if let Some((badge, c)) = review_badge(&st) {
                        let bx = x + draw::measure(g, F::UiBold, &t, 22.0, 0.04) + 16.0;
                        let bw = draw::measure(g, F::UiBold, badge, 12.0, 0.2) + 20.0;
                        let br = Rect::new(bx, y - 12.0, bw, 24.0);
                        draw::skew(br, 5.0, alpha(c, 0.18));
                        draw::skew_line(br, 5.0, 1.0, alpha(c, 0.8));
                        draw::text_t(g, F::UiBold, badge, br.x + br.w / 2.0, y, 12.0, 0.2, c, Align::Center);
                    }
                    let diffs = m.difficulties.iter().map(|d| d.to_uppercase()).collect::<Vec<_>>().join(" · ");
                    draw::text_t(g, F::Ui, &format!("{}  ·  {} plays  ·  {}", m.artist, thousands(m.plays), diffs), x, y + 26.0, 14.0, 0.04, TEXT_DIM, Align::Left);
                    for (k, l) in lines.iter().enumerate() {
                        draw::text_t(g, F::UiSemi, l, x, y + 48.0 + k as f32 * 20.0, 14.0, 0.02, c, Align::Left);
                    }
                    if crate::online::types::disputable(&st) && ctx.ui.chip(&ctx.gfx, &format!("wrong{}", m.id), Rect::new(pr.x + pr.w - 290.0, y + 26.0, 230.0, 32.0), "THINK THIS IS WRONG?", false, CORAL) {
                        self.online.map_sel = i;
                        self.online.click_wrong = Some(m.id.clone());
                    }
                    let confirm = self.online.confirm_id.as_deref() == Some(m.id.as_str()) && self.online.confirm > 0.0;
                    if ctx.ui.chip(&ctx.gfx, &format!("del{}", m.id), Rect::new(pr.x + pr.w - 230.0, y - 16.0, 170.0, 36.0), if confirm { "SURE?" } else { "DELETE" }, confirm, CORAL) {
                        self.online.click_delete = Some(m.id.clone());
                    }
                    y += rowh;
                }
                self.online.maps_shown = shown;
                if shown > 0 && self.online.map_sel >= first + shown {
                    self.online.maps_first = (self.online.map_sel + 1 - shown).min(list.len() - 1);
                }
                let below = list.len().saturating_sub(first + shown);
                if below > 0 {
                    draw::text_t(&ctx.gfx, F::UiSemi, &format!("{below} more below · ↓ or scroll"), x, y - 14.0, 15.0, 0.02, TEXT_DIM, Align::Left);
                }
            }
        }
        if let Some((m, c, t)) = &self.online.msg {
            draw::text_t(&ctx.gfx, F::UiBold, m, x, pr.y + pr.h - 66.0, 14.0, 0.1, alpha(*c, clamp01(*t / 0.4)), Align::Left);
        }
        if ctx.ui.button(&ctx.gfx, "maps_close", Rect::new(pr.x + pr.w - 230.0, pr.y + pr.h - 96.0, 180.0, 60.0), "CLOSE", false) {
            self.online.click_close = true;
        }
        let hidden_sel = match &self.online.maps {
            Some(Ok(list)) => list.get(self.online.map_sel).map(|m| crate::online::types::disputable(&self.map_state(ctx, &m.id).0)).unwrap_or(false),
            _ => false,
        };
        let mut hints = vec![("↑ ↓", "MAP")];
        if hidden_sel {
            hints.push(("ENTER", "DISPUTE"));
        }
        hints.push(("P", "DELETE"));
        hints.push(("ESC", "CLOSE"));
        hint_bar(&ctx.gfx, pr.x + pr.w - 270.0, pr.y + pr.h - 66.0, &hints);
    }
}
