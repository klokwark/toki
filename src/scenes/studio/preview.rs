//! The Studio's preview: the lane at the playhead, balls coming in, so you see where every ball
//! lands while you scrub.

use super::*;

#[derive(Default)]
pub struct Preview {}

/// Seconds of chart the lane shows ahead of the paddle.
const AHEAD: f64 = 2.2;

impl Studio {
    pub(super) fn draw_preview(&mut self, ctx: &mut Ctx, r: Rect) {
        let g = &ctx.gfx;
        draw_rectangle(r.x, r.y, r.w, r.h, alpha(BG0, 0.35));
        let cx = r.x + r.w / 2.0;
        let bottom = r.y + r.h - 50.0;
        let horizon = r.y + r.h * 0.18;
        let half = (r.w * 0.36).min((bottom - horizon) * 0.9);
        // Depth: z 0 (paddle) .. 1 (AHEAD seconds away); scale falls off like a perspective.
        let proj = |z: f32, x: f32| -> (Vec2, f32) {
            let s = 1.0 / (1.0 + z.max(-0.2) * 3.0);
            (vec2(cx + x * half * s, horizon + (bottom - horizon) * s), s)
        };
        let col = self.diff.color();
        let (l0, _) = proj(0.0, -1.0);
        let (r0, _) = proj(0.0, 1.0);
        let (l1, _) = proj(1.0, -1.0);
        let (r1, _) = proj(1.0, 1.0);
        draw::poly(&[l0, r0, r1, l1], alpha(BG1, 0.6));
        draw_line(l0.x, l0.y, l1.x, l1.y, 2.0, alpha(col, 0.6));
        draw_line(r0.x, r0.y, r1.x, r1.y, 2.0, alpha(col, 0.6));
        // Beat lines.
        let beat = self.p.beat_len();
        let first = ((self.t - self.p.level.offset) / beat).ceil() as i64;
        let mut b = first;
        loop {
            let bt = self.p.level.offset + b as f64 * beat;
            let z = ((bt - self.t) / AHEAD) as f32;
            if z > 1.0 {
                break;
            }
            let (a, _) = proj(z, -1.0);
            let (c, _) = proj(z, 1.0);
            draw_line(a.x, a.y, c.x, c.y, 1.0, alpha(WHITE, if b.rem_euclid(4) == 0 { 0.22 } else { 0.08 }));
            b += 1;
        }
        // Balls, far first.
        let start = self.notes().partition_point(|n| n.end() < self.t - 0.15);
        let end = self.notes().partition_point(|n| n.t <= self.t + AHEAD);
        for n in self.notes()[start..end].iter().rev() {
            let z = ((n.t - self.t) / AHEAD) as f32;
            let kc = kind_color(n.kind);
            if let (Some(et), Some(ex)) = (n.end_t, n.end_x) {
                let steps = 16;
                for i in 0..steps {
                    let k0 = i as f32 / steps as f32;
                    let k1 = (i + 1) as f32 / steps as f32;
                    let za = ((n.t + (et - n.t) * k0 as f64 - self.t) / AHEAD) as f32;
                    let zb = ((n.t + (et - n.t) * k1 as f64 - self.t) / AHEAD) as f32;
                    if za > 1.0 || zb < -0.1 {
                        continue;
                    }
                    let (pa, sa) = proj(za.max(-0.1), n.x + (ex - n.x) * k0);
                    let (pb, _) = proj(zb.min(1.0), n.x + (ex - n.x) * k1);
                    draw_line(pa.x, pa.y, pb.x, pb.y, 10.0 * sa, alpha(kc, 0.55));
                }
            }
            if z < -0.1 {
                continue;
            }
            let (p, s) = proj(z, n.x);
            let size = 16.0 * s;
            let fade = if z < 0.0 { 1.0 + z * 8.0 } else { 1.0 };
            match n.kind {
                NoteKind::Smash => draw::diamond(p, size * 1.3, alpha(kc, fade)),
                NoteKind::Spike => draw::poly(&[p + vec2(0.0, -size * 1.2), p + vec2(size, size * 0.8), p + vec2(-size, size * 0.8)], alpha(kc, fade)),
                _ => draw_circle(p.x, p.y, size, alpha(kc, fade)),
            }
        }
        // The paddle line and where the bot would be.
        draw_line(l0.x - 20.0, l0.y, r0.x + 20.0, r0.y, 3.0, alpha(WHITE, 0.7));
        let next = self.notes().iter().find(|n| n.t >= self.t - 0.05).map(|n| n.x).unwrap_or(0.0);
        let (pp, _) = proj(0.0, next);
        draw_rectangle(pp.x - 46.0, pp.y - 5.0, 92.0, 10.0, col);
        draw::text_t(g, F::UiBold, "LANE PREVIEW", r.x + 16.0, r.y + 22.0, 12.0, 0.24, TEXT_FAINT, Align::Left);
    }
}
