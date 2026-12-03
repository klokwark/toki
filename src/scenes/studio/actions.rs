//! The Studio's core actions and their commands: file, edit, selection, tools, balls,
//! animation, markers, playback, help. Also the transport (own audio or the game preview),
//! keyboard handling, autosave and the editor-only `studio.json`.

use std::path::PathBuf;

use super::commands::{Command, Menu};
use super::icons::Icon;
use super::*;
use crate::audio::MusicOpts;
use crate::input::{is_key_down, is_key_pressed};
use toki_level::doc::{Action, Blend, Layer, LayerKind, Modulator, ShapeKind, Source, Track, Trigger, Value, When};

fn has_sel(s: &Studio) -> bool {
    !s.sel.notes().is_empty()
}

fn has_clip(s: &Studio) -> bool {
    !s.clip.is_empty()
}

fn is_dev(_: &Studio) -> bool {
    crate::dev::dev_machine()
}

macro_rules! tool_cmd {
    ($id:literal, $label:literal, $keys:literal, $icon:expr, $tool:expr) => {
        Command::new($id, $label, Menu::Edit, $keys, |s, _| s.tool = $tool).icon($icon).check(|s| s.tool == $tool)
    };
}

macro_rules! kind_cmd {
    ($id:literal, $label:literal, $keys:literal, $i:expr) => {
        Command::new($id, $label, Menu::Balls, $keys, |s, _| s.pick_kind($i)).icon(Icon::Ball).check(|s| s.kind == $i)
    };
}

macro_rules! copy_cmd {
    ($id:literal, $label:literal, $d:expr) => {
        Command::new($id, $label, Menu::Chart, "", |s, _| s.copy_chart_to($d)).when(|s| s.diff != $d)
    };
}

macro_rules! rate_cmd {
    ($id:literal, $label:literal, $r:expr) => {
        Command::new($id, $label, Menu::Playback, "", |s, c| s.set_rate(c, $r)).check(|s| (s.rate - $r).abs() < 1e-3)
    };
}

macro_rules! layer_cmd {
    ($id:literal, $label:literal, $kind:expr, $icon:expr) => {
        Command::new($id, $label, Menu::Animate, "", |s, _| s.add_layer($kind)).icon($icon)
    };
}

pub(super) fn commands() -> Vec<Command> {
    vec![
        // ---- File
        Command::new("save", "Save", Menu::File, "Ctrl+S", |s, c| s.save(c)).icon(Icon::Save),
        Command::new("test", "Play-test from here", Menu::File, "Enter", |s, c| s.test_play(c)).icon(Icon::Test),
        Command::new("export", "Export .toki package", Menu::File, "Ctrl+E", |s, c| s.export(c)).icon(Icon::Export).when(is_dev),
        Command::new("revert", "Revert to saved", Menu::File, "", |s, _| s.revert()).icon(Icon::History).sep().when(|s| s.p.dirty()),
        Command::new("folder", "Show the song folder", Menu::File, "", |s, _| s.show_folder()).icon(Icon::Folder),
        Command::new("close", "Close the Studio", Menu::File, "Ctrl+W", |s, _| s.pending.push(Do::Back)).icon(Icon::Close).sep(),
        // ---- Edit
        Command::new("undo", "Undo", Menu::Edit, "Ctrl+Z", |s, _| s.undo()).icon(Icon::Undo),
        Command::new("redo", "Redo", Menu::Edit, "Ctrl+Shift+Z / Ctrl+Y", |s, _| s.redo()).icon(Icon::Redo),
        Command::new("cut", "Cut", Menu::Edit, "Ctrl+X", |s, _| s.cut()).icon(Icon::Knife).sep().when(has_sel),
        Command::new("copy", "Copy", Menu::Edit, "Ctrl+C", |s, _| s.copy()).icon(Icon::Duplicate).when(has_sel),
        Command::new("paste", "Paste at the playhead", Menu::Edit, "Ctrl+V", |s, _| s.paste()).icon(Icon::Paste).when(has_clip),
        Command::new("duplicate", "Duplicate after the selection", Menu::Edit, "Ctrl+D", |s, _| s.duplicate()).icon(Icon::Duplicate).when(has_sel),
        Command::new("delete", "Delete", Menu::Edit, "Delete / Backspace", |s, _| s.delete_selection()).icon(Icon::Trash),
        Command::new("sel_all", "Select all balls", Menu::Edit, "Ctrl+A", |s, _| s.select_all()).icon(Icon::Select).sep(),
        Command::new("sel_none", "Select nothing", Menu::Edit, "Ctrl+Shift+A", |s, _| s.sel = Sel::None),
        Command::new("sel_invert", "Invert the ball selection", Menu::Edit, "Ctrl+I", |s, _| s.select_invert()),
        Command::new("sel_kind", "Select balls of the same kind", Menu::Edit, "Alt+K", |s, _| s.select_same_kind()).when(has_sel),
        Command::new("sel_section", "Select the balls of this section", Menu::Edit, "Alt+S", |s, _| s.select_section()),
        Command::new("sel_after", "Select the balls after the playhead", Menu::Edit, "Alt+A", |s, _| s.select_after()),
        tool_cmd!("tool_select", "Select tool", "V", Icon::Select, Tool::Select).sep(),
        tool_cmd!("tool_draw", "Draw tool", "D", Icon::Pen, Tool::Draw),
        tool_cmd!("tool_path", "Path tool", "P", Icon::Path, Tool::Path),
        tool_cmd!("tool_speed", "Speed tool", "S", Icon::Speed, Tool::Speed),
        tool_cmd!("tool_erase", "Erase tool", "E", Icon::Eraser, Tool::Erase),
        tool_cmd!("tool_knife", "Knife tool", "J", Icon::Knife, Tool::Knife),
        tool_cmd!("tool_pattern", "Pattern brush", "B", Icon::Brush, Tool::Pattern),
        tool_cmd!("tool_stretch", "Stretch tool", "T", Icon::Stretch, Tool::Stretch),
        tool_cmd!("tool_hand", "Hand tool", "H", Icon::Hand, Tool::Hand),
        // ---- Balls
        kind_cmd!("kind_tap", "Tap", "1", 0),
        kind_cmd!("kind_smash", "Smash", "2", 1),
        kind_cmd!("kind_chain", "Chain", "3", 2),
        kind_cmd!("kind_spike", "Spike", "4", 3),
        kind_cmd!("kind_slide", "Slide", "5", 4),
        kind_cmd!("kind_curve", "Curve", "6", 5),
        kind_cmd!("kind_prism", "Prism", "7", 6),
        kind_cmd!("kind_comet", "Comet", "8", 7),
        kind_cmd!("kind_eclipse", "Eclipse", "9", 8),
        Command::new("mirror", "Mirror", Menu::Balls, "Shift+M", |s, _| s.mirror()).icon(Icon::Mirror).sep().when(has_sel),
        Command::new("generate", "Generate this chart", Menu::Chart, "", |s, _| s.generate()).icon(Icon::Wand),
        Command::new("clear_chart", "Clear this chart", Menu::Chart, "", |s, _| s.clear_chart()).icon(Icon::Trash),
        copy_cmd!("copy_easy", "Copy chart to EASY", Difficulty::Easy).sep(),
        copy_cmd!("copy_normal", "Copy chart to NORMAL", Difficulty::Normal),
        copy_cmd!("copy_hard", "Copy chart to HARD", Difficulty::Hard),
        copy_cmd!("copy_expert", "Copy chart to EXPERT", Difficulty::Expert),
        copy_cmd!("copy_ultra", "Copy chart to ULTRA", Difficulty::Ultra),
        // ---- Animate
        Command::new("key_all", "Key every prop of the selection", Menu::Animate, "K", |s, _| s.key_selected_target_here()).icon(Icon::Key),
        layer_cmd!("layer_rect", "Add a shape layer", LayerKind::Shape(ShapeKind::Rect), Icon::Shape).sep(),
        layer_cmd!("layer_ring", "Add a ring layer", LayerKind::Shape(ShapeKind::Ring), Icon::Ring),
        layer_cmd!("layer_text", "Add a text layer", LayerKind::Text, Icon::Text),
        layer_cmd!("layer_image", "Add a picture layer", LayerKind::Image, Icon::Image),
        layer_cmd!("layer_particles", "Add a particles layer", LayerKind::Particles, Icon::Particles),
        layer_cmd!("layer_spectrum", "Add a spectrum layer", LayerKind::Spectrum, Icon::Spectrum),
        layer_cmd!("layer_lasers", "Add a lasers layer", LayerKind::Lasers, Icon::Laser),
        Command::new("add_mod", "Add a modulator", Menu::Animate, "", |s, _| s.add_modulator()).icon(Icon::Sine).sep(),
        Command::new("add_trigger", "Add a trigger", Menu::Animate, "", |s, _| s.add_trigger()).icon(Icon::Bolt),
        Command::new("marker_add", "Add a marker at the playhead", Menu::Animate, "M", |s, _| s.add_marker()).icon(Icon::Marker).sep(),
        Command::new("marker_prev", "Previous marker", Menu::Animate, "[", |s, _| s.jump_marker(-1)),
        Command::new("marker_next", "Next marker", Menu::Animate, "]", |s, _| s.jump_marker(1)),
        // ---- Playback
        Command::new("play", "Play / pause", Menu::Playback, "Space", |s, c| s.toggle_play(c)).icon(Icon::Play),
        Command::new("to_start", "Go to the start", Menu::Playback, "Home", |s, c| s.seek(c, 0.0)).icon(Icon::Prev),
        Command::new("to_end", "Go to the end", Menu::Playback, "End", |s, c| {
            let d = s.p.duration();
            s.seek(c, d)
        })
        .icon(Icon::Next),
        Command::new("bar_prev", "Previous bar", Menu::Playback, "PageUp", |s, c| s.step_bar(c, -1)),
        Command::new("bar_next", "Next bar", Menu::Playback, "PageDown", |s, c| s.step_bar(c, 1)),
        Command::new("loop", "Loop", Menu::Playback, "L", |s, _| s.looping = !s.looping).icon(Icon::Loop).sep().check(|s| s.looping),
        Command::new("loop_sel", "Loop the selection", Menu::Playback, "Shift+L", |s, _| s.loop_selection()).when(has_sel),
        Command::new("loop_section", "Loop this section", Menu::Playback, "Alt+L", |s, _| s.loop_section()),
        Command::new("metronome", "Metronome", Menu::Playback, "Alt+M", |s, _| s.metronome = !s.metronome).icon(Icon::Metronome).sep().check(|s| s.metronome),
        Command::new("hitsounds", "Hit sounds", Menu::Playback, "Alt+H", |s, _| s.hitsounds = !s.hitsounds).icon(Icon::Speaker).check(|s| s.hitsounds),
        rate_cmd!("rate_100", "Speed 100%", 1.0).sep(),
        rate_cmd!("rate_75", "Speed 75%", 0.75),
        rate_cmd!("rate_50", "Speed 50%", 0.5),
        rate_cmd!("rate_25", "Speed 25%", 0.25),
        Command::new("tap", "Tap tempo", Menu::Playback, "Shift+T", |s, _| s.tap()).icon(Icon::Metronome).sep(),
        // ---- Help
        Command::new("palette", "Command palette", Menu::Help, "Ctrl+K / Ctrl+Shift+P", |s, _| s.palette = Some((String::new(), 0))).icon(Icon::Search),
        Command::new("help", "Keyboard shortcuts", Menu::Help, "F1", |s, _| s.help = !s.help).icon(Icon::Keyboard),
    ]
}

/// Snapshot file for crash recovery.
fn autosave_path(id: &str) -> PathBuf {
    crate::song::data_dir().join("studio-autosave").join(format!("{id}.json"))
}

/// Editor-only state kept next to the song (packages skip it).
#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Meta {
    markers: Vec<Marker>,
    loop_in: f64,
    loop_out: f64,
    looping: bool,
    t: f64,
    tool: String,
    kind: usize,
    snap: usize,
    view: String,
    left_w: f32,
    right_w: f32,
    tl_h: f32,
    pps: f32,
}

const META_FILE: &str = "studio.json";

impl Studio {
    pub(super) fn run_cmd(&mut self, ctx: &mut Ctx, id: &str) {
        if let Some(c) = self.cmds.iter().find(|c| c.id == id).copied() {
            if (c.enabled)(self) {
                self.p.name_next(c.text());
                (c.run)(self, ctx);
            }
        }
    }

    // ------------------------------------------------------------ keyboard

    pub(super) fn keys(&mut self, ctx: &mut Ctx) {
        if self.palette.is_some() || self.kit.overlay_open() {
            return;
        }
        if is_key_pressed(KeyCode::Escape) && !self.kit.typing() && !ctx.ui.typing() {
            if self.help {
                self.help = false;
            } else if self.tool != Tool::Select {
                self.tool = Tool::Select;
            } else if self.sel != Sel::None {
                self.sel = Sel::None;
            } else {
                self.pending.push(Do::Back);
            }
            return;
        }
        if ctx.ui.typing() || self.kit.typing() {
            return;
        }
        if let Some(i) = commands::pressed(&self.cmds) {
            let id = self.cmds[i].id;
            self.pending.push(Do::Cmd(id));
            return;
        }
        // Arrows: nudge the selection, or step the playhead.
        let (left, right, up, down) = (is_key_pressed(KeyCode::Left), is_key_pressed(KeyCode::Right), is_key_pressed(KeyCode::Up), is_key_pressed(KeyCode::Down));
        if !(left || right || up || down) {
            return;
        }
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let step = self.p.beat_len() / self.snap_div() as f64 * if shift { 4.0 } else { 1.0 };
        let sel = self.sel_notes();
        if !sel.is_empty() {
            self.p.checkpoint_named(t!("editor.hist.nudge"));
            let dt = if left { -step } else if right { step } else { 0.0 };
            let dx = if up { 0.05 } else if down { -0.05 } else { 0.0 } * if shift { 4.0 } else { 1.0 };
            for &j in &sel {
                let dur = self.p.duration();
                if let Some(n) = self.notes_mut().get_mut(j) {
                    n.t = (n.t + dt).clamp(0.0, dur);
                    n.x = (n.x + dx).clamp(-1.0, 1.0);
                    if let Some(e) = n.end_t.as_mut() {
                        *e += dt;
                    }
                    if let Some(e) = n.end_x.as_mut() {
                        *e = (*e + dx).clamp(-1.0, 1.0);
                    }
                }
            }
            self.sort_notes();
        } else if left || right {
            let t = self.p.snap(self.t + if left { -step } else { step }, self.snap_div());
            self.pending.push(Do::Seek(t));
        }
    }

    // ------------------------------------------------------------ transport

    fn own_audio(&self) -> bool {
        self.view.game.is_none()
    }

    pub(super) fn play(&mut self, ctx: &mut Ctx) {
        if self.t >= self.p.duration() - 0.05 {
            self.t = 0.0;
        }
        if self.own_audio() {
            ctx.audio.play_music(self.p.song.buffer.clone(), self.t.max(0.0), MusicOpts { volume: 1.0, fade_in: 0.02, loop_region: None, rate: self.rate as f64, seamless: false });
            ctx.audio.set_lowpass(22000.0, 0.0);
        } else if let Some(g) = self.view.game.as_mut() {
            g.studio_set_rate(ctx, self.rate as f64);
            g.studio_seek(ctx, self.t);
            g.studio_play(ctx, true);
        }
        self.playing = true;
        self.sched = self.t;
    }

    pub(super) fn stop(&mut self, ctx: &mut Ctx) {
        if !self.playing {
            return;
        }
        if let Some(g) = self.view.game.as_mut() {
            if g.studio_playing() {
                g.studio_play(ctx, false);
            }
        }
        ctx.audio.stop_music(0.05);
        self.playing = false;
    }

    pub(super) fn toggle_play(&mut self, ctx: &mut Ctx) {
        if self.playing {
            self.stop(ctx);
        } else {
            self.play(ctx);
        }
    }

    pub(super) fn seek(&mut self, ctx: &mut Ctx, t: f64) {
        self.t = t.clamp(0.0, self.p.duration());
        if self.playing {
            self.play(ctx);
        } else if let Some(g) = self.view.game.as_mut() {
            g.studio_seek(ctx, self.t);
        }
    }

    pub(super) fn set_rate(&mut self, ctx: &mut Ctx, r: f32) {
        self.rate = r;
        if let Some(g) = self.view.game.as_mut() {
            g.studio_set_rate(ctx, r as f64);
        } else if self.playing {
            self.stop(ctx);
            self.play(ctx);
        }
    }

    fn step_bar(&mut self, ctx: &mut Ctx, dir: i64) {
        let bar = self.p.beat_len() * 4.0;
        let pos = (self.t - self.p.level.offset) / bar;
        let k = if dir > 0 { (pos + 1e-6).floor() + 1.0 } else { (pos - 1e-6).ceil() - 1.0 };
        let t = self.p.level.offset + k * bar;
        self.seek(ctx, t);
    }

    /// Every frame: follow the clock, loop, schedule metronome / hit ticks.
    pub(super) fn transport_update(&mut self, ctx: &mut Ctx) {
        if !self.playing {
            return;
        }
        let game_clock = self.view.game.as_ref().filter(|g| g.studio_playing()).map(|g| g.studio_time());
        self.t = match game_clock {
            Some(t) => t,
            None => ctx.audio.music_time().unwrap_or(self.t + ctx.dt as f64 * self.rate as f64),
        };
        if self.looping && self.loop_out > self.loop_in + 0.05 && self.t >= self.loop_out {
            let t = self.loop_in;
            self.seek(ctx, t);
            return;
        }
        let ahead = self.t + 0.25;
        if self.metronome {
            let (o, b) = (self.p.level.offset, self.p.beat_len());
            let mut k = ((self.sched - o) / b).floor() as i64 + 1;
            loop {
                let bt = o + k as f64 * b;
                if bt > ahead {
                    break;
                }
                if bt > self.sched {
                    let s = if k.rem_euclid(4) == 0 { Sfx::MetroAccent } else { Sfx::Metro };
                    ctx.sfx.play_at(&mut ctx.audio, s, 0.8, bt);
                }
                k += 1;
            }
        }
        if self.hitsounds && self.own_audio() {
            for n in self.p.level.notes[self.diff.index()].iter() {
                if n.t > self.sched && n.t <= ahead && n.kind != NoteKind::Spike {
                    let s = if n.kind == NoteKind::Chain { Sfx::HitSoft } else { Sfx::Hit };
                    ctx.sfx.play_tool_at(&mut ctx.audio, s, 0.8, n.t);
                }
            }
        }
        self.sched = self.sched.max(ahead);
        if self.t >= self.p.duration() {
            self.stop(ctx);
        }
    }

    fn loop_selection(&mut self) {
        let sel = self.sel_notes();
        if let (Some(&a), Some(&b)) = (sel.first(), sel.last()) {
            let (t0, t1) = (self.notes()[a].t, self.notes()[b].end());
            let pad = self.p.beat_len();
            self.loop_in = (t0 - pad).max(0.0);
            self.loop_out = t1 + pad;
            self.looping = true;
        }
    }

    fn loop_section(&mut self) {
        if let Some(p) = self.p.level.show.parts.iter().find(|p| self.t >= p.t && self.t < p.end) {
            self.loop_in = p.t;
            self.loop_out = p.end;
            self.looping = true;
        }
    }

    // ------------------------------------------------------------ file

    pub(super) fn save(&mut self, ctx: &mut Ctx) {
        match self.p.save() {
            Ok(w) if w.is_empty() => self.say(t!("editor.toast.nothing_to_save"), TEXT_DIM),
            Ok(w) => {
                if let Some(e) = ctx.lib.find_mut(&self.p.entry.id) {
                    e.meta = self.p.entry.meta.clone();
                    e.refresh_charts();
                }
                self.say(t!("editor.toast.saved", list = w.join(", ")), MINT);
                ctx.play(Sfx::UiSelect);
                let _ = std::fs::remove_file(autosave_path(&self.p.entry.id));
            }
            Err(e) => {
                self.say(t!("editor.toast.save_failed", error = e), CORAL);
                ctx.play(Sfx::UiError);
            }
        }
        self.save_meta();
    }

    pub(super) fn revert(&mut self) {
        self.p.revert();
        self.sel = Sel::None;
        self.say(t!("editor.toast.reverted"), AMBER);
    }

    fn show_folder(&self) {
        crate::share::reveal(&self.p.entry.dir.join("song.json"));
    }

    /// Play the current difficulty from two seconds before the playhead; Esc comes back here
    /// with everything as it was (nothing is saved for this).
    pub(super) fn test_play(&mut self, ctx: &mut Ctx) {
        self.stop(ctx);
        self.save_meta();
        let chart = self.p.chart(self.diff);
        let mut back = Studio::open(ctx, self.p.entry.clone(), self.diff, self.p.song.clone(), false);
        back.p = self.p.clone();
        back.t = self.t;
        back.sel = self.sel.clone();
        back.tl.t0 = self.tl.t0;
        back.tl.pps = self.tl.pps;
        back.tool = self.tool;
        back.view.mode = self.view.mode;
        let mut entry = self.p.entry.clone();
        entry.meta.bpm = self.p.level.bpm;
        entry.meta.offset = self.p.level.offset;
        let launch = crate::scenes::game::Launch {
            entry,
            diff: self.diff,
            chart,
            song: self.p.song.clone(),
            // The demo recording shows the level played well: the human-like bot plays it.
            mods: crate::scenes::game::Mods { no_fail: true, bot: self.demo.is_some(), ..Default::default() },
            start_at: (self.t - 2.0).max(0.0),
            return_to: Some(Box::new(back)),
            tutorial: false,
        };
        let mut game = crate::scenes::game::Game::new(ctx, launch);
        game.studio_set_show(self.p.level.show.clone());
        // A level without a document keeps its built-in look; one with layers plays them.
        if self.p.level.doc != toki_level::doc::LevelDoc::new() || self.p.entry.has(toki_level::doc::DOC_FILE) {
            game.studio_set_doc(self.p.level.doc.clone());
            game.studio_set_words(&serde_json::to_string(&self.p.level.words).unwrap_or_default());
        }
        self.next = Some(Box::new(game));
    }

    /// File > Export (dev machines): asks where to save the package (`<id>.toki`, next to the
    /// song folder to start with), then `export_to` there. Cancel exports nothing.
    pub(super) fn export(&mut self, ctx: &mut Ctx) {
        if !crate::dev::dev_machine() {
            return;
        }
        if let Some(out) = self.ask_export_path() {
            self.export_to(ctx, Some(out));
        }
    }

    /// The save dialog for `export` (desktop; None = cancelled). The path always ends in .toki.
    fn ask_export_path(&self) -> Option<PathBuf> {
        #[cfg(not(target_os = "android"))]
        {
            let dir = &self.p.entry.dir;
            let mut d = rfd::FileDialog::new()
                .set_title(t!("editor.export.title"))
                .set_file_name(format!("{}.{}", self.p.entry.id, toki_level::EXT))
                .add_filter(t!("editor.export.filter"), &[toki_level::EXT]);
            if let Some(parent) = dir.parent() {
                d = d.set_directory(parent);
            }
            crate::cursor::release();
            let p = d.save_file()?;
            if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(toki_level::EXT)) {
                Some(p)
            } else {
                let mut s = p.into_os_string();
                s.push(format!(".{}", toki_level::EXT));
                Some(PathBuf::from(s))
            }
        }
        #[cfg(target_os = "android")]
        {
            Some(self.p.entry.dir.with_extension(toki_level::EXT))
        }
    }

    /// Dev machines: save, then seal the song folder as a package at `dest` (None: `<id>.toki`
    /// next to the folder, as Claude's `export_toki` does) with the first level key this build
    /// has.
    pub(super) fn export_to(&mut self, ctx: &mut Ctx, dest: Option<PathBuf>) {
        if !crate::dev::dev_machine() {
            return;
        }
        if self.p.dirty() {
            self.save(ctx);
        }
        let Some(key) = crate::level::keyring().0.first() else {
            self.say(t!("editor.toast.no_level_key"), CORAL);
            return;
        };
        let dir = self.p.entry.dir.clone();
        let out = dest.unwrap_or_else(|| dir.with_extension(toki_level::EXT));
        let created = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        match toki_level::pack_folder(&dir, &self.p.entry.id, key, "toki studio", created, &out) {
            Ok((_, report)) => self.say(tn!("editor.toast.exported", report.included.len(), path = out.display()), MINT),
            Err(e) => self.say(t!("editor.toast.export_failed", error = e), CORAL),
        }
    }

    // ------------------------------------------------------------ edit

    pub(super) fn undo(&mut self) {
        let keep = self.selected_values();
        match self.p.undo() {
            Some(l) => self.say(t!("editor.toast.undo", step = l), TEXT_DIM),
            None => self.say(t!("editor.toast.nothing_to_undo"), TEXT_DIM),
        }
        self.reselect(keep);
        self.fix_selection();
    }

    pub(super) fn redo(&mut self) {
        let keep = self.selected_values();
        match self.p.redo() {
            Some(l) => self.say(t!("editor.toast.redo", step = l), TEXT_DIM),
            None => self.say(t!("editor.toast.nothing_to_redo"), TEXT_DIM),
        }
        self.reselect(keep);
        self.fix_selection();
    }

    /// The selected balls by value (to find them again after the notes change).
    pub(super) fn selected_values(&self) -> Option<Vec<Note>> {
        matches!(self.sel, Sel::Notes(_)).then(|| self.sel_notes().iter().map(|&i| self.notes()[i]).collect())
    }

    /// Selects the balls equal to `keep` (the ones that still exist).
    pub(super) fn reselect(&mut self, keep: Option<Vec<Note>>) {
        let Some(keep) = keep else { return };
        let mut used = vec![false; self.notes().len()];
        let mut idx = Vec::new();
        for n in &keep {
            if let Some(i) = (0..self.notes().len()).find(|&i| !used[i] && self.notes()[i] == *n) {
                used[i] = true;
                idx.push(i);
            }
        }
        idx.sort_unstable();
        self.sel = if idx.is_empty() { Sel::None } else { Sel::Notes(idx) };
    }

    /// Drop selection entries that no longer exist (after undo / redo).
    pub(super) fn fix_selection(&mut self) {
        match self.sel.clone() {
            Sel::Notes(_) => self.sel = Sel::Notes(self.sel_notes()),
            Sel::Target(Target::Layer(id)) | Sel::Key { target: Target::Layer(id), .. } if self.p.level.doc.layer(&id).is_none() => self.sel = Sel::None,
            Sel::Section(i) if i >= self.p.level.show.parts.len() => self.sel = Sel::None,
            Sel::Word(i) if i >= self.p.level.words.len() => self.sel = Sel::Lyrics,
            Sel::Modulator(i) if i >= self.p.level.doc.modulators.len() => self.sel = Sel::None,
            Sel::Trigger(i) if i >= self.p.level.doc.triggers.len() => self.sel = Sel::None,
            Sel::Marker(i) if i >= self.markers.len() => self.sel = Sel::None,
            _ => {}
        }
    }

    fn copy(&mut self) {
        let sel = self.sel_notes();
        self.clip = sel.iter().filter_map(|&i| self.notes().get(i).cloned()).collect();
        self.say(tn!("editor.toast.copied", self.clip.len()), TEXT_DIM);
    }

    fn cut(&mut self) {
        self.copy();
        self.delete_selection();
    }

    /// Insert `notes` (spacing kept) with the first at `at`, select them.
    fn insert_at(&mut self, notes: &[Note], at: f64) {
        if notes.is_empty() {
            return;
        }
        self.p.checkpoint();
        let first = notes.iter().map(|n| n.t).fold(f64::MAX, f64::min);
        let pasted: Vec<Note> = notes
            .iter()
            .map(|n| {
                let mut m = *n;
                m.t = n.t - first + at;
                if let Some(e) = m.end_t.as_mut() {
                    *e = *e - first + at;
                }
                m
            })
            .collect();
        self.notes_mut().extend(pasted.iter().copied());
        self.sel = Sel::Notes(Vec::new());
        self.notes_mut().sort_by(|a, b| a.t.total_cmp(&b.t));
        let mut used = vec![false; self.notes().len()];
        let mut idx = Vec::new();
        for n in &pasted {
            if let Some(i) = self.notes().iter().enumerate().position(|(i, m)| !used[i] && m == n) {
                used[i] = true;
                idx.push(i);
            }
        }
        self.sel = Sel::Notes(idx);
    }

    fn paste(&mut self) {
        let at = self.p.snap(self.t, self.snap_div());
        let clip = self.clip.clone();
        self.insert_at(&clip, at);
    }

    fn duplicate(&mut self) {
        let sel = self.sel_notes();
        let (Some(&a), Some(end)) = (sel.first(), sel.iter().map(|&i| self.notes()[i].end()).reduce(f64::max)) else { return };
        let t0 = self.notes()[a].t;
        let span = (end - t0).max(self.p.beat_len());
        // The copy starts one span later, rounded up to a whole beat.
        let at = self.p.snap(t0 + span + self.p.beat_len() * 0.49, 1);
        self.p.checkpoint();
        let new = super::transforms::duplicate_at(self.notes_mut(), &sel, at);
        self.sel = Sel::Notes(new);
    }

    pub(super) fn delete_selection(&mut self) {
        match self.sel.clone() {
            Sel::Notes(_) => {
                let v = self.sel_notes();
                if v.is_empty() {
                    return;
                }
                self.p.checkpoint();
                for j in v.into_iter().rev() {
                    self.notes_mut().remove(j);
                }
                self.sel = Sel::None;
            }
            Sel::Key { target, prop, idx } => {
                self.p.checkpoint();
                if let Some(tr) = panels::props_mut(&mut self.p, &target).and_then(|p| p.get_mut(&prop)) {
                    if idx < tr.keys.len() {
                        tr.keys.remove(idx);
                    }
                }
                self.sel = Sel::Target(target);
            }
            Sel::Target(Target::Layer(id)) => {
                self.p.checkpoint();
                self.p.level.doc.layers.retain(|l| l.id != id);
                self.sel = Sel::None;
            }
            Sel::Modulator(i) if i < self.p.level.doc.modulators.len() => {
                self.p.checkpoint();
                self.p.level.doc.modulators.remove(i);
                self.sel = Sel::None;
            }
            Sel::Trigger(i) if i < self.p.level.doc.triggers.len() => {
                self.p.checkpoint();
                self.p.level.doc.triggers.remove(i);
                self.sel = Sel::None;
            }
            Sel::Word(i) if i < self.p.level.words.len() => {
                self.p.checkpoint();
                self.p.level.words.remove(i);
                self.sel = Sel::Lyrics;
            }
            Sel::Marker(i) if i < self.markers.len() => {
                self.markers.remove(i);
                self.sel = Sel::None;
            }
            _ => {}
        }
    }

    fn select_all(&mut self) {
        self.sel = Sel::Notes((0..self.notes().len()).collect());
    }

    fn select_invert(&mut self) {
        let cur = self.sel_notes();
        self.sel = Sel::Notes((0..self.notes().len()).filter(|i| cur.binary_search(i).is_err()).collect());
    }

    fn select_same_kind(&mut self) {
        let kinds: Vec<NoteKind> = self.sel_notes().iter().map(|&i| self.notes()[i].kind).collect();
        self.sel = Sel::Notes(self.notes().iter().enumerate().filter(|(_, n)| kinds.contains(&n.kind)).map(|(i, _)| i).collect());
    }

    fn select_section(&mut self) {
        if let Some(p) = self.p.level.show.parts.iter().find(|p| self.t >= p.t && self.t < p.end).cloned() {
            self.sel = Sel::Notes(self.notes().iter().enumerate().filter(|(_, n)| n.t >= p.t && n.t < p.end).map(|(i, _)| i).collect());
        }
    }

    fn select_after(&mut self) {
        let t = self.t;
        self.sel = Sel::Notes(self.notes().iter().enumerate().filter(|(_, n)| n.t >= t).map(|(i, _)| i).collect());
    }

    // ------------------------------------------------------------ balls

    /// A number key: the Draw tool's kind, and the kind of the selected balls.
    fn pick_kind(&mut self, i: usize) {
        self.kind = i;
        let sel = self.sel_notes();
        if sel.is_empty() {
            return;
        }
        self.p.checkpoint_named(t!("editor.hist.ball_kind"));
        let beat = self.p.beat_len();
        for j in sel {
            if let Some(n) = self.notes_mut().get_mut(j) {
                n.kind = KINDS[i];
                if n.kind == NoteKind::Slide && n.end_t.is_none() {
                    n.end_t = Some(n.t + beat);
                    n.end_x = Some(n.x);
                } else if n.kind != NoteKind::Slide {
                    n.end_t = None;
                    n.end_x = None;
                }
            }
        }
    }

    fn mirror(&mut self) {
        let sel = self.sel_notes();
        self.p.checkpoint();
        let new = super::transforms::mirror(self.notes_mut(), &sel);
        self.sel = Sel::Notes(new);
    }

    /// Replace this difficulty's balls with a generated chart (asks once when it has balls).
    pub(super) fn generate(&mut self) {
        if self.confirm <= 0.0 && !self.notes().is_empty() {
            self.confirm = 3.0;
            self.say(t!("editor.toast.generate_again"), AMBER);
            return;
        }
        self.confirm = 0.0;
        self.p.checkpoint_named(t!("editor.hist.generate"));
        let c = crate::chart::generate(&self.p.song.analysis, self.p.level.bpm, self.p.level.offset, self.diff, &self.p.entry.id);
        *self.notes_mut() = c.notes;
        self.sel = Sel::None;
        self.say(tn!("editor.toast.generated", self.notes().len()), MINT);
    }

    fn clear_chart(&mut self) {
        if self.confirm <= 0.0 && !self.notes().is_empty() {
            self.confirm = 3.0;
            self.say(t!("editor.toast.clear_again"), AMBER);
            return;
        }
        self.confirm = 0.0;
        self.p.checkpoint_named(t!("editor.hist.clear_chart"));
        self.notes_mut().clear();
        self.sel = Sel::None;
    }

    fn copy_chart_to(&mut self, d: Difficulty) {
        self.p.checkpoint_named(t!("editor.hist.copy_chart"));
        let notes = self.notes().clone();
        self.p.level.notes[d.index()] = notes;
        self.p.level.has[d.index()] = true;
        self.say(t!("editor.toast.copied_to", diff = d.name()), MINT);
    }

    // ------------------------------------------------------------ animation

    /// K: key every prop of the selected target at the playhead (its current value).
    pub(super) fn key_selected_target_here(&mut self) {
        let target = match &self.sel {
            Sel::Target(t) | Sel::Key { target: t, .. } => t.clone(),
            _ => {
                self.say(t!("editor.toast.select_target_first"), AMBER);
                return;
            }
        };
        let specs = panels::specs_for(&self.p, &target);
        let t = self.t;
        self.p.checkpoint_named(t!("editor.hist.key_all"));
        if let Some(props) = panels::props_mut(&mut self.p, &target) {
            for (name, def, _, _) in specs {
                let tr = props.entry(name.to_string()).or_insert_with(|| Track::constant(def));
                let v = tr.sample(t);
                tr.set_key(t, v, toki_level::doc::Ease::OutCubic, 1e-3);
            }
        }
        self.say(t!("editor.toast.keyed_all"), TEXT_DIM);
    }

    pub(super) fn add_layer(&mut self, kind: LayerKind) {
        self.p.checkpoint_named(t!("editor.hist.add_layer"));
        let id = self.p.level.doc.new_id();
        let count = self.p.level.doc.layers.iter().filter(|l| l.kind == kind).count() + 1;
        let mut l = Layer { id: id.clone(), name: format!("{} {count}", panels::kind_name(kind)), kind, ..Layer::default() };
        match kind {
            LayerKind::Text => {
                l.text = t!("editor.layer.default_text").into();
                l.asset = "hero-bold".into();
            }
            LayerKind::Shape(ShapeKind::Line) => {
                l.props.insert("h".into(), Track::constant(Value::F(6.0)));
            }
            LayerKind::Particles | LayerKind::Lasers => l.blend = Blend::Add,
            LayerKind::Image => {
                if let Some(p) = self.pictures().first() {
                    l.asset = p.clone();
                }
            }
            _ => {}
        }
        // New layers start at the playhead's section so they're visible right away.
        self.p.level.doc.layers.push(l);
        self.sel = Sel::Target(Target::Layer(id));
        self.add_open = false;
        self.right_tab = 0;
    }

    fn add_modulator(&mut self) {
        self.p.checkpoint_named(t!("editor.hist.add_mod"));
        let id = (1..).map(|i| format!("m{i}")).find(|id| !self.p.level.doc.modulators.iter().any(|m| m.id == *id)).unwrap_or_default();
        self.p.level.doc.modulators.push(Modulator { id, source: Source::Kick, attack: 0.0, decay: 0.25 });
        self.sel = Sel::Modulator(self.p.level.doc.modulators.len() - 1);
        self.right_tab = 0;
    }

    fn add_trigger(&mut self) {
        self.p.checkpoint_named(t!("editor.hist.add_trigger"));
        self.p.level.doc.triggers.push(Trigger { when: When::Kick, then: Action::CameraKick { shake: 6.0, zoom: 0.03 }, from: None, until: None, difficulties: Vec::new() });
        self.sel = Sel::Trigger(self.p.level.doc.triggers.len() - 1);
        self.right_tab = 0;
    }

    /// Pictures in the song folder an image layer can show.
    pub(super) fn pictures(&mut self) -> Vec<String> {
        let now = get_time();
        if now - self.view.pics.0 < 3.0 {
            return self.view.pics.1.clone();
        }
        let mut v: Vec<String> = std::fs::read_dir(&self.p.entry.dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| {
                        let l = n.to_lowercase();
                        (l.ends_with(".png") || l.ends_with(".jpg") || l.ends_with(".jpeg")) && !l.starts_with("cover")
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        self.view.pics = (now, v.clone());
        v
    }

    /// Writes the autosave now (when leaving fails to save).
    pub(super) fn autosave_now(&mut self) {
        let path = autosave_path(&self.p.entry.id);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string(&self.p.level) {
            if std::fs::write(&path, json).is_ok() {
                self.view.autosaved = Some(get_time());
            }
        }
    }

    // ------------------------------------------------------------ markers

    fn add_marker(&mut self) {
        let t = self.p.snap(self.t, self.snap_div());
        if self.markers.iter().any(|m| (m.t - t).abs() < 1e-3) {
            return;
        }
        let name = t!("editor.marker.default", n = self.markers.len() + 1);
        self.markers.push(Marker { t, name });
        self.markers.sort_by(|a, b| a.t.total_cmp(&b.t));
        let i = self.markers.iter().position(|m| (m.t - t).abs() < 1e-3).unwrap_or(0);
        self.sel = Sel::Marker(i);
    }

    fn jump_marker(&mut self, dir: i32) {
        let t = self.t;
        let target = if dir < 0 { self.markers.iter().rev().find(|m| m.t < t - 1e-3) } else { self.markers.iter().find(|m| m.t > t + 1e-3) };
        if let Some(m) = target {
            self.pending.push(Do::Seek(m.t));
        }
    }

    // ------------------------------------------------------------ tap tempo

    pub(super) fn tap(&mut self) {
        let now = get_time();
        self.taps.retain(|t| now - t < 3.0);
        self.taps.push(now);
        if self.taps.len() >= 4 {
            let span = self.taps[self.taps.len() - 1] - self.taps[0];
            let bpm = 60.0 * (self.taps.len() - 1) as f64 / span;
            self.p.checkpoint_named(t!("editor.hist.tap_tempo"));
            self.p.level.bpm = (bpm * 10.0).round() / 10.0;
            self.say(t!("editor.toast.tap_bpm", bpm = format!("{bpm:.1}")), TEXT_DIM);
        } else {
            self.say(tn!("editor.toast.tap_more", 4 - self.taps.len()), TEXT_DIM);
        }
    }

    // ------------------------------------------------------------ autosave, studio.json

    /// Every 60 s with unsaved changes: snapshot the level for crash recovery.
    pub(super) fn autosave_tick(&mut self, ctx: &mut Ctx) {
        if let Some(yes) = self.kit.modal_result(crate::ui::id("restore")) {
            let path = autosave_path(&self.p.entry.id);
            if yes {
                if let Some(level) = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<project::Level>(&s).ok()) {
                    self.p.checkpoint_named(t!("editor.hist.restore_autosave"));
                    self.p.level = level;
                    self.fix_selection();
                    self.say(t!("editor.toast.restored"), MINT);
                }
            }
            let _ = std::fs::remove_file(path);
        }
        self.autosave_t += ctx.dt;
        if self.autosave_t < 60.0 {
            return;
        }
        self.autosave_t = 0.0;
        // The scripted demo's edits are throwaway: never autosave them.
        if !self.p.dirty() || self.demo.is_some() {
            return;
        }
        let path = autosave_path(&self.p.entry.id);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_string(&self.p.level) {
            Ok(json) => {
                if std::fs::write(&path, json).is_ok() {
                    self.view.autosaved = Some(get_time());
                }
            }
            Err(e) => elog!("[studio] autosave: {e}"),
        }
    }

    /// On open: editor state from studio.json, and an offer to restore a newer autosave.
    pub(super) fn load_meta(&mut self, check_autosave: bool) {
        if let Some(m) = self.p.entry.read_text(META_FILE).and_then(|s| serde_json::from_str::<Meta>(&s).ok()) {
            self.markers = m.markers;
            self.loop_in = m.loop_in;
            self.loop_out = m.loop_out;
            self.looping = m.looping;
            self.t = m.t.clamp(0.0, self.p.duration());
            if let Some(t) = TOOLS.iter().find(|t| t.2 == m.tool) {
                self.tool = t.0;
            }
            self.kind = m.kind.min(KINDS.len() - 1);
            self.snap = m.snap.min(SNAPS.len() - 1);
            self.view.mode = viewport::Mode::from_name(&m.view);
            if m.left_w > 0.0 {
                self.left_w = m.left_w;
            }
            if m.right_w > 0.0 {
                self.right_w = m.right_w;
            }
            if m.tl_h > 0.0 {
                self.tl_h = m.tl_h;
            }
            if m.pps > 0.0 {
                self.tl.pps = m.pps;
            }
            self.tl.t0 = self.t - 3.0;
        }
        if let Some(e) = self.p.doc_error.clone() {
            self.say(t!("editor.toast.doc_broken", error = e), CORAL);
        }
        let path = autosave_path(&self.p.entry.id);
        if !check_autosave {
            return;
        }
        if let Some(level) = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<project::Level>(&s).ok()) {
            if level != *self.p.saved() {
                self.kit.confirm(crate::ui::id("restore"), t!("editor.restore.title"), t!("editor.restore.body"), t!("editor.restore.ok"), t!("editor.restore.discard"), false);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    pub(super) fn save_meta(&self) {
        if self.p.entry.pkg.is_some() {
            return;
        }
        let m = Meta {
            markers: self.markers.clone(),
            loop_in: self.loop_in,
            loop_out: self.loop_out,
            looping: self.looping,
            t: self.t,
            tool: TOOLS.iter().find(|t| t.0 == self.tool).map(|t| t.2.to_string()).unwrap_or_default(),
            kind: self.kind,
            snap: self.snap,
            view: self.view.mode.name().into(),
            left_w: self.left_w,
            right_w: self.right_w,
            tl_h: self.tl_h,
            pps: self.tl.pps,
        };
        if let Ok(json) = serde_json::to_string_pretty(&m) {
            let _ = std::fs::write(self.p.entry.dir.join(META_FILE), json);
        }
    }
}
