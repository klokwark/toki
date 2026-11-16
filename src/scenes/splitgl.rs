//! GPU side of the SplitScreen world: static vertex buffers and shaders (no per-frame
//! geometry upload). A Milky Way sky (Poly Haven, CC0) on a sphere, a glossy floor that
//! mirrors it, lit + textured models (Poly Haven, CC0) and the glass wings — ~40k triangles
//! of feathers animated in the vertex shader (fold, flap, flutter).
//!
//! Drawn straight with miniquad into a pane's render target between macroquad batches
//! (`get_internal_gl().flush()` keeps the order).

use macroquad::miniquad::{
    BlendFactor, BlendState, BlendValue, BufferLayout, BufferSource, BufferType, BufferUsage, Bindings, Comparison, CullFace, Equation, FilterMode as MqFilter, MipmapFilterMode, PassAction, Pipeline, PipelineParams,
    RenderingBackend, ShaderMeta, ShaderSource, TextureFormat, TextureId, TextureKind, TextureParams, TextureWrap, UniformBlockLayout, UniformDesc, UniformType, UniformsSource, VertexAttribute, VertexFormat,
};
use macroquad::prelude::*;
use std::f32::consts::PI;

// ---------------------------------------------------------------- assets

pub const SKY_JPG: &[u8] = include_bytes!("../../assets/splitscreen/sky.jpg");

pub struct ModelSrc {
    pub mesh: &'static [u8],
    pub tex: &'static [u8],
}

macro_rules! model_src {
    ($name:literal) => {
        ModelSrc { mesh: include_bytes!(concat!("../../assets/splitscreen/", $name, ".mesh")), tex: include_bytes!(concat!("../../assets/splitscreen/", $name, ".jpg")) }
    };
}

/// Model ids (index into Gpu::models).
pub const GAMEPAD: usize = 0;
pub const TV1: usize = 1;
pub const TV2: usize = 2;
pub const SOFA: usize = 3;
pub const ROCK_A: usize = 4;
pub const ROCK_B: usize = 5;

fn model_sources() -> [ModelSrc; 6] {
    [model_src!("gamepad"), model_src!("television_01"), model_src!("television_02"), model_src!("sofa_02"), model_src!("moon_rock_03"), model_src!("moon_rock_05")]
}

// ---------------------------------------------------------------- shaders

const LIT_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec3 in_nrm;
attribute vec2 in_uv;
uniform mat4 mvp;
uniform mat4 model;
varying vec3 v_n;
varying vec2 v_uv;
varying vec3 v_w;
void main() {
    vec4 w = model * vec4(in_pos, 1.0);
    v_w = w.xyz;
    v_n = (model * vec4(in_nrm, 0.0)).xyz;
    v_uv = in_uv;
    gl_Position = mvp * vec4(in_pos, 1.0);
}
"#;

const LIT_FS: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec3 v_n;
varying vec2 v_uv;
varying vec3 v_w;
uniform sampler2D tex;
uniform vec4 key;
uniform vec4 rim;
uniform vec4 tint;
uniform vec4 fog;
uniform vec4 eye;
uniform vec4 extra;
void main() {
    vec3 n = normalize(v_n);
    vec3 V = normalize(eye.xyz - v_w);
    if (dot(n, V) < 0.0) n = -n;
    vec3 base = texture2D(tex, v_uv).rgb * tint.rgb;
    vec3 L = normalize(key.xyz);
    float diff = max(dot(n, L), 0.0);
    float hemi = 0.5 + 0.5 * n.y;
    vec3 amb = mix(vec3(0.015, 0.02, 0.05), vec3(0.09, 0.13, 0.28), hemi);
    vec3 c = base * (amb + key.w * diff * vec3(0.72, 0.84, 1.0));
    vec3 H = normalize(L + V);
    c += pow(max(dot(n, H), 0.0), 48.0) * 0.45 * key.w * vec3(0.8, 0.9, 1.0) * extra.x;
    float r = pow(1.0 - max(dot(n, V), 0.0), 2.5);
    c += rim.rgb * r * rim.a;
    c += base * tint.a;
    float d = length(eye.xyz - v_w);
    float f = clamp(1.0 - exp(-fog.a * d), 0.0, 1.0);
    c = mix(c, fog.rgb, f);
    gl_FragColor = vec4(c, extra.w);
}
"#;

const SKY_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec3 in_nrm;
attribute vec2 in_uv;
uniform mat4 mvp;
varying vec3 v_dir;
void main() {
    v_dir = in_pos;
    gl_Position = mvp * vec4(in_pos, 1.0);
}
"#;

/// Equirect lookup shared by the sky and the floor's mirror.
const EQUIRECT: &str = r#"
vec3 sky_at(vec3 d, sampler2D sky, vec4 grade, vec4 params) {
    d = normalize(d);
    float u = atan(d.z, d.x) / 6.2831853 + 0.5 + params.x;
    float v = acos(clamp(d.y, -1.0, 1.0)) / 3.1415927;
    vec3 c = texture2D(sky, vec2(u, v)).rgb;
    float l = dot(c, vec3(0.299, 0.587, 0.114));
    c = mix(vec3(l), c, params.y);
    c = pow(c, vec3(params.z)) * grade.rgb * params.w;
    return c;
}
"#;

const SKY_FS_MAIN: &str = r#"
varying vec3 v_dir;
uniform sampler2D sky;
uniform vec4 grade;
uniform vec4 lift;
uniform vec4 params;
uniform vec4 moon;
uniform vec4 mid;
void main() {
    vec3 d = normalize(v_dir);
    float h = clamp(d.y, -1.0, 1.0);
    // Two skies. Vivid: stars and the Milky Way over a deep blue gradient, a horizon glow,
    // the moon and its halo. Photo (mid.a = 1): the real night sky, only a faint haze.
    vec3 stars = sky_at(d, sky, grade, params);
    vec3 grad = mix(mid.rgb, vec3(0.008, 0.016, 0.05), clamp(h * 1.6, 0.0, 1.0));
    vec3 vivid = grad + stars * 0.75;
    vivid += lift.rgb * lift.a * exp(-abs(h) * 7.0);
    float m = max(dot(d, normalize(moon.xyz)), 0.0);
    vivid += vec3(0.18, 0.55, 1.0) * pow(m, 24.0) * 0.18 * moon.w + vec3(0.85, 0.96, 1.0) * (pow(m, 400.0) * 0.5 + pow(m, 2400.0) * 1.4) * moon.w;
    vec3 photo = stars * 1.15 + vec3(0.03, 0.08, 0.22) * exp(-abs(h) * 5.0) + vec3(0.6, 0.85, 1.0) * pow(m, 2400.0) * 1.5;
    gl_FragColor = vec4(mix(vivid, photo, mid.a), 1.0);
}
"#;

const FLOOR_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec3 in_nrm;
attribute vec2 in_uv;
uniform mat4 mvp;
varying vec3 v_w;
void main() {
    v_w = in_pos;
    gl_Position = mvp * vec4(in_pos, 1.0);
}
"#;

const FLOOR_FS_MAIN: &str = r#"
varying vec3 v_w;
uniform sampler2D sky;
uniform vec4 grade;
uniform vec4 params;
uniform vec4 eye;
uniform vec4 p1;
uniform vec4 p2;
uniform vec4 anim;
uniform vec4 fog;
void main() {
    vec3 V = v_w - eye.xyz;
    float dist = length(V);
    vec3 R = reflect(V / dist, vec3(0.0, 1.0, 0.0));
    float cosv = clamp(-V.y / dist, 0.0, 1.0);
    float fres = 0.04 + 0.7 * pow(1.0 - cosv, 5.0);
    vec3 refl = sky_at(R, sky, grade, params);
    vec3 c = vec3(0.004, 0.008, 0.02) + refl * (0.1 + 0.6 * fres);
    // Faint grid: two players' colours either side of the seam, a light wave every beat.
    vec2 g = abs(fract(v_w.xz * 0.5) - 0.5) * 2.0;
    float w = 0.03 + dist * 0.0016;
    float line = (1.0 - smoothstep(0.0, w, g.x)) + (1.0 - smoothstep(0.0, w, g.y));
    vec3 side = mix(vec3(0.09, 0.28, 1.0), v_w.x < 0.0 ? p1.rgb : p2.rgb, 0.45);
    float wave = exp(-abs(v_w.z - anim.x) * 0.7) * anim.y;
    c += side * line * (0.2 + 0.7 * wave) * exp(-dist * 0.016) * anim.z;
    // A glow down the middle of the floor, where the seam would run.
    c += vec3(0.3, 0.8, 1.0) * exp(-abs(v_w.x) * 1.2) * 0.07 * exp(-dist * 0.01);
    float f = clamp(1.0 - exp(-fog.a * dist), 0.0, 1.0);
    c = mix(c, fog.rgb, f);
    gl_FragColor = vec4(c, anim.w);
}
"#;

const WING_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec3 in_nrm;
attribute vec2 in_uv;
attribute vec4 in_info;
uniform mat4 mvp;
uniform vec4 wing;
uniform vec4 anim;
varying vec2 v_ka;
varying vec3 v_n;
varying vec3 v_w;
varying vec2 v_sr;
vec3 place(vec3 p) {
    float cz = cos(wing.y);
    float sz = sin(wing.y);
    vec3 q = vec3(p.x * cz - p.y * sz, p.x * sz + p.y * cz, p.z);
    float cy = cos(wing.z);
    float sy = sin(wing.z);
    q = vec3(q.x * cy, q.y, q.z - q.x * sy);
    return vec3(wing.x * q.x, (q.y + 4.0) * wing.w, q.z);
}
void main() {
    float k = in_uv.x;
    float seed = in_info.x;
    float row = in_info.y;
    float len = in_info.z;
    vec3 p = in_pos;
    p.z += (sin(anim.x * 2.3 + seed * 9.0) * 0.06 + anim.y * 0.05) * (1.0 + row * 0.4) * k * k * len * 0.3;
    vec3 w = place(p);
    vec3 n = place(in_pos + in_nrm * 0.05) - place(in_pos);
    v_n = n;
    v_w = w;
    v_ka = in_uv;
    v_sr = vec2(seed, row);
    gl_Position = mvp * vec4(w, 1.0);
}
"#;

const WING_FS: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 v_ka;
varying vec3 v_n;
varying vec3 v_w;
varying vec2 v_sr;
uniform vec4 eye;
uniform vec4 light;
uniform vec4 pc;
uniform vec4 base;
uniform vec4 tip;
uniform vec4 look;
void main() {
    float k = v_ka.x;
    float a = v_ka.y;
    vec3 n = normalize(v_n);
    vec3 V = normalize(eye.xyz - v_w);
    if (dot(n, V) < 0.0) n = -n;
    vec3 L = normalize(light.xyz - v_w);
    float facing = abs(dot(n, V));
    float spec = pow(max(dot(n, normalize(V + L)), 0.0), 18.0);
    float rim = pow(1.0 - facing, 2.0);
    // Glass blade: deep base to icy tip, catching the light.
    vec3 tipc = mix(tip.rgb, vec3(1.0), spec * 0.8);
    vec3 c = mix(base.rgb, tipc, clamp(k * 0.9 + rim * 0.35, 0.0, 1.0));
    float row_k = 0.75 + 0.12 * v_sr.y;
    float al = (0.32 + 0.4 * k) * row_k;
    // A bright line along the outer edge, a softer one on the leading edge, the spine.
    float edge = 1.0 - smoothstep(0.0, 0.07, 1.0 - a);
    float lead = 1.0 - smoothstep(0.0, 0.05, a);
    float spine = (1.0 - smoothstep(0.0, 0.025, abs(a - 0.32))) * (1.0 - k);
    float e = (0.1 + 0.25 * rim + 0.7 * spec) * (0.8 + 0.6 * look.x);
    vec3 ec = mix(pc.rgb, vec3(0.86, 0.96, 1.0), 0.6 + 0.4 * spec);
    float tipfade = 1.0 - smoothstep(0.9, 1.0, k);
    c += ec * edge * e * 2.2 * tipfade + ec * lead * e * 0.7 + vec3(0.86, 0.96, 1.0) * spine * 0.35;
    al = clamp(al + edge * e * 1.2 * tipfade + lead * e * 0.3 + spine * 0.2, 0.0, 1.0);
    gl_FragColor = vec4(c * look.z, al * look.w);
}
"#;

// ---------------------------------------------------------------- uniforms

#[repr(C)]
struct LitU {
    mvp: Mat4,
    model: Mat4,
    key: Vec4,
    rim: Vec4,
    tint: Vec4,
    fog: Vec4,
    eye: Vec4,
    extra: Vec4,
}

#[repr(C)]
struct SkyU {
    mvp: Mat4,
    grade: Vec4,
    lift: Vec4,
    params: Vec4,
    moon: Vec4,
    mid: Vec4,
}

#[repr(C)]
struct FloorU {
    mvp: Mat4,
    grade: Vec4,
    params: Vec4,
    eye: Vec4,
    p1: Vec4,
    p2: Vec4,
    anim: Vec4,
    fog: Vec4,
}

#[repr(C)]
struct WingU {
    mvp: Mat4,
    wing: Vec4,
    anim: Vec4,
    eye: Vec4,
    light: Vec4,
    pc: Vec4,
    base: Vec4,
    tip: Vec4,
    /// Fragment stage: brightness (z) and alpha (w). Kept apart from `anim` (vertex stage).
    look: Vec4,
}

fn mix_c(a: Color, b: Color, t: f32) -> Color {
    Color::new(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1.0)
}

fn ud(names: &[(&str, UniformType)]) -> UniformBlockLayout {
    UniformBlockLayout { uniforms: names.iter().map(|(n, t)| UniformDesc::new(n, *t)).collect() }
}

// ---------------------------------------------------------------- meshes

struct Buf {
    vb: macroquad::miniquad::BufferId,
    ib: macroquad::miniquad::BufferId,
    n: i32,
}

pub struct Model {
    buf: Buf,
    tex: TextureId,
}

/// One instance of a model in the world.
pub struct Placed {
    pub model: usize,
    pub pos: Vec3,
    /// Euler angles (x, y, z) in radians.
    pub rot: Vec3,
    pub scale: f32,
    pub tint: Color,
    pub rim: Color,
    pub emissive: f32,
}

/// Everything a pane's camera needs to draw the GPU world.
pub struct Frame {
    pub view_proj: Mat4,
    pub eye: Vec3,
    pub time: f32,
    pub kick: f32,
    pub energy: f32,
    pub color_amt: f32,
    pub night: f32,
    pub beat_wave_z: f32,
    pub sky_yaw: f32,
    pub p1: Color,
    pub p2: Color,
    /// Wing pose: open (0..1), flap (radians).
    pub open: f32,
    pub flap: f32,
    pub wing_base: [Color; 2],
    pub wing_tip: Color,
    pub light: Vec3,
    /// 0 the vivid blue sky, 1 the photographic night sky.
    pub photo: f32,
    /// Catch flash (0..1): the wings flare.
    pub hit: f32,
}

pub struct Gpu {
    lit: Pipeline,
    lit_add: Pipeline,
    sky_pipe: Pipeline,
    floor_pipe: Pipeline,
    wing_pipe: Pipeline,
    models: Vec<Model>,
    sky_tex: TextureId,
    sphere: Buf,
    floor: Buf,
    wing: Buf,
    white: TextureId,
}

fn tex_from_jpg(ctx: &mut dyn RenderingBackend, bytes: &[u8], wrap: TextureWrap) -> TextureId {
    let img = image::load_from_memory(bytes).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 128, 255])));
    let (w, h) = img.dimensions();
    let t = ctx.new_texture_from_data_and_format(
        img.as_raw(),
        TextureParams {
            kind: TextureKind::Texture2D,
            format: TextureFormat::RGBA8,
            wrap,
            min_filter: MqFilter::Linear,
            mag_filter: MqFilter::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            width: w,
            height: h,
            allocate_mipmaps: true,
            sample_count: 1,
        },
    );
    ctx.texture_generate_mipmaps(t);
    t
}

fn upload(ctx: &mut dyn RenderingBackend, verts: &[f32], idx: &[u16]) -> Buf {
    let vb = ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(verts));
    let ib = ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(idx));
    Buf { vb, ib, n: idx.len() as i32 }
}

/// Parse a TMSH file (tools/convert_models.py) into interleaved floats + u16 indices.
fn parse_mesh(b: &[u8]) -> (Vec<f32>, Vec<u16>, Vec3) {
    let u32_at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let f32_at = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    if b.len() < 40 || &b[0..4] != b"TMSH" {
        return (Vec::new(), Vec::new(), Vec3::ZERO);
    }
    let nv = u32_at(8) as usize;
    let ni = u32_at(12) as usize;
    let lo = vec3(f32_at(16), f32_at(20), f32_at(24));
    let hi = vec3(f32_at(28), f32_at(32), f32_at(36));
    let mut v = Vec::with_capacity(nv * 8);
    for i in 0..nv * 8 {
        v.push(f32_at(40 + i * 4));
    }
    let io = 40 + nv * 32;
    let idx = (0..ni).map(|i| u32_at(io + i * 4) as u16).collect();
    (v, idx, (hi - lo) * 0.5)
}

fn sphere_mesh(rings: usize, segs: usize) -> (Vec<f32>, Vec<u16>) {
    let mut v = Vec::new();
    let mut idx = Vec::new();
    for r in 0..=rings {
        let ph = r as f32 / rings as f32 * PI;
        for s in 0..=segs {
            let th = s as f32 / segs as f32 * 2.0 * PI;
            let d = vec3(ph.sin() * th.cos(), ph.cos(), ph.sin() * th.sin());
            v.extend_from_slice(&[d.x, d.y, d.z, 0.0, 0.0, 0.0, 0.0, 0.0]);
        }
    }
    let w = (segs + 1) as u16;
    for r in 0..rings as u16 {
        for s in 0..segs as u16 {
            let a = r * w + s;
            idx.extend_from_slice(&[a, a + w, a + 1, a + 1, a + w, a + w + 1]);
        }
    }
    (v, idx)
}

/// Wing feather (wing space, before the pose): base, direction, length, width, row, seed.
pub struct FeatherDef {
    pub base: Vec3,
    pub dir: Vec3,
    pub len: f32,
    pub width: f32,
    pub row: f32,
    pub seed: f32,
}

/// One wing as a static mesh: 16 segments along each feather, 6 across, cupped.
/// Vertex: pos(3) nrm(3) uv(2: k along, a across) info(4: seed, row, len, 0).
fn wing_mesh(feathers: &[FeatherDef]) -> (Vec<f32>, Vec<u16>) {
    let (segs, across) = (16usize, 6usize);
    let mut v: Vec<f32> = Vec::new();
    let mut idx: Vec<u16> = Vec::new();
    for f in feathers {
        let side = vec3(-f.dir.y, f.dir.x, 0.0).normalize_or_zero();
        let start = (v.len() / 12) as u16;
        let pt = |k: f32, a: f32| -> Vec3 {
            let c = f.base + f.dir * (f.len * k) + vec3(0.0, 0.0, 0.25) * k * k * f.len * 0.3;
            let w = f.width * (PI * k.min(0.985)).sin().powf(0.6) * (1.0 - 0.35 * k);
            let off = 0.32 - a;
            // Cupped cross-section: edges curl back.
            c + side * (w * off) + vec3(0.0, 0.0, -0.15 * w * off * off)
        };
        for j in 0..=segs {
            let k = j as f32 / segs as f32;
            for c in 0..=across {
                let a = c as f32 / across as f32;
                let p = pt(k, a);
                let dk = pt((k + 0.01).min(1.0), a) - pt((k - 0.01).max(0.0), a);
                let da = pt(k, (a + 0.01).min(1.0)) - pt(k, (a - 0.01).max(0.0));
                let n = dk.cross(da).normalize_or_zero();
                v.extend_from_slice(&[p.x, p.y, p.z, n.x, n.y, n.z, k, a, f.seed, f.row, f.len, 0.0]);
            }
        }
        let w = (across + 1) as u16;
        for j in 0..segs as u16 {
            for c in 0..across as u16 {
                let a0 = start + j * w + c;
                idx.extend_from_slice(&[a0, a0 + w, a0 + 1, a0 + 1, a0 + w, a0 + w + 1]);
            }
        }
    }
    (v, idx)
}

impl Gpu {
    /// Err when a shader doesn't build on this GPU (the theme then draws without the 3D world).
    pub fn new(feathers: &[FeatherDef]) -> Result<Gpu, String> {
        let gl = unsafe { get_internal_gl() };
        let ctx = gl.quad_context;
        let alpha = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
        let add = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::One);
        let f3 = |n: &'static str| VertexAttribute::new(n, VertexFormat::Float3);
        let base_attrs = [f3("in_pos"), f3("in_nrm"), VertexAttribute::new("in_uv", VertexFormat::Float2)];
        let shader = |ctx: &mut dyn RenderingBackend, vs: &str, fs: &str, u: UniformBlockLayout, images: &[&str]| {
            ctx.new_shader(ShaderSource::Glsl { vertex: vs, fragment: fs }, ShaderMeta { uniforms: u, images: images.iter().map(|s| s.to_string()).collect() }).map_err(|e| format!("{e:?}"))
        };
        let (m4, v4) = (UniformType::Mat4, UniformType::Float4);
        let lit_sh = shader(ctx, LIT_VS, LIT_FS, ud(&[("mvp", m4), ("model", m4), ("key", v4), ("rim", v4), ("tint", v4), ("fog", v4), ("eye", v4), ("extra", v4)]), &["tex"])?;
        let lit = ctx.new_pipeline(&[BufferLayout::default()], &base_attrs, lit_sh, PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, cull_face: CullFace::Nothing, ..Default::default() });
        let lit_add = ctx.new_pipeline(&[BufferLayout::default()], &base_attrs, lit_sh, PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: false, color_blend: Some(alpha), cull_face: CullFace::Nothing, ..Default::default() });
        let head = "#version 100\n#ifdef GL_FRAGMENT_PRECISION_HIGH\nprecision highp float;\n#else\nprecision mediump float;\n#endif\n";
        let sky_fs = format!("{head}{EQUIRECT}{SKY_FS_MAIN}");
        let sky_sh = shader(ctx, SKY_VS, &sky_fs, ud(&[("mvp", m4), ("grade", v4), ("lift", v4), ("params", v4), ("moon", v4), ("mid", v4)]), &["sky"])?;
        let sky_pipe = ctx.new_pipeline(&[BufferLayout::default()], &base_attrs, sky_sh, PipelineParams { depth_test: Comparison::Always, depth_write: false, cull_face: CullFace::Nothing, ..Default::default() });
        let floor_fs = format!("{head}{EQUIRECT}{FLOOR_FS_MAIN}");
        let floor_sh = shader(ctx, FLOOR_VS, &floor_fs, ud(&[("mvp", m4), ("grade", v4), ("params", v4), ("eye", v4), ("p1", v4), ("p2", v4), ("anim", v4), ("fog", v4)]), &["sky"])?;
        let floor_pipe = ctx.new_pipeline(&[BufferLayout::default()], &base_attrs, floor_sh, PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, color_blend: Some(alpha), cull_face: CullFace::Nothing, ..Default::default() });
        let wing_sh = shader(ctx, WING_VS, WING_FS, ud(&[("mvp", m4), ("wing", v4), ("anim", v4), ("eye", v4), ("light", v4), ("pc", v4), ("base", v4), ("tip", v4), ("look", v4)]), &[])?;
        let wing_attrs = [f3("in_pos"), f3("in_nrm"), VertexAttribute::new("in_uv", VertexFormat::Float2), VertexAttribute::new("in_info", VertexFormat::Float4)];
        let wing_pipe = ctx.new_pipeline(&[BufferLayout::default()], &wing_attrs, wing_sh, PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: false, color_blend: Some(alpha), cull_face: CullFace::Nothing, ..Default::default() });
        let _ = add;

        let models = model_sources()
            .iter()
            .map(|m| {
                let (v, i, _) = parse_mesh(m.mesh);
                let buf = upload(ctx, &v, &i);
                let tex = tex_from_jpg(ctx, m.tex, TextureWrap::Repeat);
                Model { buf, tex }
            })
            .collect();
        let sky_tex = tex_from_jpg(ctx, SKY_JPG, TextureWrap::Repeat);
        let (sv, si) = sphere_mesh(48, 96);
        let sphere = upload(ctx, &sv, &si);
        let fl = 220.0f32;
        let fv = [-fl, 0.0, -fl, 0.0, 1.0, 0.0, 0.0, 0.0, fl, 0.0, -fl, 0.0, 1.0, 0.0, 0.0, 0.0, fl, 0.0, fl, 0.0, 1.0, 0.0, 0.0, 0.0, -fl, 0.0, fl, 0.0, 1.0, 0.0, 0.0, 0.0];
        let floor = upload(ctx, &fv, &[0, 1, 2, 0, 2, 3]);
        let (wv, wi) = wing_mesh(feathers);
        let wing = upload(ctx, &wv, &wi);
        let white = ctx.new_texture_from_rgba8(1, 1, &[255, 255, 255, 255]);
        Ok(Gpu { lit, lit_add, sky_pipe, floor_pipe, wing_pipe, models, sky_tex, sphere, floor, wing, white })
    }

    fn grade(f: &Frame) -> (Vec4, Vec4) {
        // Blue grade: the Milky Way cooled toward the palette; brighter on choruses.
        let grade = vec4(0.6, 0.8, 1.3, 1.0);
        let params = vec4(f.sky_yaw, 0.6, 1.0, 1.0 + 0.3 * f.color_amt - 0.3 * f.night);
        (grade, params)
    }

    /// Sky, mirrored world, floor, models and wings into `pass` (cleared first).
    pub fn draw(&self, pass: macroquad::miniquad::RenderPass, f: &Frame, placed: &[Placed]) {
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let ctx = gl.quad_context;
        ctx.begin_pass(Some(pass), PassAction::clear_color(0.004, 0.008, 0.02, 1.0));
        let (grade, params) = Self::grade(f);
        // ---- sky
        let sky_model = Mat4::from_translation(f.eye) * Mat4::from_scale(Vec3::splat(300.0));
        ctx.apply_pipeline(&self.sky_pipe);
        ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.sphere.vb], index_buffer: self.sphere.ib, images: vec![self.sky_tex] });
        let glow = Color::new(0.09, 0.28, 1.0, 1.0);
        let lift = vec4(glow.r, glow.g, glow.b, (0.24 + 0.2 * f.energy) * (1.0 - 0.4 * f.night));
        let mid = mix_c(Color::new(0.024, 0.08, 0.22, 1.0), Color::new(0.043, 0.165, 0.48, 1.0), f.color_amt);
        let mid = mix_c(mid, Color::new(0.027, 0.07, 0.2, 1.0), f.night * 0.7);
        let moon = vec4(0.0, 0.16, -1.0, 1.0 + 0.25 * f.color_amt);
        ctx.apply_uniforms(UniformsSource::table(&SkyU { mvp: f.view_proj * sky_model, grade, lift, params, moon, mid: vec4(mid.r, mid.g, mid.b, f.photo) }));
        ctx.draw(0, self.sphere.n, 1);
        // ---- reflections (mirrored models, faint) then the floor over them
        let mirror = Mat4::from_scale(vec3(1.0, -1.0, 1.0));
        self.draw_models(ctx, f, placed, Some(mirror));
        self.draw_wings(ctx, f, true);
        ctx.apply_pipeline(&self.floor_pipe);
        ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.floor.vb], index_buffer: self.floor.ib, images: vec![self.sky_tex] });
        let fog = Self::fog(f);
        let cv = |c: Color| vec4(c.r, c.g, c.b, 1.0);
        ctx.apply_uniforms(UniformsSource::table(&FloorU {
            mvp: f.view_proj,
            grade,
            params,
            eye: f.eye.extend(1.0),
            p1: cv(f.p1),
            p2: cv(f.p2),
            anim: vec4(f.beat_wave_z, (0.4 + f.energy) * (0.35 + 0.65 * f.kick.min(1.0).sqrt()), 1.0, 0.86),
            fog,
        }));
        ctx.draw(0, self.floor.n, 1);
        // ---- models, then the glass wings over everything
        self.draw_models(ctx, f, placed, None);
        self.draw_wings(ctx, f, false);
        ctx.end_render_pass();
    }

    fn fog(f: &Frame) -> Vec4 {
        vec4(0.02, 0.05, 0.13, 0.011 + 0.006 * f.night)
    }

    fn draw_models(&self, ctx: &mut dyn RenderingBackend, f: &Frame, placed: &[Placed], mirror: Option<Mat4>) {
        let fog = Self::fog(f);
        for p in placed {
            let Some(m) = self.models.get(p.model) else { continue };
            let mut model = Mat4::from_translation(p.pos) * Mat4::from_euler(EulerRot::YXZ, p.rot.y, p.rot.x, p.rot.z) * Mat4::from_scale(Vec3::splat(p.scale));
            let reflect = mirror.is_some();
            if let Some(mr) = mirror {
                model = mr * model;
            }
            ctx.apply_pipeline(if reflect { &self.lit_add } else { &self.lit });
            ctx.apply_bindings(&Bindings { vertex_buffers: vec![m.buf.vb], index_buffer: m.buf.ib, images: vec![m.tex] });
            let a = if reflect { 0.28 } else { 1.0 };
            ctx.apply_uniforms(UniformsSource::table(&LitU {
                mvp: f.view_proj * model,
                model,
                key: f.light.normalize_or_zero().extend(1.1 + 0.4 * f.color_amt),
                rim: vec4(p.rim.r, p.rim.g, p.rim.b, p.rim.a * (1.0 + 0.8 * f.kick * f.color_amt)),
                tint: vec4(p.tint.r, p.tint.g, p.tint.b, p.emissive),
                fog,
                eye: f.eye.extend(1.0),
                extra: vec4(1.0, 0.0, 0.0, a),
            }));
            ctx.draw(0, m.buf.n, 1);
        }
        let _ = self.white;
    }

    fn draw_wings(&self, ctx: &mut dyn RenderingBackend, f: &Frame, mirror: bool) {
        ctx.apply_pipeline(&self.wing_pipe);
        ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.wing.vb], index_buffer: self.wing.ib, images: vec![] });
        let fold = (1.0 - f.open) * 1.1;
        let rz = 0.28 * f.open - 0.15 + f.flap;
        for (i, s) in [-1.0f32, 1.0].iter().enumerate() {
            let pc = if i == 0 { f.p1 } else { f.p2 };
            let b = f.wing_base[i];
            ctx.apply_uniforms(UniformsSource::table(&WingU {
                mvp: f.view_proj,
                wing: vec4(*s, rz, fold, if mirror { -1.0 } else { 1.0 }),
                anim: vec4(f.time, f.kick, 0.0, 0.0),
                eye: f.eye.extend(1.0),
                light: f.light.extend(1.0),
                pc: vec4(pc.r, pc.g, pc.b, 1.0),
                base: vec4(b.r, b.g, b.b, 1.0),
                tip: vec4(f.wing_tip.r, f.wing_tip.g, f.wing_tip.b, 1.0),
                look: vec4(f.kick * f.color_amt + 1.4 * f.hit, 0.0, 0.9 + 0.2 * f.color_amt + 0.25 * f.hit, if mirror { 0.22 } else { 1.0 }),
            }));
            ctx.draw(0, self.wing.n, 1);
        }
    }
}
