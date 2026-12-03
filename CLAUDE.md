# Euphonia (formerly Toki): handoff for Claude Code

Read this first. It replaces the context of the earlier sessions (Nov–Dec 2026), which ran in a
cloud container that is gone. Everything durable is in this repo; what isn't is listed under
*Not in git*.

## The project

- **Euphonia**: a one-paddle rhythm game in Rust (macroquad), formerly called Toki. The
  internal names stay: the `toki` binary/crate, the `.toki` level format, `TOKI_*` env vars,
  the bundle id `com.klokwark.toki`. README.md is the feature tour.
- By **Liliya** (klokwark, studio UnpaidInternGames). Charts are signed "klokwark".
- Website and server: **tokigame.com**. It is built separately: another agent/repo,
  not this one. It serves updates, songs, player maps, leaderboards and accounts. The API is
  in `docs/api/openapi.yaml`, and the website kit is in `docs/WEBSITE_KIT.md`.
- Version: **0.4.6** released (2026-12-03). Codename Zarya up to 1.0, and 1.0 is "Aioli".
  The changelog is `CHANGELOG.md`, and its newest `## x.y.z` section becomes the release notes.

## Platform policy (decided 2026-12-03)

**Windows only.** macOS, Android, iOS and Linux are no longer developed: macOS ran at under
30 FPS on most levels, and every waitlist signup is on Windows. Steam (Dec/Jan) will be
Windows only.
- CI builds Windows only (`.github/workflows/release.yml`, `build.yml`). Don't add other
  platforms back.
- Other platforms' code stays. A compile check now and then is fine; bugs there are low
  priority. Don't spend effort on Mac/phone UI, packaging or platform features.
- Players get the game from the Windows installer (Liliya made it; it installs to
  `C:\UnpaidInternGames\Euphonia`) or the in-game updater. The server no longer offers macOS.
- Data folder: `%APPDATA%\Euphonia\`. **Dev mode** (dev console Ctrl+Shift+D / F12) is
  enabled by an empty file `%APPDATA%\Euphonia\dev-console`, by `TOKI_DEV=1` or by a debug
  build. Dev mode is never available in `-test` builds.

## How Liliya wants to work (follow this)

- **Do exactly what was asked: not more, not less.** Don't add "helpful" extra behaviour
  (example: asked for bot styles, an auto-start for the bot was added and had to be reverted).
  When unsure about scope, do the narrow thing and mention the option in one line.
- When told to do something, do it: no asking for permission again.
- Fast. "HURRY" means: build, push, release; skip extra verification rounds and say what
  wasn't checked.
- Short, plain replies. Keep token use low; no sub-agents unless asked.
- Push to **main** (Liliya works on main). No PRs unless asked.
- No AI model names in commits, code or docs.
- Liliya dislikes AI-generated music. Never use it.
- Liliya is in school, and development happens in a cloud container for now (only a laptop).
  It will move to a local Windows PC later.

## Hard rules (security and rights)

- The game **never talks to GitHub and contains no tokens, keys or secrets** (except the
  masked level keys built in from CI secrets, see below). Never write tokens or passwords to
  logs, crash reports or settings files, and don't store the account password at all.
- **Never commit, log or echo** level keys, the script-signing secrets or webhook URLs.
- **No song audio, cover art or lyrics text in git** (licensing). `.gitignore` covers
  `songs/**` media. Lyrics live only in local `lyrics.words.json` / generated `data.rs` files.
  Unlicensed songs (e.g. Everything Goes On, Porter Robinson) are for private/dev use only:
  don't distribute them.
- The **dev bot is secret**: bot runs carry no marker and upload like normal runs. Never
  mention it in changelogs, release notes or player-facing text.

## Secrets: where they live

| What | Where |
|---|---|
| Level keys (encrypt `.toki` content) | GitHub secret `TOKI_LEVEL_KEYS` (baked into release builds, masked); locally the env var `TOKI_LEVEL_KEYS` or the editor's key file. |
| Script-signing secrets (two, for `toki --sign-script`) | **Not on GitHub.** They were kept in the old container. Liliya must keep a copy; without them no *new* level script can be signed (already-signed scripts keep working). Use: `TOKI_SCRIPT_SECRETS` env var or a file (see `src/script.rs`, `docs/SCRIPTS.md`). |
| Windows code signing | GitHub secrets `AZURE_*` or `WINDOWS_CERT_PFX_BASE64` / `WINDOWS_CERT_PASSWORD` (optional, see RELEASING.md). |
| Server token for this private repo | Only on tokigame.com. |

## Repo map

- `src/`: the game.
  - `main.rs`: CLI flags and the screenshot/record harness.
  - `app.rs`: `Ctx`, `.toki` drop/open import.
  - `song.rs`: library, roots, downloads, player maps.
  - `level.rs`: `.toki` keys, import, `levels/` folders.
  - `script.rs`: WASM level scripts (wasmi), signature check.
  - `chart.rs`: charts and the auto generator.
  - `dev.rs`: dev console (bot styles).
  - `update.rs`: self-updater.
  - `online/`: API client, scores queue, publish, playlists, SSE.
  - `testbuild.rs`: `-test` builds.
- `src/scenes/`: one file or folder per screen.
  - `game.rs`: gameplay and judging (the big one).
  - `select/`: song select, drawer, player maps.
  - `results.rs`: results and score upload gate.
  - `title.rs`, `home.rs`, `shell.rs`: menus.
  - `settings/`.
  - `studio/`: the in-game level editor, see `docs/STUDIO.md`.
  - `editor/`: Song Builder.
  - Hand-made worlds: `splitscreen.rs`/`splitgl.rs`, `definite.rs`/`defgl.rs`, `gothic.rs`,
    `datalevel.rs`.
- `crates/toki-level/`: the `.toki` format (header, encryption, `pack_folder`, chart
  `Attributes`). Spec: `docs/LEVEL_FORMAT.md`; server side: `docs/SERVER_LEVEL_PACKAGES.md`.
- `level-scripts/`: Rust→WASM level scripts.
  - `toki-script/`: the API wrapper crate.
  - `example/`.
  - `everything-goes-on/`.
  - API docs: `docs/SCRIPTS.md`.
- `songs/`: official songs (charts, `show.json`, `song.json` in git; media downloaded by the
  game from the server, manifest via `tools/make_manifest.py`).
- `levels-src/`: sources of levels shipped only as `.toki` (no media, see below).
- `tools/`: Python generators (per-song chart/level scripts, manifest, API seed, sprites).
- `assets/lang/{core,menus,editor}/<lang>.json`: 8 languages (en de ru fr es pl tr ja). Every
  user-facing string goes through `t!()` and must exist in all 8.
- `docs/`:
  - `PLAN-0.5.md` (next features, not started);
  - `MULTIPLAYER.md`, `EVENTS.md`, `MCP.md`, `LEVEL_V2.md`;
  - `api/` (OpenAPI, mock JSON, SQL schema).

## Build, test, run

```bash
cargo build --release                 # binary: target/release/toki
cargo test --release --workspace      # ~250 tests, all should pass
```

On Linux, headless screenshots use the QA harness:

```bash
TOKI_WINDOW=1600x900 xvfb-run -a -s "-screen 0 1600x900x24" target/release/toki --shot select out.png 240
```

- Scenes: `title select players playmenu settings game results studio …` (see
  `initial_scene` in `main.rs`).
- For `game`: `TOKI_SHOT_SONG=<id> TOKI_SHOT_DIFF=0-4 TOKI_SHOT_START=<s> TOKI_SHOT_AT=t1,t2`.
- Use separate `XDG_DATA_HOME`/`XDG_CONFIG_HOME` folders for clean-profile tests.
- `toki --play <folder|file.toki> [--diff 0-4] [--at s]` plays a level directly (practice,
  nothing saved). `toki --record …` renders video.

Other CLI tools:
- `toki --pack-levels <out dir> <song ids…>` packs `.toki` files from song folders. Run it
  from the folder that contains `songs/`; it uses the first key of `TOKI_LEVEL_KEYS`.
- `toki --sign-script <level folder>` signs `script.wasm` → `script.sig`.
- `toki --dump <song-id> --json` dumps the beat grid/analysis.

## Releasing

Actions → **release** → Run workflow with the version (e.g. `0.4.7`), or from the CLI:

```bash
gh api -X POST repos/klokwark/toki/actions/workflows/release.yml/dispatches -f ref=main -f "inputs[version]=0.4.7"
```

- The workflow sets `Cargo.toml` to that version, builds Windows, and publishes the GitHub
  release `Euphonia vX.Y.Z` with `Euphonia.exe`.
- Notes come from the `CHANGELOG.md` section. Bump `Cargo.toml` and write that section
  before you dispatch.
- tokigame.com picks releases up and serves them to the updater.
- `-test.N` versions are tester builds. `release-all.yml` ships a release and its test build
  together.
- Details: `RELEASING.md`.
- Builds take ~10 min. The `dist` profile is now thin LTO / 16 codegen units for speed.

## Levels, packages, scripts

- **Where `.toki` files live:**
  - `<data>/levels/`: official levels (downloaded from the official catalog).
  - `<data>/levels/imported/`: levels the player opened or dropped, listed under
    **PLAYER MAPS** (unless the official catalog lists the id), scores local only.
  - `<data>/player-songs/`: player maps downloaded from tokigame.com, filed under their online
    id (not the package's header id).
- **Header:** the package header holds title/artist/bpm/difficulties and, since 0.4.6,
  per-difficulty `attributes` (notes, notesPerSecond, peakNotesPerSecond, density, burst, tech,
  stamina, kinds), with the same formulas as the website's song page.
- **Scripts:** level scripts (`script.wasm` + `script.sig`) run only when signed by both team
  keys.
  - The signature is bound to the **package's header id** (fixed in 0.4.6; before, downloaded
    player maps silently ran without their script: "plain look").
  - Exports: `init update draw_back draw_lane draw_over draw_front draw_ball`.
  - 0.4.5+ imports: `text_rot measure quad_grad` and `draw_over`.
  - An older game fails to link → the level plays without the script.
- **ULTRA:** has its own leaderboard since 0.4.6 (uploads, boards in select/drawer).

## Dev console (dev mode only)

- `bot [on|off]`: the human-like bot (~97 %) plays songs you start from song select. You still
  press SPACE to start.
- `bot human | perfect | fc | sloppy | acc <40-100> | mix <P G D M>`: a style draws each
  ball's judgement from the shares (the paddle and smash timing follow it). Runs are saved and
  uploaded with no marker.
- `unlock [on|off]`: all paddle/trail styles for the session.
- `status`, `clear`.

## Everything Goes On (Porter Robinson & League of Legends): state

A custom level with a hand-placed Star Guardian world and styled lyrics (a WASM script).
Published as a player map on tokigame.com by klokwark (genre Dance; moods Hopeful,
Sentimental, Romantic, Dreamy, Euphoric, Happy, Sad, Peaceful).

**In git:**
- `levels-src/everything-goes-on/`: 5 charts, `show.json`, `level.json`, `song.json`,
  `stems_grid.json` (Demucs stem analysis per 16th).
- `level-scripts/everything-goes-on/src/`:
  - `lib.rs`: balls/lane/update;
  - `world.rs`: sky looks, sun/moon, lighthouse, cottage, storm, sigil, lanterns…;
  - `lyrics.rs`: a different style per lyric line;
  - `kit.rs`: maths, colours, shapes.
- Tools:
  - `tools/everything_goes_on_level.py`: the charts;
  - `tools/everything_goes_on_look.py`: `show.json`, bloom per section;
  - `tools/everything_goes_on_script_data.py`: generates the gitignored `data.rs` (lyrics +
    motif) from `words.json` + `stems_grid.json`.

**Not in git** (licensing): `audio.mp3`, `cover.png` (official art), `lyrics.words.json` /
`words.json`, `data.rs`, and the built `script.wasm`/`script.sig` (they contain the lyrics).

**To rebuild the `.toki`:**
1. Put the audio, the cover and the words file back into a song folder.
2. Generate `data.rs`.
3. Build the script crate for `wasm32-unknown-unknown`.
4. Copy `script.wasm` into the song folder and `toki --sign-script` it.
5. `toki --pack-levels`.

Timing reference: BPM 157, offset 0.4478, bar 1.52866 s; the overcast eclipse runs
77.26–87.58 s.

## Open work

- Fresh 0.4.6 changes, not yet seen running in the game:
  - the dev bot styles;
  - the header attributes;
  - the script id fix for downloaded player maps.
- Re-pack and re-upload Everything Goes On so its header has the attributes. Check that its
  script now runs as a downloaded player map.
- `docs/PLAN-0.5.md`: progression features for 0.5.0 (some need server changes, listed
  there).
- Long-running and unfinished:
  - better in-game sound effects;
  - the UI overhaul (lazer-inspired menus/shell);
  - the Play flow restyle;
  - restyling the remaining screens (quit dialog, toasts, banner, results, pause, friends,
    login, calibrate, boot, loading, reports).
- Optional cleanup: the macOS-only scripts (`bundle_macos.sh`, `sign_macos.sh`,
  `make_dmg.sh`) and the hidden `Toki.app` rename bridge are dead code now.
