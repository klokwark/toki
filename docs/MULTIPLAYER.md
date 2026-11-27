# Multiplayer

Status: concept, nothing built yet. **Direction chosen 2026-11-27: Band mode** (below). The
earlier concept from 2026-11-18 (Rally, Co-op Split, Versus/Royale with an authoritative
server) is parked at the end of this file.

## The idea in one paragraph

Special **band levels** for 2-4 players. The song is split into its stems (drums, bass,
synth, vocals) and **every paddle plays one stem**: its own lane, its own chart, made from that
instrument alone. Hit well and your stem plays loud and clear; miss and it drops out of the mix,
so everybody *hears* who is struggling. At section changes the stems **rotate between the
players**, so everyone gets the drums, the bass line, the vocals. Play it **together** (Band) or
**against each other** (Band Battle); the special mode **Spotlight** adds a lead part that the
best player takes and the others try to steal. Built so that the same levels and rules work in
3D VR later: **VR is a paid DLC** (v3), see [VR (DLC)](#vr-dlc).

| Mode | Players | Together / against | Where |
|---|---|---|---|
| **Band** | 2-4 (1 with backing band) | together | base game |
| **Band Battle** | 2-4 | against | base game |
| **Spotlight** (special mode) | 2-4 | against, with a lead part | special mode (event / unlock / DLC, open) |

## Band levels

A band level is an ordinary level plus a `band` block: the stems, one chart per stem and
difficulty, and where the stems change hands.

### The stems and their feel

Four stems is the standard; a level may have 2-6. Each stem's chart is made from that stem's
audio (the generator already follows pitch, turns hi-hat runs into chains and held notes into
slides, so each instrument plays differently on its own):

| Stem | Colour (default) | Plays like |
|---|---|---|
| **Drums** | pink | dense taps, smashes on the snare and kick accents, chains on hi-hat runs |
| **Bass** | violet | fewer balls, long slides, low and wide paddle moves |
| **Synth / melody** | cyan | curves following the melody, prisms on chords |
| **Vocals / lead** | gold | slides along held notes, comets on phrase starts, rests between lines |

Every ball takes its stem's colour; every paddle shows the icon and colour of the stem it plays
right now.

### Fewer players than stems

The level says how stems group for each player count (or the editor does it automatically):

- **4 players:** one stem each.
- **3 players:** e.g. drums · bass · synth+vocals (two stems merged into one chart).
- **2 players:** rhythm (drums+bass) · melody (synth+vocals).
- **1 player:** the level is playable alone: you play the part the rotation gives you, the
  other stems are the **backing band** (played automatically, always clean). Good for practice
  and for when nobody else is online.

Each player picks their own difficulty; every stem has a chart per difficulty, and a swap keeps
your difficulty.

### The swap (Wechsel)

At swap points the stems move to other players.

- **When:** at section changes (intro, build-up, drop, breakdown, outro: the sections the shows
  already use) or at swap cues the level author places. Never in the middle of a phrase.
- **Gap:** every swap sits in a short gap (at least half a bar with no balls in any stem; the
  chart generator keeps it free). No ball is ever in flight during a swap.
- **Warning:** one bar ahead your paddle starts pulsing in the colour of your next stem, its icon
  shows above the paddle, a short riser plays. On the swap beat: a flash, the lanes re-colour.
- **Rules** (per swap point, or one for the whole level):
  - `rotate`: everybody moves one stem on (default; over a song everyone plays every stem),
  - `shuffle`: random, but never the stem you just had,
  - `best_lead`: the best player of the last section gets the lead stem (vocals / melody),
  - `keep`: no swap (for a section that should stay with its players).
- **Solo:** a breakdown can give the stage to one stem alone (e.g. only vocals). Whoever has it
  plays a solo; the others are **crowd** for that part: they can tap along to fill a cheer meter
  that boosts the soloist's stem.
- **Unison:** moments where every stem has a ball on the same beat (the drop's first downbeat,
  the final hit). If everybody catches it: a big shared light hit and a bonus.

### Stem health = the mix

Each stem has a health from 0 to 1. Hits raise it, misses lower it, it slowly recovers.

- The stem's volume and filter follow it: full health = loud and clear, low = quiet and muffled
  (low-pass), 0 = gone until the next good hits.
- The show reacts too: stem health is available as a **modulator** (`stem:drums` etc.), so a
  level's lights, lasers and layers can follow how well each part is played.
- Everybody hears the same mix: it *is* the score you can listen to.

## The modes

### Band (together)

- One **band score** and one **crowd meter** (shared life). Combo is per player, plus a band
  combo that only counts when every stem is alive.
- Unisons and full sections without a dropped stem give big bonuses.
- **Fail:** the crowd meter empties and the crowd leaves (the song fades out); retry together.
- Results: the band's grade, plus per player which stems they played and how well (a small
  "who carried the drums" card).

### Band Battle (against each other)

- Same level, same swaps, but each player scores for themselves.
- **Fair by design:** with `rotate`, everyone plays every stem equally long. Stems are weighted
  (a dense drum part and a sparse bass part are worth the same over a section), so nobody wins
  just because of the part they were dealt.
- Your stem still drops out when you miss: everyone hears it.
- Winner: highest score; ties go to the better accuracy.

### Spotlight (special mode)

A Band Battle with a **lead part** under a spotlight.

- One stem (usually vocals / melody) is the **lead**. Whoever plays it stands in the spotlight:
  **double points**, but the lead chart is the hardest (more comets, curves and spikes), and
  the crowd cheers for them.
- **Stealing the spotlight:** at every swap point the best player of the last section takes the
  lead (`best_lead`). In between, a **perfect streak** (e.g. 16 PERFECTs in a row) lets you steal
  it at the next bar line.
- Holding the spotlight to the end of the song gives an **encore bonus**.
- Feels like a live show where the band members fight for the front of the stage.
- Whether it is an event mode, an unlock or part of a DLC is open.

## Screen layout

**2D (now):** 2-4 lanes side by side, all starting at the same horizon point and fanning out to
the paddle line, like instrument risers on one stage. Each lane is in its stem's colour, each
paddle has its player's name and stem icon. Your own lane is slightly larger and in the centre
of the screen when playing online (on one PC every lane is the same size).

**3D / VR (v3, the VR DLC):** the same layout as a semicircle on a real stage: each lane is a light beam from
the horizon to your spot, your bandmates stand next to you and you see their paddles and hits.
The spotlight is a real light on whoever has the lead. Your stem's audio can come from your side
of the stage (spatial audio).

To keep that possible, everything is placed in **song time and stage space** from the start:
lane positions are angles on an arc around the stage centre and the paddle position is a
point along your lane, never screen pixels. The 2D view is a camera looking at that stage.
(The level format's world space, lane x -1..1 with z away from the paddle line, is the start of
this.)

## VR (DLC)

Decided 2026-11-27: **VR comes as a paid DLC**, because it is extra content (its own stage,
controls, comfort options and testing), not just another camera.

- **Base game:** flat 2D, all modes (Band, Band Battle, and Spotlight however that is sold),
  local and online. Everything is built VR-ready (song time + stage space), but nothing VR ships.
- **VR DLC:** the game in a headset: the 3D stage, hand-held paddles, spatial stem audio, the
  spotlight as a real light, VR comfort settings (seated / standing, snap turn, reduced
  flashing). Works with every band level and every solo level, no separate charts.
- **Mixed rooms:** VR and flat players can play in the same room; the level, swaps and scoring
  are identical, only the view differs. A flat player doesn't need the DLC to play with a VR
  friend.
- **Ownership:** Steam DLC on Steam; a tokigame.com purchase on the account elsewhere (the same
  check as any other DLC).
- Open: which headsets first (SteamVR / OpenXR on PC is the natural start; standalone Quest
  would be a separate port).

## What it needs

### Level format

A `band` block in `level.json` (next to the existing charts; inside `.toki` packages too):

```json
"band": {
  "stems": [
    { "id": "drums",  "audio": "stems/drums.ogg",  "color": "#ff4fd8", "icon": "drums" },
    { "id": "bass",   "audio": "stems/bass.ogg",   "color": "#7c4dff", "icon": "bass" },
    { "id": "synth",  "audio": "stems/synth.ogg",  "color": "#4fd8ff", "icon": "synth" },
    { "id": "vocals", "audio": "stems/vocals.ogg", "color": "#ffc84f", "icon": "mic", "lead": true }
  ],
  "parts": {
    "2": [["drums", "bass"], ["synth", "vocals"]],
    "3": [["drums"], ["bass"], ["synth", "vocals"]],
    "4": [["drums"], ["bass"], ["synth"], ["vocals"]]
  },
  "charts": { "drums": { "normal": "band/drums-normal.json", "hard": "band/drums-hard.json" } },
  "swaps": [
    { "t": 31.6, "rule": "rotate" },
    { "t": 63.2, "rule": "best_lead" },
    { "t": 94.8, "rule": "rotate", "solo": "vocals" }
  ],
  "unison": [63.2, 158.0]
}
```

Times are song seconds. Charts use the existing chart format, one file per stem and difficulty.

### Stems

- **Best:** stems from the artist or label (many releases have them; worth asking for every
  licensed song).
- **Otherwise:** separated offline when the level is made (an AI stem splitter such as Demucs,
  run in the Studio or a `tools/` script), never in the game. Rights: stems are part of the song,
  so they need the same permission as the song itself.
- The Studio gets a **Band** panel: import or split stems, generate a chart per stem, place swap
  points, solos and unisons, preview 1-4 players.

### Audio engine

Up to 6 stems decoded and mixed sample-locked in the existing audio callback (the song clock
stays the one source of time), with a gain and a low-pass per stem driven by stem health.
Memory: 4 decoded stems of a 3-minute song ≈ 4 × 63 MB at 44.1 kHz stereo f32; decode to i16
(half that) or stream from disk.

### Online

Built for latency like a rhythm game, not a shooter:

- **Each player's hits are judged on their own machine**, against their own calibrated audio
  clock. A PERFECT must feel like a PERFECT at any ping.
- The server is a **relay with a shared song clock**: clients sync their clock to it (several
  pings, median), the server announces "song starts at server time X", everyone counts down to it.
- Clients send small **events in song time**: hit / miss (with the judgement), stem health a few
  times per second, streaks. Everyone applies them to the mix and the scoreboard.
- **Swaps are deterministic** (level data + rule). `best_lead` and spotlight steals are decided at
  the bar before and announced a full bar ahead, more than enough time to arrive anywhere.
- Transport: WebSocket (works through Cloudflare, TLS included, no extra ports); rooms, auth and
  results over the existing HTTPS API; invites over the existing live event stream.
- The server checks plausibility (input rate, judgement counts against the chart); ranked play
  later can re-run a player's input against the chart to verify it.
- Disconnect: 10 s to come back, then the backing band takes over that stem; the song never stops.

### Local play

Band mode works on one PC too: 2-4 controllers (the game already supports them), or keyboard +
controllers. This is also the **first thing to build**: it proves the gameplay without any
networking.

## Milestones

1. **Stem playback**: the audio engine plays stems in sync with per-stem gain and filter; stem
   health drives them.
2. **Band level format + one hand-made level** (stems, 4 charts, swaps); 2-4 lanes on screen.
3. **Local Band and Band Battle** with controllers; tune swaps, warnings, health, scoring.
4. **Studio Band panel**: stem import / split, chart per stem, swap and unison editing.
5. **Spotlight** rules on top of Band Battle.
6. **Online**: clock-sync relay server, rooms with codes and friend invites, event stream,
   backing band on disconnect.
7. **v3, VR DLC**: the semicircle stage in 3D / VR, OpenXR, hand-held paddles, DLC ownership.

## Open questions

- Can the same player keep a favourite stem (`keep` for one player only), or does fairness
  always win in Band Battle?
- How strongly should a missed stem drop out: fully silent, or only quieter, so the song never
  sounds broken?
- Crowd role during solos: worth it, or simply a rest for the others?
- Spotlight: base game special mode or part of a paid pack?
- How many launch songs need stems (and from where)?

---

## Earlier concept (2026-11-18, parked)

Status: concept, nothing built yet. Written 2026-11-18; coding starts in a few days, no rush.

Real live multiplayer, the way shooters do it: one authoritative server runs the game, every
player's paddle is in the same world, the server decides every catch. Not osu!-style "everyone
plays alone and compares scores".

### Scope

| Mode | Players | Where |
|---|---|---|
| **Rally**: rhythm tennis | 1v1 | base game |
| **Co-op Split**: one lane, two halves | 2 | base game |
| **Versus / Royale**: own lanes, live attacks | 2-16 | **party DLC** |

(Shared Lane and Relay from the first proposal are parked.)

Proposed build order: the netcode foundation together with **Co-op Split** (the easiest mode to
network, it proves sync and handoffs), then **Rally** (the signature mode), then the **party DLC**.


### Rally (1v1): rhythm tennis

You and your opponent stand at the two ends of the court; every ball you catch flies back to
them, aimed by you.

**View.** You are at the near end as now; the opponent's paddle is small at the far end, where
balls come from today. Balls now come *from their paddle*. Each client renders the court from
its own end (the server's world is mirrored for player 2).

**Rhythm stays king.** The song's chart decides *when* balls land: every ball still arrives on
a beat. A hit decides *where* it lands on the other side:
- where on the paddle you hit (edge = steeper angle),
- your timing (PERFECT = sharper angle and a faster-looking ball; GOOD = soft, central return),
- the paddle's movement at the hit (moving right curves it right).

The chart's note times are dealt out alternately: a ball you hit arrives at the opponent on
their next note time. Dense parts (drops) mean several balls in the air at once: multi-ball
rallies.

**Specials** (from the chart's note kinds):
- **SMASH**: power shot, lands near the edge of their side (hard to reach).
- **Comet**: a serve only a PERFECT can return; anything else is a point.
- **Eclipse**: your smash on an eclipse note turns their lights off for the next few balls.
- **Spike**: still dodged by whoever it flies at; touching it costs a point.
- **Chain**: a fast volley, both players trade quick light hits.
- **Slide**: you carry the ball along the paddle before releasing it (aim by where you let go).

**Scoring.** A ball you miss is a point for the opponent. Most points at the end of the song
wins; optional rule "first to 21". Ties: sudden death on the outro.

**Difficulty.** The chart sets the tempo, so both play the same difficulty (the room picks).
Handicap option: the weaker player's returns land more centrally.

**Netcode.** Landing times are fixed by the chart, so lag can't make a ball late. If the
opponent's hit reaches you 80 ms late, the client plays that ball's flight a little faster so it
still lands on the beat. Your own hits are predicted instantly and confirmed by the server.

**Open questions:** how much aim feels good without making rallies unwinnable; whether both
players should see each other's timing judgement; serve rules at the song start.


### Co-op Split (2): the SplitScreen mode

The lane is split down the middle. P1 covers the left half, P2 the right; one shared combo,
one shared life bar, one score.

- **Handoffs:** curve balls cross the middle mid-flight. The ball takes the colour of the half
  it will land in, so it's always clear who takes it.
- **Duet notes:** two balls at the same moment on both sides; a bonus if both catch (the seam
  lights up).
- **Seam chains:** chain balls zig-zag across the middle; you pass them back and forth.
- **Paddles stay on their side** (a soft wall at the seam), so there is no collision to network.
- **Fail:** the shared life bar empties; both players retry together.

**Charts.** Made automatically from the existing ones (each note goes to the half its x is in,
notes on the seam become handoffs), plus hand-placed duet moments per song. The level format
gets a `coop` chart per difficulty (optional; songs without one use the automatic split).

**Netcode.** The easiest mode: each player is alone on their half, latency only matters for
handoffs and duets (judged by the server from each player's own timing).


### Versus / Royale (2-16): party DLC

Everyone plays the song in their own lane; opponents show as live mini-lanes in the corners.

- **Attack meter:** perfect streaks charge it; a SMASH fires it.
- **Attacks** (existing mechanics): eclipse on their lane, extra spikes, a lane flip, 15 %
  speed-up for 4 bars, mirrored lane.
- **Warning:** every attack shows 1.5 s ahead on the target's lane; a full combo during the
  warning blocks it.
- **Fairness rule:** an attack can never make a ball uncatchable. The receiver's game places
  spikes and flips with the same checks the charts use (ball-free windows, off the path).
- **Versus (2-4):** highest accuracy wins (everyone picks their own difficulty).
- **Royale (up to 16):** the life bar is your health, last one standing wins. Attacks target the
  leader or a random player; knocked-out players watch and can send small "cheer" boosts.

**Netcode.** Light: nobody shares balls, the server relays scores, mini-lane paddles (10/s) and
attacks scheduled in song time.

**DLC model (proposal):** the host needs the DLC, guests join free (good for parties, and every
party advertises it). Ownership: Steam DLC on Steam, a tokigame.com purchase on the account
elsewhere. Open question: also allow local couch play (one PC, controllers) for real parties?


### Shared by all modes

- **Rooms:** 6-character code + friend invites (friends list already exists). Quick match
  later, when there are enough players.
- **Song pick:** host picks, or the room votes from 3 random songs. Everyone must have the song;
  the room shows download progress and waits.
- **Ready check**, then a synced countdown.
- **No pause.** Disconnect: 10 s to rejoin, then forfeit (Rally, Versus) or the partner plays on
  with a bot on the empty half (Co-op).
- **Emotes only, no text chat** (nothing to moderate).
- **Spectating** comes almost free: the server has the full state.
- **Results** per mode; Rally and Versus feed a rating later (Glicko-2).

### Technical plan

- **New repo** for the server (the user creates it). Rust, sharing the game's code for charts
  and timing (a shared crate, like `toki-level`).
- **Authoritative server**, 60 ticks per second; clients send input every frame and get state
  snapshots ~30 times per second.
- **Your own paddle moves instantly** (client-side prediction, corrected by the server);
  other paddles are smoothed (interpolation ~100 ms behind).
- **Catches are judged as the player saw them**: the server rewinds by that player's latency
  (lag compensation, like hit detection in shooters).
- **Shared song clock:** clients measure their clock offset to the server (several pings,
  median); the server announces "song starts at server time X"; everyone counts down to it.
  Song time is the timeline for everything (balls, attacks).
- **Transport:** UDP (a small reliable/unreliable channel layer, e.g. `renet` or QUIC). Room
  setup, auth and results over the existing HTTPS API.
- **Auth:** the existing tokigame.com session token, checked once when joining a room.
- **Hosting:** the existing server. The multiplayer port must bypass Cloudflare's proxy (it
  doesn't pass UDP): a separate DNS name without the proxy, or the IP for testing. One region
  (EU) to start.
- **Anti-cheat:** the server is authoritative for positions and catches, so the usual score
  cheats don't apply; input rate and paddle speed are validated.

### Milestones

1. Server skeleton: rooms, auth, clock sync, two paddles moving in sync (no song).
2. Co-op Split playable over the network on one song.
3. Rally prototype, then aim and specials tuning.
4. Lobby UI in the game (MULTIPLAYER tab, room screen, invites).
5. Versus / Royale (DLC) with attacks and mini-lanes; DLC ownership check.
