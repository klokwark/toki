# Levels v2: data-driven shows, the in-game studio, lyrics from Whisper

Goal: everything a level shows besides its balls is **data** (`level.json` next to the charts,
and inside the `.toki` package), authored in an **in-game editor** ("Studio") with a live preview
through the game's own renderer. SplitScreen-quality levels without writing Rust. The longer road
(3D world, panes, typography) is in the Toki Editor repo's ROADMAP.md; this is its first slice.

## The document (`crates/toki-level/src/doc.rs`)

`LevelDoc` = layers + fixed targets (camera, lane, stage, post) + modulators + triggers + lyric
style. Shared by the game, the studio and the package format.

* **Layer**: kind (shape: rect / ellipse / ring / polygon / star / line; text; image; particles;
  spectrum; lasers), space (`screen` over everything, `backdrop` behind the lane in the glowing
  world layer, `world` in the lane's 3D space), blend (normal / add), in and out times, `props`.
* **Props** are tracks: `base` value, sorted `keys` (time, value, easing *into the next key*),
  `mods` (modulator id × amount, added on top). Values are numbers or RGBA colours.
  `*_PROPS` tables give each target's props with default and range (the inspector and the player
  both use them).
* **Modulators**: named signals 0..1 from kick, snare, bass, energy, beat / bar phase, section
  progress, LFO (period in beats), noise, catch, miss, the sung word; attack / decay seconds.
* **Triggers**: when (time, section start, kick, snare, sung word, catch, miss) → action (built-in
  fx, camera kick, particle burst, prop pulse, lane flip), optional time window and difficulties.
* **Lyrics**: off / line / word-by-word, position, size, colours, pop.

Screen units: (0, 0) is the screen centre, 1080 units tall. World units: lane x -1..1, y up,
z away from the paddle line.

## Who owns what (current build-out)

| part | where | owner |
|---|---|---|
| schema, keyframes, easing | `crates/toki-level/src/doc.rs` | done |
| runtime: the game plays level.json (`Viz::Data`), packaging, Game edit-mode API | `src/scenes/datalevel.rs`, hooks in `visualizer.rs` / `game.rs` / `song.rs` | runtime |
| lyrics: bundled Whisper, alignment with pasted lyrics / LRC | `src/lyrics/`, `scripts/fetch_whisper_model.sh` | lyrics |
| the Studio (editor scene) | `src/scenes/studio/` | studio |

### Game edit-mode API (runtime owns, studio uses)

The studio embeds a real `Game` for its preview (rendered offscreen like the recorder does,
`Gfx::capture`). `Game` gets:

* `Game::for_studio(ctx, entry, diff) -> Game`: no READY screen, no results, no score upload,
  the bot plays (auto) so the paddle shows where balls land.
* `studio_seek(&mut self, ctx, t)`, `studio_play(&mut self, ctx, playing: bool)`,
  `studio_time(&self) -> f64`.
* `studio_set_chart(&mut self, chart)`, `studio_set_doc(&mut self, doc)`,
  `studio_set_show(&mut self, show)`: hot-reload after an edit, keeping the time.

## Lyrics

`lyrics.words.json` keeps its format. The studio's Lyrics panel: paste lyrics (plain text or LRC)
or leave it empty, press TRANSCRIBE: Whisper (small, quantised, bundled in the binary) finds the
words and their times; pasted text replaces Whisper's guesses where they line up (sequence
alignment), LRC line times anchor the lines. The model isn't in git (too big): run
`scripts/fetch_whisper_model.sh` once before building; builds without it say so in the panel.

## The Studio

Replaces the Song Builder. Layout (desktop): top bar (level, difficulty, tools, transport, save /
export / play-test), preview centre (the real game at the playhead), outliner left (level, layers,
camera / lane / stage / post, modulators, triggers), inspector right (the selection's props with
keyframe buttons, easing, modulators), sequencer bottom (bars / beats ruler, waveform, sections,
the difficulty's notes, lyrics, a row per animated prop with its keys). Scrub anywhere, play,
loop, zoom; place / move / delete balls of every kind; keyframe any prop at the playhead; undo /
redo; save (song folder) and export `.toki`.
