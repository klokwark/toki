# Level packages (`.toki`)

A level package is one file that holds a whole level: the song, every chart, the show, lyrics,
cover art and the menu loop. Everything inside is encrypted, so the file can be downloaded,
shared on Discord or passed around on a USB stick without the music being pulled out of it with
WinRAR, 7-Zip, a hex editor or `strings`. Any copy of the game from Toki 0.3.7 on (Euphonia now) opens it offline.

Made by the Euphonia Editor (`klokwark/toki-editor`, *Build → Export level package*) or on the
command line:

```bash
cargo run -p toki-level --example toki-pack -- pack songs/<song-id> <song-id>.toki
cargo run -p toki-level --example toki-pack -- info <song-id>.toki
```

Code: `crates/toki-level` (format), `src/level.rs` (the game side), `build.rs` (key embedding).

## What it does and doesn't protect against

**Stops:** unzipping, opening in an archive tool, carving MP3/OGG/PNG frames out of the file,
renaming it, editing a chart inside it (every entry is authenticated: a changed byte makes the
level refuse to load).

**Can't stop:** someone who reverse-engineers the game binary to dig out the level key, or who
records the sound card while the level plays. That is true of every scheme that has to work
offline: whatever the game needs to open the file, the game has to carry. The key is kept out
of the repository and masked inside the binary, so it takes real effort, not a tool.

## Players

* **Downloaded levels** arrive with the song sync (`<data>/levels/<id>.toki`).
* **Shared levels:** double-click a `.toki` file (the macOS app declares the file type in its
  Info.plist; on Windows the game registers it for the current user at start), drop it onto the
  game window, open it with Euphonia (`toki path/to/level.toki`), or put it in a songs folder. It's
  copied to `<data>/levels/` and shows up in song select.
* A package the game can't play still goes into the library, greyed out with the reason
  (`level::Lock`): *update Euphonia* (a newer format, or a key id the game doesn't carry), *invalid
  signature* (it names one of our key ids but doesn't open with it: forged, or sealed by someone
  else), or *damaged*. It never replaces a copy of the same level that plays.

What the game never does with a package: write the decrypted audio anywhere. Recording mode
(`--record`) refuses packages, the Song Builder can't open, edit, retag or publish them, and the
background-video and re-analysis tools skip them. Decrypted data only lives in memory.

## Player songs

Since 0.4.1 the Song Builder publishes a song as one package: PUBLISH seals the song folder with
the level key the game ships (`online/publish.rs::pack`: every file the game reads, ULTRA and the
menu loop included; the header's `info` filled from song.json) and uploads it as the only file
part of `POST /api/game/songs` (`PUT .../<id>` for a new version), next to a public `song.json`
(genre, moods, credit, source, rightsConfirmed) and the cover for the website. The server only
reads the header. A build without a level key uploads the plain folder as before.

Downloads: a song whose `download.package` (and manifest entry's `package`) is set comes down as
that one file (`<level id>.<first 8 hex of package>.toki` on the server, `<player songs>/<song
id>.toki` here) and opens like an official level, filed under the song's online id for scores.
Selecting one in song select fetches the package as its preview (its audio is inside), so PLAY
just copies it over. `package: null` keeps the plain-folder download. At start, a local package
whose build differs from the manifest's is replaced; a plain folder whose song is now a package
is swapped for it.

## Keys

There is one secret: the **level key** (32 random bytes plus a key id, written
`<kid>:<base64>`). The editor seals packages with it; the game carries it to open them.

1. **Create it once**, in the editor (*Settings → Level key → Generate*) or with
   `cargo run -p toki-level --example toki-pack -- keygen k1`.
2. **GitHub:** add a repository secret `TOKI_LEVEL_KEYS` (Settings → Secrets and variables →
   Actions) with that text. `build.yml` and `release.yml` pass it to the build; `build.rs` bakes
   it into the binary (masked, never printed). A build without it works but can't open packages
   (and the song sync then skips them and downloads the plain songs instead).
3. **Your machine:** the editor keeps it in `<config dir>/Toki Editor/level-keys.txt`
   (macOS `~/Library/Application Support/Toki Editor/`, Windows `%APPDATA%\Toki Editor\`).
   Local game builds on the dev machine (debug builds, `TOKI_DEV=1` or the `dev-console` file)
   read that file too, so freshly exported packages open without rebuilding. Or build with
   `TOKI_LEVEL_KEYS=... cargo build`.

Never commit the key, paste it into a chat or put it in a log. If it leaks, make a new key with a
new id (`k2`), set `TOKI_LEVEL_KEYS=k2:...,k1:...` (old packages keep opening), re-export the
levels with `k2` and ship an update.

## File layout (format 1)

All integers are little-endian.

| offset | size | field |
|---|---|---|
| 0 | 8 | magic `TOKILVL` 0x1A |
| 8 | 2 | format version, `1` |
| 10 | 2 | flags, `0` |
| 12 | 4 | header length *H* |
| 16 | *H* | header, UTF-8 JSON |
| 16 + *H* | … | entry data: each entry's ciphertext (with its 16-byte tag), back to back |

Header:

```json
{
  "format": 1,
  "id": "south-arcade-splitscreen",
  "package": "73ea432464aaff1a460a33222b671947",
  "created": 1794950000,
  "generator": "Euphonia Editor 0.1.0",
  "info": { "title": "SplitScreen", "artist": "South Arcade", "duration": 192.5, "bpm": 126.25, "hue": 0.6,
            "difficulties": ["easy", "normal", "hard", "expert", "ultra"] },
  "key": { "alg": "xchacha20poly1305", "kid": "k1", "nonce": "<base64, 24 bytes>", "wrapped": "<base64, 48 bytes>" },
  "entries": [
    { "name": "audio.mp3", "offset": 0, "size": 7773938, "plain": 7773922, "codec": "none", "nonce": "<base64, 24 bytes>" },
    { "name": "song.json", "offset": 7773938, "size": 420, "plain": 632, "codec": "deflate", "nonce": "…" }
  ]
}
```

* `id`: the song id scores are filed under (`a-z 0-9 - _ .`, max 100). `package`: random per
  export, so a re-export is a different build of the same level. `info` is public (song select
  shows it before decrypting).
* **Content key:** 32 random bytes per package. `key.wrapped` = XChaCha20-Poly1305(level key,
  `key.nonce`, content key, AAD = `"toki-level-key/1\0" + package`).
* **Entries:** XChaCha20-Poly1305(content key, entry nonce, data, AAD =
  `"toki-level/1\0" + package + "\0" + name`). With `codec: "deflate"` the data was raw-DEFLATE
  compressed before encryption (charts, lyrics, show); media is stored as is. `offset` counts
  from the end of the header; `plain` is the length after decryption and inflation.
* Readers check everything before allocating: header ≤ 4 MiB, ≤ 512 entries, entry ≤ 1 GiB,
  names are plain file names, entries lie inside the file.

What goes in (`toki_level::packable`): `song.json`, the audio file it names, `easy/normal/hard/
expert/ultra/tutorial.json`, `show.json`, `lyrics.words.json`, `*.lrc`, `cover.png|jpg`,
`loop.ogg`, `credits.txt`, the level document `level.json` (docs/LEVEL_V2.md) and the pictures
its image layers show (any `*.png`, `*.jpg`, `*.jpeg` in the folder). Background videos aren't
supported in packages yet.

`level.json` and pictures are ordinary entries, so the format version stays 1: a game from before
data levels opens such a package and plays it with its classic look (it never asks for the extra
entries).

Newer formats bump the version; a reader refuses formats it doesn't know with "update the game".
