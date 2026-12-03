//! Tool calls the app answers itself, whatever screen is up: `status` outside the Studio, the
//! library, opening a song in the Studio (from any screen) and importing audio. Calls that need
//! an open level get a clear "open a song first".

use serde_json::{json, Value};

use super::{Call, ToolResult};
use crate::app::{Ctx, Scene};
use crate::chart::Difficulty;
use crate::song::{LoadHandle, SongEntry};

/// Calls that take frames: a song loading for the Studio, an audio file importing.
#[derive(Default)]
pub struct App {
    opening: Option<(LoadHandle, SongEntry, Difficulty, Call)>,
    importing: Option<(String, Call)>,
}

pub fn difficulty(name: Option<&str>) -> Option<Difficulty> {
    let n = name?.to_ascii_lowercase();
    Difficulty::WITH_ULTRA.into_iter().find(|d| d.name().eq_ignore_ascii_case(&n))
}

/// The library as Claude sees it.
pub fn song_json(e: &SongEntry) -> Value {
    let charts: Vec<Value> = Difficulty::WITH_ULTRA
        .into_iter()
        .filter_map(|d| {
            let c = e.charts[d.index()].as_ref()?;
            Some(json!({ "difficulty": d.name().to_ascii_lowercase(), "balls": c.notes, "level": c.level, "hand_made": e.authors[d.index()].is_some() }))
        })
        .collect();
    json!({
        "id": e.id,
        "title": e.meta.title,
        "artist": e.meta.artist,
        "bpm": (e.meta.bpm * 100.0).round() / 100.0,
        "length": (e.meta.duration * 10.0).round() / 10.0,
        "genre": e.meta.genre,
        "charts": charts,
        "has_visuals": e.has(toki_level::doc::DOC_FILE),
        "has_lyrics": e.has("lyrics.words.json"),
        "package": e.pkg.is_some(),
        "player_map": e.player,
    })
}

impl App {
    /// Main thread: a call the scene didn't take.
    pub fn call(&mut self, ctx: &mut Ctx, scene: &str, call: Call) {
        match call.tool.as_str() {
            "status" => {
                let r = json!({
                    "scene": scene,
                    "studio_open": false,
                    "songs": ctx.lib.songs.len(),
                    "edits_allowed": super::edits_allowed(),
                    "hint": "Open a song in the Studio with open_song (list_songs for ids).",
                });
                call.reply(ToolResult::json(&r));
            }
            "list_songs" => {
                let f = call.str("filter").unwrap_or("").to_lowercase();
                let songs: Vec<Value> = ctx
                    .lib
                    .songs
                    .iter()
                    .filter(|e| f.is_empty() || [&e.id, &e.meta.title, &e.meta.artist].iter().any(|s| s.to_lowercase().contains(&f)))
                    .map(song_json)
                    .collect();
                call.reply(ToolResult::json(&json!({ "count": songs.len(), "songs": songs })));
            }
            "open_song" => {
                if self.opening.is_some() {
                    return call.reply(ToolResult::error("A song is already opening."));
                }
                let id = call.str("song").unwrap_or("").to_string();
                let Some(e) = ctx.lib.find(&id).cloned() else {
                    return call.reply(ToolResult::error(format!("No song {id:?} in the library (list_songs).")));
                };
                if e.pkg.is_some() {
                    return call.reply(ToolResult::error("That's a sealed .toki package; the Studio edits song folders."));
                }
                let d = difficulty(call.str("difficulty")).unwrap_or(Difficulty::Hard);
                ctx.stop_preview(0.3);
                let h = crate::song::load_async(&e);
                self.opening = Some((h, e, d, call));
            }
            "import_song" => {
                if self.importing.is_some() {
                    return call.reply(ToolResult::error("An import is already running."));
                }
                let path = std::path::PathBuf::from(call.str("path").unwrap_or(""));
                if !path.is_file() {
                    return call.reply(ToolResult::error(format!("No file at {}", path.display())));
                }
                let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                if !["mp3", "ogg", "wav", "flac"].contains(&ext.as_str()) {
                    return call.reply(ToolResult::error("Euphonia imports mp3, ogg, wav and flac."));
                }
                ctx.lib.last_imported = None;
                match ctx.lib.import_external(&path) {
                    Ok(()) => {
                        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        self.importing = Some((stem, call));
                    }
                    Err(e) => call.reply(ToolResult::error(format!("Couldn't import: {e}"))),
                }
            }
            "get_reference" => {
                let topic = call.str("topic").unwrap_or("all").to_string();
                call.reply(ToolResult::json(&super::tools::reference(&topic)));
            }
            _ => call.reply(ToolResult::error("No level is open: open a song in the Studio first (open_song; list_songs for ids).")),
        }
    }

    /// Main thread, every frame: finish what's pending.
    pub fn tick(&mut self, ctx: &mut Ctx) {
        if let Some((h, _, _, _)) = &mut self.opening {
            if h.poll().is_some() {
                let (mut h, e, d, call) = self.opening.take().unwrap();
                match h.poll().cloned() {
                    Some(Ok(song)) => {
                        ctx.put_cache(song.clone());
                        let studio: Box<dyn Scene> = Box::new(crate::scenes::studio::Studio::new(ctx, e.clone(), d, song));
                        ctx.go(studio);
                        call.reply(ToolResult::text(format!("Opened {} - {} in the Studio on {}.", e.meta.artist, e.meta.title, d.name())));
                    }
                    Some(Err(err)) => call.reply(ToolResult::error(format!("Couldn't load the song: {err}"))),
                    None => {}
                }
            }
        }
        if let Some((stem, _)) = &self.importing {
            let failed = ctx.lib.jobs.iter().find(|j| j.name == *stem).and_then(|j| j.error.clone());
            if let Some(err) = failed {
                let (_, call) = self.importing.take().unwrap();
                call.reply(ToolResult::error(format!("Import failed: {err}")));
            } else if let Some(id) = ctx.lib.last_imported.clone() {
                let (_, call) = self.importing.take().unwrap();
                let song = ctx.lib.find(&id).map(song_json).unwrap_or_else(|| json!({ "id": id }));
                call.reply(ToolResult::json(&json!({ "imported": song, "next": "open_song with this id" })));
            }
        }
    }
}
