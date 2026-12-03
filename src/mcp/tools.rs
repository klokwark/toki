//! What the Euphonia MCP server offers: the tools (names, descriptions, input schemas), the
//! instructions Claude gets on connecting, the reference (built from the game's own tables and
//! types, so it can't drift), resources and prompts.

use serde_json::{json, Value};

/// A tool. `edits`: it changes the level or files (refused while Claude → Let Claude edit is off).
pub struct Def {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub edits: bool,
    schema: fn() -> Value,
}

fn none() -> Value {
    json!({ "type": "object", "properties": {} })
}

fn diff_prop() -> Value {
    json!({ "type": "string", "enum": ["easy", "normal", "hard", "expert", "ultra"], "description": "Chart to use; default: the one open in the Studio." })
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

pub const TOOLS: &[Def] = &[
    Def { name: "status", title: "Where Euphonia is", description: "What Euphonia is showing (scene), and with the Studio open: the song, chart, playhead, playback, selection, unsaved changes, undo history, the server's edit permission. Start here.", edits: false, schema: none },
    Def { name: "list_songs", title: "Song library", description: "Every song in the library: id, title, artist, BPM, length, which charts exist and whether they're hand-made, whether it has a level document (visuals) and lyrics.", edits: false, schema: || obj(json!({ "filter": { "type": "string", "description": "Only songs whose id, title or artist contain this (case-insensitive)." } }), &[]) },
    Def { name: "open_song", title: "Open a song in the Studio", description: "Opens a song from the library in the Studio (the level editor) on a chart. From any screen. Refuses while the open level has unsaved changes unless `discard_changes` is true (or save first).", edits: false, schema: || obj(json!({ "song": { "type": "string", "description": "Song id (list_songs)." }, "difficulty": diff_prop(), "discard_changes": { "type": "boolean" } }), &["song"]) },
    Def { name: "import_song", title: "Import an audio file", description: "Adds an audio file (mp3, ogg, wav, flac on this computer) to the library as a new song: tempo and beat grid are detected and four charts generated. Returns the new song id; open it with open_song.", edits: true, schema: || obj(json!({ "path": { "type": "string", "description": "Absolute path of the audio file." } }), &["path"]) },
    Def { name: "get_reference", title: "Level format reference", description: "The exact JSON shapes and value ranges for everything a level contains: balls (kinds, flight controls), sections and cues, the level document (layer kinds and their props with defaults and ranges, camera / lane / stage / post props, easings, modulator sources, trigger conditions and actions, fonts, lyric style). Read it before editing visuals.", edits: false, schema: || obj(json!({ "topic": { "type": "string", "enum": ["all", "balls", "show", "visuals", "lyrics"], "description": "Default: all." } }), &[]) },
    Def { name: "get_level", title: "Read the open level", description: "The open level as JSON (the same data the Studio saves): `summary` (song, timing, sections, ball counts per chart), `timing`, `show` (sections, cues, kicks, snares, flips), `doc` (the level document: layers, camera / lane / stage / post tracks, modulators, triggers, lyric style), `words` (lyrics), `notes` (the chart's balls). Ask only for the parts you need.", edits: false, schema: || obj(json!({ "include": { "type": "array", "items": { "type": "string", "enum": ["summary", "timing", "show", "doc", "words", "notes"] }, "description": "Default: [\"summary\"]." }, "difficulty": diff_prop() }), &[]) },
    Def { name: "get_balls", title: "Balls in a time range", description: "The chart's balls with their index (for edit_balls / select), time, landing x (-1..1), kind and flight controls. Optionally a time range and kinds.", edits: false, schema: || obj(json!({ "difficulty": diff_prop(), "from": { "type": "number" }, "to": { "type": "number" }, "kinds": { "type": "array", "items": { "type": "string" } } }), &[]) },
    Def { name: "get_analysis", title: "What the music does", description: "The beat grid (beats and bars from BPM and offset), the sections, kick and snare hits, and per-step curves of energy, bass, mids, highs and melody pitch, for a time range. Use it to place balls and visual hits on the music.", edits: false, schema: || obj(json!({ "from": { "type": "number" }, "to": { "type": "number" }, "step": { "type": "number", "description": "Seconds between curve samples (default 0.25, min 0.02)." } }), &[]) },
    Def { name: "validate", title: "Check the chart", description: "The Studio's validator for a chart: errors and warnings with times (unplayable jumps, overlaps, spikes over landing spots, flips over balls, …).", edits: false, schema: || obj(json!({ "difficulty": diff_prop() }), &[]) },
    Def { name: "stats", title: "Chart statistics", description: "Ball counts per kind, density (balls per second, peak), length, the difficulty level the game computes.", edits: false, schema: || obj(json!({ "difficulty": diff_prop() }), &[]) },
    Def { name: "screenshot", title: "Look at the level", description: "A picture of the Studio's live preview at a time: `game` is exactly what a player sees (balls, visuals, lyrics), `top` shows ball paths from above, `side` shows lobs and speed. Use it to check your visual work.", edits: false, schema: || obj(json!({ "time": { "type": "number", "description": "Song seconds (default: the playhead)." }, "view": { "type": "string", "enum": ["game", "top", "side"] }, "difficulty": diff_prop() }), &[]) },
    Def { name: "list_commands", title: "Studio commands", description: "Every Studio command (menus, palette, shortcuts) with its id, label, menu and whether it's available now. Run them with run_command; most act on the selection (see select).", edits: false, schema: none },
    Def { name: "edit_balls", title: "Add, change, remove balls", description: "Edits one chart in one undo step: `clear` removes the balls in [from, to), `delete` removes balls by index, `update` changes fields of balls by index, `add` places new balls (objects like {\"t\": 12.5, \"x\": -0.4, \"kind\": \"tap\"} plus optional end_t / end_x for slides and flight controls from / curve / swing / bank / arc / speed). Indexes refer to the chart before this call. Values are clamped to their ranges; the chart is kept sorted.", edits: true, schema: || obj(json!({ "difficulty": diff_prop(), "clear": { "type": "object", "properties": { "from": { "type": "number" }, "to": { "type": "number" } } }, "delete": { "type": "array", "items": { "type": "integer" } }, "update": { "type": "array", "items": { "type": "object" }, "description": "[{\"index\": 3, \"x\": 0.5, \"kind\": \"smash\"}, …]" }, "add": { "type": "array", "items": { "type": "object" } }, "label": { "type": "string", "description": "Undo step name." } }), &[]) },
    Def { name: "select", title: "Select in the Studio", description: "Sets the Studio's selection (what run_command acts on and what the person sees highlighted): balls by index, by time range and / or kind, a section's balls, or a target (camera, lane, stage, post, lyrics or a layer id). Also moves the playhead with `time`.", edits: false, schema: || obj(json!({ "difficulty": diff_prop(), "indices": { "type": "array", "items": { "type": "integer" } }, "from": { "type": "number" }, "to": { "type": "number" }, "kinds": { "type": "array", "items": { "type": "string" } }, "target": { "type": "string" }, "none": { "type": "boolean" }, "time": { "type": "number" } }), &[]) },
    Def { name: "run_command", title: "Run a Studio command", description: "Runs any Studio command by id (list_commands), e.g. quantize, snap_hits, mirror, humanize, thin, densify, generate, reduce, path shapes, copy a chart to another difficulty, add a marker. `repeat` runs it several times.", edits: true, schema: || obj(json!({ "id": { "type": "string" }, "repeat": { "type": "integer", "minimum": 1, "maximum": 32 } }), &["id"]) },
    Def { name: "set_timing", title: "Tempo and first beat", description: "Sets the song's BPM and/or the time of the first downbeat (offset, seconds). Balls keep their times.", edits: true, schema: || obj(json!({ "bpm": { "type": "number" }, "offset": { "type": "number" } }), &[]) },
    Def { name: "edit_show", title: "Sections, cues, drum hits", description: "Replaces parts of show.json: `parts` (sections: [{\"t\", \"end\", \"section\"}], sections intro, calm, build, drop, groove, break, outro), `cues` ([{\"t\", \"fx\", \"dur\"}], played only by levels without a document), `kicks` / `snares` ([[time, strength 0..1], …]), `flips` (quick lane flips, song times). Triggers and modulators read sections, kicks and snares.", edits: true, schema: || obj(json!({ "parts": { "type": "array" }, "cues": { "type": "array" }, "kicks": { "type": "array" }, "snares": { "type": "array" }, "flips": { "type": "array" } }), &[]) },
    Def { name: "edit_visuals", title: "Build the visuals", description: "Edits the level document in one undo step with a list of ops (get_reference topic visuals has the shapes): {\"op\":\"add_layer\", \"layer\":{…}, \"index\"?}, {\"op\":\"update_layer\", \"id\", \"set\":{name, kind, space, blend, t_in, t_out, hidden, text, asset}}, {\"op\":\"remove_layer\", \"id\"}, {\"op\":\"move_layer\", \"id\", \"index\"}, {\"op\":\"set_track\", \"target\", \"prop\", \"base\"?, \"keys\"?, \"mods\"?} (target: camera, lane, stage, post or a layer id; keys replace all keys), {\"op\":\"add_keys\", \"target\", \"prop\", \"keys\":[{\"t\",\"v\",\"ease\"}]}, {\"op\":\"remove_keys\", \"target\", \"prop\", \"from\"?, \"to\"?}, {\"op\":\"remove_track\", \"target\", \"prop\"}, {\"op\":\"set_modulator\", \"modulator\":{id, source, attack, decay}}, {\"op\":\"remove_modulator\", \"id\"}, {\"op\":\"add_trigger\", \"trigger\":{when, then, from?, until?, difficulties?}}, {\"op\":\"remove_trigger\", \"index\"}, {\"op\":\"set_lyric_style\", \"style\":{…}}. All ops apply or none do.", edits: true, schema: || obj(json!({ "ops": { "type": "array", "items": { "type": "object" } }, "label": { "type": "string" } }), &["ops"]) },
    Def { name: "patch_level", title: "Patch the level JSON", description: "JSON Patch (RFC 6902: add, remove, replace, move, copy, test) on the whole open level as get_level returns it with every part: /bpm, /offset, /notes/<0-4>/…, /has, /show/…, /doc/…, /words/…. For anything the other tools don't cover. One undo step; refused if the result isn't a valid level.", edits: true, schema: || obj(json!({ "ops": { "type": "array", "items": { "type": "object" } }, "label": { "type": "string" } }), &["ops"]) },
    Def { name: "set_lyrics", title: "Set the lyrics", description: "Replaces the timed lyrics (lyrics.words.json): [{\"t\": start, \"e\": end, \"w\": word, \"l\": line number, \"s\": section, \"b\": backing vocal}]. How they show is the document's lyric style.", edits: true, schema: || obj(json!({ "words": { "type": "array", "items": { "type": "object" } } }), &["words"]) },
    Def { name: "transcribe", title: "Time the lyrics with Whisper", description: "Runs the bundled Whisper speech model over the song (about a minute) to time the lyrics word by word. Pass the lyrics text (one line per line, [Verse] tags, or an LRC) for exact words; without it Whisper writes what it hears. The words go into the level when it's done (one undo step); poll transcription_status.", edits: true, schema: || obj(json!({ "lyrics": { "type": "string" }, "language": { "type": "string", "description": "e.g. en, de; default: guessed." } }), &[]) },
    Def { name: "transcription_status", title: "Whisper progress", description: "Progress of a running transcribe, or its result.", edits: false, schema: none },
    Def { name: "set_song_info", title: "Song details", description: "Changes song.json details: title, artist, genre, moods (up to 5), preview start (seconds).", edits: true, schema: || obj(json!({ "title": { "type": "string" }, "artist": { "type": "string" }, "genre": { "type": "string" }, "moods": { "type": "array", "items": { "type": "string" } }, "preview_start": { "type": "number" } }), &[]) },
    Def { name: "add_asset", title: "Add a picture", description: "Puts a picture (PNG or JPEG) into the song folder for image layers (layer `asset` = the file name). From a file on this computer (`path`) or base64 data (`data`).", edits: true, schema: || obj(json!({ "name": { "type": "string", "description": "File name, e.g. moon.png" }, "path": { "type": "string" }, "data": { "type": "string", "description": "base64" } }), &["name"]) },
    Def { name: "transport", title: "Playback", description: "Moves the playhead and plays / pauses the preview for the person watching: action play, pause, seek (time), rate (0.25–2), loop (from, to; omit both to turn looping off).", edits: false, schema: || obj(json!({ "action": { "type": "string", "enum": ["play", "pause", "seek", "rate", "loop"] }, "time": { "type": "number" }, "rate": { "type": "number" }, "from": { "type": "number" }, "to": { "type": "number" } }), &["action"]) },
    Def { name: "set_view", title: "Studio view", description: "What the person sees: the chart (difficulty), the preview mode (game, top, side), and the timeline fitted to the song or the selection.", edits: false, schema: || obj(json!({ "difficulty": diff_prop(), "mode": { "type": "string", "enum": ["game", "top", "side"] }, "fit": { "type": "string", "enum": ["song", "selection"] } }), &[]) },
    Def { name: "play_test", title: "Play-test", description: "Starts a play-test of the open chart from a time (default: the playhead) for the person at the computer; Esc brings them back to the Studio.", edits: false, schema: || obj(json!({ "from": { "type": "number" } }), &[]) },
    Def { name: "history", title: "Undo / redo", description: "action undo or redo (`steps`, default 1), or list (the undo and redo stacks).", edits: true, schema: || obj(json!({ "action": { "type": "string", "enum": ["undo", "redo", "list"] }, "steps": { "type": "integer", "minimum": 1, "maximum": 50 } }), &["action"]) },
    Def { name: "save", title: "Save", description: "Saves the level into its song folder (charts, show.json, level.json, lyrics).", edits: true, schema: none },
    Def { name: "revert", title: "Revert", description: "Throws away unsaved changes (back to the last save).", edits: true, schema: none },
    Def { name: "export_toki", title: "Export .toki", description: "Saves, then seals the song folder as a .toki level package next to it (dev machines).", edits: true, schema: none },
];

pub fn find(name: &str) -> Option<&'static Def> {
    TOOLS.iter().find(|d| d.name == name)
}

pub fn list() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|d| {
            json!({
                "name": d.name,
                "title": d.title,
                "description": d.description,
                "inputSchema": (d.schema)(),
                "annotations": { "readOnlyHint": !d.edits, "destructiveHint": d.edits && matches!(d.name, "revert" | "edit_balls" | "patch_level" | "edit_visuals"), "openWorldHint": false },
            })
        })
        .collect()
}

pub const INSTRUCTIONS: &str = "Euphonia is a one-paddle rhythm game: balls fly from the horizon and land on the player's paddle on the beat. This server drives Euphonia's Studio, its level editor, live: whatever you change shows in the Studio at once, and every change is one undo step named \"Claude: …\" the person can undo.

How to work:
1. status, then list_songs / open_song (or import_song for a new audio file).
2. get_reference once (exact JSON shapes and ranges), get_level with summary, and get_analysis for the music (beats, sections, kicks, snares, energy).
3. Balls: edit_balls per chart (easy < normal < hard < expert; ultra optional). Place them on beats / drum hits from get_analysis; x is the landing spot -1..1. Keep easy charts sparse and readable, build density into drops. validate after big edits.
4. Visuals: edit_visuals (layers, camera / lane / stage / post tracks with keyframes, modulators from kick / snare / bass / energy, triggers on sections, kicks, words). Screen units: (0,0) is the screen centre, 1080 tall, y down. Check your work with screenshot at a few times.
5. Lyrics: transcribe (with the lyrics text when you have it) or set_lyrics, then the lyric style in edit_visuals.
6. save when the person is happy (nothing is written to disk before that). play_test lets them try it.
Never invent song ids or layer ids: read them. Prefer several small, named edits over one huge one.";

// ---------------------------------------------------------------- resources

const LEVEL_DOC: &str = include_str!("../../docs/LEVEL_V2.md");
const STUDIO_DOC: &str = include_str!("../../docs/STUDIO.md");
const SHOWCASE: &str = include_str!("../../songs/rezadead-pretend/level.json");

pub fn resources() -> Vec<Value> {
    vec![
        json!({ "uri": "euphonia://reference", "name": "reference", "title": "Level format reference", "mimeType": "application/json", "description": "Same as the get_reference tool." }),
        json!({ "uri": "euphonia://docs/level-format", "name": "level-format", "title": "Levels v2: the level document, runtime and lyrics", "mimeType": "text/markdown" }),
        json!({ "uri": "euphonia://docs/studio", "name": "studio", "title": "The Studio (level editor) spec", "mimeType": "text/markdown" }),
        json!({ "uri": "euphonia://examples/showcase-level", "name": "showcase-level", "title": "A finished level document (RezaDead - Pretend: 38 layers, 23 triggers, 8 modulators)", "mimeType": "application/json" }),
    ]
}

pub fn read_resource(uri: &str) -> Option<(&'static str, String)> {
    Some(match uri {
        "euphonia://reference" => ("application/json", serde_json::to_string_pretty(&reference("all")).unwrap_or_default()),
        "euphonia://docs/level-format" => ("text/markdown", LEVEL_DOC.to_string()),
        "euphonia://docs/studio" => ("text/markdown", STUDIO_DOC.to_string()),
        "euphonia://examples/showcase-level" => ("application/json", SHOWCASE.to_string()),
        _ => return None,
    })
}

// ---------------------------------------------------------------- prompts

pub fn prompts() -> Vec<Value> {
    vec![
        json!({ "name": "build_level", "title": "Build a whole level", "description": "Charts all difficulties and makes the visuals and lyrics for a song.", "arguments": [{ "name": "song", "description": "Song id (empty: the open one)" }, { "name": "style", "description": "Look and feel, e.g. 'neon synthwave, calm intro, huge drop'" }] }),
        json!({ "name": "chart_section", "title": "Chart a section", "description": "Charts one time range on one difficulty.", "arguments": [{ "name": "difficulty" }, { "name": "from" }, { "name": "to" }] }),
        json!({ "name": "make_easier", "title": "Easier chart from a harder one", "description": "Builds a lower difficulty from a higher one.", "arguments": [{ "name": "from" }, { "name": "to" }] }),
        json!({ "name": "review_level", "title": "Review the level", "description": "Plays critic: validation, density curve, visual checks with screenshots, concrete fixes.", "arguments": [] }),
    ]
}

pub fn prompt(name: &str, args: &Value) -> Option<Value> {
    let a = |k: &str, d: &str| args.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(d).to_string();
    let text = match name {
        "build_level" => format!(
            "Build a complete Euphonia level for {}. Style: {}.\n1. status; open the song if needed; get_reference; get_level (summary, show); get_analysis over the whole song.\n2. Fix the sections (edit_show) if they don't match the music.\n3. Chart expert first on the beat grid and drum hits, then hard, normal, easy (sparser, fewer kinds); validate each.\n4. Visuals with edit_visuals: a stage palette, backdrop layers, camera moves on section changes, modulators on kick / bass, triggers for drops; screenshot intro, build, drop and outro and refine.\n5. Lyrics: transcribe, then a lyric style that fits.\n6. Summarise what you made and ask before you save.",
            a("song", "the song open in the Studio"),
            a("style", "whatever fits the music")
        ),
        "chart_section" => format!(
            "Chart {} from {} s to {} s. get_analysis for that range, get_balls to see what's there, then edit_balls (clear the range first if it's being redone). Match the density to the difficulty and the section's energy; validate and fix.",
            a("difficulty", "the open difficulty"),
            a("from", "0"),
            a("to", "the end")
        ),
        "make_easier" => format!(
            "Make the {} chart from the {} chart: keep its strongest beats (downbeats, kicks, vocal hits), drop fast runs, slides and spikes that need quick moves, widen gaps, keep the musical phrasing. get_balls on both, then edit_balls on the target; validate.",
            a("to", "easier"),
            a("from", "next harder")
        ),
        "review_level" => "Review the open level: validate and stats for every chart, get_level summary, check the difficulty curve between charts, screenshot the game view at the start of each section, look for empty or cluttered moments, unreadable text, visuals off the beat. List concrete fixes, most important first, and offer to apply them.".to_string(),
        _ => return None,
    };
    Some(json!({ "description": name, "messages": [{ "role": "user", "content": { "type": "text", "text": text } }] }))
}

// ---------------------------------------------------------------- reference

/// The format reference, from the game's own tables and types (examples are serialised from
/// real values, so the shapes are exactly what the game reads).
pub fn reference(topic: &str) -> Value {
    use crate::chart::{Note, NoteKind};
    use toki_level::doc::{layer_specs, Action, Blend, Ease, Key, Layer, LayerKind, LyricStyle, ModRef, Modulator, PropSpec, ShapeKind, Source, Space, Track, Trigger, When, CAMERA_PROPS, LANE_PROPS, POST_PROPS, STAGE_PROPS};
    use toki_level::doc::Value as V;
    let all = topic == "all" || topic.is_empty();
    let mut out = serde_json::Map::new();
    let specs = |s: &[PropSpec]| -> Value { s.iter().map(|(n, d, lo, hi)| json!({ "prop": n, "default": d, "min": lo, "max": hi })).collect::<Vec<_>>().into() };
    if all || topic == "balls" {
        let ex = |n: Note| serde_json::to_value(n).unwrap_or_default();
        out.insert(
            "balls".into(),
            json!({
                "fields": {
                    "t": "song seconds when the ball reaches the paddle line",
                    "x": "landing spot across the lane, -1 (left) .. 1 (right)",
                    "kind": "tap | smash (catch + press on impact; big moments) | chain (small droplets in a stream, just be under them) | spike (dodge: do NOT be under it) | slide (lands then rides to end_x until end_t) | curve (tap whose flight swerves) | prism (white ball that splits on a beat; consecutive prisms form one group) | comet (super fast, waits beyond the horizon; drop starts) | eclipse (the stage goes dark, its corona is the only light for a few balls)",
                    "end_t / end_x": "slides only",
                    "from": format!("launch point at the far wall, lane x {:?}", crate::chart::FROM_RANGE),
                    "curve": format!("sideways swerve, lane units {:?}", crate::chart::CURVE_RANGE),
                    "swing": format!("S-curve, lane units {:?}", crate::chart::SWING_RANGE),
                    "bank": "bounce off a side wall: -1 left, 1 right",
                    "arc": format!("lob height {:?}", crate::chart::ARC_RANGE),
                    "speed": format!("flight speed multiplier {:?} (2 = shows up later, flies twice as fast)", crate::chart::SPEED_RANGE),
                },
                "examples": [
                    ex(Note { t: 12.5, x: -0.4, kind: NoteKind::Tap, ..Note::default() }),
                    ex(Note { t: 13.0, x: 0.6, kind: NoteKind::Smash, ..Note::default() }),
                    ex(Note { t: 14.0, x: 0.0, kind: NoteKind::Slide, end_t: Some(15.0), end_x: Some(0.8), ..Note::default() }),
                    ex(Note { t: 16.0, x: 0.3, kind: NoteKind::Curve, curve: Some(1.0), arc: Some(0.6), ..Note::default() }),
                ],
                "charts": "notes index 0 easy, 1 normal, 2 hard, 3 expert, 4 ultra (optional, `has[4]` true when it exists)",
                "guidance": "Easy: about 1 ball per beat or less, small moves, taps and the odd smash. Normal: offbeats, a few chains and slides. Hard: syncopation, spikes, curves. Expert: dense drops, prisms, comets at drop starts. Leave at least ~0.12 s between balls that need a big move; never put a spike where a ball lands at the same time.",
            }),
        );
    }
    if all || topic == "show" {
        out.insert(
            "show".into(),
            json!({
                "parts": "[{\"t\": 0.0, \"end\": 12.85, \"section\": \"intro\"}, …] sections: intro, calm, build, drop, groove, break, outro",
                "cues": "[{\"t\": 17.2, \"fx\": \"flash\", \"dur\": 0.0}] fx: flash, shockwave, lasers, strobe, confetti, title, blackout (only used by levels without a document; with one, use fx triggers)",
                "kicks / snares": "[[time, strength 0..1], …] drum hits; modulators and triggers react to them",
                "flips": "[time, …] quick lane flips the classic look plays",
            }),
        );
    }
    if all || topic == "visuals" {
        let kinds = [LayerKind::Shape(ShapeKind::Rect), LayerKind::Shape(ShapeKind::Ellipse), LayerKind::Shape(ShapeKind::Ring), LayerKind::Shape(ShapeKind::Polygon), LayerKind::Shape(ShapeKind::Star), LayerKind::Shape(ShapeKind::Line), LayerKind::Text, LayerKind::Image, LayerKind::Particles, LayerKind::Spectrum, LayerKind::Lasers];
        let mut layer_kinds = serde_json::Map::new();
        for k in kinds {
            let name = serde_json::to_value(k).unwrap_or_default();
            let key = match &name {
                Value::String(s) => s.clone(),
                Value::Object(m) => m.iter().next().map(|(a, b)| format!("{a}:{}", b.as_str().unwrap_or(""))).unwrap_or_default(),
                _ => String::new(),
            };
            layer_kinds.insert(key, json!({ "kind": name, "props": specs(&layer_specs(k)) }));
        }
        let mut layer = Layer { id: "halo".into(), name: "Sun halo".into(), kind: LayerKind::Shape(ShapeKind::Ellipse), space: Space::Backdrop, blend: Blend::Add, ..Layer::default() };
        layer.props.insert("y".into(), Track::constant(V::F(-200.0)));
        layer.props.insert("w".into(), Track::constant(V::F(800.0)));
        layer.props.insert("h".into(), Track::constant(V::F(800.0)));
        let mut col = Track::constant(V::C([1.0, 0.6, 0.3, 0.2]));
        col.keys = vec![Key { t: 17.2, v: V::C([1.0, 0.6, 0.3, 0.2]), ease: Ease::OutCubic }, Key { t: 18.0, v: V::C([1.0, 0.3, 0.6, 0.5]), ease: Ease::Linear }];
        col.mods = vec![ModRef { id: "kick".into(), amount: 0.25 }];
        layer.props.insert("color".into(), col);
        let mods = [
            Modulator { id: "kick".into(), source: Source::Kick, attack: 0.0, decay: 0.25 },
            Modulator { id: "bass".into(), source: Source::Bass, attack: 0.05, decay: 0.3 },
            Modulator { id: "pulse".into(), source: Source::Lfo(4.0), attack: 0.0, decay: 0.25 },
            Modulator { id: "drift".into(), source: Source::Noise(0.5), attack: 0.0, decay: 0.25 },
        ];
        let triggers = [
            Trigger { when: When::Section("drop".into()), then: Action::Fx { fx: "shockwave".into(), dur: 0.0 }, from: None, until: None, difficulties: vec![] },
            Trigger { when: When::Kick, then: Action::CameraKick { shake: 6.0, zoom: 0.03 }, from: Some(17.2), until: Some(34.6), difficulties: vec![] },
            Trigger { when: When::Time(52.1), then: Action::Burst { layer: "sparks".into(), count: 80 }, from: None, until: None, difficulties: vec![] },
            Trigger { when: When::Snare, then: Action::Pulse { target: "halo".into(), prop: "glow".into(), delta: 0.8, dur: 0.3 }, from: None, until: None, difficulties: vec![] },
            Trigger { when: When::Word("love".into()), then: Action::Flip { dur: 0.6 }, from: None, until: None, difficulties: vec!["expert".into(), "ultra".into()] },
        ];
        out.insert(
            "visuals".into(),
            json!({
                "document": "level.json: {version, layers: [Layer], camera: Props, lane: Props, stage: Props, post: Props, modulators: [Modulator], triggers: [Trigger], lyrics: LyricStyle}. Props = {prop name: Track}; Track = {base, keys: [{t, v, ease}], mods: [{id, amount}]}. A value is a number or an RGBA colour [r, g, b, a] 0..1. A key's ease shapes the way into the next key.",
                "units": "screen / backdrop: (0,0) the screen centre, 1080 units tall, y down; z pushes a layer back. world: x across the lane (rails at ±1.08), y up, z away from the paddle line (balls launch at z 3.3). rot in degrees, clockwise.",
                "spaces": "screen (over everything, under the HUD), backdrop (behind the lane, in the glowing world layer), world (in the lane's 3D space, under the balls)",
                "blend": "normal | add (light)",
                "t_in / t_out": "seconds the layer exists; t_out -1 = until the end",
                "text": "text layers: the text (\\n breaks lines; {title} {artist} {lyric} {word} are filled in); `asset` = font",
                "image": "image layers: `asset` = a picture file in the song folder (add_asset)",
                "fonts": crate::scenes::datalevel::FONTS.iter().map(|f| f.0).collect::<Vec<_>>(),
                "layer_kinds": layer_kinds,
                "targets": { "camera": specs(CAMERA_PROPS), "lane": specs(LANE_PROPS), "stage": specs(STAGE_PROPS), "post": specs(POST_PROPS) },
                "eases": Ease::NAMED.iter().map(|e| serde_json::to_value(e).unwrap_or_default()).chain([serde_json::to_value(Ease::Bezier([0.2, 0.0, 0.2, 1.0])).unwrap_or_default()]).collect::<Vec<_>>(),
                "modulator_sources": "kick, snare (drum-hit envelopes), bass, energy (smoothed levels), beat_phase, bar_phase, section_progress (0→1 ramps), {\"lfo\": beats}, {\"noise\": speed}, catch, miss, word (envelopes)",
                "trigger_when": "{\"time\": t}, {\"section\": \"drop\"|\"*\"}, \"kick\", \"snare\", {\"word\": \"text\"|\"*\"}, \"catch\", \"miss\"",
                "trigger_actions": "fx (flash, shockwave, lasers, strobe, confetti, title, blackout; dur 0 = usual), camera_kick {shake, zoom}, burst {layer (a particles layer id), count}, pulse {target, prop, delta, dur}, flip {dur: < 0.9 quick turn, longer = upside down and back} (keep flips clear of balls)",
                "example_layer": serde_json::to_value(&layer).unwrap_or_default(),
                "example_modulators": serde_json::to_value(mods).unwrap_or_default(),
                "example_triggers": serde_json::to_value(triggers).unwrap_or_default(),
                "lyric_style": serde_json::to_value(LyricStyle::default()).unwrap_or_default(),
                "lyric_modes": "off | line | words (karaoke)",
                "tips": "Start from a palette: stage top / bottom / accent colours per section with keys at section starts. Put big shapes and particles in backdrop with blend add. Drive glow / opacity / scale with kick and bass modulators instead of hand keys. Camera: small zoom and roll keys on section changes, camera_kick triggers on kicks in drops. Text in screen space, short and big. Look at the showcase resource for a finished example.",
            }),
        );
    }
    if all || topic == "lyrics" {
        out.insert(
            "lyrics".into(),
            json!({
                "words": "[{\"t\": 12.31, \"e\": 12.6, \"w\": \"Hello\", \"l\": 0, \"s\": \"verse\", \"b\": false}, …] t / e start and end seconds, l line number, s section (verse, chorus, …), b backing vocal",
                "style": "the document's `lyrics` (edit_visuals set_lyric_style): mode off | line | words, y, size, color, highlight, pop",
            }),
        );
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_examples_parse_back() {
        let r = reference("all");
        let layer: toki_level::doc::Layer = serde_json::from_value(r["visuals"]["example_layer"].clone()).unwrap();
        assert_eq!(layer.id, "halo");
        let _: Vec<toki_level::doc::Trigger> = serde_json::from_value(r["visuals"]["example_triggers"].clone()).unwrap();
        let _: Vec<toki_level::doc::Modulator> = serde_json::from_value(r["visuals"]["example_modulators"].clone()).unwrap();
        for n in r["balls"]["examples"].as_array().unwrap() {
            let _: crate::chart::Note = serde_json::from_value(n.clone()).unwrap();
        }
    }

    #[test]
    fn tool_names_are_unique() {
        let mut names: Vec<&str> = TOOLS.iter().map(|d| d.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), TOOLS.len());
    }
}
