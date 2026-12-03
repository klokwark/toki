# Changelog

Every version up to 1.0 is codename **Zarya** (заря, "dawn"). The release version, **1.0, is
codename Aioli**, after Jannik's horse.

## 0.4.6 "Zarya"

- **ULTRA has its own leaderboard.** ULTRA scores are uploaded now; song select's BEST card and
  the SCORES drawer show the ULTRA board when ULTRA is selected, and ULTRA S-ranks count
  towards unlocking styles.
- **Levels you open go to PLAYER MAPS.** A `.toki` you open with the game or drop on the window
  is listed with the player maps instead of the official songs (a level the official catalog
  has stays official). Open one you added with 0.4.5 or older again to move it over. Scores on
  these levels stay on your device.

## 0.4.5 "Zarya"

- **Toki is now Euphonia.** New name, new logo ("Hit": a pink ball above a tilted paddle) in the
  menus, on the boot screen and as the app icon on macOS, Windows and Android.
- **Updating keeps working:** the update from an older Toki installs Euphonia.app /
  Euphonia.exe and replaces Toki.app (macOS) in place. Your songs, scores, settings and login
  move from the old Toki data folder to the new Euphonia one on the first start; result cards
  now go to `Pictures/Euphonia`.
- **`euphonia://` links:** the website's "Play in Euphonia" buttons start the game, or bring it
  to the front if it's already running (macOS and Windows).
- `.toki` level files keep their name and open as before.
- Claude in the Studio: the MCP server is now called `euphonia` (the Claude Desktop setup
  replaces the old `toki` entry).

## 0.4.4 "Zarya"

- **Straight into the level:** PLAY no longer shows a loading card when the song is ready.
  The menu warps into the level, the preview keeps playing muffled, and the start prompt is a
  slim strip at the bottom with the song's world live behind it.
- **PERFECT SECTION:** finish a build, drop or groove (16+ notes) with nothing below PERFECT
  and the world slows down and pales for a moment (the song and the balls don't), with a
  stamp, a sound and a small camera swing when no ball is coming; Definite's blade flares.
- **Up next:** the results suggest the next song (one you haven't played on this difficulty,
  close in tempo), already loaded in the background: ENTER plays it.
- **R** restarts right away from the pause menu and the fail screen.
- **F2** in song select picks a random song from the list.
- **PLAY ALL** (or Ctrl+Enter) in song select plays the list from the selected song on (a
  playlist, a genre, a search…); the results show "UP NEXT · 4 / 7" and move on by themselves
  after 8 seconds unless you touch anything.
- **Volume sliders are faders now** (logarithmic: half way sounds half as loud, not almost
  as loud); your old settings are converted so nothing gets quieter or louder.
- **Menu music:** always a loop (the song never runs on, and never moves on to another song by
  itself); the top bar's progress follows the loop exactly; PAUSE stays paused.
- **Results** play the song's loop.
- **Credits:** updated.
- **Each song remembers** the difficulty and modifiers (No Fail, Mirror, Practice) it was last
  played with.

## 0.4.3 "Zarya"

- **Level scripts:** a `.toki` level can carry Rust, compiled to WebAssembly, that draws its
  decorations (behind the court and in front of it), reading the music and the game. It only
  runs when both Toki script keys signed it, in a sandbox with no files or network; otherwise
  the level plays without its decorations. Kit, example and how-to: `level-scripts/`,
  docs/SCRIPTS.md; `toki --sign-script` signs.

- **New results screen:** the grade on a tall plate at the left (it floods with the grade's
  colour when it lands), the score, an accuracy bar with the B / A / S marks and one judgement
  bar on the right, the run's mods next to the difficulty, and a performance graph across the
  song (misses marked, a failed run stops where it ended).
- **New song: Definite by Nasko** (CC BY 3.0), with its own 3D world: a blade of dark metal in a
  lake of red, a light burst behind it, liquid drops that hang still in the intro, swirl into a
  vortex on the builds, freeze on the bar before each drop and explode on the drop; hard camera
  cuts in the drops, bullet time in the breakdown, shards rising out of the lake and lasers in
  the last drop. Hand-made charts on all five difficulties (levels 3 · 7 · 10 · 12 · 15).
- **Credits** list each song's licence line.
- The main menu's backdrop keeps a song's own world (Definite, SplitScreen) instead of the
  plain level look.
- **Results have sound again:** whooshes as it slides in, ticks while the score counts up, a
  click per judgement, the grade's impact, and a sting when the worldwide rank comes back.

## 0.4.2 "Zarya"

- **MORE opens a menu on the right** (Settings, Tutorial, Credits, Quit) instead of swapping the
  bottom row; click anywhere else, Esc or ← closes it.
- **Results and Friends in the new look:** thin type, slanted plates, colour lines.
- **Discord** no longer says "Auto" when the bot plays.

## 0.4.1 "Zarya"

- **A new look, everywhere:** dark slanted plates with big thin titles, diamonds, and one font
  for the whole game (Exo 2). Things snap in one after the other, lean out under the mouse and
  click when you press them, with new menu sounds throughout.
- **The menus play the level:** behind the main menu the world of the song that's playing runs
  live, in time with the music, and the view drifts with your mouse. Song select shows the
  selected song's world as you browse.
- **New main menu:** PLAY, BUILDER, FRIENDS, MORE (settings, tutorial, credits, quit), the last
  song one click away, the newest song in the corner, and a new top bar with the menu music,
  friends, settings and your account.
- **PLAY opens its own menu:** Official songs, Player songs (fetched fresh, with their covers),
  and Multiplayer, coming soon™.
- **Player songs:** pick one to hear it before downloading; PLAY downloads it and starts it.
  Published songs now go up as encrypted level packages.
- **First-time setup:** language, account, speakers or headphones (pick the output device,
  switch without restarting), mouse sensitivity, timing, Discord, tutorial. Every install runs
  it once with this update.
- **Play as a guest:** no login needed. Guests download and play everything; leaderboards,
  friends and publishing need an account. Toki no longer asks macOS for Keychain access.
- **Eight languages:** English, Deutsch, Русский, Français, Español, Polski, Türkçe, 日本語.
- **Credits** play as animated pages and stop at the end.
- **The Mac app is much smaller:** it leaves out lyric detection (Windows keeps it).
- **Fixed:** the system cursor stayed hidden over the title bar and file dialogs while Toki was
  focused.

## 0.4.0 "Zarya"

- **Settings, rebuilt like osu!:** one scrolling list with an icon rail, sections and
  subsections, an icon and a short explanation on every row, and search (Ctrl+F or just type).
  New: what the game does in the background (muffle, then mute after 10 s by default), pause
  when you Alt+Tab out of a song, and a proper fullscreen on Windows (borderless, on the screen
  the window is on, and back to the same window size and place when you leave it).
- **The Song Builder is a song explorer:** places on the left (the library, Studio songs, your
  imports, player maps, level packages, hand-made and auto-generated charts, genres), a details
  or large-icons view with sortable columns and search, a details pane with every action, a
  right-click menu and full keyboard and controller control. TOKI STUDIO boots up first. It
  stays silent until you press Play in the Studio.
- **The editor is matte black** instead of indigo.
- **Opening a .toki while Toki is running** hands it to the running game: no second copy, no
  loading screen. Levels you open always come in with their song.
- **Discord** shows what you're playing: the song, the difficulty, the time left and your
  grade. Turn it off in Settings → Account. Songs you added yourself are never named.
- **Automatic lyric timing (Whisper) is in every build** now.
- The photosensitivity warning always plays in full.

## 0.3.8

**New since 0.3.6**

- Level files (`.toki`): double-click one to add it to Toki (macOS and Windows), or drop it on
  the window. Levels that can't be played show up greyed out with the reason: made for a newer
  Toki, invalid signature (not an official level), or damaged.
- Start-up intro: photosensitivity warning, mouse and headphones cards.
- Song select: backdrops for the big songs; levels you can't open yet are listed with a lock.
- Pause menu: master, music and effects volume; SETTINGS opens the full Settings screen.
- Log in straight from Friends and the scores drawer.
- Key and button prompts and the cursor from Kenney's packs; the cursor follows the system size.
- Crisper grade letters and a cleaner clear screen.
- The same layout on a 13" laptop as on a big monitor.
- Sound effects are off for now, except the menu scroll tick.

## 0.3.8-test.1

A test build for testers. Please don't share it, stream it or post clips from it.

**Only in this test build**

- Like That, She Likes a Boy and South Arcade (SplitScreen) are left out, as level files too.
- A watermark in the bottom right shows the version and who is logged in.
- No screenshots or recordings: the results screen has no SAVE CARD, and the game asks Windows
  and macOS to keep its window out of screen captures.
- Updates come only from test builds (pre-releases); it won't update itself to a normal release.

**New since 0.3.6**

- Level files (`.toki`): double-click one to add it to Toki (macOS and Windows), or drop it on
  the window. Levels that can't be played show up greyed out with the reason: made for a newer
  Toki, invalid signature (not an official level), or damaged.
- Start-up intro: photosensitivity warning, mouse and headphones cards.
- Song select: backdrops for the big songs; levels you can't open yet are listed with a lock.
- Pause menu: master, music and effects volume; SETTINGS opens the full Settings screen.
- Log in straight from Friends and the scores drawer.
- Key and button prompts and the cursor from Kenney's packs; the cursor follows the system size.
- Crisper grade letters and a cleaner clear screen.
- The same layout on a 13" laptop as on a big monitor.
- Sound effects are off for now, except the menu scroll tick.

## 0.3.7-test.1

A test build for testers. Please don't share it, stream it or post clips from it.

**Only in this test build**

- Like That, She Likes a Boy and South Arcade (SplitScreen) are left out.
- A watermark in the bottom right shows the version and who is logged in.
- No screenshots or recordings: the results screen has no SAVE CARD, and the game asks Windows
  and macOS to keep its window out of screen captures.
- Updates come only from test builds (pre-releases); it won't update itself to a normal release.

**New since 0.3.6**

- Start-up intro: photosensitivity warning, mouse and headphones cards.
- Song select: backdrops for the big songs; levels you can't open yet are listed with a lock.
- Levels can come as `.toki` packages (one encrypted file per level, playable offline).
- Pause menu: master, music and effects volume; SETTINGS opens the full Settings screen.
- Log in straight from Friends and the scores drawer.
- Key and button prompts and the cursor from Kenney's packs; the cursor follows the system size.
- Crisper grade letters and a cleaner clear screen.
- The same layout on a 13" laptop as on a big monitor.
- Sound effects are off for now, except the menu scroll tick.
