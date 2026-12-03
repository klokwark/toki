# tokigame.com API (v1)

The API the game and the website share. Written to rebuild the website from scratch:
`openapi.yaml` is the full reference (every endpoint and field), `schema.sql` the database,
`seed.sql` sample data (songs, players, scores, playlists, a season, a marathon, a ghost),
`ghosts.md` the replay format, `mock/` the same seed data as API responses (one JSON file per
endpoint; `node mock/serve.mjs` serves them on port 8787 so the frontend can start before the
backend). `python3 tools/gen_api_seed.py .` regenerates `seed.sql` and `mock/`.

Everything marked **game ≤ 0.4.4** is already used by released games: keep its path, method
and fields exactly, or those players break. Everything marked **new** is designed for the next
versions (ghosts, competitive, medals and XP, events) and free to adjust until a game ships
with it.

## Basics

- Base URL: `https://tokigame.com` (the game can be pointed elsewhere with `TOKI_API_URL`).
- JSON in and out, UTF-8, `camelCase` fields. Times are ISO 8601 UTC strings
  (`2026-12-02T18:30:00Z`).
- Every game request sends `User-Agent: Toki/<version> (<os>)`.
- Scores are integers; accuracy is a percentage with two decimals (`96.32`).
- Difficulties: `easy`, `normal`, `hard`, `expert`, `ultra` (ULTRA is unranked).
- Song ids: a stable `id` (uuid) and a human `slug` (`nasko-definite`). The game sends the
  slug as `song` in score uploads; the server accepts either.

## Auth

- `POST /api/game/login` `{login, password}` → `{token, user}`. `login` is a username or an
  e-mail. The token is opaque (store a hash server-side), long-lived, revocable.
- Requests send `Authorization: Bearer <token>`.
- `GET /api/game/me` checks a token; `POST /api/game/logout` revokes it.
- **new:** `POST /api/game/login/steam` `{ticket}` (Steam session ticket, checked with the Steam
  Web API) → `{token, user, created}`: logs in or creates the account linked to that Steam id.
- The website itself can use cookie sessions; the game only uses bearer tokens.
- Guests use the game without an account: they never call authenticated endpoints.

## Errors

Non-2xx responses: `{"error": "<code>", "message": "<human text>"}`. The game shows its own
translated text for these codes, so keep them:

| code | when |
|---|---|
| `unauthorized` | missing / bad / expired token (HTTP 401) |
| `forbidden` | logged in but not allowed (403) |
| `not_found` | unknown song, player, playlist… (404) |
| `rate_limited` | too many requests (429, with `Retry-After`) |
| `self` | friend request to yourself |
| `already_friends`, `already_requested` | friend requests |
| `file_not_allowed`, `duplicate_file`, `invalid_json`, `song_json_required`, `song_json_needs_title_and_artist`, `exactly_one_audio_file`, `audio_does_not_match_extension`, `image_does_not_match_extension`, `at_least_one_chart`, `file_too_large`, `bundle_too_large`, `too_many_uploads`, `exactly_one_package`, `file_not_allowed_with_package`, `invalid_package`, `package_needs_title_and_artist` | publishing a player song |
| `song_hidden_by_moderators` | the song was taken down |
| `too_many_reports`, `target_not_found` | reports |
| `invalid_run` **new** | a score fails the server checks (impossible counts, replay mismatch) |
| `season_closed` **new** | a ranked submit after the season ended |

## Pagination

`?limit=` (default 50, max 100) and `?offset=`; responses carry `total`.

## Live events (game ≤ 0.4.4)

`GET /api/game/events` with the bearer token: Server-Sent Events, a `: ping` comment every
25 s. Events: `hello {userId}`, `presence {userId, online}`, `friend {type, by, friendshipId,
user}` (`type`: `request`, `accepted`, `removed`), `map {id, title, status, note}` (a player
map's review result). **new:** `rival {song, difficulty, user, score, beatYouBy}` (a friend beat
your best), `season {id, state}` (a season started / ended), `event {id, state}`.

## Areas

| area | endpoints | status |
|---|---|---|
| Account | login, me, logout, profile edit | game ≤ 0.4.4 (+ Steam login new) |
| Songs | catalog, song detail, downloads (manifest, files, `.toki` packages) | game ≤ 0.4.4 |
| Player songs | publish (multipart: `.toki` + song.json + cover), list, update, delete, review | game ≤ 0.4.4 |
| Scores | submit, own bests, leaderboards (per song/difficulty, friends), rankings | game ≤ 0.4.4; `mods`, `replay` new |
| Social | friends, requests, feed, player search, profiles, presence | game ≤ 0.4.4 |
| Playlists | list, detail, create, edit, delete, add/remove songs, favorites | game ≤ 0.4.4 |
| Reports | bug reports, content reports | game ≤ 0.4.4 |
| Updates | latest release per platform/channel | game ≤ 0.4.4 |
| Ghosts | upload with a score, fetch the best / a friend's / a rank's ghost | **new** |
| Competitive | seasons, season standings, divisions, weekly challenges | **new** |
| Progress | medals, XP, level, unlocks | **new** |
| Events | Marathon: list, details, enter, submit, standings | **new** |

## Anti-cheat (what the server checks)

- `perfect + great + good + miss` equals the chart's note count for that difficulty (the server
  knows the counts from the uploaded charts / packages).
- The score can't exceed the chart's maximum for those counts and mods.
- One `runId` (uuid from the game) is only counted once.
- Ranked seasons and events need a ghost (`replay`): the server re-scores it (same rules as the
  game) and rejects mismatches with `invalid_run`.
- The dev bot never uploads (the game marks bot runs and skips them).

## Website pages this API serves

Home (hero, latest release, featured songs, top players this season), Songs (catalog, song
page with leaderboards per difficulty, ghosts to watch), Player profiles (stats, medals,
recent clears, maps, playlists), Rankings (global, season, friends), Playlists (browse,
detail), Events (current marathon, standings, past winners), Player maps (browse, review
queue for moderators), Download (latest release per platform), Account (settings, Steam
link, data export, delete).
