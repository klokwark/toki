//! The Studio's side of the MCP server (src/mcp/): tool calls run here against the open level,
//! on the main thread, each change as one named undo step ("Claude: …") so the person sees it
//! happen in the Studio and can take it back. Also the Claude menu (dev machines only).

use serde_json::{json, Map, Value};
use toki_level::doc::{layer_specs, Ease, Key, Layer, LevelDoc, LyricStyle, ModRef, Modulator, PropSpec, Props, Track, Trigger, Value as DocValue, CAMERA_PROPS, LANE_PROPS, POST_PROPS, STAGE_PROPS};

use super::commands::{Command, Menu};
use super::icons::Icon;
use super::project::LyricWord;
use super::viewport::Mode;
use super::*;
use crate::chart::{ARC_RANGE, CURVE_RANGE, FROM_RANGE, SPEED_RANGE, SWING_RANGE};
use crate::mcp::{self, Call, ToolResult};

/// A screenshot waits a few frames for the preview to show the asked-for time.
pub struct Shot {
    call: Call,
    frames: u32,
}

impl Studio {
    /// A tool call from Claude. Returns it when the app should answer instead (library,
    /// opening another song).
    pub fn handle_mcp(&mut self, ctx: &mut Ctx, call: Call) -> Option<Call> {
        let r = match call.tool.as_str() {
            "list_songs" | "import_song" | "get_reference" => return Some(call),
            "open_song" => {
                if self.p.dirty() && call.bool("discard_changes") != Some(true) {
                    Err("The open level has unsaved changes: save first, or pass discard_changes: true.".to_string())
                } else {
                    return Some(call);
                }
            }
            "screenshot" => {
                if let Some(t) = call.f64("time") {
                    let t = t.clamp(0.0, self.p.duration());
                    self.stop(ctx);
                    self.seek(ctx, t);
                }
                if let Some(d) = crate::mcp::app::difficulty(call.str("difficulty")) {
                    self.set_diff(d);
                }
                self.view.mode = Mode::Game;
                if let Some(old) = self.mcp_shot.take() {
                    old.call.reply(ToolResult::error("Replaced by a newer screenshot request."));
                }
                self.mcp_shot = Some(Shot { call, frames: 4 });
                return None;
            }
            "status" => Ok(ToolResult::json(&self.mcp_status())),
            "get_level" => self.mcp_get_level(&call),
            "get_balls" => self.mcp_get_balls(&call),
            "get_analysis" => Ok(self.mcp_analysis(&call)),
            "validate" => Ok(self.mcp_validate(&call)),
            "stats" => Ok(self.mcp_stats(&call)),
            "list_commands" => Ok(ToolResult::json(&json!(self
                .cmds
                .iter()
                .filter(|c| c.menu != Menu::Claude)
                .map(|c| json!({ "id": c.id, "label": c.label, "menu": format!("{:?}", c.menu), "keys": c.keys, "enabled": (c.enabled)(self) }))
                .collect::<Vec<_>>()))),
            "edit_balls" => self.mcp_edit_balls(&call),
            "select" => self.mcp_select(ctx, &call),
            "run_command" => self.mcp_run_command(ctx, &call),
            "set_timing" => self.mcp_set_timing(&call),
            "edit_show" => self.mcp_edit_show(&call),
            "edit_visuals" => self.mcp_edit_visuals(&call),
            "patch_level" => self.mcp_patch_level(&call),
            "set_lyrics" => self.mcp_set_lyrics(&call),
            "transcribe" => self.mcp_transcribe(&call),
            "transcription_status" => Ok(self.mcp_transcription_status()),
            "set_song_info" => self.mcp_song_info(ctx, &call),
            "add_asset" => self.mcp_add_asset(&call),
            "transport" => self.mcp_transport(ctx, &call),
            "set_view" => self.mcp_set_view(&call),
            "play_test" => {
                if let Some(t) = call.f64("from") {
                    self.t = t.clamp(0.0, self.p.duration());
                }
                self.test_play(ctx);
                Ok(ToolResult::text(format!("Play-test started at {:.2} s; Esc brings the player back to the Studio.", self.t)))
            }
            "history" => self.mcp_history(&call),
            "save" => {
                self.save(ctx);
                if self.p.dirty() {
                    Err("Couldn't save (see the Studio's status bar).".into())
                } else {
                    Ok(ToolResult::text("Saved."))
                }
            }
            "revert" => {
                self.revert();
                Ok(ToolResult::text("Reverted to the last save."))
            }
            "export_toki" => {
                if !crate::dev::dev_machine() {
                    Err("Exporting packages is for dev machines.".into())
                } else {
                    self.export_to(ctx, None);
                    Ok(ToolResult::text(format!("Exported {}.toki next to the song folder (see the status bar).", self.p.entry.id)))
                }
            }
            _ => return Some(call),
        };
        call.reply(r.unwrap_or_else(ToolResult::error));
        None
    }

    /// Every frame: a screenshot that waited for the preview.
    pub(super) fn mcp_tick(&mut self) {
        let Some(shot) = self.mcp_shot.as_mut() else { return };
        if shot.frames > 0 {
            shot.frames -= 1;
            return;
        }
        let shot = self.mcp_shot.take().unwrap();
        let Some(tex) = self.view.preview() else {
            return shot.call.reply(ToolResult::error("The game preview isn't running (it may still be loading)."));
        };
        let img = tex.get_texture_data();
        let (w, h) = (img.width as u32, img.height as u32);
        let Some(mut rgba) = image::RgbaImage::from_raw(w, h, img.bytes.clone()) else {
            return shot.call.reply(ToolResult::error("Couldn't read the preview."));
        };
        for p in rgba.pixels_mut() {
            p.0[3] = 255;
        }
        let rgba = if w > 1280 { image::imageops::resize(&rgba, 1280, (h as f32 * 1280.0 / w as f32) as u32, image::imageops::FilterType::Triangle) } else { rgba };
        let mut png = Vec::new();
        if image::DynamicImage::ImageRgba8(rgba).write_to(&mut std::io::Cursor::new(&mut png), image::ImageOutputFormat::Png).is_err() {
            return shot.call.reply(ToolResult::error("Couldn't encode the screenshot."));
        }
        let caption = format!("{} at {:.2} s ({}), what a player sees.", self.p.entry.meta.title, self.t, self.diff.name().to_lowercase());
        shot.call.reply(ToolResult::image(png, caption));
    }

    fn set_diff(&mut self, d: Difficulty) {
        if d != self.diff {
            self.diff = d;
            self.sel = Sel::None;
            self.fix_selection();
        }
    }

    fn diff_arg(&self, c: &Call) -> Result<Difficulty, String> {
        match c.str("difficulty") {
            None => Ok(self.diff),
            Some(n) => crate::mcp::app::difficulty(Some(n)).ok_or_else(|| format!("Unknown difficulty {n:?} (easy, normal, hard, expert, ultra).")),
        }
    }

    // ------------------------------------------------------------ reading

    fn mcp_status(&self) -> Value {
        let (undo, redo) = {
            let mut p = self.p.clone();
            let (u, r) = p.history();
            (u.iter().rev().take(10).map(|s| s.to_string()).collect::<Vec<_>>(), r.iter().take(10).map(|s| s.to_string()).collect::<Vec<_>>())
        };
        json!({
            "scene": "studio",
            "studio_open": true,
            "song": { "id": self.p.entry.id, "title": self.p.entry.meta.title, "artist": self.p.entry.meta.artist, "length": self.p.duration() },
            "difficulty": self.diff.name().to_lowercase(),
            "playhead": self.t,
            "playing": self.playing,
            "rate": self.rate,
            "loop": if self.looping { json!({ "from": self.loop_in, "to": self.loop_out }) } else { Value::Null },
            "selection": self.sel_json(),
            "view": self.view.mode.name(),
            "unsaved_changes": self.p.dirty(),
            "undo": undo,
            "redo": redo,
            "edits_allowed": mcp::edits_allowed(),
            "transcribing": self.lyr.job.as_ref().map(|j| j.progress()),
        })
    }

    fn sel_json(&self) -> Value {
        match &self.sel {
            Sel::None => json!({ "kind": "none" }),
            Sel::Lyrics => json!({ "kind": "lyrics" }),
            Sel::Notes(v) => json!({ "kind": "balls", "indices": v }),
            Sel::Target(t) => json!({ "kind": "target", "target": target_name(t) }),
            Sel::Key { target, prop, idx } => json!({ "kind": "key", "target": target_name(target), "prop": prop, "index": idx }),
            Sel::Section(i) => json!({ "kind": "section", "index": i }),
            Sel::Word(i) => json!({ "kind": "word", "index": i }),
            Sel::Modulator(i) => json!({ "kind": "modulator", "index": i }),
            Sel::Trigger(i) => json!({ "kind": "trigger", "index": i }),
            Sel::Marker(i) => json!({ "kind": "marker", "index": i }),
        }
    }

    fn mcp_get_level(&self, c: &Call) -> Result<ToolResult, String> {
        let d = self.diff_arg(c)?;
        let include: Vec<String> = c.args.get("include").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_else(|| vec!["summary".into()]);
        let l = &self.p.level;
        let mut out = Map::new();
        for part in &include {
            let v = match part.as_str() {
                "summary" => {
                    let animated: Vec<&str> = ["camera", "lane", "stage", "post"].into_iter().filter(|t| props_of(&l.doc, t).is_some_and(|p| !p.is_empty())).collect();
                    let charts: Vec<Value> = Difficulty::WITH_ULTRA
                        .into_iter()
                        .filter(|d| l.has[d.index()] || !l.notes[d.index()].is_empty())
                        .map(|d| json!({ "difficulty": d.name().to_lowercase(), "balls": l.notes[d.index()].len() }))
                        .collect();
                    json!({
                        "song": { "id": self.p.entry.id, "title": self.p.entry.meta.title, "artist": self.p.entry.meta.artist, "genre": self.p.entry.meta.genre, "moods": self.p.entry.meta.moods },
                        "length": self.p.duration(),
                        "bpm": l.bpm,
                        "offset": l.offset,
                        "sections": l.show.parts,
                        "charts": charts,
                        "visuals": { "layers": l.doc.layers.iter().map(|x| json!({ "id": x.id, "name": x.name, "kind": x.kind, "space": x.space })).collect::<Vec<_>>(), "modulators": l.doc.modulators.len(), "triggers": l.doc.triggers.len(), "animated_targets": animated },
                        "lyrics": { "words": l.words.len(), "style": l.doc.lyrics.mode },
                        "unsaved_changes": self.p.dirty(),
                    })
                }
                "timing" => json!({ "bpm": l.bpm, "offset": l.offset, "beat": 60.0 / l.bpm.max(1.0) }),
                "show" => serde_json::to_value(&l.show).map_err(|e| e.to_string())?,
                "doc" => serde_json::to_value(&l.doc).map_err(|e| e.to_string())?,
                "words" => serde_json::to_value(&l.words).map_err(|e| e.to_string())?,
                "notes" => notes_json(&l.notes[d.index()], None, None, &[]),
                other => return Err(format!("Unknown part {other:?}.")),
            };
            out.insert(part.clone(), v);
        }
        Ok(ToolResult::json(&Value::Object(out)))
    }

    fn mcp_get_balls(&self, c: &Call) -> Result<ToolResult, String> {
        let d = self.diff_arg(c)?;
        let kinds: Vec<String> = c.args.get("kinds").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_lowercase())).collect()).unwrap_or_default();
        let v = notes_json(&self.p.level.notes[d.index()], c.f64("from"), c.f64("to"), &kinds);
        Ok(ToolResult::json(&json!({ "difficulty": d.name().to_lowercase(), "balls": v })))
    }

    fn mcp_analysis(&self, c: &Call) -> ToolResult {
        let a = &self.p.song.analysis;
        let dur = self.p.duration();
        let from = c.f64("from").unwrap_or(0.0).clamp(0.0, dur);
        let to = c.f64("to").unwrap_or(dur).clamp(from, dur);
        let mut step = c.f64("step").unwrap_or(0.25).max(0.02);
        // Keep the answer readable: at most ~1500 samples per curve.
        if (to - from) / step > 1500.0 {
            step = (to - from) / 1500.0;
        }
        let l = &self.p.level;
        let beat = 60.0 / l.bpm.max(1.0);
        let mut beats = Vec::new();
        let mut bars = Vec::new();
        let k0 = ((from - l.offset) / beat).ceil() as i64;
        let mut k = k0;
        loop {
            let t = l.offset + k as f64 * beat;
            if t > to || beats.len() > 4000 {
                break;
            }
            if t >= 0.0 {
                beats.push(round3(t));
                if k.rem_euclid(4) == 0 {
                    bars.push(round3(t));
                }
            }
            k += 1;
        }
        let at = |v: &Vec<f32>, t: f64| -> f32 {
            if v.is_empty() || a.fps <= 0.0 {
                return 0.0;
            }
            let i = (((t - a.t0) * a.fps).round().max(0.0) as usize).min(v.len() - 1);
            (v[i] * 1000.0).round() / 1000.0
        };
        let mut times = Vec::new();
        let mut t = from;
        while t <= to {
            times.push(t);
            t += step;
        }
        let curve = |v: &Vec<f32>| times.iter().map(|t| at(v, *t)).collect::<Vec<_>>();
        let hits = |v: &[(f64, f32)]| v.iter().filter(|(t, _)| *t >= from && *t <= to).map(|(t, s)| json!([round3(*t), (s * 100.0).round() / 100.0])).collect::<Vec<_>>();
        ToolResult::json(&json!({
            "from": from, "to": to, "bpm": l.bpm, "offset": l.offset, "beat": beat,
            "beats": beats, "bars": bars,
            "sections": l.show.parts.iter().filter(|p| p.end > from && p.t < to).collect::<Vec<_>>(),
            "kicks": hits(&l.show.kicks), "snares": hits(&l.show.snares),
            "curves": {
                "step": step, "start": from,
                "energy": curve(&a.intensity), "loudness": curve(&a.loud), "bass": curve(&a.low), "mids": curve(&a.mid), "highs": curve(&a.high), "onsets": curve(&a.onset),
                "pitch": curve(&a.pitch),
            },
            "notes": "Curves are 0..1-ish per step from `start`; pitch is the melody (0 = none). kicks / snares: [time, strength].",
        }))
    }

    fn check(&self, d: Difficulty) -> Vec<validate::Issue> {
        let c = validate::Check { diff: d, duration: self.p.duration(), bpm: self.p.level.bpm, offset: self.p.level.offset, show: &self.p.level.show, doc: &self.p.level.doc, song_dir: &self.p.entry.dir };
        let mut v = validate::check_chart(&self.p.level.notes[d.index()], &c);
        v.extend(validate::check_doc(&c));
        v.sort_by(|a, b| a.severity.cmp(&b.severity).then(a.t.total_cmp(&b.t)));
        v
    }

    fn mcp_validate(&self, c: &Call) -> ToolResult {
        let d = match self.diff_arg(c) {
            Ok(d) => d,
            Err(e) => return ToolResult::error(e),
        };
        let issues = self.check(d);
        let list: Vec<Value> = issues.iter().map(|i| json!({ "severity": format!("{:?}", i.severity).to_lowercase(), "t": round3(i.t), "code": i.code, "balls": i.notes, "message": i.message, "auto_fix": i.fix.is_some() })).collect();
        ToolResult::json(&json!({ "difficulty": d.name().to_lowercase(), "count": list.len(), "issues": list }))
    }

    fn mcp_stats(&self, c: &Call) -> ToolResult {
        let d = match self.diff_arg(c) {
            Ok(d) => d,
            Err(e) => return ToolResult::error(e),
        };
        let s = stats::compute(&self.p.level.notes[d.index()], d, self.p.duration(), &self.p.level.show);
        ToolResult::json(&json!({
            "difficulty": d.name().to_lowercase(),
            "balls": s.count,
            "per_kind": s.per_kind.iter().map(|(k, n)| json!({ k.name(): n })).collect::<Vec<_>>(),
            "level": s.level,
            "avg_per_second": (s.avg_nps * 100.0).round() / 100.0,
            "peak_per_second": s.peak_nps,
            "max_jump": s.max_jump,
            "mean_gap": round3(s.mean_gap),
            "per_second": s.nps,
        }))
    }

    // ------------------------------------------------------------ editing

    fn mcp_edit_balls(&mut self, c: &Call) -> Result<ToolResult, String> {
        let d = self.diff_arg(c)?;
        let old = self.p.level.notes[d.index()].clone();
        let mut keep: Vec<Option<Note>> = old.iter().copied().map(Some).collect();
        let mut changed = 0;
        if let Some(ups) = c.args.get("update").and_then(Value::as_array) {
            for u in ups {
                let i = u.get("index").and_then(Value::as_u64).ok_or("every update needs an index")? as usize;
                let n = keep.get(i).copied().flatten().ok_or_else(|| format!("no ball {i}"))?;
                let mut v = serde_json::to_value(n).map_err(|e| e.to_string())?;
                for (k, x) in u.as_object().into_iter().flatten().filter(|(k, _)| *k != "index") {
                    if x.is_null() {
                        v.as_object_mut().map(|m| m.remove(k));
                    } else {
                        v[k] = x.clone();
                    }
                }
                let n: Note = serde_json::from_value(v).map_err(|e| format!("ball {i}: {e}"))?;
                keep[i] = Some(clamp_note(n));
                changed += 1;
            }
        }
        if let Some(del) = c.args.get("delete").and_then(Value::as_array) {
            for x in del {
                let i = x.as_u64().ok_or("delete takes ball indexes")? as usize;
                if i >= keep.len() {
                    return Err(format!("no ball {i}"));
                }
                keep[i] = None;
                changed += 1;
            }
        }
        if let Some(cl) = c.args.get("clear") {
            let from = cl.get("from").and_then(Value::as_f64).unwrap_or(f64::NEG_INFINITY);
            let to = cl.get("to").and_then(Value::as_f64).unwrap_or(f64::INFINITY);
            for k in keep.iter_mut() {
                if k.is_some_and(|n| n.t >= from && n.t < to) {
                    *k = None;
                    changed += 1;
                }
            }
        }
        let mut notes: Vec<Note> = keep.into_iter().flatten().collect();
        if let Some(adds) = c.args.get("add").and_then(Value::as_array) {
            for (j, a) in adds.iter().enumerate() {
                let n: Note = serde_json::from_value(a.clone()).map_err(|e| format!("add[{j}]: {e} (needs t and x)"))?;
                if !(n.t.is_finite() && n.t >= 0.0 && n.t <= self.p.duration() + 1.0) {
                    return Err(format!("add[{j}]: t {} is outside the song", n.t));
                }
                notes.push(clamp_note(n));
                changed += 1;
            }
        }
        if changed == 0 {
            return Ok(ToolResult::text("Nothing to change."));
        }
        notes.sort_by(|a, b| a.t.total_cmp(&b.t));
        let label = c.str("label").unwrap_or("Edit balls");
        self.p.checkpoint_named(&format!("Claude: {label}"));
        self.p.level.notes[d.index()] = notes;
        self.p.level.has[d.index()] = true;
        self.sel = Sel::None;
        self.set_diff(d);
        self.say(format!("Claude: {label}"), MINT);
        let n = self.p.level.notes[d.index()].len();
        let errors = self.check(d).iter().filter(|i| i.severity == validate::Severity::Error).count();
        Ok(ToolResult::text(format!("{} now has {n} balls ({changed} changes).{}", d.name().to_lowercase(), if errors > 0 { format!(" The validator reports {errors} errors: run validate.") } else { String::new() })))
    }

    fn mcp_select(&mut self, ctx: &mut Ctx, c: &Call) -> Result<ToolResult, String> {
        if c.args.get("difficulty").is_some() {
            let d = self.diff_arg(c)?;
            self.set_diff(d);
        }
        if let Some(t) = c.f64("time") {
            self.seek(ctx, t);
        }
        if c.bool("none") == Some(true) {
            self.sel = Sel::None;
        } else if let Some(t) = c.str("target") {
            self.sel = match t {
                "lyrics" => Sel::Lyrics,
                "camera" => Sel::Target(Target::Camera),
                "lane" => Sel::Target(Target::Lane),
                "stage" => Sel::Target(Target::Stage),
                "post" => Sel::Target(Target::Post),
                id if self.p.level.doc.layer(id).is_some() => Sel::Target(Target::Layer(id.to_string())),
                id => return Err(format!("No target {id:?} (camera, lane, stage, post, lyrics or a layer id).")),
            };
        } else {
            let kinds: Vec<String> = c.args.get("kinds").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_lowercase())).collect()).unwrap_or_default();
            let (from, to) = (c.f64("from"), c.f64("to"));
            let picked: Option<Vec<usize>> = c.args.get("indices").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_u64().map(|x| x as usize)).collect());
            let notes = self.notes();
            let idx: Vec<usize> = (0..notes.len())
                .filter(|i| picked.as_ref().map(|p| p.contains(i)).unwrap_or(true))
                .filter(|i| from.is_none_or(|f| notes[*i].t >= f) && to.is_none_or(|t| notes[*i].t < t))
                .filter(|i| kinds.is_empty() || kinds.iter().any(|k| k == notes[*i].kind.name()))
                .collect();
            self.sel = if idx.is_empty() { Sel::None } else { Sel::Notes(idx) };
        }
        self.fix_selection();
        Ok(ToolResult::json(&json!({ "selection": self.sel_json() })))
    }

    fn mcp_run_command(&mut self, ctx: &mut Ctx, c: &Call) -> Result<ToolResult, String> {
        let id = c.str("id").unwrap_or("");
        let cmd = self.cmds.iter().find(|x| x.id == id).copied().ok_or_else(|| format!("No command {id:?} (list_commands)."))?;
        if cmd.menu == Menu::Claude {
            return Err("That's the Claude menu itself.".into());
        }
        let n = c.args.get("repeat").and_then(Value::as_u64).unwrap_or(1).clamp(1, 32);
        for _ in 0..n {
            if !(cmd.enabled)(self) {
                return Err(format!("{} isn't available now (it may need a selection: see select).", cmd.label));
            }
            self.p.name_next(&format!("Claude: {}", cmd.label));
            (cmd.run)(self, ctx);
        }
        Ok(ToolResult::text(format!("Ran {}{}.", cmd.label, if n > 1 { format!(" ×{n}") } else { String::new() })))
    }

    fn mcp_set_timing(&mut self, c: &Call) -> Result<ToolResult, String> {
        let bpm = c.f64("bpm");
        let offset = c.f64("offset");
        if bpm.is_some_and(|b| !(30.0..=400.0).contains(&b)) {
            return Err("BPM must be 30..400.".into());
        }
        self.p.checkpoint_named("Claude: Timing");
        if let Some(b) = bpm {
            self.p.level.bpm = b;
        }
        if let Some(o) = offset {
            self.p.level.offset = o;
        }
        Ok(ToolResult::text(format!("BPM {:.3}, first beat at {:.3} s.", self.p.level.bpm, self.p.level.offset)))
    }

    fn mcp_edit_show(&mut self, c: &Call) -> Result<ToolResult, String> {
        let mut show = self.p.level.show.clone();
        let parse = |k: &str| -> Result<Option<Value>, String> { Ok(c.args.get(k).cloned()) };
        if let Some(v) = parse("parts")? {
            show.parts = serde_json::from_value(v).map_err(|e| format!("parts: {e}"))?;
            show.parts.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
        if let Some(v) = parse("cues")? {
            show.cues = serde_json::from_value(v).map_err(|e| format!("cues: {e}"))?;
        }
        if let Some(v) = parse("kicks")? {
            show.kicks = serde_json::from_value(v).map_err(|e| format!("kicks: {e}"))?;
        }
        if let Some(v) = parse("snares")? {
            show.snares = serde_json::from_value(v).map_err(|e| format!("snares: {e}"))?;
        }
        if let Some(v) = parse("flips")? {
            show.flips = serde_json::from_value(v).map_err(|e| format!("flips: {e}"))?;
        }
        self.p.checkpoint_named("Claude: Show");
        self.p.level.show = show;
        self.say("Claude: show updated", MINT);
        Ok(ToolResult::text(format!("Show: {} sections, {} cues, {} kicks, {} snares, {} flips.", self.p.level.show.parts.len(), self.p.level.show.cues.len(), self.p.level.show.kicks.len(), self.p.level.show.snares.len(), self.p.level.show.flips.len())))
    }

    fn mcp_edit_visuals(&mut self, c: &Call) -> Result<ToolResult, String> {
        let ops = c.args.get("ops").and_then(Value::as_array).ok_or("ops must be a list")?;
        let mut doc = self.p.level.doc.clone();
        let mut done = Vec::new();
        for (i, op) in ops.iter().enumerate() {
            let r = visual_op(&mut doc, op).map_err(|e| format!("ops[{i}] ({}): {e}", op.get("op").and_then(Value::as_str).unwrap_or("?")))?;
            done.push(r);
        }
        let label = c.str("label").unwrap_or("Visuals");
        self.p.checkpoint_named(&format!("Claude: {label}"));
        self.p.level.doc = doc;
        self.fix_selection();
        self.say(format!("Claude: {label}"), MINT);
        Ok(ToolResult::text(done.join("\n")))
    }

    fn mcp_patch_level(&mut self, c: &Call) -> Result<ToolResult, String> {
        let ops = c.args.get("ops").and_then(Value::as_array).ok_or("ops must be a list")?;
        let mut v = serde_json::to_value(&self.p.level).map_err(|e| e.to_string())?;
        for (i, op) in ops.iter().enumerate() {
            json_patch(&mut v, op).map_err(|e| format!("ops[{i}]: {e}"))?;
        }
        let level: project::Level = serde_json::from_value(v).map_err(|e| format!("the patched level isn't valid: {e}"))?;
        let label = c.str("label").unwrap_or("Patch");
        self.p.checkpoint_named(&format!("Claude: {label}"));
        self.p.level = level;
        for n in self.p.level.notes.iter_mut() {
            n.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
        self.sel = Sel::None;
        self.say(format!("Claude: {label}"), MINT);
        Ok(ToolResult::text(format!("Applied {} operations.", ops.len())))
    }

    fn mcp_set_lyrics(&mut self, c: &Call) -> Result<ToolResult, String> {
        let mut words: Vec<LyricWord> = serde_json::from_value(c.args.get("words").cloned().unwrap_or(Value::Null)).map_err(|e| format!("words: {e}"))?;
        words.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.p.checkpoint_named("Claude: Lyrics");
        let n = words.len();
        self.p.level.words = words;
        Ok(ToolResult::text(format!("{n} words set.")))
    }

    fn mcp_transcribe(&mut self, c: &Call) -> Result<ToolResult, String> {
        if self.lyr.job.is_some() {
            return Err("Lyric detection is already running (transcription_status).".into());
        }
        if !crate::lyrics::model_bundled() {
            return Err("Lyric detection isn't available in this build (Mac builds leave it out).".into());
        }
        if let Some(t) = c.str("lyrics") {
            self.lyr.text = t.to_string();
        }
        self.lyr.error = None;
        self.lyr.job = Some(crate::lyrics::Transcription::start(self.p.song.buffer.clone(), &self.lyr.text, c.str("language")));
        self.say("Claude started Whisper", MINT);
        Ok(ToolResult::text("Whisper is listening (about a minute). The words go into the level when it's done; poll transcription_status."))
    }

    fn mcp_transcription_status(&self) -> ToolResult {
        match (&self.lyr.job, &self.lyr.error) {
            (Some(j), _) => ToolResult::json(&json!({ "running": true, "progress": j.progress() })),
            (None, Some(e)) => ToolResult::json(&json!({ "running": false, "error": e })),
            (None, None) => ToolResult::json(&json!({ "running": false, "words": self.p.level.words.len() })),
        }
    }

    fn mcp_song_info(&mut self, ctx: &mut Ctx, c: &Call) -> Result<ToolResult, String> {
        if self.p.entry.pkg.is_some() {
            return Err("A sealed package's details can't change.".into());
        }
        let m = &mut self.p.entry.meta;
        if let Some(s) = c.str("title") {
            m.title = s.to_string();
        }
        if let Some(s) = c.str("artist") {
            m.artist = s.to_string();
        }
        if let Some(s) = c.str("genre") {
            m.genre = s.to_string();
        }
        if let Some(a) = c.args.get("moods").and_then(Value::as_array) {
            m.moods = a.iter().filter_map(|v| v.as_str().map(String::from)).take(crate::song::MOODS_MAX).collect();
        }
        if let Some(p) = c.f64("preview_start") {
            m.preview_start = p.max(0.0);
        }
        let meta = m.clone();
        self.p.entry.save_meta()?;
        if let Some(e) = ctx.lib.find_mut(&self.p.entry.id) {
            e.meta = meta;
        }
        Ok(ToolResult::text("Song details saved to song.json."))
    }

    fn mcp_add_asset(&mut self, c: &Call) -> Result<ToolResult, String> {
        if self.p.entry.pkg.is_some() {
            return Err("A sealed package can't take files.".into());
        }
        let name = c.str("name").unwrap_or("");
        let ok_name = !name.is_empty() && !name.contains(['/', '\\']) && !name.starts_with('.') && [".png", ".jpg", ".jpeg"].iter().any(|x| name.to_lowercase().ends_with(x));
        if !ok_name {
            return Err("name must be a plain file name ending in .png, .jpg or .jpeg".into());
        }
        let bytes = match (c.str("path"), c.str("data")) {
            (Some(p), _) => std::fs::read(p).map_err(|e| format!("{p}: {e}"))?,
            (None, Some(d)) => mcp::base64_decode(d).ok_or("data isn't valid base64")?,
            (None, None) => return Err("give a path or base64 data".into()),
        };
        let img = image::load_from_memory(&bytes).map_err(|e| format!("not a picture Euphonia can read: {e}"))?;
        std::fs::write(self.p.entry.dir.join(name), &bytes).map_err(|e| e.to_string())?;
        Ok(ToolResult::text(format!("{name} ({}×{}) is in the song folder: use it as an image layer's asset.", img.width(), img.height())))
    }

    fn mcp_transport(&mut self, ctx: &mut Ctx, c: &Call) -> Result<ToolResult, String> {
        match c.str("action").unwrap_or("") {
            "play" => {
                if let Some(t) = c.f64("time") {
                    self.seek(ctx, t);
                }
                if !self.playing {
                    self.play(ctx);
                }
            }
            "pause" => {
                if self.playing {
                    self.stop(ctx);
                }
            }
            "seek" => self.seek(ctx, c.f64("time").ok_or("seek needs time")?),
            "rate" => self.set_rate(ctx, c.f64("rate").ok_or("rate needs rate")?.clamp(0.25, 2.0) as f32),
            "loop" => match (c.f64("from"), c.f64("to")) {
                (Some(a), Some(b)) if b > a => {
                    self.loop_in = a;
                    self.loop_out = b;
                    self.looping = true;
                }
                _ => self.looping = false,
            },
            a => return Err(format!("Unknown action {a:?}.")),
        }
        Ok(ToolResult::json(&json!({ "playhead": self.t, "playing": self.playing, "rate": self.rate, "looping": self.looping })))
    }

    fn mcp_set_view(&mut self, c: &Call) -> Result<ToolResult, String> {
        if c.args.get("difficulty").is_some() {
            let d = self.diff_arg(c)?;
            self.set_diff(d);
        }
        match c.str("mode") {
            Some("game") => self.view.mode = Mode::Game,
            Some("top") => self.view.mode = Mode::Top,
            Some("side") => self.view.mode = Mode::Side,
            Some(m) => return Err(format!("Unknown mode {m:?}.")),
            None => {}
        }
        match c.str("fit") {
            Some("song") => self.fit_song(),
            Some("selection") => self.fit_selection(),
            _ => {}
        }
        Ok(ToolResult::json(&json!({ "difficulty": self.diff.name().to_lowercase(), "mode": self.view.mode.name() })))
    }

    fn mcp_history(&mut self, c: &Call) -> Result<ToolResult, String> {
        let steps = c.args.get("steps").and_then(Value::as_u64).unwrap_or(1).clamp(1, 50);
        match c.str("action").unwrap_or("") {
            "undo" => (0..steps).for_each(|_| self.undo()),
            "redo" => (0..steps).for_each(|_| self.redo()),
            "list" => {}
            a => return Err(format!("Unknown action {a:?}.")),
        }
        let (u, r) = self.p.history();
        Ok(ToolResult::json(&json!({ "undo": u.iter().rev().take(20).collect::<Vec<_>>(), "redo": r.iter().take(20).collect::<Vec<_>>() })))
    }
}

// ---------------------------------------------------------------- helpers

fn round3(t: f64) -> f64 {
    (t * 1000.0).round() / 1000.0
}

fn target_name(t: &Target) -> String {
    match t {
        Target::Camera => "camera".into(),
        Target::Lane => "lane".into(),
        Target::Stage => "stage".into(),
        Target::Post => "post".into(),
        Target::Layer(id) => id.clone(),
    }
}

fn notes_json(notes: &[Note], from: Option<f64>, to: Option<f64>, kinds: &[String]) -> Value {
    notes
        .iter()
        .enumerate()
        .filter(|(_, n)| from.is_none_or(|f| n.t >= f) && to.is_none_or(|t| n.t < t))
        .filter(|(_, n)| kinds.is_empty() || kinds.iter().any(|k| k == n.kind.name()))
        .map(|(i, n)| {
            let mut v = serde_json::to_value(n).unwrap_or_default();
            v["index"] = json!(i);
            v
        })
        .collect::<Vec<_>>()
        .into()
}

/// Flight controls and positions inside their ranges.
fn clamp_note(mut n: Note) -> Note {
    let c = |v: Option<f32>, r: (f32, f32)| v.map(|x| x.clamp(r.0, r.1));
    n.x = n.x.clamp(-1.0, 1.0);
    n.end_x = n.end_x.map(|x| x.clamp(-1.0, 1.0));
    if let Some(e) = n.end_t {
        if e <= n.t {
            n.end_t = Some(n.t + 0.25);
        }
    }
    n.from = c(n.from, FROM_RANGE);
    n.curve = c(n.curve, CURVE_RANGE);
    n.swing = c(n.swing, SWING_RANGE);
    n.arc = c(n.arc, ARC_RANGE);
    n.speed = c(n.speed, SPEED_RANGE);
    n.bank = n.bank.map(|b| b.clamp(-1.0, 1.0));
    n
}

fn props_of<'a>(doc: &'a LevelDoc, target: &str) -> Option<&'a Props> {
    Some(match target {
        "camera" => &doc.camera,
        "lane" => &doc.lane,
        "stage" => &doc.stage,
        "post" => &doc.post,
        id => &doc.layer(id)?.props,
    })
}

/// The props of a target and the specs that say which exist.
fn target_mut<'a>(doc: &'a mut LevelDoc, target: &str) -> Result<(&'a mut Props, Vec<PropSpec>), String> {
    Ok(match target {
        "camera" => (&mut doc.camera, CAMERA_PROPS.to_vec()),
        "lane" => (&mut doc.lane, LANE_PROPS.to_vec()),
        "stage" => (&mut doc.stage, STAGE_PROPS.to_vec()),
        "post" => (&mut doc.post, POST_PROPS.to_vec()),
        id => {
            let l = doc.layer_mut(id).ok_or_else(|| format!("no layer {id:?} (and not camera / lane / stage / post)"))?;
            let specs = layer_specs(l.kind);
            (&mut l.props, specs)
        }
    })
}

/// A number or a colour ([r, g, b] or [r, g, b, a], 0..1).
fn doc_value(v: &Value) -> Result<DocValue, String> {
    match v {
        Value::Number(n) => Ok(DocValue::F(n.as_f64().unwrap_or(0.0) as f32)),
        Value::Array(a) if a.len() == 3 || a.len() == 4 => {
            let f: Vec<f32> = a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            Ok(DocValue::C([f[0], f[1], f[2], *f.get(3).unwrap_or(&1.0)]))
        }
        _ => Err(format!("{v} isn't a number or a colour [r, g, b, a]")),
    }
}

fn keys_of(v: &Value) -> Result<Vec<Key>, String> {
    let arr = v.as_array().ok_or("keys must be a list")?;
    let mut keys = Vec::new();
    for k in arr {
        let t = k.get("t").and_then(Value::as_f64).ok_or("a key needs t")?;
        let v = doc_value(k.get("v").ok_or("a key needs v")?)?;
        let ease: Ease = match k.get("ease") {
            Some(e) => serde_json::from_value(e.clone()).map_err(|e| format!("ease: {e}"))?,
            None => Ease::Linear,
        };
        keys.push(Key { t, v, ease });
    }
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(keys)
}

/// `over` merged onto `base` (objects key by key, anything else replaced).
fn merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            for (k, v) in o {
                merge(b.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (b, o) => *b = o.clone(),
    }
}

fn visual_op(doc: &mut LevelDoc, op: &Value) -> Result<String, String> {
    let s = |k: &str| op.get(k).and_then(Value::as_str);
    match s("op").unwrap_or("") {
        "add_layer" => {
            let given = op.get("layer").ok_or("needs layer")?;
            let mut v = serde_json::to_value(Layer::default()).map_err(|e| e.to_string())?;
            merge(&mut v, given);
            let mut l: Layer = serde_json::from_value(v).map_err(|e| e.to_string())?;
            if l.id.is_empty() {
                l.id = doc.new_id();
            }
            if doc.layer(&l.id).is_some() {
                return Err(format!("a layer {:?} already exists", l.id));
            }
            check_props(&l.props, &layer_specs(l.kind), &l.id)?;
            let id = l.id.clone();
            let at = op.get("index").and_then(Value::as_u64).map(|i| (i as usize).min(doc.layers.len())).unwrap_or(doc.layers.len());
            doc.layers.insert(at, l);
            Ok(format!("added layer {id}"))
        }
        "update_layer" => {
            let id = s("id").ok_or("needs id")?;
            let l = doc.layer_mut(id).ok_or_else(|| format!("no layer {id:?}"))?;
            let mut v = serde_json::to_value(&*l).map_err(|e| e.to_string())?;
            let set = op.get("set").ok_or("needs set")?;
            merge(&mut v, set);
            let n: Layer = serde_json::from_value(v).map_err(|e| e.to_string())?;
            check_props(&n.props, &layer_specs(n.kind), id)?;
            *l = n;
            Ok(format!("updated layer {id}"))
        }
        "remove_layer" => {
            let id = s("id").ok_or("needs id")?;
            let n = doc.layers.len();
            doc.layers.retain(|l| l.id != id);
            if doc.layers.len() == n {
                return Err(format!("no layer {id:?}"));
            }
            Ok(format!("removed layer {id}"))
        }
        "move_layer" => {
            let id = s("id").ok_or("needs id")?;
            let from = doc.layers.iter().position(|l| l.id == id).ok_or_else(|| format!("no layer {id:?}"))?;
            let l = doc.layers.remove(from);
            let to = op.get("index").and_then(Value::as_u64).map(|i| i as usize).unwrap_or(doc.layers.len()).min(doc.layers.len());
            doc.layers.insert(to, l);
            Ok(format!("moved layer {id} to {to}"))
        }
        "set_track" | "add_keys" | "remove_keys" | "remove_track" => {
            let target = s("target").ok_or("needs target")?;
            let prop = s("prop").ok_or("needs prop")?;
            let (props, specs) = target_mut(doc, target)?;
            let spec = specs.iter().find(|p| p.0 == prop).ok_or_else(|| format!("{target} has no prop {prop:?}; it has {}", specs.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")))?;
            match s("op").unwrap() {
                "remove_track" => {
                    props.remove(prop);
                    Ok(format!("{target}.{prop} back to its default"))
                }
                "remove_keys" => {
                    let (a, b) = (op.get("from").and_then(Value::as_f64).unwrap_or(f64::NEG_INFINITY), op.get("to").and_then(Value::as_f64).unwrap_or(f64::INFINITY));
                    let tr = props.get_mut(prop).ok_or_else(|| format!("{target}.{prop} has no track"))?;
                    let before = tr.keys.len();
                    tr.keys.retain(|k| k.t < a || k.t > b);
                    Ok(format!("removed {} keys from {target}.{prop}", before - tr.keys.len()))
                }
                "add_keys" => {
                    let keys = keys_of(op.get("keys").ok_or("needs keys")?)?;
                    let tr = props.entry(prop.to_string()).or_insert_with(|| Track::constant(spec.1));
                    let n = keys.len();
                    for k in keys {
                        tr.set_key(k.t, k.v, k.ease, 1e-3);
                        if let Some(x) = tr.keys.iter_mut().find(|x| (x.t - k.t).abs() <= 1e-3) {
                            x.ease = k.ease;
                        }
                    }
                    Ok(format!("{n} keys on {target}.{prop}"))
                }
                _ => {
                    let tr = props.entry(prop.to_string()).or_insert_with(|| Track::constant(spec.1));
                    if let Some(b) = op.get("base") {
                        tr.base = doc_value(b)?;
                    }
                    if let Some(k) = op.get("keys") {
                        tr.keys = keys_of(k)?;
                    }
                    if let Some(m) = op.get("mods") {
                        tr.mods = serde_json::from_value::<Vec<ModRef>>(m.clone()).map_err(|e| format!("mods: {e}"))?;
                    }
                    Ok(format!("set {target}.{prop}"))
                }
            }
        }
        "set_modulator" => {
            let m: Modulator = serde_json::from_value(op.get("modulator").cloned().ok_or("needs modulator")?).map_err(|e| e.to_string())?;
            let id = m.id.clone();
            match doc.modulators.iter_mut().find(|x| x.id == m.id) {
                Some(x) => *x = m,
                None => doc.modulators.push(m),
            }
            Ok(format!("modulator {id}"))
        }
        "remove_modulator" => {
            let id = s("id").ok_or("needs id")?;
            doc.modulators.retain(|m| m.id != id);
            Ok(format!("removed modulator {id}"))
        }
        "add_trigger" => {
            let t: Trigger = serde_json::from_value(op.get("trigger").cloned().ok_or("needs trigger")?).map_err(|e| e.to_string())?;
            doc.triggers.push(t);
            Ok(format!("trigger {} added", doc.triggers.len() - 1))
        }
        "remove_trigger" => {
            let i = op.get("index").and_then(Value::as_u64).ok_or("needs index")? as usize;
            if i >= doc.triggers.len() {
                return Err(format!("no trigger {i}"));
            }
            doc.triggers.remove(i);
            Ok(format!("removed trigger {i}"))
        }
        "set_lyric_style" => {
            let mut v = serde_json::to_value(&doc.lyrics).map_err(|e| e.to_string())?;
            merge(&mut v, op.get("style").ok_or("needs style")?);
            doc.lyrics = serde_json::from_value::<LyricStyle>(v).map_err(|e| e.to_string())?;
            Ok("lyric style set".into())
        }
        o => Err(format!("unknown op {o:?}")),
    }
}

/// Every prop a layer sets must exist for its kind (the game ignores unknown ones silently).
fn check_props(props: &Props, specs: &[PropSpec], id: &str) -> Result<(), String> {
    for k in props.keys() {
        if !specs.iter().any(|s| s.0 == k) {
            return Err(format!("layer {id:?} has no prop {k:?}; it has {}", specs.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
        }
    }
    Ok(())
}

/// One RFC 6902 operation.
fn json_patch(doc: &mut Value, op: &Value) -> Result<(), String> {
    let kind = op.get("op").and_then(Value::as_str).ok_or("needs op")?;
    let path = op.get("path").and_then(Value::as_str).ok_or("needs path")?;
    match kind {
        "add" => add_at(doc, path, op.get("value").cloned().ok_or("add needs value")?),
        "remove" => remove_at(doc, path).map(|_| ()),
        "replace" => {
            let v = op.get("value").cloned().ok_or("replace needs value")?;
            *doc.pointer_mut(path).ok_or_else(|| format!("nothing at {path}"))? = v;
            Ok(())
        }
        "move" => {
            let from = op.get("from").and_then(Value::as_str).ok_or("move needs from")?;
            let v = remove_at(doc, from)?;
            add_at(doc, path, v)
        }
        "copy" => {
            let from = op.get("from").and_then(Value::as_str).ok_or("copy needs from")?;
            let v = doc.pointer(from).cloned().ok_or_else(|| format!("nothing at {from}"))?;
            add_at(doc, path, v)
        }
        "test" => {
            let want = op.get("value").ok_or("test needs value")?;
            (doc.pointer(path) == Some(want)).then_some(()).ok_or_else(|| format!("test failed at {path}"))
        }
        k => Err(format!("unknown op {k:?}")),
    }
}

fn split_ptr(path: &str) -> Result<(&str, String), String> {
    let i = path.rfind('/').ok_or_else(|| format!("bad path {path:?}"))?;
    Ok((&path[..i], path[i + 1..].replace("~1", "/").replace("~0", "~")))
}

fn add_at(doc: &mut Value, path: &str, v: Value) -> Result<(), String> {
    if path.is_empty() {
        *doc = v;
        return Ok(());
    }
    let (parent, key) = split_ptr(path)?;
    match doc.pointer_mut(parent).ok_or_else(|| format!("nothing at {parent:?}"))? {
        Value::Object(m) => {
            m.insert(key, v);
            Ok(())
        }
        Value::Array(a) => {
            let i = if key == "-" { a.len() } else { key.parse::<usize>().map_err(|_| format!("bad index {key:?}"))? };
            if i > a.len() {
                return Err(format!("index {i} past the end ({})", a.len()));
            }
            a.insert(i, v);
            Ok(())
        }
        _ => Err(format!("{parent:?} is not an object or a list")),
    }
}

fn remove_at(doc: &mut Value, path: &str) -> Result<Value, String> {
    let (parent, key) = split_ptr(path)?;
    match doc.pointer_mut(parent).ok_or_else(|| format!("nothing at {parent:?}"))? {
        Value::Object(m) => m.remove(&key).ok_or_else(|| format!("nothing at {path}")),
        Value::Array(a) => {
            let i = key.parse::<usize>().map_err(|_| format!("bad index {key:?}"))?;
            (i < a.len()).then(|| a.remove(i)).ok_or_else(|| format!("nothing at {path}"))
        }
        _ => Err(format!("{parent:?} is not an object or a list")),
    }
}

// ---------------------------------------------------------------- the Claude menu

fn server_on(_: &Studio) -> bool {
    mcp::running().is_some()
}

/// `claude mcp add` for Claude Code: the bridge is this very executable.
fn code_command() -> String {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "Euphonia".into());
    format!("claude mcp add --scope user euphonia -- \"{exe}\" --mcp")
}

/// Claude Desktop's config file on this computer.
fn desktop_config() -> Option<std::path::PathBuf> {
    if cfg!(target_os = "macos") {
        Some(dirs::home_dir()?.join("Library/Application Support/Claude/claude_desktop_config.json"))
    } else if cfg!(windows) {
        Some(dirs::config_dir()?.join("Claude").join("claude_desktop_config.json"))
    } else {
        Some(dirs::config_dir()?.join("Claude").join("claude_desktop_config.json"))
    }
}

/// Adds (or updates) `mcpServers.euphonia` in Claude Desktop's config (and drops the `toki`
/// entry from before the rename), keeping a backup.
fn setup_desktop() -> Result<String, String> {
    let path = desktop_config().ok_or("can't find the config folder")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cfg: Value = match std::fs::read_to_string(&path) {
        Ok(s) => {
            let _ = std::fs::write(path.with_extension("json.bak"), &s);
            serde_json::from_str(&s).map_err(|e| format!("{} isn't valid JSON: {e}", path.display()))?
        }
        Err(_) => json!({}),
    };
    if !cfg.is_object() {
        cfg = json!({});
    }
    if !cfg["mcpServers"].is_object() {
        cfg["mcpServers"] = json!({});
    }
    if let Some(m) = cfg["mcpServers"].as_object_mut() {
        m.remove("toki");
    }
    cfg["mcpServers"]["euphonia"] = json!({ "command": exe.display().to_string(), "args": ["--mcp"] });
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

pub(super) fn commands() -> Vec<Command> {
    if !crate::dev::dev_machine() {
        return Vec::new();
    }
    vec![
        Command::new("claude_server", "MCP server", Menu::Claude, "", |s, _| {
            if mcp::running().is_some() {
                mcp::stop();
                s.say("Claude: MCP server off", TEXT_DIM);
            } else {
                match mcp::start() {
                    Ok(p) => s.say(format!("Claude: MCP server on 127.0.0.1:{p}"), MINT),
                    Err(e) => s.say(format!("Claude: {e}"), CORAL),
                }
            }
        })
        .icon(Icon::Link)
        .check(server_on),
        Command::new("claude_edits", "Let Claude edit", Menu::Claude, "", |s, _| {
            let on = !mcp::edits_allowed();
            mcp::set_edits_allowed(on);
            s.say(if on { "Claude may edit the level" } else { "Claude can only look" }, TEXT_DIM);
        })
        .icon(Icon::Pen)
        .check(|_| mcp::edits_allowed()),
        Command::new("claude_code", "Copy the Claude Code setup command", Menu::Claude, "", |s, _| {
            macroquad::miniquad::window::clipboard_set(&code_command());
            s.say("Copied: paste it in a terminal, then start Claude Code", MINT);
        })
        .icon(Icon::Duplicate)
        .sep(),
        Command::new("claude_desktop", "Set up Claude Desktop", Menu::Claude, "", |s, _| match setup_desktop() {
            Ok(p) => s.say(format!("Added Euphonia to {p}: restart Claude Desktop"), MINT),
            Err(e) => s.say(format!("Claude Desktop: {e}"), CORAL),
        })
        .icon(Icon::Export),
        Command::new("claude_panel", "Connection and activity", Menu::Claude, "", |s, _| s.mcp_panel = !s.mcp_panel).icon(Icon::Info).sep().check(|s| s.mcp_panel),
    ]
}

impl Studio {
    /// The Claude panel: how to connect, what's connected, what Claude did.
    pub(super) fn draw_claude_panel(&mut self, ctx: &mut Ctx) {
        if !self.mcp_panel {
            return;
        }
        let g = &ctx.gfx;
        let (w, h) = (620.0, 520.0);
        let r = Rect::new(g.vw - w - 24.0, 64.0, w, h);
        draw_rectangle(r.x + 6.0, r.y + 8.0, r.w, r.h, kit::SHADOW);
        draw_rectangle(r.x, r.y, r.w, r.h, kit::PANEL);
        kit::hair(r, kit::HAIR_HI);
        let acc = ctx.stage.accent;
        icons::draw(Icon::Link, vec2(r.x + 26.0, r.y + 28.0), 18.0, acc);
        draw::text_t(g, F::UiBold, "CLAUDE  ·  MCP", r.x + 46.0, r.y + 29.0, 14.0, 0.2, TEXT, Align::Left);
        let close = Rect::new(r.x + r.w - 40.0, r.y + 12.0, 28.0, 28.0);
        let over = close.contains(ctx.ui.mouse);
        icons::draw(Icon::Close, close.center(), 16.0, if over { WHITE } else { TEXT_DIM });
        if over && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            self.mcp_panel = false;
        }
        let mut y = r.y + 64.0;
        let line = |y: &mut f32, s: &str, c: Color, f: F, size: f32| {
            for l in crate::ui::wrap_text(g, f, s, size, 0.0, r.w - 48.0) {
                draw::text_t(g, f, &l, r.x + 24.0, *y, size, 0.0, c, Align::Left);
                *y += size + 8.0;
            }
        };
        let (state, col) = match mcp::running() {
            Some(p) => (format!("Server on 127.0.0.1:{p}  ·  edits {}", if mcp::edits_allowed() { "allowed" } else { "off" }), MINT),
            None => ("Server off: Claude → MCP server turns it on (it comes back with Euphonia)".to_string(), AMBER),
        };
        line(&mut y, &state, col, F::UiSemi, 15.0);
        let who = mcp::client();
        if !who.is_empty() {
            line(&mut y, &format!("Last client: {who}"), TEXT_DIM, F::Ui, 14.0);
        }
        y += 6.0;
        line(&mut y, "CONNECT", acc, F::UiBold, 12.0);
        line(&mut y, "Claude Code: Claude → Copy the Claude Code setup command, paste it in a terminal once, then start claude and ask it to work on a level.", TEXT, F::Ui, 14.0);
        line(&mut y, "Claude Desktop: Claude → Set up Claude Desktop, then restart Claude Desktop. Both start Euphonia's bridge (Euphonia --mcp), which finds this running game.", TEXT, F::Ui, 14.0);
        y += 6.0;
        line(&mut y, "ACTIVITY", acc, F::UiBold, 12.0);
        let log = mcp::log_lines();
        let room = ((r.y + r.h - 16.0 - y) / 20.0).max(0.0) as usize;
        for l in log.iter().rev().take(room).rev() {
            let s = draw::fit(g, F::Mono, l, 13.0, 0.0, r.w - 48.0);
            draw::text_t(g, F::Mono, &s, r.x + 24.0, y, 13.0, 0.0, TEXT_DIM, Align::Left);
            y += 20.0;
        }
        if log.is_empty() {
            line(&mut y, "Nothing yet.", TEXT_FAINT, F::Ui, 14.0);
        }
    }
}
