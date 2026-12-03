# Euphonia website kit

Everything to build the Euphonia website from scratch: brand, copy, page plan, API and data. The
zip `euphonia-website-kit.zip` has this file plus the screenshots, the brand kit, fonts, API docs
and mock data; the API part also lives in the repo under `docs/api/`.

Euphonia was called **Toki** until 0.4.4. The new API and domain follow; until then the API
documented here (and the game) still uses tokigame.com.

```
euphonia-website-kit/
  KIT.md                this file
  screenshots/          1920×1080 PNG (+ 1280 px JPG for the web), game 0.4.4
  brand/                the Euphonia brand kit (logos, marks, icons, favicons, social images;
                        brand/README.md lists everything)
    game-fonts/         the game's UI fonts: Kanit, Chakra Petch, Share Tech Mono, Exo 2 (+ OFL)
  api/                  README.md, openapi.yaml, schema.sql, seed.sql, ghosts.md
  api/mock/             one JSON file per endpoint: real response shapes with seed data
```

## 1. Brand

**Name:** Euphonia (capital E, the rest lower case; the wordmark is all lower case: "euphonia",
an upper-case "EUPHONIA" version exists for tight spaces).
**Logo "Hit":** a pink ball above a tilted paddle. In the wordmark the ball is the o.
**One-liner:** A one-paddle rhythm game.
**Codename:** Zarya for everything before 1.0; 1.0 is **Aioli**.
**Made by:** Liliya (game, level design), klokwark.com.

### Brand colours

| name | hex | use |
|---|---|---|
| Ink | `#14102A` | icon tile, text on light, dark backgrounds |
| Pink | `#E05CD5` | the ball; the one accent |
| White | `#FFFFFF` | paddle and text on dark |
| Mist | `#EEEBF5` | light backgrounds |

The light Shazam-style hub (section 2) fits these directly: Mist / white backgrounds, Ink text,
Pink as the accent.

### Logo rules (from the brand kit)

- On light backgrounds: a tile, or the bare mark with a dark paddle. On dark backgrounds: the bare
  mark with a white paddle or the white tile (a dark tile disappears there).
- The ball is pink, except on pink backgrounds (white) and in the one-colour versions.
- Clear space around any logo: at least the height of the ball. Smallest: icon 16 px, wordmark
  80 px wide.
- Don't stretch, rotate, recolour or add effects (no glows, no shadows).

Files: `brand/lockup/horizontal/` (header), `brand/lockup/stacked/` (hero), `brand/wordmark/`,
`brand/mark/` (avatars, small spots), `brand/favicon/` (favicon.svg/.ico, apple-touch-icon,
android-chrome), `brand/social/link-preview/` (og:image 1200×630), `brand/icon/` (app icon for
download buttons). Wordmark font: Inter Display ExtraBold (SIL OFL); every SVG has the letters as
shapes, so nothing has to be installed.

### The game's own colours (`src/ui.rs`)

The game UI is darker and neon. Use these only where the site shows game things (dark cover
cards, grade colours, judgement colours); the site's palette is the brand above.

| token | hex | use |
|---|---|---|
| `bg-0` | `#07060f` | page background |
| `bg-1` | `#0f0c22` | cards, panels |
| `bg-2` | `#18143a` | raised panels, hover |
| `line` | `#2c2660` | borders, dividers |
| `text` | `#f2f0ff` | body text |
| `text-dim` | `#8f88c2` | secondary text |
| `text-faint` | `#534c86` | hints, disabled |
| `cyan` | `#3df2ff` | primary accent (links, focus, PLAY) |
| `fuchsia` | `#ff3dd0` | second accent (highlights, gradients with cyan) |
| `iris` | `#8b5cff` | third accent (badges, charts) |
| `amber` | `#ffcf3d` | S / SS grades, gold, "new best" |
| `coral` | `#ff3d5a` | misses, errors, live dot |
| `mint` | `#a6ff3d` | success, online, full combo |

Judgement colours (results, ghosts, hit-error bars): PERFECT `#3df2ff`, GREAT `#a6ff3d`,
GOOD `#ffcf3d`, MISS `#ff3d5a`.
Hero gradient: `linear-gradient(100deg, #3df2ff, #8b5cff 50%, #ff3dd0)` on `#07060f`.
Definite's world (the current showcase song, all over the screenshots) is crimson and dark
steel with a white-hot sun: deep `#150809`, steel `#2e1214`, blood red `#7d1410`, rose light
`#e38384`, glow `#ffaea3`, sun `#faf1e2`. Good for the song page and the hero while Definite is
the featured song; the site's own palette stays the one above.

### The game's type

| role | font | in the game |
|---|---|---|
| headings, buttons, big numbers | **Kanit** Black Italic / ExtraBold Italic, uppercase | `F::Hero` |
| UI and body | **Chakra Petch** Medium / SemiBold / Bold | `F::Ui` |
| numbers (scores, timers, ranks) | **Share Tech Mono** | `F::Mono` |
| long text alternative | **Exo 2** | |

All SIL OFL 1.1 (licences in `brand/game-fonts/`), all on Google Fonts if you'd rather link them.
Scores use thin spaces as thousands separators in the game (`948 211`); the website can use
the same or the visitor's locale.

## 2. Design direction: Shazam-style hub

The look to build: Shazam's current song pages (light, airy, a lot of white space), with
Euphonia's content. Take the layout and the feel, not their assets: no Shazam logo, name, icons or
text.

**Overall:** a light background with a soft pastel blur that takes the song's colours (for
Definite: rose and peach over lavender), white cards with large radii, near-black text, one
black pill button per screen as the main action, grey pill buttons for secondary actions,
thin dividers, no heavy borders. A clean grotesque for the UI (Inter, Manrope or similar) and
a heavy one for headlines; the game fonts only as accents (scores in Share Tech Mono).

**Top:** a thin announcement strip (dismissable): "Marathon #1 starts January 9 →" or
"Toki is now Euphonia →". Then the nav: the horizontal lockup left; links Download · Songs · Rankings ·
Season · Events · Player maps; a round search button; an outline pill "Log in" (an avatar chip
once logged in).

**Song page** (the page to build first; one screen, everything from `GET /api/songs/:slug`):

| area | Shazam | Euphonia |
|---|---|---|
| left | huge bold title with a marker highlight behind it, artist line with a chevron, `shazams · genre · year` | title highlighted in `colors.accent`, artist (→ more by the artist), `plays · genre · BPM` |
| left buttons | black pill "Open in Apple Music", ⋮ menu, round play button, small line under it | black pill **Play in Euphonia** (`euphonia://song/<slug>`; no game installed → /download), ⋮ (add to playlist, share, report), round ▶ (preview), "Free for Windows and macOS" |
| centre | the cover in a dark rounded card with thin lines, a share button on it | the cover in a dark card tinted with `colors.dark`, the song title running down the side, share button |
| right | "Song Details": a summary sentence, rows (Album, Released, Label, Language), BPM + slider bars (Energy, Danceability…), "More Details" | `summary`; rows **Artist · Licence (CC BY 3.0, linked) · Added · Charter · Length**; difficulty tabs EASY…ULTRA, then **Notes** and the bars **Density · Burst · Tech · Stamina** from `attributes[difficulty]` (ⓘ explains each); grey pill **Leaderboard** |
| bottom | floating "Now Previewing" player: art, title, time, progress, ⏮ ▶ ⏭, volume, ✕ | the same bar playing `previewUrl` from `previewStart`; it stays while browsing (playlists play song after song) |
| tooltip | "Click to Shazam" coach mark | first visit: "Get Euphonia: free download" pointing at the nav |

Below the fold: the leaderboard (difficulty tabs, mods tags, a ghost button per row → the ghost
player), friends' scores (logged in), "Watch the #1 run", playlists with this song, more by the
artist.

**Other pages in the same style:** Songs = a grid of cover cards with the title and artist
under them (filters as pills); Rankings / Season = clean tables, the top 3 as big cards;
player profile = avatar and name as the big headline, stats as the right-hand details panel,
medals as a row of icons; Events = the Marathon as a hero with a countdown pill.

## 3. Copy

**Taglines** (pick one per place):
- A one-paddle rhythm game.
- Every song becomes its own light show.
- One paddle. Every beat.
- Catch it. Smash it. Don't miss the drop.

**Short description (store / meta, ~150 chars):**
Euphonia is a one-paddle rhythm game: balls fly in from the horizon of a concert stage and land on
your paddle exactly on the beat.

**Long description:**
Balls launch from the horizon of a concert stage and land on your paddle exactly on the beat.
Catch them, smash the gold ones, dodge the spikes, ride the slides, and every song turns into
its own show: lasers on the build-up, a world that breaks open on the drop. Hand-made levels
have hand-made worlds (Definite by Nasko gets a blade of dark steel over a liquid floor);
every other song gets a show built from its own sections. Climb the boards per song and
difficulty, race your friends, make playlists, and build your own levels in the Studio.

**Feature blocks** (title + one line each):
1. **One paddle, nine ball types:** tap, smash, chain, spike, slide, curve, prism, comet,
   eclipse.
2. **Worlds made for the music:** sections drive the lights, the camera and the stage;
   showcase songs get their own 3D world.
3. **Straight into the song:** no loading screens; PLAY flies you from the menu into the level.
4. **PERFECT SECTION:** hit a whole build or drop perfectly and time slows down for a moment.
5. **Keep playing:** UP NEXT on the results, PLAY ALL on any playlist, instant restart with R.
6. **Compete:** leaderboards per song and difficulty, global rankings, friends and their
   live activity. Coming: seasons, ghosts of the best runs, medals, weekly challenges, the
   monthly Marathon.
7. **Make levels:** the Studio edits charts, ball paths, speeds and the show; publish your map
   for everyone.
8. **Fair timing:** sample-accurate audio clock, latency calibration, hit-error bar, offset
   suggestions.
9. **Play your way:** mouse, keyboard or controller; rebind everything; REDUCE FLASHING; 8
   languages (English, Deutsch, Русский, Français, Español, Polski, Türkçe, 日本語).

**FAQ:**
- *Is it free?* (fill in: the plan is a Steam release; the current builds are free.)
- *Which platforms?* Windows 10/11 (64-bit) and macOS 10.15+ (Apple Silicon and Intel). An
  Android version is in testing.
- *Can I play my own songs?* Yes: the Song Builder / Studio makes a level from any audio file
  you own; publishing it for others needs the rights to the music.
- *Is the music licensed?* Every official song is licensed for the game; the credits list each
  one with its licence (Definite by Nasko, CC BY 3.0).
- *Do I need an account?* No. An account adds online scores, rankings, friends and playlists.
- *Controller?* Yes, Xbox-style controllers, with button prompts and rumble.
- *Photosensitivity?* Settings → Effects → REDUCE FLASHING tones down strobes and flashes.

**System requirements:**

| | minimum | recommended |
|---|---|---|
| OS | Windows 10 64-bit / macOS 10.15 | Windows 11 / macOS 13+ |
| CPU | 2 cores, 2 GHz | 4 cores |
| GPU | OpenGL 3.3 / Metal capable, integrated graphics fine | any dedicated GPU (for the hand-made worlds at 1440p+) |
| RAM | 4 GB | 8 GB |
| Disk | 600 MB + songs | 2 GB |
| Audio | any output; wired headphones for the lowest latency | |

**Song credits (required by the licence, keep on the song page and the credits page):**
- *Definite* by **Nasko**, licensed under CC BY 3.0 (creativecommons.org/licenses/by/3.0),
  source: soundcloud.com/iamnasko/definite.

Every song from the API carries `credit`, `source` and `license`: render them on its page.

## 4. Pages

| page | sections | API (see api/openapi.yaml; mock file in api/mock/) |
|---|---|---|
| **Home** `/` | hero (logo, tagline, trailer / gameplay loop, DOWNLOAD), feature blocks with screenshots, featured songs, this season's top 5, latest release notes, Marathon teaser | `GET /api/songs?kind=official` (`songs.json`), `GET /api/seasons/current/standings?limit=5` (`season.s1.standings.json`), `GET /api/releases` (`releases.json`), `GET /api/events?state=upcoming` (`events.json`) |
| **Download** `/download` | detect OS, big button, other platforms, checksums, system requirements, changelog | `GET /api/game/updates?platform=…&current=0` (`game.updates.json`), `GET /api/releases` |
| **Songs** `/songs` | grid with cover, title, artist, BPM, length, difficulties, genre / mood filters, search, OFFICIAL / PLAYER MAPS tabs | `GET /api/songs` |
| **Song** `/songs/:slug` | cover + credit + licence, preview player, difficulty tabs with leaderboard (mods tags, ghost icon), "watch the #1 run" (ghost replay as a 2D lane view), friends' scores, add to playlist | `GET /api/songs/:slug` (`song.nasko-definite.json`), `GET /api/leaderboards/:slug?difficulty=` (`leaderboard…json`), `GET /api/ghosts/:slug/:diff?who=top` (`ghost…json`), `…/list` |
| **Rankings** `/rankings` | ALL TIME / SEASON tabs, global / friends, divisions | `GET /api/rankings` (`rankings.json`), `GET /api/seasons/:id/standings` |
| **Season** `/season` | name, countdown to the end, ranked pool, divisions and rewards, my rating | `GET /api/seasons/current` (`season.s1.json`) |
| **Challenges** `/challenges` | this week's song + difficulty + mods, board, countdown | `GET /api/challenges` (`challenges.json`) |
| **Events** `/events`, `/events/:id` | upcoming / live / past Marathons, rules (attempts, pauses, best 5 win), set list (revealed at start), standings, past winners | `GET /api/events` (`events.json`), `GET /api/events/:id` (`event.marathon-1.json`), `…/standings` |
| **Player** `/u/:username` | avatar, name, title, level + XP bar, country, rank, stats, medals (completion %), recent clears, season division, maps, public playlists, add friend / report | `GET /api/players/:username` (`player.vexa.json`), `…/medals` (`player.vexa.medals.json`) |
| **Playlists** `/playlists`, `/playlists/:id` | featured + public lists, detail with songs, follow, PLAY IN EUPHONIA (deep link `euphonia://playlist/<id>`) | `GET /api/playlists` (`playlists.json`), `GET /api/playlists/:id` (`playlist.vexa-warmup.json`) |
| **Friends** `/friends` (logged in) | friends with online dot + last played, requests, feed ("beat you by …") | `GET /api/friends` (`friends.json`), `GET /api/friends/feed` (`friends.feed.json`) |
| **Account** `/account` | profile edit, Steam link, password, sessions (log out everywhere), data export, delete | `GET /api/game/me` (`me.json`), `PATCH /api/me/profile`, `GET /api/me/progress` (`me.progress.json`) |
| **Moderation** `/admin` (moderators) | player-map review queue (approve / reject with note → the game shows it), reports, flagged runs | `POST /api/admin/songs/:id/review`, reports table |
| **Legal** `/terms`, `/privacy`, `/copyright` | the game links to `/copyright` for notices and counter-notices | static |
| **Press** `/press` | fact sheet (sections 1 and 3), screenshots zip, logos, contact | static |

**Components:** SongCard (cover, title, artist, BPM, difficulty dots / medal icons), GradeBadge
(SS / S amber, A cyan, B iris, C/D dim, F coral), ModTag (HD, FL, SU, SD, PO, MR, NF), Leaderboard
row (rank, avatar, name, score in mono, accuracy, combo, FC badge, mods, ghost button),
PlayerChip (avatar + name + level), DivisionBadge (bronze → toki), MedalRow (CLEAR, A, S, FC,
AP), XP bar, Countdown, ReleaseCard, GhostPlayer (canvas: lane view with the paddle path and
coloured judgement ticks; data format in api/ghosts.md).

**Deep links:** `euphonia://song/<slug>`, `euphonia://playlist/<id>`,
`euphonia://user/<username>`. The game registers the scheme (macOS and Windows) from the first Euphonia release on: a click
starts the game or brings the running one to the front. Opening the song / playlist / profile
inside the game follows with the new API. Browsers can't tell whether a scheme is installed:
show "Play in Euphonia" with a small "Don't have it? Download" link under it.

## 5. Data to start with

- `api/schema.sql` + `api/seed.sql`: a PostgreSQL database with 11 sample players, Definite
  (real note counts and chart hashes) and 5 sample player maps, 319 runs, boards, rankings,
  medals, XP, friendships, playlists (featured, favorites, user), Season 1 "Aioli",
  a weekly challenge, the first Marathon (upcoming, 26 segments), releases. Tested on
  PostgreSQL 16. The players, maps and scores are made up.
- `api/mock/*.json`: the same data as API responses, one file per endpoint, so the frontend
  can be built before the backend (serve the folder and map routes to files).
- Regenerate both: `python3 tools/gen_api_seed.py .` in the game repo.

## 6. Rules for the backend

Read `api/README.md` first: the endpoints marked **game ≤ 0.4.4** are used by every released
copy of the game: same paths, same field names, same error codes, or those players break. The
new ones (ghosts, seasons, challenges, medals, XP, events, Steam login) can change until a game
version ships with them.
