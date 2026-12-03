//! Reports from the game, as one dialog laid over the scene that opened it: REPORT A BUG
//! (Settings → ACCOUNT, the pause menu) and reporting a player map, a player or a shared
//! playlist (song select, FRIENDS). Mouse, keyboard and controller like the Song Builder's
//! publish step: arrows / stick move, Enter / A picks, Esc / B backs out.
//!
//! The host keeps an `Option<ReportDialog>`: while it's there the host routes its keys to
//! `update`, hides the mouse from its own widgets, draws the dialog last, and drops it once
//! `closed()` (on the next update, so the Esc that closed it can't also leave the screen).

use crate::app::Ctx;
use crate::gfx::draw::{self, Align, F};
use crate::gfx::Gfx;
use crate::online::api::ApiError;
use crate::online::net::{poll, spawn, Job};
use crate::online::reports::{self, Report, TargetType, REASONS};
use crate::sfx::Sfx;
use crate::ui::theme::*;
use crate::ui::{self, hint_bar, FieldOpts};
use crate::util::*;
use macroquad::prelude::*;
// Keyboard *and* controller (see input.rs).
use crate::input::is_key_pressed;

const SUMMARY: &str = "report_summary";
const DETAILS: &str = "report_details";

/// Bug report focus rows: [summary] [details] [log tick, see what's sent] [send, cancel].
const BUG_ROWS: [&[usize]; 4] = [&[0], &[1], &[2, 3], &[4, 5]];
/// Content report: the ten reasons in two columns, [details] [copyright] [send, cancel].
const CONTENT_ROWS: [&[usize]; 8] = [&[0, 5], &[1, 6], &[2, 7], &[3, 8], &[4, 9], &[10], &[11], &[12, 13]];

/// What a content report is about.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub kind: TargetType,
    /// Song id, username or playlist id (what the server gets).
    pub id: String,
    /// What the player reads (map title, player name, playlist title).
    pub name: String,
}

impl Target {
    pub fn song(id: &str, title: &str) -> Target {
        Target { kind: TargetType::Song, id: id.to_string(), name: title.to_string() }
    }
    pub fn user(name: &str) -> Target {
        Target { kind: TargetType::User, id: name.to_string(), name: name.to_string() }
    }
    pub fn playlist(id: &str, title: &str) -> Target {
        Target { kind: TargetType::Playlist, id: id.to_string(), name: title.to_string() }
    }
    fn head(&self) -> &'static str {
        match self.kind {
            TargetType::Song => t!("menus.select.report_map"),
            TargetType::User => t!("menus.report.player"),
            TargetType::Playlist => t!("menus.select.report_playlist"),
        }
    }
}

/// The player's own name (online, or remembered for offline play).
pub fn me(ctx: &Ctx) -> Option<String> {
    ctx.account.user.as_ref().map(|u| u.username.clone()).or_else(|| ctx.settings.account_name.clone()).filter(|n| !n.trim().is_empty())
}

/// Is `name` the player? Nobody gets to report their own maps, profile or playlists.
pub fn is_me(ctx: &Ctx, name: &str) -> bool {
    me(ctx).map(|m| m.trim().eq_ignore_ascii_case(name.trim())).unwrap_or(false)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Summary,
    Details,
    Tick,
    SeeLog,
    Reason(usize),
    Copyright,
    Send,
    Cancel,
}

/// "What's sent", scrollable: (text, colour) lines, wrapped for the box they're drawn in.
struct Preview {
    raw: Vec<(String, Color)>,
    lines: Vec<(String, Color)>,
    wrapped_for: usize,
    first: usize,
    shown: usize,
    t: f32,
}

enum Form {
    Bug { summary: String, details: String, include_log: bool, os: String, log: String, preview: Option<Preview> },
    Content { target: Target, reason: Option<usize>, details: String },
}

pub struct ReportDialog {
    form: Form,
    t: f32,
    /// Keyboard / controller focus (an index into the form's rows).
    sel: usize,
    /// An item picked with the mouse during the last draw.
    act: Option<usize>,
    job: Option<Job<Result<String, ApiError>>>,
    /// Sent: the report's id.
    sent: Option<String>,
    msg: Option<(String, Color)>,
    /// SEND without a summary / reason: that part flashes.
    nudge: f32,
    closed: bool,
}

impl ReportDialog {
    /// REPORT A BUG. The log is taken now (home folder as ~, no tokens): what "see what's
    /// sent" shows is exactly what goes out.
    pub fn bug(ctx: &mut Ctx) -> ReportDialog {
        // Redact the saved login even while offline (token() is None then).
        let secret = ctx.account.saved_token().map(|t| t.secret().to_string());
        let secrets: Vec<&str> = secret.iter().map(|s| s.as_str()).collect();
        let log = crate::log::for_report(&secrets);
        let os = reports::os_line(crate::input::pad_name());
        // Typing straight away with a keyboard; with a controller the focus starts on the field
        // without grabbing the keys (the D-pad keeps moving).
        if crate::input::last_device() == crate::input::Device::Keyboard {
            ctx.ui.focus = ui::id(SUMMARY);
            ctx.ui.chars.clear();
        }
        let form = Form::Bug { summary: String::new(), details: String::new(), include_log: true, os, log, preview: None };
        ReportDialog { form, t: 0.0, sel: 0, act: None, job: None, sent: None, msg: None, nudge: 0.0, closed: false }
    }

    /// Report a player map, a player or a shared playlist.
    pub fn content(target: Target) -> ReportDialog {
        let form = Form::Content { target, reason: None, details: String::new() };
        ReportDialog { form, t: 0.0, sel: 0, act: None, job: None, sent: None, msg: None, nudge: 0.0, closed: false }
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    fn rows(&self) -> &'static [&'static [usize]] {
        match self.form {
            Form::Bug { .. } => &BUG_ROWS,
            Form::Content { .. } => &CONTENT_ROWS,
        }
    }

    fn item(&self, i: usize) -> Item {
        match self.form {
            Form::Bug { .. } => match i {
                0 => Item::Summary,
                1 => Item::Details,
                2 => Item::Tick,
                3 => Item::SeeLog,
                4 => Item::Send,
                _ => Item::Cancel,
            },
            Form::Content { .. } => match i {
                0..=9 => Item::Reason(i),
                10 => Item::Details,
                11 => Item::Copyright,
                12 => Item::Send,
                _ => Item::Cancel,
            },
        }
    }

    fn index_of(&self, it: Item) -> usize {
        let n = self.rows().iter().map(|r| r.len()).sum::<usize>();
        (0..n).find(|i| self.item(*i) == it).unwrap_or(0)
    }

    fn typing(&self, ctx: &Ctx) -> bool {
        ctx.ui.focus != 0 && (ctx.ui.focus == ui::id(SUMMARY) || ctx.ui.focus == ui::id(DETAILS))
    }

    fn close(&mut self, ctx: &mut Ctx) {
        if self.typing(ctx) {
            ctx.ui.focus = 0;
        }
        self.closed = true;
        ctx.play(Sfx::UiBack);
    }

    /// Per frame while open: the server's answer, last frame's clicks, then keys.
    pub fn update(&mut self, ctx: &mut Ctx) {
        self.t += ctx.dt;
        self.nudge = (self.nudge - ctx.dt).max(0.0);
        if self.closed {
            return;
        }
        if let Some(r) = poll(&mut self.job) {
            match r {
                Ok(id) => {
                    self.sent = Some(id);
                    self.msg = None;
                    self.t = 0.0;
                    ctx.ui.focus = 0;
                    ctx.play(Sfx::UiSelect);
                }
                Err(e) => {
                    elog!("[report] not sent: {}", e.message());
                    self.msg = Some((reports::error_line(&e), CORAL));
                    ctx.play(Sfx::UiError);
                }
            }
        }
        // "Write a summary first" / "pick a reason" goes once that's done.
        let complete = match &self.form {
            Form::Bug { summary, .. } => !summary.trim().is_empty(),
            Form::Content { reason, .. } => reason.is_some(),
        };
        if complete && self.msg.as_ref().is_some_and(|m| m.1 == AMBER) {
            self.msg = None;
        }
        if let Some(i) = self.act.take() {
            self.activate(ctx, i);
            if self.closed {
                return;
            }
        }
        let enter = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter);
        if self.sent.is_some() {
            if enter || is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Space) {
                self.close(ctx);
            }
            return;
        }
        if let Form::Bug { preview: Some(p), .. } = &mut self.form {
            p.t += ctx.dt;
            let page = p.shown.max(1);
            let max_first = p.lines.len().saturating_sub(page);
            if is_key_pressed(KeyCode::Escape) || enter || is_key_pressed(KeyCode::Backspace) {
                if let Form::Bug { preview, .. } = &mut self.form {
                    *preview = None;
                }
                ctx.play(Sfx::UiBack);
                return;
            }
            let before = p.first;
            if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S) {
                p.first += 1;
            }
            if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W) {
                p.first = p.first.saturating_sub(1);
            }
            if is_key_pressed(KeyCode::PageDown) || is_key_pressed(KeyCode::Space) {
                p.first += page.saturating_sub(2).max(1);
            }
            if is_key_pressed(KeyCode::PageUp) {
                p.first = p.first.saturating_sub(page.saturating_sub(2).max(1));
            }
            if is_key_pressed(KeyCode::Home) {
                p.first = 0;
            }
            if is_key_pressed(KeyCode::End) {
                p.first = max_first;
            }
            p.first = p.first.min(max_first);
            if p.first != before {
                ctx.play(Sfx::UiScroll);
            }
            return;
        }
        let rows = self.rows();
        let row = rows.iter().position(|r| r.contains(&self.sel)).unwrap_or(0);
        let col = rows[row].iter().position(|x| *x == self.sel).unwrap_or(0);
        if self.typing(ctx) {
            // Leaving a text field: Enter / Tab go on (typing on in the next field, if it is
            // one), ↓ / ↑ move, Esc just stops typing.
            let next = enter || is_key_pressed(KeyCode::Tab);
            let down = next || is_key_pressed(KeyCode::Down);
            if down || is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::Escape) {
                ctx.ui.focus = 0;
                if down {
                    self.sel = rows[(row + 1).min(rows.len() - 1)][0];
                } else if is_key_pressed(KeyCode::Up) {
                    self.sel = rows[row.saturating_sub(1)][0];
                }
                if next && matches!(self.item(self.sel), Item::Summary | Item::Details) {
                    ctx.ui.focus = ui::id(if self.item(self.sel) == Item::Summary { SUMMARY } else { DETAILS });
                    ctx.ui.chars.clear();
                }
                ctx.play(Sfx::UiScroll);
            }
            return;
        }
        if is_key_pressed(KeyCode::Escape) {
            self.close(ctx);
            return;
        }
        let before = self.sel;
        if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::Tab) {
            let r = rows[(row + 1).min(rows.len() - 1)];
            self.sel = r[col.min(r.len() - 1)];
        }
        if is_key_pressed(KeyCode::Up) {
            let r = rows[row.saturating_sub(1)];
            self.sel = r[col.min(r.len() - 1)];
        }
        if is_key_pressed(KeyCode::Right) && col + 1 < rows[row].len() {
            self.sel = rows[row][col + 1];
        }
        if is_key_pressed(KeyCode::Left) && col > 0 {
            self.sel = rows[row][col - 1];
        }
        if self.sel != before {
            ctx.play(Sfx::UiScroll);
        }
        if enter || is_key_pressed(KeyCode::Space) {
            let i = self.sel;
            self.activate(ctx, i);
        }
    }

    fn activate(&mut self, ctx: &mut Ctx, i: usize) {
        if self.sent.is_some() {
            return self.close(ctx);
        }
        let it = self.item(i);
        self.sel = i;
        if !matches!(it, Item::Summary | Item::Details) && self.typing(ctx) {
            ctx.ui.focus = 0;
        }
        match (it, &mut self.form) {
            (Item::Summary, _) | (Item::Details, _) => {
                ctx.ui.focus = ui::id(if it == Item::Summary { SUMMARY } else { DETAILS });
                ctx.ui.chars.clear();
            }
            (Item::Tick, Form::Bug { include_log, .. }) => {
                *include_log = !*include_log;
                ctx.play(Sfx::UiToggle);
            }
            (Item::SeeLog, Form::Bug { .. }) => {
                let raw = self.preview_lines();
                if let Form::Bug { preview, .. } = &mut self.form {
                    *preview = Some(Preview { raw, lines: Vec::new(), wrapped_for: 0, first: 0, shown: 1, t: 0.0 });
                }
                ctx.play(Sfx::UiSelect);
            }
            (Item::Reason(r), Form::Content { reason, .. }) => {
                *reason = Some(r);
                ctx.play(Sfx::UiToggle);
            }
            (Item::Copyright, _) => {
                crate::online::open_in_browser(crate::online::types::copyright_notice_url());
                self.msg = Some((t!("menus.report.copyright_opened").into(), TEXT_DIM));
                ctx.play(Sfx::UiSelect);
            }
            (Item::Send, _) => self.send(ctx),
            (Item::Cancel, _) => self.close(ctx),
            _ => {}
        }
    }

    fn report(&self) -> Report {
        match &self.form {
            Form::Bug { summary, details, include_log, os, log, .. } => Report::bug(summary, details, os, include_log.then(|| log.clone())),
            Form::Content { target, reason, details } => Report::content(target.kind, &target.id, reason.map(|r| REASONS[r].0).unwrap_or(""), details),
        }
    }

    fn send(&mut self, ctx: &mut Ctx) {
        if self.job.is_some() {
            return;
        }
        let r = self.report();
        if let Err(m) = r.check() {
            self.msg = Some((sentence(m), AMBER));
            self.nudge = 0.9;
            self.sel = match self.form {
                Form::Bug { .. } => self.index_of(Item::Summary),
                Form::Content { .. } => 0,
            };
            ctx.play(Sfx::UiError);
            return;
        }
        ctx.ui.focus = 0;
        // With the login token the website trusts the report (no bot check).
        let token = ctx.account.token().cloned();
        self.job = Some(spawn(move || reports::send(&r, token.as_ref())));
        self.msg = None;
        ctx.play(Sfx::UiSelect);
    }

    /// "What's sent", field by field, then the log as it goes out.
    fn preview_lines(&self) -> Vec<(String, Color)> {
        let Report::Bug { summary, details, game_version, platform, os, log } = self.report() else { return Vec::new() };
        let mut v: Vec<(String, Color)> = Vec::new();
        let field = |v: &mut Vec<(String, Color)>, k: &str, val: &str| {
            for (i, l) in val.split('\n').enumerate() {
                v.push((format!("{:<13}{l}", if i == 0 { k } else { "" }), TEXT));
            }
        };
        field(&mut v, "summary", if summary.is_empty() { t!("menus.report.summary_empty") } else { &summary });
        if !details.is_empty() {
            field(&mut v, "details", &details);
        }
        field(&mut v, "gameVersion", &game_version);
        field(&mut v, "platform", &platform);
        field(&mut v, "os", &os);
        match &log {
            Some(l) => {
                let n = if l.is_empty() { 0 } else { l.lines().count() };
                field(&mut v, "log", &tn!("menus.report.log_lines", n, chars = l.chars().count()));
                v.push((String::new(), TEXT));
                v.push((t!("menus.report.log_head").into(), TEXT_DIM));
                if l.is_empty() {
                    v.push((t!("menus.report.log_empty").into(), TEXT_DIM));
                }
                for line in l.lines() {
                    v.push((line.to_string(), TEXT_DIM));
                }
            }
            None => field(&mut v, "log", t!("menus.report.log_not_sent")),
        }
        v
    }

    // ------------------------------------------------------------ drawing

    pub fn draw(&mut self, ctx: &mut Ctx) {
        if self.closed {
            return;
        }
        let acc = ctx.stage.accent;
        let (vw, vh) = (ctx.gfx.vw, ctx.gfx.vh);
        let k = ease_out_cubic(clamp01(self.t.max(if self.sent.is_some() { 1.0 } else { 0.0 }) / 0.25));
        draw_rectangle(0.0, 0.0, vw, vh, alpha(BG0, 0.86 * k));
        let (w, h) = (1100.0f32.min(vw - 80.0), 860.0f32.min(vh - 40.0));
        let r = Rect::new((vw - w) / 2.0, (vh - h) / 2.0 + (1.0 - k) * 30.0, w, h);
        draw::chamfer(r, 24.0, alpha(hex(0x0d0a1e), 0.98));
        draw::chamfer_line(r, 24.0, 1.5, alpha(acc, 0.8));
        let (x, iw) = (r.x + 50.0, w - 100.0);
        let head = match &self.form {
            Form::Bug { .. } => t!("menus.settings.report_bug"),
            Form::Content { target, .. } => target.head(),
        };
        draw::text_t(&ctx.gfx, F::UiBold, head, x, r.y + 52.0, 15.0, 0.4, acc, Align::Left);
        if let Some(id) = self.sent.clone() {
            return self.draw_sent(ctx, r, &id);
        }
        if matches!(&self.form, Form::Bug { preview: Some(_), .. }) {
            return self.draw_preview(ctx, r);
        }
        // Mouse focus follows the text fields.
        if ctx.ui.focus == ui::id(SUMMARY) {
            self.sel = self.index_of(Item::Summary);
        } else if ctx.ui.focus == ui::id(DETAILS) {
            self.sel = self.index_of(Item::Details);
        }
        match self.form {
            Form::Bug { .. } => self.draw_bug(ctx, r),
            Form::Content { .. } => self.draw_content(ctx, r),
        }
        // Send / cancel, and what happened.
        let by = r.y + h - 128.0;
        let sr = Rect::new(x + iw - 500.0, by, 280.0, 62.0);
        let cr = Rect::new(x + iw - 200.0, by, 200.0, 62.0);
        let busy = self.job.is_some();
        if ctx.ui.button_ex(&ctx.gfx, "report_send", sr, if busy { t!("menus.report.sending") } else { t!("menus.report.send") }, true, !busy) {
            self.act = Some(self.index_of(Item::Send));
        }
        if ctx.ui.button(&ctx.gfx, "report_cancel", cr, t!("menus.cancel"), false) {
            self.act = Some(self.index_of(Item::Cancel));
        }
        let g = &ctx.gfx;
        focus_ring(sr, self.sel == self.index_of(Item::Send));
        focus_ring(cr, self.sel == self.index_of(Item::Cancel));
        let (line, col) = match &self.msg {
            Some((m, c)) => (m.clone(), *c),
            None if busy => (t!("menus.report.sending_to", host = crate::online::api::host_label()), TEXT_DIM),
            None => (String::new(), TEXT_DIM),
        };
        let lines = ui::wrap_text(g, F::UiSemi, &line, 16.0, 0.02, iw - 530.0);
        for (i, l) in lines.iter().take(2).enumerate() {
            let y = by + 31.0 + (i as f32 - (lines.len().min(2) as f32 - 1.0) / 2.0) * 22.0;
            draw::text_t(g, F::UiSemi, l, x, y, 16.0, 0.02, col, Align::Left);
        }
        let hints: &[(&str, &str)] = if self.typing(ctx) {
            &[("ENTER", t!("menus.results.next")), ("ESC", t!("menus.report.done_typing"))]
        } else {
            &[("↑ ↓ ← →", t!("menus.hint_navigate")), ("ENTER", t!("menus.settings.hint_select")), ("ESC", t!("menus.cancel"))]
        };
        hint_bar(g, x + iw, r.y + h - 38.0, hints);
    }

    fn draw_bug(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        let (x, iw) = (r.x + 50.0, r.w - 100.0);
        let nudge = (self.nudge * 14.0).sin().abs() * clamp01(self.nudge / 0.3);
        let sel = self.sel;
        let Form::Bug { summary, details, include_log, os, .. } = &mut self.form else { return };
        let g = &ctx.gfx;
        draw::text_t(g, F::Hero, t!("menus.report.bug_head"), x, r.y + 96.0, 40.0, 0.02, WHITE, Align::Left);
        let sub = draw::fit(g, F::Ui, t!("menus.report.bug_sub"), 17.0, 0.02, iw);
        draw::text_t(g, F::Ui, &sub, x, r.y + 134.0, 17.0, 0.02, TEXT_DIM, Align::Left);
        // Summary (required).
        let fy = r.y + 196.0;
        label(g, x, fy - 19.0, t!("menus.report.summary"), mix(TEXT_DIM, CORAL, nudge));
        counter(g, x + iw, fy - 19.0, summary.chars().count(), reports::SUMMARY_MAX);
        let fr = Rect::new(x, fy, iw, 56.0);
        ctx.ui.text_field_ex(&ctx.gfx, SUMMARY, fr, "", summary, &FieldOpts { max_chars: reports::SUMMARY_MAX, placeholder: t!("menus.report.summary_placeholder"), scene_keys: true, ..FieldOpts::default() });
        // Details.
        let dy = r.y + 296.0;
        label(&ctx.gfx, x, dy - 19.0, t!("menus.report.details"), TEXT_DIM);
        counter(&ctx.gfx, x + iw, dy - 19.0, details.chars().count(), reports::BUG_DETAILS_MAX);
        let dr = Rect::new(x, dy, iw, 190.0);
        ctx.ui.text_area(&ctx.gfx, DETAILS, dr, details, &FieldOpts { max_chars: reports::BUG_DETAILS_MAX, placeholder: t!("menus.report.details_placeholder"), scene_keys: true, ..FieldOpts::default() });
        let g = &ctx.gfx;
        if nudge > 0.0 {
            draw::chamfer_line(Rect::new(fr.x - 3.0, fr.y - 3.0, fr.w + 6.0, fr.h + 6.0), 8.0, 2.0, alpha(CORAL, nudge));
        }
        focus_ring(fr, sel == 0);
        focus_ring(dr, sel == 1);
        // What's sent with it.
        let iy = r.y + 524.0;
        label(g, x, iy, t!("menus.report.sent_with"), TEXT_DIM);
        let info = format!("EUPHONIA {} {}  ·  {}", env!("CARGO_PKG_VERSION"), crate::online::api::CODENAME.to_uppercase(), os);
        let info = draw::fit(g, F::UiSemi, &info, 16.0, 0.02, iw);
        draw::text_t(g, F::UiSemi, &info, x, iy + 28.0, 16.0, 0.02, TEXT, Align::Left);
        // The log tick, and a look at what goes out (the chip sits on the row, so it's drawn
        // after it; the row takes clicks the chip didn't).
        let tr = Rect::new(x, r.y + 586.0, iw, 80.0);
        let see = Rect::new(tr.x + tr.w - 262.0, tr.y + 19.0, 240.0, 42.0);
        let over = ctx.ui.hover(tr) && !ctx.ui.hover(see);
        let on = *include_log;
        draw::chamfer(tr, 12.0, alpha(hex(0x161230), if over { 1.0 } else { 0.85 }));
        draw::chamfer_line(tr, 12.0, 1.5, if on { alpha(acc, 0.9) } else { alpha(LINE, 1.0) });
        tick_box(Rect::new(tr.x + 22.0, tr.y + tr.h / 2.0 - 18.0, 36.0, 36.0), on, acc);
        draw::text_t(g, F::UiSemi, t!("menus.report.include_log"), tr.x + 78.0, tr.y + 27.0, 19.0, 0.02, WHITE, Align::Left);
        let sub = draw::fit(g, F::Ui, t!("menus.report.include_log_sub"), 15.0, 0.02, see.x - tr.x - 100.0);
        draw::text_t(g, F::Ui, &sub, tr.x + 78.0, tr.y + 55.0, 15.0, 0.02, TEXT_DIM, Align::Left);
        if ctx.ui.chip(&ctx.gfx, "report_see", see, t!("menus.report.see_sent"), false, acc) {
            self.act = Some(3);
        }
        if over && ctx.ui.pressed && !ctx.ui.consumed {
            ctx.ui.consumed = true;
            self.act = Some(2);
        }
        focus_ring(tr, sel == 2);
        focus_ring(see, sel == 3);
    }

    fn draw_content(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        let (x, iw) = (r.x + 50.0, r.w - 100.0);
        let nudge = (self.nudge * 14.0).sin().abs() * clamp01(self.nudge / 0.3);
        let sel = self.sel;
        let Form::Content { target, reason, details } = &mut self.form else { return };
        let g = &ctx.gfx;
        let title = draw::fit(g, F::Hero, &target.name.to_uppercase(), 40.0, 0.02, iw);
        draw::text_t(g, F::Hero, &title, x, r.y + 96.0, 40.0, 0.02, WHITE, Align::Left);
        draw::text_t(g, F::Ui, t!("menus.report.content_sub"), x, r.y + 134.0, 17.0, 0.02, TEXT_DIM, Align::Left);
        // Why (one of ten).
        label(g, x, r.y + 176.0, t!("menus.report.why"), mix(TEXT_DIM, CORAL, nudge));
        let colw = (iw - 20.0) / 2.0;
        let mut picked = None;
        for (i, (_, text)) in REASONS.iter().enumerate() {
            let rr = Rect::new(x + (i / 5) as f32 * (colw + 20.0), r.y + 196.0 + (i % 5) as f32 * 56.0, colw, 48.0);
            let over = ctx.ui.hover(rr);
            if over {
                ctx.ui.hot = ui::id(&format!("report_reason{i}"));
                if ctx.ui.pressed && !ctx.ui.consumed {
                    ctx.ui.consumed = true;
                    picked = Some(i);
                }
            }
            let on = *reason == Some(i);
            draw::chamfer(rr, 8.0, alpha(mix(hex(0x161230), acc, if on { 0.28 } else if over { 0.12 } else { 0.0 }), 0.95));
            draw::chamfer_line(rr, 8.0, 1.2, if on { alpha(acc, 0.95) } else { alpha(mix(LINE, CORAL, nudge), 1.0) });
            let c = vec2(rr.x + 26.0, rr.y + rr.h / 2.0);
            draw::ring(c, 10.0, 2.0, if on { acc } else { alpha(TEXT_DIM, 0.8) }, 24);
            if on {
                draw::disc(c, 5.5, acc, 20);
            }
            draw::text_t(g, F::UiSemi, text, rr.x + 50.0, rr.y + rr.h / 2.0, 19.0, 0.02, if on { WHITE } else { TEXT }, Align::Left);
            focus_ring(rr, sel == i);
        }
        // Details.
        let dy = r.y + 508.0;
        label(g, x, dy - 19.0, t!("menus.report.details"), TEXT_DIM);
        counter(g, x + iw, dy - 19.0, details.chars().count(), reports::CONTENT_DETAILS_MAX);
        let dr = Rect::new(x, dy, iw, 100.0);
        ctx.ui.text_area(&ctx.gfx, DETAILS, dr, details, &FieldOpts { max_chars: reports::CONTENT_DETAILS_MAX, placeholder: t!("menus.report.content_placeholder"), scene_keys: true, ..FieldOpts::default() });
        focus_ring(dr, sel == 10);
        // Copyright is a legal process: the notice page, not this form.
        let cy = r.y + 652.0;
        label(&ctx.gfx, x, cy, t!("menus.report.copyright"), TEXT_DIM);
        let lw = draw::measure(&ctx.gfx, F::UiBold, t!("menus.report.copyright"), 14.0, 0.4);
        let cr = Rect::new(x + lw + 24.0, cy - 22.0, 220.0, 44.0);
        if ctx.ui.chip(&ctx.gfx, "report_copyright", cr, t!("menus.report.file_notice"), false, acc) {
            picked = Some(11);
        }
        let g = &ctx.gfx;
        draw::text_t(g, F::Ui, t!("menus.report.legal"), cr.x + cr.w + 18.0, cy, 15.0, 0.02, TEXT_FAINT, Align::Left);
        focus_ring(cr, sel == 11);
        if let Some(i) = picked {
            self.act = Some(i);
        }
    }

    fn draw_sent(&mut self, ctx: &mut Ctx, r: Rect, id: &str) {
        let acc = ctx.stage.accent;
        let g = &ctx.gfx;
        let c = vec2(r.x + r.w / 2.0, r.y + r.h * 0.38);
        let k = ease_out_back(clamp01(self.t / 0.35));
        draw::disc(c, 46.0 * k, alpha(acc, 0.9), 40);
        crate::icons::draw(crate::icons::Icon::Check, c, 56.0 * k, BG0);
        let thanks = draw::fit(g, F::Hero, t!("menus.report.thanks"), 36.0, 0.02, r.w - 80.0);
        draw::text_t(g, F::Hero, &thanks, c.x, c.y + 104.0, 36.0, 0.02, WHITE, Align::Center);
        let sub = match &self.form {
            Form::Bug { .. } => t!("menus.report.thanks_bug"),
            Form::Content { .. } => t!("menus.report.thanks_content"),
        };
        draw::text_t(g, F::Ui, sub, c.x, c.y + 150.0, 17.0, 0.02, TEXT_DIM, Align::Center);
        if !id.is_empty() {
            draw::text_t(g, F::Mono, &t!("menus.report.id", id = id), c.x, c.y + 182.0, 14.0, 0.0, TEXT_FAINT, Align::Center);
        }
        let br = Rect::new(c.x - 120.0, r.y + r.h - 128.0, 240.0, 62.0);
        if ctx.ui.button(&ctx.gfx, "report_close", br, t!("menus.close"), true) {
            self.act = Some(0);
        }
        focus_ring(br, true);
        hint_bar(&ctx.gfx, r.x + r.w - 50.0, r.y + r.h - 38.0, &[("ENTER", t!("menus.close"))]);
    }

    fn draw_preview(&mut self, ctx: &mut Ctx, r: Rect) {
        let acc = ctx.stage.accent;
        let (x, iw) = (r.x + 50.0, r.w - 100.0);
        let wheel = ctx.ui.wheel;
        let over_panel = ctx.ui.hover(r);
        let back_r = Rect::new(x + iw - 200.0, r.y + r.h - 128.0, 200.0, 62.0);
        let back = ctx.ui.button(&ctx.gfx, "report_back", back_r, t!("menus.back"), true);
        let g = &ctx.gfx;
        draw::text_t(g, F::Hero, t!("menus.report.sent_head"), x, r.y + 96.0, 40.0, 0.02, WHITE, Align::Left);
        draw::text_t(g, F::Ui, t!("menus.report.sent_sub"), x, r.y + 134.0, 17.0, 0.02, TEXT_DIM, Align::Left);
        let Form::Bug { preview: Some(p), .. } = &mut self.form else { return };
        let bx = Rect::new(x, r.y + 166.0, iw, r.h - 166.0 - 156.0);
        draw::chamfer(bx, 10.0, alpha(BG0, 0.9));
        draw::chamfer_line(bx, 10.0, 1.0, alpha(LINE, 1.0));
        let size = 15.0;
        let lh = 21.0;
        let cw = draw::measure(g, F::Mono, "M", size, 0.0).max(1.0);
        let cols = (((bx.w - 44.0) / cw).floor() as usize).max(20);
        if p.wrapped_for != cols {
            p.lines = wrap_mono(&p.raw, cols);
            p.wrapped_for = cols;
        }
        p.shown = (((bx.h - 24.0) / lh).floor() as usize).max(1);
        let max_first = p.lines.len().saturating_sub(p.shown);
        if over_panel && wheel != 0.0 {
            let d = (wheel.abs().ceil() as usize * 3).max(1);
            p.first = if wheel > 0.0 { p.first.saturating_sub(d) } else { p.first + d };
        }
        p.first = p.first.min(max_first);
        for (i, (l, c)) in p.lines.iter().skip(p.first).take(p.shown).enumerate() {
            let c = if l == t!("menus.report.log_head") { acc } else { *c };
            draw::text_t(g, F::Mono, l, bx.x + 18.0, bx.y + 12.0 + lh / 2.0 + i as f32 * lh, size, 0.0, c, Align::Left);
        }
        // Scrollbar.
        if p.lines.len() > p.shown {
            let sx = bx.x + bx.w - 12.0;
            let th = bx.h - 20.0;
            draw_line(sx, bx.y + 10.0, sx, bx.y + 10.0 + th, 1.5, alpha(acc, 0.35));
            let kh = (th * p.shown as f32 / p.lines.len() as f32).max(30.0);
            let ky = bx.y + 10.0 + (th - kh) * p.first as f32 / max_first.max(1) as f32;
            draw_rectangle(sx - 3.0, ky, 6.0, kh, acc);
        }
        let n = p.lines.len();
        let end = (p.first + p.shown).min(n);
        draw::text_t(g, F::UiSemi, &t!("menus.report.lines_of", from = (p.first + 1).min(n), to = end, n = n), x, r.y + r.h - 97.0, 16.0, 0.02, TEXT_DIM, Align::Left);
        focus_ring(back_r, true);
        hint_bar(g, x + iw, r.y + r.h - 38.0, &[("↑ ↓", t!("menus.report.scroll")), ("PGUP PGDN", t!("menus.report.page")), ("ESC", t!("menus.back"))]);
        if back {
            if let Form::Bug { preview, .. } = &mut self.form {
                *preview = None;
            }
        }
    }
}

/// "pick a reason" -> "Pick a reason."
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str()),
        None => String::new(),
    }
}

/// Monospace wrap: continuation lines of "key  value" lines keep the value's indent.
fn wrap_mono(raw: &[(String, Color)], cols: usize) -> Vec<(String, Color)> {
    let mut out = Vec::new();
    for (l, c) in raw {
        let chars: Vec<char> = l.chars().collect();
        if chars.len() <= cols {
            out.push((l.clone(), *c));
            continue;
        }
        let indent = if *c == TEXT { 13 } else { 2 };
        let mut start = 0;
        while start < chars.len() {
            let room = if start == 0 { cols } else { cols - indent };
            let mut end = (start + room).min(chars.len());
            // Break after a space when there's one in the second half of the line.
            if end < chars.len() {
                if let Some(sp) = (start + room / 2..end).rev().find(|i| chars[*i] == ' ') {
                    end = sp + 1;
                }
            }
            let piece: String = chars[start..end].iter().collect();
            out.push((if start == 0 { piece } else { format!("{}{piece}", " ".repeat(indent)) }, *c));
            start = end;
        }
    }
    out
}

fn label(g: &Gfx, x: f32, y: f32, s: &str, c: Color) {
    draw::text_t(g, F::UiBold, s, x, y, 14.0, 0.4, c, Align::Left);
}

fn counter(g: &Gfx, x: f32, y: f32, n: usize, max: usize) {
    let c = if n >= max { AMBER } else { TEXT_FAINT };
    draw::text_t(g, F::Ui, &format!("{n}/{max}"), x, y, 13.0, 0.04, c, Align::Right);
}

fn tick_box(b: Rect, on: bool, acc: Color) {
    draw::chamfer(b, 6.0, if on { acc } else { alpha(WHITE, 0.06) });
    draw::chamfer_line(b, 6.0, 2.0, if on { acc } else { alpha(WHITE, 0.5) });
    if on {
        crate::icons::draw(crate::icons::Icon::Check, b.center(), b.w * 0.75, BG0);
    }
}

/// Keyboard / controller focus outline.
fn focus_ring(r: Rect, on: bool) {
    if on {
        draw::chamfer_line(Rect::new(r.x - 6.0, r.y - 6.0, r.w + 12.0, r.h + 12.0), 10.0, 1.5, alpha(WHITE, 0.75));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_cover_every_item_once() {
        for (rows, n) in [(&BUG_ROWS[..], 6usize), (&CONTENT_ROWS[..], 14)] {
            let mut all: Vec<usize> = rows.iter().flat_map(|r| r.iter().copied()).collect();
            all.sort();
            assert_eq!(all, (0..n).collect::<Vec<_>>());
        }
        let d = ReportDialog::content(Target::user("vexa"));
        assert_eq!(d.item(4), Item::Reason(4));
        assert_eq!(d.index_of(Item::Send), 12);
        assert_eq!(d.index_of(Item::Copyright), 11);
        assert_eq!(sentence("pick a reason"), "Pick a reason.");
    }

    #[test]
    fn content_reports_carry_the_target_and_reason() {
        let mut d = ReportDialog::content(Target::playlist("p-vexa", "vexa's"));
        assert_eq!(d.report().check(), Err("pick a reason"));
        if let Form::Content { reason, details, .. } = &mut d.form {
            *reason = Some(5);
            *details = "  same song 40 times ".into();
        }
        assert_eq!(d.report(), Report::content(TargetType::Playlist, "p-vexa", "spam", "same song 40 times"));
    }

    #[test]
    fn mono_wrap_keeps_the_value_column() {
        let raw = vec![(format!("{:<13}{}", "summary", "x".repeat(50)), TEXT), ("y".repeat(45), TEXT_DIM)];
        let w = wrap_mono(&raw, 30);
        assert!(w.iter().all(|(l, _)| l.chars().count() <= 30));
        assert!(w[1].0.starts_with(&" ".repeat(13)));
        assert_eq!(w.iter().filter(|(_, c)| *c == TEXT_DIM).map(|(l, _)| l.trim().len()).sum::<usize>(), 45);
    }
}
