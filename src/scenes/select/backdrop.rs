//! Song select backdrops for the songs with their own level world (SplitScreen, She Likes a
//! Boy, Like That): while one of them is selected, a calm take on its level sits behind the
//! menu instead of the concert stage, moving with the preview. Swaps dip through the dark so
//! nothing pops, and wait for the selection to settle (scrolling past costs nothing).

use crate::app::Ctx;
use crate::gfx::{draw, Gfx};
use crate::scenes::game::rest_proj;
use crate::scenes::splitscreen::{P1, P2};
use crate::scenes::visualizer::Viz;
use crate::song::SongEntry;
use crate::ui::theme::*;
use crate::util::*;
use macroquad::prelude::*;

enum Look {
    Stage,
    /// The level's own world (gothic nave, visualizer tunnel) at rest.
    World(Box<Viz>),
    /// SplitScreen: its night sky in two panes and the seam between them (the 3D level
    /// itself is too heavy to keep running behind a menu).
    Split,
    /// Definite: the burst behind the blade, drawn flat (same reason).
    Definite,
}

pub struct Backdrop {
    /// Song whose look is on screen (None: the stage).
    shown: Option<String>,
    look: Look,
    title: String,
    artist: String,
    /// 1 = hidden under the dark (mid-swap).
    veil: f32,
    /// How long the selection has wanted another look.
    wait: f32,
    sky: Option<Texture2D>,
}

const NAVY: Color = hex(0x02040d);
const ICE: Color = hex(0xdaf6ff);

fn themed(e: &SongEntry) -> bool {
    matches!(e.meta.mode.as_str(), "gothic" | "visualizer" | "splitscreen" | "definite")
}

impl Backdrop {
    pub fn new() -> Backdrop {
        Backdrop { shown: None, look: Look::Stage, title: String::new(), artist: String::new(), veil: 0.0, wait: 0.0, sky: None }
    }

    fn swap(&mut self, ctx: &Ctx, e: Option<&SongEntry>) {
        self.shown = e.map(|e| e.id.clone());
        self.look = match e {
            Some(e) if e.meta.mode == "splitscreen" => {
                if self.sky.is_none() {
                    self.sky = Some(crate::gfx::mipmapped_png(crate::scenes::splitgl::SKY_JPG));
                }
                Look::Split
            }
            Some(e) if e.meta.mode == "definite" => Look::Definite,
            Some(e) => match Viz::for_song(e, &ctx.gfx) {
                Some(v) => Look::World(Box::new(v)),
                None => Look::Stage,
            },
            None => Look::Stage,
        };
        if let Some(e) = e {
            self.title = e.meta.title.clone();
            self.artist = e.meta.artist.clone();
        }
    }

    pub fn draw(&mut self, ctx: &mut Ctx, cur: Option<&SongEntry>) {
        let dt = ctx.dt;
        let want = cur.filter(|e| themed(e));
        if want.map(|e| e.id.as_str()) != self.shown.as_deref() {
            self.wait += dt;
            self.veil = (self.veil + dt / 0.16).min(1.0);
            if self.veil >= 1.0 && self.wait > 0.12 {
                self.swap(ctx, want);
            }
        } else {
            self.wait = 0.0;
            self.veil = (self.veil - dt / 0.45).max(0.0);
        }
        let b = ctx.beat();
        let g = &ctx.gfx;
        let (vw, vh) = (g.vw, g.vh);
        match &mut self.look {
            Look::Stage => {
                let look = super::super::menu_look(ctx, 3);
                ctx.stage.draw(&ctx.gfx, &look);
            }
            Look::World(v) => {
                v.menu_idle(dt, b.pulse, b.energy);
                v.draw_world(g, &|p| rest_proj(vw / 2.0, vh, p), ctx.time, b.pulse, &self.title, &self.artist);
                // Darker than in the level so the menu reads on top (the tunnel's dot walls
                // and marquees are busier than the nave).
                let dim = if matches!(**v, Viz::Slab(_)) { 0.45 } else { 0.22 };
                draw_rectangle(-50.0, -50.0, vw + 100.0, vh + 100.0, alpha(BG0, dim));
            }
            Look::Split => {
                if let Some(sky) = &self.sky {
                    split_sky(g, sky, ctx.time, b.pulse, b.energy);
                }
            }
            Look::Definite => definite_sky(g, ctx.time, b.pulse, b.energy),
        }
        if self.veil > 0.0 {
            draw_rectangle(-50.0, -50.0, vw + 100.0, vh + 100.0, alpha(BG0, ease_in_out_cubic(self.veil)));
        }
    }
}

/// Two players' views of the same night: the left pane graded the level's vivid blue, the
/// right one the real night sky, each looking a different way, with the glowing seam between.
fn split_sky(g: &Gfx, sky: &Texture2D, time: f32, pulse: f32, energy: f32) {
    let (vw, vh) = (g.vw, g.vh);
    draw_rectangle(-50.0, -50.0, vw + 100.0, vh + 100.0, NAVY);
    // The seam runs through the gap between the song panel and the list.
    let top = vec2(vw * 0.465, -40.0);
    let bot = vec2(vw * 0.375, vh + 40.0);
    let x_at = |y: f32| top.x + (bot.x - top.x) * (y - top.y) / (bot.y - top.y);
    // Equirectangular sky: the window keeps the image's aspect on screen.
    let us = 0.32;
    let vs = us * 4096.0 / vw * vh / 2048.0;
    let lift = 0.04 + 0.04 * energy;
    let panes = [
        // (left edge, right edge, u0, v0, tint top, tint bottom)
        (true, 0.10 + 0.012 * (time * 0.05).sin(), 0.08, hex(0x7cc8ff), hex(0x2a78d8)),
        (false, 0.37 + 0.012 * (time * 0.04 + 2.0).sin(), 0.13, hex(0xd8d4f0), hex(0x8a84b8)),
    ];
    for (left, u0, v0, c_top, c_bot) in panes {
        let k = 0.82 + lift + 0.1 * pulse;
        let (ct, cb) = (scale_rgb(c_top, k), scale_rgb(c_bot, k * 0.9));
        let (xa_t, xb_t, xa_b, xb_b) = if left { (-50.0, x_at(-50.0), -50.0, x_at(vh + 50.0)) } else { (x_at(-50.0), vw + 50.0, x_at(vh + 50.0), vw + 50.0) };
        let pts = [vec2(xa_t, -50.0), vec2(xb_t, -50.0), vec2(xb_b, vh + 50.0), vec2(xa_b, vh + 50.0)];
        let verts: Vec<Vertex> = pts
            .iter()
            .map(|p| {
                let u = u0 + p.x / vw * us;
                let v = v0 + p.y / vh * vs;
                let c = if p.y < vh / 2.0 { ct } else { cb };
                Vertex::new(p.x, p.y, 0.0, u, v, c)
            })
            .collect();
        draw_mesh(&Mesh { vertices: verts, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(sky.clone()) });
    }
    g.additive(true);
    // Each player's colour washes in from their outer edge.
    draw::grad_h(Rect::new(-50.0, -50.0, vw * 0.4, vh + 100.0), alpha(P1, 0.10 + 0.05 * pulse), alpha(P1, 0.0));
    draw::grad_h(Rect::new(vw * 0.65, -50.0, vw * 0.35 + 50.0, vh + 100.0), alpha(P2, 0.0), alpha(P2, 0.09 + 0.05 * pulse));
    // The seam: coloured glow, white-hot core, brighter on the beat.
    let w = 1.5 + 2.0 * pulse;
    let (a, b) = (top, bot);
    for (col, ww, al) in [(P1, w * 6.0, 0.1), (P2, w * 2.5, 0.18), (ICE, w, 0.7)] {
        draw_line(a.x, a.y, b.x, b.y, ww, alpha(col, al * (0.75 + 0.25 * pulse)));
    }
    let steps = 6;
    for i in 0..=steps {
        let p = a + (b - a) * (i as f32 / steps as f32);
        draw::glow_raw(g, p, 120.0, alpha(P1, 0.05 + 0.04 * pulse));
    }
    g.additive(false);
    // The menu needs calm at the bottom (hints) and the top (tabs).
    draw::grad_v(Rect::new(-50.0, vh * 0.62, vw + 100.0, vh * 0.38 + 50.0), alpha(NAVY, 0.0), alpha(NAVY, 0.85));
    draw::grad_v(Rect::new(-50.0, -50.0, vw + 100.0, vh * 0.18 + 50.0), alpha(NAVY, 0.55), alpha(NAVY, 0.0));
}

/// Definite at rest: the light burst behind the blade, its rays turning slowly, the blade a
/// dark silhouette with burning edges, a red lake under it and drops drifting in the air.
fn definite_sky(g: &Gfx, time: f32, pulse: f32, energy: f32) {
    use crate::scenes::definite::HOT;
    const INK: Color = hex(0x090205);
    const PEACH: Color = hex(0xfde9e1);
    let (vw, vh) = (g.vw, g.vh);
    draw_rectangle(-50.0, -50.0, vw + 100.0, vh + 100.0, INK);
    // The burst sits in the gap between the song panel and the list, like the seam does.
    let c = vec2(vw * 0.44, vh * 0.36);
    let horizon = vh * 0.62;
    g.additive(true);
    draw::grad_v(Rect::new(-50.0, -50.0, vw + 100.0, horizon + 50.0), alpha(HOT, 0.02), alpha(HOT, 0.12 + 0.04 * energy));
    let n = 30;
    for i in 0..n {
        let h = hash01(i as u64, 91);
        let a = i as f32 / n as f32 * std::f32::consts::TAU + time * (0.02 + 0.02 * h) * if i % 2 == 0 { 1.0 } else { -1.0 };
        let d = vec2(a.cos(), a.sin());
        let nrm = vec2(-d.y, d.x);
        let len = vw * (0.45 + 0.4 * h);
        let w = 14.0 + 50.0 * h;
        let al = (0.035 + 0.04 * h) * (0.8 + 0.4 * pulse);
        draw::quad([c + nrm * 2.0, c - nrm * 2.0, c + d * len - nrm * w, c + d * len + nrm * w], [alpha(PEACH, al), alpha(PEACH, al), alpha(HOT, 0.0), alpha(HOT, 0.0)]);
    }
    draw::glow_ellipse_raw(g, c, vw * 0.45, 10.0 + 6.0 * pulse, alpha(mix(HOT, PEACH, 0.4), 0.35));
    draw::glow_raw(g, c, 520.0, alpha(HOT, 0.28 + 0.1 * pulse));
    draw::glow_raw(g, c, 160.0, alpha(mix(HOT, PEACH, 0.6), 0.6));
    draw::glow_raw(g, c, 40.0 + 10.0 * pulse, alpha(PEACH, 0.9));
    g.additive(false);
    // The lake, mirroring the burst.
    draw::grad_v(Rect::new(-50.0, horizon, vw + 100.0, vh - horizon + 50.0), hex(0x2c0a12), INK);
    g.additive(true);
    draw::glow_ellipse_raw(g, vec2(c.x, horizon + 6.0), 260.0, 90.0, alpha(HOT, 0.22 + 0.08 * pulse));
    draw_line(-50.0, horizon, vw + 50.0, horizon, 1.5, alpha(mix(HOT, PEACH, 0.5), 0.4));
    g.additive(false);
    // The blade: two slabs leaning left, standing in front of the burst.
    let s = vh / 900.0 * 26.0;
    let base = vec2(c.x + 0.4 * s, horizon);
    let pt = |x: f32, y: f32| base + vec2(x * s, -y * s);
    let slabs = [[pt(1.2, 0.0), pt(3.6, 0.0), pt(0.6, 15.0), pt(-1.8, 15.0)], [pt(-2.1, 0.0), pt(0.3, 0.0), pt(-1.3, 8.0), pt(-3.7, 8.0)]];
    for q in &slabs {
        draw::poly(q, hex(0x0d0407));
        draw::outline(q, 1.5, alpha(mix(HOT, PEACH, 0.35), 0.55 + 0.25 * pulse), true);
    }
    // The cut between them burns.
    g.additive(true);
    let (a, b) = ((slabs[0][0] + slabs[1][1]) * 0.5, (slabs[0][0].lerp(slabs[0][3], 8.0 / 15.0) + slabs[1][2]) * 0.5);
    draw_line(a.x, a.y, b.x, b.y, 3.0 + 2.0 * pulse, alpha(PEACH, 0.7));
    draw_line(a.x, a.y, b.x, b.y, 14.0, alpha(HOT, 0.25));
    // Drops hanging in the air, drifting.
    for i in 0..46u64 {
        let h1 = hash01(i, 3);
        let h2 = hash01(i, 7);
        let h3 = hash01(i, 11);
        let x = ((h1 + time * (0.004 + 0.006 * h3)).fract()) * (vw + 100.0) - 50.0;
        let y = h2 * horizon * 0.95 + (time * 0.4 + h1 * 20.0).sin() * 6.0;
        let r = 1.5 + 5.0 * h3 * h3;
        draw::glow_raw(g, vec2(x, y), r * 3.0, alpha(HOT, 0.18));
        draw::disc(vec2(x, y), r, alpha(mix(HOT, PEACH, 0.2), 0.7), 12);
        draw::disc(vec2(x - r * 0.3, y - r * 0.3), r * 0.3, alpha(PEACH, 0.6), 8);
    }
    g.additive(false);
    // Calm at the top and bottom for the menu.
    draw::grad_v(Rect::new(-50.0, vh * 0.66, vw + 100.0, vh * 0.34 + 50.0), alpha(INK, 0.0), alpha(INK, 0.85));
    draw::grad_v(Rect::new(-50.0, -50.0, vw + 100.0, vh * 0.18 + 50.0), alpha(INK, 0.55), alpha(INK, 0.0));
}
