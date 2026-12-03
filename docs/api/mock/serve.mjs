// A fake API for building the website before the backend exists: answers the main GET routes
// with the JSON files in this folder (seed data). No dependencies.
//   node serve.mjs            -> http://localhost:8787/api/songs
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const dir = dirname(fileURLToPath(import.meta.url));
const routes = [
  [/^\/api\/songs\/?$/, "songs.json"],
  [/^\/api\/songs\/[^/]+$/, "song.nasko-definite.json"],
  [/^\/api\/leaderboards\/[^/]+$/, "leaderboard.nasko-definite.hard.json"],
  [/^\/api\/rankings$/, "rankings.json"],
  [/^\/api\/players\/[^/]+\/medals$/, "player.vexa.medals.json"],
  [/^\/api\/players\/[^/]+$/, "player.vexa.json"],
  [/^\/api\/playlists\/?$/, "playlists.json"],
  [/^\/api\/playlists\/[^/]+$/, "playlist.vexa-warmup.json"],
  [/^\/api\/friends\/feed$/, "friends.feed.json"],
  [/^\/api\/friends$/, "friends.json"],
  [/^\/api\/seasons\/?$/, "seasons.json"],
  [/^\/api\/seasons\/[^/]+\/standings$/, "season.s1.standings.json"],
  [/^\/api\/seasons\/[^/]+$/, "season.s1.json"],
  [/^\/api\/challenges$/, "challenges.json"],
  [/^\/api\/events\/?$/, "events.json"],
  [/^\/api\/events\/[^/]+$/, "event.marathon-1.json"],
  [/^\/api\/ghosts\/[^/]+\/[^/]+\/list$/, "ghosts.nasko-definite.hard.list.json"],
  [/^\/api\/ghosts\/[^/]+\/[^/]+$/, "ghost.nasko-definite.hard.top.json"],
  [/^\/api\/game\/me$/, "me.json"],
  [/^\/api\/me\/progress$/, "me.progress.json"],
  [/^\/api\/game\/updates$/, "game.updates.json"],
  [/^\/api\/releases$/, "releases.json"],
];

createServer(async (req, res) => {
  const path = new URL(req.url, "http://x").pathname;
  const hit = routes.find(([re]) => re.test(path));
  res.setHeader("Access-Control-Allow-Origin", "*");
  res.setHeader("Content-Type", "application/json; charset=utf-8");
  if (!hit) {
    res.statusCode = 404;
    return res.end(await readFile(join(dir, "error.json")));
  }
  res.end(await readFile(join(dir, hit[1])));
}).listen(8787, () => console.log("mock API on http://localhost:8787"));
