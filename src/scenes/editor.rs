//! Song Builder: import audio, then chart it on a scrolling timeline.

use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::audio::MusicOpts;
use crate::chart::{generate, rate_notes, Chart, Difficulty, Note, NoteKind};
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::sfx::Sfx;
use crate::song::{load_async, LoadHandle, LoadedSong, SongEntry};
use crate::ui::theme::*;
use crate::ui::{self, hint_bar, FieldOpts};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_down, is_key_pressed};

use super::game::{Game, Launch, Mods};
use crate::online::net::{poll, spawn, Job};
use crate::online::publish::{self, PublishError};
use crate::online::types::{thousands, RemoteSong};
use crate::online::{ApiError, Status};
use std::sync::atomic::{AtomicU64, Ordering};

const KINDS: [(NoteKind, &str); 9] = [
    (NoteKind::Tap, "TAP"),
    (NoteKind::Smash, "SMASH"),
    (NoteKind::Chain, "CHAIN"),
    (NoteKind::Spike, "SPIKE"),
    (NoteKind::Slide, "SLIDE"),
    (NoteKind::Curve, "CURVE"),
    (NoteKind::Prism, "PRISM"),
    (NoteKind::Comet, "COMET"),
    (NoteKind::Eclipse, "ECLIPSE"),
];
const SNAPS: [u32; 6] = [1, 2, 3, 4, 6, 8];

fn kind_color(k: NoteKind, acc: Color, acc2: Color) -> Color {
    match k {
        NoteKind::Tap => brighten(acc, 0.25),
        NoteKind::Smash => Color::new(1.0, 0.24, 0.52, 1.0),
        NoteKind::Chain => brighten(acc, 0.55),
        NoteKind::Spike => Color::new(1.0, 0.16, 0.2, 1.0),
        NoteKind::Slide => brighten(acc2, 0.2),
        NoteKind::Curve => brighten(acc2, 0.35),
        NoteKind::Prism => Color::new(0.92, 0.95, 1.0, 1.0),
        NoteKind::Comet => Color::new(1.0, 0.62, 0.22, 1.0),
        NoteKind::Eclipse => Color::new(1.0, 0.93, 0.76, 1.0),
    }
}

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

pub fn debug_editor(ctx: &mut Ctx) -> Box<dyn Scene> {
    let e = ctx.lib.find("rezadead-pretend").cloned().or_else(|| ctx.lib.songs.iter().find(|s| !s.protected()).cloned()).expect("songs");
    let (buf, _) = crate::audio::decode_file(&e.audio_path()).expect("decode");
    let a = crate::analysis::analyze(&buf, &|_| {});
    let song = Arc::new(LoadedSong { id: e.id.clone(), buffer: Arc::new(buf), analysis: Arc::new(a) });
    let mut ed = Editor::new(ctx, e, Difficulty::Hard, song);
    ed.cursor = 30.0;
    Box::new(ed)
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
    fn name(&self) -> &'static str {
        "builder"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        super::title::ensure_menu_music(ctx);
        if let Some((h, id, d)) = &mut self.loading {
            let (id, d) = (id.clone(), *d);
            if let Some(r) = h.poll().cloned() {
                self.loading = None;
                if let (Ok(s), Some(e)) = (r, ctx.lib.find(&id).cloned()) {
                    ctx.put_cache(s.clone());
                    ctx.stop_preview(0.3);
                    return Some(Box::new(Editor::new(ctx, e, Difficulty::from_index(d), s)));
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
            ctx.preview(&e);
        }
        if std::mem::take(&mut self.import) {
            let picked = rfd::FileDialog::new().add_filter("Audio", &["mp3", "ogg", "wav", "flac"]).set_title("Import a song into Toki").pick_file();
            if let Some(p) = picked {
                match ctx.lib.import_external(&p) {
                    Ok(()) => self.msg = Some(("IMPORTING… IT WILL APPEAR IN THE LIST".into(), 3.0)),
                    Err(e) => self.msg = Some((format!("IMPORT FAILED: {e}"), 4.0)),
                }
            }
        }
        if std::mem::take(&mut self.video_pick) {
            if let Some(e) = ctx.lib.songs.get(self.sel).cloned().filter(|e| !e.protected()) {
                let picked = rfd::FileDialog::new().add_filter("Video (H.264 MP4)", &crate::video::EXTS).set_title("Background video for this song").pick_file();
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
                return Some(Box::new(Editor::new(ctx, e, Difficulty::from_index(self.diff), s)));
            }
            self.loading = Some((load_async(&e), e.id.clone(), self.diff));
        }
        if std::mem::take(&mut self.back) {
            return Some(Box::new(super::title::Title::with_selection(ctx, 3)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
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
        draw::chamfer(Rect::new(lx - 20.0, top - 20.0, lw + 40.0, bottom - top + 40.0), 20.0, alpha(hex(0x0d0a1e), 0.82));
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
            draw::chamfer(r, 10.0, if on { dd.color() } else { alpha(hex(0x0d0a1e), 0.85) });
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
        draw::chamfer(r, 24.0, alpha(hex(0x0d0a1e), 0.98));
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
        draw::chamfer(tr, 12.0, alpha(mix(hex(0x161230), CORAL, nudge * 0.35), if over { 1.0 } else { 0.85 }));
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
        draw::chamfer(r, 22.0, alpha(hex(0x0d0a1e), 0.98));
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
        draw::chamfer(pr, 24.0, alpha(hex(0x0d0a1e), 0.97));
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

// ====================================================================== editor

#[derive(Clone)]
pub struct Editor {
    entry: SongEntry,
    diff: Difficulty,
    song: Arc<LoadedSong>,
    notes: Vec<Note>,
    undo: Vec<Vec<Note>>,
    redo: Vec<Vec<Note>>,
    sel: Vec<usize>,
    clip: Vec<Note>,
    cursor: f64,
    zoom: f32,
    snap: usize,
    kind: usize,
    x_snap: usize,
    speed_i: usize,
    playing: bool,
    metronome: bool,
    hits: bool,
    bpm_text: String,
    off_text: String,
    taps: Vec<f64>,
    dirty: bool,
    drag: Option<Drag>,
    status: Option<(String, f32)>,
    confirm_gen: f32,
    back: bool,
    test: bool,
    gen: bool,
    save: bool,
    last_sched: f64,
}

#[derive(Clone)]
enum Drag {
    Move { start: Vec2, orig: Vec<(usize, Note)> },
    Slide { idx: usize },
}

impl Editor {
    pub fn new(ctx: &mut Ctx, entry: SongEntry, diff: Difficulty, song: Arc<LoadedSong>) -> Editor {
        let notes = entry.load_chart(diff).map(|c| c.notes).unwrap_or_default();
        ctx.stage.set_colors(entry.accent(), entry.accent2());
        Editor {
            bpm_text: format!("{:.2}", entry.meta.bpm),
            off_text: format!("{:.3}", entry.meta.offset),
            entry,
            diff,
            song,
            notes,
            undo: Vec::new(),
            redo: Vec::new(),
            sel: Vec::new(),
            clip: Vec::new(),
            cursor: 0.0,
            zoom: 340.0,
            snap: 3,
            kind: 0,
            x_snap: 1,
            speed_i: 2,
            playing: false,
            metronome: false,
            hits: true,
            taps: Vec::new(),
            dirty: false,
            drag: None,
            status: None,
            confirm_gen: 0.0,
            back: false,
            test: false,
            gen: false,
            save: false,
            last_sched: -1.0,
        }
    }

    fn beat(&self) -> f64 {
        60.0 / self.entry.meta.bpm.max(30.0)
    }
    fn step(&self) -> f64 {
        self.beat() / SNAPS[self.snap] as f64
    }
    fn snap_t(&self, t: f64) -> f64 {
        let o = self.entry.meta.offset;
        let s = self.step();
        o + ((t - o) / s).round() * s
    }
    fn snap_x(&self, x: f32) -> f32 {
        let q = [0.0f32, 0.1, 0.25][self.x_snap];
        let x = x.clamp(-0.9, 0.9);
        if q > 0.0 {
            (x / q).round() * q
        } else {
            x
        }
    }
    fn speed(&self) -> f64 {
        [0.5, 0.75, 1.0][self.speed_i]
    }
    fn push_undo(&mut self) {
        self.undo.push(self.notes.clone());
        if self.undo.len() > 120 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }
    fn sort(&mut self) {
        let sel: Vec<Note> = self.sel.iter().filter_map(|&i| self.notes.get(i).copied()).collect();
        self.notes.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
        self.sel = sel.iter().filter_map(|n| self.notes.iter().position(|m| m == n)).collect();
    }
    fn say(&mut self, s: &str) {
        self.status = Some((s.to_string(), 2.2));
    }

    // Geometry --------------------------------------------------------
    fn lane(&self, g: &Gfx) -> (f32, f32, f32) {
        let x0 = g.vw * 0.26;
        let x1 = g.vw * 0.68;
        ((x0 + x1) / 2.0, (x1 - x0) / 2.0 * 0.92, g.vh - 170.0)
    }
    fn to_screen(&self, g: &Gfx, t: f64, x: f32) -> Vec2 {
        let (mid, half, jy) = self.lane(g);
        vec2(mid + x * half, jy - ((t - self.cursor) as f32) * self.zoom)
    }
    fn from_screen(&self, g: &Gfx, p: Vec2) -> (f64, f32) {
        let (mid, half, jy) = self.lane(g);
        (self.cursor + ((jy - p.y) / self.zoom) as f64, (p.x - mid) / half)
    }
    fn hit_test(&self, g: &Gfx, p: Vec2) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, n) in self.notes.iter().enumerate() {
            let s = self.to_screen(g, n.t, n.x);
            let d = (s - p).length();
            if d < 16.0 && best.map(|b| d < b.1).unwrap_or(true) {
                best = Some((i, d));
            }
        }
        best.map(|b| b.0)
    }

    fn stop(&mut self, ctx: &mut Ctx) {
        if self.playing {
            ctx.audio.stop_music(0.08);
            self.playing = false;
        }
    }

    fn play(&mut self, ctx: &mut Ctx) {
        ctx.audio.play_music(self.song.buffer.clone(), self.cursor.max(0.0), MusicOpts { volume: 1.0, fade_in: 0.02, loop_region: None, rate: self.speed(), seamless: false });
        ctx.audio.set_lowpass(22000.0, 0.0);
        self.playing = true;
        self.last_sched = self.cursor;
    }

    fn save_now(&mut self, ctx: &mut Ctx) {
        let mut c = Chart { difficulty: self.diff, level: 1, auto: false, notes: self.notes.clone(), captions: Vec::new(), end: None, author: "Custom".into() };
        if let Some(old) = self.entry.load_chart(self.diff) {
            c.captions = old.captions;
            c.end = old.end;
            if !old.author.is_empty() && old.author != "Custom" {
                c.author = old.author;
            }
        }
        c.sort();
        c.compute_level();
        let ok = c.save(&self.entry.chart_path(self.diff)).is_ok() && self.entry.save_meta().is_ok();
        if let Some(e) = ctx.lib.find_mut(&self.entry.id) {
            e.meta = self.entry.meta.clone();
            e.refresh_charts();
        }
        self.dirty = false;
        self.say(if ok { "SAVED" } else { "SAVE FAILED" });
        ctx.play(if ok { Sfx::UiSelect } else { Sfx::UiError });
    }

    fn snapshot_for_test(&self) -> Editor {
        let mut e = self.clone();
        e.playing = false;
        e.drag = None;
        e
    }
}

impl Scene for Editor {
    fn name(&self) -> &'static str {
        "editor"
    }

    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        let dt = ctx.dt;
        if let Some((_, t)) = &mut self.status {
            *t -= dt;
            if *t <= 0.0 {
                self.status = None;
            }
        }
        self.confirm_gen = (self.confirm_gen - dt).max(0.0);
        let cmd = is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper) || is_key_down(KeyCode::LeftControl);
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let typing = ctx.ui.typing();

        // Transport.
        if self.playing {
            if let Some(t) = ctx.audio.music_time() {
                self.cursor = t;
            } else {
                self.cursor += dt as f64 * self.speed();
            }
            // Schedule metronome + hit ticks a little ahead (sample accurate).
            let ahead = self.cursor + 0.25;
            if self.metronome {
                let o = self.entry.meta.offset;
                let b = self.beat();
                let mut k = ((self.last_sched - o) / b).floor() as i64 + 1;
                loop {
                    let bt = o + k as f64 * b;
                    if bt > ahead {
                        break;
                    }
                    if bt > self.last_sched {
                        let s = if k.rem_euclid(4) == 0 { Sfx::MetroAccent } else { Sfx::Metro };
                        ctx.sfx.play_at(&mut ctx.audio, s, 0.8, bt);
                    }
                    k += 1;
                }
            }
            if self.hits {
                for n in &self.notes {
                    if n.t > self.last_sched && n.t <= ahead && n.kind != NoteKind::Spike {
                        let s = if n.kind == NoteKind::Chain { Sfx::HitSoft } else { Sfx::Hit };
                        ctx.sfx.play_tool_at(&mut ctx.audio, s, 0.8, n.t);
                    }
                }
            }
            self.last_sched = self.last_sched.max(ahead);
            if self.cursor >= self.song.buffer.duration() {
                self.stop(ctx);
            }
        }
        if !typing {
            if is_key_pressed(KeyCode::Space) {
                if self.playing {
                    self.stop(ctx);
                    self.cursor = self.snap_t(self.cursor);
                } else {
                    self.play(ctx);
                }
            }
            // Wheel: scroll (snapped) or zoom.
            let w = ctx.ui.wheel;
            if w != 0.0 && ctx.ui.mouse.x < ctx.gfx.vw * 0.74 {
                if cmd {
                    self.zoom = (self.zoom * if w > 0.0 { 1.12 } else { 1.0 / 1.12 }).clamp(80.0, 1400.0);
                } else if !self.playing {
                    let dir = if w > 0.0 { 1.0 } else { -1.0 };
                    self.cursor = (self.snap_t(self.cursor) + dir * self.step()).max(0.0);
                }
            }
            if !self.playing {
                if is_key_pressed(KeyCode::Up) && !shift && self.sel.is_empty() {
                    self.cursor = self.snap_t(self.cursor) + self.step();
                }
                if is_key_pressed(KeyCode::Down) && !shift && self.sel.is_empty() {
                    self.cursor = (self.snap_t(self.cursor) - self.step()).max(0.0);
                }
            }
            let keys = [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6, KeyCode::Key7, KeyCode::Key8, KeyCode::Key9];
            for (i, key) in keys.iter().enumerate() {
                if is_key_pressed(*key) {
                    self.kind = i;
                    ctx.play(Sfx::UiToggle);
                }
            }
            if is_key_pressed(KeyCode::G) && !cmd {
                self.snap = (self.snap + 1) % SNAPS.len();
            }
            if is_key_pressed(KeyCode::M) {
                self.metronome = !self.metronome;
            }
            // Selection edits.
            if !self.sel.is_empty() {
                let dx = if is_key_pressed(KeyCode::Right) { 1.0 } else if is_key_pressed(KeyCode::Left) { -1.0 } else { 0.0 };
                let dtq = if shift && is_key_pressed(KeyCode::Up) { 1.0 } else if shift && is_key_pressed(KeyCode::Down) { -1.0 } else { 0.0 };
                if dx != 0.0 || dtq != 0.0 {
                    self.push_undo();
                    let step = self.step();
                    for &i in &self.sel {
                        let n = &mut self.notes[i];
                        n.x = (n.x + dx * if shift { 0.2 } else { 0.05 }).clamp(-0.9, 0.9);
                        n.t = (n.t + dtq * step).max(0.0);
                        if let Some(et) = n.end_t.as_mut() {
                            *et += dtq * step;
                        }
                    }
                    self.sort();
                }
                if is_key_pressed(KeyCode::H) {
                    self.push_undo();
                    for &i in &self.sel {
                        let n = &mut self.notes[i];
                        n.x = -n.x;
                        n.end_x = n.end_x.map(|v| -v);
                    }
                }
                if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) {
                    self.push_undo();
                    let mut sel = self.sel.clone();
                    sel.sort_unstable_by(|a, b| b.cmp(a));
                    for i in sel {
                        if i < self.notes.len() {
                            self.notes.remove(i);
                        }
                    }
                    self.sel.clear();
                    ctx.play(Sfx::Remove);
                }
                if is_key_pressed(KeyCode::T) {
                    self.push_undo();
                    let k = KINDS[self.kind].0;
                    for &i in &self.sel {
                        self.notes[i].kind = k;
                        if k != NoteKind::Slide {
                            self.notes[i].end_t = None;
                            self.notes[i].end_x = None;
                        }
                    }
                }
            }
            if cmd && is_key_pressed(KeyCode::A) {
                self.sel = (0..self.notes.len()).collect();
            }
            if is_key_pressed(KeyCode::Escape) && !self.sel.is_empty() {
                self.sel.clear();
            } else if is_key_pressed(KeyCode::Escape) {
                self.back = true;
            }
            if cmd && is_key_pressed(KeyCode::C) && !self.sel.is_empty() {
                let t0 = self.sel.iter().map(|&i| self.notes[i].t).fold(f64::MAX, f64::min);
                self.clip = self.sel.iter().map(|&i| {
                    let mut n = self.notes[i];
                    n.t -= t0;
                    n.end_t = n.end_t.map(|v| v - t0);
                    n
                }).collect();
                self.say("COPIED");
            }
            if cmd && is_key_pressed(KeyCode::V) && !self.clip.is_empty() {
                self.push_undo();
                let base = self.snap_t(self.cursor);
                let pasted: Vec<Note> = self.clip.iter().map(|n| {
                    let mut m = *n;
                    m.t += base;
                    m.end_t = m.end_t.map(|v| v + base);
                    m
                }).collect();
                self.notes.extend(pasted.iter().copied());
                self.notes.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
                self.sel = pasted.iter().filter_map(|p| self.notes.iter().position(|n| n == p)).collect();
                ctx.play(Sfx::Place);
            }
            if cmd && is_key_pressed(KeyCode::Z) {
                if shift {
                    if let Some(n) = self.redo.pop() {
                        self.undo.push(std::mem::replace(&mut self.notes, n));
                        self.sel.clear();
                    }
                } else if let Some(n) = self.undo.pop() {
                    self.redo.push(std::mem::replace(&mut self.notes, n));
                    self.sel.clear();
                }
            }
            if cmd && is_key_pressed(KeyCode::S) {
                self.save = true;
            }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Tab) {
                self.test = true;
            }
            if is_key_pressed(KeyCode::B) {
                // Tap tempo.
                let now = get_time();
                self.taps.retain(|t| now - t < 3.0);
                self.taps.push(now);
                if self.taps.len() >= 4 {
                    let span = self.taps.last().unwrap() - self.taps[0];
                    let bpm = 60.0 * (self.taps.len() - 1) as f64 / span;
                    self.bpm_text = format!("{:.1}", bpm);
                    self.say(&format!("TAP TEMPO {:.1} BPM - PRESS ENTER IN THE BPM FIELD TO APPLY", bpm));
                }
            }
        }

        if std::mem::take(&mut self.save) {
            self.save_now(ctx);
        }
        if std::mem::take(&mut self.gen) {
            if self.confirm_gen > 0.0 || self.notes.is_empty() {
                self.push_undo();
                let c = generate(&self.song.analysis, self.entry.meta.bpm, self.entry.meta.offset, self.diff, &self.entry.id);
                self.notes = c.notes;
                self.sel.clear();
                self.confirm_gen = 0.0;
                self.say("GENERATED - CMD+Z TO UNDO");
            } else {
                self.confirm_gen = 2.0;
                self.say("CLICK AGAIN TO REPLACE THIS CHART");
            }
        }
        if std::mem::take(&mut self.test) {
            self.stop(ctx);
            let chart = Chart { difficulty: self.diff, level: rate_notes(&self.notes, self.diff), auto: false, notes: self.notes.clone(), captions: Vec::new(), end: None, author: String::new() };
            let start = (self.cursor - 2.0).max(0.0);
            let back = self.snapshot_for_test();
            return Some(Box::new(Game::new(
                ctx,
                Launch { entry: self.entry.clone(), diff: self.diff, chart, song: self.song.clone(), mods: Mods { no_fail: true, ..Default::default() }, start_at: start, return_to: Some(Box::new(back)), tutorial: false },
            )));
        }
        if std::mem::take(&mut self.back) {
            self.stop(ctx);
            if self.dirty {
                self.save_now(ctx);
            }
            return Some(Box::new(EditorHub::new(ctx)));
        }
        None
    }

    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = super::menu_look(ctx, 2);
        ctx.stage.draw(&ctx.gfx, &StageDim::dim(look));
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let acc = self.entry.accent();
        let acc2 = self.entry.accent2();
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let (mid, half, jy) = self.lane(&ctx.gfx);
        let lane = Rect::new(mid - half / 0.92, 96.0, half / 0.92 * 2.0, vh - 96.0);

        // ------------------------------------------------ mouse in the lane
        let m = ctx.ui.mouse;
        let in_lane = lane.contains(m) && m.y < vh - 60.0 && !ctx.ui.typing();
        if in_lane && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            if let Some(i) = self.hit_test(&ctx.gfx, m) {
                if shift {
                    if let Some(p) = self.sel.iter().position(|&s| s == i) {
                        self.sel.remove(p);
                    } else {
                        self.sel.push(i);
                    }
                } else if !self.sel.contains(&i) {
                    self.sel = vec![i];
                }
                self.push_undo();
                self.drag = Some(Drag::Move { start: m, orig: self.sel.iter().map(|&k| (k, self.notes[k])).collect() });
            } else {
                let (t, x) = self.from_screen(&ctx.gfx, m);
                let t = self.snap_t(t).max(0.0);
                let x = self.snap_x(x);
                let kind = KINDS[self.kind].0;
                self.push_undo();
                let mut n = Note::new(t, x, kind);
                if kind == NoteKind::Slide {
                    n.end_t = Some(t + self.beat());
                    n.end_x = Some(x);
                }
                self.notes.push(n);
                self.notes.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
                let idx = self.notes.iter().position(|q| *q == n).unwrap_or(0);
                self.sel = vec![idx];
                if kind == NoteKind::Slide {
                    self.drag = Some(Drag::Slide { idx });
                }
                ctx.ui.sounds.push(Sfx::Place);
            }
        }
        if in_lane && ctx.ui.rpressed {
            if let Some(i) = self.hit_test(&ctx.gfx, m) {
                self.push_undo();
                self.notes.remove(i);
                self.sel.clear();
                ctx.ui.sounds.push(Sfx::Remove);
            }
        }
        if let Some(d) = self.drag.clone() {
            if ctx.ui.down {
                match d {
                    Drag::Move { start, orig } => {
                        let dt = ((start.y - m.y) / self.zoom) as f64;
                        let dx = (m.x - start.x) / half;
                        let step = self.step();
                        let dtq = (dt / step).round() * step;
                        for (i, n0) in &orig {
                            if let Some(n) = self.notes.get_mut(*i) {
                                n.t = (n0.t + dtq).max(0.0);
                                n.x = (n0.x + dx).clamp(-0.9, 0.9);
                                n.end_t = n0.end_t.map(|v| v + dtq);
                                n.end_x = n0.end_x.map(|v| (v + dx).clamp(-0.9, 0.9));
                            }
                        }
                    }
                    Drag::Slide { idx } => {
                        let (t, x) = self.from_screen(&ctx.gfx, m);
                        let x = self.snap_x(x);
                        let snapped = self.snap_t(t);
                        let step = self.step();
                        if let Some(n) = self.notes.get_mut(idx) {
                            n.end_t = Some(snapped.max(n.t + step));
                            n.end_x = Some(x);
                        }
                    }
                }
            } else {
                self.drag = None;
                self.sort();
            }
        }

        let g = &ctx.gfx;
        // ------------------------------------------------ lane + grid
        draw_rectangle(lane.x, lane.y, lane.w, lane.h, alpha(hex(0x07060f), 0.86));
        let t_top = self.cursor + ((jy - lane.y) / self.zoom) as f64;
        let t_bot = self.cursor - ((vh - jy) / self.zoom) as f64;
        // Waveform strip on the left of the lane.
        let a = &self.song.analysis;
        let wx = lane.x - 130.0;
        draw_rectangle(wx, lane.y, 120.0, lane.h, alpha(hex(0x07060f), 0.7));
        let mut y = lane.y;
        while y < vh {
            let t0 = self.cursor + ((jy - y) / self.zoom) as f64;
            let t1 = self.cursor + ((jy - y - 3.0) / self.zoom) as f64;
            let p = a.peak_range(t1.max(0.0), t0.max(0.0));
            let w = p * 110.0;
            draw_rectangle(wx + 60.0 - w / 2.0, y, w, 2.0, alpha(acc, 0.65));
            y += 3.0;
        }
        // Grid.
        let o = self.entry.meta.offset;
        let step = self.step();
        let k0 = ((t_bot - o) / step).floor() as i64;
        let k1 = ((t_top - o) / step).ceil() as i64;
        let per_beat = SNAPS[self.snap] as i64;
        for k in k0..=k1 {
            let t = o + k as f64 * step;
            let y = self.to_screen(g, t, 0.0).y;
            if y < lane.y || y > vh {
                continue;
            }
            let is_beat = k.rem_euclid(per_beat) == 0;
            let beat_i = k.div_euclid(per_beat);
            let is_bar = is_beat && beat_i.rem_euclid(4) == 0;
            let (th, al) = if is_bar { (2.5, 0.6) } else if is_beat { (1.5, 0.3) } else { (1.0, 0.1) };
            draw_line(lane.x, y, lane.x + lane.w, y, th, alpha(if is_bar { acc } else { WHITE }, al));
            if is_bar {
                draw::text_t(g, F::Mono, &format!("{}", beat_i / 4), lane.x - 146.0, y, 14.0, 0.0, alpha(acc, 0.8), Align::Right);
            }
        }
        for k in -4..=4 {
            let x = mid + k as f32 * 0.25 * half;
            draw_line(x, lane.y, x, vh, 1.0, alpha(WHITE, if k == 0 { 0.12 } else { 0.05 }));
        }
        // Judgement line (cursor).
        draw_line(lane.x - 140.0, jy, lane.x + lane.w, jy, 3.0, alpha(WHITE, 0.9));
        draw::text_t(g, F::Mono, &fmt_time(self.cursor), lane.x + lane.w + 10.0, jy, 16.0, 0.0, WHITE, Align::Left);

        // ------------------------------------------------ notes
        // Movement path.
        let mut prev: Option<Vec2> = None;
        for n in &self.notes {
            if n.t < t_bot - 1.0 || n.t > t_top + 1.0 || n.kind == NoteKind::Spike {
                continue;
            }
            let p = self.to_screen(g, n.t, n.x);
            if let Some(q) = prev {
                draw_line(q.x, q.y, p.x, p.y, 1.5, alpha(WHITE, 0.15));
            }
            prev = Some(match (n.end_t, n.end_x) {
                (Some(et), Some(ex)) => self.to_screen(g, et, ex),
                _ => p,
            });
        }
        for (i, n) in self.notes.iter().enumerate() {
            if n.t < t_bot - 2.0 || n.end().max(n.t) < t_bot - 0.1 || n.t > t_top + 0.1 {
                continue;
            }
            let p = self.to_screen(g, n.t, n.x);
            let col = kind_color(n.kind, acc, acc2);
            let selected = self.sel.contains(&i);
            if let (Some(et), Some(_)) = (n.end_t, n.end_x) {
                let steps = 16;
                let mut pts = Vec::new();
                for s in 0..=steps {
                    let tt = n.t + (et - n.t) * s as f64 / steps as f64;
                    pts.push(self.to_screen(g, tt, n.slide_x(tt)));
                }
                let ws = vec![10.0; pts.len()];
                let cs = vec![alpha(col, 0.35); pts.len()];
                draw::ribbon(&pts, &ws, &cs);
                let e = *pts.last().unwrap();
                draw::ring(e, 8.0, 2.5, col, 20);
            }
            let r = match n.kind {
                NoteKind::Chain => 6.0,
                NoteKind::Smash => 13.0,
                _ => 11.0,
            };
            if selected {
                draw::ring(p, r + 7.0, 2.5, WHITE, 24);
            }
            match n.kind {
                NoteKind::Smash => draw::diamond(p, r + 2.0, col),
                NoteKind::Spike => {
                    draw::disc(p, r, hex(0x22060c), 20);
                    draw_line(p.x - r, p.y - r, p.x + r, p.y + r, 3.0, col);
                    draw_line(p.x - r, p.y + r, p.x + r, p.y - r, 3.0, col);
                }
                NoteKind::Curve => {
                    draw::disc(p, r, col, 20);
                    draw::arc(p, r + 4.0, 2.0, -1.2, 1.2, WHITE, 12);
                }
                NoteKind::Prism => {
                    let pts: Vec<Vec2> = (0..6).map(|k| p + Vec2::from_angle(k as f32 * std::f32::consts::TAU / 6.0) * (r + 2.0)).collect();
                    draw::poly(&pts, col);
                    for k in 0..6 {
                        let (a, b) = (pts[k], pts[(k + 1) % 6]);
                        draw_line(a.x, a.y, b.x, b.y, 2.0, hsv(k as f32 / 6.0, 0.7, 1.0));
                    }
                }
                NoteKind::Comet => {
                    draw::disc(p, r + 1.0, col, 20);
                    draw_triangle(p + vec2(-r * 0.7, -r * 0.7), p + vec2(r * 0.7, -r * 0.7), p + vec2(0.0, -r * 3.2), alpha(col, 0.6));
                }
                NoteKind::Eclipse => {
                    draw::disc(p, r + 4.0, col, 24);
                    draw::disc(p, r, hex(0x040208), 24);
                }
                _ => draw::disc(p, r, col, 20),
            }
        }
        // Ghost preview of the next placement.
        if in_lane && self.drag.is_none() && self.hit_test(g, m).is_none() {
            let (t, x) = self.from_screen(g, m);
            let gp = self.to_screen(g, self.snap_t(t), self.snap_x(x));
            draw::ring(gp, 11.0, 2.0, alpha(kind_color(KINDS[self.kind].0, acc, acc2), 0.7), 20);
        }

        // ------------------------------------------------ top bar
        draw_rectangle(0.0, 0.0, vw, 88.0, alpha(hex(0x0b0918), 0.95));
        draw_rectangle(0.0, 88.0, vw, 2.0, alpha(acc, 0.6));
        let title = draw::fit(g, F::Hero, &self.entry.meta.title.to_uppercase(), 30.0, 0.0, 420.0);
        draw::text_t(g, F::Hero, &title, 200.0, 34.0, 30.0, 0.0, WHITE, Align::Left);
        draw::text_t(g, F::UiBold, &self.entry.meta.artist.to_uppercase(), 202.0, 64.0, 14.0, 0.2, TEXT_DIM, Align::Left);
        let mut diff_click = None;
        for d in 0..4 {
            let dd = Difficulty::from_index(d);
            let r = Rect::new(660.0 + d as f32 * 118.0, 22.0, 108.0, 44.0);
            let on = dd == self.diff;
            if r.contains(m) && ctx.ui.pressed && !ctx.ui.consumed && !on {
                ctx.ui.consumed = true;
                diff_click = Some(dd);
            }
            draw::skew(r, 10.0, if on { dd.color() } else { alpha(hex(0x16122e), 1.0) });
            draw::text_t(g, F::HeroB, dd.name(), r.x + r.w / 2.0 + 5.0, r.y + 22.0, 16.0, 0.04, if on { BG0 } else { dd.color() }, Align::Center);
        }
        // BPM + offset fields.
        let bx = 1160.0;
        let bpm_commit = ctx.ui.text_field(g, "bpm", Rect::new(bx, 34.0, 130.0, 44.0), "BPM", &mut self.bpm_text, true);
        let off_commit = ctx.ui.text_field(g, "off", Rect::new(bx + 150.0, 34.0, 140.0, 44.0), "OFFSET (S)", &mut self.off_text, true);
        if bpm_commit {
            if let Ok(v) = self.bpm_text.trim().parse::<f64>() {
                if (30.0..=400.0).contains(&v) {
                    self.entry.meta.bpm = v;
                    self.dirty = true;
                }
            }
            self.bpm_text = format!("{:.2}", self.entry.meta.bpm);
        }
        if off_commit {
            if let Ok(v) = self.off_text.trim().parse::<f64>() {
                self.entry.meta.offset = v.max(0.0);
                self.dirty = true;
            }
            self.off_text = format!("{:.3}", self.entry.meta.offset);
        }

        // ------------------------------------------------ right panel
        let px = lane.x + lane.w + 120.0;
        let pw = vw - px - 40.0;
        let mut y = 130.0;
        draw::chamfer(Rect::new(px - 20.0, y - 20.0, pw + 40.0, vh - y - 60.0), 18.0, alpha(hex(0x0d0a1e), 0.86));
        ui::header(g, px, y, pw, "NOTE TYPE", acc);
        y += 26.0;
        let mut kind_click = None;
        for (i, (k, name)) in KINDS.iter().enumerate() {
            let col = kind_color(*k, acc, acc2);
            let r = Rect::new(px + (i % 2) as f32 * (pw / 2.0 + 4.0), y + (i / 2) as f32 * 52.0, pw / 2.0 - 4.0, 44.0);
            if r.contains(m) && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                kind_click = Some(i);
            }
            let on = i == self.kind;
            draw::chamfer(r, 8.0, if on { alpha(col, 0.9) } else { alpha(hex(0x16122e), 1.0) });
            draw::text_t(g, F::UiBold, &format!("{}  {}", i + 1, name), r.x + 14.0, r.y + 22.0, 16.0, 0.1, if on { BG0 } else { col }, Align::Left);
        }
        y += 5.0 * 52.0 + 24.0;
        ui::header(g, px, y, pw, "GRID", acc);
        y += 18.0;
        let snap_names = ["1/1", "1/2", "1/3", "1/4", "1/6", "1/8"];
        let mut snap = self.snap;
        ctx.ui.cycle(g, "snap", Rect::new(px, y, pw, 48.0), "SNAP  (G)", &snap_names, &mut snap);
        self.snap = snap;
        y += 58.0;
        let mut xs = self.x_snap;
        ctx.ui.cycle(g, "xsnap", Rect::new(px, y, pw, 48.0), "X GRID", &["FREE", "0.1", "0.25"], &mut xs);
        self.x_snap = xs;
        y += 58.0;
        let mut sp = self.speed_i;
        if ctx.ui.cycle(g, "speed", Rect::new(px, y, pw, 48.0), "SPEED", &["50%", "75%", "100%"], &mut sp) {
            self.speed_i = sp;
            if self.playing {
                ctx.audio.set_music_rate(self.speed(), 0.05);
            }
        }
        y += 58.0;
        ctx.ui.toggle(g, "metro", Rect::new(px, y, pw, 48.0), "METRONOME (M)", &mut self.metronome);
        y += 58.0;
        ctx.ui.toggle(g, "ehits", Rect::new(px, y, pw, 48.0), "HIT SOUNDS", &mut self.hits);
        y += 70.0;
        let bw = pw / 2.0 - 6.0;
        if ctx.ui.button(g, "gen", Rect::new(px, y, bw, 50.0), if self.confirm_gen > 0.0 { "SURE?" } else { "AUTO-GEN" }, false) {
            self.gen = true;
        }
        if ctx.ui.button(g, "save", Rect::new(px + bw + 12.0, y, bw, 50.0), if self.dirty { "SAVE *" } else { "SAVE" }, false) {
            self.save = true;
        }
        y += 66.0;
        if ctx.ui.button(g, "test", Rect::new(px, y, pw, 56.0), "TEST FROM HERE", true) {
            self.test = true;
        }
        y += 80.0;
        // Stats.
        let lvl = rate_notes(&self.notes, self.diff);
        let dur = self.song.buffer.duration().max(1.0);
        draw::text_t(g, F::UiBold, &format!("{} NOTES   ·   {:.2} NPS   ·   LV.{}", self.notes.len(), self.notes.len() as f64 / dur, lvl), px, y, 15.0, 0.1, TEXT, Align::Left);

        // ------------------------------------------------ bottom scrubber
        let sb = Rect::new(lane.x - 130.0, vh - 46.0, lane.w + 130.0, 20.0);
        draw_rectangle(sb.x, sb.y, sb.w, sb.h, alpha(hex(0x0d0a1e), 0.95));
        let bins = 120;
        let mut dens = vec![0u32; bins];
        for n in &self.notes {
            let b = ((n.t / dur) * bins as f64) as usize;
            if b < bins {
                dens[b] += 1;
            }
        }
        let maxd = *dens.iter().max().unwrap_or(&1).max(&1) as f32;
        for (i, d) in dens.iter().enumerate() {
            let h = *d as f32 / maxd * sb.h;
            draw_rectangle(sb.x + i as f32 * sb.w / bins as f32, sb.y + sb.h - h, sb.w / bins as f32 - 1.0, h, alpha(acc, 0.6));
        }
        let cx = sb.x + (self.cursor / dur) as f32 * sb.w;
        draw_rectangle(cx - 1.5, sb.y - 4.0, 3.0, sb.h + 8.0, WHITE);
        if sb.contains(m) && ctx.ui.down && self.drag.is_none() {
            let k = ((m.x - sb.x) / sb.w).clamp(0.0, 1.0) as f64;
            self.cursor = k * dur;
            if self.playing {
                self.play(ctx);
            }
        }

        // ------------------------------------------------ status + help
        let g = &ctx.gfx;
        if let Some((s, t)) = &self.status {
            let a = t.min(1.0);
            let w = draw::measure(g, F::UiBold, s, 16.0, 0.14) + 40.0;
            let r = Rect::new(mid - w / 2.0, 110.0, w, 40.0);
            draw::chamfer(r, 8.0, alpha(hex(0x0d0a1e), 0.95 * a));
            draw::chamfer_line(r, 8.0, 1.5, alpha(acc, a));
            draw::text_t(g, F::UiBold, s, mid, 130.0, 16.0, 0.14, alpha(WHITE, a), Align::Center);
        }
        let help = [
            "CLICK place · DRAG move · RIGHT-CLICK delete",
            "SPACE play · WHEEL scroll · CMD+WHEEL zoom",
            "1-6 type · T retype · H mirror · ← → nudge",
            "CMD+Z undo · CMD+C/V copy/paste · B tap tempo",
            "ENTER test · CMD+S save · ESC back",
        ];
        for (i, h) in help.iter().enumerate() {
            draw::text_t(g, F::Ui, h, px, vh - 200.0 + i as f32 * 24.0, 14.0, 0.04, TEXT_DIM, Align::Left);
        }
        if ui::esc_back(&mut ctx.ui, &ctx.gfx, "BACK") {
            self.back = true;
        }

        // Deferred clicks.
        if let Some(i) = kind_click {
            self.kind = i;
            ctx.ui.sounds.push(Sfx::UiToggle);
        }
        if let Some(d) = diff_click {
            if self.dirty {
                self.save_now(ctx);
            }
            self.diff = d;
            self.notes = self.entry.load_chart(d).map(|c| c.notes).unwrap_or_default();
            self.undo.clear();
            self.redo.clear();
            self.sel.clear();
            self.dirty = false;
            ctx.ui.sounds.push(Sfx::UiToggle);
        }
    }
}

/// Dimmed stage look so the editing surface stays calm.
struct StageDim;
impl StageDim {
    fn dim(mut l: crate::gfx::stage::StageLook) -> crate::gfx::stage::StageLook {
        l.lights *= 0.5;
        l
    }
}
