# assets

Everything in this folder is embedded into the game binary at build time (`include_bytes!`),
so `Toki.exe` and `Toki.app` need no files next to them and the bundle scripts copy nothing extra.

| Folder | What | Made by |
|---|---|---|
| `fonts/` | typefaces, incl. the Cyrillic and Japanese fallbacks (licences next to them, sources in `fonts/README.md`) | third-party, SIL OFL |
| `icon/` | app, window and dock icon | `tools/brand_assets.py appicon` |
| `sfx/*.mp3` | recorded sound effects | freesound.org, CC0 (`sfx/CREDITS.txt`) |
| `sfx/packs/*/*.ogg` | hit-sound packs (excerpts of recordings) | OpenGameArt.org, CC0 (`sfx/CREDITS.txt`) |
| `sfx/synth/*.wav` | Toki's synthesized sound effects | `toki --export-assets` from `src/synth.rs` |
| `prompts/*.png` | controller buttons (Xbox, Switch, Steam Deck) and keyboard keys for key hints | Kenney's Input Prompts 1.5A, CC0 (`tools/input_prompts.py` picks them) |
| `cursor/pointer.png` | the mouse pointer (`pointer_scifi_b`, 64 px) | Kenney's Cursor Pack, CC0 |
| `grades/*.png` | grade letters SS to F | `tools/grade_sprites.py` |
| `textures/*.png` | glow sprite, lit sphere and its highlight | `toki --export-assets` from `src/gfx/mod.rs` |
| `logo/*.png` | logo art | `toki --export-assets` from `src/logo.rs` |
| `balls/*.png` | the balls: every kind's body (shading, rim light, markings), 512 px | `toki --render-balls` from `src/gfx/balls.rs` |

## Generated files

The files in `sfx/synth/`, `textures/` and `logo/` used to be computed in code every time the
game started. The generators are still in the code, reachable only through the export command:

```bash
cargo run --release -- --export-assets assets   # re-render (needs a display; on Linux: xvfb-run -a)
cargo build --release                           # embed the new files
```

The command checks every file it writes: each WAV decodes to exactly the samples its recipe
makes, each texture PNG to exactly the generated pixels, and the logo images are drawn the way
the game draws them and compared with the vector logo at the sizes the game uses (title, boot,
credits, transitions). It says which files changed. `cargo test` also fails if an embedded file
no longer matches its recipe.

- **`sfx/synth/`**: 48 kHz, stereo, 32-bit float WAV, sample-for-sample what `src/synth.rs`
  makes (the game used to synthesize them at the sound card's rate; now the mixer resamples the
  48 kHz files when the device runs at another rate). `hit`, `hit-soft` (paddle hits), `smash`
  (the CC0 `tennis-smash.mp3` trimmed and layered with a synthesized sub thump), `smash-zap`,
  `overdrive`, `fail`, `clear`, `grade`, `wall`, `remove` (Song Builder delete tick), `metro`
  and `metro-accent` (Song Builder metronome).
- **`textures/`**: `glow.png` (96 px, white with a soft alpha falloff, tinted when drawn),
  `sphere.png` (128 px, grey lit ball, tinted with the ball's colour) and `sphere-spec.png`
  (its specular highlight).
- **`logo/`**: `wordmark.png` is the TOKI lettering, ball-O ring and paddle with their drop
  shadows at 2 px per logo unit, without the ball: `ball.png` is drawn on top because it pulses
  on the beat. `mark.png` is the compact mark (ring, dot, paddle) for small spots. The glow
  (in the song's accent colour) and the spinning sparkle are drawn live. The images are rendered
  with 4x MSAA at twice the size and box-filtered down, colours are bled into the transparent
  border so mipmaps don't darken the edges, and every side is a multiple of 16 px. The layout is
  fixed (`Sheet` in `src/logo.rs`): the art can be repainted at the same size and positions.
  Re-rendering on another GPU can change edge pixels slightly.

## Ball sprites

`balls/` holds one 512 x 512 PNG per ball kind: `tap`, `smash`, `chain`, `spike`, `slide`,
`curve`, `prism`, `comet`, `eclipse`. They are painted on the CPU by the recipe in
`src/gfx/balls.rs` (`paint`): signed-distance shapes, anti-aliased, straight alpha, colours bled
into the transparent border so mipmaps keep clean edges. The game embeds them (`Gfx::tex_balls`)
and draws every ball body from them (`gfx::balls::draw_ball`, billboards scaled by depth); trails,
glows, the comet's flare, the eclipse's corona and the prism's split are drawn live on top. UI
draws them with `draw::ball_icon`.

- **Neutral, tinted in game:** `tap`, `chain`, `slide`, `curve` are grey. They are drawn through a
  tint shader: grey 0 is black, 0.5 the ball's colour, 1 white, so highlights stay white whatever
  the theme colour. `chain` is painted smaller in its square (a droplet).
- **In their own colours:** `smash` (hot pink, its spikes turn in game; the body is the tap sprite
  in pink so its highlight stays put), `spike`, `prism` (glass: light, added to what is under it),
  `comet` (white-hot core, its star turns with the live flare; added), `eclipse` (black disc,
  corona, flares).
- Each sprite's square is a fixed number of ball radii wide (`balls::extent`): the markings reach
  past the body.

```bash
cargo run --release -- --render-balls        # re-paint assets/balls (no window needed)
cargo build --release                        # embed the new files
```

`cargo test` fails if an embedded sprite no longer matches its recipe.

## Hit-sound packs

`sfx/packs/<pack>/` holds the recordings of the selectable hit-sound packs (`HIT_PACKS` in
`src/sfx.rs`; the setting is `hit_pack` in settings.json). The default pack, TOKI, is
`sfx/synth/hit.wav`, `hit-soft.wav`, `smash.wav` and `smash-zap.wav`. The others are DRUM KIT
(`drums/`), WOODBLOCK (`wood/`) and CHIME (`chime/`). They replace HIT (every catch), HIT-SOFT
(chain balls) and SMASH. A pack that leaves a sound out (all of them leave out SMASH-ZAP) keeps
Toki's sound for it.

- The files are short excerpts of CC0 recordings: mono Ogg Vorbis, cut at the onset, faded and
  peak-normalised. `sfx/CREDITS.txt` names the source of each, with the exact cut.
- `PACKS` in `src/sfx.rs` says how each sound is made from them: which excerpts are layered and
  at what gain, how long it may ring, how many dB its peaks are limited (`synth::limit`), and its
  final peak. Switching packs (`SfxBank::set_hit_pack`) renders the sounds at the sound card's
  rate in a few milliseconds, with no restart.
- `cargo test` checks that every pack decodes, has HIT, HIT-SOFT and SMASH, starts on the beat,
  stays short and peaks where it should, and that each sound plays within 1.5 dB of Toki's own
  sound in that slot (K-weighted loudness of the loudest 100 ms). `TOKI_SFX_OUT=<dir> cargo test
  sfx::` also writes every pack sound and each pack's preview phrase as WAV files to listen to.

## Not in this folder

Song covers depend on the song. A song without `cover.png` gets a generated cover
(`src/gfx/cover.rs`); the first time, the game saves it in the song's folder as
`.generated-cover-<hash>.png` (only in the player's data folder, never inside the app) and loads
that file afterwards. Renaming or re-analysing the song makes a new one.
