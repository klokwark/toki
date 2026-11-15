#!/usr/bin/env python3
"""Write songs/manifest.json for the website song server.

usage: make_manifest.py [songs_dir=songs]

Then upload the whole songs/ folder (every song folder + manifest.json) to the server
directory behind https://tokigame.com/api/downloads/songs/ . The game downloads any listed file that is
missing or has a different size into the player's song folder on launch.
"""
import json
import os
import sys

root = sys.argv[1] if len(sys.argv) > 1 else "songs"
SKIP = {".DS_Store", "manifest.json"}
songs = []
for sid in sorted(os.listdir(root)):
    d = os.path.join(root, sid)
    if not os.path.isdir(d) or not os.path.exists(os.path.join(d, "song.json")):
        continue
    files = []
    for name in sorted(os.listdir(d)):
        p = os.path.join(d, name)
        if os.path.isfile(p) and name not in SKIP and not name.endswith((".part", ".orig")) and not name.startswith("."):
            files.append({"name": name, "size": os.path.getsize(p)})
    songs.append({"id": sid, "files": files})
json.dump({"version": 1, "songs": songs}, open(os.path.join(root, "manifest.json"), "w"), indent=1)
total = sum(f["size"] for s in songs for f in s["files"])
print(f"{len(songs)} songs, {sum(len(s['files']) for s in songs)} files, {total / 1e6:.0f} MB -> {root}/manifest.json")
