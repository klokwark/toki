#!/usr/bin/env python3
"""Write songs/manifest.json for the website song server.

usage: make_manifest.py [songs_dir=songs] [--hide-plain]

Then upload the whole songs/ folder (every song folder, levels/ and manifest.json) to the
server directory behind https://tokigame.com/api/downloads/songs/ . The game downloads any
listed file that is missing or has a different size into the player's song folder on launch.

Level packages (`.toki`, docs/LEVEL_FORMAT.md) go in `<songs_dir>/levels/` and are listed under
"levels" (game 0.3.7+; older versions ignore the key). A game that can open a level skips the
plain song folder with the same id. --hide-plain leaves those plain folders out of the manifest
entirely, so their unprotected files are no longer offered (older game versions then lose those
songs until they update).
"""
import json
import os
import struct
import sys

args = [a for a in sys.argv[1:] if not a.startswith("--")]
hide_plain = "--hide-plain" in sys.argv
root = args[0] if args else "songs"
SKIP = {".DS_Store", "manifest.json"}
MAGIC = b"TOKILVL\x1a"


def level_header(path):
    """The public header of a .toki package (no key needed): 16-byte prefix, then JSON."""
    with open(path, "rb") as f:
        pre = f.read(16)
        if len(pre) != 16 or pre[:8] != MAGIC:
            raise ValueError("not a Toki level package")
        (hlen,) = struct.unpack("<I", pre[12:16])
        return json.loads(f.read(hlen))


levels = []
lvl_dir = os.path.join(root, "levels")
if os.path.isdir(lvl_dir):
    for name in sorted(os.listdir(lvl_dir)):
        p = os.path.join(lvl_dir, name)
        if not name.endswith(".toki") or not os.path.isfile(p):
            continue
        h = level_header(p)
        levels.append({
            "id": h["id"],
            "file": name,
            "size": os.path.getsize(p),
            "package": h["package"],
            "kid": h["key"]["kid"],
            "title": h.get("info", {}).get("title", ""),
            "artist": h.get("info", {}).get("artist", ""),
        })
ids = [l["id"] for l in levels]
dupes = {i for i in ids if ids.count(i) > 1}
if dupes:
    sys.exit(f"two packages for the same level: {', '.join(sorted(dupes))}")

songs = []
for sid in sorted(os.listdir(root)):
    d = os.path.join(root, sid)
    if sid == "levels" or not os.path.isdir(d) or not os.path.exists(os.path.join(d, "song.json")):
        continue
    if hide_plain and sid in ids:
        continue
    files = []
    for name in sorted(os.listdir(d)):
        p = os.path.join(d, name)
        if os.path.isfile(p) and name not in SKIP and not name.endswith((".part", ".orig")) and not name.startswith("."):
            files.append({"name": name, "size": os.path.getsize(p)})
    songs.append({"id": sid, "files": files})
json.dump({"version": 1, "songs": songs, "levels": levels}, open(os.path.join(root, "manifest.json"), "w"), indent=1)
total = sum(f["size"] for s in songs for f in s["files"]) + sum(l["size"] for l in levels)
print(f"{len(songs)} songs, {sum(len(s['files']) for s in songs)} files, {len(levels)} level packages, {total / 1e6:.0f} MB -> {root}/manifest.json")
