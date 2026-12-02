//! Persistent settings and high scores (stored in the user data dir).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::song::data_dir;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub master_volume: f32,
    pub music_volume: f32,
    pub sfx_volume: f32,
    /// The volume sliders are faders (dB taper, `audio::fader`); older settings stored linear
    /// gains and are converted once on load.
    pub fader_volumes: bool,
    pub hit_sounds: bool,
    /// Positive = notes are judged later (use when hits feel early).
    pub audio_offset_ms: f32,
    /// Ball approach speed multiplier.
    pub note_speed: f32,
    pub mouse_sensitivity: f32,
    pub fullscreen: bool,
    pub high_dpi: bool,
    pub bloom: bool,
    /// 0 = low, 1 = medium, 2 = high
    pub effects: u8,
    pub screen_shake: f32,
    pub chromatic: bool,
    pub show_fps: bool,
    pub background_dim: f32,
    pub last_song: Option<String>,
    pub last_difficulty: usize,
    /// Per song: the difficulty and modifiers it was last played with (song select restores them).
    pub song_prefs: HashMap<String, SongPref>,
    pub first_run: bool,
    /// Logo variant (0..3).
    pub logo: usize,
    /// Max height of the effects layer (720 / 900 / 1080 / 1440); UI is always native.
    pub render_cap: u32,
    /// Legacy MSAA field (ignored for the effects layer: too slow on integrated GPUs).
    pub msaa: u32,
    /// Smooth edges: FXAA on the effects layer + 4x MSAA on the crisp UI layer.
    pub antialias: bool,
    /// Background video used when a song has none of its own (path), and how much to darken it.
    pub video_bg: Option<String>,
    pub video_dim: f32,
    /// Play song background videos at all.
    pub videos: bool,
    /// Player name of the last tokigame.com login (shown while offline; never the token).
    pub account_name: Option<String>,
    /// Smash timing meter above the life bar.
    pub hit_error_bar: bool,
    /// Recent runs' average smash timing (ms, + = late) and press count (offset suggestion).
    pub offset_runs: Vec<(f32, u32)>,
    /// Softer flashes, no strobes or white impact frames (photosensitivity).
    pub reduce_flashing: bool,
    /// Phones held sideways: the paddle slider on the right half (BOUNCE button left) instead
    /// of the left half (mobile.rs).
    pub slider_right: bool,
    /// Controller rumble (Windows / Linux; macOS has no force feedback for gamepads).
    pub rumble: bool,
    /// Controller stick: centre dead zone, and how far the stick must go to reach the edge.
    pub pad_deadzone: f32,
    pub pad_reach: f32,
    /// Paddle / trail style ids (see cosmetics.rs), used once unlocked.
    pub paddle_style: String,
    pub trail_style: String,
    /// Keyboard bindings: action -> key names (see keybinds.rs). Missing = defaults.
    pub keys: std::collections::HashMap<String, Vec<String>>,
    /// The controller tutorial was offered (asked once, when a controller first shows up).
    pub pad_tutorial_asked: bool,
    /// Look for game updates on start and every few hours.
    pub update_auto_check: bool,
    /// Also offer pre-releases (beta channel).
    pub update_beta: bool,
    /// Show what you're doing in Toki on your Discord profile (Rich Presence).
    pub discord_presence: bool,
    /// "SKIP THIS VERSION" on the update banner.
    pub update_skip: Option<String>,
    /// 0.3.2's SORT chip index (read once to migrate to `select_sort_key`).
    pub select_sort: usize,
    /// Song select SORT chip ("default", "az", "artist", "bpm", "length", "newest").
    pub select_sort_key: String,
    /// Hit-sound pack (an id of `sfx::HIT_PACKS`; unknown ids play "toki").
    pub hit_pack: String,
    /// Play with the HUD hidden (the HIDE UI button on the start screen; H while playing).
    pub hide_hud: bool,
    /// What the game sounds like while its window is in the background (`background_audio_names`):
    /// 0 keeps playing, 1 muffles the music, 2 muffles it and mutes the game after
    /// `BACKGROUND_MUTE_AFTER` seconds, 3 mutes right away.
    pub background_audio: u8,
    /// Switching to another window (Alt+Tab, Cmd+Tab) during a song pauses it.
    pub pause_on_blur: bool,
    /// The game's language (src/i18n.rs): a code like "de", or "" for the system's language.
    pub language: String,
    /// The first-run setup (scenes/onboarding.rs) is done. Missing in older settings files, so
    /// every install goes through it once after updating.
    pub onboarded: bool,
    /// The sound output by device name (audio.rs `output_devices`); "" = the system's default.
    pub audio_device: String,
}

/// The GAME SOUND choices (Settings → AUDIO → WINDOW IN THE BACKGROUND), in `background_audio`
/// order, in the current language.
pub fn background_audio_names() -> [&'static str; 4] {
    [t!("menus.settings.bg_keep"), t!("menus.settings.bg_muffle"), t!("menus.settings.bg_muffle_mute"), t!("menus.settings.bg_mute")]
}
/// "MUFFLE, THEN MUTE": seconds in the background before the game goes silent.
pub const BACKGROUND_MUTE_AFTER: f32 = 10.0;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            master_volume: 0.92,
            music_volume: 0.95,
            sfx_volume: 0.88,
            fader_volumes: true,
            hit_sounds: true,
            audio_offset_ms: 0.0,
            note_speed: 1.0,
            mouse_sensitivity: 1.0,
            fullscreen: false,
            high_dpi: false,
            bloom: true,
            effects: 2,
            screen_shake: 1.0,
            chromatic: true,
            show_fps: false,
            background_dim: 0.0,
            last_song: None,
            last_difficulty: 1,
            song_prefs: HashMap::new(),
            first_run: true,
            logo: 0,
            render_cap: 1080,
            msaa: 1,
            antialias: true,
            video_bg: None,
            video_dim: 0.55,
            videos: true,
            account_name: None,
            update_auto_check: true,
            update_beta: false,
            discord_presence: true,
            update_skip: None,
            hit_error_bar: true,
            offset_runs: Vec::new(),
            reduce_flashing: false,
            slider_right: false,
            rumble: true,
            pad_deadzone: 0.10,
            pad_reach: 0.98,
            paddle_style: "classic".into(),
            trail_style: "classic".into(),
            keys: std::collections::HashMap::new(),
            pad_tutorial_asked: false,
            select_sort: 0,
            select_sort_key: String::new(),
            hit_pack: "toki".into(),
            hide_hud: false,
            background_audio: 2,
            pause_on_blur: true,
            language: String::new(),
            onboarded: false,
            audio_device: String::new(),
        }
    }
}

/// QA override: `TOKI_MSAA_WORLD` / `TOKI_MSAA_UI` (benchmarks without touching settings.json).
fn env_u32(k: &str) -> Option<u32> {
    std::env::var(k).ok().and_then(|v| v.parse().ok())
}

/// MSAA samples for the effects (world) layer. Off by default: on Intel iGPUs a
/// multisampled world target costs ~3x the frame time; FXAA in the post pass is used instead.
pub fn world_msaa(_s: &Settings) -> i32 {
    env_u32("TOKI_MSAA_WORLD").unwrap_or(1).clamp(1, 8) as i32
}

/// MSAA samples for the window (crisp UI layer) — cheap, measured ~no cost.
pub fn ui_msaa(s: &Settings) -> i32 {
    env_u32("TOKI_MSAA_UI").unwrap_or(if s.antialias { 4 } else { 1 }).clamp(1, 8) as i32
}

impl Settings {
    fn path() -> std::path::PathBuf {
        data_dir().join("settings.json")
    }
    pub fn load() -> Settings {
        let mut s: Settings = std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if !s.fader_volumes {
            // Same loudness as before: the old linear gains become fader positions.
            s.master_volume = crate::audio::fader_pos(s.master_volume);
            s.music_volume = crate::audio::fader_pos(s.music_volume);
            s.sfx_volume = crate::audio::fader_pos(s.sfx_volume);
            s.fader_volumes = true;
            s.save();
        }
        s
    }
    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }
}

/// How a song was last played (song select restores it when the song is picked again).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct SongPref {
    pub diff: usize,
    pub no_fail: bool,
    pub mirror: bool,
    /// Practice speed in percent (0 = off).
    pub practice: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ScoreRecord {
    pub score: u64,
    pub accuracy: f32,
    pub max_combo: u32,
    pub grade: String,
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub miss: u32,
    pub full_combo: bool,
    pub date: u64,
    pub plays: u32,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Scores {
    pub records: HashMap<String, ScoreRecord>,
}

impl Scores {
    fn path() -> std::path::PathBuf {
        data_dir().join("scores.json")
    }
    pub fn key(song: &str, diff: usize, fingerprint: u64) -> String {
        format!("{song}|{diff}|{fingerprint:x}")
    }
    pub fn load() -> Scores {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }
    pub fn get(&self, key: &str) -> Option<&ScoreRecord> {
        self.records.get(key)
    }
    /// Store if better; returns true for a new best.
    pub fn submit(&mut self, key: &str, rec: ScoreRecord) -> bool {
        let plays = self.records.get(key).map(|r| r.plays).unwrap_or(0) + 1;
        let better = self.records.get(key).map(|r| rec.score > r.score).unwrap_or(true);
        if better {
            self.records.insert(key.to_string(), ScoreRecord { plays, ..rec });
        } else if let Some(r) = self.records.get_mut(key) {
            r.plays = plays;
        }
        self.save();
        better
    }
}
