//! Toki - a one-paddle rhythm game.
//! A game by Liliya (klokwark.com).

// Windows release builds are a GUI app (no console window behind the game).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// First: `elog!` (stderr + the log kept for bug reports) is used by every module below.
#[macro_use]
mod log;
mod cursor;
// Second: `t!` / `tn!` (the texts in the player's language) for every module below.
#[macro_use]
mod i18n;
mod analysis;
#[cfg(target_os = "android")]
mod android;
mod app;
mod audio;
mod chart;
mod cosmetics;
mod dev;
mod export;
mod focus;
mod icons;
mod input;
mod keybinds;
mod level;
mod levelgen;
mod links;
mod lyrics;
#[cfg(target_os = "macos")]
mod macos_open;
mod presence;
mod prompts;
mod fx;
mod gfx;
mod icon;
mod logo;
mod menu_loop;
mod mobile;
mod online;
mod playtest;
mod testbuild;
mod scenes;
mod script;
mod settings;
mod share;
mod sfx;
mod show;
mod song;
mod synth;
mod ui;
mod update;
mod util;
#[cfg(windows)]
mod winassoc;
mod instance;
mod mcp;
mod window_mode;
mod video;

use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::{is_key_down, is_key_pressed};

use app::{Ctx, Scene};

fn window_conf() -> Conf {
    let s = settings::Settings::load();
    let _ = s.high_dpi;
    // QA: TOKI_WINDOW=1920x1080 opens the window at that size (native-size screenshots).
    let (ww, wh) = std::env::var("TOKI_WINDOW")
        .ok()
        .and_then(|v| {
            let (a, b) = v.split_once('x')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((1280, 720));
    Conf {
        window_title: "Euphonia".to_owned(),
        window_width: ww,
        window_height: wh,
        high_dpi: true,
        // Phones: the activity goes full screen itself (scripts/android/).
        // Windows: our own fullscreen (window_mode.rs) goes on once the window exists.
        fullscreen: s.fullscreen && !cfg!(target_os = "android") && !cfg!(windows),
        window_resizable: true,
        // Multisampled window: the crisp UI layer gets smooth edges too.
        sample_count: settings::ui_msaa(&s),
        icon: Some(icon::make()),
        platform: miniquad::conf::Platform { swap_interval: Some(1), ..Default::default() },
        ..Default::default()
    }
}

/// `--shot <scene> <out.png> [frames]` renders a scene and saves a screenshot (QA tool).
struct Shot {
    scene: String,
    path: String,
    frames: u64,
}

/// `--record <song-id> <difficulty 0-3> <out-prefix>`: plays the song with the bot at a fixed
/// 60 fps clock (`TOKI_REC_FPS=120` for 120), renders offscreen at 1920x1080 and writes `<out>.video.mp4` (frames piped to
/// ffmpeg, `TOKI_FFMPEG` or `ffmpeg` on PATH) plus `<out>.wav` (the mixed audio timeline).
struct Rec {
    song: String,
    diff: usize,
    out: String,
}

struct Recorder {
    ff: std::process::Child,
    frames: u64,
    started: std::time::Instant,
    results_at: Option<u64>,
    total: u64,
    fps: f64,
}

impl Recorder {
    fn start(out: &str, w: u32, h: u32, fps: f64) -> Recorder {
        let bin = std::env::var("TOKI_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
        let ff = std::process::Command::new(bin)
            .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", &format!("{fps}"), "-i", "-"])
            .args(["-an", "-c:v", "libx264", "-preset", "veryfast", "-crf", "14", "-pix_fmt", "yuv420p"])
            .arg(format!("{out}.video.mp4"))
            .stdin(std::process::Stdio::piped())
            .spawn()
            .expect("could not start ffmpeg (set TOKI_FFMPEG)");
        Recorder { ff, frames: 0, started: std::time::Instant::now(), results_at: None, total: 0, fps }
    }

    /// Grab the capture target (holds the frame drawn before the last `next_frame`).
    fn grab(&mut self, cap: &RenderTarget) {
        use std::io::Write;
        let img = cap.texture.get_texture_data();
        if let Some(stdin) = self.ff.stdin.as_mut() {
            stdin.write_all(&img.bytes).expect("ffmpeg pipe closed");
        }
        self.frames += 1;
    }

    fn finish(mut self, ctx: &Ctx, out: &str) {
        drop(self.ff.stdin.take());
        let _ = self.ff.wait();
        let secs = self.frames as f64 / self.fps;
        if let Some(off) = &ctx.audio.offline {
            // The quick timeline mix (kept to line passes up) and the game's exact audio.
            let pcm = audio::render_offline(off, secs, 48000, 1.0, 0.7);
            write_wav(&format!("{out}.simple.wav"), &pcm, 48000);
            let pcm = audio::render_mixer(off, secs, 48000, 1.0, 0.7);
            write_wav(&format!("{out}.wav"), &pcm, 48000);
        }
        println!("[rec] done: {} frames ({secs:.1}s) in {:.0}s -> {out}.video.mp4 + {out}.wav", self.frames, self.started.elapsed().as_secs_f64());
    }
}

fn write_wav(path: &str, pcm: &[f32], rate: u32) {
    let mut b: Vec<u8> = Vec::with_capacity(44 + pcm.len() * 2);
    let data = (pcm.len() * 2) as u32;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for x in pcm {
        b.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, b).expect("write wav");
}

fn main() {
    #[cfg(target_os = "android")]
    android::init();
    log::install_panic_hook();
    let args: Vec<String> = std::env::args().collect();
    // `Toki --mcp`: the stdio bridge Claude Desktop / Claude Code start (src/mcp/).
    if args.iter().any(|a| a == "--mcp") {
        mcp::bridge();
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--sign-script") {
        script::sign_cli(&args[i + 1..]);
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--pack-levels") {
        levelgen::pack(&args[i + 1..]);
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--design-levels") {
        levelgen::run(&args[i + 1..]);
        return;
    }
    if args.iter().any(|a| a == "--import") {
        headless_import();
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--analyze") {
        std::env::set_var("TOKI_DEBUG_TEMPO", "1");
        for f in &args[i + 1..] {
            match audio::decode_file(std::path::Path::new(f)) {
                Ok((buf, _)) => {
                    let a = analysis::analyze(&buf, &|_| {});
                    println!("{f}\n  => {:.2} BPM, offset {:.3}s, confidence {:.1}", a.bpm, a.offset, a.bpm_confidence);
                }
                Err(e) => println!("{f}: {e}"),
            }
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--dump") {
        // Bar-by-bar rhythm map of a song (for designing charts by hand).
        let lib = song::Library::new();
        let id = args.get(i + 1).cloned().unwrap_or_default();
        let Some(e) = lib.find(&id) else { println!("unknown song {id}"); return };
        let (buf, _) = e.decode_audio().expect("decode");
        let a = analysis::analyze(&buf, &|_| {});
        let beat = 60.0 / e.meta.bpm;
        let step = beat / 4.0;
        let glyph = |v: f32| [' ', '.', ':', '-', '=', '#'][((v * 5.0).round() as usize).min(5)];
        if args.iter().any(|a| a == "--json") {
            // Machine-readable grid: one row per 16th:
            // [t, kick, all, hats, intensity, melody onset, melody pitch 0..1, melody level]
            let bars = ((a.duration - e.meta.offset) / (beat * 4.0)).ceil() as i64;
            let mut rows = Vec::new();
            for k in 0..bars * 16 {
                let t = e.meta.offset + k as f64 * step;
                rows.push(format!(
                    "[{:.4},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}]",
                    t,
                    a.low_max(t, 0.03),
                    a.onset_max(t, 0.03),
                    a.high_max(t, 0.03),
                    a.intensity_at(t),
                    a.mid_max(t, 0.03),
                    a.pitch_at(t),
                    a.mid_level_at(t)
                ));
            }
            println!("{{\"bpm\":{},\"offset\":{},\"duration\":{},\"grid\":[{}]}}", e.meta.bpm, e.meta.offset, a.duration, rows.join(","));
            return;
        }
        println!("{} - {}  {} BPM  offset {:.3}  bar = {:.3}s", e.meta.artist, e.meta.title, e.meta.bpm, e.meta.offset, beat * 4.0);
        println!("bar   time   int  |kick            |all             |hats            |melody          |");
        let bars = ((a.duration - e.meta.offset) / (beat * 4.0)).ceil() as i64;
        for b in 0..bars {
            let t0 = e.meta.offset + b as f64 * beat * 4.0;
            let (mut lo, mut al, mut hi, mut md) = (String::new(), String::new(), String::new(), String::new());
            for s16 in 0..16 {
                let t = t0 + s16 as f64 * step;
                lo.push(glyph(a.low_max(t, 0.03)));
                al.push(glyph(a.onset_max(t, 0.03)));
                hi.push(glyph(a.high_max(t, 0.03)));
                md.push(glyph(a.mid_max(t, 0.03)));
            }
            println!("{:>3} {:>6.2}  {:.2} |{lo}|{al}|{hi}|{md}| p{:.2}", b, t0, a.intensity_mean(t0, t0 + beat * 4.0), a.pitch_at(t0 + beat * 2.0));
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--transcribe") {
        // Word timings of any audio file with the bundled Whisper, as lyrics.words.json:
        // toki --transcribe <audio> [lyrics or script .txt] [language]  (JSON to stdout).
        let Some(path) = args.get(i + 1) else {
            eprintln!("usage: toki --transcribe <audio> [lyrics.txt] [language]");
            return;
        };
        let text = args.get(i + 2).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let lang = args.get(i + 3).map(String::as_str);
        match audio::decode_file(std::path::Path::new(path)) {
            Ok((b, _)) => {
                let ctl = std::sync::Arc::new(lyrics::Control::default());
                match lyrics::run(&b.samples, b.rate, &text, lang, &ctl) {
                    Ok(words) => println!("{}", lyrics::words_json(&words)),
                    Err(e) => eprintln!("transcribe: {e}"),
                }
            }
            Err(e) => eprintln!("transcribe: {e}"),
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--sfx-scan") {
        // Onset / length / brightness of sound files, to pick UI sounds.
        for f in &args[i + 1..] {
            if let Ok((b, _)) = audio::decode_file(std::path::Path::new(f)) {
                let n = b.frames();
                let mono: Vec<f32> = (0..n).map(|k| (b.samples[k * 2] + b.samples[k * 2 + 1]) * 0.5).collect();
                let peak = mono.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                let onset = mono.iter().position(|v| v.abs() > peak * 0.1).unwrap_or(0);
                let rms = (mono.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt();
                let zc = mono.windows(2).filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0)).count() as f32 / (n as f32 / b.rate as f32);
                let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy();
                println!("{:<28} len {:>4.0}ms onset {:>3.0}ms peak {:.2} rms {:.3} zc/s {:>5.0}", name, b.duration() * 1000.0, onset as f64 / b.rate as f64 * 1000.0, peak, rms, zc);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--audio-test") {
        // Headless clock check: play a song for 3 s and compare clocks.
        let lib = song::Library::new();
        let e = lib.songs.first().expect("songs");
        let (buf, _) = e.decode_audio().unwrap();
        let mut a = audio::Audio::new();
        println!("output rate {}", a.out_rate);
        let start = std::time::Instant::now();
        a.play_music(std::sync::Arc::new(buf), 10.0, audio::MusicOpts::default());
        for _ in 0..15 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let wall = start.elapsed().as_secs_f64();
            println!("wall {:.3}  music_time {:?}", wall, a.music_time().map(|t| (t * 1000.0).round() / 1000.0));
        }
        return;
    }
    if args.iter().any(|a| a == "--regen") {
        // Rebuild auto-generated charts with the songs' current tempo (hand-made charts untouched).
        let lib = song::Library::new();
        for e in &lib.songs {
            match song::regen_charts(e) {
                Ok(s) => println!("{:<34} {s}", e.id),
                Err(err) => println!("{}: {err}", e.id),
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--reanalyze") {
        let lib = song::Library::new();
        for e in &lib.songs {
            match song::reanalyze(e) {
                Ok(m) => println!("{:<40} {:>7.2} BPM  offset {:.3}s  preview {:.1}s", format!("{} - {}", m.artist, m.title), m.bpm, m.offset, m.preview_start),
                Err(err) => println!("{}: {err}", e.id),
            }
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--render-balls") {
        // Dev: re-render the ball sprites (assets/balls) from their recipe (src/gfx/balls.rs).
        let dir = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_else(|| "assets/balls".into());
        gfx::balls::export(std::path::Path::new(&dir));
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--export-assets") {
        // Dev: re-render the generated sound effects, textures and logo art (see src/export.rs).
        let dir = args.get(i + 1).cloned().unwrap_or_else(|| "assets".into());
        macroquad::Window::from_config(export::window_conf(), export::run(dir.into()));
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        let me = std::env::current_exe().ok().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_else(|| "euphonia".into());
        println!("Euphonia - one-paddle rhythm game\n\n  {me}            start the game\n  {me} --import   import/analyze new songs in songs/ and generate charts, then exit\n  {me} --export-assets <dir>   re-render the generated sounds, textures and logo art into <dir> (dev)\n  {me} --render-balls [dir]   re-render the ball sprites into [dir] (default assets/balls; dev)\n  {me} <level.toki>   add a level someone shared to the library\n  {me} --play <song folder | level.toki> [--diff 0-4] [--at seconds]   play it straight away (practice: nothing saved)\n  {me} --onboarding   go through the first-run setup again after the intro");
        return;
    }
    // The first-run setup (scenes/onboarding.rs) at this start, even when it's done.
    if args.iter().any(|a| a == "--onboarding") {
        scenes::onboarding::force();
    }
    // "Open with Euphonia" / a level passed on the command line (how Windows opens a double-clicked
    // .toki): the game adds it to the library on its first frame, with a message.
    // With the game already running, the file goes to that one instead (instance.rs).
    // euphonia:// links (Windows starts the exe with the link) go the same way (links.rs).
    if !args.iter().any(|x| x == "--play") {
        let opened: Vec<std::path::PathBuf> = args.iter().skip(1).filter(|a| a.to_lowercase().ends_with(".toki") && !links::is_link(a)).map(Into::into).collect();
        let link_args: Vec<String> = args.iter().skip(1).filter(|a| links::is_link(a)).cloned().collect();
        if (!opened.is_empty() || !link_args.is_empty()) && !cfg!(target_os = "android") && instance::hand_over(&opened, &link_args) {
            return;
        }
        for p in opened {
            level::queue_open(p);
        }
        for l in &link_args {
            links::queue(l);
        }
    }
    // Double-clicking a .toki opens it with this copy (macOS: Finder hands it over; Windows:
    // the per-user file type and the euphonia:// scheme point at this exe).
    #[cfg(target_os = "macos")]
    macos_open::install();
    #[cfg(windows)]
    winassoc::register();
    let play = args.iter().position(|a| a == "--play").map(|i| Play {
        path: args.get(i + 1).cloned().unwrap_or_default(),
        diff: args.iter().position(|a| a == "--diff").and_then(|j| args.get(j + 1)).and_then(|s| s.parse().ok()).unwrap_or(3),
        at: args.iter().position(|a| a == "--at").and_then(|j| args.get(j + 1)).and_then(|s| s.parse().ok()).unwrap_or(0.0),
    });
    let shot = args.iter().position(|a| a == "--shot").map(|i| Shot {
        scene: args.get(i + 1).cloned().unwrap_or_else(|| "title".into()),
        path: args.get(i + 2).cloned().unwrap_or_else(|| "shot.png".into()),
        frames: args.get(i + 3).and_then(|s| s.parse().ok()).unwrap_or(90),
    });
    let rec = args.iter().position(|a| a == "--record").map(|i| Rec {
        song: args.get(i + 1).cloned().unwrap_or_default(),
        diff: args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(1),
        out: args.get(i + 3).cloned().unwrap_or_else(|| "toki-recording".into()),
    });
    // Test builds: no recordings or screenshots from the game itself.
    let (shot, rec) = if testbuild::capture_allowed() {
        (shot, rec)
    } else {
        if shot.is_some() || rec.is_some() {
            elog!("[test build] --shot and --record are off in test builds");
        }
        (None, None)
    };
    macroquad::Window::from_config(window_conf(), amain(shot, rec, play));
}

fn headless_import() {
    let mut lib = song::Library::new();
    println!("Song roots:");
    for r in &lib.roots {
        println!("  {}", r.display());
    }
    if lib.jobs.is_empty() {
        println!("Nothing new to import ({} songs in library).", lib.songs.len());
    }
    let mut last = String::new();
    while lib.busy() {
        lib.update();
        for j in &lib.jobs {
            let line = format!("  {:<60} {:<10} {:>3.0}%", j.name, j.stage, j.progress * 100.0);
            if line != last && (j.progress * 100.0) as i32 % 20 == 0 {
                println!("{line}");
                last = line;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    lib.update();
    for j in &lib.jobs {
        if let Some(e) = &j.error {
            println!("FAILED {}: {e}", j.name);
        }
    }
    println!("\nLibrary ({} songs):", lib.songs.len());
    for s in &lib.songs {
        let levels: Vec<String> = chart::Difficulty::ALL
            .iter()
            .map(|d| match s.charts[d.index()] {
                Some(c) => format!("{} {:>2} ({:>3} notes)", d.name(), c.level, c.notes),
                None => format!("{} --", d.name()),
            })
            .collect();
        println!(
            "  {} - {}  |  {:.2} BPM, offset {:.3}s, {}\n      {}",
            s.meta.artist,
            s.meta.title,
            s.meta.bpm,
            s.meta.offset,
            util::fmt_time(s.meta.duration),
            levels.join("  ")
        );
    }
}

fn initial_scene(ctx: &mut Ctx, shot: &Option<Shot>) -> Box<dyn Scene> {
    let Some(s) = shot else { return Box::new(scenes::intro::Intro::new(ctx)) };
    ctx.account.start_check();
    if let Some(st) = update::qa_fake() {
        ctx.updater.state = st;
    }
    match s.scene.as_str() {
        "title" => Box::new(scenes::title::Title::new(ctx)),
        "select" => Box::new(scenes::select::Select::new(ctx)),
        "players" => Box::new(scenes::select::Select::with_tab(ctx, scenes::select::Tab::Players)),
        "playmenu" => Box::new(scenes::playmenu::PlayMenu::new(ctx)),
        "playerload" => Box::new(scenes::playerload::PlayerLoad::new(ctx)),
        "settings" => Box::new(scenes::settings::SettingsScene::new(ctx)),
        "credits" => Box::new(scenes::credits::Credits::new(ctx)),
        "builder" => scenes::editor::debug_builder(ctx),
        "builderload" => scenes::builder_loading::debug_scene(ctx),
        "editor" | "studio" => scenes::studio::debug_studio(ctx),
        "game" => scenes::game::debug_game(ctx, std::env::var("TOKI_SHOT_START").ok().and_then(|v| v.parse().ok()).unwrap_or(25.0)),
        "gamestudio" => scenes::game::debug_game_studio(ctx, std::env::var("TOKI_SHOT_START").ok().and_then(|v| v.parse().ok()).unwrap_or(25.0)),
        "results" => scenes::results::debug_results(ctx),
        "calibrate" => Box::new(scenes::calibrate::Calibrate::new(ctx)),
        "boot" => Box::new(scenes::boot::Boot::new(ctx)),
        "intro" => Box::new(scenes::intro::Intro::new(ctx)),
        "logos" => Box::new(scenes::boot::LogoSheet),
        "login" => Box::new(scenes::login::Login::new(ctx)),
        "friends" => Box::new(scenes::friends::Friends::new(ctx)),
        // TOKI_ONB_STEP=1..7 (or login / calibrate / wait) picks what the setup shows.
        "onboarding" => Box::new(scenes::onboarding::Onboarding::new(ctx)),
        _ => Box::new(scenes::boot::Boot::new(ctx)),
    }
}

/// `--play <song folder | level.toki> [--diff 0-4] [--at seconds]` (the Toki Editor's "Play in Euphonia").
struct Play {
    path: String,
    diff: usize,
    at: f64,
}

fn play_scene(ctx: &mut Ctx, p: &Play) -> Box<dyn Scene> {
    let path = std::path::Path::new(&p.path);
    let entry = if level::is_package_path(path) { song::SongEntry::load_package(path) } else { song::SongEntry::load(path) };
    let Some(e) = entry else {
        eprintln!("--play: {} is not a song folder or a level this build can open", p.path);
        std::process::exit(2);
    };
    scenes::game::play_direct(ctx, e, chart::Difficulty::from_index(p.diff), p.at)
}

async fn amain(shot: Option<Shot>, rec: Option<Rec>, play: Option<Play>) {
    // The system cursor hides over the game area only (cursor.rs, decided every frame): Toki
    // draws its own there (Ctx::draw_cursor), once the mouse has moved and while the scene
    // wants one (not over a controller).
    cursor::update();
    let mut mouse_seen = false;
    icon::set_dock_icon();
    update::cleanup_old();
    playtest::install();
    if rec.is_some() {
        // A recording writes the game's audio to disk: protected levels stay out of it.
        level::forbid_packages();
    }
    let mut ctx = Ctx::new();
    // Levels opened while this Toki runs come here instead of starting another copy.
    if rec.is_none() && shot.is_none() && !cfg!(target_os = "android") {
        instance::serve();
        // Claude's MCP server comes back if it was on (dev machines only).
        mcp::autostart();
    }
    let mut mcp_app = mcp::app::App::default();
    if rec.is_none() {
        ctx.prepare_loading_music();
    }
    let mut recorder = None;
    let menu_rec = std::env::var("TOKI_REC_MENU").is_ok();
    // TOKI_REC_ONBOARDING=1: the first-run setup playing itself through (its own pointer and
    // keys, scenes/onboarding.rs `Demo`), into the main menu; the song arguments are unused.
    let onb_rec = rec.is_some() && std::env::var("TOKI_REC_ONBOARDING").is_ok();
    let mut rec_script: Vec<(f64, KeyCode)> = Vec::new();
    let mut scene = match &rec {
        Some(r) => {
            ctx.recording = true;
            // TOKI_REC_PORTRAIT=1: a 9:16 capture (1080x1920) for TikTok / Reels / Shorts
            let portrait = std::env::var("TOKI_REC_PORTRAIT").is_ok();
            // TOKI_REC_SIZE=3072x1728: another 16:9 size (key art / banners at full sharpness)
            let size = std::env::var("TOKI_REC_SIZE").ok().and_then(|v| {
                let (w, h) = v.split_once('x')?;
                Some((w.trim().parse::<u32>().ok()?.clamp(320, 7680), h.trim().parse::<u32>().ok()?.clamp(180, 4320)))
            });
            let (cw, ch) = if portrait { (1080, 1920) } else { size.unwrap_or((1920, 1080)) };
            let cap = render_target(cw, ch);
            cap.texture.set_filter(FilterMode::Linear);
            ctx.gfx.capture = Some(cap);
            ctx.gfx.portrait = portrait;
            ctx.gfx.world_cap = ch as f32;
            ctx.audio.offline = Some(audio::Offline::default());
            // TOKI_REC_MENU=1: start in song select on the song (a few steps below the wanted
            // difficulty), step up to it and press PLAY like a player would; the bot plays.
            let studio_rec = std::env::var("TOKI_REC_STUDIO").is_ok();
            let s: Box<dyn Scene> = if onb_rec {
                Box::new(scenes::onboarding::Onboarding::demo(&mut ctx))
            } else if studio_rec {
                scenes::studio::demo::demo_scene(&mut ctx, &r.song, r.diff)
            } else if menu_rec {
                ctx.settings.last_song = Some(r.song.clone());
                let steps = r.diff.min(3);
                ctx.settings.last_difficulty = r.diff - steps;
                ctx.dev.bot = true;
                for k in 0..steps {
                    rec_script.push((1.6 + k as f64 * 0.55, KeyCode::Right));
                }
                let play = 2.4 + steps as f64 * 0.55;
                rec_script.push((play, KeyCode::Enter));
                // ULTRA asks first ("the most intense way to play"): read it, then PLAY ULTRA.
                rec_script.push((play + 1.8, KeyCode::Enter));
                Box::new(scenes::select::Select::new(&mut ctx))
            } else {
                scenes::game::record_game(&mut ctx, &r.song, r.diff)
            };
            ctx.rec_fps = std::env::var("TOKI_REC_FPS").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(60.0).clamp(24.0, 240.0);
            let fps = ctx.rec_fps;
            let mut rc = Recorder::start(&r.out, cw, ch, fps);
            rc.total = ((ctx.lib.find(&r.song).map(|e| e.meta.duration).unwrap_or(120.0) + if menu_rec { 22.0 } else { 10.0 }) * fps) as u64;
            if onb_rec {
                rc.total = (75.0 * fps) as u64;
            }
            recorder = Some(rc);
            s
        }
        None => match &play {
            Some(p) => play_scene(&mut ctx, p),
            None => initial_scene(&mut ctx, &shot),
        },
    };
    // Windows starts windowed and goes fullscreen on its first frames (see window_conf).
    let mut fullscreen_at_start = cfg!(windows) && ctx.settings.fullscreen;
    let mut frames_run: u32 = 0;
    // A controller showed up and the controller tutorial wasn't offered yet.
    let mut pad_offer = false;
    let mut pad_prompt: Option<scenes::pad_prompt::PadPrompt> = None;
    // QA: `TOKI_SHOT_AT=24.5,36.2` saves a screenshot each time the song passes those times.
    let shot_at: Vec<f64> = std::env::var("TOKI_SHOT_AT").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()).unwrap_or_default();
    let mut shot_i = 0;

    let mut rec_frame: u64 = 0;
    let mut window_protected = false;
    // Window in the background (Settings → AUDIO, IN THE BACKGROUND): the music fades to muffled +
    // quieter, and after a while (or right away) the whole game goes silent until it's back.
    let mut focus = focus::Focus::new();
    let mut away_t: f32 = 0.0;
    let mut away_muted = false;
    loop {
        if let (Some(r), Some(cap)) = (recorder.as_mut(), ctx.gfx.capture.clone()) {
            if rec_frame > 0 {
                r.grab(&cap);
            }
            if let Some(off) = ctx.audio.offline.as_mut() {
                off.now = rec_frame as f64 / r.fps;
            }
            // The menu script: each key once, at its recording time. (input::begin_frame doesn't
            // run while recording: lift a block left by the last transition here.)
            input::unblock_frame();
            input::script_clear();
            let now = rec_frame as f64 / r.fps;
            rec_script.retain(|(t, k)| {
                if now >= *t {
                    input::script_press(*k);
                    false
                } else {
                    true
                }
            });
            if r.frames % 120 == 0 && r.frames > 0 {
                let el = r.started.elapsed().as_secs_f64();
                let fps = r.frames as f64 / el;
                let total = r.total as f64;
                println!("[rec] {:6.1}s recorded  {:4.1} fps  ~{:.0}s left", r.frames as f64 / r.fps, fps, ((total - r.frames as f64) / fps).max(0.0));
            }
            // The end: the results (a song), or the main menu after the setup.
            let end = if onb_rec { "title" } else { "results" };
            if scene.name() == end && r.results_at.is_none() {
                r.results_at = Some(r.frames);
            }
            let tail = if onb_rec { 6.0 } else { 7.0 };
            let cap_s: f64 = std::env::var("TOKI_REC_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(480.0);
            if r.results_at.is_some_and(|f| r.frames as f64 >= f as f64 + r.fps * tail) || r.frames as f64 >= cap_s * r.fps {
                break;
            }
            rec_frame += 1;
        }
        ctx.begin_frame();
        if ctx.recording {
            // Nothing hovers in a recording: the pointer is parked off the canvas. (The setup's
            // recording parks it mid-screen, where the main menu it ends in has nothing to hover
            // and its parallax stays still; the setup moves its own pointer.)
            ctx.ui.mouse = if onb_rec { vec2(ctx.gfx.vw / 2.0, ctx.gfx.vh / 2.0) } else { vec2(-1.0e5, -1.0e5) };
            ctx.ui.mouse_moved = false;
        }
        if rec.is_none() {
            if let Some(f) = focus.update(ctx.dt) {
                let mode = ctx.settings.background_audio;
                away_t = 0.0;
                if f {
                    ctx.audio.set_background(false);
                    if away_muted {
                        ctx.audio.set_background_mute(false);
                        away_muted = false;
                    }
                } else {
                    if mode == 1 || mode == 2 {
                        ctx.audio.set_background(true);
                    }
                    if mode == 3 {
                        ctx.audio.set_background_mute(true);
                        away_muted = true;
                    }
                    if ctx.settings.pause_on_blur {
                        scene.focus_lost(&mut ctx);
                    }
                }
            }
            if !focus.focused {
                away_t += ctx.dt;
                if ctx.settings.background_audio == 2 && !away_muted && away_t >= settings::BACKGROUND_MUTE_AFTER {
                    ctx.audio.set_background_mute(true);
                    away_muted = true;
                }
            }
            // Controller: buttons -> keys; "playing" only while a song runs (the game says so).
            let playing = scene.name() == "game" && input::song_running();
            input::configure(ctx.settings.pad_deadzone, ctx.settings.pad_reach);
            input::begin_frame(ctx.dt, playing);
        }
        ctx.gfx.post = gfx::PostFx::default();
        ctx.gfx.shake = Vec2::ZERO;
        ctx.gfx.cam_zoom = 1.0;
        ctx.gfx.cam_rot = 0.0;
        ctx.gfx.cam_flip = 1.0;
        if !ctx.settings.chromatic {
            ctx.gfx.post.chroma = 0.0;
        }

        let cmd = is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper);
        frames_run = frames_run.saturating_add(1);
        if instance::take_raise() {
            window_mode::raise();
        }
        if fullscreen_at_start && frames_run > 2 {
            fullscreen_at_start = false;
            window_mode::set_fullscreen(true);
        }
        if is_key_pressed(KeyCode::F11) || (cmd && is_key_pressed(KeyCode::F)) {
            ctx.settings.fullscreen = !ctx.settings.fullscreen;
            window_mode::set_fullscreen(ctx.settings.fullscreen);
        }
        if cmd && is_key_pressed(KeyCode::Q) {
            ctx.quit = true;
        }

        // Dev console open: the scene doesn't see this frame's keys.
        let console = dev::DevConsole::update(&mut ctx);
        if !console {
            // A scene that already handed over its next one keeps updating (it animates under
            // the cover) but gets no more input: a key or click now must not start a second
            // way out. Exits on a condition that stays true are latched in the scenes.
            if ctx.transition.covering() {
                input::block_frame();
                ctx.ui.block_input();
            }
            // Controller tutorial offer: once, on a menu, after the first-run tutorial question.
            if input::take_connected() && !ctx.settings.pad_tutorial_asked {
                pad_offer = true;
            }
            let menu_now = matches!(scene.name(), "title" | "select" | "settings" | "credits" | "friends" | "builder");
            if pad_offer && pad_prompt.is_none() && menu_now && !ctx.transition.active && !ctx.settings.first_run && !ctx.recording && shot.is_none() && rec.is_none() {
                pad_offer = false;
                pad_prompt = Some(scenes::pad_prompt::PadPrompt::new());
            }
            if let Some(p) = pad_prompt.as_mut() {
                let ans = p.update(&mut ctx);
                // The scene underneath keeps animating but gets none of this frame's input.
                input::block_frame();
                ctx.ui.block_input();
                ctx.ui.mouse = vec2(-1.0e5, -1.0e5);
                let decided = match ans {
                    scenes::pad_prompt::Answer::Open => None,
                    scenes::pad_prompt::Answer::Yes => Some(true),
                    scenes::pad_prompt::Answer::No => Some(false),
                };
                if let Some(yes) = decided {
                    pad_prompt = None;
                    if let Some(next) = scenes::pad_prompt::answer(&mut ctx, yes) {
                        ctx.go(next);
                    }
                }
            }
            // Claude's tool calls run here, on the main thread, against the open scene.
            mcp_app.tick(&mut ctx);
            // Only while an editor is open (the Studio, the Song Builder): never during a song or
            // in the menus.
            while let Some(call) = mcp::take_call() {
                if !matches!(scene.name(), "studio" | "builder" | "builderload") {
                    call.reply(mcp::ToolResult::error("Euphonia isn't in an editor right now: Claude's tools work while the Studio or the Song Builder is open."));
                    continue;
                }
                if let Some(call) = scene.mcp_call(&mut ctx, call) {
                    mcp_app.call(&mut ctx, scene.name(), call);
                }
            }
            if let Some(next) = scene.update(&mut ctx) {
                if ctx.transition.active && dev::dev_machine() {
                    elog!("[scene] {} asked to leave during a transition (ignored)", scene.name());
                }
                ctx.go(next);
            }
        }
        // Discord Rich Presence (not for headless shots and recordings).
        if shot.is_none() && rec.is_none() {
            let st = scene.presence(&ctx);
            let private = presence::private_build(&ctx.settings);
            let on = ctx.settings.discord_presence;
            ctx.presence.tick(st, on, private);
        }
        // Update checks / downloads (automatic checks only while on a menu, never in a song).
        let menu = matches!(scene.name(), "title" | "select" | "settings" | "credits" | "friends" | "builder");
        if shot.is_none() && rec.is_none() {
            let now = ctx.time as f64;
            ctx.updater.poll(&ctx.settings, now, menu);
        }
        // The server rejected the session (401): carry on as a guest (logging in again is in
        // the top bar); nobody is sent to the login screen.
        if ctx.account.kicked {
            ctx.account.kicked = false;
        }
        if let Some(n) = ctx.transition_step() {
            scene = n;
        }
        scenes::shell::tick(&mut ctx);
        ctx.gfx.post.glitch += ctx.glitch_amount();
        if ctx.recording {
            ctx.gfx.post.grain = 0.0; // film grain only costs bitrate in a video
        }

        // Phones held upright: menus show their landscape layout as two stacked columns.
        if mobile::active() {
            if mobile::take_was_paused() {
                scene.app_resumed(&mut ctx);
            }
            ctx.gfx.mobile_ui = scene.mobile_ui();
            ctx.gfx.set_split(if mobile::portrait() && !ctx.gfx.mobile_ui { scene.portrait_split() } else { None });
        }
        ctx.gfx.begin_scene(ctx.time);
        scene.draw_bg(&mut ctx);
        ctx.gfx.end_scene();
        // Menu slides move the UI layer over the (fixed) backdrop.
        ctx.gfx.ui_offset = ctx.slide_state().0;
        ctx.gfx.begin_ui();
        // TOKI_REC_CLEAN=1: recordings without the HUD (score, streak, song card, judgements),
        // just the stage, for banners and key art.
        // Dev console open (or closing this frame): the scene draws without this frame's keys
        // and clicks (its BACK must not take the Esc that closed the console); the console gets
        // them back for its own field.
        let stash = if console {
            input::block_frame();
            Some(ctx.ui.take_input())
        } else {
            None
        };
        if !((ctx.recording || std::env::var("TOKI_SHOT_CLEAN").is_ok()) && std::env::var("TOKI_REC_CLEAN").is_ok()) {
            scene.draw(&mut ctx);
        }
        if let Some(s) = stash {
            input::unblock_frame();
            ctx.ui.put_input(s);
        }
        if let Some(p) = &pad_prompt {
            p.draw(&ctx);
        }
        if ctx.gfx.ui_offset != Vec2::ZERO {
            ctx.gfx.ui_offset = Vec2::ZERO;
            ctx.gfx.resume_scene();
        }
        // Online toasts on menus (not over a song or a recording).
        if !ctx.recording && !matches!(scene.name(), "game" | "loading" | "boot" | "logos") {
            scenes::draw_toasts(&ctx);
        }
        ctx.draw_transition();
        testbuild::draw_watermark(&ctx);
        dev::DevConsole::draw(&mut ctx);
        mouse_seen |= ctx.ui.mouse_moved;
        // Recordings hide the pointer, but the setup's shows its own moving between the choices.
        let rec_pointer = onb_rec && scene.name() == "onboarding";
        cursor::update();
        if mouse_seen && scene.show_cursor() && (!ctx.recording || rec_pointer) && !prompts::active() && (cursor::inside() || ctx.recording) {
            ctx.draw_cursor();
        }

        if ctx.gfx.split.is_some() {
            ctx.gfx.present_split();
        } else if let Some(cap) = &ctx.gfx.capture {
            // Preview of the offscreen frame in the window.
            set_default_camera();
            clear_background(BLACK);
            draw_texture_ex(&cap.texture, 0.0, 0.0, WHITE, DrawTextureParams { dest_size: Some(vec2(screen_width(), screen_height())), ..Default::default() });
            draw_text(&format!("RECORDING {:.1}s", rec_frame as f64 / ctx.rec_fps), 12.0, 28.0, 28.0, RED);
        }
        if ctx.settings.show_fps && shot.is_none() && rec.is_none() {
            draw_text(&format!("{:.0} FPS", ctx.fps_avg), 10.0, 20.0, 20.0, YELLOW);
        }
        ctx.end_frame_sounds();

        if let (Some(s), Some(t)) = (&shot, scene.song_time()) {
            if shot_i < shot_at.len() && t >= shot_at[shot_i] {
                let p = s.path.replace(".png", &format!("_{shot_i}.png"));
                ctx.gfx.screenshot(&p);
                println!("saved {p} at song time {t:.2}");
                shot_i += 1;
                if shot_i == shot_at.len() {
                    break;
                }
            }
        }
        if let Some(s) = &shot {
            if !shot_at.is_empty() {
                // Timed shots decide when to stop.
            } else if ctx.frame % 60 == 0 {
                elog!("[shot] frame {} scene {} fps {:.1}", ctx.frame, scene.name(), ctx.fps_avg);
            }
            if ctx.frame == s.frames {
                ctx.gfx.screenshot(&s.path);
                println!("saved {}", s.path);
                break;
            }
        }
        if ctx.quit {
            break;
        }
        testbuild::protect_window(&mut window_protected);
        next_frame().await;
    }
    if let (Some(r), Some(rc)) = (recorder, &rec) {
        r.finish(&ctx, &rc.out);
        return;
    }
    ctx.presence.shutdown();
    ctx.settings.save();
}
