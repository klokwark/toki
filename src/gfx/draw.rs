//! Immediate-mode drawing helpers in virtual coordinates.

use super::Gfx;
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;
use macroquad::window::get_internal_gl;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum F {
    /// Kanit Black Italic
    Hero,
    /// Kanit ExtraBold Italic
    HeroB,
    Ui,
    UiSemi,
    UiBold,
    Mono,
    /// Exo 2 Light: the menus' big thin titles.
    Light,
    /// One of the display faces (index wraps).
    Disp(u8),
    Arabic,
    /// One of the gothic faces (gothic visualizer).
    Goth(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

fn font(g: &Gfx, f: F) -> &Font {
    match f {
        F::Hero => &g.fonts.hero,
        F::HeroB => &g.fonts.hero_b,
        F::Light => &g.fonts.light,
        F::Ui => &g.fonts.ui,
        F::UiSemi => &g.fonts.ui_semi,
        F::UiBold => &g.fonts.ui_bold,
        F::Mono => &g.fonts.mono,
        F::Disp(i) => &g.fonts.display[i as usize % g.fonts.display.len()],
        F::Arabic => &g.fonts.arabic,
        F::Goth(i) => &g.fonts.gothic[i as usize % g.fonts.gothic.len()],
    }
}

/// Number of display faces.
pub fn display_count(g: &Gfx) -> usize {
    g.fonts.display.len()
}

/// A ball for UI (pickers, lists, the inspector): the kind's sprite (assets/balls, the game's
/// own look) filling a `size` x `size` box centred on `center`. `tint`: for the kinds the game
/// colours (gfx::balls::tintable: tap, chain, slide, curve) the ball colour, e.g. the level's
/// accent; for the others a multiplier (WHITE = their own colours). `tint.a` is the opacity.
pub fn ball_icon(g: &Gfx, kind: crate::chart::NoteKind, center: Vec2, size: f32, tint: Color) {
    super::balls::icon(g, kind, center, size, tint);
}

/// Width of [`grade`]'s sprite drawn `h` tall.
pub fn grade_width(g: &Gfx, grade: &str, h: f32) -> f32 {
    g.tex_grades.iter().find(|(k, _)| *k == grade).map(|(_, t)| t.width() * h * 1.12 / t.height()).unwrap_or(h * 0.8)
}

/// A grade letter (SS, S, A, B, C, D, F) as its sprite, centred on `c`, `h` tall (virtual
/// units, the letter's cap height; the outline and shadow add a little). Unknown grades fall
/// back to text.
pub fn grade(g: &Gfx, grade: &str, c: Vec2, h: f32, a: f32) {
    if let Some((_, t)) = g.tex_grades.iter().find(|(k, _)| *k == grade) {
        let sz = vec2(t.width(), t.height());
        let k = h * 1.12 / sz.y;
        let d = sz * k;
        draw_texture_ex(t, c.x - d.x / 2.0, c.y - d.y / 2.0, Color::new(1.0, 1.0, 1.0, a), DrawTextureParams { dest_size: Some(d), ..Default::default() });
    } else {
        text(g, F::Hero, grade, c.x, c.y, h, Color::new(1.0, 1.0, 1.0, a), Align::Center);
    }
}

// ---------------------------------------------------------------- faces and fallbacks
//
// Each font covers only some scripts: Chakra Petch and Kanit have Latin (and Thai), Share Tech
// Mono basic Latin, the display faces less. Text is drawn in runs: every character in the first
// face of its font's chain that has it — the font itself, then a matching face for Cyrillic
// and the Latin letters it lacks (Exo 2, JetBrains Mono), then Japanese (M PLUS 1p, Dela Gothic
// One), then Arabic — so any mix of scripts works anywhere: a Japanese song title in an English
// list, a Russian player name, "Toki" in Russian text. Fallbacks are scaled and shifted to sit
// with the font's capitals. Whether a face has a character is one bit test
// (`gfx::Coverage`); a run of one face is drawn with one call.

/// A face characters are drawn in: one of the `F` fonts or a fallback.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    Base(F),
    /// Exo 2 Medium, SemiBold, Bold.
    Ext(u8),
    /// Exo 2 Black Italic, ExtraBold Italic.
    ExtHero(u8),
    /// JetBrains Mono.
    ExtMono,
    /// M PLUS 1p Medium, Bold; Dela Gothic One.
    Jp(u8),
}

/// Face slots before the display and gothic faces (`Fonts::coverage`).
pub const FACE_SLOTS_FIXED: usize = 17;

/// The face's coverage slot and file.
fn slot(face: Face) -> (usize, &'static [u8]) {
    use super::font_files as ff;
    match face {
        Face::Base(F::Hero) => (0, ff::HERO),
        Face::Base(F::HeroB) => (1, ff::HERO_B),
        Face::Base(F::Ui) => (2, ff::UI),
        Face::Base(F::UiSemi) => (3, ff::UI_SEMI),
        Face::Base(F::UiBold) => (4, ff::UI_BOLD),
        Face::Base(F::Mono) => (5, ff::MONO),
        Face::Base(F::Arabic) => (6, ff::ARABIC),
        Face::Base(F::Light) => (16, ff::LIGHT),
        Face::Ext(i) => (7 + i as usize, ff::EXT[i as usize]),
        Face::ExtHero(i) => (10 + i as usize, ff::EXT_HERO[i as usize]),
        Face::ExtMono => (12, ff::EXT_MONO),
        Face::Jp(i) => (13 + i as usize, ff::JP[i as usize]),
        Face::Base(F::Disp(i)) => {
            let k = i as usize % ff::DISPLAY.len();
            (FACE_SLOTS_FIXED + k, ff::DISPLAY[k])
        }
        Face::Base(F::Goth(i)) => {
            let k = i as usize % ff::GOTHIC.len();
            (FACE_SLOTS_FIXED + ff::DISPLAY.len() + k, ff::GOTHIC[k])
        }
    }
}

fn covers(g: &Gfx, face: Face, c: char) -> bool {
    let (s, b) = slot(face);
    g.fonts.coverage(s, b).has(c)
}

fn face_font(g: &Gfx, face: Face) -> &Font {
    match face {
        Face::Base(f) => font(g, f),
        Face::Ext(i) => &g.fonts.ext[i as usize],
        Face::ExtHero(i) => &g.fonts.ext_hero[i as usize],
        Face::ExtMono => &g.fonts.ext_mono,
        Face::Jp(i) => g.fonts.jp(i as usize),
    }
}

/// The faces `f`'s characters are looked for in, in order (M PLUS 1p lacks some rarer kanji
/// Dela Gothic One has, and the other way round).
fn chain(f: F) -> [Face; 5] {
    use Face::*;
    let ar = Base(F::Arabic);
    match f {
        F::Hero => [Base(f), ExtHero(0), Jp(2), Jp(1), ar],
        F::HeroB => [Base(f), ExtHero(1), Jp(2), Jp(1), ar],
        F::Ui | F::Light => [Base(f), Ext(0), Jp(0), Jp(2), ar],
        F::UiSemi | F::Arabic | F::Goth(_) => [Base(f), Ext(1), Jp(1), Jp(2), ar],
        F::UiBold => [Base(f), Ext(2), Jp(1), Jp(2), ar],
        F::Mono => [Base(f), ExtMono, Jp(0), Jp(2), ar],
        F::Disp(_) => [Base(f), Ext(2), Jp(2), Jp(1), ar],
    }
}

/// Slant of the italic faces (tangent of the angle): Kanit 12°, Exo 2 8°; the Japanese
/// headings lean a little with the Kanit around them.
const KANIT_SLANT: f32 = 0.2126;
const EXO_SLANT: f32 = 0.1405;
const JP_SLANT: f32 = 0.14;

/// How `face` is drawn for font `f`: (size factor, baseline shift in sizes (+ down), extra
/// slant). Fallbacks match the font's capitals; Japanese is drawn smaller (a full-width glyph
/// fills its square, so at the same size it looks much bigger than Latin) with its glyphs
/// centred where the capitals are.
fn face_metrics(f: F, face: Face) -> (f32, f32, f32) {
    let heading = matches!(f, F::Hero | F::HeroB | F::Disp(_));
    match face {
        Face::Base(_) | Face::Ext(_) => (1.0, 0.0, 0.0),
        // Kanit's capitals are 0.644 em, Exo 2's 0.69.
        Face::ExtHero(_) => (1.0, 0.0, 0.0),
        // Share Tech Mono's capitals are 0.70 em, JetBrains Mono's 0.73.
        Face::ExtMono => (0.96, 0.0, 0.0),
        Face::Jp(i) => {
            let k = if heading { 0.85 } else { 0.88 };
            // Ideographs' centre (em): M PLUS 1p 0.365, Dela Gothic One 0.385. Capitals' centre
            // (size): Kanit 0.322, Chakra Petch 0.35.
            let centre = if i == 2 { 0.385 } else { 0.365 };
            // Exo 2's capitals' centre: 0.345 size (all weights, upright).
            let caps = 0.345;
            let slant = 0.0;
            (k, k * centre - caps, slant)
        }
    }
}

/// Japanese (and other CJK) characters: kana, kanji, their punctuation and full-width forms.
/// No letter-spacing next to them; lines may break before and after them.
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x2FDF | 0x3000..=0x30FF | 0x3190..=0x31FF | 0x3200..=0x9FFF | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// Is there letter-spacing between `a` and `b`? (Not around Japanese.)
pub fn tracked(a: char, b: char) -> bool {
    !is_cjk(a) && !is_cjk(b)
}

/// May a line break between `a` and `b` (no space between them)? In Japanese between any two
/// characters, except before closing punctuation, small kana and the long vowel mark, and
/// after opening brackets (kinsoku shori).
pub fn breakable(a: char, b: char) -> bool {
    const NO_START: &str = "、。，．・：；？！ー―‐–〜～…‥」』）］｝〕〉》】〙〗〟’”｠»ゝゞヽヾぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿ々〻゛゜)]},.!?:;%";
    const NO_END: &str = "「『（［｛〔〈《【〘〖〝‘“｟«([{";
    (is_cjk(a) || is_cjk(b)) && !NO_START.contains(b) && !NO_END.contains(a)
}

/// The face character `c` is drawn in, `cur` being the face of the run it follows.
fn pick(g: &Gfx, chain: &[Face; 5], c: char, cur: Option<Face>) -> Face {
    // Spaces stay in the run (every face has a plain space; the others, like the ideographic
    // space, only where the face has them).
    if c == ' ' || c.is_control() || (c.is_whitespace() && covers(g, cur.unwrap_or(chain[0]), c)) {
        return cur.unwrap_or(chain[0]);
    }
    // Punctuation and symbols stay in the run's fallback face when it has them: 、。！… in a
    // Japanese run, commas in a Cyrillic one.
    if let Some(cf) = cur {
        if cf != chain[0] && !c.is_alphanumeric() && covers(g, cf, c) {
            return cf;
        }
    }
    chain.iter().copied().find(|face| covers(g, *face, c)).unwrap_or(chain[0])
}

/// `s` split into runs of one face.
struct Runs<'a> {
    g: &'a Gfx,
    chain: [Face; 5],
    rest: &'a str,
    prev: Option<Face>,
}

fn runs<'a>(g: &'a Gfx, f: F, s: &'a str) -> Runs<'a> {
    Runs { g, chain: chain(f), rest: s, prev: None }
}

impl<'a> Iterator for Runs<'a> {
    type Item = (Face, &'a str);

    fn next(&mut self) -> Option<(Face, &'a str)> {
        if self.rest.is_empty() {
            return None;
        }
        let mut face: Option<Face> = None;
        let mut end = self.rest.len();
        for (i, c) in self.rest.char_indices() {
            let fc = pick(self.g, &self.chain, c, face.or(self.prev));
            match face {
                None => face = Some(fc),
                Some(cur) if cur != fc => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        let (run, rest) = self.rest.split_at(end);
        self.rest = rest;
        self.prev = face;
        face.map(|f| (f, run))
    }
}

/// A run's font, raster size and scale, baseline shift and extra slant.
struct RunStyle<'a> {
    font: &'a Font,
    fs: u16,
    sc: f32,
    dy: f32,
    slant: f32,
}

fn run_style<'a>(g: &'a Gfx, f: F, face: Face, size: f32, coarse: bool) -> RunStyle<'a> {
    let (k, dy, slant) = face_metrics(f, face);
    let (fs, sc) = if coarse { px_size_coarse(g, size * k) } else { px_size_for(g, f, size * k) };
    RunStyle { font: face_font(g, face), fs, sc, dy: dy * size, slant }
}

/// Draw with glyphs leaning by `slant` (x shifts by `slant` per unit above `baseline`).
fn slanted(slant: f32, baseline: f32, draw: impl FnOnce()) {
    if slant == 0.0 {
        draw();
        return;
    }
    let m = Mat4::from_cols_array(&[1.0, 0.0, 0.0, 0.0, -slant, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, slant * baseline, 0.0, 0.0, 1.0]);
    let gl = unsafe { get_internal_gl() }.quad_gl;
    gl.push_model_matrix(m);
    draw();
    let gl = unsafe { get_internal_gl() }.quad_gl;
    gl.pop_model_matrix();
}

/// Letter-spaced gaps in `s` (pairs of neighbours, none next to Japanese).
fn tracked_gaps(s: &str) -> usize {
    let mut n = 0;
    let mut last: Option<char> = None;
    for c in s.chars() {
        if last.is_some_and(|p| tracked(p, c)) {
            n += 1;
        }
        last = Some(c);
    }
    n
}

fn measure_ex(g: &Gfx, f: F, s: &str, size: f32, tracking: f32, coarse: bool) -> f32 {
    let mut w = 0.0;
    for (face, run) in runs(g, f, s) {
        let st = run_style(g, f, face, size, coarse);
        w += measure_text(run, Some(st.font), st.fs, st.sc).width;
    }
    if tracking != 0.0 {
        w += tracking * size * tracked_gaps(s) as f32;
    }
    w
}

/// Text centred on (x, y), rotated by `rot` radians (for tilted lyric words).
pub fn text_rot(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, rot: f32, color: Color) {
    if s.is_empty() || color.a <= 0.003 {
        return;
    }
    let w = measure_ex(g, f, s, size, 0.0, true);
    let (sn, cs) = rot.sin_cos();
    // Rotate each run's baseline-left anchor around the centre.
    let mut ox = -w / 2.0;
    for (face, run) in runs(g, f, s) {
        let st = run_style(g, f, face, size, true);
        let oy = size * 0.36 + st.dy;
        let px = x + ox * cs - oy * sn;
        let py = y + ox * sn + oy * cs;
        draw_text_ex(run, px, py, TextParams { font: Some(st.font), font_size: st.fs, font_scale: st.sc, color, rotation: rot, ..Default::default() });
        ox += measure_text(run, Some(st.font), st.fs, st.sc).width;
    }
}

/// Glyphs are rasterized at a fixed ladder of pixel sizes (8% steps) and scaled to the
/// exact size: animated text (popups, countdowns, title cards) would otherwise rasterize a
/// new glyph set every frame, growing the font atlas (stutters + garbled frames on rebuild).
fn px_size(g: &Gfx, size: f32) -> (u16, f32) {
    let want = (size * g.scale).clamp(4.0, 400.0);
    let fs = if want <= 10.0 {
        want.round()
    } else {
        let step = (want / 10.0).ln() / 1.08f32.ln();
        (10.0 * 1.08f32.powf(step.ceil())).round()
    };
    let fs = fs.clamp(4.0, 420.0) as u16;
    (fs, size / fs as f32)
}

/// Raster sizes for the display/Arabic faces and for flying (perspective-scaled) text:
/// a handful of fixed sizes, scaled smoothly on the GPU. Text that changes size every
/// frame would otherwise rasterize new glyphs (and re-upload a font atlas) every frame.
const COARSE: [f32; 6] = [18.0, 32.0, 56.0, 96.0, 150.0, 220.0];

/// Glyph warm-up for flying text: rasterize `chars` of `f` at raster size number `k`
/// (0..COARSE_N) — or, for k == COARSE_N, upload the font's atlas now. Done ahead of time so a
/// new word never stalls a frame rasterizing glyphs and re-uploading the whole atlas.
pub const COARSE_N: usize = COARSE.len();
pub fn warm(g: &Gfx, f: F, chars: &[char], k: usize) {
    // Each character in the face it will be drawn in (fallbacks included).
    let ch = chain(f);
    let mut faces: Vec<(Face, Vec<char>)> = Vec::new();
    for &c in chars {
        let face = pick(g, &ch, c, None);
        match faces.iter_mut().find(|(fc, _)| *fc == face) {
            Some((_, v)) => v.push(c),
            None => faces.push((face, vec![c])),
        }
    }
    for (face, cs) in faces {
        let fnt = face_font(g, face);
        if k < COARSE_N {
            fnt.populate_font_cache(&cs, COARSE[k] as u16);
        } else if let Some(c) = cs.first() {
            // Any draw with the font flushes its dirty atlas to the GPU.
            draw_text_ex(&c.to_string(), -4000.0, -4000.0, TextParams { font: Some(fnt), font_size: COARSE[0] as u16, color: Color::new(0.0, 0.0, 0.0, 0.0), ..Default::default() });
        }
    }
}

fn px_size_coarse(g: &Gfx, size: f32) -> (u16, f32) {
    let want = size * g.scale;
    let fs = COARSE.iter().copied().find(|c| *c >= want * 0.85).unwrap_or(COARSE[COARSE.len() - 1]);
    (fs as u16, size / fs)
}

fn px_size_for(g: &Gfx, f: F, size: f32) -> (u16, f32) {
    if matches!(f, F::Disp(_) | F::Arabic | F::Goth(_)) {
        px_size_coarse(g, size)
    } else {
        px_size(g, size)
    }
}

/// Width of `s` at `size` (virtual units) with extra `tracking` (em) between letters (none
/// next to Japanese).
pub fn measure(g: &Gfx, f: F, s: &str, size: f32, tracking: f32) -> f32 {
    measure_ex(g, f, s, size, tracking, false)
}

/// Draw text with its cap-height vertically centred on `y`.
pub fn text(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, color: Color, align: Align) {
    text_t(g, f, s, x, y, size, 0.0, color, align);
}

/// Text with letter-spacing (`tracking` in em; none next to Japanese, which is set solid).
#[allow(clippy::too_many_arguments)]
pub fn text_t(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, color: Color, align: Align) {
    if s.is_empty() || color.a <= 0.003 {
        return;
    }
    let mut cx = match align {
        Align::Left => x,
        Align::Center => x - measure(g, f, s, size, tracking) / 2.0,
        Align::Right => x - measure(g, f, s, size, tracking),
    };
    let baseline = y + size * 0.36;
    let mut buf = [0u8; 4];
    let mut last: Option<char> = None;
    let mut it = runs(g, f, s).peekable();
    while let Some((face, run)) = it.next() {
        let st = run_style(g, f, face, size, false);
        let by = baseline + st.dy;
        let params = TextParams { font: Some(st.font), font_size: st.fs, font_scale: st.sc, color, ..Default::default() };
        let more = it.peek().is_some();
        slanted(st.slant, by, || {
            if tracking == 0.0 {
                draw_text_ex(run, cx, by, params);
                if more {
                    cx += measure_text(run, Some(st.font), st.fs, st.sc).width;
                }
                return;
            }
            for c in run.chars() {
                if last.is_some_and(|p| tracked(p, c)) {
                    cx += tracking * size;
                }
                let cs: &str = c.encode_utf8(&mut buf);
                draw_text_ex(cs, cx, by, params.clone());
                cx += measure_text(cs, Some(st.font), st.fs, st.sc).width;
                last = Some(c);
            }
        });
    }
}

/// Filled text with a solid outline (stroke drawn as 8 offset copies).
#[allow(clippy::too_many_arguments)]
pub fn text_stroke(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, fill: Color, stroke: Color, width: f32, align: Align) {
    for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        text_t(g, f, s, x + dx * width * 0.8, y + dy * width * 0.8, size, tracking, stroke, align);
    }
    text_t(g, f, s, x, y, size, tracking, fill, align);
}

/// Text filled with a vertical gradient (top -> bottom). `rainbow` > 0 adds a hue sweep.
#[allow(clippy::too_many_arguments)]
pub fn text_grad(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, top: Color, bottom: Color, rainbow: f32, align: Align) {
    let w = measure(g, f, s, size, tracking);
    let x0 = match align {
        Align::Left => x,
        Align::Center => x - w / 2.0,
        Align::Right => x - w,
    };
    let m = &g.mat_text_grad;
    gl_use_material(m);
    m.set_uniform("c_top", vec4(top.r, top.g, top.b, top.a));
    m.set_uniform("c_bot", vec4(bottom.r, bottom.g, bottom.b, bottom.a));
    m.set_uniform("yrange", vec2(g.frag_y(y - size * 0.42), g.frag_y(y + size * 0.42)));
    m.set_uniform("xrange", vec2(g.frag_x(x0), g.frag_x(x0 + w)));
    m.set_uniform("rainbow", rainbow);
    text_t(g, f, s, x, y, size, tracking, WHITE, align);
    gl_use_default_material();
}

/// Gradient text with an outline - the signature judgement / title look.
#[allow(clippy::too_many_arguments)]
pub fn text_fancy(g: &Gfx, f: F, s: &str, x: f32, y: f32, size: f32, tracking: f32, top: Color, bottom: Color, stroke: Color, rainbow: f32, align: Align) {
    let w = (size * 0.06).max(1.5);
    for (dx, dy) in [(-0.8f32, -0.5f32), (0.8, -0.5), (0.8, 1.3), (-0.8, 1.3)] {
        text_t(g, f, s, x + dx * w, y + dy * w, size, tracking, stroke, align);
    }
    text_grad(g, f, s, x, y, size, tracking, top, bottom, rainbow, align);
}

/// Truncate with an ellipsis to fit `max_w`.
pub fn fit(g: &Gfx, f: F, s: &str, size: f32, tracking: f32, max_w: f32) -> String {
    if measure(g, f, s, size, tracking) <= max_w {
        return s.to_string();
    }
    // The longest start that fits with "…" after it (widths add up character by character).
    let mut buf = [0u8; 4];
    let ell_w = measure(g, f, "…", size, 0.0);
    let (mut w, mut cut) = (0.0, 0);
    let mut last: Option<char> = None;
    for (i, c) in s.char_indices() {
        let ell = if last.is_some_and(|p| tracked(p, '…')) { tracking * size } else { 0.0 } + ell_w;
        if w + ell <= max_w {
            cut = i;
        } else {
            break;
        }
        if last.is_some_and(|p| tracked(p, c)) {
            w += tracking * size;
        }
        w += measure(g, f, c.encode_utf8(&mut buf), size, 0.0);
        last = Some(c);
    }
    // No space or opening bracket right before the ellipsis.
    let head = s[..cut].trim_end_matches(|c: char| c.is_whitespace() || "「『（［｛〔〈《【([{".contains(c));
    if head.is_empty() && ell_w > max_w {
        return String::new();
    }
    format!("{head}…")
}

// ---------------------------------------------------------------- glows

/// Soft additive glow sprite. Caller must have additive mode enabled.
pub fn glow_raw(g: &Gfx, pos: Vec2, radius: f32, color: Color) {
    if color.a <= 0.003 || radius <= 0.0 {
        return;
    }
    draw_texture_ex(
        &g.tex_glow,
        pos.x - radius,
        pos.y - radius,
        color,
        DrawTextureParams { dest_size: Some(vec2(radius * 2.0, radius * 2.0)), ..Default::default() },
    );
}

/// Stretched glow (ellipse).
pub fn glow_ellipse_raw(g: &Gfx, pos: Vec2, rx: f32, ry: f32, color: Color) {
    if color.a <= 0.003 {
        return;
    }
    draw_texture_ex(
        &g.tex_glow,
        pos.x - rx,
        pos.y - ry,
        color,
        DrawTextureParams { dest_size: Some(vec2(rx * 2.0, ry * 2.0)), ..Default::default() },
    );
}

pub fn glow(g: &Gfx, pos: Vec2, radius: f32, color: Color) {
    g.additive(true);
    glow_raw(g, pos, radius, color);
    g.additive(false);
}

// ---------------------------------------------------------------- meshes

fn v(p: Vec2, c: Color) -> Vertex {
    Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, c)
}

/// Convex polygon fill (triangle fan).
pub fn poly(points: &[Vec2], color: Color) {
    if points.len() < 3 || color.a <= 0.003 {
        return;
    }
    let vertices: Vec<Vertex> = points.iter().map(|p| v(*p, color)).collect();
    let mut indices = Vec::with_capacity((points.len() - 2) * 3);
    for i in 1..points.len() as u16 - 1 {
        indices.extend_from_slice(&[0, i, i + 1]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

/// Quad with per-corner colors (p0..p3 clockwise).
pub fn quad(p: [Vec2; 4], c: [Color; 4]) {
    let vertices = vec![v(p[0], c[0]), v(p[1], c[1]), v(p[2], c[2]), v(p[3], c[3])];
    draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: None });
}

pub fn grad_v(r: Rect, top: Color, bottom: Color) {
    quad(
        [vec2(r.x, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h), vec2(r.x, r.y + r.h)],
        [top, top, bottom, bottom],
    );
}

pub fn grad_h(r: Rect, left: Color, right: Color) {
    quad(
        [vec2(r.x, r.y), vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h), vec2(r.x, r.y + r.h)],
        [left, right, right, left],
    );
}

/// Thick polyline as a closed or open outline.
pub fn outline(points: &[Vec2], thick: f32, color: Color, closed: bool) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let a = points[i];
        let b = points[(i + 1) % n];
        draw_line(a.x, a.y, b.x, b.y, thick, color);
    }
}

pub fn ring(c: Vec2, r: f32, thick: f32, color: Color, segs: usize) {
    arc(c, r, thick, 0.0, std::f32::consts::TAU, color, segs);
}

#[allow(clippy::too_many_arguments)]
pub fn arc(c: Vec2, r: f32, thick: f32, a0: f32, a1: f32, color: Color, segs: usize) {
    if color.a <= 0.003 || r <= 0.0 {
        return;
    }
    let segs = round_enough(segs, r + thick / 2.0, a1 - a0);
    let mut vertices = Vec::with_capacity((segs + 1) * 2);
    let mut indices = Vec::with_capacity(segs * 6);
    let (ri, ro) = ((r - thick / 2.0).max(0.0), r + thick / 2.0);
    for i in 0..=segs {
        let a = a0 + (a1 - a0) * i as f32 / segs as f32;
        let d = vec2(a.cos(), a.sin());
        vertices.push(v(c + d * ri, color));
        vertices.push(v(c + d * ro, color));
        if i < segs {
            let k = (i * 2) as u16;
            indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

pub fn disc(c: Vec2, r: f32, color: Color, segs: usize) {
    if color.a <= 0.003 || r <= 0.0 {
        return;
    }
    let segs = round_enough(segs, r, std::f32::consts::TAU);
    let pts: Vec<Vec2> = (0..segs)
        .map(|i| {
            let a = i as f32 / segs as f32 * std::f32::consts::TAU;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    poly(&pts, color);
}

/// Many filled circles in one mesh (halftone fields).
pub fn discs(items: &[(Vec2, f32, Color)], segs: usize) {
    let segs = segs.max(3);
    let mut vertices: Vec<Vertex> = Vec::with_capacity(items.len() * (segs + 1));
    let mut indices: Vec<u16> = Vec::with_capacity(items.len() * segs * 3);
    let ring: Vec<Vec2> = (0..segs).map(|i| Vec2::from_angle(i as f32 / segs as f32 * std::f32::consts::TAU)).collect();
    for (c, r, col) in items {
        // macroquad's batch holds 10 000 vertices / 5 000 indices per draw call.
        if vertices.len() + segs + 1 > 9_800 || indices.len() + segs * 3 > 4_900 {
            draw_mesh(&Mesh { vertices: std::mem::take(&mut vertices), indices: std::mem::take(&mut indices), texture: None });
        }
        let base = vertices.len() as u16;
        vertices.push(v(*c, *col));
        for d in &ring {
            vertices.push(v(*c + *d * *r, *col));
        }
        for i in 0..segs as u16 {
            indices.extend_from_slice(&[base, base + 1 + i, base + 1 + (i + 1) % segs as u16]);
        }
    }
    if !indices.is_empty() {
        draw_mesh(&Mesh { vertices, indices, texture: None });
    }
}

/// Ribbon through `points` with per-point half widths and colors (trails).
pub fn ribbon(points: &[Vec2], half_widths: &[f32], colors: &[Color]) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let mut vertices = Vec::with_capacity(n * 2);
    let mut indices = Vec::with_capacity((n - 1) * 6);
    for i in 0..n {
        let dir = if i + 1 < n { points[i + 1] - points[i] } else { points[i] - points[i - 1] };
        let nrm = vec2(-dir.y, dir.x).normalize_or_zero() * half_widths[i];
        vertices.push(v(points[i] + nrm, colors[i]));
        vertices.push(v(points[i] - nrm, colors[i]));
        if i + 1 < n {
            let k = (i * 2) as u16;
            indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
        }
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

// ---------------------------------------------------------------- UI shapes

/// Rectangle with the top-left and bottom-right corners cut.
pub fn chamfer_pts(r: Rect, cut: f32) -> [Vec2; 6] {
    let c = cut.min(r.w / 2.0).min(r.h / 2.0);
    [
        vec2(r.x + c, r.y),
        vec2(r.x + r.w, r.y),
        vec2(r.x + r.w, r.y + r.h - c),
        vec2(r.x + r.w - c, r.y + r.h),
        vec2(r.x, r.y + r.h),
        vec2(r.x, r.y + c),
    ]
}

pub fn chamfer(r: Rect, cut: f32, fill: Color) {
    poly(&chamfer_pts(r, cut), fill);
}

pub fn chamfer_line(r: Rect, cut: f32, thick: f32, color: Color) {
    outline(&chamfer_pts(r, cut), thick, color, true);
}

/// Parallelogram leaning right by `skew` (horizontal offset of the top edge).
pub fn skew_pts(r: Rect, skew: f32) -> [Vec2; 4] {
    [
        vec2(r.x + skew, r.y),
        vec2(r.x + r.w + skew, r.y),
        vec2(r.x + r.w, r.y + r.h),
        vec2(r.x, r.y + r.h),
    ]
}

pub fn skew(r: Rect, sk: f32, fill: Color) {
    poly(&skew_pts(r, sk), fill);
}

pub fn skew_grad(r: Rect, sk: f32, left: Color, right: Color) {
    let p = skew_pts(r, sk);
    quad(p, [left, right, right, left]);
}

pub fn skew_line(r: Rect, sk: f32, thick: f32, color: Color) {
    outline(&skew_pts(r, sk), thick, color, true);
}

/// Corner brackets around a rect (HUD-style focus marker).
pub fn brackets(r: Rect, len: f32, thick: f32, color: Color) {
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    for (cx, cy, sx, sy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x1, y1, -1.0, -1.0), (x0, y1, 1.0, -1.0)] {
        draw_line(cx, cy, cx + len * sx, cy, thick, color);
        draw_line(cx, cy, cx, cy + len * sy, thick, color);
    }
}

/// Small diamond.
pub fn diamond(c: Vec2, r: f32, color: Color) {
    poly(&[vec2(c.x, c.y - r), vec2(c.x + r, c.y), vec2(c.x, c.y + r), vec2(c.x - r, c.y)], color);
}

pub fn diamond_line(c: Vec2, r: f32, thick: f32, color: Color) {
    outline(&[vec2(c.x, c.y - r), vec2(c.x + r, c.y), vec2(c.x, c.y + r), vec2(c.x - r, c.y)], thick, color, true);
}

/// Four-point sparkle star.
pub fn sparkle(c: Vec2, r: f32, rot: f32, color: Color) {
    if color.a <= 0.003 || r <= 0.0 {
        return;
    }
    let thin = r * 0.22;
    let mut pts = Vec::with_capacity(8);
    for i in 0..8 {
        let a = rot + i as f32 * std::f32::consts::FRAC_PI_4;
        let rr = if i % 2 == 0 { r } else { thin };
        pts.push(c + vec2(a.cos(), a.sin()) * rr);
    }
    // Star is concave: fan from the centre.
    let mut vertices = vec![v(c, color)];
    vertices.extend(pts.iter().map(|p| v(*p, color)));
    let mut indices = Vec::with_capacity(24);
    for i in 0..8u16 {
        indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % 8]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

/// 45-degree hatch lines clipped to a rect.
pub fn hatch(r: Rect, spacing: f32, thick: f32, color: Color) {
    if color.a <= 0.003 {
        return;
    }
    // Lines x - y = k
    let mut k = r.x - (r.y + r.h);
    let kmax = r.x + r.w - r.y;
    while k <= kmax {
        // Intersections of x = y + k with the rect.
        let y0 = (r.x - k).max(r.y);
        let y1 = (r.x + r.w - k).min(r.y + r.h);
        if y1 > y0 {
            draw_line(y0 + k, y0, y1 + k, y1, thick, color);
        }
        k += spacing;
    }
}

/// Rounded-corner key cap outline with label (ESC, ENTER...).
/// The controller buttons for a keycap's key while a controller is in use (else none).
fn pad_glyphs(label: &str) -> Vec<crate::prompts::Glyph> {
    if crate::prompts::active() {
        crate::prompts::for_keys(label)
    } else {
        Vec::new()
    }
}

/// What a keycap says: the key's name ("ESC", "SPACE" stay as printed on keys), except the
/// "ANY KEY" of "press any key" hints, which is words.
pub fn key_text(label: &str) -> &str {
    if label == "ANY KEY" {
        t!("core.key.any")
    } else {
        label
    }
}

/// Width of [`keycap`] for `label` at text size `size`.
pub fn keycap_width(g: &Gfx, label: &str, size: f32) -> f32 {
    let pad = pad_glyphs(label);
    if !pad.is_empty() {
        return crate::prompts::width_all(&pad, size);
    }
    if crate::prompts::key_sprite(label).is_some() {
        size * 1.75
    } else {
        measure(g, F::UiBold, key_text(label), size, 0.04) + size * 1.1
    }
}

/// A key: Kenney's key glyph (Input Prompts, CC0) tinted `color`, or for long labels with no
/// readable glyph (PGUP …) a drawn keycap. Left edge at `x`, centred on `y`; returns the width.
pub fn keycap(g: &Gfx, x: f32, y: f32, label: &str, size: f32, color: Color) -> f32 {
    // With a controller in hand: its button instead (keys it has no button for stay keys).
    let pad = pad_glyphs(label);
    if !pad.is_empty() {
        return crate::prompts::draw_all(g, &pad, x, y, size, color.a);
    }
    if let Some(w) = crate::prompts::key_sprite(label).and_then(|n| crate::prompts::draw_sprite(n, x, y, size * 1.75, color)) {
        return w;
    }
    let label = key_text(label);
    let w = measure(g, F::UiBold, label, size, 0.04) + size * 1.1;
    let h = size * 1.7;
    let r = Rect::new(x, y - h / 2.0, w, h);
    chamfer(r, size * 0.3, Color { a: color.a * 0.12, ..color });
    chamfer_line(r, size * 0.3, 1.6, color);
    text_t(g, F::UiBold, label, x + w / 2.0, y, size, 0.04, color, Align::Center);
    w
}

/// Textured quad with per-corner tint (for soft-faded image backdrops).
/// Corners: top-left, top-right, bottom-right, bottom-left.
pub fn tex_quad(tex: &Texture2D, r: Rect, c: [Color; 4]) {
    let vertices = vec![
        Vertex::new(r.x, r.y, 0.0, 0.0, 0.0, c[0]),
        Vertex::new(r.x + r.w, r.y, 0.0, 1.0, 0.0, c[1]),
        Vertex::new(r.x + r.w, r.y + r.h, 0.0, 1.0, 1.0, c[2]),
        Vertex::new(r.x, r.y + r.h, 0.0, 0.0, 1.0, c[3]),
    ];
    draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(tex.clone()) });
}

// ====================================================================== anti-aliased shapes
//
// Smooth edges without relying on MSAA (the UI layer, offscreen captures and recordings often
// have none): every shape carries a one-pixel fringe that fades to transparent, and circles get
// as many segments as their size needs, so they stay round at any size. The pixel size comes
// from the target being drawn; `Gfx` keeps it current.

thread_local! {
    static PX: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// One physical pixel in the units being drawn (set by `Gfx` whenever its scale changes).
pub fn set_px(px: f32) {
    PX.with(|c| c.set(if px.is_finite() && px > 1e-4 { px } else { 1.0 }));
}

fn px() -> f32 {
    PX.with(|c| c.get())
}

fn clear(c: Color) -> Color {
    Color::new(c.r, c.g, c.b, 0.0)
}

/// `segs` raised to what a circle of radius `r` needs to look round at the current pixel size.
/// Fewer than 12 segments is a deliberate polygon (hexagon, octagon) and is kept.
fn round_enough(segs: usize, r: f32, sweep: f32) -> usize {
    if segs < 12 {
        return segs.max(3);
    }
    segs.max(arc_segs(r, sweep))
}

/// Segments for a smooth arc of radius `r` over `sweep` radians: the chord error stays under a
/// tenth of a pixel.
fn arc_segs(r: f32, sweep: f32) -> usize {
    let rp = (r / px()).max(0.5);
    let full = (std::f32::consts::PI * (5.0 * rp).sqrt()).clamp(16.0, 180.0);
    ((full * sweep.abs() / std::f32::consts::TAU).ceil() as usize).max(3)
}

/// A stroke `thick` wide: (colour, half width of the solid core, half width with the fringe).
/// Strokes thinner than a pixel are drawn a pixel wide and fainter.
fn stroke(color: Color, thick: f32) -> (Color, f32, f32) {
    let f = px();
    let mut col = color;
    let t = if thick < f {
        col.a *= (thick / f).max(0.0);
        f
    } else {
        thick
    };
    (col, (t - f) * 0.5, (t + f) * 0.5)
}

/// A filled circle with a smooth edge.
pub fn aa_disc(c: Vec2, r: f32, color: Color) {
    if color.a <= 0.003 || r <= 0.0 {
        return;
    }
    let f = px();
    let mut col = color;
    if r < f {
        col.a *= r / f;
    }
    let ri = (r - f * 0.5).max(0.0);
    let ro = r.max(f * 0.5) + f * 0.5;
    let n = arc_segs(ro, std::f32::consts::TAU);
    let mut vertices = Vec::with_capacity(2 * n + 1);
    let mut indices: Vec<u16> = Vec::with_capacity(9 * n);
    vertices.push(v(c, col));
    for i in 0..n {
        let d = Vec2::from_angle(i as f32 / n as f32 * std::f32::consts::TAU);
        vertices.push(v(c + d * ri, col));
        vertices.push(v(c + d * ro, clear(col)));
    }
    for i in 0..n {
        let (a, b) = ((1 + 2 * i) as u16, (1 + 2 * ((i + 1) % n)) as u16);
        indices.extend_from_slice(&[0, a, b, a, a + 1, b + 1, a, b + 1, b]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

/// A circle outline `thick` wide (centred on radius `r`) with smooth edges.
pub fn aa_ring(c: Vec2, r: f32, thick: f32, color: Color) {
    aa_arc(c, r, thick, 0.0, std::f32::consts::TAU, color);
}

/// An arc from angle `a0` to `a1` (radians), `thick` wide, with smooth edges.
pub fn aa_arc(c: Vec2, r: f32, thick: f32, a0: f32, a1: f32, color: Color) {
    if color.a <= 0.003 || r <= 0.0 || thick <= 0.0 {
        return;
    }
    let (col, hc, ho) = stroke(color, thick);
    let rs = [(r - ho).max(0.0), (r - hc).max(0.0), r + hc, r + ho];
    let n = arc_segs(rs[3], a1 - a0);
    let mut vertices = Vec::with_capacity(4 * (n + 1));
    let mut indices: Vec<u16> = Vec::with_capacity(18 * n);
    for i in 0..=n {
        let d = Vec2::from_angle(a0 + (a1 - a0) * i as f32 / n as f32);
        for (k, rr) in rs.iter().enumerate() {
            vertices.push(v(c + d * *rr, if k == 0 || k == 3 { clear(col) } else { col }));
        }
    }
    for i in 0..n {
        let (a, b) = ((4 * i) as u16, (4 * (i + 1)) as u16);
        for k in 0..3u16 {
            indices.extend_from_slice(&[a + k, a + k + 1, b + k + 1, a + k, b + k + 1, b + k]);
        }
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

/// A line `thick` wide with smooth edges.
pub fn aa_line(a: Vec2, b: Vec2, thick: f32, color: Color) {
    aa_outline(&[a, b], thick, color, false);
}

/// A polyline (closed or open) `thick` wide with mitred joins and smooth edges.
pub fn aa_outline(points: &[Vec2], thick: f32, color: Color, closed: bool) {
    if color.a <= 0.003 || thick <= 0.0 {
        return;
    }
    let mut p: Vec<Vec2> = Vec::with_capacity(points.len());
    for q in points {
        if p.last().is_none_or(|l: &Vec2| l.distance_squared(*q) > 1e-8) {
            p.push(*q);
        }
    }
    if closed && p.len() > 2 && p[0].distance_squared(p[p.len() - 1]) <= 1e-8 {
        p.pop();
    }
    let n = p.len();
    if n < 2 {
        return;
    }
    let (col, hc, ho) = stroke(color, thick);
    let seg_normal = |i: usize| {
        let d = (p[(i + 1) % n] - p[i]).normalize_or_zero();
        vec2(-d.y, d.x)
    };
    let offs: Vec<Vec2> = (0..n)
        .map(|i| {
            let prev = if i > 0 { Some(seg_normal(i - 1)) } else if closed { Some(seg_normal(n - 1)) } else { None };
            let next = if i + 1 < n || closed { Some(seg_normal(i)) } else { None };
            match (prev, next) {
                (Some(a), Some(b)) => {
                    let m = (a + b).normalize_or_zero();
                    let cos = m.dot(b);
                    // Very sharp turns would make long spikes: fall back to a plain joint.
                    if cos < 0.25 {
                        b
                    } else {
                        m / cos
                    }
                }
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => Vec2::ZERO,
            }
        })
        .collect();
    let count = if closed { n + 1 } else { n };
    // macroquad batches 10 000 vertices / 5 000 indices per draw: chunk long lines.
    const CHUNK: usize = 250;
    let mut start = 0;
    while start + 1 < count {
        let end = (start + CHUNK).min(count - 1);
        let mut vertices = Vec::with_capacity((end - start + 1) * 4);
        let mut indices: Vec<u16> = Vec::with_capacity((end - start) * 18);
        for j in start..=end {
            let (q, m) = (p[j % n], offs[j % n]);
            vertices.push(v(q + m * ho, clear(col)));
            vertices.push(v(q + m * hc, col));
            vertices.push(v(q - m * hc, col));
            vertices.push(v(q - m * ho, clear(col)));
        }
        for s in 0..(end - start) {
            let (a, b) = ((4 * s) as u16, (4 * (s + 1)) as u16);
            for k in 0..3u16 {
                indices.extend_from_slice(&[a + k, a + k + 1, b + k + 1, a + k, b + k + 1, b + k]);
            }
        }
        draw_mesh(&Mesh { vertices, indices, texture: None });
        start = end;
    }
}

/// A filled polygon (convex, or star-shaped around its first point) with smooth edges.
pub fn aa_poly(points: &[Vec2], color: Color) {
    let n = points.len();
    if n < 3 || color.a <= 0.003 {
        return;
    }
    let f = px();
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let sgn = if area >= 0.0 { 1.0 } else { -1.0 };
    let out = |i: usize| {
        let d = (points[(i + 1) % n] - points[i]).normalize_or_zero();
        vec2(d.y, -d.x) * sgn
    };
    let mut vertices = Vec::with_capacity(2 * n);
    for i in 0..n {
        let (a, b) = (out((i + n - 1) % n), out(i));
        let m = (a + b).normalize_or_zero();
        let cos = m.dot(b);
        let m = if cos < 0.25 { b } else { m / cos };
        vertices.push(v(points[i] - m * f * 0.5, color));
        vertices.push(v(points[i] + m * f * 0.5, clear(color)));
    }
    let mut indices: Vec<u16> = Vec::with_capacity((n - 2) * 3 + n * 6);
    for i in 1..n - 1 {
        indices.extend_from_slice(&[0, (2 * i) as u16, (2 * (i + 1)) as u16]);
    }
    for i in 0..n {
        let (a, b) = ((2 * i) as u16, (2 * ((i + 1) % n)) as u16);
        indices.extend_from_slice(&[a, a + 1, b + 1, a, b + 1, b]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

/// A diamond (square on its point), `r` from the centre to each corner, with smooth edges.
pub fn aa_diamond(c: Vec2, r: f32, color: Color) {
    aa_poly(&[vec2(c.x, c.y - r), vec2(c.x + r, c.y), vec2(c.x, c.y + r), vec2(c.x - r, c.y)], color);
}

/// A filled band between `top` and `bottom` (same length, left to right), e.g. a waveform,
/// with per-column colours.
pub fn band(top: &[Vec2], bottom: &[Vec2], colors: &[Color]) {
    let n = top.len().min(bottom.len()).min(colors.len());
    if n < 2 {
        return;
    }
    const CHUNK: usize = 800;
    let mut start = 0;
    while start + 1 < n {
        let end = (start + CHUNK).min(n - 1);
        let mut vertices = Vec::with_capacity((end - start + 1) * 2);
        let mut indices: Vec<u16> = Vec::with_capacity((end - start) * 6);
        for j in start..=end {
            vertices.push(v(top[j], colors[j]));
            vertices.push(v(bottom[j], colors[j]));
        }
        for s in 0..(end - start) {
            let (a, b) = ((2 * s) as u16, (2 * (s + 1)) as u16);
            indices.extend_from_slice(&[a, a + 1, b + 1, a, b + 1, b]);
        }
        draw_mesh(&Mesh { vertices, indices, texture: None });
        start = end;
    }
}
