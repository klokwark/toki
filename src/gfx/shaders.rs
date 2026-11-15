//! GLSL sources (GLSL ES 1.00 style, as macroquad expects).

pub const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying lowp vec4 color;
varying highp vec2 uv;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    color = color0 / 255.0;
    uv = texcoord;
}
"#;

const HEADER: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying lowp vec4 color;
varying highp vec2 uv;
uniform sampler2D Texture;
"#;

pub fn frag(body: &str) -> String {
    format!("{HEADER}{body}")
}

/// Plain textured draw (used with additive blending for glows).
pub const ADD: &str = r#"
void main() {
    gl_FragColor = texture2D(Texture, uv) * color;
}
"#;

/// Bright-pass for bloom.
pub const BRIGHT: &str = r#"
uniform float threshold;
void main() {
    vec3 c = texture2D(Texture, uv).rgb;
    float l = max(c.r, max(c.g, c.b));
    float k = smoothstep(threshold, threshold + 0.4, l);
    gl_FragColor = vec4(c * k, 1.0);
}
"#;

/// Separable 9-tap gaussian using linear sampling.
pub const BLUR: &str = r#"
uniform vec2 dir;
void main() {
    vec3 c = texture2D(Texture, uv).rgb * 0.2270270270;
    c += texture2D(Texture, uv + dir * 1.3846153846).rgb * 0.3162162162;
    c += texture2D(Texture, uv - dir * 1.3846153846).rgb * 0.3162162162;
    c += texture2D(Texture, uv + dir * 3.2307692308).rgb * 0.0702702703;
    c += texture2D(Texture, uv - dir * 3.2307692308).rgb * 0.0702702703;
    gl_FragColor = vec4(c, 1.0);
}
"#;

/// Final composite: bloom, chromatic aberration, glitch, vignette, grain, flash.
pub const POST: &str = r#"
uniform sampler2D bloom1;
uniform sampler2D bloom2;
uniform float time;
uniform float chroma;
uniform float vignette;
uniform float grain;
uniform float bloom_amt;
uniform float glitch;
uniform float desat;
uniform vec4 flash;
uniform vec2 resolution;
uniform float fxaa;
// Shockwave ripples (uv x, uv y, radius in screen heights, strength), zoom blur
// (centre uv, strength) and the one-frame "impact frame" (0..1).
uniform vec4 ripple0;
uniform vec4 ripple1;
uniform vec3 zoomblur;
uniform float impact;
uniform vec4 tint;
// Glass sphere lens: (uv x, uv y, radius in screen heights, strength).
uniform vec4 lens;

float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }

// FXAA (Lottes, "PC console" variant): smooths polygon edges of the effects layer
// for the cost of a few texture reads instead of a multisampled target.
vec3 fxaa_sample(vec2 p, vec3 rgbM) {
    vec2 px = 1.0 / resolution;
    vec3 luma = vec3(0.299, 0.587, 0.114);
    float lNW = dot(texture2D(Texture, p + vec2(-1.0, -1.0) * px).rgb, luma);
    float lNE = dot(texture2D(Texture, p + vec2(1.0, -1.0) * px).rgb, luma);
    float lSW = dot(texture2D(Texture, p + vec2(-1.0, 1.0) * px).rgb, luma);
    float lSE = dot(texture2D(Texture, p + vec2(1.0, 1.0) * px).rgb, luma);
    float lM = dot(rgbM, luma);
    float lMin = min(lM, min(min(lNW, lNE), min(lSW, lSE)));
    float lMax = max(lM, max(max(lNW, lNE), max(lSW, lSE)));
    if (lMax - lMin < max(0.04, lMax * 0.12)) {
        return rgbM;
    }
    vec2 dir = vec2(-((lNW + lNE) - (lSW + lSE)), (lNW + lSW) - (lNE + lSE));
    float red = max((lNW + lNE + lSW + lSE) * 0.03125, 1.0 / 128.0);
    float rcp = 1.0 / (min(abs(dir.x), abs(dir.y)) + red);
    dir = clamp(dir * rcp, vec2(-8.0), vec2(8.0)) * px;
    vec3 a = 0.5 * (texture2D(Texture, p + dir * (1.0 / 3.0 - 0.5)).rgb + texture2D(Texture, p + dir * (2.0 / 3.0 - 0.5)).rgb);
    vec3 b = a * 0.5 + 0.25 * (texture2D(Texture, p - dir * 0.5).rgb + texture2D(Texture, p + dir * 0.5).rgb);
    float lb = dot(b, luma);
    return (lb < lMin || lb > lMax) ? a : b;
}

vec2 ripple(vec2 p, vec4 r) {
    if (r.w <= 0.0) {
        return p;
    }
    float aspect = resolution.x / resolution.y;
    vec2 d = p - r.xy;
    d.x *= aspect;
    float dist = length(d);
    float k = (dist - r.z) / 0.045;
    float amt = r.w * k * exp(-k * k);
    vec2 dir = d / max(dist, 0.0001);
    dir.x /= aspect;
    return p - dir * amt * 0.035;
}

vec2 lensing(vec2 p) {
    if (lens.w <= 0.0) {
        return p;
    }
    float aspect = resolution.x / resolution.y;
    vec2 d = p - lens.xy;
    d.x *= aspect;
    float r = length(d) / lens.z;
    if (r >= 1.0) {
        return p;
    }
    // Magnify toward the centre like a glass ball, squeeze at the rim.
    float k = lens.w * (1.0 - r * r);
    vec2 q = d * (1.0 - k);
    q.x /= aspect;
    return lens.xy + q;
}

void main() {
    vec2 st = ripple(ripple(lensing(uv), ripple0), ripple1);
    if (glitch > 0.001) {
        float frame = floor(time * 24.0);
        float band = floor(st.y * 18.0);
        float h = hash(vec2(band, frame));
        float on = step(1.0 - glitch * 0.9, h);
        st.x += (hash(vec2(band + 3.0, frame)) - 0.5) * 0.12 * glitch * on;
        st.y += (hash(vec2(frame, band)) - 0.5) * 0.01 * glitch * on;
    }
    vec2 c = st - 0.5;
    float r2 = dot(c, c);
    vec2 off = c * (chroma * (0.003 + r2 * 0.03) + glitch * 0.012);
    vec3 m = texture2D(Texture, st).rgb;
    vec3 col;
    if (zoomblur.z > 0.001) {
        // Radial rush toward/away from a point (comet strikes, drops).
        vec3 acc = m;
        vec2 dz = (zoomblur.xy - st) * zoomblur.z;
        float j = hash(st * resolution + fract(time)) - 0.5; // dither: no visible tap bands
        for (int i = 1; i < 10; i++) {
            acc += texture2D(Texture, st + dz * ((float(i) + j) / 9.0)).rgb;
        }
        col = acc / 10.0;
    } else {
        col = fxaa > 0.5 ? fxaa_sample(st, m) : m;
    }
    // Chromatic aberration as a fringe on top of the (anti-aliased) image.
    col.r += texture2D(Texture, st + off).r - m.r;
    col.b += texture2D(Texture, st - off).b - m.b;
    vec3 b = texture2D(bloom1, st).rgb * 1.0 + texture2D(bloom2, st).rgb * 0.85;
    col += b * bloom_amt;

    float l = dot(col, vec3(0.299, 0.587, 0.114));
    col = mix(col, vec3(l) * vec3(1.05, 0.6, 0.65), desat);

    col = mix(col, flash.rgb, flash.a);
    col = mix(col, col * tint.rgb * 1.4, tint.a);
    if (impact > 0.001) {
        // Manga-style impact frame: stark inverted silhouette.
        float li = dot(col, vec3(0.299, 0.587, 0.114));
        vec3 frame = vec3(1.0 - smoothstep(0.08, 0.35, li));
        col = mix(col, frame, impact);
    }
    col *= 1.0 - vignette * smoothstep(0.1, 0.75, r2 * 1.7);
    col += (hash(st * resolution + fract(time * 7.13)) - 0.5) * grain;

    // Over-bright channels bleed into white for a hot neon core.
    float over = max(max(col.r, col.g), col.b) - 1.0;
    col += max(over, 0.0) * 0.12;
    gl_FragColor = vec4(col, 1.0);
}
"#;

/// Eclipse darkness: near-black everywhere except around up to two lights
/// (positions/radii in render-target pixels, w = intensity).
pub const DARK: &str = r#"
uniform vec4 l0;
uniform vec4 l1;
uniform float amount;
void main() {
    vec2 p = gl_FragCoord.xy;
    float lit = 0.0;
    if (l0.z > 0.0) { float d = length(p - l0.xy) / l0.z; lit += l0.w * exp(-d * d * 2.4); }
    if (l1.z > 0.0) { float d = length(p - l1.xy) / l1.z; lit += l1.w * exp(-d * d * 2.4); }
    lit = clamp(lit, 0.0, 1.0);
    gl_FragColor = vec4(0.0, 0.0, 0.012, amount * (1.0 - lit));
}
"#;

/// Vertical two-colour gradient (optionally rainbow along x) for text.
/// Coordinates are in render-target pixels (gl_FragCoord).
pub const TEXT_GRAD: &str = r#"
uniform vec4 c_top;
uniform vec4 c_bot;
uniform vec2 yrange;
uniform vec2 xrange;
uniform float rainbow;
vec3 hue(float h) {
    vec3 k = vec3(1.0, 2.0 / 3.0, 1.0 / 3.0);
    vec3 p = abs(fract(vec3(h) + k) * 6.0 - 3.0);
    return clamp(p - 1.0, 0.0, 1.0);
}
void main() {
    float t = clamp((gl_FragCoord.y - yrange.x) / (yrange.y - yrange.x), 0.0, 1.0);
    vec4 c = mix(c_top, c_bot, t);
    if (rainbow > 0.0) {
        float u = clamp((gl_FragCoord.x - xrange.x) / (xrange.y - xrange.x), 0.0, 1.0);
        vec3 r = mix(vec3(1.0), hue(u * 0.85 + rainbow), 0.55 + 0.25 * t);
        c.rgb = mix(c.rgb, r, 0.85);
    }
    gl_FragColor = vec4(c.rgb, c.a * texture2D(Texture, uv).a * color.a);
}
"#;
