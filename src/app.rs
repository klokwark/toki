//! Shared application context, scene plumbing, menu music and transitions.

use std::collections::HashMap;
use std::sync::Arc;

use macroquad::prelude::*;

use crate::analysis::{Analysis, BANDS};
use crate::audio::{Audio, MusicOpts};
use crate::fx::Fx;
use crate::gfx::draw;
use crate::gfx::stage::Stage;
use crate::gfx::{cover, Gfx};
use crate::settings::{Scores, Settings};
use crate::sfx::{Sfx, SfxBank};
use crate::song::{load_preview_async, Library, LoadedSong, Preview, SongEntry};
use std::sync::mpsc::Receiver;
use crate::ui::theme::*;
use crate::ui::Ui;
use crate::util::*;

pub trait Scene {
    /// Return Some(next) to transition to another scene.
    fn update(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>>;
    /// World layer (bloom + post FX). Default: the menu stage.
    fn draw_bg(&mut self, ctx: &mut Ctx) {
        let look = crate::scenes::menu_look(ctx, 3);
        ctx.stage.draw(&ctx.gfx, &look);
    }
    /// Crisp UI layer drawn at native resolution on top.
    fn draw(&mut self, ctx: &mut Ctx);
    /// Scenes that manage their own cursor (gameplay) return false.
    fn show_cursor(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str;
    /// Phones held upright: where this screen's landscape layout splits into the two stacked
    /// columns (a fraction of the width), or None to use the upright layout (see mobile.rs).
    fn portrait_split(&self) -> Option<(f32, f32)> {
        crate::mobile::split_for(self.name())
    }
    /// Phones: the app was in the background (the song should wait in its pause menu).
    fn app_resumed(&mut self, _ctx: &mut Ctx) {}
    /// Desktop: the window lost focus (Alt+Tab, Cmd+Tab, a click elsewhere) and the player wants
    /// songs to pause then (Settings → GAMEPLAY).
    fn focus_lost(&mut self, _ctx: &mut Ctx) {}
    /// A tool call from Claude (src/mcp/): the scene runs it, or hands it back for the app.
    fn mcp_call(&mut self, _ctx: &mut Ctx, call: crate::mcp::Call) -> Option<crate::mcp::Call> {
        Some(call)
    }
    /// Phones: this screen has its own touch layout (drawn on the phone canvas, Gfx::mobile_ui;
    /// building blocks in scenes/mui.rs).
    fn mobile_ui(&self) -> bool {
        false
    }
    /// Current song time, for scenes that play one, or a scene's own clock (the Builder's
    /// loading screen): QA screenshots at exact moments (`TOKI_SHOT_AT`).
    fn song_time(&self) -> Option<f64> {
        None
    }
    /// What Discord shows for this screen (src/presence.rs). By default from the scene name.
    fn presence(&self, _ctx: &Ctx) -> Option<crate::presence::State> {
        crate::presence::State::for_scene(self.name())
    }
}

#[derive(Clone, Copy, Default)]
pub struct Beat {
    /// Continuous beat counter.
    pub pos: f64,
    /// 1.0 on the beat decaying to 0.
    pub pulse: f32,
    pub energy: f32,
    pub playing: bool,
}

pub struct MenuMusic {
    pub song_id: Option<String>,
    /// Preview we want playing as soon as its clip is decoded.
    pub pending: Option<String>,
    loading: Vec<(String, Receiver<Result<Preview, String>>)>,
    previews: Vec<Arc<Preview>>,
    /// Song time of music position 0 (clip previews start mid-song).
    pub time_base: f64,
    /// The loop that plays, in song time (start, end): the top bar's progress runs through it.
    pub span: (f64, f64),
    pub bpm: f64,
    pub offset: f64,
    pub analysis: Option<Arc<Analysis>>,
    pub spectrum: [f32; BANDS],
    pub title: String,
    pub artist: String,
}

pub struct Transition {
    pub t: f32,
    pub active: bool,
    pending: Option<Box<dyn Scene>>,
    swapped: bool,
    pub color: Color,
    /// A plain fade through the editor's matte black instead of the wipe (`Ctx::go_quiet`).
    quiet: bool,
    /// Between menus: the screens slide (1 = deeper, -1 = back) instead of the wipe.
    slide: f32,
    /// From a menu into a song: a quick warp toward the world instead of the wipe.
    fly: bool,
}

impl Transition {
    /// The outgoing scene is still on screen, being covered (it already handed over its next).
    pub fn covering(&self) -> bool {
        self.active && !self.swapped
    }
}

pub struct Ctx {
    pub gfx: Gfx,
    pub audio: Audio,
    pub sfx: SfxBank,
    pub settings: Settings,
    pub scores: Scores,
    pub lib: Library,
    pub ui: Ui,
    pub stage: Stage,
    pub fx: Fx,
    pub time: f32,
    pub dt: f32,
    pub cache: Vec<Arc<LoadedSong>>,
    covers: HashMap<String, Texture2D>,
    /// Offscreen targets backing generated covers (must outlive their render pass).
    cover_rts: Vec<RenderTarget>,
    cover_queue: Vec<String>,
    pub music: MenuMusic,
    pub quit: bool,
    pub transition: Transition,
    /// Time scale for the effects this frame (set by the scene, reset every frame).
    pub fx_scale: f32,
    /// PLAY ALL: the songs still to come (ids) and how many the list had.
    pub play_queue: std::collections::VecDeque<String>,
    pub queue_total: usize,
    /// The menus' shared frame (scenes/shell.rs).
    pub shell: crate::scenes::shell::Shell,
    /// The menus' live level backdrop (scenes/world.rs).
    pub menu_world: Option<crate::scenes::world::MenuWorld>,
    pub fps_avg: f32,
    pub frame: u64,
    /// Video export: fixed 60 fps steps, offline audio.
    pub recording: bool,
    /// Frame rate of the fixed recording clock (`TOKI_REC_FPS`, default 60).
    pub rec_fps: f64,
    /// tokigame.com session.
    pub account: crate::online::Account,
    /// Online features: catalog, leaderboards, score queue, images.
    pub online: crate::online::Online,
    /// Self-updater (asks tokigame.com).
    pub updater: crate::update::Updater,
    /// Developer console (Cmd/Ctrl+Shift+D, F12).
    pub dev: crate::dev::DevConsole,
    /// (studio catalog rev, library rev) the song tags were last applied at.
    tags_at: (u64, u64),
    /// The loading loop (PLAY -> READY), rendered / loaded once on a worker thread.
    loading_music: Option<Arc<crate::audio::SoundBuffer>>,
    loading_music_rx: Option<Receiver<Arc<crate::audio::SoundBuffer>>>,
    /// Discord Rich Presence (src/presence.rs).
    pub presence: crate::presence::Presence,
}

/// `MenuMusic::song_id` while the loading loop plays (any song's preview replaces it).
pub const LOADING_MUSIC: &str = "__loading_loop__";

impl Ctx {
    pub fn new() -> Ctx {
        let settings = Settings::load();
        crate::i18n::apply(&settings.language);
        let audio = Audio::with_device(&settings.audio_device);
        let sfx = SfxBank::new(audio.out_rate).with_hit_pack(&settings.hit_pack);
        let gfx = Gfx::new();
        let mut ctx = Ctx {
            gfx,
            audio,
            sfx,
            settings,
            scores: Scores::load(),
            lib: Library::new(),
            ui: Ui::new(),
            stage: Stage::new(),
            fx: Fx::new(),
            time: 0.0,
            dt: 1.0 / 60.0,
            cache: Vec::new(),
            covers: HashMap::new(),
            cover_rts: Vec::new(),
            cover_queue: Vec::new(),
            music: MenuMusic {
                song_id: None,
                pending: None,
                loading: Vec::new(),
                previews: Vec::new(),
                time_base: 0.0,
                span: (0.0, 1.0),
                bpm: 120.0,
                offset: 0.0,
                analysis: None,
                spectrum: [0.0; BANDS],
                title: String::new(),
                artist: String::new(),
            },
            quit: false,
            fx_scale: 1.0,
            play_queue: std::collections::VecDeque::new(),
            queue_total: 0,
            transition: Transition { t: 0.0, active: false, pending: None, swapped: false, color: IRIS, quiet: false, slide: 0.0, fly: false },
            shell: Default::default(),
            menu_world: None,
            fps_avg: 60.0,
            frame: 0,
            recording: false,
            rec_fps: 60.0,
            account: crate::online::Account::new(),
            online: crate::online::Online::new(),
            updater: crate::update::Updater::new(),
            dev: Default::default(),
            tags_at: (0, 0),
            loading_music: None,
            loading_music_rx: None,
            presence: crate::presence::Presence::new(),
        };
        ctx.apply_settings();
        ctx
    }

    pub fn apply_settings(&mut self) {
        let s = &self.settings;
        self.audio.set_volumes(s.master_volume, s.music_volume, s.sfx_volume);
        self.gfx.bloom_enabled = s.bloom;
        self.fx.quality = s.effects;
        self.fx.shake_scale = s.screen_shake;
        self.gfx.world_cap = s.render_cap.clamp(540, 2160) as f32;
        self.gfx.msaa = crate::settings::world_msaa(s);
        self.gfx.fxaa = s.antialias && std::env::var("TOKI_FXAA").map(|v| v != "0").unwrap_or(true);
    }

    pub fn play(&self, s: Sfx) {
        self.sfx.play(&self.audio, s, 1.0);
    }

    pub fn play_v(&self, s: Sfx, vol: f32) {
        self.sfx.play(&self.audio, s, vol);
    }

    /// The hover tick for item `index` of a list (0 for a lone widget): it climbs a gentle
    /// scale with the index (wrapping every 8) and is throttled, so call it whenever the
    /// hovered item changes. Widgets in ui.rs do this themselves (`Ui::hot_at` for custom ones).
    pub fn hover_sfx(&self, index: usize) {
        self.sfx.hover(&self.audio, index, self.time as f64);
    }

    /// A slider / list / carousel tick, its pitch following `value01` (0..1); throttled to
    /// one per ~35 ms, so it can be called every time the value or the scroll position moves.
    pub fn tick_sfx(&self, value01: f32) {
        self.sfx.tick(&self.audio, value01, self.time as f64);
    }

    /// Per-frame bookkeeping before the scene updates.
    /// Render / load the loading loop in the background (once).
    pub fn prepare_loading_music(&mut self) {
        if self.loading_music.is_some() || self.loading_music_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let sr = self.audio.out_rate;
        std::thread::spawn(move || {
            let _ = tx.send(crate::menu_loop::load(sr));
        });
        self.loading_music_rx = Some(rx);
    }

    /// PLAY in song select: the loading loop takes over from the preview (until the song).
    /// Falls back to muffling the preview if the loop isn't rendered yet.
    pub fn start_loading_music(&mut self) {
        if let Some(rx) = &self.loading_music_rx {
            if let Ok(b) = rx.try_recv() {
                self.loading_music = Some(b);
                self.loading_music_rx = None;
            }
        }
        let Some(b) = self.loading_music.clone() else {
            self.audio.set_lowpass(420.0, 0.35);
            self.audio.set_music_gain(0.8, 0.35);
            self.prepare_loading_music();
            return;
        };
        let dur = b.duration();
        self.audio.play_music(b, 0.0, MusicOpts { volume: 1.0, fade_in: 0.4, loop_region: Some((0.0, dur)), rate: 1.0, seamless: true });
        self.audio.set_lowpass(22000.0, 0.2);
        self.audio.set_music_gain(1.0, 0.2);
        self.music.song_id = Some(LOADING_MUSIC.to_string());
        self.music.pending = None;
        self.music.time_base = 0.0;
        self.music.bpm = crate::menu_loop::BPM;
        self.music.offset = 0.0;
        self.music.analysis = None;
    }

    pub fn begin_frame(&mut self) {
        self.dt = if self.recording { (1.0 / self.rec_fps) as f32 } else { get_frame_time().clamp(0.0005, 0.1) };
        self.time += self.dt;
        self.frame += 1;
        self.fps_avg = self.fps_avg * 0.95 + (1.0 / self.dt) * 0.05;
        self.ui.begin(&self.gfx, self.dt, self.time);
        self.ui.accent = self.stage.accent;
        if self.lib.update() {
            // New songs imported: their covers will be generated on demand.
        }
        if crate::mobile::active() {
            crate::mobile::scan_folder(self.dt);
            // Once per start: where the level folder is.
            if self.frame == 90 {
                if let Some(f) = crate::mobile::folder_label() {
                    self.online.toast(t!("core.app.levels_folder", folder = f), true);
                }
            }
        }
        self.take_dropped_levels();
        self.update_music();
        self.online.poll(&mut self.account, self.settings.account_name.as_deref(), self.time as f64, self.dt);
        // Server tags (genre / moods) onto the library whenever either side changes.
        if self.tags_at != (self.online.studio_rev, self.lib.revision) {
            if self.online.apply_tags(&mut self.lib) {
                self.lib.revision += 1;
            }
            self.tags_at = (self.online.studio_rev, self.lib.revision);
        }
        if self.account.poll(self.time as f64) {
            // Remember the player name for offline mode (the token itself lives in a private file).
            let name = self.account.user.as_ref().map(|u| u.username.clone());
            if name.is_some() && name != self.settings.account_name {
                self.settings.account_name = name;
                self.settings.save();
            }
        }
        let energy = self.beat().energy;
        self.stage.update(self.dt, energy);
        // A scene may slow the effects down for a frame (PERFECT SECTION); back to 1 after.
        self.fx.update(self.dt * self.fx_scale);
        self.fx_scale = 1.0;
        // Generate at most one cover per frame (before the scene camera is set).
        if let Some(id) = self.cover_queue.pop() {
            self.generate_cover(&id);
        }
    }

    pub fn end_frame_sounds(&mut self) {
        let sounds = std::mem::take(&mut self.ui.sounds);
        for s in sounds {
            self.play(s);
        }
        if let Some(i) = self.ui.hover_sound.take() {
            self.hover_sfx(i);
        }
        if let Some(v) = self.ui.tick_sound.take() {
            self.tick_sfx(v);
        }
    }

    // ------------------------------------------------------------ covers

    pub fn cover(&mut self, entry: &SongEntry) -> Option<Texture2D> {
        if let Some(t) = self.covers.get(&entry.id) {
            return Some(t.clone());
        }
        if !self.cover_queue.contains(&entry.id) {
            self.cover_queue.insert(0, entry.id.clone());
        }
        None
    }

    /// Level packages (`.toki`) dropped on the window or opened from Finder / Explorer go into
    /// the library. One the game can't play still goes in, greyed out with the reason.
    fn take_dropped_levels(&mut self) {
        let mut results = Vec::new();
        let online = &self.online;
        let official = |id: &str| online.studio_known(id);
        for f in get_dropped_files() {
            results.push(match (&f.path, &f.bytes) {
                (Some(p), _) if crate::level::is_package_path(p) => crate::level::import_file(p, &official),
                (p, Some(b)) if toki_level::is_package_bytes(b) => {
                    let name = p.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| t!("core.app.the_file").into());
                    crate::level::import_bytes(&name, b, &official)
                }
                _ => continue,
            });
        }
        #[allow(unused_mut)]
        let mut opened = crate::level::take_opened();
        #[cfg(target_os = "macos")]
        opened.extend(crate::macos_open::take());
        for p in opened {
            results.push(if crate::level::is_package_path(&p) {
                crate::level::import_file(&p, &official)
            } else {
                Err(t!("core.level.not_a_level", file = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()))
            });
        }
        for r in results {
            match r {
                Ok(i) => {
                    self.lib.rescan();
                    match i.lock {
                        None => self.online.toast(t!("core.app.level_added", level = &i.label), true),
                        Some(l) => self.online.toast(t!("core.app.level_locked", level = &i.label, reason = l.reason()), false),
                    }
                }
                Err(e) => self.online.toast(t!("core.app.level_failed", error = e), false),
            }
        }
    }

    pub fn covers_get(&self, id: &str) -> Option<Texture2D> {
        self.covers.get(id).cloned()
    }

    /// A cover decoded elsewhere (`cover::decode` on a worker thread), uploaded now.
    pub fn put_cover(&mut self, id: &str, img: &Image) {
        let t = Texture2D::from_image(img);
        t.set_filter(FilterMode::Linear);
        self.covers.insert(id.to_string(), t);
        self.cover_queue.retain(|q| q != id);
    }

    fn generate_cover(&mut self, id: &str) {
        let Some(e) = self.lib.find(id).cloned() else { return };
        let tex = if let Some(t) = cover::load_png(&e).or_else(|| cover::load_generated(&e)) {
            t
        } else {
            let spec: Option<Vec<f32>> = if e.meta.fingerprint.len() == BANDS {
                Some(e.meta.fingerprint.iter().map(|v| *v as f32 / 255.0).collect())
            } else {
                None
            };
            let rt = cover::render(&mut self.gfx, &e.meta.title, &e.meta.artist, e.meta.hue, hash_str(&e.id), spec.as_deref());
            cover::save_generated(&rt, &e);
            let t = rt.texture.clone();
            self.cover_rts.push(rt);
            t
        };
        self.covers.insert(id.to_string(), tex);
    }

    // ------------------------------------------------------------ loading

    pub fn cached(&self, id: &str) -> Option<Arc<LoadedSong>> {
        self.cache.iter().find(|s| s.id == id).cloned()
    }

    pub fn put_cache(&mut self, s: Arc<LoadedSong>) {
        self.cache.retain(|c| c.id != s.id);
        self.cache.push(s);
        while self.cache.len() > 3 {
            self.cache.remove(0);
        }
    }

    // ------------------------------------------------------------ menu music

    /// Start (or keep) the looping preview of `entry`. Colours switch instantly.
    pub fn preview(&mut self, entry: &SongEntry) {
        self.stage.set_colors(entry.accent(), entry.accent2());
        if self.music.song_id.as_deref() == Some(&entry.id) {
            return;
        }
        if self.music.pending.as_deref() == Some(&entry.id) {
            return;
        }
        // A song with a prepared loop always plays that (never a faded slice of the song).
        if let Some(s) = self.cached(&entry.id).filter(|_| !entry.has_loop()) {
            self.start_full_preview(entry, s);
        } else if let Some(p) = self.music.previews.iter().find(|p| p.id == entry.id).cloned() {
            self.start_clip_preview(entry, p);
        } else {
            self.music.pending = Some(entry.id.clone());
            self.prefetch(entry);
        }
    }

    /// Decode a preview clip in the background (used for neighbours in lists).
    pub fn prefetch(&mut self, entry: &SongEntry) {
        if self.music.previews.iter().any(|p| p.id == entry.id) || self.music.loading.iter().any(|(id, _)| id == &entry.id) {
            return;
        }
        if self.music.loading.len() >= 3 {
            return;
        }
        self.music.loading.push((entry.id.clone(), load_preview_async(entry)));
    }

    fn start_full_preview(&mut self, entry: &SongEntry, s: Arc<LoadedSong>) {
        let m = &entry.meta;
        let dur = s.buffer.duration();
        let start = m.preview_start.clamp(0.0, (dur - 4.0).max(0.0));
        let end = (start + m.preview_length.max(6.0)).min(dur);
        self.audio.play_music(s.buffer.clone(), start, MusicOpts { volume: 1.0, fade_in: 0.5, loop_region: Some((start, end)), rate: 1.0, seamless: false });
        self.music.time_base = 0.0;
        self.music.span = (start, end);
        self.music.analysis = Some(s.analysis.clone());
        self.after_start(entry);
    }

    fn start_clip_preview(&mut self, entry: &SongEntry, p: Arc<Preview>) {
        // A prepared loop plays whole and wraps seamlessly; a clip loops its preview with fades.
        let len = if p.seamless { p.buffer.duration() } else { p.buffer.duration().min(entry.meta.preview_length.max(6.0)) };
        self.audio.play_music(p.buffer.clone(), 0.0, MusicOpts { volume: 1.0, fade_in: 0.4, loop_region: Some((0.0, len)), rate: 1.0, seamless: p.seamless });
        self.music.time_base = p.start;
        self.music.span = (p.start, p.start + len);
        // Analysis of the clip is in clip time: shift via time_base when sampling.
        self.music.analysis = Some(p.analysis.clone());
        self.after_start(entry);
    }

    /// Boot music: a clip from the song's very start, looping (into the menus too: the menu
    /// music never runs on into the rest of the song or on to another one).
    pub fn start_intro_music(&mut self, entry: &SongEntry, p: Arc<Preview>) {
        let len = p.buffer.duration();
        self.audio.play_music(p.buffer.clone(), 0.0, MusicOpts { volume: 1.0, fade_in: 0.05, loop_region: Some((0.0, len)), rate: 1.0, seamless: p.seamless });
        self.music.time_base = p.start;
        self.music.span = (p.start, p.start + len);
        self.music.analysis = Some(p.analysis.clone());
        self.after_start(entry);
    }

    fn after_start(&mut self, entry: &SongEntry) {
        let m = &entry.meta;
        self.audio.set_lowpass(22000.0, 0.3);
        self.music.song_id = Some(entry.id.clone());
        self.music.pending = None;
        self.music.bpm = m.bpm;
        self.music.offset = m.offset;
        self.music.title = m.title.clone();
        self.music.artist = m.artist.clone();
    }

    /// Menus call this every frame: if the music died (game quit, fail slowdown,
    /// finished track) restart the preview of the current/last song.
    pub fn keep_music_alive(&mut self, fallback: Option<&SongEntry>) {
        // Paused on purpose (the top bar): it stays paused.
        if self.music.pending.is_some() || self.transition.active || self.shell.music_paused {
            return;
        }
        let st = self.audio.status();
        let alive = self.music.song_id.is_some() && st.has_music && st.playing && st.rate > 0.5;
        if alive {
            return;
        }
        let want = self
            .music
            .song_id
            .clone()
            .or_else(|| self.settings.last_song.clone())
            .and_then(|id| self.lib.find(&id).cloned())
            .or_else(|| fallback.cloned())
            .or_else(|| self.lib.songs.first().cloned());
        if let Some(e) = want {
            self.music.song_id = None;
            self.preview(&e);
        }
    }

    /// A menu preview is playing or about to start.
    pub fn preview_active(&self) -> bool {
        self.music.song_id.is_some() || self.music.pending.is_some()
    }

    pub fn stop_preview(&mut self, fade: f32) {
        self.audio.stop_music(fade);
        self.music.song_id = None;
        self.music.pending = None;
        self.music.analysis = None;
        self.music.time_base = 0.0;
    }

    /// The game scene takes over the music; menus must not restart previews behind it.
    pub fn forget_preview(&mut self) {
        self.music.song_id = None;
        self.music.pending = None;
    }

    fn update_music(&mut self) {
        // Collect finished clip decodes.
        let mut done: Vec<Preview> = Vec::new();
        self.music.loading.retain(|(id, rx)| match rx.try_recv() {
            Ok(Ok(p)) => {
                done.push(p);
                false
            }
            Ok(Err(e)) => {
                elog!("[preview] {id}: {e}");
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        for p in done {
            let p = Arc::new(p);
            self.music.previews.retain(|q| q.id != p.id);
            self.music.previews.push(p.clone());
            while self.music.previews.len() > 10 {
                self.music.previews.remove(0);
            }
            if self.music.pending.as_deref() == Some(&p.id) {
                if let Some(e) = self.lib.find(&p.id).cloned() {
                    self.start_clip_preview(&e, p);
                }
            }
        }
        let t = self.audio.music_time();
        if let (Some(t), Some(a)) = (t, self.music.analysis.clone()) {
            // Analysis is in buffer time (clip or full song).
            let mut sp = [0.0f32; BANDS];
            a.spectrum_at(t, &mut sp);
            for (o, v) in self.music.spectrum.iter_mut().zip(sp.iter()) {
                *o = damp(*o, *v, 18.0, self.dt);
            }
        } else {
            for o in self.music.spectrum.iter_mut() {
                *o = damp(*o, 0.0, 4.0, self.dt);
            }
        }
    }

    pub fn beat(&self) -> Beat {
        let Some(t_buf) = self.audio.music_time() else {
            // Idle breathing so menus never look dead.
            let pos = self.time as f64 * 0.9;
            return Beat { pos, pulse: 0.0, energy: 0.25, playing: false };
        };
        let t = t_buf + self.music.time_base;
        let beat_len = 60.0 / self.music.bpm.max(30.0);
        let pos = (t - self.music.offset) / beat_len;
        let ph = pos.rem_euclid(1.0) as f32;
        let pulse = (-ph * 5.5).exp();
        let energy = self.music.analysis.as_ref().map(|a| a.intensity_at(t_buf)).unwrap_or(0.5);
        Beat { pos, pulse, energy, playing: true }
    }

    // ------------------------------------------------------------ transitions

    pub fn go(&mut self, next: Box<dyn Scene>) {
        self.go_dir(next, 1.0);
    }

    /// Like `go`, for going back up (menus slide the other way).
    pub fn go_back(&mut self, next: Box<dyn Scene>) {
        self.go_dir(next, -1.0);
    }

    fn go_dir(&mut self, next: Box<dyn Scene>, dir: f32) {
        if self.transition.active {
            return;
        }
        self.sfx.muted = false;
        // Text fields of the old scene must not keep swallowing keys (Esc, Tab) in the new one.
        self.ui.focus = 0;
        // Menu to menu: a quick slide over the shared backdrop. Into a song (and anything
        // else): the wipe with its glitch.
        let menu = matches!(next.name(), "title" | "playmenu" | "playerload" | "select" | "settings" | "friends" | "credits" | "login" | "calibrate");
        // Home is always back up.
        let dir = if next.name() == "title" { -1.0 } else { dir };
        let slide = if menu { dir } else { 0.0 };
        // Into a song: no wipe, the menu warps toward the level's world (the same world).
        let fly = next.name() == "game";
        self.transition = Transition { t: 0.0, active: true, pending: Some(next), swapped: false, color: self.stage.accent, quiet: false, slide, fly };
        if menu {
            self.play(Sfx::UiSwipe);
        } else if fly {
            self.sfx.play_ex(&self.audio, Sfx::WhooshQuick, 0.8, 0.0, 1.15);
        } else {
            self.play_v(Sfx::Glitch, 0.6);
        }
    }

    /// Slide transitions: (swap time, end time).
    fn slide_times(&self) -> (f32, f32) {
        if self.transition.slide != 0.0 {
            (0.15, 0.5)
        } else if self.transition.fly {
            (0.16, 0.5)
        } else {
            (0.32, 0.75)
        }
    }

    /// Where the UI layer sits during a slide (applied to its camera) and how dark the dip is.
    pub fn slide_state(&self) -> (Vec2, f32) {
        let tr = &self.transition;
        if !tr.active || tr.slide == 0.0 {
            return (Vec2::ZERO, 0.0);
        }
        let (swap, end) = self.slide_times();
        if !tr.swapped {
            let k = ease_in_cubic(clamp01(tr.t / swap));
            (vec2(-tr.slide * 90.0 * k, 0.0), 0.7 * k)
        } else {
            let k = 1.0 - (1.0 - clamp01((tr.t - swap) / (end - swap))).powi(5);
            (vec2(tr.slide * 90.0 * (1.0 - k), 0.0), 0.7 * (1.0 - k).powf(1.5))
        }
    }

    /// Like `go`, but a silent fade through the editor's matte black (between two screens on
    /// that same backdrop, where the wipe and its glitch would only jolt).
    pub fn go_quiet(&mut self, next: Box<dyn Scene>) {
        if self.transition.active {
            return;
        }
        self.ui.focus = 0;
        self.transition = Transition { t: 0.0, active: true, pending: Some(next), swapped: false, color: crate::scenes::studio::BG, quiet: true, slide: 0.0, fly: false };
    }

    /// Advance the transition; returns the new scene at the midpoint.
    pub fn transition_step(&mut self) -> Option<Box<dyn Scene>> {
        if !self.transition.active {
            return None;
        }
        self.transition.t += self.dt;
        let (swap, end) = self.slide_times();
        let mut out = None;
        if self.transition.t >= swap && !self.transition.swapped {
            self.transition.swapped = true;
            out = self.transition.pending.take();
            // A visualizer song mutes the effects while it draws (also under the cover): the
            // next scene starts with them on.
            self.sfx.muted = false;
        }
        if self.transition.t >= end {
            self.transition.active = false;
        }
        out
    }

    pub fn draw_transition(&self) {
        if !self.transition.active {
            return;
        }
        let g = &self.gfx;
        if self.transition.slide != 0.0 {
            let (_, dark) = self.slide_state();
            draw_rectangle(0.0, 0.0, g.vw, g.vh, alpha(BG0, dark));
            return;
        }
        let t = self.transition.t;
        if self.transition.fly {
            // Warp: streaks rush out from the middle while the screen dips, then the level is
            // there (its own camera brings the court in).
            let (w, h) = (g.vw, g.vh);
            let cover = if t < 0.16 { ease_in_cubic(t / 0.16) } else { 1.0 - ease_out_cubic(((t - 0.16) / 0.34).min(1.0)) };
            draw_rectangle(0.0, 0.0, w, h, alpha(BG0, 0.9 * cover));
            let c = vec2(w / 2.0, h * 0.42);
            let k = clamp01(t / 0.5);
            g.additive(true);
            for i in 0..48u64 {
                let a = hash01(i, 5) * std::f32::consts::TAU;
                let d = vec2(a.cos(), a.sin());
                let r0 = (0.1 + 0.9 * ((hash01(i, 9) + k * 1.8) % 1.0)) * w * 0.7;
                let len = 60.0 + 260.0 * k;
                let p0 = c + d * r0;
                let p1 = c + d * (r0 + len);
                draw_line(p0.x, p0.y, p1.x, p1.y, 2.0 + 2.0 * hash01(i, 3), alpha(mix(WHITE, self.transition.color, 0.5), 0.5 * (1.0 - k)));
            }
            g.additive(false);
            return;
        }
        // Cover: 0..0.32, reveal: 0.38..0.75
        let cover = if t < 0.32 { ease_in_out_cubic(t / 0.32) } else { 1.0 - ease_in_out_cubic(((t - 0.38) / 0.37).max(0.0)) };
        if cover <= 0.0 {
            return;
        }
        let (w, h) = (g.vw, g.vh);
        if self.transition.quiet {
            draw_rectangle(0.0, 0.0, w, h, alpha(self.transition.color, cover));
            return;
        }
        let sk = h * 0.35;
        let c = self.transition.color;
        let bands = [(0.0f32, mix(BG0, c, 0.85)), (0.06, mix(BG0, c, 0.35)), (0.12, BG0)];
        for (delay, col) in bands {
            let k = clamp01((cover - delay) / (1.0 - delay).max(0.01)) * (1.0 + delay * 2.0);
            let k = k.min(1.0);
            let x1 = -sk + (w + sk * 2.0) * k;
            draw::poly(&[vec2(-sk, 0.0), vec2(x1 + sk, 0.0), vec2(x1, h), vec2(-sk * 2.0, h)], col);
        }
        if cover > 0.85 {
            let a = (cover - 0.85) / 0.15;
            crate::logo::draw_logo(g, 1, vec2(w / 2.0, h / 2.0 - 30.0), 0.9 * a, 1.0, self.time, 0.0, c, c);
        }
    }

    pub fn glitch_amount(&self) -> f32 {
        if !self.transition.active || self.transition.quiet || self.transition.slide != 0.0 || self.transition.fly {
            return 0.0;
        }
        let t = self.transition.t;
        (1.0 - ((t - 0.34).abs() / 0.2)).clamp(0.0, 1.0) * 0.8
    }

    /// Toki's pointer, drawn over everything instead of the system cursor. It keeps the
    /// system cursor's size on screen (whatever the window size or display scale) and dips a
    /// little while the button is held.
    pub fn draw_cursor(&self) {
        if cfg!(target_os = "android") {
            return;
        }
        let g = &self.gfx;
        let t = &g.tex_cursor;
        let m = self.ui.mouse;
        let held = is_mouse_button_down(MouseButton::Left) || is_mouse_button_down(MouseButton::Right);
        // 64 px art (the arrow fills 47 px of it) shown with the arrow about as tall as the
        // system's default arrow, ~19 logical pixels, times the system's pointer-size setting.
        let px = 26.0 * screen_dpi_scale() * system_cursor_scale() * if held { 0.88 } else { 1.0 };
        let k = px * g.vw / screen_width().max(1.0) / t.height();
        let size = vec2(t.width(), t.height()) * k;
        let pos = m - crate::gfx::CURSOR_TIP * k;
        g.additive(true);
        draw::glow_raw(g, m + size * 0.3, size.y * 0.7, alpha(self.stage.accent, 0.22));
        g.additive(false);
        draw_texture_ex(t, pos.x, pos.y, WHITE, DrawTextureParams { dest_size: Some(size), ..Default::default() });
    }
}

/// The system's pointer-size setting relative to its default (the accessibility "pointer
/// size"): Windows CursorBaseSize / 32, macOS mouseDriverCursorSize, elsewhere XCURSOR_SIZE / 24.
/// Read once.
fn system_cursor_scale() -> f32 {
    static SCALE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SCALE.get_or_init(|| read_cursor_scale().filter(|v| v.is_finite()).unwrap_or(1.0).clamp(1.0, 4.0))
}

#[cfg(target_os = "windows")]
fn read_cursor_scale() -> Option<f32> {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: no console flashes up.
    let out = std::process::Command::new("reg").args(["query", r"HKCU\Control Panel\Cursors", "/v", "CursorBaseSize"]).creation_flags(0x0800_0000).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let hex = text.split_whitespace().skip_while(|w| *w != "REG_DWORD").nth(1)?.to_string();
    let v = u32::from_str_radix(hex.trim_start_matches("0x"), 16).ok()?;
    Some(v as f32 / 32.0)
}

#[cfg(target_os = "macos")]
fn read_cursor_scale() -> Option<f32> {
    let out = std::process::Command::new("defaults").args(["read", "com.apple.universalaccess", "mouseDriverCursorSize"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn read_cursor_scale() -> Option<f32> {
    std::env::var("XCURSOR_SIZE").ok()?.trim().parse::<f32>().ok().map(|v| v / 24.0)
}
