//! Ball transforms as commands (Balls menu, palette, shortcuts): timing, lanes, paths, speed,
//! density, difficulty tools. The work itself is in transforms.rs (pure, tested).

use super::commands::{Command, Menu};
use super::icons::Icon;
use super::transforms::{self as tf, PathPreset};
use super::*;

fn has_sel(s: &Studio) -> bool {
    !s.sel.notes().is_empty()
}

fn has_many(s: &Studio) -> bool {
    s.sel.notes().len() > 1
}

macro_rules! path_cmd {
    ($id:literal, $label:literal, $p:expr) => {
        Command::new($id, $label, Menu::Shape, "", |s, _| s.apply_path($p)).icon(Icon::Path).when(has_sel)
    };
}

pub(super) fn commands() -> Vec<Command> {
    vec![
        Command::new("quantize", "Quantize to the grid", Menu::Balls, "Q", |s, _| s.quantize()).icon(Icon::Grid).sep().when(has_sel),
        Command::new("snap_hits", "Snap to drum hits", Menu::Balls, "Shift+Q", |s, _| s.snap_hits()).icon(Icon::Magnet).when(has_sel),
        Command::new("dist_time", "Space evenly in time", Menu::Balls, "", |s, _| s.tf(t!("editor.hist.space_evenly"), |n, sel, _| tf::distribute_time(n, sel))).when(has_many),
        Command::new("dist_lane", "Spread across the lane", Menu::Balls, "", |s, _| s.tf(t!("editor.hist.spread_lanes"), |n, sel, _| tf::distribute_lane(n, sel, -0.8, 0.8))).when(has_many),
        Command::new("reverse", "Reverse in time", Menu::Balls, "", |s, _| s.tf(t!("editor.hist.reverse"), |n, sel, _| tf::reverse(n, sel))).when(has_many),
        Command::new("lanes_wide", "Wider lanes (125%)", Menu::Balls, "Alt+=", |s, _| s.tf(t!("editor.hist.wider"), |n, sel, _| tf::scale_lanes(n, sel, 1.25, 0.0))).when(has_sel),
        Command::new("lanes_narrow", "Narrower lanes (80%)", Menu::Balls, "Alt+-", |s, _| s.tf(t!("editor.hist.narrower"), |n, sel, _| tf::scale_lanes(n, sel, 0.8, 0.0))).when(has_sel),
        Command::new("time_double", "Stretch to double length", Menu::Balls, "", |s, _| s.stretch_sel(2.0)).icon(Icon::Stretch).when(has_many),
        Command::new("time_half", "Squeeze to half length", Menu::Balls, "", |s, _| s.stretch_sel(0.5)).icon(Icon::Stretch).when(has_many),
        Command::new("randomize", "Randomize lanes", Menu::Balls, "R", |s, _| s.randomize()).icon(Icon::Dice).when(has_sel),
        Command::new("humanize", "Humanize (tiny random offsets)", Menu::Balls, "", |s, _| {
            let seed = (s.t * 997.0) as u64;
            s.tf(t!("editor.hist.humanize"), move |n, sel, _| tf::humanize(n, sel, seed, 0.006, 0.04))
        })
        .when(has_sel),
        Command::new("thin", "Thin out (keep every 2nd)", Menu::Balls, "", |s, _| s.tf(t!("editor.hist.thin"), |n, sel, _| tf::thin(n, sel, 2))).sep().when(has_many),
        Command::new("thin_weak", "Thin out the weakest beats (a third)", Menu::Balls, "", |s, _| {
            let hits: Vec<(f64, f32)> = s.drum_hits().iter().map(|h| (h.0, h.1)).collect();
            s.tf(t!("editor.hist.thin_weak"), move |n, sel, _| tf::thin_weakest(n, sel, &hits, 0.33))
        })
        .when(has_many),
        Command::new("densify", "Double up (a ball between each)", Menu::Balls, "", |s, _| s.tf(t!("editor.hist.densify"), |n, sel, _| tf::densify(n, sel))).when(has_many),
        path_cmd!("path_straight", "Path: straight", PathPreset::Straight),
        path_cmd!("path_arc_l", "Path: arc left", PathPreset::ArcLeft),
        path_cmd!("path_arc_r", "Path: arc right", PathPreset::ArcRight),
        path_cmd!("path_s", "Path: S-curve", PathPreset::SCurve),
        path_cmd!("path_bank_l", "Path: bank off the left wall", PathPreset::BankLeft),
        path_cmd!("path_bank_r", "Path: bank off the right wall", PathPreset::BankRight),
        path_cmd!("path_lob", "Path: high lob", PathPreset::Lob),
        path_cmd!("path_fast", "Speed: fast", PathPreset::Fast).sep(),
        path_cmd!("path_slow", "Speed: slow", PathPreset::Slow),
        path_cmd!("path_clear", "Path and speed: automatic", PathPreset::Clear),
        Command::new("reduce", "Make this from the next harder chart", Menu::Chart, "", |s, _| s.reduce_from_harder()).icon(Icon::Wand).when(|s| s.diff != Difficulty::Ultra),
    ]
}

impl Studio {
    /// Runs a transform on the selection as one undo step.
    fn tf(&mut self, label: &str, f: impl FnOnce(&mut Vec<Note>, &[usize], &Project) -> Vec<usize>) {
        let sel = self.sel_notes();
        if sel.is_empty() {
            return;
        }
        self.p.checkpoint_named(label);
        let mut notes = self.notes().clone();
        let new = f(&mut notes, &sel, &self.p);
        *self.notes_mut() = notes;
        self.sel = Sel::Notes(new);
    }

    pub(super) fn apply_path(&mut self, p: PathPreset) {
        self.tf(p.name(), |n, sel, _| tf::apply_path(n, sel, p));
    }

    fn quantize(&mut self) {
        let (off, step) = (self.p.level.offset, self.p.beat_len() / self.snap_div() as f64);
        self.tf(t!("editor.hist.quantize"), |n, sel, _| tf::quantize(n, sel, off, step, 1.0));
    }

    fn snap_hits(&mut self) {
        let hits: Vec<f64> = self.drum_hits().iter().map(|h| h.0).collect();
        self.tf(t!("editor.cmd.snap_hits"), |n, sel, _| tf::snap_to_onsets(n, sel, &hits, 0.12));
    }

    fn stretch_sel(&mut self, k: f64) {
        let sel = self.sel_notes();
        let Some(&a) = sel.first() else { return };
        let anchor = self.notes()[a].t;
        self.tf(t!("editor.hist.stretch"), |n, sel, _| tf::stretch(n, sel, anchor, k));
    }

    fn randomize(&mut self) {
        let seed = (get_time() * 1000.0) as u64;
        self.tf(t!("editor.cmd.randomize"), |n, sel, _| tf::randomize_lanes(n, sel, seed, 0.25, 1.2));
    }

    /// Builds this difficulty from the next harder one (replacing it; one undo step).
    fn reduce_from_harder(&mut self) {
        let harder = Difficulty::WITH_ULTRA.iter().copied().filter(|d| d.index() > self.diff.index() && !self.p.level.notes[d.index()].is_empty()).min_by_key(|d| d.index());
        let Some(h) = harder else {
            self.say(t!("editor.toast.no_harder"), AMBER);
            return;
        };
        if self.confirm <= 0.0 && !self.notes().is_empty() {
            self.confirm = 3.0;
            self.say(t!("editor.toast.reduce_again", diff = self.diff.name(), from = h.name()), AMBER);
            return;
        }
        self.confirm = 0.0;
        self.p.checkpoint_named(t!("editor.hist.reduce"));
        let notes = tf::reduce(&self.p.level.notes[h.index()], self.diff, self.p.beat_len(), self.p.level.offset);
        let n = notes.len();
        *self.notes_mut() = notes;
        self.sel = Sel::None;
        self.say(tn!("editor.toast.reduced", n, diff = self.diff.name(), from = h.name()), MINT);
    }
}
