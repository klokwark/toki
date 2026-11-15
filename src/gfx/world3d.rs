//! Real-time 3D for the gameplay court: per-pixel point lights (Blinn-Phong),
//! a glossy floor with a planar reflection of the LED wall, lit spheres/boxes.

use macroquad::camera::Camera;
use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Comparison, Equation};
use macroquad::texture::RenderPass;
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

pub const MAX_LIGHTS: usize = 8;

const VERT_3D: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;
varying lowp vec4 color;
varying highp vec2 uv;
varying highp vec3 wpos;
varying highp vec3 wnorm;
varying highp float emis;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    vec4 w = Model * vec4(position, 1.0);
    wpos = w.xyz;
    wnorm = normal.xyz;
    emis = normal.w;
    gl_Position = Projection * w;
    color = color0 / 255.0;
    uv = texcoord;
}
"#;

const FRAG_HEAD: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying lowp vec4 color;
varying highp vec2 uv;
varying highp vec3 wpos;
varying highp vec3 wnorm;
varying highp float emis;
uniform sampler2D Texture;
uniform vec4 light_pos[8];
uniform vec4 light_col[8];
uniform vec3 cam_pos;
uniform vec3 ambient;

vec3 shade(vec3 base, vec3 N, float gloss, float spec_amt) {
    vec3 V = normalize(cam_pos - wpos);
    vec3 acc = ambient * base;
    for (int i = 0; i < 8; i++) {
        vec3 L = light_pos[i].xyz - wpos;
        float d = length(L);
        float r = max(light_pos[i].w, 0.001);
        float att = clamp(1.0 - d / r, 0.0, 1.0);
        att = att * att;
        L = L / max(d, 0.0001);
        float diff = max(dot(N, L), 0.0);
        vec3 H = normalize(L + V);
        float spec = pow(max(dot(N, H), 0.0), gloss) * spec_amt;
        acc += (base * diff + vec3(spec)) * light_col[i].rgb * att;
    }
    return acc;
}
"#;

const FRAG_LIT: &str = r#"
void main() {
    vec3 N = normalize(wnorm);
    vec3 base = color.rgb;
    vec3 c = shade(base, N, 48.0, 0.9) + base * emis;
    gl_FragColor = vec4(c, color.a);
}
"#;

/// Glossy stage floor: lighting + fresnel planar reflection of the LED wall,
/// darker court inset and soft distance fog.
const FRAG_FLOOR: &str = r#"
uniform sampler2D wall_tex;
uniform vec4 wall_rect;   // x0, x1, y0, y1 (world)
uniform float wall_z;
uniform vec4 court;       // x half width, z0, z1, glow
uniform vec3 court_col;
uniform vec3 floor_col;
void main() {
    vec3 N = vec3(0.0, 1.0, 0.0);
    bool inside = abs(wpos.x) < court.x && wpos.z > court.y && wpos.z < court.z;
    vec3 base = inside ? court_col : floor_col;
    // subtle panel seams
    float seam = 0.0;
    if (inside) {
        float gz = abs(fract(wpos.z * 1.5) - 0.5);
        float gx = abs(fract(wpos.x * 2.0 + 0.5) - 0.5);
        seam = (1.0 - smoothstep(0.0, 0.012, gz)) * 0.5 + (1.0 - smoothstep(0.0, 0.01, gx)) * 0.35;
    }
    base *= 1.0 - seam * 0.35;
    vec3 c = shade(base, N, 90.0, 1.6);

    // Planar reflection of the wall: mirror the camera under the floor.
    vec3 cm = vec3(cam_pos.x, -cam_pos.y, cam_pos.z);
    vec3 dir = wpos - cm;
    if (dir.z > 0.0001) {
        float t = (wall_z - cm.z) / dir.z;
        vec3 hp = cm + dir * t;
        vec2 wuv = vec2((hp.x - wall_rect.x) / (wall_rect.y - wall_rect.x), 1.0 - (hp.y - wall_rect.z) / (wall_rect.w - wall_rect.z));
        if (t > 1.0 && wuv.x > 0.0 && wuv.x < 1.0 && wuv.y > 0.0 && wuv.y < 1.0) {
            vec3 V = normalize(cam_pos - wpos);
            float fres = 0.08 + 0.55 * pow(1.0 - max(V.y, 0.0), 3.0);
            float fade = clamp(1.0 - (wall_z - wpos.z) / 4.5, 0.0, 1.0);
            // blur-ish: two taps
            vec3 r = texture2D(wall_tex, wuv).rgb * 0.6 + texture2D(wall_tex, wuv + vec2(0.0, 0.03)).rgb * 0.4;
            c += r * fres * fade * (inside ? 0.55 : 0.35);
        }
    }
    float fog = clamp((wpos.z - 2.0) / 6.0, 0.0, 1.0) + clamp((abs(wpos.x) - 2.5) / 3.0, 0.0, 1.0);
    c = mix(c, floor_col * 0.4, clamp(fog, 0.0, 0.85));
    gl_FragColor = vec4(c, 1.0);
}
"#;

const FRAG_TEX: &str = r#"
void main() {
    gl_FragColor = texture2D(Texture, uv) * color;
}
"#;

#[derive(Clone, Copy)]
pub struct Light {
    pub pos: Vec3,
    pub radius: f32,
    pub color: Color,
    pub intensity: f32,
}

/// Perspective camera that renders upright into our render targets.
pub struct Cam3 {
    pub pos: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fovy: f32,
    pub aspect: f32,
    pub pass: Option<RenderPass>,
}

impl Cam3 {
    fn proj_view(&self) -> Mat4 {
        // Looking down +Z with a right-handed look_at puts +X on screen-left; flip so +X is right.
        Mat4::from_scale(vec3(-1.0, 1.0, 1.0)) * Mat4::perspective_rh_gl(self.fovy, self.aspect, 0.05, 60.0) * Mat4::look_at_rh(self.pos, self.target, self.up)
    }
    /// World -> virtual screen coordinates (y down).
    pub fn project(&self, p: Vec3, vw: f32, vh: f32) -> Vec2 {
        let clip = self.proj_view() * p.extend(1.0);
        let w = clip.w.max(0.0001);
        let ndc = clip.truncate() / w;
        vec2((ndc.x + 1.0) * 0.5 * vw, (1.0 - ndc.y) * 0.5 * vh)
    }
    /// Approximate on-screen size (virtual units) of a world-space length at `p`.
    pub fn scale_at(&self, p: Vec3, vh: f32) -> f32 {
        let d = (p - self.pos).dot((self.target - self.pos).normalize()).max(0.05);
        vh / (2.0 * (self.fovy / 2.0).tan() * d)
    }
}

impl Camera for Cam3 {
    fn matrix(&self) -> Mat4 {
        Mat4::from_scale(vec3(1.0, -1.0, 1.0)) * self.proj_view()
    }
    fn depth_enabled(&self) -> bool {
        true
    }
    fn render_pass(&self) -> Option<RenderPass> {
        self.pass.clone()
    }
    fn viewport(&self) -> Option<(i32, i32, i32, i32)> {
        None
    }
}

pub struct World3D {
    pub mat_lit: Material,
    pub mat_floor: Material,
    pub mat_decal: Material,
    pub mat_add: Material,
    pub mat_tex: Material,
    sphere: Vec<(Vec3, Vec2)>,
    sphere_idx: Vec<u16>,
}

fn v3(p: Vec3, uv: Vec2, c: Color, n: Vec3, emis: f32) -> Vertex {
    Vertex {
        position: p,
        uv,
        color: [(c.r.clamp(0.0, 1.0) * 255.0) as u8, (c.g.clamp(0.0, 1.0) * 255.0) as u8, (c.b.clamp(0.0, 1.0) * 255.0) as u8, (c.a.clamp(0.0, 1.0) * 255.0) as u8],
        normal: n.extend(emis),
    }
}

fn material(frag: &str, extra_uniforms: &[(&str, UniformType)], textures: &[&str], blend: Option<BlendState>, depth_write: bool) -> Material {
    let mut uniforms = vec![
        UniformDesc::new("light_pos", UniformType::Float4).array(MAX_LIGHTS),
        UniformDesc::new("light_col", UniformType::Float4).array(MAX_LIGHTS),
        UniformDesc::new("cam_pos", UniformType::Float3),
        UniformDesc::new("ambient", UniformType::Float3),
    ];
    for (n, t) in extra_uniforms {
        uniforms.push(UniformDesc::new(n, *t));
    }
    load_material(
        ShaderSource::Glsl { vertex: VERT_3D, fragment: &format!("{FRAG_HEAD}{frag}") },
        MaterialParams {
            pipeline_params: PipelineParams {
                depth_test: Comparison::LessOrEqual,
                depth_write,
                color_blend: blend,
                ..Default::default()
            },
            uniforms,
            textures: textures.iter().map(|s| s.to_string()).collect(),
        },
    )
    .unwrap_or_else(|e| panic!("3D shader failed: {e:?}"))
}

impl World3D {
    pub fn new() -> World3D {
        let alpha = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
        let add = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::One);
        let f3 = UniformType::Float3;
        let mat_lit = material(FRAG_LIT, &[], &[], Some(alpha), true);
        let mat_floor = material(
            FRAG_FLOOR,
            &[("wall_rect", UniformType::Float4), ("wall_z", UniformType::Float1), ("court", UniformType::Float4), ("court_col", f3), ("floor_col", f3)],
            &["wall_tex"],
            None,
            true,
        );
        let mat_decal = material(FRAG_TEX, &[], &[], Some(alpha), false);
        let mat_add = material(FRAG_TEX, &[], &[], Some(add), false);
        let mat_tex = material(FRAG_TEX, &[], &[], Some(alpha), true);

        // Unit UV sphere.
        let (rings, segs) = (12usize, 18usize);
        let mut sphere = Vec::new();
        for r in 0..=rings {
            let th = r as f32 / rings as f32 * std::f32::consts::PI;
            for s in 0..=segs {
                let ph = s as f32 / segs as f32 * std::f32::consts::TAU;
                let n = vec3(th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin());
                sphere.push((n, vec2(s as f32 / segs as f32, r as f32 / rings as f32)));
            }
        }
        let mut sphere_idx = Vec::new();
        for r in 0..rings {
            for s in 0..segs {
                let a = (r * (segs + 1) + s) as u16;
                let b = a + segs as u16 + 1;
                sphere_idx.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        World3D { mat_lit, mat_floor, mat_decal, mat_add, mat_tex, sphere, sphere_idx }
    }

    /// Upload lights + camera to every lit material (call once per frame).
    pub fn set_lights(&self, lights: &[Light], cam_pos: Vec3, ambient: Color) {
        let mut pos = [Vec4::ZERO; MAX_LIGHTS];
        let mut col = [Vec4::ZERO; MAX_LIGHTS];
        for (i, l) in lights.iter().take(MAX_LIGHTS).enumerate() {
            pos[i] = l.pos.extend(l.radius);
            col[i] = vec4(l.color.r * l.intensity, l.color.g * l.intensity, l.color.b * l.intensity, 1.0);
        }
        for m in [&self.mat_lit, &self.mat_floor] {
            m.set_uniform_array("light_pos", &pos);
            m.set_uniform_array("light_col", &col);
            m.set_uniform("cam_pos", cam_pos);
            m.set_uniform("ambient", vec3(ambient.r, ambient.g, ambient.b));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn floor(&self, wall_tex: &Texture2D, wall_rect: Vec4, wall_z: f32, court: Vec4, court_col: Color, floor_col: Color, extent: f32, z0: f32, z1: f32) {
        let m = &self.mat_floor;
        m.set_texture("wall_tex", wall_tex.clone());
        m.set_uniform("wall_rect", wall_rect);
        m.set_uniform("wall_z", wall_z);
        m.set_uniform("court", court);
        m.set_uniform("court_col", vec3(court_col.r, court_col.g, court_col.b));
        m.set_uniform("floor_col", vec3(floor_col.r, floor_col.g, floor_col.b));
        gl_use_material(m);
        // Tessellate a little so the vertex count isn't silly, lighting is per-pixel anyway.
        let n = 8;
        let mut verts = Vec::new();
        let mut idx = Vec::new();
        for zi in 0..=n {
            for xi in 0..=n {
                let x = -extent + 2.0 * extent * xi as f32 / n as f32;
                let z = z0 + (z1 - z0) * zi as f32 / n as f32;
                verts.push(v3(vec3(x, 0.0, z), Vec2::ZERO, WHITE, Vec3::Y, 0.0));
            }
        }
        for zi in 0..n {
            for xi in 0..n {
                let a = (zi * (n + 1) + xi) as u16;
                let b = a + n as u16 + 1;
                idx.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
        gl_use_default_material();
    }

    /// Lit sphere. `emissive` adds self-illumination (glowing balls).
    pub fn sphere(&self, c: Vec3, r: Vec3, color: Color, emissive: f32) {
        let vertices: Vec<Vertex> = self.sphere.iter().map(|(n, uv)| v3(c + *n * r, *uv, color, (*n / r).normalize(), emissive)).collect();
        draw_mesh(&Mesh { vertices, indices: self.sphere_idx.clone(), texture: None });
    }

    /// Axis-aligned lit box (min/max corners).
    pub fn cuboid(&self, min: Vec3, max: Vec3, color: Color, emissive: f32) {
        let faces: [(Vec3, [Vec3; 4]); 6] = [
            (Vec3::Y, [vec3(min.x, max.y, min.z), vec3(max.x, max.y, min.z), vec3(max.x, max.y, max.z), vec3(min.x, max.y, max.z)]),
            (-Vec3::Y, [vec3(min.x, min.y, max.z), vec3(max.x, min.y, max.z), vec3(max.x, min.y, min.z), vec3(min.x, min.y, min.z)]),
            (-Vec3::Z, [vec3(min.x, min.y, min.z), vec3(max.x, min.y, min.z), vec3(max.x, max.y, min.z), vec3(min.x, max.y, min.z)]),
            (Vec3::Z, [vec3(max.x, min.y, max.z), vec3(min.x, min.y, max.z), vec3(min.x, max.y, max.z), vec3(max.x, max.y, max.z)]),
            (-Vec3::X, [vec3(min.x, min.y, max.z), vec3(min.x, min.y, min.z), vec3(min.x, max.y, min.z), vec3(min.x, max.y, max.z)]),
            (Vec3::X, [vec3(max.x, min.y, min.z), vec3(max.x, min.y, max.z), vec3(max.x, max.y, max.z), vec3(max.x, max.y, min.z)]),
        ];
        let mut vertices = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(36);
        for (i, (n, q)) in faces.iter().enumerate() {
            for p in q {
                vertices.push(v3(*p, Vec2::ZERO, color, *n, emissive));
            }
            let k = (i * 4) as u16;
            indices.extend_from_slice(&[k, k + 1, k + 2, k, k + 2, k + 3]);
        }
        draw_mesh(&Mesh { vertices, indices, texture: None });
    }

    /// Flat decal quad on the floor (y slightly above 0). Use inside decal/add material.
    pub fn floor_quad(&self, p: [Vec3; 4], c: [Color; 4]) {
        let vertices = (0..4).map(|i| v3(p[i], Vec2::ZERO, c[i], Vec3::Y, 0.0)).collect();
        draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: None });
    }

    /// Ellipse ring lying on the floor.
    pub fn floor_ring(&self, c: Vec3, r: f32, thick: f32, color: Color, segs: usize) {
        let mut vertices = Vec::with_capacity((segs + 1) * 2);
        let mut indices = Vec::with_capacity(segs * 6);
        for i in 0..=segs {
            let a = i as f32 / segs as f32 * std::f32::consts::TAU;
            let d = vec3(a.cos(), 0.0, a.sin());
            vertices.push(v3(c + d * (r - thick / 2.0).max(0.0), Vec2::ZERO, color, Vec3::Y, 0.0));
            vertices.push(v3(c + d * (r + thick / 2.0), Vec2::ZERO, color, Vec3::Y, 0.0));
            if i < segs {
                let k = (i * 2) as u16;
                indices.extend_from_slice(&[k, k + 1, k + 3, k, k + 3, k + 2]);
            }
        }
        draw_mesh(&Mesh { vertices, indices, texture: None });
    }

    pub fn floor_disc(&self, c: Vec3, rx: f32, rz: f32, center: Color, edge: Color) {
        let segs = 24;
        let mut vertices = vec![v3(c, Vec2::ZERO, center, Vec3::Y, 0.0)];
        for i in 0..=segs {
            let a = i as f32 / segs as f32 * std::f32::consts::TAU;
            vertices.push(v3(c + vec3(a.cos() * rx, 0.0, a.sin() * rz), Vec2::ZERO, edge, Vec3::Y, 0.0));
        }
        let mut indices = Vec::new();
        for i in 0..segs as u16 {
            indices.extend_from_slice(&[0, 1 + i, 2 + i]);
        }
        draw_mesh(&Mesh { vertices, indices, texture: None });
    }

    /// Textured vertical quad facing the camera (-Z), e.g. the LED wall.
    pub fn wall_quad(&self, x0: f32, x1: f32, y0: f32, y1: f32, z: f32, tex: &Texture2D, tint: Color) {
        let vertices = vec![
            v3(vec3(x0, y1, z), vec2(0.0, 0.0), tint, -Vec3::Z, 1.0),
            v3(vec3(x1, y1, z), vec2(1.0, 0.0), tint, -Vec3::Z, 1.0),
            v3(vec3(x1, y0, z), vec2(1.0, 1.0), tint, -Vec3::Z, 1.0),
            v3(vec3(x0, y0, z), vec2(0.0, 1.0), tint, -Vec3::Z, 1.0),
        ];
        gl_use_material(&self.mat_tex);
        draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: Some(tex.clone()) });
        gl_use_default_material();
    }
}
