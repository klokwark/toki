//! Discord Rich Presence: what the player is doing in Toki, on their Discord profile
//! ("Playing Euphonia", the song, the difficulty, the time left, the grade).
//!
//! The game talks to the Discord app on the same computer over its local IPC (the classic Rich
//! Presence protocol): no network, no login, nothing secret. A worker thread owns the
//! connection; the main loop hands it what to show and never waits. Without Discord (not
//! installed, not running, closed mid-session) the worker tries again every 20 s and the game
//! carries on; the only trace is a log line.
//!
//! Each scene says what it is (`Scene::presence` -> `State`); `shown` turns that into the two
//! lines, timestamps and images Discord displays (pure, unit tested); `Presence::tick` sends a
//! change once it has settled, at most every few seconds (Discord takes about 5 updates per 20 s).

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::app::Ctx;
use crate::chart::Difficulty;
use crate::song::SongEntry;

/// The game's application in the Discord Developer Portal (its name there is what Discord shows
/// as "Playing …"; rename it to Euphonia in the portal). Public, not a secret.
pub const APP_ID: &str = "1573365911921107105";
/// The button under the activity.
const BUTTON: (&str, &str) = ("Get Euphonia", "https://tokigame.com");
/// Image keys uploaded in the Developer Portal (Rich Presence → Art Assets).
const LOGO: &str = "logo";
/// Discord cuts each line at 128 characters and refuses lines shorter than 2.
const MAX_LEN: usize = 128;
/// A change is sent once it has held this long (scrolling song select doesn't spam Discord).
const SETTLE: Duration = Duration::from_millis(900);
/// At most one update this often (Discord takes about 5 per 20 s).
const MIN_GAP: Duration = Duration::from_secs(4);
/// Timestamps closer than this count as the same (the song clock jitters a little each frame).
const TIME_SLACK_MS: i64 = 2000;
/// Without Discord: try to connect again this often.
const RETRY: Duration = Duration::from_secs(20);
/// While connected: send the activity again this often, which also notices a closed Discord.
const REFRESH: Duration = Duration::from_secs(30);

/// A song as presence shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct SongInfo {
    pub title: String,
    pub artist: String,
    /// Audio the player dropped in: never named.
    pub custom: bool,
}

/// What the player is doing, as a scene reports it.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Menus,
    PickingSong,
    /// `start` / `end`: unix ms of the song's start and end at the current speed; `end` is None
    /// while paused.
    Playing { song: SongInfo, diff: Difficulty, auto: bool, practice: bool, start: i64, end: Option<i64> },
    Results { song: SongInfo, grade: String, accuracy: f32, full_combo: bool, all_perfect: bool },
    Failed { song: SongInfo },
    Tutorial,
    /// The Song Builder or the Studio, with the level's song when there is one.
    Charting { song: Option<SongInfo> },
    Calibrating,
}

impl State {
    /// Scenes without their own `Scene::presence`, by name.
    pub fn for_scene(name: &str) -> Option<State> {
        Some(match name {
            "select" | "loading" => State::PickingSong,
            "calibrate" => State::Calibrating,
            "builder" | "studio" | "gamestudio" => State::Charting { song: None },
            _ => State::Menus,
        })
    }
}

/// What Discord displays.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// Line 1.
    pub details: String,
    /// Line 2.
    pub state: Option<String>,
    /// Unix ms: Discord counts up from `start`, or down to `end` when there is one.
    pub start: Option<i64>,
    pub end: Option<i64>,
    /// Small image key and its tooltip.
    pub small: Option<(&'static str, String)>,
}

impl Shown {
    /// The same activity, give or take the song clock's jitter.
    fn same(&self, o: &Shown) -> bool {
        let near = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() <= TIME_SLACK_MS,
            (None, None) => true,
            _ => false,
        };
        self.details == o.details && self.state == o.state && self.small == o.small && near(self.start, o.start) && near(self.end, o.end)
    }
}

/// Builds and private test / beta builds: song names stay out of Discord. Test builds and the
/// playtest build carry unreleased content; so may anything on the beta channel.
pub fn private_build(s: &crate::settings::Settings) -> bool {
    crate::testbuild::ACTIVE || cfg!(feature = "playtest") || env!("CARGO_PKG_VERSION").contains('-') || s.update_beta
}

/// A song for presence. Custom = the player's own audio: not bundled, not a level package, not
/// a published player map and not in tokigame.com's catalog. When the catalog hasn't loaded, a
/// downloaded song counts as custom too (the safe way round: it's only left unnamed).
pub fn song(ctx: &Ctx, e: &SongEntry) -> SongInfo {
    let official = e.pkg.is_some() || e.player || ctx.online.studio_song(&e.id).is_some() || !e.dir.starts_with(&ctx.lib.user_root);
    SongInfo { title: e.meta.title.clone(), artist: e.meta.artist.clone(), custom: !official }
}

/// Unix time in ms.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// "EXPERT" -> "Expert".
fn diff_name(d: Difficulty) -> String {
    let n = d.name();
    let mut s = n[..1].to_string();
    s.push_str(&n[1..].to_lowercase());
    s
}

/// A line Discord accepts: at most 128 characters (cut with an ellipsis), at least 2.
fn line(s: &str) -> String {
    let s = s.trim();
    let mut out: String = if s.chars().count() > MAX_LEN { s.chars().take(MAX_LEN - 1).collect::<String>().trim_end().to_string() + "…" } else { s.to_string() };
    while out.chars().count() < 2 {
        out.push('·');
    }
    out
}

/// "Artist - Title", or just the title.
fn song_line(s: &SongInfo) -> String {
    if s.custom {
        "A custom song".into()
    } else if s.artist.trim().is_empty() {
        line(&s.title)
    } else {
        line(&format!("{} - {}", s.artist.trim(), s.title.trim()))
    }
}

/// The activity for `st`. `private`: a test / beta build (no song names). `session`: when the
/// game started (unix ms), the timer for scenes without a song.
pub fn shown(st: &State, private: bool, session: i64) -> Shown {
    let plain = |details: &str, state: Option<&str>| Shown { details: line(details), state: state.map(line), start: Some(session), end: None, small: None };
    if private {
        // Only "Playtesting" and the scene.
        let what = match st {
            State::Menus => "In the menus",
            State::PickingSong => "Picking a song",
            State::Playing { .. } => "In a song",
            State::Results { .. } | State::Failed { .. } => "Checking the results",
            State::Tutorial => "Learning the ropes",
            State::Charting { .. } => "Charting a level",
            State::Calibrating => "Calibrating",
        };
        let mut s = plain("Playtesting", Some(what));
        match st {
            State::Playing { start, end, .. } => {
                (s.start, s.end) = (Some(*start), *end);
                s.small = Some(("lightshow", "In a song".into()));
            }
            State::Charting { .. } => s.small = Some(("editor", "Euphonia Studio".into())),
            _ => {}
        }
        return s;
    }
    match st {
        State::Menus => plain("In the menus", None),
        State::PickingSong => plain("Picking a song", None),
        State::Tutorial => plain("Learning the ropes", None),
        State::Calibrating => plain("Calibrating", None),
        State::Charting { song } => {
            let title = song.as_ref().filter(|s| !s.custom).map(|s| s.title.clone());
            let mut s = plain("Charting a level", title.as_deref());
            s.small = Some(("editor", "Euphonia Studio".into()));
            s
        }
        State::Playing { song, diff, auto, practice, start, end } => {
            let mut mode = format!("{} Mode", diff_name(*diff));
            if *practice {
                mode.push_str(" - Practice");
            }
            // AUTO (the bot) isn't shown: the profile says what you play, not who's at the keys.
            let _ = auto;
            Shown { details: song_line(song), state: Some(line(&mode)), start: Some(*start), end: *end, small: Some(("lightshow", diff_name(*diff))) }
        }
        State::Results { song, grade, accuracy, full_combo, all_perfect } => {
            let pct = (accuracy * 100.0).clamp(0.0, 100.0);
            let pct = if pct >= 99.995 { "100".to_string() } else { format!("{pct:.2}") };
            let mut st = format!("{grade} · {pct}%");
            let small = if *all_perfect {
                st.push_str(" · All Perfect");
                Some(("all_perfect", "All Perfect".to_string()))
            } else if *full_combo {
                st.push_str(" · Full Combo");
                Some(("full_combo", "Full Combo".to_string()))
            } else {
                rank_image(grade).map(|k| (k, format!("Grade {grade}")))
            };
            Shown { details: song_line(song), state: Some(line(&st)), start: Some(session), end: None, small }
        }
        State::Failed { song } => Shown { details: song_line(song), state: Some(line("Failed · one more run?")), start: Some(session), end: None, small: Some(("rank_f", "Failed".into())) },
    }
}

/// `rank_ss` … `rank_f` for a grade letter.
fn rank_image(grade: &str) -> Option<&'static str> {
    Some(match grade.trim().to_uppercase().as_str() {
        "SS" => "rank_ss",
        "S" => "rank_s",
        "A" => "rank_a",
        "B" => "rank_b",
        "C" => "rank_c",
        "D" => "rank_d",
        "F" => "rank_f",
        _ => return None,
    })
}

// ====================================================================== the worker

enum Msg {
    Show(Box<Shown>),
    Clear,
    /// Clear and disconnect, then answer.
    Quit(Sender<()>),
}

/// The main loop's side: decides when to tell the worker (which starts on first use).
pub struct Presence {
    tx: Option<Sender<Msg>>,
    /// What the worker was last told (None: nothing shown).
    sent: Option<Shown>,
    /// A change waiting to settle: the activity (None = clear) and since when.
    want: Option<(Option<Shown>, Instant)>,
    last_send: Option<Instant>,
    /// When the game started (unix ms): the timer outside songs.
    session: i64,
}

impl Default for Presence {
    fn default() -> Self {
        Presence::new()
    }
}

impl Presence {
    pub fn new() -> Presence {
        Presence { tx: None, sent: None, want: None, last_send: None, session: now_ms() }
    }

    /// Every frame: the current scene's state, the "Show activity on Discord" setting and
    /// whether this is a private build.
    pub fn tick(&mut self, state: Option<State>, enabled: bool, private: bool) {
        if !enabled {
            // Turned off: clear right away.
            self.want = None;
            if self.sent.take().is_some() {
                self.send(Msg::Clear);
            }
            return;
        }
        let target = state.map(|s| shown(&s, private, self.session));
        let same = |a: &Option<Shown>, b: &Option<Shown>| match (a, b) {
            (Some(a), Some(b)) => a.same(b),
            (None, None) => true,
            _ => false,
        };
        if same(&target, &self.sent) {
            self.want = None;
            return;
        }
        let now = Instant::now();
        match &self.want {
            Some((w, _)) if same(w, &target) => {}
            _ => self.want = Some((target, now)),
        }
        let Some((w, since)) = &self.want else { return };
        let settled = now.duration_since(*since) >= SETTLE;
        let allowed = self.last_send.is_none_or(|t| now.duration_since(t) >= MIN_GAP);
        if settled && allowed {
            let w = w.clone();
            self.want = None;
            self.last_send = Some(now);
            self.send(match &w {
                Some(s) => Msg::Show(Box::new(s.clone())),
                None => Msg::Clear,
            });
            self.sent = w;
        }
    }

    fn send(&mut self, m: Msg) {
        if self.tx.is_none() {
            self.tx = spawn();
        }
        if let Some(tx) = &self.tx {
            if tx.send(m).is_err() {
                self.tx = None;
            }
        }
    }

    /// The game is quitting: clear the activity (waits at most a moment).
    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let (ack_tx, ack_rx) = channel();
            if tx.send(Msg::Quit(ack_tx)).is_ok() {
                let _ = ack_rx.recv_timeout(Duration::from_millis(400));
            }
        }
    }
}

#[cfg(target_os = "android")]
fn spawn() -> Option<Sender<Msg>> {
    None
}

#[cfg(not(target_os = "android"))]
fn spawn() -> Option<Sender<Msg>> {
    let (tx, rx) = channel();
    std::thread::Builder::new().name("discord-presence".into()).spawn(move || worker(rx)).ok()?;
    Some(tx)
}

#[cfg(not(target_os = "android"))]
fn activity(s: &Shown) -> discord_rich_presence::activity::Activity<'_> {
    use discord_rich_presence::activity::{Activity, ActivityType, Assets, Button, Timestamps};
    let mut a = Activity::new().activity_type(ActivityType::Playing).details(s.details.as_str());
    if let Some(st) = &s.state {
        a = a.state(st.as_str());
    }
    if s.start.is_some() || s.end.is_some() {
        let mut ts = Timestamps::new();
        if let Some(t) = s.start {
            ts = ts.start(t);
        }
        if let Some(t) = s.end {
            ts = ts.end(t);
        }
        a = a.timestamps(ts);
    }
    let mut assets = Assets::new().large_image(LOGO).large_text("Euphonia");
    if let Some((key, text)) = &s.small {
        assets = assets.small_image(*key).small_text(text.as_str());
    }
    a.assets(assets).buttons(vec![Button::new(BUTTON.0, BUTTON.1)])
}

/// Owns the IPC client. Keeps the latest activity and (re)sends it whenever it changes, after a
/// reconnect, and every `REFRESH` while connected.
#[cfg(not(target_os = "android"))]
fn worker(rx: Receiver<Msg>) {
    use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
    let mut client: Option<DiscordIpcClient> = None;
    let mut want: Option<Shown> = None;
    // Discord hasn't seen `want` yet.
    let mut dirty = false;
    let mut next_try = Instant::now();
    let mut last_sent = Instant::now();
    let mut said_missing = false;
    loop {
        let now = Instant::now();
        let wait = match (&client, dirty || want.is_some()) {
            (None, true) => next_try.saturating_duration_since(now),
            (Some(_), true) if want.is_some() => (last_sent + REFRESH).saturating_duration_since(now),
            _ => Duration::from_secs(3600),
        };
        let mut msgs = Vec::new();
        match rx.recv_timeout(wait.max(Duration::from_millis(10))) {
            Ok(m) => msgs.push(m),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => msgs.push(Msg::Quit(channel().0)),
        }
        while let Ok(m) = rx.try_recv() {
            msgs.push(m);
        }
        for m in msgs {
            match m {
                Msg::Show(s) => {
                    want = Some(*s);
                    dirty = true;
                }
                Msg::Clear => {
                    want = None;
                    dirty = true;
                }
                Msg::Quit(ack) => {
                    if let Some(c) = client.as_mut() {
                        let _ = c.clear_activity();
                        let _ = c.close();
                    }
                    let _ = ack.send(());
                    return;
                }
            }
        }
        let now = Instant::now();
        let refresh = client.is_some() && want.is_some() && now.duration_since(last_sent) >= REFRESH;
        if !dirty && !refresh {
            continue;
        }
        if client.is_none() {
            if want.is_none() {
                // Nothing to clear without a connection.
                dirty = false;
                continue;
            }
            if now < next_try {
                continue;
            }
            let mut c = DiscordIpcClient::new(APP_ID);
            if c.connect().is_err() {
                if !said_missing {
                    elog!("[discord] Discord isn't running; trying again every {} s", RETRY.as_secs());
                    said_missing = true;
                }
                next_try = now + RETRY;
                continue;
            }
            elog!("[discord] connected");
            said_missing = false;
            client = Some(c);
        }
        let Some(c) = client.as_mut() else { continue };
        let r = match &want {
            Some(s) => c.set_activity(activity(s)),
            None => c.clear_activity(),
        };
        last_sent = Instant::now();
        match r {
            Ok(()) => dirty = false,
            Err(e) => {
                elog!("[discord] lost the connection ({e}); trying again every {} s", RETRY.as_secs());
                let _ = c.close();
                client = None;
                // Send it again once Discord is back.
                dirty = want.is_some();
                next_try = Instant::now() + RETRY;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(custom: bool) -> SongInfo {
        SongInfo { title: "SplitScreen".into(), artist: "South Arcade".into(), custom }
    }

    const S: i64 = 1_700_000_000_000;

    #[test]
    fn menus_and_simple_scenes() {
        for (name, details) in [("title", "In the menus"), ("settings", "In the menus"), ("select", "Picking a song"), ("loading", "Picking a song"), ("calibrate", "Calibrating")] {
            let s = shown(&State::for_scene(name).unwrap(), false, S);
            assert_eq!(s.details, details, "{name}");
            assert_eq!((s.state, s.start, s.end, s.small), (None, Some(S), None, None), "{name}");
        }
        let t = shown(&State::Tutorial, false, S);
        assert_eq!((t.details.as_str(), t.state), ("Learning the ropes", None));
    }

    #[test]
    fn playing_shows_song_mode_and_countdown() {
        let st = State::Playing { song: song(false), diff: Difficulty::Easy, auto: true, practice: false, start: S, end: Some(S + 90_000) };
        let s = shown(&st, false, 0);
        assert_eq!(s.details, "South Arcade - SplitScreen");
        assert_eq!(s.state.as_deref(), Some("Easy Mode"));
        assert_eq!((s.start, s.end), (Some(S), Some(S + 90_000)));
        assert_eq!(s.small, Some(("lightshow", "Easy".to_string())));
        // Paused: no end, the start stays.
        let paused = State::Playing { song: song(false), diff: Difficulty::Ultra, auto: false, practice: true, start: S, end: None };
        let p = shown(&paused, false, 0);
        assert_eq!(p.state.as_deref(), Some("Ultra Mode - Practice"));
        assert_eq!((p.start, p.end), (Some(S), None));
    }

    #[test]
    fn custom_songs_are_never_named() {
        let st = State::Playing { song: song(true), diff: Difficulty::Hard, auto: false, practice: false, start: S, end: None };
        let s = shown(&st, false, 0);
        assert_eq!(s.details, "A custom song");
        assert!(!format!("{s:?}").contains("SplitScreen") && !format!("{s:?}").contains("South Arcade"));
        let r = shown(&State::Results { song: song(true), grade: "A".into(), accuracy: 0.9, full_combo: false, all_perfect: false }, false, S);
        assert_eq!(r.details, "A custom song");
        let c = shown(&State::Charting { song: Some(song(true)) }, false, S);
        assert_eq!((c.details.as_str(), c.state), ("Charting a level", None));
        let c = shown(&State::Charting { song: Some(song(false)) }, false, S);
        assert_eq!(c.state.as_deref(), Some("SplitScreen"));
        assert_eq!(c.small.map(|s| s.0), Some("editor"));
    }

    #[test]
    fn private_builds_only_say_playtesting() {
        let all = [
            State::Menus,
            State::PickingSong,
            State::Playing { song: song(false), diff: Difficulty::Expert, auto: false, practice: false, start: S, end: Some(S + 1) },
            State::Results { song: song(false), grade: "S".into(), accuracy: 0.97, full_combo: true, all_perfect: false },
            State::Failed { song: song(false) },
            State::Tutorial,
            State::Charting { song: Some(song(false)) },
            State::Calibrating,
        ];
        for st in &all {
            let s = shown(st, true, S);
            assert_eq!(s.details, "Playtesting");
            let dump = format!("{s:?}");
            assert!(!dump.contains("SplitScreen") && !dump.contains("South Arcade"), "{dump}");
            assert!(s.state.is_some());
        }
        // The song timer still runs.
        assert_eq!(shown(&all[2], true, S).end, Some(S + 1));
    }

    #[test]
    fn grades_pick_their_images() {
        for (g, key) in [("SS", "rank_ss"), ("S", "rank_s"), ("A", "rank_a"), ("B", "rank_b"), ("C", "rank_c"), ("D", "rank_d"), ("F", "rank_f")] {
            let r = shown(&State::Results { song: song(false), grade: g.into(), accuracy: 0.8123, full_combo: false, all_perfect: false }, false, S);
            assert_eq!(r.small, Some((key, format!("Grade {g}"))));
            assert_eq!(r.state.as_deref(), Some(format!("{g} · 81.23%").as_str()));
        }
        let fc = shown(&State::Results { song: song(false), grade: "S".into(), accuracy: 0.991, full_combo: true, all_perfect: false }, false, S);
        assert_eq!(fc.state.as_deref(), Some("S · 99.10% · Full Combo"));
        assert_eq!(fc.small.map(|s| s.0), Some("full_combo"));
        let ap = shown(&State::Results { song: song(false), grade: "SS".into(), accuracy: 1.0, full_combo: true, all_perfect: true }, false, S);
        assert_eq!(ap.state.as_deref(), Some("SS · 100% · All Perfect"));
        assert_eq!(ap.small.map(|s| s.0), Some("all_perfect"));
        let failed = shown(&State::Failed { song: song(false) }, false, S);
        assert_eq!(failed.state.as_deref(), Some("Failed · one more run?"));
        assert_eq!(failed.small.map(|s| s.0), Some("rank_f"));
    }

    #[test]
    fn lines_fit_discord() {
        let long = SongInfo { title: "x".repeat(300), artist: "Somebody".into(), custom: false };
        let s = shown(&State::Playing { song: long, diff: Difficulty::Normal, auto: false, practice: false, start: S, end: None }, false, 0);
        assert_eq!(s.details.chars().count(), MAX_LEN);
        assert!(s.details.ends_with('…'));
        let short = SongInfo { title: "X".into(), artist: String::new(), custom: false };
        let s = shown(&State::Playing { song: short, diff: Difficulty::Normal, auto: false, practice: false, start: S, end: None }, false, 0);
        assert!(s.details.chars().count() >= 2);
        // Multi-byte titles cut on character boundaries.
        let wide = SongInfo { title: "ä".repeat(200), artist: "ö".into(), custom: false };
        let s = shown(&State::Playing { song: wide, diff: Difficulty::Normal, auto: false, practice: false, start: S, end: None }, false, 0);
        assert_eq!(s.details.chars().count(), MAX_LEN);
    }

    #[test]
    fn clock_jitter_is_not_a_change() {
        let a = shown(&State::Playing { song: song(false), diff: Difficulty::Hard, auto: false, practice: false, start: S, end: Some(S + 60_000) }, false, 0);
        let mut b = a.clone();
        (b.start, b.end) = (Some(S + 400), Some(S + 60_400));
        assert!(a.same(&b));
        b.end = None;
        assert!(!a.same(&b));
    }

    #[test]
    fn the_activity_has_logo_button_and_type() {
        let s = shown(&State::Playing { song: song(false), diff: Difficulty::Hard, auto: false, practice: false, start: S, end: Some(S + 5) }, false, 0);
        let v = serde_json::to_value(activity(&s)).unwrap();
        assert_eq!(v["type"], 0);
        assert_eq!(v["details"], "South Arcade - SplitScreen");
        assert_eq!(v["assets"]["large_image"], "logo");
        assert_eq!(v["assets"]["large_text"], "Euphonia");
        assert_eq!(v["assets"]["small_image"], "lightshow");
        assert_eq!(v["timestamps"]["end"], S + 5);
        assert_eq!(v["buttons"][0]["label"], "Get Euphonia");
        assert_eq!(v["buttons"][0]["url"], "https://tokigame.com");
    }

    #[test]
    fn turning_it_off_clears() {
        let mut p = Presence::new();
        p.sent = Some(shown(&State::Menus, false, 0));
        p.tick(Some(State::Menus), false, false);
        assert!(p.sent.is_none() && p.want.is_none());
    }
}
