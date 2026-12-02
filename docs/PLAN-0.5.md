# Plan: flow, slow motion, mastery, levels, modifiers

Written 2026-12-02. What actually has to be done for ideas 4, 5, 6, 7, 8 and 12. Later (more
work): 9 ghosts and rivals, 10 weekly challenges, 11 automatic clips.

Proposed order: **0.4.4** = 4 + 5 + 12 (game only, no server work). **0.5.0** = 6 + 7 + 8
(progression; needs a few server changes, listed at the end).

---

## 4. No loading screen: from the menu straight into the level

Today: PLAY → `LoadThenPlay` (GET READY card, loading loop music, decodes the song) → `Game`
in `Phase::Ready` (press SPACE card) → play.

What exists already: the menu backdrop (`scenes/world.rs`) is a `Game::for_menu` of the song
being previewed, its decoded song is in `ctx.cached`, and since 0.4.3 hand-made themes stay in
it.

To do:
1. **Skip the loading when the song is already decoded:** PLAY with `ctx.cached(id)` builds the
   `Game` directly (`LoadThenPlay` stays for songs that aren't loaded yet, e.g. first launch).
2. **Fly-in transition (~0.6 s):** the menu UI slides out (the existing slide transition), the
   menu world's last frame scales from its place on the right to full screen and crossfades
   into the game's first frame; the game starts with the court rising in (`cam_intro`).
3. **Music:** the preview fades down with a short tape-stop / rewind sound, the song starts from
   its beginning (no gap, no loading loop).
4. **Ready:** the "press SPACE" prompt sits over the live world instead of a separate card
   (setting: start automatically after one bar).
5. Not loaded yet: keep loading, but over the world (no black card).

Files: `scenes/select/mod.rs` (PLAY), `scenes/game.rs` (`LoadThenPlay`, Ready phase),
`scenes/world.rs`, `app.rs` (transition). Effort: about a day.

## 5. Slow motion on perfect sections

Rule: a section (show.json part: build, drop, groove) with at least ~16 notes, all PERFECT →
when it ends: "PERFECT SECTION".

The music can't slow down (rhythm game), and the balls must stay playable, so:
1. **Tracking:** per section, count judgements; any non-PERFECT or miss clears the streak
   (`Game::apply`).
2. **The moment (~0.6 s):** the world and all effects run at 20 % speed (themes and `fx` get a
   time scale; the song clock and the balls keep real time), colours drain a little, a white
   edge flash, a short stamp + sound.
3. **Camera swing:** only when no ball lands in that window (the same check as the quick flips,
   `ball_free`); otherwise the moment plays without moving the camera.
4. **Themes:** a hook `Viz::on_perfect_section()` so a world can do its own thing (Definite: the
   blade flares, the drops freeze for a beat).
5. Respects REDUCE FLASHING; can be turned off in settings.

Files: `scenes/game.rs`, `fx.rs`, `scenes/visualizer.rs`, `scenes/definite.rs`,
`scenes/splitscreen.rs`, settings. Effort: half a day to a day.

## 12. Flow without menus

1. **Up next on the results:** a card "UP NEXT: <song>" (same difficulty), picked by: not
   played yet / similar BPM, genre, mood; ENTER plays it, NEXT still goes to song select. The
   next song decodes in the background while the results show, so it starts instantly.
2. **Instant retry everywhere:** hold R in the pause menu or the fail screen restarts at once
   (no card, no loading: the song is decoded).
3. **Play a list:** in a playlist or a genre, PLAY ALL plays the songs back to back; the
   results auto-advance after ~8 s unless the player touches anything.
4. **Random** button in song select (with the current filters).
5. Song select remembers difficulty and modifiers per song.

Files: `scenes/results.rs`, `scenes/game.rs` (pause / fail), `scenes/select/mod.rs`, a small
queue in `app.rs` / `Ctx`. Effort: about a day.

---

## 6. Mastery medals

Five medals per song and difficulty: **CLEAR, A, S, FULL COMBO, ALL PERFECT**.

Data: everything is already in the local scores (`settings::ScoreRecord`: grade, full_combo,
judgement counts → ALL PERFECT when great = good = miss = 0) and the online bests (grade,
fullCombo).
1. `mastery.rs`: medals per (song, difficulty) from local + online bests; totals; completion %.
2. **Song select:** each row shows the best medal per difficulty (the difficulty dots become
   medal icons); the song panel shows all medals of the selected difficulty.
3. **Results:** "NEW MEDAL" stamps (with sound) the first time each is earned.
4. **Collection page** (MORE → or the profile): completion % across all songs × 5 difficulties
   × 5 medals, counts per medal, the closest ones still open ("2 % to S on Definite HARD").
5. **Profile:** medal counts (own and friends').
6. Art: five small medal icons (drawn in code, or a set from you).

Server: profile stats already have sRanks and fullCombos; add allPerfects (and clears) for the
profile. Effort: 1.5 days.

## 7. Player level, XP and unlocks

**XP per run:** notes hit × difficulty factor (easy 1 … ultra 3) + bonuses: first clear, new best,
each new medal, full combo. Repeats of the same song give less after the third time a day
(no farming one song).
**Levels:** XP to the next level = 500 + 150 × level (level 10 after ~2 hours, 30 after ~15).

1. `progress.rs`: XP, level, history; stored locally (`profile.json`), synced to the account
   (server, see below) so it follows the player across computers.
2. **Results:** an XP bar that fills after the score, level-up fanfare and the item unlocked.
3. **Top bar:** level badge on the account island.
4. **Unlocks move from S-ranks to levels** (`cosmetics.rs`), and new things to unlock:
   - paddles and trails (exist: 5 + 3 styles; add a few),
   - **ball skins** (a style passed to the ball drawing),
   - **hit-sound packs** (the packs already exist in `sfx.rs`, now chosen freely),
   - **world variants**: alternate palettes for the hand-made worlds (Definite "white blade",
     SplitScreen "sunset"): a palette parameter in the themes,
   - titles under the player name ("DROP SURVIVOR" …).
5. **Customize screen** (MORE → CUSTOMIZE): a grid per category, locked items show the level
   they open at, a live preview.

Server: XP / level on the account (best computed server-side from submitted runs, so it can't be
edited locally), returned with the profile. Effort: 2–3 days + making the new items.

## 8. Modifiers that multiply the score

Existing (`Mods`): NO FAIL, AUTO, MIRROR, PRACTICE, HIDE UI.

New:
| mod | what | score |
|---|---|---|
| HIDDEN | balls fade out before they land | × 1.06 |
| FLASHLIGHT | only a circle around the paddle is lit (`gfx.darkness`, used by eclipses) | × 1.12 |
| SPEED UP | song at 125 % (the practice speed code, above 100 %) | × 1.15 |
| SUDDEN DEATH | one miss ends the run | × 1.00 (a challenge) |
| PERFECT ONLY | anything below PERFECT ends the run | × 1.00 |
| MIRROR | (exists) | × 1.00 |
| NO FAIL | (exists, not uploaded) | × 0.5 |

1. `Mods`: the new fields; the game logic for each (ball alpha, darkness light, playback rate,
   fail checks).
2. **Song select:** the mod chips row gets the new ones (keyboard shortcuts), the multiplier
   shown live.
3. **Results / share card:** the mods and the multiplier.
4. **Upload:** `ScoreSubmit` gets `mods` (e.g. `["hd","fl"]`); the score already includes the
   multiplier.

Server: accept `mods`, show them as tags on the leaderboards (one board; tags only). Effort:
2 days + the server field.

---

## Server changes (for the website)

1. Score submit: a `mods` list; leaderboards show it.
2. Profile: `allPerfects` and `clears` next to `sRanks` / `fullCombos`.
3. Account: `xp` and `level`, computed from submitted runs, returned with the profile.
