# Euphonia Studio

The level editor built into the game (Builder > a song > Studio). One level open at a time,
edited live in the real game renderer. Everything is saved as plain files in the song folder
and plays exactly as edited; `.toki` packages carry the same files.

## What it does

**Viewport** (centre): three views of the level at the playhead.

* **Game**: the real game frame (show, lane, balls, paddle, post effects; HUD on request),
  rendered offscreen through `Game::studio_render` and kept in sync with every edit.
* **Top**: the lane from above, time running up: every ball's flight path, exactly as the game
  flies it (`chart::flights` / `flight_pos`).
* **Side**: depth against height: lobs and flight times.

In the viewport:

* Click a ball to select it (Shift adds); drag it across the lane.
* With the Path tool, drag its handles: launch point (far wall), curve (mid-flight), swing
  (S-curve), lob (Side view). Right-click a handle to reset it.
* With the Speed tool, drag a ball up or down: speed with a flight-time readout.
* The Draw tool places a ball at the playhead with a ghost preview.
* Screen and backdrop layers get gizmos: drag to move, corners to scale (Shift keeps the
  ratio), the top handle to rotate (Shift snaps to 15°). A prop with keys is keyed at the
  playhead.

**Timeline** (bottom): the song at a glance.

* The overview strip shows sections, ball density, markers and the loop. Drag the visible
  window box to move around.
* The ruler: the upper half scrubs, the lower half drags a loop region, and markers sit on it.
* The waveform; a drum-hit track (kick and snare, a snap target); sections (drag edges,
  double-click to split, right-click to change the type).
* The ball track for the current difficulty, using the real ball sprites, with path and speed
  badges, slides as ribbons and an optional ghost of another difficulty.
* Lyrics words: drag them to retime.
* The animation tracks, grouped per target, with keys and the ease shape between them.
* The graph editor (Shift+E): the selected prop's value curve. Drag keys in time and value.
* Every tool works in the ball track:
  * Select (V): click, Shift-click, box, drag; Alt locks the lane, Ctrl-drag duplicates.
  * Draw (D): place a ball; drag a slide to its end.
  * Erase (E): click or drag across balls.
  * Knife (J): cut a slide in two.
  * Pattern brush (B): drag a span to fill it with stream, stairs, zigzag, triangle, jumps,
    burst, spiral or random walk, at the snap.
  * Stretch (T): drag the selection's edges.
  * Speed (S) and Hand (H).
* Right-click a ball for kind, path presets and speed. Right-click a key for eases.

**Docks**

* Left:
  * **Scene**: the level, lyrics, camera / lane / stage / post, layers (add, hide, drag to
    reorder, right-click menu), modulators, triggers.
  * **Balls**: a searchable list of the difficulty's balls.
  * **History**: the labelled undo stack. Click a step to jump to it.
* Right:
  * **Inspector**: whatever is selected.
    * Balls: kind picker with sprites, landing, a flight path diagram, launch point, curve,
      swing, lob, wall bounce, speed with flight time, and multi-edit with mixed values.
    * Layers: name, kind, space, blend, font, picture, in / out, every prop with key toggle
      and modulator chip.
    * Keys (ease picker with a bezier editor), sections, words, modulators, triggers, markers.
  * **Validate**: errors, warnings and hints, each with Fix, plus Fix all.
  * **Stats**: density graph, ball kinds, sections, all difficulties side by side.

**Menus, palette, shortcuts**

* The menus are File, Edit, Balls, Shape, Chart, Animate, View, Playback and Help. They,
  Ctrl+K (command palette) and F1 (shortcut sheet) all come from one command list.
* Ball transforms:
  * quantize, snap to drum hits, space evenly, spread lanes, reverse, wider / narrower;
  * stretch ×2 / ×0.5, randomize, humanize, thin out, thin the weakest beats, double up;
  * path presets and speeds, mirror, copy to difficulty, generate, reduce from the harder
    chart.

**Playback, saving, lyrics**

* Playback:
  * transport (Space), go to start / end, previous / next bar;
  * loop (L, the selection with Shift+L, the section with Alt+L);
  * speed 100 / 75 / 50 / 25 %, metronome, hit sounds;
  * play-test from the playhead (Enter).
* Undo / redo for every edit (one step per gesture). Autosave every 60 s; a newer autosave is
  offered on open. `studio.json` keeps markers, loop, view and panel sizes.
* Lyrics: paste lyrics or an LRC and TRANSCRIBE. Whisper is bundled, so no network is needed
  (see LEVEL_V2.md).

## Chart format: ball paths and speed

`Note` has optional flight controls. Unset means the game's own seeded choice, and old charts
fly exactly as before. Landing time and spot never change.

| field | meaning | range |
|---|---|---|
| `from` | launch point at the far wall (lane x) | -1 … 1 |
| `curve` | swerve peaking mid-flight | -1.5 … 1.5 |
| `swing` | S-curve, out one way and back the other | -1.5 … 1.5 |
| `bank` | bounce off a side wall: -1 left, 1 right, 0 none | -1, 0, 1 |
| `arc` | lob height | 0 … 1.5 |
| `speed` | flight speed multiplier (faster = appears later) | 0.4 … 3 |

`chart::flights(song_id, diff, notes, approach)` gives every ball's `Flight` (in chart order,
so seeded choices match the game). `chart::flight_pos(note, flight, p)` gives the lane x and
height at progress p. The chart fingerprint counts the controls only when they're set.

## Ball sprites

`assets/balls/<kind>.png` (512 px) are the game's ball bodies. They are drawn in game (tinted
for tap / chain / slide / curve) and in the Studio. `toki --render-balls [dir]` repaints them
from the recipe in `src/gfx/balls.rs`.

## Code map (src/scenes/studio/)

| file | what |
|---|---|
| `mod.rs` | `Studio` state, layout, scene loop, `--shot studio` QA scene |
| `project.rs` | the level as data, labelled undo / redo, save |
| `actions.rs` | core commands, transport, clipboard, selection, autosave, studio.json |
| `balls.rs` | transform commands (Balls / Shape / Chart menus) |
| `commands.rs` | `Command` registry, shortcut matching, fuzzy search |
| `chrome.rs` | menu bar, toolbar + tool options, status bar, splitters, palette, shortcut sheet |
| `kit.rs` | widget kit (overlays, menus, popovers, number fields, colour / ease pickers, toasts, dialog); the vector icons are `src/gfx/icons.rs` (shared with Settings) |
| `viewport.rs` | Game / Top / Side views, picking, handles, gizmos, game preview sync |
| `timeline.rs` | timeline, tools, context menus, graph editor |
| `panels.rs` | docks: outliner, ball list, history, inspector, validate, stats |
| `transforms.rs`, `patterns.rs`, `validate.rs`, `stats.rs` | pure logic, unit tested |
| `lyrics_panel.rs` | Whisper tools |
| `demo.rs` | the scripted demo (recordable) |

Game side: `Game::for_studio`, `studio_seek / play / time / playing`, `studio_set_chart / doc /
show / hud`, `studio_render`, `studio_balls`, `studio_ball`, `studio_project`,
`studio_lane_at`, `studio_court_len` (src/scenes/game.rs; positions in `FRAME` units,
1920 x 1080).

## Tools for levels (command line)

* `toki --design-levels [song-id …]`: writes a designed `level.json` and `show.json` for the
  NCS songs (src/levelgen.rs). It overwrites them, so run it before hand-tuning in the Studio.
* `toki --pack-levels <out dir> [song-id …]`: seals songs as `.toki` packages with the first
  level key, from `TOKI_LEVEL_KEYS` or the one baked into the build. The key is never printed.
* `toki --render-balls [dir]`: the ball sprites.
* `TOKI_REC_STUDIO=1 TOKI_REC_SECONDS=66 toki --record <song> <difficulty> <out>`: records
  the Studio demo (`<out>.video.mp4` + `<out>.wav`).
* QA: `toki --shot studio out.png 40` with the env vars documented on `debug_studio`
  (TOKI_SHOT_SONG, _START, _SEL, _TOOL, _VIEW, _PANEL, _MENU, _PALETTE, _HELP).
