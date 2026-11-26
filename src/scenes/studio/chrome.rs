//! The Studio's frame: menu bar, toolbar (tools, the active tool's options, snap, difficulty,
//! transport, time), status bar, dock splitters, the command palette and the shortcut overlay.

use super::commands::{fuzzy, menu_label, MENUS};
use super::icons::{self, Icon};
use super::kit::{self, hair, Num, HAIR, HAIR_HI, PANEL, PANEL_HEAD, PANEL_HI};
use super::*;
use crate::input::is_key_pressed;
use crate::ui::id as uid;

const MENU_ID: &str = "studio_menubar";

impl Studio {
    // ------------------------------------------------------------ menu bar

    pub(super) fn draw_menubar(&mut self, ctx: &mut Ctx, r: Rect) {
        let menu_id = uid(MENU_ID);
        if let Some(i) = self.kit.menu_pick(menu_id) {
            if let Some(c) = self.cmds.get(i as usize) {
                self.pending.push(Do::Cmd(c.id));
            }
            self.view.menu_open = None;
        }
        if self.kit.open_menu_id() != Some(menu_id) {
            self.view.menu_open = None;
        }
        let g = &ctx.gfx;
        draw::grad_v(r, hex(0x2a2e33), hex(0x212529));
        draw_rectangle(r.x, r.y + r.h - 1.0, r.w, 1.0, HAIR);
        // The mark.
        let acc = ctx.stage.accent;
        draw::aa_disc(vec2(r.x + 18.0, r.y + r.h / 2.0), 7.0, acc);
        draw::aa_disc(vec2(r.x + 16.0, r.y + r.h / 2.0 - 2.0), 2.4, alpha(WHITE, 0.8));
        draw::text_t(g, F::UiBold, "STUDIO", r.x + 32.0, r.y + r.h / 2.0 + 1.0, 12.0, 0.3, TEXT, Align::Left);
        let mut x = r.x + 104.0;
        let shot = self.view.shot_menu.take();
        for (mi, (menu, name)) in MENUS.iter().enumerate() {
            // Menus with nothing in them (Claude off the dev machine) aren't shown.
            if !self.cmds.iter().any(|c| c.menu == *menu) {
                continue;
            }
            let label = menu_label(*menu);
            let w = draw::measure(g, F::UiSemi, label, 14.0, 0.02) + 22.0;
            let mr = Rect::new(x, r.y + 2.0, w, r.h - 4.0);
            self.kit.anchor(&format!("mb:{name}"), mr);
            let over = ctx.ui.hover(mr);
            let open = self.view.menu_open == Some(mi);
            if open || over {
                draw_rectangle(mr.x, mr.y, mr.w, mr.h, if open { alpha(acc, 0.25) } else { PANEL_HI });
            }
            draw::text_t(g, F::UiSemi, label, mr.x + 11.0, r.y + r.h / 2.0 + 1.0, 14.0, 0.02, if open || over { WHITE } else { TEXT_DIM }, Align::Left);
            let clicked = over && ctx.ui.pressed && !ctx.ui.consumed;
            // While a menu is open, hovering another title switches to it.
            let switch = over && self.view.menu_open.is_some() && !open;
            if clicked || switch || shot == Some(mi) {
                if clicked {
                    ctx.ui.consumed = true;
                }
                if open && clicked {
                    self.kit.close_menu();
                    self.view.menu_open = None;
                } else {
                    let items = self.menu_items(*menu);
                    self.kit.open_menu(menu_id, vec2(mr.x, r.y + r.h), items);
                    self.view.menu_open = Some(mi);
                }
            }
            x += w;
        }
        // The level, right aligned.
        let title = format!("{}  ·  {}", self.p.entry.meta.title, self.p.entry.meta.artist);
        let title = draw::fit(g, F::UiSemi, &title, 14.0, 0.02, 520.0);
        let dirty = self.p.dirty();
        let rx = r.x + r.w - 14.0;
        let state = if dirty { t!("editor.chrome.unsaved") } else { t!("editor.chrome.saved") };
        let sw = draw::measure(g, F::Ui, state, 13.0, 0.0);
        draw::text_t(g, F::Ui, state, rx, r.y + r.h / 2.0 + 1.0, 13.0, 0.0, if dirty { AMBER } else { TEXT_FAINT }, Align::Right);
        draw::aa_disc(vec2(rx - sw - 12.0, r.y + r.h / 2.0), 3.5, if dirty { AMBER } else { MINT });
        draw::text_t(g, F::UiSemi, &title, rx - sw - 26.0, r.y + r.h / 2.0 + 1.0, 14.0, 0.02, TEXT, Align::Right);
    }

    fn menu_items(&self, menu: commands::Menu) -> Vec<kit::MenuItem> {
        self.cmds
            .iter()
            .enumerate()
            .filter(|(_, c)| c.menu == menu && !c.hidden)
            .enumerate()
            .map(|(k, (i, c))| {
                let mut it = kit::MenuItem::new(i as u32, c.text()).keys(c.key_hint()).enabled((c.enabled)(self));
                if let Some(ic) = c.icon {
                    it = it.icon(ic);
                }
                if let Some(chk) = c.checked {
                    it = it.checked(chk(self));
                }
                if c.sep && k > 0 {
                    it = it.sep();
                }
                it
            })
            .collect()
    }

    // ------------------------------------------------------------ toolbar

    pub(super) fn draw_toolbar(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        draw::grad_v(r, PANEL_HEAD, PANEL);
        draw_rectangle(r.x, r.y + r.h - 1.0, r.w, 1.0, HAIR);
        let b = 40.0;
        let cy = r.y + r.h / 2.0;
        let by = cy - b / 2.0;
        let mut x = r.x + 8.0;
        if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, "tb_back", Rect::new(x, by, b, b), Icon::Left, t!("editor.chrome.back"), "Esc", false, true) {
            self.pending.push(Do::Back);
        }
        x += b + 6.0;
        sep_v(x, r);
        x += 8.0;
        // Tools.
        for (tool, icon, name, key) in TOOLS {
            let on = self.tool == tool;
            if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, &format!("tb_tool_{name}"), Rect::new(x, by, b, b), icon, tool_text(tool).1, key, on, true) {
                self.tool = tool;
            }
            x += b + 2.0;
        }
        x += 6.0;
        sep_v(x, r);
        x += 10.0;

        // Right cluster (laid out from the right edge).
        let mut rx = r.x + r.w - 10.0;
        // SAVE and PLAY-TEST grow with their label (German, French and Russian run longer).
        let btn_w = |label: &str, min: f32| (draw::measure(&ctx.gfx, F::UiBold, label, 13.0, 0.14) + 50.0).max(min);
        let save_w = btn_w(t!("editor.chrome.save"), 108.0);
        let test_w = btn_w(t!("editor.chrome.play_test"), 132.0);
        rx -= save_w;
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "tb_save", Rect::new(rx, by + 2.0, save_w, b - 4.0), t!("editor.chrome.save"), Some(Icon::Save), self.p.dirty(), true) {
            self.pending.push(Do::Cmd("save"));
        }
        rx -= 6.0 + test_w;
        if self.kit.button(&mut ctx.ui, &ctx.gfx, "tb_test", Rect::new(rx, by + 2.0, test_w, b - 4.0), t!("editor.chrome.play_test"), Some(Icon::Test), false, true) {
            self.pending.push(Do::Cmd("test"));
        }
        rx -= 12.0;
        sep_v(rx, r);
        // Time readout.
        rx -= 132.0;
        let tr = Rect::new(rx, by, 126.0, b);
        draw_rectangle(tr.x, tr.y, tr.w, tr.h, kit::FIELD);
        hair(tr, HAIR);
        let (bar, beat, _) = self.p.bar_beat(self.t);
        draw::text_t(&ctx.gfx, F::Mono, &fmt_clock(self.t), tr.x + tr.w / 2.0, tr.y + 15.0, 19.0, 0.0, WHITE, Align::Center);
        draw::text_t(&ctx.gfx, F::Mono, &t!("editor.chrome.bar_beat", bar = bar, beat = beat), tr.x + tr.w / 2.0, tr.y + 32.0, 11.0, 0.06, TEXT_DIM, Align::Center);
        // Transport.
        let tb = 36.0;
        let ty = cy - tb / 2.0;
        let put = |s: &mut Studio, ctx: &mut Ctx, rx: &mut f32, key: &str, icon: Icon, tip: &str, keys: &str, on: bool| -> bool {
            *rx -= tb + 2.0;
            s.kit.icon_button(&mut ctx.ui, &ctx.gfx, key, Rect::new(*rx, ty, tb, tb), icon, tip, keys, on, true)
        };
        rx -= 6.0;
        if put(self, ctx, &mut rx, "tb_hits", Icon::Speaker, t!("editor.cmd.hitsounds"), "Alt+H", self.hitsounds) {
            self.hitsounds = !self.hitsounds;
        }
        if put(self, ctx, &mut rx, "tb_metro", Icon::Metronome, t!("editor.cmd.metronome"), "Alt+M", self.metronome) {
            self.metronome = !self.metronome;
        }
        if put(self, ctx, &mut rx, "tb_loop", Icon::Loop, t!("editor.chrome.loop_tip"), "L", self.looping) {
            self.looping = !self.looping;
        }
        // Playback speed.
        rx -= 86.0;
        let rates = ["100%", "75%", "50%", "25%"];
        let mut ri = [1.0f32, 0.75, 0.5, 0.25].iter().position(|r| (r - self.rate).abs() < 1e-3).unwrap_or(0);
        if self.kit.dropdown(&mut ctx.ui, &ctx.gfx, "tb_rate", Rect::new(rx, ty + 4.0, 82.0, tb - 8.0), "", &rates, &mut ri) {
            let id = ["rate_100", "rate_75", "rate_50", "rate_25"][ri];
            self.pending.push(Do::Cmd(id));
        }
        rx -= 6.0;
        if put(self, ctx, &mut rx, "tb_end", Icon::Next, t!("editor.cmd.to_end"), "End", false) {
            self.pending.push(Do::Cmd("to_end"));
        }
        rx -= 6.0;
        let pr = Rect::new(rx - 46.0, by - 1.0, 46.0, b + 2.0);
        rx -= 46.0;
        let play_icon = if self.playing { Icon::Pause } else { Icon::Play };
        if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, "tb_play", pr, play_icon, if self.playing { t!("editor.chrome.pause") } else { t!("editor.chrome.play") }, "Space", self.playing, true) {
            self.pending.push(Do::Cmd("play"));
        }
        rx -= 4.0;
        if put(self, ctx, &mut rx, "tb_start", Icon::Prev, t!("editor.cmd.to_start"), "Home", false) {
            self.pending.push(Do::Cmd("to_start"));
        }
        rx -= 10.0;
        sep_v(rx, r);
        // Difficulty.
        rx -= 8.0;
        for d in Difficulty::WITH_ULTRA.iter().rev() {
            let has = self.p.level.has[d.index()];
            if !has && *d != Difficulty::Ultra {
                continue;
            }
            let label = if has { d.name().to_string() } else { "+ ULTRA".to_string() };
            let w = draw::measure(&ctx.gfx, F::UiBold, &label, 12.0, 0.14) + 22.0;
            rx -= w + 3.0;
            let dr = Rect::new(rx, by + 4.0, w, b - 8.0);
            if self.diff_chip(ctx, dr, *d, &label) {
                if !has {
                    self.p.checkpoint_named(t!("editor.hist.add_ultra"));
                    self.p.level.has[d.index()] = true;
                }
                self.diff = *d;
                if matches!(self.sel, Sel::Notes(_)) {
                    self.sel = Sel::None;
                }
            }
        }
        rx -= 10.0;
        sep_v(rx, r);
        // Snap.
        rx -= 76.0;
        let snaps: Vec<String> = SNAPS.iter().map(|s| format!("1/{}", s * 4)).collect();
        let snap_names: Vec<&str> = snaps.iter().map(|s| s.as_str()).collect();
        let mut si = self.snap;
        if self.kit.dropdown(&mut ctx.ui, &ctx.gfx, "tb_snap", Rect::new(rx, ty + 4.0, 72.0, tb - 8.0), "", &snap_names, &mut si) {
            self.snap = si;
            self.snap_on = true;
        }
        rx -= tb + 2.0;
        if self.kit.icon_button(&mut ctx.ui, &ctx.gfx, "tb_snap_on", Rect::new(rx, ty, tb, tb), Icon::Magnet, t!("editor.chrome.snap_tip"), "Shift+G", self.snap_on, true) {
            self.snap_on = !self.snap_on;
        }
        rx -= 8.0;
        sep_v(rx, r);
        // Tool options in the space left.
        let opts = Rect::new(x, by, (rx - 10.0 - x).max(0.0), b);
        self.tool_options(ctx, opts);
        let _ = acc;
    }

    fn diff_chip(&mut self, ctx: &mut Ctx, r: Rect, d: Difficulty, label: &str) -> bool {
        let on = d == self.diff;
        let over = ctx.ui.hover(r);
        let col = d.color();
        if on {
            draw_rectangle(r.x, r.y, r.w, r.h, alpha(col, 0.22));
            hair(r, col);
        } else if over {
            draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HI);
            hair(r, HAIR_HI);
        }
        draw_rectangle(r.x + 6.0, r.y + r.h - 4.0, r.w - 12.0, 2.0, alpha(col, if on { 1.0 } else { 0.35 }));
        draw::text_t(&ctx.gfx, F::UiBold, label, r.x + r.w / 2.0, r.y + r.h / 2.0, 12.0, 0.14, if on { WHITE } else { TEXT_DIM }, Align::Center);
        if over {
            let n = self.p.level.notes[d.index()].len();
            self.kit.tip(uid(&format!("diffchip{}", d.index())), r, &tn!("editor.chrome.diff_balls", n, diff = d.name()), "");
        }
        let clicked = over && ctx.ui.pressed && !ctx.ui.consumed;
        if clicked {
            ctx.ui.consumed = true;
            ctx.ui.sounds.push(Sfx::UiToggle);
        }
        clicked
    }

    /// The active tool's own options.
    fn tool_options(&mut self, ctx: &mut Ctx, r: Rect) {
        if r.w < 60.0 {
            return;
        }
        let g = &ctx.gfx;
        let cy = r.y + r.h / 2.0;
        match self.tool {
            Tool::Draw => {
                let s = 36.0;
                let mut x = r.x;
                for (i, k) in KINDS.iter().enumerate() {
                    if x + s > r.x + r.w {
                        break;
                    }
                    let br = Rect::new(x, cy - s / 2.0, s, s);
                    let on = self.kind == i;
                    let over = ctx.ui.hover(br);
                    if on {
                        draw_rectangle(br.x, br.y, br.w, br.h, alpha(kind_color(*k), 0.18));
                        hair(br, kind_color(*k));
                    } else if over {
                        draw_rectangle(br.x, br.y, br.w, br.h, PANEL_HI);
                    }
                    draw_ball(&ctx.gfx, *k, vec2(br.x + s / 2.0, cy), 20.0, if on || over { 1.0 } else { 0.7 });
                    draw::text_t(&ctx.gfx, F::Mono, &format!("{}", i + 1), br.x + br.w - 4.0, br.y + br.h - 7.0, 10.0, 0.0, TEXT_FAINT, Align::Right);
                    if over {
                        self.kit.tip(uid(&format!("kindpick{i}")), br, kind_hint(*k), &format!("{}", i + 1));
                        if ctx.ui.pressed && !ctx.ui.consumed {
                            ctx.ui.consumed = true;
                            self.kind = i;
                        }
                    }
                    x += s + 3.0;
                }
            }
            Tool::Path => {
                // Presets for the selected balls.
                let enabled = !self.sel.notes().is_empty();
                let mut x = r.x;
                for (i, (p, _)) in super::transforms::PATH_PRESETS.iter().enumerate() {
                    let name = crate::i18n::upper(p.name());
                    let w = draw::measure(g, F::UiBold, &name, 11.0, 0.14) + 18.0;
                    if x + w > r.x + r.w {
                        break;
                    }
                    let br = Rect::new(x, cy - 13.0, w, 26.0);
                    if self.kit.pill(&mut ctx.ui, &ctx.gfx, &format!("tb_path{i}"), br, &name, false) && enabled {
                        self.apply_path(*p);
                    }
                    if ctx.ui.hover(br) {
                        self.kit.tip(uid(&format!("tb_pathtip{i}")), br, if enabled { p.hint() } else { t!("editor.chrome.select_balls_first") }, "");
                    }
                    x += w + 4.0;
                }
            }
            Tool::Pattern => {
                let names: Vec<&str> = super::patterns::PATTERNS.iter().map(|p| p.0.name()).collect();
                let mut pi = self.pattern;
                if self.kit.dropdown(&mut ctx.ui, &ctx.gfx, "tb_pattern", Rect::new(r.x, cy - 14.0, 190.0f32.min(r.w), 28.0), "", &names, &mut pi) {
                    self.pattern = pi;
                }
                if r.w > 420.0 {
                    let mut w = self.pattern_width;
                    if self.kit.number(&mut ctx.ui, &ctx.gfx, "tb_pwidth", Rect::new(r.x + 200.0, cy - 14.0, 200.0, 28.0), t!("editor.chrome.width"), &mut w, Num::new(0.1, 2.0, 1.2).per_px(0.004).decimals(2)) {
                        self.pattern_width = w;
                    }
                }
                if r.w > 560.0 {
                    let hint = super::patterns::PATTERNS[self.pattern].0.hint();
                    let hint = draw::fit(g, F::Ui, hint, 12.0, 0.0, r.w - 420.0);
                    draw::text_t(g, F::Ui, &hint, r.x + 412.0, cy, 12.0, 0.0, TEXT_DIM, Align::Left);
                }
            }
            Tool::Speed => {
                let mut v = self.speed_set;
                let nr = Rect::new(r.x, cy - 14.0, 200.0f32.min(r.w), 28.0);
                if self.kit.number(&mut ctx.ui, &ctx.gfx, "tb_speed", nr, t!("editor.tool.speed"), &mut v, Num::new(crate::chart::SPEED_RANGE.0, crate::chart::SPEED_RANGE.1, 1.0).per_px(0.004).decimals(2).unit("x")) {
                    self.speed_set = v;
                }
                if r.w > 340.0 && self.kit.button(&mut ctx.ui, &ctx.gfx, "tb_speed_apply", Rect::new(r.x + 210.0, cy - 14.0, 120.0, 28.0), t!("editor.chrome.apply"), Some(Icon::Check), false, !self.sel.notes().is_empty()) {
                    let v = self.speed_set;
                    self.set_speed_selected(Some(v));
                }
                if r.w > 470.0 && self.kit.button(&mut ctx.ui, &ctx.gfx, "tb_speed_reset", Rect::new(r.x + 338.0, cy - 14.0, 120.0, 28.0), t!("editor.chrome.normal"), None, false, !self.sel.notes().is_empty()) {
                    self.set_speed_selected(None);
                }
            }
            _ => {
                let hint = tool_text(self.tool).2;
                let lines = crate::ui::wrap_text(g, F::Ui, hint, 13.0, 0.0, r.w);
                let n = lines.len().min(2);
                for (i, l) in lines.iter().take(2).enumerate() {
                    draw::text_t(g, F::Ui, l, r.x, cy + (i as f32 - (n as f32 - 1.0) / 2.0) * 16.0, 13.0, 0.0, TEXT_DIM, Align::Left);
                }
            }
        }
    }

    /// Sets (or clears) the flight speed of the selected balls.
    pub(super) fn set_speed_selected(&mut self, v: Option<f32>) {
        let sel = self.sel_notes();
        if sel.is_empty() {
            return;
        }
        self.p.checkpoint_named(t!("editor.hist.ball_speed"));
        let new = super::transforms::set_speed(self.notes_mut(), &sel, v);
        self.sel = Sel::Notes(new);
    }

    // ------------------------------------------------------------ status bar

    pub(super) fn draw_status(&mut self, ctx: &mut Ctx, r: Rect) {
        let g = &ctx.gfx;
        draw_rectangle(r.x, r.y, r.w, r.h, hex(0x1a1d20));
        draw_rectangle(r.x, r.y, r.w, 1.0, HAIR);
        let cy = r.y + r.h / 2.0 + 1.0;
        let icon = TOOLS.iter().find(|t| t.0 == self.tool).map(|t| t.1).unwrap_or(Icon::Select);
        let (name, _, hint) = tool_text(self.tool);
        icons::draw(icon, vec2(r.x + 16.0, cy - 1.0), 14.0, ctx.stage.accent);
        let name = crate::i18n::upper(name);
        draw::text_t(g, F::UiBold, &name, r.x + 30.0, cy, 11.0, 0.18, TEXT, Align::Left);
        let hx = (r.x + 30.0 + draw::measure(g, F::UiBold, &name, 11.0, 0.18) + 16.0).max(r.x + 96.0);
        let hint = draw::fit(g, F::Ui, hint, 12.0, 0.0, r.w * 0.45);
        draw::text_t(g, F::Ui, &hint, hx, cy, 12.0, 0.0, TEXT_DIM, Align::Left);
        // Right side: selection, chart, autosave.
        let mut parts: Vec<(String, Color)> = Vec::new();
        let sel = self.sel_notes();
        if !sel.is_empty() {
            let a = self.notes()[sel[0]].t;
            let b = self.notes()[*sel.last().unwrap_or(&sel[0])].end();
            parts.push((t!("editor.status.selected", count = sel.len(), from = fmt_clock(a), to = fmt_clock(b)), TEXT));
        }
        parts.push((tn!("editor.chrome.diff_balls", self.notes().len(), diff = self.diff.name()), self.diff.color()));
        let (ne, nw) = {
            let is = self.issues();
            (is.iter().filter(|i| i.severity == super::validate::Severity::Error).count(), is.iter().filter(|i| i.severity == super::validate::Severity::Warning).count())
        };
        if ne + nw > 0 {
            parts.push((format!("{} · {}", tn!("editor.status.errors", ne), tn!("editor.status.warnings", nw)), if ne > 0 { CORAL } else { AMBER }));
        } else {
            parts.push((t!("editor.status.no_problems").to_string(), MINT));
        }
        if self.looping && self.loop_out > self.loop_in {
            parts.push((t!("editor.status.loop", from = fmt_clock(self.loop_in), to = fmt_clock(self.loop_out)), ctx.stage.accent));
        }
        let save_state = match (self.p.dirty(), self.view.autosaved) {
            (false, _) => (t!("editor.status.all_saved").to_string(), TEXT_FAINT),
            (true, Some(at)) => (t!("editor.status.autosaved", s = (get_time() - at) as u32), TEXT_DIM),
            (true, None) => (t!("editor.chrome.unsaved").to_string(), AMBER),
        };
        parts.push(save_state);
        let mut x = r.x + r.w - 12.0;
        for (i, (t, c)) in parts.iter().rev().enumerate() {
            let w = draw::measure(g, F::Ui, t, 12.0, 0.0);
            draw::text_t(g, F::Ui, t, x, cy, 12.0, 0.0, *c, Align::Right);
            x -= w + 14.0;
            if i + 1 < parts.len() {
                draw_rectangle(x + 7.0, r.y + 7.0, 1.0, r.h - 14.0, HAIR_HI);
            }
        }
    }

    // ------------------------------------------------------------ splitters

    pub(super) fn draw_splitters(&mut self, ctx: &mut Ctx, l: &Layout) {
        let ui = &mut ctx.ui;
        let mut lw = self.left_w.clamp(220.0, ctx.gfx.vw * 0.3);
        if self.kit.splitter(ui, "split_left", Rect::new(l.left.x + l.left.w - 3.0, l.left.y, 6.0, l.left.h), true, &mut lw, 220.0, ctx.gfx.vw * 0.3) {
            self.left_w = lw;
        }
        // The right dock grows to the left: drag distance inverted.
        let mut x = l.right.x;
        if self.kit.splitter(ui, "split_right", Rect::new(l.right.x - 3.0, l.right.y, 6.0, l.right.h), true, &mut x, (ctx.gfx.vw * 0.62).min(ctx.gfx.vw - 300.0), ctx.gfx.vw - 300.0) {
            self.right_w = ctx.gfx.vw - x;
        }
        let mut y = l.tl.y;
        if self.kit.splitter(ui, "split_tl", Rect::new(l.tl.x, l.tl.y - 3.0, l.tl.w, 6.0), false, &mut y, ctx.gfx.vh * 0.4, l.status.y - 220.0) {
            self.tl_h = l.status.y - y;
        }
    }

    // ------------------------------------------------------------ command palette

    pub(super) fn draw_palette(&mut self, ctx: &mut Ctx) {
        let Some((mut query, mut hi)) = self.palette.take() else { return };
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        for c in ctx.ui.chars.drain(..) {
            if !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c) {
                query.push(c);
                hi = 0;
            }
        }
        if is_key_pressed(KeyCode::Backspace) {
            query.pop();
            hi = 0;
        }
        let mut matches: Vec<(i32, usize)> = self.cmds.iter().enumerate().filter_map(|(i, c)| fuzzy(&query, c.text()).max(fuzzy(&query, c.label)).map(|s| (s, i))).collect();
        matches.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        matches.truncate(14);
        if is_key_pressed(KeyCode::Down) && !matches.is_empty() {
            hi = (hi + 1) % matches.len();
        }
        if is_key_pressed(KeyCode::Up) && !matches.is_empty() {
            hi = (hi + matches.len() - 1) % matches.len();
        }
        draw_rectangle(0.0, 0.0, g.vw, g.vh, alpha(BLACK, 0.45));
        let w = 680.0;
        let row = 34.0;
        let h = 58.0 + matches.len().max(1) as f32 * row + 10.0;
        let r = Rect::new(g.vw / 2.0 - w / 2.0, 120.0, w, h);
        draw_rectangle(r.x + 6.0, r.y + 8.0, r.w, r.h, kit::SHADOW);
        draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HEAD);
        hair(r, HAIR_HI);
        let sr = Rect::new(r.x + 12.0, r.y + 12.0, r.w - 24.0, 36.0);
        draw_rectangle(sr.x, sr.y, sr.w, sr.h, kit::FIELD);
        hair(sr, acc);
        icons::draw(Icon::Search, vec2(sr.x + 18.0, sr.y + sr.h / 2.0), 16.0, TEXT_DIM);
        if query.is_empty() {
            draw::text_t(g, F::Ui, t!("editor.palette.placeholder"), sr.x + 36.0, sr.y + sr.h / 2.0 + 1.0, 15.0, 0.0, TEXT_FAINT, Align::Left);
        } else {
            draw::text_t(g, F::UiSemi, &query, sr.x + 36.0, sr.y + sr.h / 2.0 + 1.0, 15.0, 0.02, WHITE, Align::Left);
        }
        let qw = draw::measure(g, F::UiSemi, &query, 15.0, 0.02);
        if (get_time() * 2.0).fract() < 0.6 {
            draw_rectangle(sr.x + 37.0 + qw, sr.y + 9.0, 1.5, sr.h - 18.0, acc);
        }
        let mut run: Option<usize> = None;
        let mut y = sr.y + sr.h + 8.0;
        if matches.is_empty() {
            draw::text_t(g, F::Ui, t!("editor.palette.none"), r.x + 24.0, y + row / 2.0, 14.0, 0.0, TEXT_FAINT, Align::Left);
        }
        for (k, (_, i)) in matches.iter().enumerate() {
            let c = &self.cmds[*i];
            let ir = Rect::new(r.x + 8.0, y, r.w - 16.0, row);
            let over = ctx.ui.hover(ir);
            if over && ctx.ui.mouse_moved {
                hi = k;
            }
            let enabled = (c.enabled)(self);
            if k == hi {
                draw_rectangle(ir.x, ir.y, ir.w, ir.h, alpha(acc, 0.25));
                draw_rectangle(ir.x, ir.y, 2.0, ir.h, acc);
            }
            if let Some(ic) = c.icon {
                icons::draw(ic, vec2(ir.x + 18.0, ir.y + row / 2.0), 15.0, if enabled { TEXT } else { TEXT_FAINT });
            }
            draw::text_t(g, F::UiSemi, c.text(), ir.x + 38.0, ir.y + row / 2.0 + 1.0, 14.0, 0.02, if enabled { WHITE } else { TEXT_FAINT }, Align::Left);
            let mname = menu_label(c.menu);
            let kw = if c.key_hint().is_empty() { 0.0 } else { kit::keys_text(g, c.key_hint(), ir.x + ir.w - 12.0, ir.y + row / 2.0 + 1.0, if k == hi { TEXT } else { TEXT_FAINT }) + 18.0 };
            draw::text_t(g, F::Ui, mname, ir.x + ir.w - 12.0 - kw, ir.y + row / 2.0 + 1.0, 12.0, 0.0, TEXT_FAINT, Align::Right);
            if over && ctx.ui.pressed && enabled {
                run = Some(*i);
            }
            y += row;
        }
        if is_key_pressed(KeyCode::Enter) {
            run = matches.get(hi).map(|m| m.1).filter(|&i| (self.cmds[i].enabled)(self));
        }
        let close = is_key_pressed(KeyCode::Escape) || (ctx.ui.pressed && !r.contains(ctx.ui.mouse));
        if let Some(i) = run {
            self.pending.push(Do::Cmd(self.cmds[i].id));
            ctx.ui.sounds.push(Sfx::UiSelect);
        } else if !close {
            self.palette = Some((query, hi));
        }
        ctx.ui.pressed = false;
    }

    // ------------------------------------------------------------ shortcut overlay

    pub(super) fn draw_help(&mut self, ctx: &mut Ctx) {
        if !self.help {
            return;
        }
        let g = &ctx.gfx;
        let acc = ctx.stage.accent;
        draw_rectangle(0.0, 0.0, g.vw, g.vh, alpha(BLACK, 0.6));
        let r = Rect::new(80.0, 70.0, g.vw - 160.0, g.vh - 140.0);
        draw_rectangle(r.x, r.y, r.w, r.h, PANEL_HEAD);
        hair(r, HAIR_HI);
        icons::draw(Icon::Keyboard, vec2(r.x + 30.0, r.y + 32.0), 20.0, acc);
        draw::text_t(g, F::UiBold, t!("editor.help.title"), r.x + 52.0, r.y + 33.0, 16.0, 0.2, WHITE, Align::Left);
        draw::text_t(g, F::Ui, t!("editor.help.sub"), r.x + r.w - 24.0, r.y + 33.0, 13.0, 0.0, TEXT_DIM, Align::Right);
        let cols = 4;
        let cw = (r.w - 48.0) / cols as f32;
        let mut col = 0;
        let mut y = r.y + 70.0;
        let top = y;
        for (menu, _) in MENUS {
            let list: Vec<&Command> = self.cmds.iter().filter(|c| c.menu == menu && !c.keys.is_empty()).collect();
            if list.is_empty() {
                continue;
            }
            let need = 30.0 + list.len() as f32 * 22.0;
            if y + need > r.y + r.h - 20.0 && y > top {
                col += 1;
                y = top;
            }
            let x = r.x + 24.0 + col as f32 * cw;
            draw::text_t(g, F::UiBold, &crate::i18n::upper(menu_label(menu)), x, y, 12.0, 0.24, acc, Align::Left);
            draw_rectangle(x, y + 10.0, cw - 24.0, 1.0, HAIR);
            y += 26.0;
            for c in list {
                let label = draw::fit(g, F::Ui, c.text(), 13.0, 0.0, cw - 150.0);
                draw::text_t(g, F::Ui, &label, x, y, 13.0, 0.0, TEXT, Align::Left);
                kit::keys_text(g, c.keys, x + cw - 30.0, y, TEXT_DIM);
                y += 22.0;
            }
            y += 14.0;
        }
        let _ = HAIR_HI;
        if ctx.ui.pressed && !r.contains(ctx.ui.mouse) {
            self.help = false;
        }
        ctx.ui.pressed = false;
    }
}

fn sep_v(x: f32, r: Rect) {
    draw_rectangle(x, r.y + 10.0, 1.0, r.h - 20.0, HAIR_HI);
}
