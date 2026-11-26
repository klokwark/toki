//! Song Builder: the explorer the Studio opens from. The songs as files: places on the left
//! (the library, smart folders, genres), a details or large-icons view in the middle, a
//! details pane with every action on the right, a status bar. Publishing to tokigame.com
//! (with its confirmation step, MY MAPS and the mood picker) lives here too.
//!
//! Deliberately silent: no menu music, no previews; a song is heard once Play is pressed in
//! the Studio. Reached through the loading screen (builder_loading.rs); the Studio comes
//! straight back here.
//!
//! Keys (controller through input.rs): ↑ ↓ select (← → too in the icons view), ← → in the
//! details view, Shift+← → or LB / RB pick the difficulty, Enter / A opens the Studio,
//! Backspace / Alt+← back, Alt+→ forward, Alt+↑ up, Tab / View the places tree, Ctrl+F or just
//! typing searches, Shift+F10 / Menu / X the context menu, Ctrl+1 / Ctrl+2 / Y the view,
//! Ctrl+G genre, Ctrl+M moods, F5 refresh, Esc / B back to the main menu.

mod explorer;
mod pane;
mod places;
mod unseal;

use std::cell::RefCell;
use std::sync::Arc;

use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::scenes::studio::kit::{self, Kit, Level};
use crate::sfx::Sfx;
use crate::song::{load_async, LoadHandle, SongEntry};
use crate::ui::theme::*;
use crate::ui::{self, hint_bar, FieldOpts};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_pressed, pad_pressed};
use places::{Col, Facts, Origin, Place};

use crate::online::net::{poll, spawn, Job};
use crate::online::publish::{self, PublishError};
use crate::online::types::{thousands, RemoteSong};
use crate::online::{ApiError, Status};
use std::sync::atomic::AtomicU64;

/// A mood (song.json keeps the English names, `crate::song::MOODS`) in the player's language.
pub(super) fn mood_name(m: &str) -> &str {
    match m {
        "Angry" => t!("editor.mood.angry"),
        "Chasing" => t!("editor.mood.chasing"),
        "Dark" => t!("editor.mood.dark"),
        "Dramatic" => t!("editor.mood.dramatic"),
        "Dreamy" => t!("editor.mood.dreamy"),
        "Eccentric" => t!("editor.mood.eccentric"),
        "Elegant" => t!("editor.mood.elegant"),
        "Energetic" => t!("editor.mood.energetic"),
        "Epic" => t!("editor.mood.epic"),
        "Euphoric" => t!("editor.mood.euphoric"),
        "Exciting" => t!("editor.mood.exciting"),
        "Fear" => t!("editor.mood.fear"),
        "Floating" => t!("editor.mood.floating"),
        "Funny" => t!("editor.mood.funny"),
        "Glamorous" => t!("editor.mood.glamorous"),
        "Gloomy" => t!("editor.mood.gloomy"),
        "Happy" => t!("editor.mood.happy"),
        "Heavy" => t!("editor.mood.heavy"),
        "Hopeful" => t!("editor.mood.hopeful"),
        "Laid Back" => t!("editor.mood.laid_back"),
        "Majestic" => t!("editor.mood.majestic"),
        "Mysterious" => t!("editor.mood.mysterious"),
        "Negative" => t!("editor.mood.negative"),
        "Neutral" => t!("editor.mood.neutral"),
        "Peaceful" => t!("editor.mood.peaceful"),
        "Positive" => t!("editor.mood.positive"),
        "Powerful" => t!("editor.mood.powerful"),
        "Quirky" => t!("editor.mood.quirky"),
        "Relaxed" => t!("editor.mood.relaxed"),
        "Restless" => t!("editor.mood.restless"),
        "Romantic" => t!("editor.mood.romantic"),
        "Sad" => t!("editor.mood.sad"),
        "Scary" => t!("editor.mood.scary"),
        "Sentimental" => t!("editor.mood.sentimental"),
        "Sexy" => t!("editor.mood.sexy"),
        "Suspense" => t!("editor.mood.suspense"),
        "Tense" => t!("editor.mood.tense"),
        "Weird" => t!("editor.mood.weird"),
        m => m,
    }
}

// ====================================================================== hub

/// Details list or large icons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    Details,
    Icons,
}

/// What the explorer's widgets asked for while drawing, done at the next update.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Go(Place),
    Back,
    Forward,
    Up,
    Refresh,
    /// Open the selection: a song in the Studio (at this difficulty, else the chosen one), a
    /// folder in the explorer.
    Open(Option<usize>),
    Diff(usize),
    Sort(Col),
    View(View),
    Import,
    SongsFolder,
    Reveal,
    Video,
    VideoClear,
    Genre,
    Moods,
    /// Dev machines with the Toki Editor's keys: a sealed package back into a song folder.
    Unseal,
}

/// Where the explorer was: it opens there again after the Studio or the main menu.
struct Memory {
    place: Place,
    view: View,
    sort: Col,
    desc: bool,
}

thread_local! {
    static MEMORY: RefCell<Option<Memory>> = const { RefCell::new(None) };
}

/// Held arrow keys repeat (the controller repeats its D-pad and stick by itself, input.rs).
#[derive(Default)]
struct Repeat {
    key: Option<KeyCode>,
    t: f32,
}

impl Repeat {
    const KEYS: [KeyCode; 6] = [KeyCode::Up, KeyCode::Down, KeyCode::Left, KeyCode::Right, KeyCode::PageUp, KeyCode::PageDown];

    /// The navigation key pressed this frame, or held down long enough to repeat.
    fn step(&mut self, dt: f32) -> Option<KeyCode> {
        if let Some(k) = Self::KEYS.into_iter().find(|k| is_key_pressed(*k)) {
            self.key = Some(k);
            self.t = 0.0;
            return Some(k);
        }
        let k = self.key?;
        if crate::input::blocked() || !macroquad::input::is_key_down(k) {
            self.key = None;
            return None;
        }
        self.t += dt;
        if self.t >= 0.42 {
            self.t -= 0.05;
            return Some(k);
        }
        None
    }
}

const SEARCH_FIELD: &str = "ex_search";
const GENRE_FIELD: &str = "hub_genre";
const MENU_ID: &str = "ex_context";

pub struct EditorHub {
    /// The selected song: index into `ctx.lib.songs` (usize::MAX for none), kept in step with
    /// `sel_id` every update.
    sel: usize,
    sel_id: String,
    /// The selected genre folder (in Genres).
    sel_folder: String,
    diff: usize,
    loading: Option<(LoadHandle, String, usize)>,
    back: bool,
    online: PublishUi,
    /// Genre being typed for `tags_for` (saved to song.json when the field loses focus, the
    /// selection changes, or on publish).
    genre: String,
    tags_for: String,
    /// The genre field had the focus last update.
    genre_focus: bool,
    /// The mood picker overlay and its keyboard cursor.
    moods_open: bool,
    mood_sel: usize,
    /// Esc / Enter already used this frame (closing the picker / leaving the genre field).
    key_eaten: bool,
    /// The step before an upload (music rights, credit, source).
    confirm: Option<PublishConfirm>,
    /// The Studio's widget kit: buttons, fields, the context menu, tooltips, toasts.
    kit: Kit,
    /// Places visited (back / forward) and where in that history we are.
    nav: Vec<Place>,
    at: usize,
    view: View,
    sort: Col,
    desc: bool,
    query: String,
    /// What the explorer knows about every song, and the (library, catalog) revisions it was
    /// built at.
    index: Vec<Facts>,
    index_rev: Option<(u64, u64)>,
    /// Scroll of the file list and of the tree (virtual px).
    scroll: f32,
    tree_scroll: f32,
    /// Bring the selection into view on the next draw (keyboard moves).
    reveal: bool,
    /// The keyboard is in the places tree (Tab), not in the file list.
    tree_focus: bool,
    acts: Vec<Act>,
    /// Open the context menu on the selection at the next draw (keyboard / controller).
    menu_key: bool,
    /// Where the selection was drawn (the keyboard's context menu opens there).
    sel_rect: Option<Rect>,
    /// Icons per row and rows per page, as last drawn (keyboard moves in the views).
    grid_cols: usize,
    page: usize,
    /// Last click on an item: (item, time), for double clicks.
    last_click: (u64, f32),
    repeat: Repeat,
}

impl EditorHub {
    pub fn new(ctx: &mut Ctx) -> EditorHub {
        let (place, view, sort, desc) = MEMORY.with(|m| m.borrow().as_ref().map(|m| (m.place.clone(), m.view, m.sort, m.desc))).unwrap_or((Place::Library, View::Details, Col::Name, false));
        let mut h = EditorHub {
            sel: usize::MAX,
            sel_id: ctx.settings.last_song.clone().unwrap_or_default(),
            sel_folder: String::new(),
            diff: ctx.settings.last_difficulty.min(3),
            loading: None,
            back: false,
            online: PublishUi::default(),
            genre: String::new(),
            tags_for: String::new(),
            genre_focus: false,
            moods_open: false,
            mood_sel: 0,
            key_eaten: false,
            confirm: None,
            kit: Kit::new(),
            nav: vec![place],
            at: 0,
            view,
            sort,
            desc,
            query: String::new(),
            index: Vec::new(),
            index_rev: None,
            scroll: 0.0,
            tree_scroll: 0.0,
            reveal: true,
            tree_focus: false,
            acts: Vec::new(),
            menu_key: false,
            sel_rect: None,
            grid_cols: 1,
            page: 10,
            last_click: (0, -10.0),
            repeat: Repeat::default(),
        };
        h.refresh_index(ctx);
        // A genre folder that's gone (its songs were re-tagged) falls back to the library.
        if let Place::Genre(g) = h.place() {
            if !places::genres(&h.index).iter().any(|(x, _)| x.to_lowercase() == g.to_lowercase()) {
                h.nav = vec![Place::Library];
            }
        }
        h.fix_selection(ctx);
        h
    }

    fn place(&self) -> Place {
        self.nav[self.at].clone()
    }

    /// Rebuild what the explorer knows about the songs when the library (or the studio catalog
    /// it's sorted by) changed.
    fn refresh_index(&mut self, ctx: &Ctx) {
        let rev = (ctx.lib.revision, ctx.online.studio_rev);
        if self.index_rev == Some(rev) {
            return;
        }
        self.index_rev = Some(rev);
        self.index = ctx.lib.songs.iter().enumerate().map(|(i, e)| Facts::new(i, e, Self::origin(ctx, e))).collect();
    }

    fn origin(ctx: &Ctx, e: &SongEntry) -> Origin {
        if e.protected() {
            Origin::Package
        } else if e.player {
            Origin::Player
        } else if ctx.online.studio_song(&e.id).is_some() || !e.dir.starts_with(&ctx.lib.user_root) {
            Origin::Studio
        } else {
            Origin::Mine
        }
    }

    /// The songs shown in the current place (indices into `index`): filtered by the search,
    /// sorted by the chosen column.
    fn shown(&self) -> Vec<usize> {
        let place = self.place();
        let mut v: Vec<&Facts> = self.index.iter().filter(|f| f.in_place(&place) && f.matches(&self.query)).collect();
        places::sort(&mut v, self.sort, self.desc);
        v.iter().map(|f| f.lib).collect()
    }

    /// The genre folders shown in Genres (filtered by the search).
    fn folders(&self) -> Vec<(String, usize)> {
        let q = self.query.to_lowercase();
        places::genres(&self.index).into_iter().filter(|(g, _)| q.split_whitespace().all(|w| Place::Genre(g.clone()).name().to_lowercase().contains(w))).collect()
    }

    fn facts(&self, lib: usize) -> Option<&Facts> {
        self.index.get(lib).filter(|f| f.lib == lib)
    }

    /// Keep the selection on something the current place shows (the first item otherwise),
    /// and `sel` on the selected song's library index.
    fn fix_selection(&mut self, ctx: &Ctx) {
        if self.place().has_folders() {
            let f = self.folders();
            if !f.iter().any(|(g, _)| *g == self.sel_folder) {
                self.sel_folder = f.first().map(|(g, _)| g.clone()).unwrap_or_default();
            }
            self.sel = usize::MAX;
            return;
        }
        let shown = self.shown();
        let cur = shown.iter().copied().find(|i| ctx.lib.songs.get(*i).is_some_and(|e| e.id == self.sel_id));
        self.sel = cur.or(shown.first().copied()).unwrap_or(usize::MAX);
        // An empty list (a search that finds nothing) keeps the selection for afterwards.
        if let Some(e) = ctx.lib.songs.get(self.sel) {
            self.sel_id = e.id.clone();
        }
    }

    fn remember(&self) {
        let m = Memory { place: self.place(), view: self.view, sort: self.sort, desc: self.desc };
        MEMORY.with(|x| *x.borrow_mut() = Some(m));
    }

    /// Go to a place (a new step in the history; the search is per place).
    fn go(&mut self, ctx: &Ctx, p: Place) {
        if p == self.place() {
            return;
        }
        let from = self.place();
        self.nav.truncate(self.at + 1);
        self.nav.push(p);
        self.at = self.nav.len() - 1;
        self.arrived(ctx, from);
    }

    /// After moving to another place: the search starts over, the list from the top, and
    /// coming up out of a genre selects its folder.
    fn arrived(&mut self, ctx: &Ctx, from: Place) {
        self.query.clear();
        self.scroll = 0.0;
        self.reveal = true;
        if let Place::Genre(g) = from {
            self.sel_folder = g;
        }
        self.fix_selection(ctx);
        self.remember();
        ctx.play(Sfx::UiScroll);
    }

    fn step_history(&mut self, ctx: &Ctx, forward: bool) {
        let to = if forward { self.at + 1 } else { self.at.wrapping_sub(1) };
        if to < self.nav.len() {
            let from = self.place();
            self.at = to;
            self.arrived(ctx, from);
        }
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
            self.say(t!("editor.pub.moods_max"), AMBER);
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

    /// The selected song, unless it's a sealed level package (which nothing here may change).
    fn editable(&self, ctx: &Ctx) -> Option<SongEntry> {
        ctx.lib.songs.get(self.sel).filter(|e| !e.protected()).cloned()
    }

    /// The moods picker and the genre field, for songs the player may tag.
    fn open_tags(&mut self, ctx: &mut Ctx, moods: bool) {
        let Some(e) = ctx.lib.songs.get(self.sel) else { return };
        if Self::tags_locked(ctx, e) {
            ctx.play(Sfx::UiError);
            self.kit.toast(t!("editor.pane.tags_locked"), Level::Warn);
        } else if moods {
            self.moods_open = true;
            ctx.play(Sfx::UiToggle);
        } else {
            self.kit.focus_text(&mut ctx.ui, GENRE_FIELD);
            ctx.ui.chars.clear();
        }
    }

    /// Open the Studio on the selected song (or the folder in Genres).
    fn open(&mut self, ctx: &mut Ctx, diff: Option<usize>) -> Option<Box<dyn Scene>> {
        if self.place().has_folders() {
            if self.folders().iter().any(|(g, _)| *g == self.sel_folder) {
                let p = Place::Genre(self.sel_folder.clone());
                self.go(ctx, p);
            }
            return None;
        }
        if let Some(d) = diff {
            self.diff = d.min(3);
        }
        // A genre still being typed is kept.
        self.save_genre(ctx);
        let e = ctx.lib.songs.get(self.sel).cloned()?;
        if e.protected() {
            // A level package is sealed: its charts are edited in the Toki Editor.
            ctx.play(Sfx::UiError);
            self.kit.toast(t!("editor.toast.sealed"), Level::Warn);
            return None;
        }
        ctx.settings.last_song = Some(e.id.clone());
        ctx.settings.last_difficulty = self.diff;
        ctx.play(Sfx::UiSelect);
        if let Some(s) = ctx.cached(&e.id) {
            ctx.stop_preview(0.3);
            return Some(Box::new(super::studio::Studio::new(ctx, e, Difficulty::from_index(self.diff), s)));
        }
        self.loading = Some((load_async(&e), e.id.clone(), self.diff));
        None
    }

    /// What the widgets asked for last frame.
    fn run_acts(&mut self, ctx: &mut Ctx) -> Option<Box<dyn Scene>> {
        for a in std::mem::take(&mut self.acts) {
            match a {
                Act::Go(p) => {
                    self.tree_focus = false;
                    self.go(ctx, p);
                }
                Act::Back => self.step_history(ctx, false),
                Act::Forward => self.step_history(ctx, true),
                Act::Up => {
                    if let Some(p) = self.place().parent() {
                        self.go(ctx, p);
                    }
                }
                Act::Refresh => {
                    ctx.lib.rescan();
                    self.kit.toast(tn!("editor.toast.library_count", ctx.lib.songs.iter().filter(|e| !e.protected()).count()), Level::Info);
                }
                Act::Open(d) => {
                    self.fix_selection(ctx);
                    if let Some(next) = self.open(ctx, d) {
                        return Some(next);
                    }
                }
                Act::Diff(d) => {
                    if d != self.diff {
                        self.diff = d.min(3);
                        ctx.play(Sfx::UiToggle);
                    }
                }
                Act::Sort(c) => {
                    if self.sort == c {
                        self.desc = !self.desc;
                    } else {
                        self.sort = c;
                        self.desc = c.starts_desc();
                    }
                    self.reveal = true;
                    self.remember();
                }
                Act::View(v) => {
                    self.view = v;
                    self.reveal = true;
                    self.remember();
                }
                Act::Import => {
                    let picked = crate::mobile::pick_file(t!("editor.toast.import_title"), t!("editor.toast.import_filter"), &["mp3", "ogg", "wav", "flac"]);
                    if let Some(p) = picked {
                        match ctx.lib.import_external(&p) {
                            Ok(()) => self.kit.toast(t!("editor.toast.importing"), Level::Info),
                            Err(e) => self.kit.toast(t!("editor.toast.import_failed", error = e), Level::Error),
                        }
                    }
                }
                Act::SongsFolder => open_folder(&ctx.lib.import_root),
                Act::Reveal => {
                    if let Some(e) = self.editable(ctx) {
                        crate::share::reveal(&e.dir.join("song.json"));
                    }
                }
                Act::Video => self.pick_video(ctx),
                Act::VideoClear => {
                    if let Some(v) = self.editable(ctx).and_then(|e| crate::video::find_in(&e.dir)) {
                        let _ = std::fs::remove_file(v);
                        self.index_rev = None;
                        self.kit.toast(t!("editor.toast.video_removed"), Level::Ok);
                    }
                }
                Act::Genre => self.open_tags(ctx, false),
                Act::Moods => self.open_tags(ctx, true),
                Act::Unseal => self.unseal(ctx),
            }
        }
        None
    }

    /// UNSEAL: the selected package's files into a new song folder, which then gets selected
    /// in the library (unseal.rs says who may).
    fn unseal(&mut self, ctx: &mut Ctx) {
        let Some(e) = ctx.lib.songs.get(self.sel).cloned() else { return };
        if !unseal::allowed(&e) {
            return;
        }
        match unseal::unseal(&mut ctx.lib, &e) {
            Ok(id) => {
                self.refresh_index(ctx);
                self.sel_id = id.clone();
                self.go(ctx, Place::Library);
                self.fix_selection(ctx);
                self.reveal = true;
                ctx.play(Sfx::UiSelect);
                self.kit.toast(t!("editor.unseal.done", folder = id), Level::Ok);
            }
            Err(err) => {
                ctx.play(Sfx::UiError);
                self.kit.toast(t!("editor.unseal.failed", error = err), Level::Error);
            }
        }
    }

    fn pick_video(&mut self, ctx: &mut Ctx) {
        let Some(e) = self.editable(ctx) else { return };
        let Some(p) = crate::mobile::pick_file(t!("editor.toast.video_title"), t!("editor.toast.video_filter"), &crate::video::EXTS) else { return };
        match crate::video::probe(&p) {
            Ok((w, h, _)) => {
                for x in crate::video::EXTS {
                    let _ = std::fs::remove_file(e.dir.join(format!("video.{x}")));
                }
                let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("mp4").to_lowercase();
                match std::fs::copy(&p, e.dir.join(format!("video.{ext}"))) {
                    Ok(_) => {
                        self.index_rev = None;
                        self.kit.toast(t!("editor.toast.video_set", size = format!("{w}×{h}")), Level::Ok)
                    }
                    Err(err) => self.kit.toast(t!("editor.toast.copy_failed", error = err), Level::Error),
                }
            }
            Err(err) => self.kit.toast(t!("editor.toast.bad_video", error = err), Level::Error),
        }
    }

    /// Explorer keys (nothing is open over it).
    fn keys(&mut self, ctx: &mut Ctx) {
        let (ctrl, alt, shift) = (kit::ctrl(), kit::alt(), kit::shift());
        let nav = self.repeat.step(ctx.dt);
        if ctrl && is_key_pressed(KeyCode::F) {
            self.kit.focus_text(&mut ctx.ui, SEARCH_FIELD);
            ctx.ui.chars.clear();
            return;
        }
        if self.kit.focused(SEARCH_FIELD) {
            // Typing a search: ↑ ↓ still walk the results; Esc clears it (the field lets go).
            if is_key_pressed(KeyCode::Escape) {
                self.query.clear();
            }
            match nav {
                Some(KeyCode::Up) => self.move_sel(ctx, -1),
                Some(KeyCode::Down) => self.move_sel(ctx, 1),
                _ => {}
            }
            return;
        }
        if ctx.ui.typing() {
            return;
        }
        if ctrl || alt {
            ctx.ui.chars.clear();
        } else if ctx.ui.chars.iter().any(|c| !c.is_whitespace() && !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(c)) {
            // Typing anywhere searches (the characters go into the field when it draws).
            self.kit.focus_text(&mut ctx.ui, SEARCH_FIELD);
            self.tree_focus = false;
            return;
        }
        if is_key_pressed(KeyCode::Escape) {
            self.back = true;
            ctx.play(Sfx::UiBack);
            return;
        }
        if (alt && nav == Some(KeyCode::Left)) || is_key_pressed(KeyCode::Backspace) || is_key_pressed(KeyCode::Back) {
            self.acts.push(Act::Back);
            return;
        }
        if alt && nav == Some(KeyCode::Right) {
            self.acts.push(Act::Forward);
            return;
        }
        if alt && nav == Some(KeyCode::Up) {
            self.acts.push(Act::Up);
            return;
        }
        if is_key_pressed(KeyCode::F5) {
            self.acts.push(Act::Refresh);
        }
        if ctrl && is_key_pressed(KeyCode::Key1) {
            self.acts.push(Act::View(View::Details));
        }
        if (ctrl && is_key_pressed(KeyCode::Key2)) || pad_pressed(KeyCode::P) {
            let v = if pad_pressed(KeyCode::P) && self.view == View::Icons { View::Details } else { View::Icons };
            self.acts.push(Act::View(v));
        }
        if ctrl && is_key_pressed(KeyCode::G) {
            self.acts.push(Act::Genre);
        }
        if ctrl && is_key_pressed(KeyCode::M) {
            self.acts.push(Act::Moods);
        }
        if is_key_pressed(KeyCode::Menu) || (shift && is_key_pressed(KeyCode::F10)) || pad_pressed(KeyCode::F) {
            self.menu_key = true;
        }
        if is_key_pressed(KeyCode::Tab) {
            self.tree_focus = !self.tree_focus;
            ctx.play(Sfx::UiToggle);
            return;
        }
        if self.tree_focus {
            match nav {
                Some(KeyCode::Up) => self.tree_step(ctx, -1),
                Some(KeyCode::Down) => self.tree_step(ctx, 1),
                Some(KeyCode::Right) => self.tree_focus = false,
                _ => {}
            }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                self.tree_focus = false;
            }
            return;
        }
        // Difficulty: ← → in the details view, Shift+← → anywhere, LB / RB.
        let diff_keys = shift || self.view == View::Details;
        let step = match nav {
            Some(KeyCode::Left) if diff_keys => Some(-1),
            Some(KeyCode::Right) if diff_keys => Some(1),
            _ if pad_pressed(KeyCode::Q) => Some(-1),
            _ if pad_pressed(KeyCode::E) => Some(1),
            _ => None,
        };
        if let Some(s) = step {
            let d = (self.diff as i32 + s).clamp(0, 3) as usize;
            self.acts.push(Act::Diff(d));
        } else if let Some(k) = nav {
            let cols = if self.view == View::Icons { self.grid_cols.max(1) as i32 } else { 1 };
            let page = (self.page.max(1) as i32) * cols;
            let by = match k {
                KeyCode::Up => -cols,
                KeyCode::Down => cols,
                KeyCode::Left => -1,
                KeyCode::Right => 1,
                KeyCode::PageUp => -page,
                _ => page,
            };
            self.move_sel(ctx, by);
        }
        if is_key_pressed(KeyCode::Home) {
            self.move_sel(ctx, i32::MIN / 2);
        }
        if is_key_pressed(KeyCode::End) {
            self.move_sel(ctx, i32::MAX / 2);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            self.acts.push(Act::Open(None));
        }
    }

    /// Move the selection by `by` items in the current list (clamped at the ends).
    fn move_sel(&mut self, ctx: &Ctx, by: i32) {
        if self.place().has_folders() {
            let f = self.folders();
            if f.is_empty() {
                return;
            }
            let i = f.iter().position(|(g, _)| *g == self.sel_folder).unwrap_or(0) as i64;
            let j = (i + by as i64).clamp(0, f.len() as i64 - 1) as usize;
            if j as i64 != i {
                self.sel_folder = f[j].0.clone();
                ctx.play(Sfx::UiScroll);
            }
        } else {
            let shown = self.shown();
            if shown.is_empty() {
                return;
            }
            let i = shown.iter().position(|x| *x == self.sel).unwrap_or(0) as i64;
            let j = (i + by as i64).clamp(0, shown.len() as i64 - 1) as usize;
            if j as i64 != i {
                self.sel = shown[j];
                self.sel_id = ctx.lib.songs.get(self.sel).map(|e| e.id.clone()).unwrap_or_default();
                ctx.play(Sfx::UiScroll);
            }
        }
        self.reveal = true;
    }

    /// The places in the tree, in order (what ↑ ↓ walk through with the tree focused).
    fn tree_places(&self) -> Vec<Place> {
        let mut v = vec![Place::Library, Place::Studio, Place::Mine, Place::Player, Place::Packages, Place::HandMade, Place::Auto, Place::Genres];
        v.extend(places::genres(&self.index).into_iter().map(|(g, _)| Place::Genre(g)));
        v
    }

    fn tree_step(&mut self, ctx: &Ctx, by: i32) {
        let all = self.tree_places();
        let i = all.iter().position(|p| *p == self.place()).unwrap_or(0) as i32;
        let j = (i + by).clamp(0, all.len() as i32 - 1) as usize;
        if j as i32 != i {
            self.go(ctx, all[j].clone());
        }
    }
}

/// Open a folder in Finder / Explorer / the desktop's file manager.
fn open_folder(dir: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(windows)]
    let opener = "explorer";
    #[cfg(not(any(target_os = "macos", windows)))]
    let opener = "xdg-open";
    match std::process::Command::new(opener).arg(dir).spawn() {
        // Reap it so no zombie is left behind.
        Ok(mut c) => {
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
        Err(e) => elog!("[builder] couldn't open {}: {e}", dir.display()),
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
        self.refresh_index(ctx);
        if let Some((h, id, d)) = &mut self.loading {
            let (id, d) = (id.clone(), *d);
            if let Some(r) = h.poll().cloned() {
                self.loading = None;
                match (r, ctx.lib.find(&id).cloned()) {
                    (Ok(s), Some(e)) => {
                        ctx.put_cache(s.clone());
                        ctx.stop_preview(0.3);
                        return Some(Box::new(super::studio::Studio::new(ctx, e, Difficulty::from_index(d), s)));
                    }
                    (Err(err), _) => self.kit.toast(t!("editor.toast.open_failed", error = err), Level::Error),
                    _ => {}
                }
            }
            return None;
        }
        if let Some(next) = self.run_acts(ctx) {
            return Some(next);
        }
        self.fix_selection(ctx);
        self.sync_tags(ctx);
        // The genre field let go (Enter, Esc, Tab, a click elsewhere): save it.
        let in_genre = self.kit.focused(GENRE_FIELD);
        if self.genre_focus && !in_genre {
            self.save_genre(ctx);
        }
        self.genre_focus = in_genre;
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
        if self.online.click_publish {
            self.save_genre(ctx);
        }
        self.update_online(ctx);
        // The context menu has the keys while it's open.
        if !self.kit.overlay_open() {
            self.keys(ctx);
        }
        if let Some(e) = ctx.lib.songs.get(self.sel) {
            ctx.stage.set_colors(e.accent(), e.accent2());
        }
        if std::mem::take(&mut self.back) {
            self.save_genre(ctx);
            return Some(Box::new(super::title::Title::with_selection(ctx, 3)));
        }
        None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        ctx.ui.neutral = true;
        // Under an overlay the explorer's own widgets must not see the mouse (a click on the
        // overlay would also press the button beneath it).
        let real_mouse = ctx.ui.mouse;
        let overlay = self.online.maps_open || self.moods_open || self.confirm.is_some();
        if overlay {
            ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
        }
        self.draw_explorer(ctx);
        ctx.ui.mouse = real_mouse;
        if self.confirm.is_some() {
            self.draw_confirm(ctx);
        } else if self.online.maps_open {
            self.draw_my_maps(ctx);
        } else if self.moods_open {
            self.draw_moods(ctx);
        }
    }
}

/// QA (`--shot builder`): the explorer. Env: TOKI_SHOT_PLACE (library, studio, mine, player,
/// packages, hand, auto, genres, genre:<name>), TOKI_SHOT_VIEW (details | icons),
/// TOKI_SHOT_SONG, TOKI_SHOT_DIFF (0-3), TOKI_SHOT_QUERY (a search), TOKI_SHOT_SORT (name,
/// artist, bpm, length, charts, modified; a leading - sorts descending), TOKI_SHOT_MENU=1 (the
/// context menu), TOKI_SHOT_TREE=1 (keyboard in the tree), TOKI_SHOT_MOODS=1 (mood picker).
pub fn debug_builder(ctx: &mut Ctx) -> Box<dyn Scene> {
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    if !env("TOKI_SHOT_SONG").is_empty() {
        ctx.settings.last_song = Some(env("TOKI_SHOT_SONG"));
    }
    let mut h = EditorHub::new(ctx);
    if let Some(p) = Place::parse(&env("TOKI_SHOT_PLACE")) {
        h.nav = vec![Place::Library, p];
        h.at = 1;
    }
    if env("TOKI_SHOT_VIEW") == "icons" {
        h.view = View::Icons;
    }
    if let Ok(d) = env("TOKI_SHOT_DIFF").parse::<usize>() {
        h.diff = d.min(3);
    }
    h.query = env("TOKI_SHOT_QUERY");
    let sort = env("TOKI_SHOT_SORT");
    if let Some(c) = Col::ALL.into_iter().find(|c| c.label().eq_ignore_ascii_case(sort.trim_start_matches('-'))) {
        h.sort = c;
        h.desc = sort.starts_with('-');
    }
    h.menu_key = env("TOKI_SHOT_MENU") == "1";
    h.tree_focus = env("TOKI_SHOT_TREE") == "1";
    h.moods_open = env("TOKI_SHOT_MOODS") == "1";
    h.fix_selection(ctx);
    if let Some(e) = ctx.lib.songs.get(h.sel) {
        ctx.stage.snap_colors(e.accent(), e.accent2());
    }
    Box::new(h)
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
        "pending" => Some((t!("editor.pub.badge_review"), AMBER)),
        "rejected" => Some((t!("editor.pub.badge_rejected"), CORAL)),
        "hidden" => Some((t!("editor.pub.badge_down"), CORAL)),
        "suspended" => Some((t!("editor.pub.badge_suspended"), AMBER)),
        "public" => Some((t!("editor.pub.badge_public"), MINT)),
        _ => None,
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
            self.say(t!("editor.pub.log_in"), AMBER);
            return;
        };
        let Some(e) = ctx.lib.find_mut(&c.song) else { return };
        e.meta.credit = c.credit.trim().to_string();
        e.meta.source = c.source.trim().to_string();
        e.meta.rights_confirmed = true;
        if let Err(m) = e.save_meta() {
            ctx.play(Sfx::UiError);
            self.say(t!("editor.pub.save_failed", error = crate::i18n::upper(&m)), CORAL);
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
        let head = if c.updating { t!("editor.pub.update_map") } else { t!("editor.pane.publish") };
        draw::text_t(g, F::UiBold, head, x, r.y + 52.0, 15.0, 0.4, acc, Align::Left);
        let title = draw::fit(g, F::Hero, &crate::i18n::upper(&c.title), 40.0, 0.02, iw);
        draw::text_t(g, F::Hero, &title, x, r.y + 96.0, 40.0, 0.02, WHITE, Align::Left);
        let review = if c.updating {
            t!("editor.pub.review_update")
        } else {
            t!("editor.pub.review_new")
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
        let lines = wrap(g, F::UiSemi, t!("editor.pub.rights"), 19.0, 0.02, tr.w - 120.0);
        let ly0 = tr.y + tr.h / 2.0 - (lines.len() as f32 - 1.0) * 14.0;
        for (i, l) in lines.iter().enumerate() {
            draw::text_t(g, F::UiSemi, l, tr.x + 88.0, ly0 + i as f32 * 28.0, 19.0, 0.02, WHITE, Align::Left);
        }
        focus(g, tr, c.sel == 0);

        // Credit and source, saved into song.json.
        let fy = r.y + 318.0;
        draw::text_t(g, F::UiBold, t!("editor.pub.credit"), x, fy - 12.0, 14.0, 0.4, TEXT_DIM, Align::Left);
        draw::text_t(g, F::UiBold, t!("editor.pub.source"), x + iw / 2.0 + 10.0, fy - 12.0, 14.0, 0.4, TEXT_DIM, Align::Left);
        let cr = Rect::new(x, fy, iw / 2.0 - 10.0, 54.0);
        let sr = Rect::new(x + iw / 2.0 + 10.0, fy, iw / 2.0 - 10.0, 54.0);
        let opts = |ph: &'static str| FieldOpts { max_chars: 200, placeholder: ph, scene_keys: true, ..FieldOpts::default() };
        if ctx.ui.text_field_ex(&ctx.gfx, CREDIT_FIELD, cr, "", &mut c.credit, &opts(t!("editor.pub.credit_ph"))) {
            c.sel = 1;
        }
        if ctx.ui.text_field_ex(&ctx.gfx, SOURCE_FIELD, sr, "", &mut c.source, &opts(t!("editor.pub.source_ph"))) {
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
            (t!("editor.pub.need_credit"), AMBER)
        } else {
            (t!("editor.pub.credit_shown"), TEXT_DIM)
        };
        draw::text_t(g, F::UiSemi, hint, x, fy + 84.0, 16.0, 0.02, hc, Align::Left);

        // The rules, in the browser.
        let ly = r.y + 470.0;
        draw::text_t(g, F::UiBold, t!("editor.pub.rules"), x, ly - 12.0, 14.0, 0.4, TEXT_DIM, Align::Left);
        let gr = Rect::new(x, ly, 300.0, 46.0);
        let tr2 = Rect::new(x + 316.0, ly, 200.0, 46.0);
        if ctx.ui.chip(&ctx.gfx, "pub_guidelines", gr, t!("editor.pub.guidelines"), false, acc) {
            c.act = Some(ConfirmAct::Link("/guidelines"));
            c.sel = 3;
        }
        if ctx.ui.chip(&ctx.gfx, "pub_terms", tr2, t!("editor.pub.terms"), false, acc) {
            c.act = Some(ConfirmAct::Link("/terms"));
            c.sel = 4;
        }
        let g = &ctx.gfx;
        draw::text_t(g, F::Ui, t!("editor.pub.browser"), x + 536.0, ly + 23.0, 15.0, 0.02, TEXT_FAINT, Align::Left);
        focus(g, gr, c.sel == 3);
        focus(g, tr2, c.sel == 4);

        // Publish / cancel.
        let by = r.y + h - 128.0;
        let pr = Rect::new(r.x + w - 50.0 - 560.0, by, 330.0, 62.0);
        let xr = Rect::new(r.x + w - 50.0 - 210.0, by, 210.0, 62.0);
        let label = if c.updating { t!("editor.pub.update") } else { t!("editor.pub.publish") };
        if ctx.ui.button_ex(&ctx.gfx, "pub_go", pr, label, true, c.tick) || (!c.tick && ctx.ui.hover(pr) && ctx.ui.pressed && !ctx.ui.consumed) {
            ctx.ui.consumed = true;
            c.act = Some(ConfirmAct::Publish);
        }
        if ctx.ui.button(&ctx.gfx, "pub_cancel", xr, t!("editor.lyr.cancel"), false) {
            c.act = Some(ConfirmAct::Cancel);
        }
        let g = &ctx.gfx;
        focus(g, pr, c.sel == 5);
        focus(g, xr, c.sel == 6);
        if !c.tick {
            let nc = mix(TEXT_DIM, CORAL, clamp01(c.nudge / 0.3));
            draw::text_t(g, F::UiSemi, t!("editor.pub.tick"), x, by + 31.0, 16.0, 0.02, nc, Align::Left);
        }
        hint_bar(g, r.x + w - 50.0, r.y + h - 38.0, &[("↑ ↓", t!("editor.pub.key_move")), ("ENTER", t!("editor.pub.key_select")), ("ESC", t!("editor.lyr.cancel"))]);
    }

    /// Why the selected song can't be published (None = it can).
    fn publish_blocker(ctx: &Ctx, e: &SongEntry) -> Option<&'static str> {
        if e.protected() {
            return Some(t!("editor.pub.no_protected"));
        }
        if e.player {
            return Some(t!("editor.pub.no_player"));
        }
        if ctx.online.studio_known(&e.id) == Some(true) && publish::saved_id(&e.dir).is_none() {
            return Some(t!("editor.pub.no_studio"));
        }
        match ctx.account.status {
            Status::Online => None,
            Status::Offline => Some(t!("editor.pub.offline")),
            _ => Some(t!("editor.pub.log_in")),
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
            // The publish id in the song folder may have changed.
            self.index_rev = None;
            let dir = self.online.job_dir.take();
            let updating = self.online.updating;
            match r {
                Ok(song) => {
                    if let Some(d) = &dir {
                        publish::save_id(d, &song.id);
                    }
                    ctx.play(Sfx::UiSelect);
                    let t = crate::i18n::upper(&song.title);
                    if song.status == "pending" {
                        self.say(t!("editor.pub.sent", title = t), MINT);
                    } else {
                        self.say(if updating { t!("editor.pub.updated", title = t) } else { t!("editor.pub.published", title = t) }, MINT);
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
                    self.say(t!("editor.pub.gone"), AMBER);
                }
                Err(PublishError::Api(e)) if e.code() == Some("song_hidden_by_moderators") => {
                    self.online.maps = None;
                    self.online.maps_tried = false;
                    ctx.play(Sfx::UiError);
                    self.say(t!("editor.pub.taken_down"), CORAL);
                }
                Err(e) => {
                    if let PublishError::Api(ApiError::Unauthorized) = &e {
                        ctx.account.on_unauthorized();
                    }
                    ctx.play(Sfx::UiError);
                    let m = crate::i18n::upper(&e.message());
                    self.say(t!("editor.pub.not_published", error = m), CORAL);
                }
            }
        }
        if let Some(r) = poll(&mut self.online.unpublish_job) {
            self.index_rev = None;
            match r {
                Ok(id) => {
                    // The song that was unpublished, whichever one is selected now.
                    for e in &ctx.lib.songs {
                        if publish::saved_id(&e.dir).as_deref() == Some(id.as_str()) {
                            publish::forget_id(&e.dir);
                        }
                    }
                    self.say(t!("editor.pub.unpublished"), MINT);
                    self.online.maps = None;
                    self.online.maps_tried = false;
                }
                Err(e) => {
                    let m = crate::i18n::upper(&e.message());
                    self.say(t!("editor.pub.unpublish_failed", error = m), CORAL);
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
            self.index_rev = None;
            match r {
                Ok(id) => {
                    for e in &ctx.lib.songs {
                        if publish::saved_id(&e.dir).as_deref() == Some(id.as_str()) {
                            publish::forget_id(&e.dir);
                        }
                    }
                    self.say(t!("editor.pub.deleted"), MINT);
                }
                Err(e) => {
                    let m = crate::i18n::upper(&e.message());
                    self.say(t!("editor.pub.delete_failed", error = m), CORAL);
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
                            self.say(t!("editor.pub.not_yet", error = crate::i18n::upper(&m)), CORAL);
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
                    self.say(t!("editor.pub.unpublish_again"), AMBER);
                }
            }
        }
        if std::mem::take(&mut self.online.click_maps) {
            if let Some(t) = token.clone() {
                self.online.maps_open = true;
                self.online.maps_job = Some(spawn(move || crate::online::types::my_songs(&t)));
            } else {
                self.say(t!("editor.pub.log_in_maps"), AMBER);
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

    /// The 38 moods as toggle chips (max 5 on), in the Studio's dialog style.
    fn draw_moods(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let Some(e) = ctx.lib.songs.get(self.sel).cloned() else { return };
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BLACK, 0.55));
        let cols = 5;
        let (cw, ch, gap) = (176.0, 38.0, 8.0);
        let rows = crate::song::MOODS.len().div_ceil(cols);
        let w = cols as f32 * (cw + gap) - gap + 60.0;
        let h = rows as f32 * (ch + gap) - gap + 200.0;
        let r = Rect::new((vw - w) / 2.0, (vh - h) / 2.0, w, h);
        draw_rectangle(r.x + 6.0, r.y + 8.0, r.w, r.h, kit::SHADOW);
        draw::chamfer(r, 10.0, kit::PANEL_HEAD);
        draw::chamfer_line(r, 10.0, 1.0, kit::HAIR_HI);
        let g = &ctx.gfx;
        let x = r.x + 30.0;
        crate::scenes::studio::icons::draw(crate::scenes::studio::icons::Icon::Palette, vec2(x + 9.0, r.y + 36.0), 18.0, acc);
        let title = draw::fit(g, F::UiBold, &t!("editor.moods.title", title = e.meta.title), 17.0, 0.04, w - 100.0);
        draw::text_t(g, F::UiBold, &title, x + 28.0, r.y + 37.0, 17.0, 0.04, WHITE, Align::Left);
        let sub = t!("editor.moods.sub", n = e.meta.moods.len());
        draw::text_t(g, F::Ui, &sub, x, r.y + 70.0, 14.0, 0.0, TEXT_DIM, Align::Left);
        let mut toggled = None;
        for (i, m) in crate::song::MOODS.iter().enumerate() {
            let c = Rect::new(x + (i % cols) as f32 * (cw + gap), r.y + 96.0 + (i / cols) as f32 * (ch + gap), cw, ch);
            let on = e.meta.moods.iter().any(|x| x == m);
            let over = ctx.ui.hover(c);
            if over && ctx.ui.pressed && !ctx.ui.consumed {
                ctx.ui.consumed = true;
                self.mood_sel = i;
                toggled = Some(*m);
            }
            let fill = if on { alpha(acc, 0.22) } else if over { kit::PANEL_HI } else { kit::FIELD };
            draw_rectangle(c.x, c.y, c.w, c.h, fill);
            kit::hair(c, if on { acc } else if over { kit::HAIR_HI } else { kit::HAIR });
            if i == self.mood_sel {
                kit::hair(kit::grow(c, 3.0), alpha(WHITE, 0.75));
            }
            let g = &ctx.gfx;
            if on {
                crate::scenes::studio::icons::draw(crate::scenes::studio::icons::Icon::Check, vec2(c.x + 16.0, c.y + c.h / 2.0), 14.0, brighten(acc, 0.35));
            }
            let name = draw::fit(g, F::UiSemi, mood_name(m), 14.0, 0.02, c.w - 40.0);
            draw::text_t(g, F::UiSemi, &name, c.x + 32.0, c.y + c.h / 2.0 + 1.0, 14.0, 0.02, if on { WHITE } else { TEXT }, Align::Left);
        }
        if let Some(m) = toggled {
            self.toggle_mood(ctx, m);
        }
        let by = r.y + r.h - 58.0;
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "moods_done", Rect::new(r.x + r.w - 30.0 - 150.0, by, 150.0, 36.0), t!("editor.moods.done"), None, true, true) {
            self.moods_open = false;
        }
        let g = &ctx.gfx;
        let keys = if crate::prompts::active() { t!("editor.moods.keys_pad") } else { t!("editor.moods.keys") };
        draw::text_t(g, F::Ui, keys, x, by + 19.0, 13.0, 0.0, TEXT_FAINT, Align::Left);
    }

    fn draw_my_maps(&mut self, ctx: &mut Ctx) {
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.82));
        let pr = Rect::new(vw / 2.0 - 520.0, 160.0, 1040.0, 760.0);
        draw::chamfer(pr, 24.0, alpha(hex(0x1b1e21), 0.97));
        draw::chamfer_line(pr, 24.0, 1.5, alpha(acc, 0.7));
        draw::text_t(&ctx.gfx, F::Hero, t!("editor.pane.my_maps"), pr.x + 50.0, pr.y + 60.0, 48.0, 0.0, WHITE, Align::Left);
        let x = pr.x + 50.0;
        let mut y = pr.y + 130.0;
        match self.online.maps.clone() {
            None => draw::text_t(&ctx.gfx, F::UiBold, t!("editor.maps.loading"), x, y, 16.0, 0.2, TEXT_DIM, Align::Left),
            Some(Err(e)) => draw::text_t(&ctx.gfx, F::UiBold, &crate::i18n::upper(&e.message()), x, y, 16.0, 0.2, CORAL, Align::Left),
            Some(Ok(list)) if list.is_empty() => {
                draw::text_t(&ctx.gfx, F::UiSemi, t!("editor.maps.empty"), x, y, 18.0, 0.02, TEXT_DIM, Align::Left)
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
                    draw::text_t(&ctx.gfx, F::UiSemi, &t!("editor.maps.above", n = first), pr.x + pr.w - 60.0, pr.y + 66.0, 15.0, 0.02, TEXT_DIM, Align::Right);
                }
                let mut shown = 0;
                for (i, m) in list.iter().enumerate().skip(first) {
                    let (st, note) = self.map_state(ctx, &m.id);
                    let note = note.trim().to_string();
                    let (line, c) = match st.as_str() {
                        "pending" => (t!("editor.maps.pending").to_string(), AMBER),
                        "rejected" if note.is_empty() => (t!("editor.maps.rejected").to_string(), CORAL),
                        "rejected" => (t!("editor.maps.rejected_note", note = note), CORAL),
                        "hidden" if note.is_empty() => (t!("editor.maps.hidden").to_string(), CORAL),
                        "hidden" => (note.clone(), CORAL),
                        "suspended" if note.is_empty() => (t!("editor.maps.suspended").to_string(), AMBER),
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
                    let t = draw::fit(g, F::UiBold, &crate::i18n::upper(&m.title), 22.0, 0.04, 480.0);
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
                    draw::text_t(g, F::Ui, &format!("{}  ·  {}  ·  {}", m.artist, tn!("editor.maps.plays", m.plays, num = thousands(m.plays)), diffs), x, y + 26.0, 14.0, 0.04, TEXT_DIM, Align::Left);
                    for (k, l) in lines.iter().enumerate() {
                        draw::text_t(g, F::UiSemi, l, x, y + 48.0 + k as f32 * 20.0, 14.0, 0.02, c, Align::Left);
                    }
                    if crate::online::types::disputable(&st) && ctx.ui.chip(&ctx.gfx, &format!("wrong{}", m.id), Rect::new(pr.x + pr.w - 290.0, y + 26.0, 230.0, 32.0), t!("editor.pane.wrong"), false, CORAL) {
                        self.online.map_sel = i;
                        self.online.click_wrong = Some(m.id.clone());
                    }
                    let confirm = self.online.confirm_id.as_deref() == Some(m.id.as_str()) && self.online.confirm > 0.0;
                    if ctx.ui.chip(&ctx.gfx, &format!("del{}", m.id), Rect::new(pr.x + pr.w - 230.0, y - 16.0, 170.0, 36.0), if confirm { t!("editor.pane.sure") } else { t!("editor.ins.delete") }, confirm, CORAL) {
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
                    draw::text_t(&ctx.gfx, F::UiSemi, &t!("editor.maps.below", n = below), x, y - 14.0, 15.0, 0.02, TEXT_DIM, Align::Left);
                }
            }
        }
        if let Some((m, c, t)) = &self.online.msg {
            draw::text_t(&ctx.gfx, F::UiBold, m, x, pr.y + pr.h - 66.0, 14.0, 0.1, alpha(*c, clamp01(*t / 0.4)), Align::Left);
        }
        if ctx.ui.button(&ctx.gfx, "maps_close", Rect::new(pr.x + pr.w - 230.0, pr.y + pr.h - 96.0, 180.0, 60.0), t!("editor.maps.close"), false) {
            self.online.click_close = true;
        }
        let hidden_sel = match &self.online.maps {
            Some(Ok(list)) => list.get(self.online.map_sel).map(|m| crate::online::types::disputable(&self.map_state(ctx, &m.id).0)).unwrap_or(false),
            _ => false,
        };
        let mut hints = vec![("↑ ↓", t!("editor.maps.key_map"))];
        if hidden_sel {
            hints.push(("ENTER", t!("editor.maps.key_dispute")));
        }
        hints.push(("P", t!("editor.ins.delete")));
        hints.push(("ESC", t!("editor.maps.close")));
        hint_bar(&ctx.gfx, pr.x + pr.w - 270.0, pr.y + pr.h - 66.0, &hints);
    }
}
