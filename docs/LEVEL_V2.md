# Levels v2: data-driven shows, the in-game studio, lyrics from Whisper

Goal: everything a level shows besides its balls is **data** (`level.json` next to the charts,
and inside the `.toki` package), authored in an **in-game editor** ("Studio") with a live preview
through the game's own renderer. SplitScreen-quality levels without writing Rust. The longer road
(3D world, panes, typography) is in the Euphonia Editor repo's ROADMAP.md; this is its first slice.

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

As built (src/scenes/game.rs): `Game::for_studio(ctx: &mut Ctx, entry: &SongEntry, diff:
Difficulty) -> Game` (uses the song in `ctx.cache` when the Studio loaded it, else decodes and
analyses it; a missing chart is an empty one; always plays the level document, an empty one
while the song has none; starts paused at 0). `studio_seek(ctx, t: f64)`, `studio_play(ctx,
bool)`, `studio_time() -> f64` (song seconds, the music clock), `studio_playing() -> bool`,
`studio_set_chart(Chart)`, `studio_set_doc(LevelDoc)`, `studio_set_show(Show)`. Drive it like
any scene (`update`, `draw_bg`, `draw`); while paused the playhead holds and the frame keeps
redrawing that moment. A seek puts every ball where the bot left it (earlier ones caught, a slide
under way riding the paddle), drops effects in flight, re-arms the triggers, refills particle
streams and restarts the HUD count; the music follows when playing. No pause menu, results,
uploads, rumble, H / Esc keys.

## Runtime: how the game plays `level.json`

`src/scenes/datalevel.rs` (`Viz::Data`). A song whose song.json names a hand-made theme
(`mode`: visualizer, gothic, splitscreen) keeps it in play; any other song with a `level.json`
(folder or package, `SongEntry::load_doc`) plays it. A broken file is logged and the level keeps
its classic look.

* **The show:** sections, kicks and snares still come from show.json (kicks / snares found in the
  audio when it has none: low-band and mid-band onset peaks). Its `cues` don't play: the
  document's `fx` triggers replace them, through the same code (flash, shockwave rings, confetti,
  laser fans from the horizon, title card, strobe, blackout). Hit sounds stay on.
* **Time:** everything that only depends on the song time (keys, kick / snare / word / catch
  envelopes, pulses, flips, camera kicks, running fx) is computed from the time, so a scrub shows
  exactly what a player sees. Triggers fire once per occurrence as the song passes them; a jump
  back of more than 0.25 s re-arms them (smaller clock wobble doesn't); after a jump forward, only
  the last 0.25 s fires. Catch / miss events after the new time are forgotten.
* **Draw order:** stage (gradient `top` → `bottom`, `beams`, `dust`, then `dim` over them) and the
  `backdrop` layers in the world layer (bloom, upright while the lane rolls / flips); the lane
  light (`lane` props) and the `world` layers over the court floor, through the lane camera, under
  the balls; the `screen` layers and the lyrics in the crisp UI layer under the HUD. Layers draw in
  document order within a space.
* **Units:** screen / backdrop: (0, 0) the screen centre, 1080 units tall, **y down**; `z` pushes a
  layer back (scale 10 / (10 + z), toward the centre). World: x across the lane (rails at ±1.08),
  y up, z away from the paddle line (balls launch at z 3.3); sizes are screen units at the paddle
  line and shrink with depth (billboards). `rot` in degrees, clockwise.
* **Layer props:** `opacity` multiplies the colour's alpha; `glow` adds a soft additive halo
  behind the layer; blend `add` draws it as light. Shapes are `w` × `h` (rect, ellipse; ring adds
  `thickness` inward; polygon / star are `sides` points starting at the top, star `inner` = inner
  radius ratio; line is `w` long and `thickness` thick). **Text:** `asset` names the face
  (`datalevel::FONTS`: hero, hero-bold, ui, ui-semi, ui-bold, mono, audiowide, bungee, krona,
  zen-dots, vt323, …, or display-N; empty = hero); `size`, `tracking` (em); `\n` breaks lines;
  `{title}` `{artist}` `{lyric}` (the line being sung) `{word}` (the word being sung). **Image:**
  `asset` is a picture next to level.json; `w` is its width, `h` its height (keeps the picture's
  shape when the layer has no `h` track); a negative `sx` / `sy` mirrors it. **Particles:** spawn
  in a `w` × `h` box at the layer (turned by `rot`), `rate` per second plus trigger bursts, `angle`
  (-90 = up) ± `spread` / 2, `speed`, `life`, `size`, `gravity` (+ = down); in the world they ride
  along with the emitter. **Spectrum:** `bars` bars across `w` (bass on the left; `sx` -1 mirrors),
  growing up from the anchor by up to `height`. **Lasers:** a fan of `beams` pointing up (`rot`
  turns it), `spread` degrees wide, `length` long, `thickness` thick, always additive.
* **Camera:** `zoom` multiplies the game's zoom, `roll` (degrees) adds to its roll, `flip` 0..1
  turns the lane upside down (1 = fully), `shake` is a continuous jitter (screen units; Settings →
  SCREEN SHAKE scales it), `x` / `y` move the camera (the world moves the other way), `yaw`
  (degrees) turns the court, `horizon` raises the eye (screen units at the paddle line). The game's
  own feel (catch kicks, beat breathing, intro push-in) stays underneath; hand-made themes' camera
  drift is off.
* **Lane:** `color` tints the accent for the lane light (a wash over the floor, glowing rails,
  grid lines with a spark running down them each beat); `glow`, `grid` and `opacity` scale it.
* **Stage:** `top` / `bottom` gradient, `accent` (the level's colour: rails, floor, balls, HUD
  bars, beams, dust; the song's own hue while the document sets no `accent` track), `beams`,
  `dust`, `dim`.
* **Post:** `bloom` multiplies the game's bloom, `chroma` / `glitch` add (both toned down by
  REDUCE FLASHING), `vignette` 0.3 = the game's own, `desat` raises desaturation, `tint` (rgb,
  amount) washes the picture, `zoomblur` rushes from the centre, `grain` sets film grain.
* **Modulators:** envelope sources rise linearly over `attack` and fall back to 0 over `decay`
  (quadratic); overlapping hits take the strongest, never the sum. `bass` (spectrum < ~90 Hz) and
  `energy` (fast loudness) are smoothed with `attack` / `decay` as time constants. `beat_phase` /
  `bar_phase` count from song.json's offset; `lfo` is 0 on the downbeat and 1 half a period
  later; `noise` is smooth value noise; `word` is 1 while a word is sung, then decays. A track's
  value is keys + Σ modulator × amount (colours: added to r, g, b) + any running pulse.
* **Triggers:** `from` / `until` limit the song times, `difficulties` the charts ("easy" …
  "ultra"). `section` matches the show's section names (or "*"); `word` matches the sung word
  ignoring case and punctuation (or "*"). Actions: `fx` (`dur` 0 = the effect's usual length),
  `camera_kick` (zoom punch and shake, 0.6 s ring-out), `burst` (a particles layer by id),
  `pulse` (`target` = a layer id or camera / lane / stage / post; the prop goes up by `delta` and
  back over `dur`, half a sine), `flip` (`dur` < 0.9 s: one quick full turn; longer: upside down,
  hold, back, 0.4 s each way). Flips are the author's to keep clear of landing balls.
* **Lyrics:** words.json timings (else the `.lrc` lines with the words spread over each line);
  `line` shows the line, `words` the karaoke (sung words in `color`, the word being sung in
  `highlight` with a `pop` scale and glow, the rest dimmed); `y` / `size` in screen units.
* **Cost:** the showcase (songs/rezadead-pretend/level.json, 38 layers, 23 triggers, 8
  modulators) takes about 0.4 ms update + 0.45 ms draw per frame on the CPU in a debug build;
  pictures load and text glyphs rasterize ahead of need, a few milliseconds per frame.

## Lyrics

`lyrics.words.json` keeps its format. The studio's Lyrics panel: paste lyrics (plain text or LRC)
or leave it empty, press TRANSCRIBE: Whisper (small, quantised, bundled in the binary) finds the
words and their times; pasted text replaces Whisper's guesses where they line up (sequence
alignment), LRC line times anchor the lines. The model isn't in git (too big): run
`scripts/fetch_whisper_model.sh` once before building; builds without it say so in the panel.

**The model.** whisper.cpp's multilingual `small` model quantised to 8 bits
(`ggml-small-q8_0.bin`, 264 MB, SHA-256 checked by the script) goes to `assets/models/`
(gitignored). `build.rs` sees the file and sets `cfg(toki_whisper_model)`; `src/lyrics/engine.rs`
then embeds it with `include_bytes!` (the app grows by 264 MB; the crate takes ~8 s longer to
build). Without the file the game builds and runs as before, and `lyrics::model_bundled()` is
false: TRANSCRIBE says "the Whisper model isn't bundled in this build: run
scripts/fetch_whisper_model.sh and rebuild". Phones never get Whisper (not even the dependency).
whisper.cpp (via `whisper-rs` 0.16) is C++ compiled by cmake during the build: the Mac needs
`cmake` (Homebrew) and the Xcode command line tools; CPU only, no GPU backends. Release
builds should set `GGML_NATIVE=OFF` in the environment (e.g. `.cargo/config.toml` `[env]`), or
whisper.cpp is tuned to the building machine's CPU (`-march=native`) and may crash on older
CPUs. Cross-checking for Windows from Linux with mingw needs
`CFLAGS_x86_64_pc_windows_gnu=-D_WIN32_WINNT=0x0601` (and the same for `CXXFLAGS_…`): Ubuntu's
mingw headers lack a Windows 10 API ggml uses. MSVC builds need nothing.

**API** (`src/lyrics/mod.rs`): `Transcription::start(audio: Arc<SoundBuffer>, lyrics: &str,
language: Option<&str>)` runs on a worker thread; `progress() -> f32` (0..1), `poll() ->
Option<&Result<Vec<Word>, String>>`, `cancel()` (or drop it; `Err(lyrics::CANCELLED)` then).
`Word { text, t0, t1, line, section, backing }`, times in song seconds. `words_json(&[Word])`,
`save(dir, &[Word], lrc_name)` (lyrics.words.json, optionally a matching `.lrc`),
`load_words(json)`, `lrc(&[Word])`. `run(...)` is the same job, blocking.

**What it does.** The song is decoded (`crate::audio`), mixed to mono and resampled to 16 kHz
(windowed-sinc low-pass). It is cut into 30 s windows overlapping by 4 s or more; up to four
workers (one per core) transcribe them at once, one thread each (whisper.cpp's threads wait for
each other in spin loops and collapse when the game wants the same cores). Greedy decoding with
whisper.cpp's temperature fallback, one decode per window. Word times come from whisper.cpp's
attention alignment (DTW, the `small` alignment heads), corrected for an off-by-one: whisper.cpp
gives each token the time where the *next* token starts, so a token starts at the time given to
the one before it; then 0.1 s earlier (measured lag). Tokens merge into words at spaces;
punctuation sticks to its word; "[Music]" / "♪" are dropped, and so are words the audio doesn't
back (four or more piled onto one spot: lines Whisper made up). Each window keeps the words of
its middle part. The language is the caller's, else English when the pasted lyrics clearly are,
else Whisper's guess from the loudest 30 s.

The pasted text: one line per lyric line, `[Verse 1]` style tags give the section (lower case,
number dropped: "pre-chorus"; lines before the first tag are "intro", text without tags is all
"verse"), a line wholly in parentheses is a backing line (`b`, parentheses dropped), words are
the line's whitespace tokens exactly as written (so word k of line l matches the `.lrc` the
game reads). LRC: `[mm:ss.xx]` stamps (several per line = sung once per stamp), `[offset:]`
honoured, headers skipped, `<mm:ss.xx>` word stamps ignored, empty stamps are rests (a word
can't run past one). Plain text gives Whisper no prompt (every prompt made without times, the
opening lines, the whole lyrics, a list of the song's words, made it write prompt lines where
they aren't sung and scored worse); LRC prompts each window with the lines stamped inside it.

Alignment: Needleman-Wunsch on normalised words (letters and digits, lower case), scored by
spelling similarity, with one-to-two / two-to-one pairs ("tryna" / "try na"); with LRC, pairing
a word with one heard outside its line's stamps costs extra, so a repeated chorus pairs with the
right repeat. Close pairs give the time; loose pairs (a misheard word in the right place) only
between close ones. LRC stamps pin each line's first word. Words still without a time are spread
between their timed neighbours at the song's own singing pace (measured from the pairs), the
end of a missed line next to the line before it, the start of one next to the line after.
Without pasted lyrics the result is Whisper's words, split into lines at pauses and sentence
ends, all "verse".

**Measured** (`cargo test --bin toki splitscreen_whisper -- --ignored --nocapture`: SplitScreen,
3:12, against its hand-checked lyrics.words.json, made on the desktop with Whisper large-v3 on
the Demucs vocal stem): with lyrics.txt pasted, all 413 words come out exactly as written, word
starts off by a median 0.11 s (72 % within 0.25 s, 82 % within 0.5 s; the misses are lines
Whisper can't hear at all, the bridge's vocal chops and echoes, which get spread between their
neighbours). Without lyrics Whisper's own words are right for ~60 % of the song's words (by
spelling), and those start within a median 0.09 s. Transcription took 65–70 s on a 4-core
2.1 GHz Xeon cloud machine (100 s while other builds ran); expect about the same or up to twice
that on a 2017 4-core Intel Mac. `realign_saved_transcription` re-runs only the alignment on a
saved transcription, for tuning.

## The Studio

Replaces the Song Builder. Layout (desktop): top bar (level, difficulty, tools, transport, save /
export / play-test), preview centre (the real game at the playhead), outliner left (level, layers,
camera / lane / stage / post, modulators, triggers), inspector right (the selection's props with
keyframe buttons, easing, modulators), sequencer bottom (bars / beats ruler, waveform, sections,
the difficulty's notes, lyrics, a row per animated prop with its keys). Scrub anywhere, play,
loop, zoom; place / move / delete balls of every kind; keyframe any prop at the playhead; undo /
redo; save (song folder) and export `.toki`.
