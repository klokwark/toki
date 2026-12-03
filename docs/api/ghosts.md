# Ghost replays (format v1, new)

A ghost is a recorded run: where the paddle was, when SMASH was pressed, and how every note
was judged. The game uploads one with ranked / event scores and can play any ghost back as a
translucent second paddle (race the #1, a friend, or your own best). The website can draw it
too (song page: "watch the #1 run" as a 2D lane view, no audio decoding needed).

## Envelope (JSON, `Content-Type: application/json`, gzip on the wire)

```json
{
  "v": 1,
  "song": "nasko-definite",
  "difficulty": "hard",
  "chartHash": "sha256 of the chart file the run was played on",
  "gameVersion": "0.5.0",
  "mods": ["hd"],
  "rate": 60,
  "duration": 187.42,
  "offsetMs": -12,
  "paddle": "<base64>",
  "smash": [12.503, 48.117],
  "notes": "<base64>",
  "result": { "score": 948211, "accuracy": 97.84, "maxCombo": 612,
              "perfect": 570, "great": 38, "good": 4, "miss": 0 }
}
```

| field | meaning |
|---|---|
| `chartHash` | ties the ghost to one chart version; a ghost for an older chart is shown as "outdated" and not raced |
| `rate` | paddle samples per second (60) |
| `duration` | seconds of song time covered |
| `offsetMs` | the player's audio offset (playback lines the ghost up with the song clock) |
| `paddle` | base64 of little-endian `i16` deltas: sample 0 is the position × 32767 (x in -1..1), each next value is the change from the previous sample. One sample per 1/`rate` s of song time |
| `smash` | song times (s) the SMASH action was pressed |
| `notes` | base64, one byte per note in chart order: `0` miss, `1` good, `2` great, `3` perfect; then (same count) one `i8` per note: hit offset in ms (late +, early −, clamped ±127; 0 for misses) |
| `result` | what the game computed; the server re-scores `notes` and rejects the run if it differs |

Size: a 3.5-minute song is about 35 KB as JSON, 10–25 KB gzipped (the sample in `mock/` is 37 KB).

## Server

- `POST /api/game/scores` takes the ghost in `replay` (the envelope as an object). Stored only
  when the run is a personal best on that song + difficulty (one ghost per player per board).
- `GET /api/ghosts/{song}/{difficulty}?who=top|me|friend:<username>|rank:<n>` returns the
  envelope plus `{user, rank, createdAt}`.
- `GET /api/ghosts/{song}/{difficulty}/list` the ghosts available on that board (top 50 +
  friends), for a picker.
- Ghosts are kept in object storage (`ghosts/<songId>/<difficulty>/<userId>.json.gz`); the
  database keeps the path and the hash.

## Checks the server runs on a ghost

1. `chartHash` matches the current chart of that difficulty.
2. `notes` length equals the chart's note count.
3. Re-scoring `notes` (same scoring as the game, incl. mods multiplier) gives `result.score`.
4. Paddle sanity: no jumps larger than the max paddle speed allows between two samples; every
   hit note has the paddle within reach of the note's landing `x` at its time.
5. Timing sanity: the spread of offsets looks human (a run with every offset at exactly 0 is
   flagged for review, not auto-rejected).

Failing 1–4 → `invalid_run`. Failing 5 → accepted, flagged in the moderation queue.

## Playback in the game

The ghost paddle is drawn at the sampled position (linear interpolation between samples),
40 % opacity, with the player's name tag; its judgements show as small coloured ticks under
the hit line. During the run a "+12 340 / −2 100" delta against the ghost's score so far sits
next to the score.
