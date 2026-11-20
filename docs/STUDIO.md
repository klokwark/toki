# Toki Studio v2: the spec

The in-game level editor, built to the standard of a professional tool (think Unity's editor and
After Effects, in Toki's own look). Everything a level is (balls of every difficulty, each ball's
flight path and speed, sections, lyrics, the data-driven show) is edited here, live, in the real
game renderer. This document is the contract the parts are built against: file ownership, shared
APIs, behaviour and the visual standard.

## Quality bar (read first)

* **Looks like a shipped pro tool.** Dense but calm layout, 1 px hairlines, consistent 4 / 8 px
  spacing, crisp vector icons (never text-as-icon, never Unicode glyphs the fonts may lack:
  ChakraPetch / Kanit / ShareTechMono have no ●, ▲, ◆, →, ~ …), hover and pressed states on
  everything, tooltips with the shortcut on every icon, focus rings, smooth (damped) animations
  for hovers, panels and popovers. Typography: UiBold 12-13 px tracking 0.18 for headers, Ui /
  UiSemi 14 for labels, Mono 14 for numbers.
* **Balls look like the game's balls**, everywhere: the toolbar's kind picker, the timeline, the
  inspector, the outliner. They are real files: `assets/balls/<kind>.png`, exported from the
  game's own ball drawing (see Game side), and loaded by the game too.
* **Nothing is a dead end.** Every control does something; every action is undoable; every action
  is reachable from the menu bar, the command palette and (where sensible) a shortcut and a
  context menu.
* **No placeholder or AI-generated art or sound.** Icons are drawn as vector shapes in code.
* Zero compiler warnings. No `cargo fmt`. Desktop only (the Studio is not on phones).

## Ball paths and speed (chart format)

`Note` (src/chart.rs) gains optional per-ball flight controls. All default to `None` = the game's
current behaviour (seeded per song), are skipped in JSON when `None`, and old charts load
unchanged. `Note` stays `Copy`.

| field | meaning | range |
|---|---|---|
| `from` | launch point at the far wall (lane x) | -1 … 1 |
| `curve` | sideways swerve peaking mid-flight (lane units) | -1.5 … 1.5 |
| `swing` | S-curve: out one way, back the other (lane units) | -1.5 … 1.5 |
| `bank` | bounce off a side wall: -1 left, 1 right, 0 none | -1, 0, 1 |
| `arc` | lob height (world units) | 0 … 1.5 |
| `speed` | flight speed multiplier (2 = twice as fast, appears later) | 0.4 … 3 |

The landing (`t`, `x`) never changes with these, so judging, scoring and the bot stay exact.

## Game side (owner: game agent)

* `chart.rs`: the fields above; `Note::flight_time(approach)`; helpers used by the editor.
* `game.rs`: `build_notes` honours `from` / `curve` / `bank`; `incoming` adds `swing` and `arc`;
  every place that uses `self.approach` for a single ball uses that ball's own flight time
  (`approach / speed`): `pos_at`, `spawn_t`, prism splits (group: the first ball's speed), eclipse
  spawn, out-flight. Comets keep their streak. `NoteRt` keeps `src: usize`, the ball's index in
  the chart it was built from.
* Studio picking API on `Game` (screen positions are in the preview frame's virtual units, the
  same space the Studio draws its overlay in):
  * `studio_balls(&self) -> Vec<BallMark>`: every ball in flight or landing within the view right
    now: `{ src, kind, pos: Vec2, r: f32, land: Vec2, path: Vec<Vec2> (24 samples of its whole
    flight, far wall to paddle), far: Vec2 (launch point) }`.
  * `studio_project(&self, world: Vec3) -> Option<(Vec2, f32)>`, `studio_lane_at(&self, screen:
    Vec2, z: f32) -> Option<f32>` (lane x under a screen point at depth z; z = 0 paddle line,
    `LEN` far wall) for dragging handles on the lane.
  * `studio_render(&mut self, ctx, rt: &RenderTarget, size: (u32, u32))` (or whatever the
    runtime work already provides) draws the full game frame (world, balls, paddle, show, no
    HUD unless asked) into an offscreen target the Studio shows in its viewport.
* **Ball sprites**: the game's ball look (body, rim light, the kind's markings; not the motion
  trail) moves into one function `crate::gfx::balls::draw_ball(...)`. `toki --render-balls`
  renders every kind at 512 px with transparent background to `assets/balls/<kind>.png`
  (tintable kinds rendered neutral/white, tinted by the theme at draw time; fixed-colour kinds
  in their colours). `Gfx` embeds them (`include_bytes!`, like `tex_grades`) as `tex_balls`, and
  the game draws its balls from them (billboards scaled by depth, tinted, plus the procedural
  glow / trail on top). In-game look must be at least as good as before: compare screenshots.
  `draw::ball_icon(g, kind, center, size, tint)` draws the sprite for UI.

## Studio architecture (src/scenes/studio/)

| file | owner | what |
|---|---|---|
| `mod.rs` | integrator | `Studio` struct (one sub-state per part), scene loop, layout, wiring |
| `project.rs` | integrator | the level as data, undo / redo, save |
| `kit.rs`, `icons.rs` | kit agent | the Studio's widget kit and vector icon set |
| `transforms.rs`, `patterns.rs`, `validate.rs`, `stats.rs` | logic agent | pure functions + tests |
| `viewport.rs` | viewport agent | the game preview, view modes, overlays, ball / path / speed / layer handles |
| `timeline.rs`, `graph.rs` | timeline agent | the sequencer, overview, markers, loop, graph editor |
| `menubar.rs`, `toolbar.rs`, `outliner.rs`, `inspector.rs`, `panels.rs` | panels agent | menus, tool options, outliner, inspectors, validate / stats / history panels |
| `commands.rs`, `services.rs`, `lyrics_panel.rs` | services agent | command registry, palette, help, keymap, autosave, studio.json, toasts, lyrics tools |

Agents edit only their files. Cross-file needs go through the contracts below; if a contract is
missing something, add a small, additive function in your own file and note it in your report.

### Commands (commands.rs)

Every user action is a `Command { id: &'static str, label: &'static str, menu: Menu, keys:
&'static str (e.g. "Ctrl+Shift+D"), run: fn(&mut Studio, &mut Ctx), enabled: fn(&Studio) -> bool
}`. Each part exposes `pub(super) fn commands() -> Vec<Command>`; `commands::all()` gathers them.
The menu bar, the command palette (Ctrl+K), the shortcut overlay (F1) and key handling all read
this one list. Shortcuts are matched centrally (not while a text field has focus).

### Tools (toolbar.rs owns the UI, viewport / timeline implement behaviour)

`Tool`: Select (V), Draw (D, with the ball kind), Path (P), Speed (S), Erase (E), Knife (K, split
slides), Pattern brush (B), Stretch (T, time-stretch the selection), Hand (H, pan). The toolbar's
right side shows the active tool's options (kind picker with ball sprites, path presets, speed
value, pattern type and density, snap). Both the viewport and the timeline respect the tool.

### Selection

`Sel` (mod.rs) stays the single selection: balls (indices into the current difficulty, sorted),
a target, a key, a section, a word, a modulator, a trigger, a marker. Ball indices are fixed up
after every sort (see `Studio::sort_notes`).

### Undo

`Project::checkpoint()` before every change; one checkpoint per gesture (press → release). The
History panel lists the undo stack with labels: `checkpoint_named(label)`.

## Viewport (viewport.rs)

* The real game at the playhead (`Game::for_studio`), rendered offscreen into the viewport rect,
  kept in sync: chart / doc / show pushed on every edit (debounced to once per frame), seek on
  scrub, play / pause with the transport.
* View modes (tabs on the viewport): **Game** (the player's camera), **Top** (orthographic lane
  from above: time runs up the screen, x across, every ball's path drawn as a curve: the best
  view for editing paths), **Side** (z vs height: arcs and speeds). Top / Side are drawn by the
  Studio from the same flight math (`Game` helpers or a shared pure function in chart.rs).
* Overlays (toggles): ball paths, landing markers, safe area, lane grid, layer bounds, HUD.
* Editing in the viewport (Game and Top views): click a ball to select (shift adds), drag it to
  change its landing x (time stays), Path tool shows handles: launch point on the far wall, curve
  handle at mid-flight, swing handle at quarter flight, bank toggle on the wall, arc handle (Side
  view); Speed tool: drag up / down on a ball, readout of flight time in beats and seconds. Draw
  tool: click on the lane at the paddle line places a ball at the playhead (snapped).
* Layer gizmos for screen / backdrop layers: select by clicking, drag to move (x / y), corner
  handles to scale (sx / sy), a rotation handle (rot); with keys on the prop it keys at the
  playhead (auto-key like After Effects).
* Viewport toolbar: view mode, overlays, zoom to fit, preview quality (half / full res).

## Timeline (timeline.rs, graph.rs)

* Overview strip on top: the whole song (sections coloured, ball density, markers, loop region,
  the visible window as a draggable box).
* Ruler (bars.beats and time; click / drag scrubs; drag in the lower half sets the loop region),
  markers (M adds at the playhead; named, coloured, draggable; double-click renames).
* Tracks with headers (collapse, solo / mute / lock where it makes sense): Song (waveform or
  spectrum), Onsets (kick / snare / onset ticks from the analysis; snap target), Sections, Balls
  (the current difficulty; optional ghost of another difficulty), Lyrics, then the animation
  tracks grouped by target with expand arrows.
* Balls: sprites at their time and lane position, slides as ribbons, path / speed badges, prism
  groups bracketed. Select / box-select / drag (time and lane, Alt = time only, Shift = lane
  only), Ctrl-drag duplicates, edges of a selection stretch it (Stretch tool), Pattern brush
  drags fill a time span with the chosen pattern at the snap.
* Keys: diamonds with the ease shape between; select / box-select / drag / copy / paste;
  right-click menu (ease presets, delete, go to). **Graph editor** (toggle per track or
  G): value curves with bezier ease handles, fit view, multi-key editing.
* Snap: grid (1/1 … 1/16, triplets), onsets, beats, markers, other balls; toggle with the magnet.
* Zoom: Ctrl+wheel around the pointer, zoom slider, fit song (\), fit selection (F); follow
  playhead while playing; playback rate (0.25 … 1×), loop playback, metronome, hit sounds.

## Panels

* Menu bar: File (save, export .toki, play-test, revert, open folder), Edit (undo, redo, cut,
  copy, paste, duplicate, delete, select all / none / invert, preferences), Balls (kind, path
  presets, speed, transforms, patterns, copy to difficulty, generate, reduce), Animate (key,
  ease, layer add, modulators, triggers), View (panels, overlays, zoom), Playback (play, loop,
  rate, metronome, hit sounds), Help (shortcuts, docs).
* Outliner (tabs): Scene (level, lyrics, camera / lane / stage / post, layers with visibility /
  lock / reorder by drag, modulators, triggers), Balls (searchable, filterable list: kind,
  section, issues), History (undo stack, click to jump).
* Inspector: context for the selection. Ball(s): kind (sprite picker), time, lane, path preset
  buttons + a mini path diagram with draggable handles, every path field, speed with flight time,
  multi-selection editing (mixed values shown as "—" and set for all). Layer: name, kind, space,
  blend, font picker (datalevel FONTS), image picker, in / out, every prop with key toggle, ease,
  modulators. Key, section, word, modulator, trigger: as today, in the new kit.
* Validate panel: issues from validate.rs (severity, time, message; click jumps there; Fix
  button where a fix exists; Fix all). Stats panel: counts per kind, NPS graph, peak NPS,
  section density, rated level, per-difficulty comparison.
* Status bar: tool hint, pointer time, selection summary, issues count, autosave state.

## Services

* Command palette (Ctrl+K): fuzzy search over commands, shows shortcuts, enter runs.
* Shortcut overlay (F1 / ?): every command by menu.
* Autosave every 60 s and on leaving to `<data dir>/studio-autosave/<song id>.json` (the
  project's `Level`); on open, if the autosave is newer than the files, offer Restore / Discard.
* `studio.json` next to the song (editor-only; packages skip it): markers, loop region, view
  state, panel sizes, last tool. Loaded on open, saved with the level.
* Toasts (bottom right, stacked, auto-dismiss) replace the single status message.
* Lyrics tools (Whisper) as in v1, in the new kit.

## Logic (pure, unit tested)

* transforms.rs: mirror, reverse (in span), scale lanes, stretch time (anchor), quantize (grid),
  snap to onsets, distribute in time / in lane, randomize lanes (seeded, minimum spacing),
  humanize, path presets (straight, arc left / right, S-curve, bank left / right, lob, fast,
  slow), set speed, convert kind, thin (every Nth / weakest onsets), densify, copy to difficulty,
  reduce to an easier difficulty (keep strong beats, cap lateral speed).
* patterns.rs: stream, stairs (up / down), zigzag, triangle, jumps (alternating sides), burst,
  spiral, random walk; parameters: span, step (from snap), width, start lane, kind.
* validate.rs: overlaps (same time), unreachable moves (lateral speed over the difficulty's
  limit), spikes on a catch path, slides crossing balls, balls past the song end or in the first
  second, density spikes (NPS over the difficulty's cap), broken prism groups, flips over balls,
  paths leaving the lane, speed extremes, empty difficulty, image layers with missing files,
  triggers pointing at missing layers, unused modulators, keys outside the song. Each issue:
  severity, time, message, optional fix.
* stats.rs: counts, NPS series, peaks, spacing, section density, level (chart::rate_notes).
