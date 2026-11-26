//! What the Studio edits: one level (a song folder) as data, with undo / redo and saving in
//! the game's own formats (song.json, `<difficulty>.json`, show.json, level.json,
//! lyrics.words.json), so a song folder diffs cleanly and the game plays it as saved.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use toki_level::doc::LevelDoc;

use crate::chart::{Chart, Difficulty, Note};
use crate::show::Show;
use crate::song::{LoadedSong, SongEntry};

/// One sung word (lyrics.words.json: `t` start, `e` end, `w` word, `l` line, `s` section,
/// `b` backing vocal).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LyricWord {
    pub t: f64,
    pub e: f64,
    pub w: String,
    #[serde(default)]
    pub l: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub s: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub b: bool,
}

/// The editable state (what undo snapshots).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Level {
    /// Notes per difficulty (Difficulty::index()); ULTRA is optional.
    pub notes: [Vec<Note>; 5],
    pub has: [bool; 5],
    pub show: Show,
    pub doc: LevelDoc,
    pub words: Vec<LyricWord>,
    pub bpm: f64,
    pub offset: f64,
}

#[derive(Clone)]
pub struct Project {
    pub entry: SongEntry,
    pub song: Arc<LoadedSong>,
    pub level: Level,
    /// What was last saved / loaded (to know what changed).
    saved: Level,
    undo: Vec<(String, Level)>,
    redo: Vec<(String, Level)>,
    /// Label for the next checkpoint (set by the action about to change things).
    label: String,
    /// The level right after the last undo / redo: redo stays valid while nothing changed.
    after_undo: Option<Level>,
    /// level.json didn't parse on open (it was kept as level.json.broken).
    pub doc_error: Option<String>,
    /// Charts we had to keep as they were (captions, early end, author).
    originals: [Option<Chart>; 5],
}

const UNDO_MAX: usize = 200;

impl Project {
    pub fn open(entry: SongEntry, song: Arc<LoadedSong>) -> Project {
        let mut notes: [Vec<Note>; 5] = Default::default();
        let mut has = [false; 5];
        let mut originals: [Option<Chart>; 5] = Default::default();
        for d in Difficulty::WITH_ULTRA {
            if let Some(c) = entry.load_chart(d) {
                notes[d.index()] = c.notes.clone();
                has[d.index()] = true;
                originals[d.index()] = Some(c);
            }
        }
        // EASY … EXPERT always exist in the Studio (empty until charted).
        for i in 0..4 {
            has[i] = true;
        }
        let show = Show::load_or_auto(entry.read_text("show.json").as_deref(), &song.analysis, entry.meta.bpm, entry.meta.offset);
        // A level.json that doesn't parse is kept aside (level.json.broken) before anything
        // could overwrite it.
        let mut doc_error = None;
        let doc = match entry.read_text(toki_level::doc::DOC_FILE) {
            None => LevelDoc::new(),
            Some(s) => match LevelDoc::parse(&s) {
                Ok(d) => d,
                Err(e) => {
                    if entry.pkg.is_none() {
                        let _ = std::fs::write(entry.dir.join("level.json.broken"), &s);
                    }
                    doc_error = Some(e);
                    LevelDoc::new()
                }
            },
        };
        let words = entry.read_text("lyrics.words.json").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let level = Level { notes, has, show, doc, words, bpm: entry.meta.bpm, offset: entry.meta.offset };
        Project { saved: level.clone(), level, entry, song, undo: Vec::new(), redo: Vec::new(), label: String::new(), after_undo: None, doc_error, originals }
    }

    pub fn duration(&self) -> f64 {
        self.song.analysis.duration.max(1.0)
    }

    pub fn dirty(&self) -> bool {
        self.level != self.saved
    }

    /// Call before every change (one undo step).
    pub fn checkpoint(&mut self) {
        let label = if self.label.is_empty() { t!("editor.hist.edit").to_string() } else { std::mem::take(&mut self.label) };
        // Redo is dropped when the level actually changes (see `redo`), not on a mere click.
        if let Some((l, top)) = self.undo.last_mut() {
            if *top == self.level {
                // The last checkpoint changed nothing yet: reuse it.
                *l = label;
                return;
            }
        }
        self.undo.push((label, self.level.clone()));
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
    }

    /// A checkpoint with a name for the History panel.
    pub fn checkpoint_named(&mut self, label: &str) {
        self.label = label.to_string();
        self.checkpoint();
    }

    /// The label of the newest undo step.
    pub fn top_label(&self) -> Option<&str> {
        self.undo.last().map(|(l, _)| l.as_str())
    }

    /// Names the next checkpoint (when the change happens in code that calls `checkpoint`).
    pub fn name_next(&mut self, label: &str) {
        self.label = label.to_string();
    }

    /// Undo the last checkpoint if nothing actually changed since (a click that didn't edit).
    pub fn drop_checkpoint_if_same(&mut self) {
        if self.undo.last().is_some_and(|(_, l)| *l == self.level) {
            self.undo.pop();
        }
    }

    pub fn undo(&mut self) -> Option<String> {
        // Checkpoints from clicks that changed nothing.
        while self.undo.last().is_some_and(|(_, l)| *l == self.level) {
            self.undo.pop();
        }
        self.drop_stale_redo();
        let (label, l) = self.undo.pop()?;
        let cur = std::mem::replace(&mut self.level, l);
        self.redo.push((label.clone(), cur));
        self.after_undo = Some(self.level.clone());
        Some(label)
    }

    pub fn redo(&mut self) -> Option<String> {
        self.drop_stale_redo();
        let (label, l) = self.redo.pop()?;
        let cur = std::mem::replace(&mut self.level, l);
        self.undo.push((label.clone(), cur));
        self.after_undo = Some(self.level.clone());
        Some(label)
    }

    /// The level changed since the last undo / redo: the redo steps no longer apply.
    fn drop_stale_redo(&mut self) {
        if !self.redo.is_empty() && self.after_undo.as_ref() != Some(&self.level) {
            self.redo.clear();
        }
    }

    /// The undo stack's labels (oldest first) and the redo stack's (next first).
    pub fn history(&mut self) -> (Vec<&str>, Vec<&str>) {
        self.drop_stale_redo();
        (self.undo.iter().map(|(l, _)| l.as_str()).collect(), self.redo.iter().rev().map(|(l, _)| l.as_str()).collect())
    }

    /// Undo / redo until `n` steps are on the undo stack.
    pub fn go_to_history(&mut self, n: usize) {
        while self.undo.len() > n {
            if self.undo().is_none() {
                break;
            }
        }
        while self.undo.len() < n {
            if self.redo().is_none() {
                break;
            }
        }
    }

    /// Back to what was last saved (undoable).
    pub fn revert(&mut self) {
        self.checkpoint_named(t!("editor.hist.revert"));
        self.level = self.saved.clone();
    }

    /// The last saved / loaded state (autosave compares against it).
    pub fn saved(&self) -> &Level {
        &self.saved
    }

    /// The chart the game would load for `d` right now.
    pub fn chart(&self, d: Difficulty) -> Chart {
        let i = d.index();
        let mut c = self.originals[i].clone().unwrap_or(Chart { difficulty: d, level: 1, auto: false, notes: Vec::new(), captions: Vec::new(), end: None, author: "Custom".into() });
        c.notes = self.level.notes[i].clone();
        c.auto = false;
        c.sort();
        c.compute_level();
        c
    }

    /// Write what changed. Returns what was written, in the player's language (for the toast).
    pub fn save(&mut self) -> Result<Vec<String>, String> {
        if self.entry.pkg.is_some() {
            return Err(t!("editor.save.package").into());
        }
        let dir = self.entry.dir.clone();
        let mut wrote = Vec::new();
        for d in Difficulty::WITH_ULTRA {
            let i = d.index();
            if self.level.notes[i] != self.saved.notes[i] && (self.level.has[i] || !self.level.notes[i].is_empty()) {
                self.chart(d).save(&self.entry.chart_path(d))?;
                wrote.push(d.name().to_string());
            }
        }
        if self.level.show.parts != self.saved.show.parts || self.level.show.cues != self.saved.show.cues || self.level.show.flips != self.saved.show.flips {
            let json = serde_json::to_string_pretty(&self.level.show).map_err(|e| e.to_string())?;
            std::fs::write(dir.join("show.json"), json).map_err(|e| format!("show.json: {e}"))?;
            wrote.push(t!("editor.save.show").into());
        }
        if self.level.doc != self.saved.doc {
            std::fs::write(dir.join(toki_level::doc::DOC_FILE), self.level.doc.to_json()).map_err(|e| format!("level.json: {e}"))?;
            wrote.push(t!("editor.save.level").into());
        }
        if self.level.words != self.saved.words {
            let json = serde_json::to_string_pretty(&self.level.words).map_err(|e| e.to_string())?;
            std::fs::write(dir.join("lyrics.words.json"), json).map_err(|e| format!("lyrics.words.json: {e}"))?;
            wrote.push(t!("editor.save.lyrics").into());
        }
        if self.level.bpm != self.saved.bpm || self.level.offset != self.saved.offset {
            self.entry.meta.bpm = self.level.bpm;
            self.entry.meta.offset = self.level.offset;
            self.entry.save_meta()?;
            wrote.push(t!("editor.save.timing").into());
        }
        self.saved = self.level.clone();
        Ok(wrote)
    }

    // ------------------------------------------------------------ musical time

    pub fn beat_len(&self) -> f64 {
        60.0 / self.level.bpm.max(1.0)
    }

    /// Snap `t` to the grid (`div` steps per beat).
    pub fn snap(&self, t: f64, div: u32) -> f64 {
        let step = self.beat_len() / div.max(1) as f64;
        self.level.offset + ((t - self.level.offset) / step).round() * step
    }

    /// "bar.beat" (1-based) of a time.
    pub fn bar_beat(&self, t: f64) -> (i64, i64, f64) {
        let beats = (t - self.level.offset) / self.beat_len();
        let b = beats.floor() as i64;
        (b.div_euclid(4) + 1, b.rem_euclid(4) + 1, beats - beats.floor())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_round_trip_in_the_game_format() {
        let src = r#"[{"t":0.37,"e":3.66,"w":"Oh,","l":0,"s":"verse","b":true},{"t":4.0,"e":4.5,"w":"and","l":1}]"#;
        let w: Vec<LyricWord> = serde_json::from_str(src).unwrap();
        assert_eq!(w.len(), 2);
        assert!(w[0].b && !w[1].b);
        let back = serde_json::to_string(&w).unwrap();
        assert!(back.contains("\"b\":true") && !back.contains("\"b\":false"));
    }
}
