//! The painted world behind the court: one sea, one little lighthouse island on the left, a
//! cliff with a cottage on the right, and a sky that follows the song (night → dawn → day →
//! sunset → overcast → Star Guardian dusk → starfall → a night room → moonlit sea → daylight
//! → golden hour → night). Every landmark and every big sparkle is placed by hand.
use crate::data::MOTIF;
use crate::kit::*;
use toki_script::*;

pub static mut HY: f32 = 497.0;

/// The horizon (screen y), followed smoothly; kept while the lane flips over.
pub fn horizon() -> f32 {
    unsafe { HY }
}

pub const SEA_WORD: f32 = 48.98;
pub const BRING_SEA: f32 = 146.24;
pub const SUN_SET: f32 = 75.4;
pub const OVERCAST: f32 = 77.26;
pub const CRY: f32 = 80.89;
pub const DAYLIGHT: f32 = 151.59;
pub const VINES: f32 = 131.63;
pub const ROOM: f32 = 134.4;

// ------------------------------------------------------------------ the sky's looks

#[derive(Clone, Copy)]
pub struct Sky {
    pub top: C,
    pub mid: C,
    pub hor: C,
    pub cloud: C,
    pub stars: f32,
    pub ground: C,
    pub sea: C,
    pub accent: C,
}

struct Look {
    t: f32,
    fade: f32,
    top: u32,
    mid: u32,
    hor: u32,
    cloud: u32,
    stars: f32,
    ground: u32,
    sea: u32,
    accent: u32,
}

#[rustfmt::skip]
const LOOKS: [Look; 13] = [
    // intro: the cover's navy night
    Look { t: 0.0, fade: 1.0, top: 0x070b24, mid: 0x141b4a, hor: 0x39408a, cloud: 0x2a3070, stars: 1.0, ground: 0x0b1030, sea: 0x10184a, accent: 0xb9c6ff },
    // chorus 1: dawn
    Look { t: 15.73, fade: 9.0, top: 0x1c2160, mid: 0x7a5cb0, hor: 0xffb3b8, cloud: 0xff9fc4, stars: 0.35, ground: 0x2c2560, sea: 0x4a4790, accent: 0xffa8cf },
    // verse 1: a blue day
    Look { t: 40.2, fade: 2.5, top: 0x3b86e8, mid: 0x7fbff8, hor: 0xcfeaff, cloud: 0xffffff, stars: 0.0, ground: 0x3a6fb4, sea: 0x3f8fe0, accent: 0xffb3d1 },
    // verse 2: golden afternoon...
    Look { t: 64.6, fade: 3.0, top: 0x5566cc, mid: 0xb08ad8, hor: 0xffd8a0, cloud: 0xffe0cc, stars: 0.0, ground: 0x4a4f9a, sea: 0x6a78c8, accent: 0xffc29a },
    // ...the setting sun
    Look { t: SUN_SET, fade: 6.0, top: 0x343a96, mid: 0xee86a2, hor: 0xffa860, cloud: 0xff9fa0, stars: 0.15, ground: 0x3a2f78, sea: 0x8a5a9a, accent: 0xffa07a },
    // overcast
    Look { t: OVERCAST + 0.8, fade: 1.6, top: 0x23283c, mid: 0x3a3f55, hor: 0x5c6176, cloud: 0x4a5068, stars: 0.0, ground: 0x1b1f30, sea: 0x2c3248, accent: 0xb4bcd8 },
    // chorus 2: Star Guardian dusk, the light floods back on the comet
    Look { t: bar(57.0) + 0.05, fade: 0.35, top: 0x1a1450, mid: 0x5b3aa0, hor: 0xff8fc8, cloud: 0xd59ae8, stars: 1.0, ground: 0x241a58, sea: 0x3a2a7a, accent: 0xff8fc8 },
    // hook: starfall
    Look { t: bar(73.0), fade: 0.5, top: 0x07071f, mid: 0x24124f, hor: 0xb54aa0, cloud: 0x5a3a8a, stars: 1.0, ground: 0x100a2c, sea: 0x1c1448, accent: 0xd0a0ff },
    // bridge: a night room, vines
    Look { t: bar(81.0), fade: 3.0, top: 0x080b1e, mid: 0x141b38, hor: 0x2e3a62, cloud: 0x222c4e, stars: 0.75, ground: 0x0a0e22, sea: 0x121a3a, accent: 0x9fb0ff },
    // bridge 2: moonlit, the sea comes back
    Look { t: bar(90.0), fade: 1.2, top: 0x0e1744, mid: 0x22407a, hor: 0x6aa3dc, cloud: 0x3a5a9a, stars: 0.8, ground: 0x0c1838, sea: 0x1a3a78, accent: 0x8fe0ff },
    // verse 3: daylight
    Look { t: DAYLIGHT, fade: 1.2, top: 0x4f9cf2, mid: 0x93cdfa, hor: 0xffe8cc, cloud: 0xffffff, stars: 0.0, ground: 0x3f7cc0, sea: 0x4f9ce8, accent: 0x9fd8ff },
    // chorus 3: golden hour, everything
    Look { t: bar(114.0) + 0.05, fade: 0.4, top: 0x2f2380, mid: 0xc86fb8, hor: 0xffd38a, cloud: 0xffbfd0, stars: 0.7, ground: 0x2c2068, sea: 0x6a4aa0, accent: 0xffb0d0 },
    // outro: back to the night
    Look { t: bar(130.0), fade: 3.0, top: 0x070b24, mid: 0x141b4a, hor: 0x39408a, cloud: 0x2a3070, stars: 1.0, ground: 0x0b1030, sea: 0x10184a, accent: 0xb9c6ff },
];

fn sky_of(l: &Look) -> Sky {
    Sky { top: c(l.top), mid: c(l.mid), hor: c(l.hor), cloud: c(l.cloud), stars: l.stars, ground: c(l.ground), sea: c(l.sea), accent: c(l.accent) }
}

pub fn sky_at(t: f32) -> Sky {
    let mut j = 0;
    for (i, l) in LOOKS.iter().enumerate() {
        if t >= l.t - l.fade {
            j = i;
        }
    }
    let cur = sky_of(&LOOKS[j]);
    if j == 0 || t >= LOOKS[j].t {
        return cur;
    }
    let prev = sky_of(&LOOKS[j - 1]);
    let k = sstep(LOOKS[j].t - LOOKS[j].fade, LOOKS[j].t, t);
    Sky {
        top: prev.top.mix(cur.top, k),
        mid: prev.mid.mix(cur.mid, k),
        hor: prev.hor.mix(cur.hor, k),
        cloud: prev.cloud.mix(cur.cloud, k),
        stars: lerp(prev.stars, cur.stars, k),
        ground: prev.ground.mix(cur.ground, k),
        sea: prev.sea.mix(cur.sea, k),
        accent: prev.accent.mix(cur.accent, k),
    }
}

pub fn drums(t: f32) -> bool {
    let b = bars(t);
    (26.0..42.0).contains(&b) || (57.0..81.0).contains(&b) || (90.0..98.0).contains(&b) || (114.0..130.0).contains(&b)
}

/// The sun: position, radius, how much of it there is.
fn sun(t: f32, hy: f32) -> (f32, f32, f32, f32) {
    let dawn = (lerp(1250.0, 1300.0, ease_io(prog(t, 15.7, 26.0))), lerp(hy + 30.0, hy - 150.0, ease_io(prog(t, 15.7, 26.0))));
    let day = (1330.0, 190.0);
    let set = (1190.0, hy + 8.0);
    if t < 40.2 {
        (dawn.0, dawn.1, 62.0, sstep(14.0, 20.0, t))
    } else if t < 64.6 {
        let k = ease_io(prog(t, 40.2, 3.0));
        (lerp(dawn.0, day.0, k), lerp(dawn.1, day.1, k), 58.0, 1.0)
    } else if t < OVERCAST + 1.0 {
        let k = ease_io(prog(t, 64.6, SUN_SET - 64.6));
        (lerp(day.0, set.0, k), lerp(day.1, set.1, k), lerp(58.0, 78.0, k), 1.0 - sstep(SUN_SET, OVERCAST + 1.0, t))
    } else if t < bar(98.0) - 3.0 {
        (0.0, 0.0, 0.0, 0.0)
    } else if t < 172.0 {
        let k = ease_out(prog(t, DAYLIGHT - 0.3, 3.0));
        (1300.0, lerp(hy + 20.0, 200.0, k), 60.0, sstep(DAYLIGHT - 0.4, DAYLIGHT + 0.2, t) * (1.0 - sstep(171.5, 174.6, t)))
    } else if t < bar(130.0) + 4.0 {
        let k = ease_io(prog(t, bar(114.0), bar(130.0) - bar(114.0)));
        (lerp(1250.0, 1220.0, k), lerp(hy - 95.0, hy + 6.0, k), 84.0, sstep(bar(114.0) - 0.3, bar(114.0) + 0.3, t) * (1.0 - sstep(bar(130.0), bar(130.0) + 3.0, t)))
    } else {
        (0.0, 0.0, 0.0, 0.0)
    }
}

/// How much of the overcast is over the sky (it rolls in on "overcast", rains on "cry" and is
/// blown away by chorus two's comet).
fn overcast(t: f32) -> f32 {
    sstep(OVERCAST - 1.0, OVERCAST + 1.2, t) * (1.0 - sstep(bar(57.0) - 0.05, bar(57.0) + 0.7, t))
}

// ------------------------------------------------------------------ hand-placed things

/// The cover's sparkles: (x, y, size).
#[rustfmt::skip]
const CROWN: [(f32, f32, f32); 22] = [
    (150.0, 112.0, 30.0), (318.0, 236.0, 13.0), (505.0, 84.0, 19.0), (688.0, 186.0, 9.0), (842.0, 60.0, 15.0),
    (1084.0, 128.0, 11.0), (1262.0, 72.0, 24.0), (1452.0, 96.0, 14.0), (1782.0, 262.0, 15.0), (1866.0, 74.0, 11.0),
    (86.0, 320.0, 11.0), (252.0, 404.0, 17.0), (612.0, 352.0, 8.0), (1352.0, 372.0, 9.0), (1536.0, 430.0, 19.0),
    (1718.0, 452.0, 8.0), (978.0, 292.0, 7.0), (420.0, 160.0, 8.0), (1162.0, 418.0, 6.0), (760.0, 438.0, 10.0),
    (1828.0, 380.0, 12.0), (1180.0, 236.0, 16.0),
];

/// Long painted cloud streaks: (x, height over the horizon, half length, thickness, drift).
#[rustfmt::skip]
const STREAKS: [(f32, f32, f32, f32, f32); 9] = [
    (250.0, 42.0, 250.0, 9.0, 3.0), (560.0, 70.0, 180.0, 7.0, 5.0), (1450.0, 48.0, 300.0, 11.0, 2.5),
    (1720.0, 96.0, 210.0, 8.0, 4.0), (960.0, 150.0, 330.0, 7.0, 1.5), (300.0, 178.0, 210.0, 6.0, 6.0),
    (1530.0, 210.0, 260.0, 8.0, 3.5), (770.0, 262.0, 170.0, 5.0, 7.0), (1180.0, 330.0, 230.0, 5.0, 2.0),
];

/// Where the hook's shooting stars start.
const FALL: [(f32, f32); 7] = [(1500.0, 40.0), (1100.0, 20.0), (1760.0, 120.0), (820.0, 50.0), (1340.0, 140.0), (600.0, 30.0), (1640.0, 10.0)];

/// The birds' formation (offsets from the leader).
const FLOCK: [(f32, f32, f32); 7] = [(0.0, 0.0, 1.0), (38.0, -16.0, 0.85), (40.0, 18.0, 0.9), (78.0, -30.0, 0.75), (84.0, 34.0, 0.8), (120.0, -8.0, 0.7), (150.0, 24.0, 0.6)];

/// Sky lanterns in the last chorus: (x, start delay in bars, rise speed).
#[rustfmt::skip]
const LANTERNS: [(f32, f32, f32); 14] = [
    (120.0, 0.0, 1.0), (300.0, 1.5, 0.8), (1640.0, 0.5, 0.9), (1820.0, 2.0, 1.1), (210.0, 4.0, 0.95), (1730.0, 5.0, 0.85),
    (60.0, 7.0, 1.0), (360.0, 8.5, 0.9), (1580.0, 7.5, 1.05), (1880.0, 9.0, 0.8), (160.0, 11.0, 1.0), (1700.0, 12.0, 0.95),
    (280.0, 13.5, 0.85), (1800.0, 14.0, 1.0),
];

// ------------------------------------------------------------------ pieces

fn sky_grad(w: f32, hy: f32, s: &Sky) {
    let m = hy * 0.56;
    vgrad(0.0, w, -4.0, m, s.top.a(1.0), s.mid.a(1.0));
    vgrad(0.0, w, m, hy + 2.0, s.mid.a(1.0), s.hor.a(1.0));
}

fn sea(w: f32, h: f32, hy: f32, s: &Sky, t: f32, sun: (f32, f32, f32, f32), moon: f32) {
    let top = s.hor.mix(s.sea, 0.45);
    vgrad(0.0, w, hy, hy + 70.0, top.a(1.0), s.sea.a(1.0));
    vgrad(0.0, w, hy + 70.0, h + 4.0, s.sea.a(1.0), s.sea.dark(0.45).a(1.0));
    // A bright seam on the horizon.
    rect(0.0, hy - 1.0, w, 2.0, s.hor.bright(0.4).a(0.7));
    additive(true);
    // The sun's (or the moon's) path of light on the water.
    let (lx, la, lc) = if sun.3 > 0.01 { (sun.0, sun.3, s.hor.bright(0.3)) } else { (1640.0, moon * 0.7, c(0xdfe8ff)) };
    if la > 0.01 {
        let mut y = hy + 3.0;
        let mut i = 0u32;
        while y < h {
            let d = (y - hy) / (h - hy);
            let half = (14.0 + 210.0 * d) * (0.55 + 0.45 * sin(t * 1.7 + i as f32 * 1.3));
            let x = lx + 40.0 * d * sin(t * 0.9 + i as f32 * 0.7);
            line(x - half, y, x + half, y, 1.5 + 3.0 * d, lc.a(la * 0.42 * (1.0 - d * 0.6)));
            y += 5.0 + 16.0 * d;
            i += 1;
        }
    }
    // Glints drifting on the water.
    for i in 0..44u32 {
        let d = hash(i, 1);
        let y = hy + 6.0 + (h - hy) * d * d;
        let x = fract(hash(i, 2) + t * 0.004 * (1.0 + d)) * w;
        let tw = 0.5 + 0.5 * sin(t * (1.5 + hash(i, 3) * 2.0) + i as f32);
        let len = 6.0 + 40.0 * d;
        line(x - len, y, x + len, y, 1.0 + 2.0 * d, s.hor.bright(0.5).a(0.12 * tw));
    }
    additive(false);
}

fn stars(w: f32, hy: f32, s: &Sky, t: f32) {
    if s.stars < 0.01 {
        return;
    }
    additive(true);
    // Dust.
    for i in 0..110u32 {
        let x = hash(i, 11) * w;
        let y = hash(i, 12) * (hy - 30.0);
        let tw = 0.55 + 0.45 * sin(t * (0.8 + hash(i, 13) * 2.5) + i as f32);
        circle(x, y, 1.0 + 1.3 * hash(i, 14), c(0xf4f2ff).a(s.stars * 0.55 * tw));
    }
    // The cover's sparkles, which light up one by one on the intro's piano notes.
    for (i, &(x, y, sz)) in CROWN.iter().enumerate() {
        let mut pop = 0.0f32;
        for (k, &(nt, _)) in MOTIF.iter().enumerate() {
            if k % CROWN.len() == i && t >= nt && t < nt + 1.2 {
                pop = pop.max(1.0 - (t - nt) / 1.2);
            }
        }
        let tw = 0.8 + 0.2 * sin(t * 1.3 + i as f32 * 2.1);
        let sc = sz * tw * (1.0 + 0.9 * pop * pop);
        let a = s.stars * (0.75 + 0.25 * pop);
        glow(x, y, sc * 2.6, c(0xbcc8ff).a(0.22 * a + 0.3 * pop * s.stars));
        sparkle(x, y, sc, c(0xffffff).a(a));
    }
    additive(false);
}

fn moon(s: &Sky, t: f32) -> f32 {
    let a = s.stars * (1.0 - sstep(DAYLIGHT - 2.0, DAYLIGHT, t) * (1.0 - sstep(bar(129.0), bar(131.0), t)));
    let a = a * (1.0 - window(t, bar(57.0), bar(81.0), 0.5, 2.0) * 0.6);
    if a < 0.01 {
        return 0.0;
    }
    let (x, y, r) = (1640.0, 168.0, 40.0);
    additive(true);
    glow(x, y, r * 5.0, c(0x9fb0ff).a(0.2 * a));
    additive(false);
    circle(x, y, r, c(0xfff6e2).a(a));
    // The crescent: the sky takes a bite.
    let bite = s.top.mix(s.mid, clamp01((y - r * 0.2) / (horizon() * 0.56)));
    circle(x + r * 0.42, y - r * 0.2, r * 0.86, bite.a(a));
    a
}

fn sun_disc(sun: (f32, f32, f32, f32), s: &Sky, hy: f32) {
    let (x, y, r, a) = sun;
    if a < 0.01 {
        return;
    }
    additive(true);
    // Soft: the game's bloom adds to it.
    glow(x, y, r * 6.0, s.hor.a(0.2 * a));
    glow(x, y, r * 2.6, c(0xfff2c8).a(0.28 * a));
    additive(false);
    // Below the horizon the sea hides it.
    if y - r < hy {
        let col = c(0xfff4d6).mix(s.hor, 0.25);
        let bottom = (y + r).min(hy);
        let n = 16;
        for i in 0..n {
            let y0 = y - r + (bottom - (y - r)) * i as f32 / n as f32;
            let y1 = y - r + (bottom - (y - r)) * (i + 1) as f32 / n as f32;
            let ym = (y0 + y1) * 0.5;
            let half = (r * r - (ym - y) * (ym - y)).max(0.0).sqrt();
            rect(x - half, y0, half * 2.0, y1 - y0 + 0.5, col.a(a));
        }
    }
}

fn streaks(s: &Sky, hy: f32, t: f32, sun: (f32, f32, f32, f32), oc: f32) {
    let lit = s.hor.bright(0.35);
    for (i, &(x, up, half, th, drift)) in STREAKS.iter().enumerate() {
        let x = x + drift * t * 0.6 - 40.0;
        let y = hy - up;
        // Lit from the side the sun is on (or from below at dawn and dusk).
        let near = if sun.3 > 0.01 { 1.0 - clamp01((x - sun.0).abs() / 900.0) } else { 0.3 };
        let body = s.cloud.mix(s.hor, 0.35 + 0.3 * near).mix(c(0x2a2e48), oc * 0.6);
        let a = (0.5 + 0.35 * (i % 3) as f32 / 2.0) * (1.0 - oc * 0.3);
        ellipse(x, y + th * 0.5, half, th * 1.3, s.mid.dark(0.1).mix(body, 0.5).a(a * 0.5));
        ellipse(x, y, half * 0.94, th, body.a(a));
        ellipse(x - half * 0.15, y + th * 0.45, half * 0.6, th * 0.35, lit.a(a * 0.6 * (0.4 + near)));
        ellipse(x + half * 0.3, y - th * 0.2, half * 0.35, th * 0.45, body.bright(0.25).a(a * 0.7));
    }
}

fn island(hy: f32, s: &Sky, t: f32, night: f32) {
    let sil = s.ground.mix(s.hor, 0.12);
    let rim = s.hor.bright(0.3);
    // The rock.
    poly(&[(330.0, hy - 8.0), (226.0, hy + 2.0), (250.0, hy - 12.0), (284.0, hy - 25.0), (322.0, hy - 32.0), (362.0, hy - 28.0), (398.0, hy - 15.0), (436.0, hy + 2.0)], sil.a(1.0));
    line(258.0, hy - 13.0, 320.0, hy - 31.0, 1.5, rim.a(0.5));
    // The tower, its stripes, the lamp room and the cap.
    let wall = c(0xf4efe8).mix(s.hor, 0.3).mix(sil, 0.35 * (1.0 - s.hor.lum()));
    quad([(317.0, hy - 28.0), (343.0, hy - 28.0), (338.0, hy - 118.0), (322.0, hy - 118.0)], wall.a(1.0));
    for (y0, y1) in [(46.0, 60.0), (78.0, 92.0)] {
        let k0 = (y0 - 28.0) / 90.0;
        let k1 = (y1 - 28.0) / 90.0;
        quad([(317.0 + 5.0 * k0, hy - y0), (343.0 - 5.0 * k0, hy - y0), (343.0 - 5.0 * k1, hy - y1), (317.0 + 5.0 * k1, hy - y1)], c(0xe0607e).mix(sil, 0.3).a(1.0));
    }
    rect(316.0, hy - 120.0, 28.0, 4.0, sil.a(1.0));
    rect(320.0, hy - 134.0, 20.0, 14.0, c(0xfff1b8).mix(sil, 0.5 * (1.0 - night)).a(1.0));
    quad([(315.0, hy - 134.0), (345.0, hy - 134.0), (330.0, hy - 150.0), (330.0, hy - 150.0)], sil.a(1.0));
    // At night the lamp turns and its beam sweeps over the sea.
    if night > 0.02 {
        additive(true);
        let (lx, ly) = (330.0, hy - 127.0);
        glow(lx, ly, 60.0, c(0xfff0b0).a(0.5 * night));
        let a = t * 1.1;
        let reach = cos(a) * 760.0;
        let bright = (0.25 + 0.35 * (1.0 - sin(a).abs())) * night * quiet();
        let spread = 34.0 + 24.0 * sin(a).abs();
        quad_grad(
            [(lx, ly - 6.0), (lx + reach, ly - spread), (lx + reach, ly + spread), (lx, ly + 6.0)],
            [c(0xfff3c4).a(bright), c(0xfff3c4).a(0.0), c(0xfff3c4).a(0.0), c(0xfff3c4).a(bright)],
        );
        additive(false);
    }
}

fn cliff(hy: f32, s: &Sky, t: f32, night: f32, vines: f32) {
    let sil = s.ground;
    let rim = s.hor.bright(0.25);
    // The headland, from the sea up to a grassy top.
    let top = [(1470.0, hy + 10.0), (1520.0, hy - 22.0), (1590.0, hy - 52.0), (1670.0, hy - 68.0), (1770.0, hy - 76.0), (1870.0, hy - 82.0), (1940.0, hy - 86.0)];
    let mut pts = [(0.0f32, 0.0f32); 11];
    pts[0] = (1760.0, hy + 60.0);
    pts[1..8].copy_from_slice(&top);
    pts[8] = (1940.0, hy + 220.0);
    pts[9] = (1720.0, hy + 160.0);
    pts[10] = (1470.0, hy + 10.0);
    poly(&pts, sil.a(1.0));
    // Lit edge and grass.
    for k in 0..6 {
        let (a, b) = (top[k], top[k + 1]);
        line(a.0, a.1, b.0, b.1, 3.0, rim.mix(c(0x9fe0a8), 0.35).a(0.55));
    }
    // A strip of foam where it meets the water.
    let foam = 0.5 + 0.5 * sin(t * 1.4);
    line(1480.0, hy + 12.0, 1720.0, hy + 162.0, 3.0, c(0xffffff).a(0.18 + 0.12 * foam));

    // The cottage: walls, roof, chimney, a round window and a door.
    let (bx, by) = (1702.0, hy - 74.0);
    let wall = c(0xf6eadf).mix(s.hor, 0.25).mix(sil, 0.55 * (1.0 - s.hor.lum()));
    rect(bx, by - 58.0, 84.0, 58.0, wall.a(1.0));
    rect(bx + 58.0, by - 98.0, 12.0, 26.0, c(0xb2566e).mix(sil, 0.4).a(1.0));
    quad([(bx - 12.0, by - 56.0), (bx + 96.0, by - 56.0), (bx + 62.0, by - 96.0), (bx + 22.0, by - 96.0)], c(0xe2687e).mix(sil, 0.35).a(1.0));
    let lamp = c(0xffd98a);
    let win = sstep(0.2, 0.6, night).max(window(t, ROOM - 0.2, bar(98.0), 0.2, 3.0));
    circle(bx + 26.0, by - 32.0, 11.0, s.mid.dark(0.3).mix(lamp, win).a(1.0));
    line(bx + 15.0, by - 32.0, bx + 37.0, by - 32.0, 2.0, wall.dark(0.3).a(1.0));
    line(bx + 26.0, by - 43.0, bx + 26.0, by - 21.0, 2.0, wall.dark(0.3).a(1.0));
    rect(bx + 54.0, by - 30.0, 16.0, 30.0, c(0x8a5a6a).mix(sil, 0.4).a(1.0));
    if win > 0.02 {
        additive(true);
        glow(bx + 26.0, by - 32.0, 90.0, lamp.a(0.4 * win));
        additive(false);
    }
    // Smoke from the chimney, a few slow puffs.
    for i in 0..4 {
        let k = fract(t * 0.12 + i as f32 / 4.0);
        let x = bx + 64.0 + 30.0 * k + 8.0 * sin(t + i as f32);
        let y = by - 100.0 - 90.0 * k;
        circle(x, y, 6.0 + 12.0 * k, s.cloud.mix(s.hor, 0.4).a(0.35 * (1.0 - k)));
    }
    // A round tree.
    rect(1858.0, hy - 120.0, 7.0, 40.0, sil.dark(0.2).a(1.0));
    ellipse(1861.0, hy - 142.0, 30.0, 34.0, sil.mix(c(0x3f6f6a), 0.35).a(1.0));
    ellipse(1852.0, hy - 152.0, 16.0, 16.0, rim.mix(c(0x9fe0a8), 0.4).a(0.35));

    // The bridge's vines climb the cottage and bloom.
    if vines > 0.01 {
        vine([(bx - 4.0, by), (bx - 30.0, by - 40.0), (bx + 10.0, by - 70.0), (bx + 40.0, by - 92.0)], vines, 7.0, 1);
        vine([(bx + 90.0, by), (bx + 110.0, by - 30.0), (bx + 80.0, by - 60.0), (bx + 70.0, by - 90.0)], vines, 7.0, 2);
    }
}

/// A vine along a cubic curve, grown to `g` (0..1), with leaves and a few flowers.
pub fn vine(p: [(f32, f32); 4], g: f32, leaf_s: f32, seed: u32) {
    let n = 28;
    let stem = c(0x5fb07a);
    let mut prev = p[0];
    for i in 1..=n {
        let k = i as f32 / n as f32;
        if k > g {
            break;
        }
        let q = bez3(p[0], p[1], p[2], p[3], k);
        line(prev.0, prev.1, q.0, q.1, 3.0 - 1.5 * k, stem.a(0.95));
        if i % 3 == 0 {
            let a = (q.1 - prev.1).atan2_approx(q.0 - prev.0) + if i % 6 == 0 { 1.1 } else { -1.1 };
            let grow = clamp01((g - k) * 8.0);
            leaf(q.0, q.1, leaf_s * grow, a, c(0x7fd49a).a(0.95));
        }
        if i % 7 == 3 && g - k > 0.08 {
            let bloom = clamp01((g - k - 0.08) * 6.0);
            flower(q.0, q.1, 5.0 * bloom, seed as f32 + k * 5.0, c(0xffb3d1).a(0.95), c(0xfff1a8).a(1.0));
        }
        prev = q;
    }
}

trait Atan {
    fn atan2_approx(self, x: f32) -> f32;
}
impl Atan for f32 {
    /// atan2 without libm (good to a few hundredths of a radian).
    fn atan2_approx(self, x: f32) -> f32 {
        let y = self;
        if x == 0.0 && y == 0.0 {
            return 0.0;
        }
        let (ax, ay) = (x.abs(), y.abs());
        let a = ax.min(ay) / ax.max(ay);
        let s = a * a;
        let mut r = ((-0.046_496_475 * s + 0.159_314_22) * s - 0.327_622_76) * s * a + a;
        if ay > ax {
            r = PI / 2.0 - r;
        }
        if x < 0.0 {
            r = PI - r;
        }
        if y < 0.0 {
            -r
        } else {
            r
        }
    }
}
pub fn atan2(y: f32, x: f32) -> f32 {
    y.atan2_approx(x)
}

fn balloon(t: f32, hy: f32) {
    let a = window(t, 41.0, 64.0, 2.0, 2.0) + window(t, 154.0, 174.0, 2.0, 2.0);
    if a < 0.01 {
        return;
    }
    let k = if t < 100.0 { prog(t, 40.0, 26.0) } else { prog(t, 153.0, 22.0) };
    let x = 190.0 + 26.0 * sin(t * 0.5) + 60.0 * k;
    let y = lerp(hy - 40.0, 150.0, ease_io(k)) + 6.0 * sin(t * 1.1);
    let sway = 0.06 * sin(t * 0.8);
    // Ropes and the basket.
    let (bx, by) = (x + sway * 40.0, y + 72.0);
    line(x - 20.0, y + 30.0, bx - 9.0, by, 1.5, c(0x6a4a5a).a(a));
    line(x + 20.0, y + 30.0, bx + 9.0, by, 1.5, c(0x6a4a5a).a(a));
    rect(bx - 10.0, by, 20.0, 14.0, c(0xb07a5a).a(a));
    // The heart-shaped envelope with a stripe and a shine.
    heart_r(x, y - 6.0, 40.0, sway, c(0xff7fa8).a(a));
    heart_r(x, y - 10.0, 24.0, sway, c(0xffb3cc).a(a * 0.7));
    heart_r(x, y - 12.0, 10.0, sway, c(0xffffff).a(a * 0.6));
    circle(x - 20.0, y - 26.0, 6.0, c(0xffffff).a(0.7 * a));
}

fn boat(t: f32, hy: f32, s: &Sky) {
    let a = window(t, 40.5, 78.0, 2.0, 2.0) + window(t, 152.0, 199.0, 2.0, 2.0);
    if a < 0.01 {
        return;
    }
    let x = 520.0 + 1.6 * (t % 120.0) * 0.3;
    let rock = 0.05 * sin(t * 1.7) + if drums(t) { 0.04 * kick() } else { 0.0 };
    let y = hy + 10.0;
    let p = |dx: f32, dy: f32| {
        let (rx, ry) = rot(dx, dy, rock);
        (x + rx, y + ry)
    };
    let sil = s.ground.mix(c(0x5a4a6a), 0.3);
    quad([p(-26.0, -6.0), p(26.0, -6.0), p(18.0, 4.0), p(-18.0, 4.0)], sil.a(a));
    quad([p(-1.0, -8.0), p(1.0, -8.0), p(1.0, -52.0), p(-1.0, -52.0)], sil.a(a));
    quad([p(2.0, -50.0), p(24.0, -12.0), p(2.0, -12.0), p(2.0, -12.0)], c(0xfff6ee).mix(s.hor, 0.3).a(a));
    quad([p(-2.0, -44.0), p(-2.0, -12.0), p(-18.0, -12.0), p(-18.0, -12.0)], c(0xffc1d9).mix(s.hor, 0.3).a(a));
    line(x - 34.0, y + 6.0, x + 34.0, y + 6.0, 1.5, c(0xffffff).a(0.25 * a));
}

fn birds(t: f32) {
    for &(t0, y0, dir) in [(23.6f32, 250.0f32, -1.0f32), (44.0, 210.0, 1.0), (155.0, 230.0, -1.0)].iter() {
        let k = (t - t0) / 9.0;
        if !(0.0..1.0).contains(&k) {
            continue;
        }
        let lead_x = if dir < 0.0 { lerp(2000.0, -300.0, k) } else { lerp(-300.0, 2000.0, k) };
        let lead_y = y0 - 60.0 * k + 12.0 * sin(t * 0.7);
        for (i, &(dx, dy, sz)) in FLOCK.iter().enumerate() {
            let x = lead_x - dir * dx;
            let y = lead_y + dy;
            let flap = sin(t * 9.0 + i as f32 * 1.3);
            let s = 11.0 * sz;
            let col = c(0x2a2a48).a(0.75);
            line(x, y, x - s, y - s * 0.55 * flap, 2.0, col);
            line(x, y, x + s, y - s * 0.55 * flap, 2.0, col);
        }
    }
}

fn storm(w: f32, h: f32, hy: f32, t: f32, oc: f32) {
    if oc < 0.01 {
        return;
    }
    // Heavy cloud rolls over from both sides.
    let cl = c(0x2b3046);
    let roll = ease_io(oc);
    for (i, &(x, y, rx, ry)) in [(-200.0f32, 60.0f32, 700.0f32, 170.0f32), (2100.0, 90.0, 760.0, 190.0), (600.0, 20.0, 520.0, 120.0), (1400.0, 30.0, 560.0, 130.0), (960.0, 160.0, 900.0, 110.0)].iter().enumerate() {
        let from = if x < 960.0 { -900.0 } else { 900.0 };
        let xx = x + from * (1.0 - roll) + 20.0 * sin(t * 0.3 + i as f32);
        ellipse(xx, y + 14.0, rx, ry, cl.dark(0.3).a(0.8 * oc));
        ellipse(xx, y, rx * 0.97, ry * 0.9, cl.a(0.9 * oc));
        ellipse(xx - rx * 0.2, y + ry * 0.45, rx * 0.6, ry * 0.25, c(0x4a5068).a(0.5 * oc));
    }
    // Rain from "cry".
    let rain = oc * sstep(CRY - 0.6, CRY + 0.4, t) * quiet();
    if rain > 0.01 {
        for i in 0..90u32 {
            let sp = 900.0 + 400.0 * hash(i, 1);
            let x = fract(hash(i, 2) + t * 0.05) * (w + 200.0) - 100.0;
            let y = fract(hash(i, 3) + t * sp / h) * (h + 100.0) - 50.0;
            line(x, y, x - 8.0, y + 26.0, 1.5, c(0xb8c4e8).a(0.35 * rain));
        }
        // Rings where it lands on the sea.
        for i in 0..16u32 {
            let k = fract(t * 0.8 + hash(i, 4));
            let x = hash(i, 5) * w;
            let y = hy + 20.0 + (h - hy - 30.0) * hash(i, 6);
            ring(x, y, 3.0 + 18.0 * k, 1.5, c(0xb8c4e8).a(0.3 * rain * (1.0 - k)));
        }
    }
}

fn sigil(t: f32, hy: f32) {
    let a = window(t, bar(57.0), bar(81.0), 0.3, 2.0) * quiet();
    if a < 0.01 {
        return;
    }
    let k = if drums(t) { kick() } else { 0.0 };
    let r = 300.0 * (1.0 + 0.03 * k);
    additive(true);
    ring(960.0, hy - 40.0, r, 2.5, c(0xffb3e0).a((0.16 + 0.12 * k) * a));
    ring(960.0, hy - 40.0, r * 0.82, 1.5, c(0xffb3e0).a((0.1 + 0.1 * k) * a));
    star_line(960.0, hy - 40.0, r * 0.8, t * 0.12, 2.0, c(0xffd1f0).a((0.14 + 0.12 * k) * a));
    additive(false);
}

fn starfall(t: f32) {
    if !(bar(72.5)..bar(82.0)).contains(&t) {
        return;
    }
    additive(true);
    let cols = [0xff9ad0u32, 0x9fe8ff, 0xffe08a];
    for (k, &(nt, p)) in MOTIF.iter().enumerate() {
        if nt < bar(73.0) - 0.1 {
            continue;
        }
        let d = (t - nt) / 0.9;
        if !(0.0..1.0).contains(&d) {
            continue;
        }
        let (sx, sy) = FALL[k % FALL.len()];
        let len = 300.0 + (p - 60.0).max(0.0) * 6.0;
        let (hx, hy) = (sx - len * ease_out(d), sy + len * 0.55 * ease_out(d));
        let col = c(cols[k % 3]);
        for j in 0..8 {
            let f = j as f32 / 8.0;
            let (x0, y0) = (hx + f * 140.0, hy - f * 77.0);
            let (x1, y1) = (hx + (f + 0.125) * 140.0, hy - (f + 0.125) * 77.0);
            line(x0, y0, x1, y1, 3.0 * (1.0 - f), col.a((1.0 - f) * (1.0 - d) * 0.8));
        }
        sparkle(hx, hy, 12.0 * (1.0 - d * 0.5), c(0xffffff).a(1.0 - d));
        glow(hx, hy, 40.0, col.a(0.5 * (1.0 - d)));
    }
    additive(false);
}

fn rainbow(t: f32, hy: f32) {
    let a = window(t, 159.0, 174.0, 2.5, 2.0) * 0.22;
    if a < 0.005 {
        return;
    }
    let cols = [0xff8fa8u32, 0xffc08a, 0xfff08a, 0x9fe8a8, 0x8fd0ff, 0xb9a0ff];
    let (cx, cy) = (980.0, hy + 380.0);
    let grow = ease_io(prog(t, 159.0, 3.0));
    let n = 36;
    for (b, &cl) in cols.iter().enumerate() {
        let r0 = 820.0 - b as f32 * 22.0;
        let r1 = r0 - 22.0;
        for i in 0..n {
            let a0 = PI + PI * i as f32 / n as f32;
            let a1 = PI + PI * (i + 1) as f32 / n as f32;
            if (i as f32 / n as f32) > grow {
                break;
            }
            quad([(cx + cos(a0) * r0, cy + sin(a0) * r0), (cx + cos(a1) * r0, cy + sin(a1) * r0), (cx + cos(a1) * r1, cy + sin(a1) * r1), (cx + cos(a0) * r1, cy + sin(a0) * r1)], c(cl).a(a));
        }
    }
}

fn lanterns(t: f32, h: f32) {
    let on = window(t, bar(114.0), 203.5, 0.5, 1.0);
    if on < 0.01 {
        return;
    }
    for &(x, delay, sp) in LANTERNS.iter() {
        let t0 = bar(114.0) + delay * BAR * 0.5;
        let k = (t - t0) / (14.0 / sp);
        if k < 0.0 {
            continue;
        }
        let k = k.min(1.4);
        let y = h + 30.0 - k * 780.0;
        let xx = x + 18.0 * sin(t * 0.7 + x);
        let s = 13.0 * (1.0 - 0.35 * k.min(1.0));
        let flick = 0.85 + 0.15 * sin(t * 13.0 + x);
        let a = on * (1.0 - sstep(1.0, 1.4, k));
        additive(true);
        glow(xx, y, s * 5.0, c(0xffb060).a(0.35 * a * flick));
        additive(false);
        quad([(xx - s * 0.8, y - s), (xx + s * 0.8, y - s), (xx + s * 0.62, y + s), (xx - s * 0.62, y + s)], c(0xffc27a).a(a));
        quad([(xx - s * 0.5, y - s), (xx + s * 0.5, y - s), (xx + s * 0.4, y + s), (xx - s * 0.4, y + s)], c(0xfff0c0).a(a * flick));
    }
}

fn fireflies(t: f32, hy: f32) {
    let a = window(t, bar(81.0) + 1.0, bar(98.0), 2.0, 2.0) * quiet();
    if a < 0.01 {
        return;
    }
    additive(true);
    for i in 0..22u32 {
        let (ox, oy) = if i % 3 == 0 { (330.0, hy - 60.0) } else { (1740.0, hy - 110.0) };
        let x = ox + 170.0 * sin(t * (0.2 + 0.2 * hash(i, 1)) + i as f32 * 2.3);
        let y = oy + 70.0 * sin(t * (0.3 + 0.2 * hash(i, 2)) + i as f32);
        let blink = sstep(0.3, 1.0, sin(t * (1.2 + hash(i, 3)) + i as f32 * 1.7));
        glow(x, y, 16.0, c(0xd8ff9a).a(0.5 * blink * a));
        circle(x, y, 2.0, c(0xf4ffd0).a(blink * a));
    }
    additive(false);
}

/// Vines framing the view from the screen's corners in the bridge (they stay, blooming, after).
fn corner_vines(w: f32, h: f32, g: f32) {
    if g < 0.01 {
        return;
    }
    vine([(-10.0, h - 40.0), (120.0, h - 260.0), (40.0, h - 420.0), (180.0, h - 560.0)], g, 13.0, 3);
    vine([(w + 10.0, h - 60.0), (w - 140.0, h - 240.0), (w - 40.0, h - 400.0), (w - 200.0, h - 520.0)], g, 13.0, 4);
    vine([(-10.0, 60.0), (140.0, 90.0), (220.0, 40.0), (330.0, 120.0)], g * 0.9, 10.0, 5);
    vine([(w + 10.0, 40.0), (w - 150.0, 110.0), (w - 230.0, 50.0), (w - 360.0, 130.0)], g * 0.9, 10.0, 6);
}

// ------------------------------------------------------------------ the layer

pub fn draw_back() {
    let (w, h) = (width(), height());
    let t = time() as f32;
    let hy = horizon();
    let s = sky_at(t);
    let sn = sun(t, hy);
    let oc = overcast(t);
    let night = clamp01(s.stars * 1.2) * (1.0 - sn.3 * 0.8);

    additive(false);
    sky_grad(w, hy, &s);
    stars(w, hy, &s, t);
    let mo = moon(&s, t);
    sun_disc(sn, &s, hy);
    sigil(t, hy);
    rainbow(t, hy);
    streaks(&s, hy, t, sn, oc);
    starfall(t);
    birds(t);
    balloon(t, hy);
    sea(w, h, hy, &s, t, sn, mo);
    island(hy, &s, t, night);
    boat(t, hy, &s);
    let vines = ease_io(prog(t, VINES - 0.4, 3.0)) * (1.0 - sstep(bar(130.0), bar(131.5), t));
    cliff(hy, &s, t, night, vines);
    fireflies(t, hy);
    storm(w, h, hy, t, oc);
    lanterns(t, h);
    corner_vines(w, h, vines);
}
