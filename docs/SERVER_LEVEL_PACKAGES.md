# tokigame.com: serving level packages (`.toki`)

**For:** whoever maintains tokigame.com (the song server behind `/api/downloads/songs/`).
**Game side:** done in Toki 0.3.7 (this repo). Format: [`docs/LEVEL_FORMAT.md`](LEVEL_FORMAT.md).
**Hard rule:** everything below is *additive*. Toki 0.3.6 and older must keep working exactly as
today, so nothing that exists changes shape.

## What a level package is

A `.toki` file is one whole level (audio, charts, show, lyrics, cover) in a single encrypted
file. The server never decrypts anything and never needs a key: to the server it is an opaque
binary file plus a small public JSON header. **Never store, request or handle the level key on
the server.** It only lives in the game build (a GitHub secret) and on the developer's machine.

## 1. Host the files

Serve packages under the existing song base URL:

```
GET https://tokigame.com/api/downloads/songs/levels/<file>
```

* `<file>` is a plain file name ending in `.toki` (no slashes). Use versioned names so caches
  can't serve a stale build: `<id>.<first 8 hex of package>.toki`, e.g.
  `south-arcade-splitscreen.73ea4324.toki`. The game stores it locally as `<id>.toki` whatever
  the server calls it.
* `Content-Type: application/octet-stream`, correct `Content-Length`.
* **Range requests** (`Range: bytes=N-` → `206 Partial Content`) like the existing song files:
  the game resumes interrupted downloads with them. A plain `200` also works (it restarts).
* Packages are public: anyone may download them (that's the point: they can be shared).
  No login needed, same as the song files today.

## 2. Add `levels` to the manifest

`GET /api/downloads/songs/manifest.json` gets a new top-level key. **Leave `version` and `songs`
exactly as they are.**

```json
{
  "version": 1,
  "songs": [ "...unchanged..." ],
  "levels": [
    {
      "id": "south-arcade-splitscreen",
      "file": "south-arcade-splitscreen.73ea4324.toki",
      "size": 8599100,
      "package": "73ea432464aaff1a460a33222b671947",
      "kid": "k1",
      "title": "SplitScreen",
      "artist": "South Arcade"
    }
  ]
}
```

| field | from | used for |
|---|---|---|
| `id` | header `id` | the song id (same as the plain folder / catalog id) |
| `file` | the stored file name | download URL `levels/<file>` |
| `size` | file size in bytes | progress + "do I have it" check |
| `package` | header `package` | "do I have this exact build" check |
| `kid` | header `key.kid` | the game skips levels it has no key for (it then falls back to the plain song, if listed) |
| `title`, `artist` | header `info` | the download progress card |

How the game uses it (0.3.7+): for each level whose `kid` it knows, it downloads the package
unless it already has a file with the same `package` and `size`. A level **replaces** the plain
`songs` entry with the same `id`: that song's plain files are not downloaded at all. Games
0.3.6 and older never read `levels` and keep downloading `songs` as today.

### Reading the header (no key needed)

Bytes 0-7 are `TOKILVL\x1a`, bytes 12-15 the header length (u32 little-endian), then that many
bytes of JSON.

Node:

```js
import { open } from "node:fs/promises";

export async function readLevelHeader(path) {
  const f = await open(path, "r");
  try {
    const pre = Buffer.alloc(16);
    await f.read(pre, 0, 16, 0);
    if (pre.subarray(0, 8).toString("latin1") !== "TOKILVL\x1a") throw new Error("not a Euphonia level package");
    if (pre.readUInt16LE(8) !== 1) throw new Error("unknown package format " + pre.readUInt16LE(8));
    const len = pre.readUInt32LE(12);
    if (len > 4 * 1024 * 1024) throw new Error("header too large");
    const buf = Buffer.alloc(len);
    await f.read(buf, 0, len, 16);
    return JSON.parse(buf.toString("utf8"));   // { id, package, key: { kid }, info: { title, artist, … }, entries: [...] }
  } finally {
    await f.close();
  }
}
```

Python: `tools/make_manifest.py` in this repo does exactly this (`level_header()`), and also
writes the whole manifest from a `songs/` folder with a `levels/` subfolder.

## 3. Uploading a package (admin)

The developer exports packages from the Euphonia Editor. Give them a way to put one on the server,
whichever fits the site (an admin upload form, or dropping files into the directory behind
`/api/downloads/songs/levels/` and regenerating the manifest). When accepting a file:

1. Check the magic, format `1`, header length ≤ 4 MiB, JSON parses, `id` matches
   `^[a-z0-9._-]{1,100}$` (not starting with `.`), `package` is 32 hex digits, `key.kid` is set.
2. File size limit: generous (a level is about the size of its MP3 + loop + cover; 50 MB is plenty).
3. One package per `id`: a new upload **replaces** the previous one (store under the new
   versioned name, update the manifest, delete the old file afterwards).
4. Regenerate / update the manifest entry (section 2).

Nothing else to validate: the server can't (and mustn't) check the encrypted contents.

## 4. Plain songs and old game versions (your call, per song)

For a song that now has a package there are two options:

* **Keep its plain `songs` entry** (default): 0.3.6 and older keep the song; 0.3.7+ download
  only the package. The unprotected files stay downloadable for as long as they are listed.
* **Drop its plain entry** (`make_manifest.py --hide-plain`): only the package is offered. Old
  versions lose that song (they ignore `levels`) until they update.

New levels that only ever exist as packages simply have no `songs` entry.

## 5. Catalog and everything else

* `/api/songs` (studio catalog with genre / moods / difficulties), favorites, playlists,
  leaderboards, score uploads: **no changes**. A package's `id` is the same song id, so scores
  and playlists keep working. A level that only exists as a package still needs its normal
  catalog entry, created the same way as for any other studio song.
* Optional, nice to have: a "Download level (.toki)" link on a song's page on the website,
  pointing at the package (players can share it; any copy of Toki 0.3.7+ opens it).

## 6. Checklist / test

```bash
# manifest still has the old shape plus "levels"
curl -s https://tokigame.com/api/downloads/songs/manifest.json | jq '{version, songs: (.songs|length), levels}'
# the package downloads, and resumes
curl -sI https://tokigame.com/api/downloads/songs/levels/<file> | grep -i -E 'content-length|accept-ranges'
curl -s -r 0-15 https://tokigame.com/api/downloads/songs/levels/<file> | xxd    # starts with TOKILVL.
```

Then run Toki 0.3.7 with a fresh data folder: the level appears in song select, and the web
server log shows `GET .../levels/<file>` but no request for that song's plain `audio.mp3`.
Run Toki 0.3.6: it still downloads and plays the plain songs as before.
