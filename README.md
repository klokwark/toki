# Euphonia

*Formerly Toki. Codename Zarya: everything up to 1.0.*

**A one-paddle rhythm game.** Balls launch from the horizon of a concert stage and land on your paddle exactly on the beat. Catch them, smash them, dodge the spiked ones — every song becomes its own light show.

A game by **Liliya** · [klokwark.com](https://klokwark.com)

---

## Features

- **One paddle, nine ball types:** tap · smash (catch + press <kbd>Space</kbd> on impact) · chain · spike (dodge it) · slide (stay under it) · curve · **prism** (a white crystal that splits on the beat into coloured shards) · **comet** (waits on the horizon, then streaks in — drop downbeats) · **eclipse** (the stage goes dark and white; its corona is the only light until the next build/drop).
- **Sample-accurate timing:** a custom audio engine publishes the exact audible song position; judging is frame-rate independent.
- **Any song, instantly playable:** drop an mp3/ogg/wav/flac into `songs/`. Euphonia detects tempo + beat grid and generates four difficulties. The generator follows the melody's pitch, turns hi-hat runs into chains, held vocals/pads into slides, and places spikes in drops.
- **Song-driven shows:** sections (intro, build-up, drop, breakdown, outro) drive lights, lasers, risers, strobes, confetti, colour shifts and camera moves. Auto-detected, or hand-made in `show.json`.
- **Song Builder:** import audio, edit charts on a scrolling timeline, test-play from any point.
- **Level packages (`.toki`):** a whole level in one encrypted file (made with the Euphonia Editor): playable offline, shareable (drop it on the window or open it with Euphonia), and the music can't be pulled out with an archive tool. Spec and keys: [docs/LEVEL_FORMAT.md](docs/LEVEL_FORMAT.md); server side: [docs/SERVER_LEVEL_PACKAGES.md](docs/SERVER_LEVEL_PACKAGES.md).
- **Background videos:** put `video.mp4` (H.264) in a song folder or pick one in the Song Builder; a default video can be set in Settings → Backdrop. Decoded with OpenH264 on a worker thread, colour-converted on the GPU, locked to the song clock.
- Screen-space juice: shockwave ripples, zoom-blur rushes, impact frames, light pillars, floor waves; FXAA + 4x MSAA UI (tuned for integrated GPUs).
- Tutorial (plus a controller version), latency calibration, high scores, synced lyrics (`.lrc`, user-supplied), Retina-crisp UI.
- **Practice:** the PRACTICE chip in song select plays at 100 / 75 / 50 % speed with no fail; <kbd>L</kbd> (controller: View) marks a loop start, then its end, then clears it. Nothing is saved or uploaded.
- **Timing help:** a hit-error bar under the track (early/late per smash, toggle in Settings → Gameplay), and an offset suggestion from your own runs with a one-press fix.
- **Make it yours:** rebind every gameplay key (Settings → Controls), four hit-sound packs (Settings → Audio), paddle and trail styles unlocked by S-ranks (Settings → Style), REDUCE FLASHING for photosensitive players (Settings → Effects).
- **Loading music:** a loop plays from PLAY through the READY card and is low-passed away when the song starts. Put your own `loading.ogg` / `.mp3` / `.wav` / `.flac` in `<data dir>/music/` to replace it.
- **Result cards:** SAVE CARD on the results screen (<kbd>C</kbd>, controller X) saves a 1600×900 PNG of the run to `Pictures/Euphonia`.

## Controls

| | |
|---|---|
| Move | Mouse, or <kbd>←</kbd> <kbd>→</kbd> / <kbd>A</kbd> <kbd>D</kbd> (hold <kbd>Shift</kbd> to dash) |
| Smash | <kbd>Space</kbd> / <kbd>J</kbd> / <kbd>K</kbd> / <kbd>Z</kbd> / <kbd>X</kbd> / left click — right as the gold ball lands |
| Pause | <kbd>Esc</kbd> / <kbd>P</kbd> |
| Rebind | Settings → Controls (up to five keys per action; <kbd>Esc</kbd> always pauses) |
| Fullscreen | <kbd>Cmd</kbd>+<kbd>F</kbd> / <kbd>F11</kbd> |
| Controller | Left stick = paddle position (1:1) · A = bounce / smash · Menu = pause · View = practice loop. In menus: D-pad / stick move, A confirm, B back, LB/RB tabs, View drawer, X favorite, Y add to playlist, L3 sort, R3 genre. Prompts switch to controller buttons while it's in use. Settings → Controls: stick dead zone and reach, rumble (Windows / Linux; macOS has no gamepad force feedback), the controller tutorial (also offered once when a controller first connects). |

**Song select:** <kbd>Q</kbd>/<kbd>E</kbd> SONGS · PLAYLISTS · PLAYER MAPS · <kbd>O</kbd> sort · <kbd>G</kbd> genre / <kbd>M</kbd> mood filters · <kbd>/</kbd> or <kbd>Ctrl</kbd>+<kbd>F</kbd> (or just type) search · <kbd>F</kbd> favorite · <kbd>P</kbd> add to playlist · <kbd>Tab</kbd> drawer (song board, rankings, friends) · <kbd>↑</kbd><kbd>↓</kbd> song · <kbd>←</kbd><kbd>→</kbd> difficulty · <kbd>Space</kbd>/<kbd>Enter</kbd> play. In the PLAYLISTS grid: <kbd>N</kbd> new, <kbd>R</kbd> rename, <kbd>V</kbd> show on profile, <kbd>Del</kbd> delete; in an own playlist <kbd>Shift</kbd>+<kbd>↑</kbd><kbd>↓</kbd> reorders and <kbd>Del</kbd> removes a song.

## Building

Requires Rust (stable, via [rustup](https://rustup.rs)).

```bash
cargo run --release
```

Level packages need the level key at build time: `TOKI_LEVEL_KEYS=<kid>:<base64> cargo build` (CI takes it from the `TOKI_LEVEL_KEYS` secret). Without it everything works except opening `.toki` files; on the dev machine the game also reads the Euphonia Editor's key file. See [docs/LEVEL_FORMAT.md](docs/LEVEL_FORMAT.md).

- **macOS:** needs Apple's Command Line Tools (`xcode-select --install`, *not* full Xcode). Build a universal `Euphonia.app`:
  ```bash
  scripts/bundle_macos.sh              # Apple Silicon + Intel, no music inside
  scripts/bundle_macos.sh --with-songs # private build with your songs/ folder
  scripts/make_dmg.sh                  # drag-to-install DMG with every song in songs/ bundled
  ```
  The DMG is built locally because song audio is git-ignored (CI release builds ship without music).
- **Linux:** `sudo apt install libasound2-dev libx11-dev libxi-dev libgl1-mesa-dev libxkbcommon-dev libgtk-3-dev libdbus-1-dev`
- **Windows:** builds out of the box with the MSVC toolchain.
  Installer, portable zip, Steam depot and Microsoft Store package: `scripts\windows\package.ps1 -Channel all` ([docs/WINDOWS_DISTRIBUTION.md](docs/WINDOWS_DISTRIBUTION.md), also how to get rid of the SmartScreen warning without paying).

Releases: Actions → release → Run workflow (sets the version, builds `Euphonia.dmg` + `Euphonia.exe` (plus `Euphonia.dmg` / `Euphonia.exe` copies for the old updater), publishes a GitHub Release that tokigame.com serves to the game's self-updater). Test builds: Actions → build → Run workflow. Details: [RELEASING.md](RELEASING.md).

### Online (tokigame.com)

Players log in with their tokigame.com account (they register on the website). Scores upload after each run (queued offline). Song select has playlists (favorites, own, featured, genres, moods; cached for offline), PLAYER MAPS, and a drawer with the song board, player rankings and friends. Friends update live over `GET /api/game/events` (server-sent events). The Song Builder publishes maps with a genre and moods; before an upload the player confirms they may share the music (sent as `rightsConfirmed` in song.json) and sees the credit and source. New maps are reviewed: MY MAPS shows IN REVIEW / PUBLIC / REJECTED / TAKEN DOWN / SUSPENDED with the moderator's note and a counter-notice link, and decisions arrive live (`event: map`). Every score carries a random `runId`, so a retried upload is stored once. Testing against a local server: `TOKI_API_URL=http://localhost:3000` (songs: `TOKI_SONGS_URL`, `TOKI_NO_DOWNLOAD=1` skips the song sync). The session token lives in the macOS Keychain / Windows Credential Manager.

## Songs

Songs live in `songs/` (next to the game, or `~/Library/Application Support/Euphonia/songs` / the platform data dir; an old `Toki` data folder is moved there on the first start). Drop audio files in and they are imported on the next launch, or use **Song Builder → Import audio file**.

Each song is a folder:

```
songs/my-song/
  audio.mp3        the track
  song.json        title, artist, bpm, offset, preview, colours, credit
  easy.json …      charts (normal / hard / expert); "auto": true = generated
  tutorial.json    optional tutorial chart with captions
  show.json        optional hand-made light show (sections + cues)
  cover.png        optional cover art (otherwise one is generated)
  lyrics.lrc       optional synced lyrics you provide
```

### Command line

```bash
toki --import          # import/analyze new songs and generate charts, then exit
toki --regen           # rebuild auto-generated charts only (keeps tempo + scores)
toki --reanalyze       # re-detect tempo/offset; regenerates auto charts only
toki --dump <song-id>  # bar-by-bar rhythm map (add --json for a machine-readable grid)
toki --analyze <file>  # tempo detection report
toki --export-assets assets  # dev: re-render the generated sounds, textures, logo art (assets/README.md)
toki <level.toki>      # add a level someone shared to the library
toki --play <song folder | level.toki> [--diff 0-4] [--at SECONDS]  # straight into a level as a practice run (Euphonia Editor: Play in Euphonia)
```

`tools/pretend_level.py` shows how the hand-made levels for *pretend* are choreographed from the `--dump --json` grid.

## Song Builder shortcuts

Explorer: <kbd>↑</kbd><kbd>↓</kbd> select · <kbd>←</kbd><kbd>→</kbd> difficulty (<kbd>Shift</kbd>+<kbd>←</kbd><kbd>→</kbd> in large icons) · <kbd>Enter</kbd> or double-click edit · <kbd>Backspace</kbd> / <kbd>Alt</kbd>+<kbd>←</kbd> back · <kbd>Alt</kbd>+<kbd>→</kbd> forward · <kbd>Alt</kbd>+<kbd>↑</kbd> up · <kbd>Tab</kbd> places · <kbd>Ctrl</kbd>+<kbd>F</kbd> or just type to search · right-click / <kbd>Shift</kbd>+<kbd>F10</kbd> menu · <kbd>Ctrl</kbd>+<kbd>1</kbd>/<kbd>2</kbd> view · <kbd>Ctrl</kbd>+<kbd>G</kbd> genre · <kbd>Ctrl</kbd>+<kbd>M</kbd> moods · <kbd>F5</kbd> refresh · <kbd>Esc</kbd> main menu.

Click place · drag move · right-click delete · <kbd>1</kbd>–<kbd>9</kbd> note type · <kbd>T</kbd> retype selection · <kbd>H</kbd> mirror · <kbd>←</kbd><kbd>→</kbd> nudge · <kbd>Space</kbd> play · wheel scroll · <kbd>Cmd</kbd>+wheel zoom · <kbd>G</kbd> snap · <kbd>M</kbd> metronome · <kbd>B</kbd> tap tempo · <kbd>Cmd</kbd>+<kbd>Z</kbd>/<kbd>C</kbd>/<kbd>V</kbd>/<kbd>S</kbd> · <kbd>Enter</kbd> test from cursor.

## Credits & licences

- Game design, code, art direction: **Liliya** — klokwark.com
- Music in the dev library: [NoCopyrightSounds](https://ncs.io). **Not included in the repository:** NCS tracks may not be redistributed in a game without a licence from NCS.
- UI icons: [Game Icons](https://opengameart.org/content/game-icons) by Kenney (kenney.nl), CC0 — see `assets/icons/`.
- Fonts: Kanit and Chakra Petch (Cadson Demak), Share Tech Mono (Carrois Apostrophe), SIL Open Font License.
- Sound effects: Euphonia's own synthesized set (recipes in `src/synth.rs`, pre-rendered to `assets/sfx/synth/`), plus CC0 recordings from freesound.org (tennis smash, whooshes) and OpenGameArt.org (the DRUM KIT, WOODBLOCK and CHIME hit-sound packs) — see `assets/sfx/CREDITS.txt`. How the generated assets are made: `assets/README.md`.
- Video decoding: [OpenH264](https://github.com/cisco/openh264) (BSD) via the `openh264` crate; MP4 (incl. fragmented/DASH) demuxing in `src/video.rs`.
- Discord Rich Presence: the [`discord-rich-presence`](https://github.com/vionya/discord-rich-presence) crate (MIT), talking to the local Discord app (`src/presence.rs`).
- Built with Rust, macroquad, cpal, symphonia, rustfft, serde.

## Project layout

```
src/
  main.rs        entry point, frame loop, CLI tools
  app.rs         shared context, menu music, covers, transitions
  audio.rs       cpal mixer: music clock, filters, scheduled sounds, decoding
  analysis.rs    onsets, tempo/beat detection, spectrum, melody pitch
  chart.rs       notes, difficulties, chart generator
  show.rs        song-structure light shows
  song.rs        library, import, previews, lyrics
  synth.rs sfx.rs  sound design
  export.rs      --export-assets: renders the generated sounds, textures and logo art into assets/
  gfx/           render pipeline, stage, drawing, covers
  online/        tokigame.com API, session + token store, scores queue, friends, publishing
  update.rs      self-updater (asks tokigame.com, SHA-256-verified downloads)
  scenes/        boot, login, title, select, game, results, friends, settings, calibrate, credits, editor
website/         coming-soon page (Cloudflare Pages)
```
