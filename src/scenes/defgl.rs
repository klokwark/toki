//! GPU side of the Definite world (definite.rs): static vertex buffers and procedural shaders,
//! no textures. A crimson void with a light burst behind the blade (god rays, an anamorphic
//! streak, smoke and embers), a liquid mirror floor that reflects it and rings out on every
//! kick, and the blade itself: two slabs of brushed dark metal that catch the burst, plus the
//! shards that rise around it.
//!
//! Drawn straight with miniquad into the world target between macroquad batches
//! (`get_internal_gl().flush()` keeps the order), like splitgl.rs.

use macroquad::miniquad::{
    BlendFactor, BlendState, BlendValue, BufferLayout, BufferSource, BufferType, BufferUsage, Bindings, Comparison, CullFace, Equation, PassAction, Pipeline, PipelineParams, RenderingBackend,
    ShaderMeta, ShaderSource, UniformBlockLayout, UniformDesc, UniformType, UniformsSource, VertexAttribute, VertexFormat,
};
use macroquad::prelude::*;

// ---------------------------------------------------------------- shaders

const HEAD: &str = "#version 100\n#ifdef GL_FRAGMENT_PRECISION_HIGH\nprecision highp float;\n#else\nprecision mediump float;\n#endif\n";

/// The sky, shared by the sky sphere, the floor's mirror and the blade's reflections.
/// burst: direction to the light burst (xyz), its strength (w). tone: time, energy, how
/// drained of colour (breakdown), white flash. hot / deep: the palette (hot.a turns the rays).
const SKY_FN: &str = r#"
uniform vec4 burst;
uniform vec4 tone;
uniform vec4 hot;
uniform vec4 deep;
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}
float fbm(vec2 p) {
    float a = 0.5;
    float s = 0.0;
    for (int i = 0; i < 5; i++) {
        s += a * noise(p);
        p = p * 2.03 + vec2(1.7, 9.2);
        a *= 0.5;
    }
    return s;
}
vec3 sky_at(vec3 d) {
    d = normalize(d);
    vec3 b = normalize(burst.xyz);
    float c = dot(d, b);
    float ang = acos(clamp(c, -1.0, 1.0));
    vec3 t1 = normalize(cross(b, vec3(0.0, 1.0, 0.0)));
    vec3 t2 = cross(t1, b);
    vec2 q = vec2(dot(d, t1), dot(d, t2));
    float th = atan(q.y, q.x);
    vec2 uv = vec2(atan(d.z, d.x) * 1.3, d.y * 2.6);
    float sm = fbm(uv * 1.5 + vec2(tone.x * 0.018, 0.0));
    float sm2 = fbm(uv * 3.4 - vec2(0.0, tone.x * 0.012));
    vec3 col = deep.rgb * (0.12 + (0.6 + 0.8 * burst.w) * sm * sm);
    col += hot.rgb * pow(sm2, 3.0) * (0.25 + 0.5 * burst.w) * (0.6 + 0.6 * tone.y);
    // A low red glow along the horizon.
    col += hot.rgb * exp(-abs(d.y) * 7.0) * (0.08 + 0.1 * burst.w);
    // The burst: a white-hot core, its halo, god rays turning slowly, the anamorphic streak.
    float core = exp(-ang * ang * 700.0) * 3.2 + exp(-ang * ang * 45.0) * 0.8 + exp(-ang * 3.5) * 0.3;
    float rays = pow(noise(vec2(th * 7.0 + hot.a, 0.5)), 3.0) + 0.6 * pow(noise(vec2(th * 19.0 - hot.a * 1.7, 3.0)), 4.0);
    rays *= exp(-ang * 2.0) * smoothstep(-0.2, 0.4, c);
    float streak = exp(-abs(q.y) * 70.0) * exp(-abs(q.x) * 1.2) * step(0.0, c);
    vec3 white = vec3(1.0, 0.92, 0.86);
    // Squared: the dark parts stay dark, the drops blow out.
    float b2 = burst.w * burst.w;
    col += mix(hot.rgb, white, 0.6) * (core * 0.9 + rays * 1.5) * b2;
    col += mix(hot.rgb, white, 0.35) * streak * 1.6 * b2;
    // Embers.
    vec2 sp = uv * 38.0;
    float st = hash(floor(sp));
    float ember = step(0.986, st) * pow(max(0.0, 1.0 - length(fract(sp) - 0.5) * 2.0), 5.0);
    col += mix(hot.rgb, white, 0.3) * ember * (0.6 + 0.4 * sin(tone.x * 2.3 + st * 40.0)) * 1.4;
    // The breakdown drains it to near grey.
    float l = dot(col, vec3(0.3, 0.59, 0.11));
    col = mix(col, vec3(l) * vec3(1.0, 0.82, 0.82), tone.z * 0.8);
    return col + white * tone.w;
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

const SKY_FS: &str = r#"
varying vec3 v_dir;
void main() {
    gl_FragColor = vec4(sky_at(v_dir), 1.0);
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

/// The liquid: a dark red mirror. rings: radius and strength of the two newest kick rings.
/// look: time, glow pool under the blade, opacity (the blade's reflection shows through),
/// fog density. fogc: fog colour.
const FLOOR_FS: &str = r#"
varying vec3 v_w;
uniform vec4 eye;
uniform vec4 rings;
uniform vec4 look;
uniform vec4 fogc;
void main() {
    vec3 V = v_w - eye.xyz;
    float dist = length(V);
    float r = length(v_w.xz);
    float w0 = sin((r - rings.x) * 2.6) * exp(-abs(r - rings.x) * 0.55) * rings.y;
    float w1 = sin((r - rings.z) * 2.6) * exp(-abs(r - rings.z) * 0.55) * rings.w;
    vec2 dir = v_w.xz / max(r, 0.001);
    float n2 = noise(v_w.xz * 0.7 + vec2(look.x * 0.35, 0.0)) - 0.5;
    float n3 = noise(v_w.zx * 1.6 - vec2(0.0, look.x * 0.25)) - 0.5;
    vec3 N = normalize(vec3(dir.x * (w0 + w1) * 0.4 + n2 * 0.07, 1.0, dir.y * (w0 + w1) * 0.4 + n3 * 0.07));
    vec3 R = reflect(V / dist, N);
    float cosv = clamp(-V.y / dist, 0.0, 1.0);
    float fres = 0.06 + 0.84 * pow(1.0 - cosv, 4.0);
    vec3 c = deep.rgb * 0.05 + sky_at(R) * fres * 0.95;
    c += hot.rgb * exp(-r * 0.22) * look.y;
    c += mix(hot.rgb, vec3(1.0), 0.35) * (max(w0, 0.0) + max(w1, 0.0)) * 0.22 * exp(-dist * 0.012);
    float f = clamp(1.0 - exp(-look.w * dist), 0.0, 1.0);
    c = mix(c, fogc.rgb, f);
    gl_FragColor = vec4(c, look.z);
}
"#;

const METAL_VS: &str = r#"#version 100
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

/// Brushed dark metal lit by the burst behind it. light: burst position (xyz), strength (w).
/// look: edge glow, rim, reflection mirror sign (1 / -1 under the floor), alpha.
const METAL_FS: &str = r#"
varying vec3 v_n;
varying vec2 v_uv;
varying vec3 v_w;
uniform vec4 eye;
uniform vec4 light;
uniform vec4 look;
uniform vec4 fogc;
void main() {
    vec3 n = normalize(v_n);
    vec3 V = normalize(eye.xyz - v_w);
    if (dot(n, V) < 0.0) n = -n;
    float br = 0.5 + 0.5 * noise(vec2(v_uv.x * 3.0, v_uv.y * 140.0));
    vec3 base = vec3(0.05, 0.04, 0.045) * (0.6 + 0.8 * br);
    vec3 L = normalize(light.xyz - v_w);
    float diff = max(dot(n, L), 0.0);
    vec3 H = normalize(L + V);
    vec3 lc = mix(hot.rgb, vec3(1.0, 0.9, 0.85), 0.55);
    float spec = pow(max(dot(n, H), 0.0), 40.0 + 90.0 * br);
    vec3 c = base * (0.05 + diff * lc * light.w * 0.7) + spec * lc * light.w * (0.5 + 0.9 * br);
    vec3 R = reflect(-V, n);
    float fr = pow(1.0 - max(dot(n, V), 0.0), 2.0);
    c += sky_at(R) * (0.012 + 0.12 * fr);
    c += hot.rgb * pow(1.0 - max(dot(n, V), 0.0), 3.0) * look.y;
    // The long edges of each face burn.
    float e = 1.0 - smoothstep(0.0, 0.035, min(v_uv.x, 1.0 - v_uv.x));
    c += mix(hot.rgb, vec3(1.0, 0.9, 0.85), 0.45) * e * look.x;
    float d = length(eye.xyz - v_w);
    float f = clamp(1.0 - exp(-fogc.a * d), 0.0, 1.0);
    c = mix(c, fogc.rgb, f);
    gl_FragColor = vec4(c, look.w);
}
"#;

// ---------------------------------------------------------------- uniforms

#[repr(C)]
struct SkyU {
    mvp: Mat4,
    burst: Vec4,
    tone: Vec4,
    hot: Vec4,
    deep: Vec4,
}

#[repr(C)]
struct FloorU {
    mvp: Mat4,
    eye: Vec4,
    rings: Vec4,
    look: Vec4,
    fogc: Vec4,
    burst: Vec4,
    tone: Vec4,
    hot: Vec4,
    deep: Vec4,
}

#[repr(C)]
struct MetalU {
    mvp: Mat4,
    model: Mat4,
    eye: Vec4,
    light: Vec4,
    look: Vec4,
    fogc: Vec4,
    burst: Vec4,
    tone: Vec4,
    hot: Vec4,
    deep: Vec4,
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

fn upload(ctx: &mut dyn RenderingBackend, verts: &[f32], idx: &[u16]) -> Buf {
    let vb = ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(verts));
    let ib = ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(idx));
    Buf { vb, ib, n: idx.len() as i32 }
}

fn sphere_mesh(rings: usize, segs: usize) -> (Vec<f32>, Vec<u16>) {
    let mut v = Vec::new();
    let mut idx = Vec::new();
    for r in 0..=rings {
        let ph = r as f32 / rings as f32 * std::f32::consts::PI;
        for s in 0..=segs {
            let th = s as f32 / segs as f32 * std::f32::consts::TAU;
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

/// A slab: the parallelogram `p` (four corners in the x-y plane, counter-clockwise) pushed
/// out to `depth` along z, centred on z = 0. Flat faces; on every face uv.x runs across the
/// face's short way (0..1) so its long edges can burn, uv.y along it (world units).
pub fn slab_mesh(p: [Vec2; 4], depth: f32) -> (Vec<f32>, Vec<u16>) {
    let (zf, zb) = (depth * 0.5, -depth * 0.5);
    let mut v: Vec<f32> = Vec::new();
    let mut idx: Vec<u16> = Vec::new();
    let mut face = |q: [Vec3; 4], n: Vec3, along: f32| {
        let k = (v.len() / 8) as u16;
        let uvs = [vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, along), vec2(0.0, along)];
        for j in 0..4 {
            v.extend_from_slice(&[q[j].x, q[j].y, q[j].z, n.x, n.y, n.z, uvs[j].x, uvs[j].y]);
        }
        idx.extend_from_slice(&[k, k + 1, k + 2, k, k + 2, k + 3]);
    };
    let f = |p: Vec2, z: f32| vec3(p.x, p.y, z);
    // Front and back: "across" is the parallelogram's short side (p0 → p1).
    let along = (p[3] - p[0]).length();
    face([f(p[0], zf), f(p[1], zf), f(p[2], zf), f(p[3], zf)], Vec3::Z, along);
    face([f(p[1], zb), f(p[0], zb), f(p[3], zb), f(p[2], zb)], -Vec3::Z, along);
    // Sides.
    for i in 0..4 {
        let (a, b) = (p[i], p[(i + 1) % 4]);
        let e = b - a;
        let n = vec3(e.y, -e.x, 0.0).normalize_or_zero();
        face([f(a, zb), f(a, zf), f(b, zf), f(b, zb)], n, e.length());
    }
    (v, idx)
}

// ---------------------------------------------------------------- the world

/// One slab placed in the world.
pub struct Piece {
    /// Index into the meshes given to `Gpu::new`.
    pub mesh: usize,
    pub model: Mat4,
    /// Edge glow (0..), rim light (0..), opacity.
    pub edge: f32,
    pub rim: f32,
    pub alpha: f32,
}

/// Everything the camera needs to draw the world.
pub struct Frame {
    pub view_proj: Mat4,
    pub eye: Vec3,
    pub time: f32,
    /// Where the burst sits in the world (the sky takes its direction from the eye).
    pub burst_pos: Vec3,
    pub burst: f32,
    pub energy: f32,
    /// 0 full colour .. 1 drained (breakdown).
    pub drain: f32,
    pub flash: f32,
    pub hot: Color,
    pub deep: Color,
    pub ray_turn: f32,
    /// The two newest kick rings on the liquid: (radius, strength).
    pub rings: [(f32, f32); 2],
    /// Red glow pooled under the blade.
    pub pool: f32,
    pub fog: Color,
    pub fog_density: f32,
}

pub struct Gpu {
    sky_pipe: Pipeline,
    floor_pipe: Pipeline,
    metal: Pipeline,
    metal_blend: Pipeline,
    sphere: Buf,
    floor: Buf,
    meshes: Vec<Buf>,
}

impl Gpu {
    /// Err when a shader doesn't build on this GPU (the theme then draws a flat backdrop).
    pub fn new(meshes: &[(Vec<f32>, Vec<u16>)]) -> Result<Gpu, String> {
        let gl = unsafe { get_internal_gl() };
        let ctx = gl.quad_context;
        let alpha = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
        let f3 = |n: &'static str| VertexAttribute::new(n, VertexFormat::Float3);
        let attrs = [f3("in_pos"), f3("in_nrm"), VertexAttribute::new("in_uv", VertexFormat::Float2)];
        let (m4, v4) = (UniformType::Mat4, UniformType::Float4);
        let sky_u = [("burst", v4), ("tone", v4), ("hot", v4), ("deep", v4)];
        let shader = |ctx: &mut dyn RenderingBackend, vs: &str, fs: &str, u: Vec<(&str, UniformType)>| {
            let fs = format!("{HEAD}{SKY_FN}{fs}");
            ctx.new_shader(ShaderSource::Glsl { vertex: vs, fragment: &fs }, ShaderMeta { uniforms: ud(&u), images: vec![] }).map_err(|e| format!("{e:?}"))
        };
        let mut su = vec![("mvp", m4)];
        su.extend_from_slice(&sky_u);
        let sky_sh = shader(ctx, SKY_VS, SKY_FS, su)?;
        let mut fu = vec![("mvp", m4), ("eye", v4), ("rings", v4), ("look", v4), ("fogc", v4)];
        fu.extend_from_slice(&sky_u);
        let floor_sh = shader(ctx, FLOOR_VS, FLOOR_FS, fu)?;
        let mut mu = vec![("mvp", m4), ("model", m4), ("eye", v4), ("light", v4), ("look", v4), ("fogc", v4)];
        mu.extend_from_slice(&sky_u);
        let metal_sh = shader(ctx, METAL_VS, METAL_FS, mu)?;
        let sky_pipe = ctx.new_pipeline(&[BufferLayout::default()], &attrs, sky_sh, PipelineParams { depth_test: Comparison::Always, depth_write: false, cull_face: CullFace::Nothing, ..Default::default() });
        let floor_pipe = ctx.new_pipeline(&[BufferLayout::default()], &attrs, floor_sh, PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, color_blend: Some(alpha), cull_face: CullFace::Nothing, ..Default::default() });
        let metal = ctx.new_pipeline(&[BufferLayout::default()], &attrs, metal_sh, PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, cull_face: CullFace::Nothing, ..Default::default() });
        let metal_blend = ctx.new_pipeline(&[BufferLayout::default()], &attrs, metal_sh, PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: false, color_blend: Some(alpha), cull_face: CullFace::Nothing, ..Default::default() });
        let (sv, si) = sphere_mesh(40, 80);
        let sphere = upload(ctx, &sv, &si);
        let fl = 260.0f32;
        let fv = [-fl, 0.0, -fl, 0.0, 1.0, 0.0, 0.0, 0.0, fl, 0.0, -fl, 0.0, 1.0, 0.0, 0.0, 0.0, fl, 0.0, fl, 0.0, 1.0, 0.0, 0.0, 0.0, -fl, 0.0, fl, 0.0, 1.0, 0.0, 0.0, 0.0];
        let floor = upload(ctx, &fv, &[0, 1, 2, 0, 2, 3]);
        let meshes = meshes.iter().map(|(v, i)| upload(ctx, v, i)).collect();
        Ok(Gpu { sky_pipe, floor_pipe, metal, metal_blend, sphere, floor, meshes })
    }

    fn sky_uniforms(f: &Frame) -> (Vec4, Vec4, Vec4, Vec4) {
        let dir = (f.burst_pos - f.eye).normalize_or_zero();
        (
            dir.extend(f.burst),
            vec4(f.time, f.energy, f.drain, f.flash),
            vec4(f.hot.r, f.hot.g, f.hot.b, f.ray_turn),
            vec4(f.deep.r, f.deep.g, f.deep.b, 1.0),
        )
    }

    /// Sky, the slabs mirrored in the liquid, the liquid, then the slabs, into `pass` (cleared).
    pub fn draw(&self, pass: macroquad::miniquad::RenderPass, f: &Frame, pieces: &[Piece]) {
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let ctx = gl.quad_context;
        ctx.begin_pass(Some(pass), PassAction::clear_color(f.deep.r * 0.1, f.deep.g * 0.1, f.deep.b * 0.1, 1.0));
        let (burst, tone, hot, deep) = Self::sky_uniforms(f);
        // ---- sky
        let sky_model = Mat4::from_translation(f.eye) * Mat4::from_scale(Vec3::splat(300.0));
        ctx.apply_pipeline(&self.sky_pipe);
        ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.sphere.vb], index_buffer: self.sphere.ib, images: vec![] });
        ctx.apply_uniforms(UniformsSource::table(&SkyU { mvp: f.view_proj * sky_model, burst, tone, hot, deep }));
        ctx.draw(0, self.sphere.n, 1);
        let fogc = vec4(f.fog.r, f.fog.g, f.fog.b, f.fog_density);
        // ---- the slabs' reflections, faint, under the liquid
        let mirror = Mat4::from_scale(vec3(1.0, -1.0, 1.0));
        for p in pieces {
            self.draw_piece(ctx, f, p, Some(mirror), (burst, tone, hot, deep), fogc);
        }
        // ---- the liquid
        ctx.apply_pipeline(&self.floor_pipe);
        ctx.apply_bindings(&Bindings { vertex_buffers: vec![self.floor.vb], index_buffer: self.floor.ib, images: vec![] });
        ctx.apply_uniforms(UniformsSource::table(&FloorU {
            mvp: f.view_proj,
            eye: f.eye.extend(1.0),
            rings: vec4(f.rings[0].0, f.rings[0].1, f.rings[1].0, f.rings[1].1),
            look: vec4(f.time, f.pool, 0.82, f.fog_density),
            fogc,
            burst,
            tone,
            hot,
            deep,
        }));
        ctx.draw(0, self.floor.n, 1);
        // ---- the slabs
        for p in pieces {
            self.draw_piece(ctx, f, p, None, (burst, tone, hot, deep), fogc);
        }
        ctx.end_render_pass();
    }

    fn draw_piece(&self, ctx: &mut dyn RenderingBackend, f: &Frame, p: &Piece, mirror: Option<Mat4>, sky: (Vec4, Vec4, Vec4, Vec4), fogc: Vec4) {
        let Some(m) = self.meshes.get(p.mesh) else { return };
        let reflect = mirror.is_some();
        let model = match mirror {
            Some(mr) => mr * p.model,
            None => p.model,
        };
        let a = if reflect { 0.3 * p.alpha } else { p.alpha };
        ctx.apply_pipeline(if reflect || a < 0.999 { &self.metal_blend } else { &self.metal });
        ctx.apply_bindings(&Bindings { vertex_buffers: vec![m.vb], index_buffer: m.ib, images: vec![] });
        let (burst, tone, hot, deep) = sky;
        ctx.apply_uniforms(UniformsSource::table(&MetalU {
            mvp: f.view_proj * model,
            model,
            eye: f.eye.extend(1.0),
            light: f.burst_pos.extend(0.4 + 1.6 * f.burst),
            look: vec4(p.edge, p.rim, 0.0, a),
            fogc,
            burst,
            tone,
            hot,
            deep,
        }));
        ctx.draw(0, m.n, 1);
    }
}
