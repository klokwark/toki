//! The settings list's layout cursor: everything is laid out top to bottom while it's drawn.
//! A section's header and a subsection's caption only appear above a row that passes the
//! search, so a search leaves just the matching rows under their headings.

use super::{Sec, NSEC};
use crate::gfx::draw::{self, Align, F};
use crate::gfx::icons::{self, Icon};
use crate::gfx::Gfx;
use crate::ui::{self, RowCtl, RowText, Ui};
use crate::util::*;
use macroquad::prelude::*;

/// A row's words: its icon, label, one-line description and extra search words.
pub(super) struct Item<'a> {
    pub icon: Icon,
    pub label: &'a str,
    pub desc: &'a str,
    pub keys: &'a str,
}

pub(super) fn it<'a>(icon: Icon, label: &'a str, desc: &'a str, keys: &'a str) -> Item<'a> {
    Item { icon, label, desc, keys }
}

pub(super) struct List {
    /// Left edge and width of the rows.
    pub x: f32,
    pub w: f32,
    /// Where the next thing goes (screen y).
    pub y: f32,
    /// Screen y of the list's top (content y 0).
    pub top: f32,
    /// Phones draw everything this much larger (`ui::row_k`).
    k: f32,
    acc: Color,
    /// The search, lowercase, split into words (every word must match).
    words: Vec<String>,
    sec: Sec,
    sec_shown: bool,
    sub: &'static str,
    sub_shown: bool,
    /// Where each section's header was drawn (content y); None when nothing in it was shown.
    pub sec_y: [Option<f32>; NSEC],
    /// Rows shown (0: the search found nothing).
    pub shown: usize,
}

/// Does the search (lowercase words) let an item with these words through? Every word must
/// appear; the section and subsection names count too ("audio" finds all of AUDIO).
fn matches(words: &[String], sec: Sec, sub: &str, hay: &[&str]) -> bool {
    if words.is_empty() {
        return true;
    }
    let all = format!("{} {} {}", sec.name(), sub, hay.join(" ")).to_lowercase();
    words.iter().all(|w| all.contains(w.as_str()))
}

/// Space between rows.
const GAP: f32 = 6.0;

impl List {
    pub fn new(g: &Gfx, x: f32, w: f32, top: f32, query: &str, acc: Color) -> List {
        List {
            x,
            w,
            y: top,
            top,
            k: ui::row_k(g),
            acc,
            words: query.split_whitespace().map(|w| w.to_lowercase()).collect(),
            sec: Sec::Audio,
            sec_shown: true,
            sub: "",
            sub_shown: true,
            sec_y: [None; NSEC],
            shown: 0,
        }
    }

    /// Content height so far (the list's end once everything is drawn).
    pub fn height(&self) -> f32 {
        self.y - self.top
    }

    pub fn section(&mut self, s: Sec) {
        self.sec = s;
        self.sec_shown = false;
        self.sub = "";
        self.sub_shown = true;
    }

    pub fn sub(&mut self, name: &'static str) {
        self.sub = name;
        self.sub_shown = false;
    }

    /// Room for an item `h` tall whose words are `hay`, or None when the search hides it.
    /// The first item under a section or subsection draws its header first.
    pub fn item(&mut self, g: &Gfx, h: f32, hay: &[&str]) -> Option<Rect> {
        if !matches(&self.words, self.sec, self.sub, hay) {
            return None;
        }
        let k = self.k;
        if !self.sec_shown {
            self.sec_shown = true;
            if self.shown > 0 {
                self.y += 52.0 * k;
            }
            self.sec_y[self.sec as usize] = Some(self.y - self.top);
            self.section_header(g);
            self.y += 78.0 * k;
        }
        if !self.sub_shown {
            self.sub_shown = true;
            self.y += 10.0 * k;
            draw::text_t(g, F::UiBold, self.sub, self.x + 6.0 * k, self.y + 14.0 * k, 15.0 * k, 0.32, alpha(self.acc, 0.9), Align::Left);
            self.y += 34.0 * k;
        }
        let r = Rect::new(self.x, self.y, self.w, h);
        self.y += h + GAP * k;
        self.shown += 1;
        Some(r)
    }

    /// The big header: the section's icon and name over an accent rule.
    fn section_header(&self, g: &Gfx) {
        let k = self.k;
        let cy = self.y + 30.0 * k;
        icons::draw(self.sec.icon(), vec2(self.x + 26.0 * k, cy), 40.0 * k, self.acc);
        draw::text_t(g, F::Hero, self.sec.name(), self.x + 62.0 * k, cy + 2.0 * k, 44.0 * k, 0.02, WHITE, Align::Left);
        let ry = self.y + 64.0 * k;
        draw::grad_h(Rect::new(self.x, ry, self.w * 0.7, 2.0), alpha(self.acc, 0.7), alpha(self.acc, 0.0));
    }

    /// A settings row for `it` with a control of kind `ctl`: its rect and the description
    /// wrapped to it.
    pub fn row(&mut self, g: &Gfx, it: &Item, ctl: RowCtl) -> Option<(Rect, Vec<String>)> {
        let lines = ui::row_lines(g, self.w, it.desc, ctl);
        let r = self.item(g, ui::row_h(g, self.w, lines.len(), ctl), &[it.label, it.desc, it.keys])?;
        Some((r, lines))
    }

    /// A row that only shows text (and maybe something small the caller draws in its control
    /// column, `ctl` Small). Returns the row's rect.
    pub fn text_row(&mut self, ui_: &mut Ui, g: &Gfx, it: &Item, ctl: RowCtl) -> Option<Rect> {
        let (r, lines) = self.row(g, it, ctl)?;
        let h = ui_.anim(ui::id(it.label) ^ 0x5e77, ui_.hover(r), 14.0);
        ui_.row_text(g, r, &RowText { icon: Some(it.icon), label: it.label, desc: &lines, ctl }, h);
        Some(r)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, ui_: &mut Ui, g: &Gfx, key: &str, it: &Item, v: &mut f32, min: f32, max: f32, step: f32, fmt: &dyn Fn(f32) -> String) -> bool {
        let Some((r, lines)) = self.row(g, it, RowCtl::Wide) else { return false };
        ui_.slider(g, key, r, &RowText { icon: Some(it.icon), label: it.label, desc: &lines, ctl: RowCtl::Wide }, v, min, max, step, fmt)
    }

    pub fn toggle(&mut self, ui_: &mut Ui, g: &Gfx, key: &str, it: &Item, v: &mut bool) -> bool {
        let Some((r, lines)) = self.row(g, it, RowCtl::Small) else { return false };
        ui_.toggle(g, key, r, &RowText { icon: Some(it.icon), label: it.label, desc: &lines, ctl: RowCtl::Small }, v)
    }

    pub fn cycle(&mut self, ui_: &mut Ui, g: &Gfx, key: &str, it: &Item, opts: &[&str], idx: &mut usize) -> bool {
        let Some((r, lines)) = self.row(g, it, RowCtl::Wide) else { return false };
        ui_.cycle(g, key, r, &RowText { icon: Some(it.icon), label: it.label, desc: &lines, ctl: RowCtl::Wide }, opts, idx)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn button(&mut self, ui_: &mut Ui, g: &Gfx, key: &str, it: &Item, label: &str, primary: bool, enabled: bool) -> bool {
        let Some((r, lines)) = self.row(g, it, RowCtl::Wide) else { return false };
        ui_.row_button(g, key, r, &RowText { icon: Some(it.icon), label: it.label, desc: &lines, ctl: RowCtl::Wide }, label, primary, enabled)
    }

    /// A dim note under a group of rows (wrapped), shown with the rows its words match.
    pub fn note(&mut self, g: &Gfx, text: &str, keys: &str, color: Color) {
        let k = self.k;
        let size = 15.0 * k;
        let lines = ui::wrap_text(g, F::Ui, text, size, 0.02, self.w - 76.0 * k);
        let lh = 22.0 * k;
        let Some(r) = self.item(g, 10.0 * k + lines.len() as f32 * lh, &[text, keys]) else { return };
        for (i, l) in lines.iter().enumerate() {
            draw::text_t(g, F::Ui, l, r.x + 62.0 * k, r.y + 4.0 * k + lh * (i as f32 + 0.5), size, 0.02, color, Align::Left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_lowercase).collect()
    }

    #[test]
    fn search_needs_every_word_anywhere() {
        let hay = ["SCREEN SHAKE", "How hard the screen shakes on impacts.", "camera"];
        assert!(matches(&q(""), Sec::Effects, "COMFORT", &hay));
        assert!(matches(&q("shake"), Sec::Effects, "COMFORT", &hay));
        assert!(matches(&q("Camera IMPACTS"), Sec::Effects, "COMFORT", &hay));
        assert!(matches(&q("effects comfort"), Sec::Effects, "COMFORT", &hay), "section and subsection names count");
        assert!(!matches(&q("shake volume"), Sec::Effects, "COMFORT", &hay));
    }
}
