# Multiplayer (concept)

Status: concept, nothing built yet. Written 2026-11-18; coding starts in a few days, no rush.

Real live multiplayer, the way shooters do it: one authoritative server runs the game, every
player's paddle is in the same world, the server decides every catch. Not osu!-style "everyone
plays alone and compares scores".

## Scope

| Mode | Players | Where |
|---|---|---|
| **Rally**: rhythm tennis | 1v1 | base game |
| **Co-op Split**: one lane, two halves | 2 | base game |
| **Versus / Royale**: own lanes, live attacks | 2-16 | **party DLC** |

(Shared Lane and Relay from the first proposal are parked.)

Proposed build order: the netcode foundation together with **Co-op Split** (the easiest mode to
network, it proves sync and handoffs), then **Rally** (the signature mode), then the **party DLC**.

---

## Rally (1v1): rhythm tennis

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

---

## Co-op Split (2): the SplitScreen mode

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

---

## Versus / Royale (2-16): party DLC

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

---

## Shared by all modes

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

## Technical plan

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

## Milestones

1. Server skeleton: rooms, auth, clock sync, two paddles moving in sync (no song).
2. Co-op Split playable over the network on one song.
3. Rally prototype, then aim and specials tuning.
4. Lobby UI in the game (MULTIPLAYER tab, room screen, invites).
5. Versus / Royale (DLC) with attacks and mini-lanes; DLC ownership check.
