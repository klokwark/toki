//! Example level script: a frame of light around the screen that pulses on the kicks, a
//! spectrum skyline along the bottom, embers rising on catches, the combo in the corner.
use toki_script::*;

static mut EMBERS: [(f32, f32, f32); 64] = [(0.0, 0.0, -1.0); 64];
static mut NEXT: usize = 0;

#[no_mangle]
pub extern "C" fn init() {
    log("example script running");
}

#[no_mangle]
pub extern "C" fn update() {
    let (w, h) = (width(), height());
    unsafe {
        let embers = &mut *core::ptr::addr_of_mut!(EMBERS);
        if hit() > 0.95 {
            let i = NEXT % embers.len();
            let x = w * (0.2 + 0.6 * ((time() * 7.31) as f32 % 1.0));
            embers[i] = (x, h * 0.92, 0.0);
            NEXT += 1;
        }
        for e in embers.iter_mut() {
            if e.2 >= 0.0 {
                e.2 += dt();
                e.1 -= dt() * 220.0;
                if e.2 > 1.6 {
                    e.2 = -1.0;
                }
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn draw_back() {
    let (w, h) = (width(), height());
    additive(true);
    // Spectrum skyline.
    let n = bands();
    let bw = w / n as f32;
    for i in 0..n {
        let v = band(i);
        let bh = h * 0.22 * v;
        rect(i as f32 * bw + 2.0, h - bh, bw - 4.0, bh, rgba(0xff3b2f, 0.18 + 0.3 * v));
    }
    additive(false);
}

#[no_mangle]
pub extern "C" fn draw_front() {
    let (w, h) = (width(), height());
    let k = kick();
    let flash = if calm() { 0.3 } else { 1.0 };
    additive(true);
    // A frame of light, thicker on the kick.
    let t = 3.0 + 6.0 * k;
    let c = rgba(0xfde9e1, (0.08 + 0.35 * k) * flash);
    rect(0.0, 0.0, w, t, c);
    rect(0.0, h - t, w, t, c);
    rect(0.0, 0.0, t, h, c);
    rect(w - t, 0.0, t, h, c);
    // Corner brackets turning with the beat.
    let b = beat() as f32;
    for (cx, cy) in [(60.0, 60.0), (w - 60.0, 60.0), (60.0, h - 60.0), (w - 60.0, h - 60.0)] {
        let a = b * 0.5;
        let r = 28.0 + 8.0 * k;
        line(cx + cos(a) * r, cy + sin(a) * r, cx - cos(a) * r, cy - sin(a) * r, 2.0, rgba(0xff7a45, 0.6));
        glow(cx, cy, 40.0 + 30.0 * k, rgba(0xff3b2f, 0.25 * flash));
    }
    // Embers.
    unsafe {
        for e in (*core::ptr::addr_of!(EMBERS)).iter() {
            if e.2 >= 0.0 {
                let a = 1.0 - e.2 / 1.6;
                glow(e.0, e.1, 18.0, rgba(0xff7a45, 0.7 * a));
                circle(e.0, e.1, 3.0, rgba(0xfde9e1, a));
            }
        }
    }
    additive(false);
    if combo() >= 10 {
        let s = combo().to_string();
        text(&s, w - 40.0, h * 0.5, 40.0 + 8.0 * k, rgba(0xfde9e1, 0.5), Align::Right, 6);
    }
}
