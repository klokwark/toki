//! Rendering pipeline: virtual-resolution scene target, bloom chain and
//! a final post-processing composite.

pub mod balls;
pub mod cover;
pub mod draw;
pub mod icons;
pub mod shaders;
pub mod stage;

use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation};
use macroquad::prelude::*;

/// Virtual height: all layout is done in a 1080-tall coordinate space.
pub const VH: f32 = 1080.0;
/// Width of the 16:9 landscape frame (phones' stacked-column menus draw into one).
const VW_LAND: f32 = 1920.0;

/// The embedded font files (assets/fonts, licences and sources in assets/fonts/README.md).
pub mod font_files {
    macro_rules! font {
        ($p:literal) => {
            include_bytes!(concat!("../../assets/fonts/", $p)).as_slice()
        };
    }
    pub const HERO: &[u8] = font!("Exo2-ExtraBold.ttf");
    pub const HERO_B: &[u8] = font!("Exo2-Bold.ttf");
    /// Exo 2 Light: the big thin titles of the 0.4.1 menus.
    pub const LIGHT: &[u8] = font!("Exo2-Light.ttf");
    pub const UI: &[u8] = font!("Exo2-Medium.ttf");
    pub const UI_SEMI: &[u8] = font!("Exo2-SemiBold.ttf");
    pub const UI_BOLD: &[u8] = font!("Exo2-Bold.ttf");
    pub const MONO: &[u8] = font!("ShareTechMono-Regular.ttf");
    pub const ARABIC: &[u8] = font!("display/NotoSansArabic.ttf");
    pub const DISPLAY: [&[u8]; 22] = [
        font!("display/Audiowide-Regular.ttf"),
        font!("display/BowlbyOneSC-Regular.ttf"),
        font!("display/Bungee-Regular.ttf"),
        font!("display/BungeeShade-Regular.ttf"),
        font!("display/FasterOne-Regular.ttf"),
        font!("display/KronaOne-Regular.ttf"),
        font!("display/MajorMonoDisplay-Regular.ttf"),
        font!("display/Monoton-Regular.ttf"),
        font!("display/PermanentMarker-Regular.ttf"),
        font!("display/PirataOne-Regular.ttf"),
        font!("display/PressStart2P-Regular.ttf"),
        font!("display/Righteous-Regular.ttf"),
        font!("display/RubikGlitch-Regular.ttf"),
        font!("display/RubikMonoOne-Regular.ttf"),
        font!("display/RubikSprayPaint-Regular.ttf"),
        font!("display/RubikWetPaint-Regular.ttf"),
        font!("display/SedgwickAveDisplay-Regular.ttf"),
        font!("display/Shrikhand-Regular.ttf"),
        font!("display/Silkscreen-Regular.ttf"),
        font!("display/UnifrakturMaguntia-Book.ttf"),
        font!("display/VT323-Regular.ttf"),
        font!("display/ZenDots-Regular.ttf"),
    ];
    pub const GOTHIC: [&[u8]; 8] = [
        font!("gothic/UnifrakturMaguntia-Book.ttf"),
        font!("gothic/UnifrakturCook-Bold.ttf"),
        font!("gothic/PirataOne-Regular.ttf"),
        font!("gothic/GrenzeGotisch.ttf"),
        font!("gothic/NewRocker-Regular.ttf"),
        font!("gothic/Cinzel.ttf"),
        font!("gothic/Cormorant-Italic.ttf"),
        font!("gothic/IMFeENit28P.ttf"),
    ];
    /// Exo 2 Medium, SemiBold, Bold: Cyrillic (and any Latin they lack) for Chakra Petch's
    /// Medium, SemiBold, Bold.
    pub const EXT: [&[u8]; 3] = [font!("Exo2-Medium.ttf"), font!("Exo2-SemiBold.ttf"), font!("Exo2-Bold.ttf")];
    /// Exo 2 Black Italic, ExtraBold Italic: Cyrillic for Kanit Black / ExtraBold Italic.
    pub const EXT_HERO: [&[u8]; 2] = [font!("Exo2-BlackItalic.ttf"), font!("Exo2-ExtraBoldItalic.ttf")];
    /// JetBrains Mono: Cyrillic, Polish and Turkish letters for Share Tech Mono.
    pub const EXT_MONO: &[u8] = font!("JetBrainsMono-Regular.ttf");
    /// Japanese: M PLUS 1p Medium (with the regular UI text), Bold (semibold and bold), Dela
    /// Gothic One (the heavy italic headings, and kanji M PLUS 1p lacks).
    pub const JP: [&[u8]; 3] = [font!("MPLUS1p-Medium.ttf"), font!("MPLUS1p-Bold.ttf"), font!("DelaGothicOne-Regular.ttf")];
}

fn load_font(b: &[u8]) -> Font {
    let mut font = load_ttf_font_from_bytes(b).expect("embedded font");
    font.set_filter(FilterMode::Linear);
    font
}

/// The characters a font file has: a bit per Basic Multilingual Plane code point, a set for
/// the rest. Text drawing asks it for every character (see draw.rs), so it has to be quick.
pub struct Coverage {
    bmp: Vec<u64>,
    astral: std::collections::HashSet<u32>,
}

impl Coverage {
    fn of(bytes: &[u8]) -> Coverage {
        let mut c = Coverage { bmp: vec![0; 1024], astral: Default::default() };
        let Ok(face) = ttf_parser::Face::parse(bytes, 0) else {
            return c;
        };
        let Some(cmap) = face.tables().cmap else {
            return c;
        };
        for st in cmap.subtables.into_iter().filter(|s| s.is_unicode()) {
            st.codepoints(|cp| {
                if st.glyph_index(cp).is_some_and(|g| g.0 != 0) {
                    if cp < 0x10000 {
                        c.bmp[cp as usize >> 6] |= 1 << (cp & 63);
                    } else {
                        c.astral.insert(cp);
                    }
                }
            });
        }
        c
    }

    #[inline]
    pub fn has(&self, ch: char) -> bool {
        let cp = ch as u32;
        if cp < 0x10000 {
            self.bmp[cp as usize >> 6] & (1 << (cp & 63)) != 0
        } else {
            self.astral.contains(&cp)
        }
    }
}

pub struct Fonts {
    /// Kanit Black Italic: logo, judgements, big numbers, buttons.
    pub hero: Font,
    /// Kanit ExtraBold Italic.
    pub hero_b: Font,
    /// Exo 2 Light: big thin titles.
    pub light: Font,
    /// Chakra Petch Medium, SemiBold, Bold: UI text.
    pub ui: Font,
    pub ui_semi: Font,
    pub ui_bold: Font,
    /// Share Tech Mono: numbers.
    pub mono: Font,
    /// Y2K / urban display faces for visualizer lyrics (all SIL OFL / Apache).
    pub display: Vec<Font>,
    /// Arabic (Noto Sans Arabic, incl. presentation forms for reshaped text).
    pub arabic: Font,
    /// Gothic / blackletter faces for the gothic visualizer (SIL OFL), order fixed:
    /// Maguntia, Cook Bold, Pirata One, Grenze Gotisch, New Rocker, Cinzel, Cormorant It., IM Fell It.
    pub gothic: Vec<Font>,
    /// The fallbacks for characters a font lacks (`font_files::EXT`, `EXT_HERO`, `EXT_MONO`).
    pub ext: Vec<Font>,
    pub ext_hero: Vec<Font>,
    pub ext_mono: Font,
    /// Japanese (`font_files::JP`): loaded the first time a Japanese character is drawn (the
    /// glyph rasterizer prepares every glyph up front: ~60 ms and ~30 MB per face).
    jp: [std::cell::OnceCell<Font>; 3],
    /// Which characters each face has, by `draw`'s face index; filled on first use.
    cover: Vec<std::cell::OnceCell<Coverage>>,
}

impl Fonts {
    fn load() -> Fonts {
        use font_files as ff;
        let n_faces = draw::FACE_SLOTS_FIXED + ff::DISPLAY.len() + ff::GOTHIC.len();
        Fonts {
            hero: load_font(ff::HERO),
            hero_b: load_font(ff::HERO_B),
            light: load_font(ff::LIGHT),
            ui: load_font(ff::UI),
            ui_semi: load_font(ff::UI_SEMI),
            ui_bold: load_font(ff::UI_BOLD),
            mono: load_font(ff::MONO),
            display: ff::DISPLAY.iter().map(|b| load_font(b)).collect(),
            arabic: load_font(ff::ARABIC),
            gothic: ff::GOTHIC.iter().map(|b| load_font(b)).collect(),
            ext: ff::EXT.iter().map(|b| load_font(b)).collect(),
            ext_hero: ff::EXT_HERO.iter().map(|b| load_font(b)).collect(),
            ext_mono: load_font(ff::EXT_MONO),
            jp: Default::default(),
            cover: (0..n_faces).map(|_| std::cell::OnceCell::new()).collect(),
        }
    }

    /// Japanese face `i` (0 regular, 1 bold, 2 display), loading it on first use.
    pub fn jp(&self, i: usize) -> &Font {
        self.jp[i].get_or_init(|| {
            let t = std::time::Instant::now();
            let f = load_font(font_files::JP[i]);
            elog!("[gfx] Japanese font {i} loaded in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
            f
        })
    }

    /// Load the Japanese faces now (boot, a language switch) instead of on the first frame
    /// that shows Japanese.
    pub fn warm_jp(&self) {
        for i in 0..3 {
            self.jp(i);
        }
    }

    /// The characters of face slot `slot` (file `bytes`).
    pub(crate) fn coverage(&self, slot: usize, bytes: &[u8]) -> &Coverage {
        self.cover[slot].get_or_init(|| Coverage::of(bytes))
    }
}

#[derive(Clone, Copy)]
pub struct PostFx {
    pub chroma: f32,
    pub vignette: f32,
    pub grain: f32,
    pub bloom: f32,
    pub threshold: f32,
    pub glitch: f32,
    pub desat: f32,
    pub flash: Color,
    /// Shockwave ripples: (uv x, uv y, radius in screen heights, strength).
    pub ripples: [Vec4; 2],
    /// Zoom blur: (centre uv x, centre uv y, strength).
    pub zoom: Vec3,
    /// Impact frame 0..1.
    pub impact: f32,
    /// Multiplicative colour wash (rgb, amount).
    pub tint: Vec4,
    /// Glass lens: (uv x, uv y, radius in screen heights, strength).
    pub lens: Vec4,
}

impl Default for PostFx {
    fn default() -> Self {
        PostFx {
            chroma: 0.0,
            vignette: 0.42,
            grain: 0.012,
            bloom: 0.45,
            threshold: 0.68,
            glitch: 0.0,
            desat: 0.0,
            flash: Color::new(1.0, 1.0, 1.0, 0.0),
            ripples: [Vec4::ZERO; 2],
            zoom: Vec3::ZERO,
            impact: 0.0,
            tint: Vec4::ZERO,
            lens: Vec4::ZERO,
        }
    }
}

struct Targets {
    w: u32,
    h: u32,
    msaa: i32,
    scene: RenderTarget,
    bright: RenderTarget,
    qa: RenderTarget,
    qb: RenderTarget,
    ea: RenderTarget,
    eb: RenderTarget,
}

pub fn make_rt(w: u32, h: u32) -> RenderTarget {
    let rt = render_target(w.max(1), h.max(1));
    rt.texture.set_filter(FilterMode::Linear);
    rt
}

impl Targets {
    fn new(w: u32, h: u32, msaa: i32) -> Targets {
        Targets {
            w,
            h,
            msaa,
            // The world layer is multisampled (resolved automatically at the end of each pass).
            scene: render_target_ex(w.max(1), h.max(1), RenderTargetParams { sample_count: msaa.max(1), depth: true }),
            bright: make_rt(w / 2, h / 2),
            qa: make_rt(w / 4, h / 4),
            qb: make_rt(w / 4, h / 4),
            ea: make_rt(w / 8, h / 8),
            eb: make_rt(w / 8, h / 8),
        }
    }
}

pub struct Gfx {
    pub vw: f32,
    pub vh: f32,
    /// Pixels per virtual unit of the target currently being drawn.
    pub scale: f32,
    /// Physical framebuffer size.
    pub fb_w: f32,
    pub fb_h: f32,
    /// True while drawing the crisp UI layer straight to the screen.
    pub ui_pass: bool,
    /// Shifts the UI layer (menu slide transitions).
    pub ui_offset: Vec2,
    /// Max height of the bloomed world layer (perf cap); UI is always native.
    pub world_cap: f32,
    /// MSAA samples for the world layer.
    pub msaa: i32,
    /// FXAA on the world layer (in the final composite).
    pub fxaa: bool,
    targets: Targets,
    pub mat_add: Material,
    mat_bright: Material,
    mat_blur: Material,
    mat_post: Material,
    pub mat_text_grad: Material,
    pub mat_dark: Material,
    /// YUV -> RGB for background videos.
    pub mat_video: Material,
    pub tex_glow: Texture2D,
    /// Grade letters (SS S A B C D F), pre-rendered sprites (tools/grade_sprites.py), mipmapped.
    pub tex_grades: Vec<(&'static str, Texture2D)>,
    /// The mouse pointer (Kenney's Cursor Pack, CC0), 64 px; tip at [`CURSOR_TIP`].
    pub tex_cursor: Texture2D,
    pub fonts: Fonts,
    pub post: PostFx,
    pub bloom_enabled: bool,
    pub time: f32,
    /// Offset applied to the scene camera (screen shake).
    pub shake: Vec2,
    /// World camera zoom (1 = none) and roll in degrees.
    pub cam_zoom: f32,
    pub cam_rot: f32,
    /// Vertical flip of the world layer: 1 upright, -1 upside down (themes animate through 0).
    pub cam_flip: f32,
    /// Shaded sphere body (tint with colour) and its specular highlight.
    pub tex_sphere: Texture2D,
    pub tex_spec: Texture2D,
    /// The logo art (assets/logo).
    pub logo: crate::logo::LogoArt,
    /// Video export: everything renders into this fixed-size target instead of the window.
    pub capture: Option<RenderTarget>,
    /// Phones held upright on a menu: the landscape frame is drawn into `capture` and shown as
    /// two stacked columns, x 0…`.0` on top and `.0`…`.1` below, as fractions of the width
    /// (`set_split`, `present_split`, mobile::split_for).
    pub split: Option<(f32, f32)>,
    split_rt: Option<RenderTarget>,
    /// Phones: this frame's screen has a touch layout; the virtual screen is then sized like a
    /// phone (short side `mui::SHORT` units) instead of a 1080-tall desktop screen.
    pub mobile_ui: bool,
    /// Portrait (9:16) capture: virtual space 1080 wide and taller.
    pub portrait: bool,
    /// The ball sprites (assets/balls), in [`balls::KINDS`] order; drawn by [`balls::draw_ball`].
    pub tex_balls: Vec<Texture2D>,
    /// Ball sprites in the theme colour (see [`balls::draw_ball`]).
    pub mat_ball: Material,
    /// Targets of the frame rendered offscreen in the middle of another ([`Gfx::begin_offscreen`]);
    /// while that frame is drawn, the outer frame's targets wait here.
    offscreen: Option<Offscreen>,
    in_offscreen: bool,
}

/// An offscreen frame's world targets and the texture it ends up in.
struct Offscreen {
    targets: Targets,
    out: RenderTarget,
}

/// The outer frame's state while an offscreen frame is drawn (see [`Gfx::begin_offscreen`]).
pub struct OffscreenSaved {
    vw: f32,
    vh: f32,
    scale: f32,
    fb_w: f32,
    fb_h: f32,
    ui_pass: bool,
    post: PostFx,
    shake: Vec2,
    cam_zoom: f32,
    cam_rot: f32,
    cam_flip: f32,
    capture: Option<RenderTarget>,
    portrait: bool,
    mobile_ui: bool,
}

fn mat(frag: &str, uniforms: &[(&str, UniformType)], textures: &[&str], additive: bool) -> Material {
    let pipeline = if additive {
        PipelineParams {
            color_blend: Some(BlendState::new(
                Equation::Add,
                BlendFactor::Value(BlendValue::SourceAlpha),
                BlendFactor::One,
            )),
            ..Default::default()
        }
    } else {
        PipelineParams {
            color_blend: Some(BlendState::new(
                Equation::Add,
                BlendFactor::Value(BlendValue::SourceAlpha),
                BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
            )),
            ..Default::default()
        }
    };
    load_material(
        ShaderSource::Glsl { vertex: shaders::VERTEX, fragment: &shaders::frag(frag) },
        MaterialParams {
            pipeline_params: pipeline,
            uniforms: uniforms.iter().map(|(n, t)| UniformDesc::new(n, *t)).collect(),
            textures: textures.iter().map(|s| s.to_string()).collect(),
        },
    )
    .unwrap_or_else(|e| panic!("shader compile failed: {e:?}"))
}

/// Soft round glow sprite: white with a smooth alpha falloff (assets/textures/glow.png, 96 px).
pub fn glow_image(size: u16) -> Image {
    let mut img = Image::gen_image_color(size, size, Color::new(1.0, 1.0, 1.0, 0.0));
    let c = (size as f32 - 1.0) / 2.0;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - c) / c;
            let dy = (y as f32 - c) / c;
            let r = (dx * dx + dy * dy).sqrt();
            let a = (1.0 - r).max(0.0);
            let a = a * a * (0.4 + 0.6 * a);
            img.set_pixel(x as u32, y as u32, Color::new(1.0, 1.0, 1.0, a));
        }
    }
    img
}

/// Lit sphere: body (grey shading + rim) or just the specular hotspot
/// (assets/textures/sphere.png and sphere-spec.png, 128 px).
pub fn sphere_image(size: u16, spec_only: bool) -> Image {
    let mut img = Image::gen_image_color(size, size, Color::new(1.0, 1.0, 1.0, 0.0));
    let c = (size as f32 - 1.0) / 2.0;
    let l = vec3(-0.45, -0.6, 0.66).normalize();
    for y in 0..size {
        for x in 0..size {
            let px = (x as f32 - c) / c;
            let py = (y as f32 - c) / c;
            let r2 = px * px + py * py;
            if r2 > 1.0 {
                continue;
            }
            let edge = ((1.0 - r2.sqrt()) * c * 0.9).clamp(0.0, 1.0); // AA
            let n = vec3(px, py, (1.0 - r2).sqrt());
            let diff = n.dot(l).max(0.0);
            let h = (l + vec3(0.0, 0.0, 1.0)).normalize();
            let spec = n.dot(h).max(0.0).powf(38.0);
            let rim = (1.0 - n.z).powf(2.5);
            let col = if spec_only {
                Color::new(1.0, 1.0, 1.0, (spec * 1.2 + rim * 0.25).min(1.0) * edge)
            } else {
                let v = (0.28 + 0.62 * diff + 0.55 * rim).min(1.0);
                Color::new(v, v, v, edge)
            };
            img.set_pixel(x as u32, y as u32, col);
        }
    }
    img
}

/// The generated UI textures, shipped as PNGs in assets/textures (made by `--export-assets`).
pub const TEXTURE_FILES: [(&str, &[u8]); 3] = [
    ("glow.png", include_bytes!("../../assets/textures/glow.png")),
    ("sphere.png", include_bytes!("../../assets/textures/sphere.png")),
    ("sphere-spec.png", include_bytes!("../../assets/textures/sphere-spec.png")),
];

/// What each file in [`TEXTURE_FILES`] is rendered from.
pub fn texture_images() -> [Image; 3] {
    [glow_image(96), sphere_image(128, false), sphere_image(128, true)]
}

/// The grade sprites (assets/grades, rendered by tools/grade_sprites.py).
pub const GRADE_FILES: [(&str, &[u8]); 7] = [
    ("SS", include_bytes!("../../assets/grades/SS.png")),
    ("S", include_bytes!("../../assets/grades/S.png")),
    ("A", include_bytes!("../../assets/grades/A.png")),
    ("B", include_bytes!("../../assets/grades/B.png")),
    ("C", include_bytes!("../../assets/grades/C.png")),
    ("D", include_bytes!("../../assets/grades/D.png")),
    ("F", include_bytes!("../../assets/grades/F.png")),
];

/// A PNG as a texture with mipmaps: stays smooth drawn far smaller than it was made.
/// Where the pointer's tip is in `assets/cursor/pointer.png` (pixels).
pub const CURSOR_TIP: Vec2 = vec2(7.0, 7.0);

/// An image (PNG or JPEG bytes) as a texture with mipmaps: stays crisp drawn far smaller.
pub fn mipmapped_png(bytes: &[u8]) -> Texture2D {
    use macroquad::miniquad::{FilterMode as MqFilter, MipmapFilterMode, TextureFormat, TextureKind, TextureParams, TextureWrap};
    let img = image::load_from_memory(bytes).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 0])));
    let (w, h) = img.dimensions();
    let ctx = unsafe { get_internal_gl() }.quad_context;
    let t = ctx.new_texture_from_data_and_format(
        img.as_raw(),
        TextureParams {
            kind: TextureKind::Texture2D,
            format: TextureFormat::RGBA8,
            wrap: TextureWrap::Clamp,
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
    Texture2D::from_miniquad_texture(t)
}

fn png_texture(bytes: &[u8]) -> Texture2D {
    let t = Texture2D::from_file_with_format(bytes, Some(ImageFormat::Png));
    t.set_filter(FilterMode::Linear);
    t
}

/// Camera that maps a (w x h, y-down) space onto a render target.
pub fn rt_cam(rt: &RenderTarget, w: f32, h: f32) -> Camera2D {
    Camera2D {
        target: vec2(w / 2.0, h / 2.0),
        zoom: vec2(2.0 / w, 2.0 / h),
        render_target: Some(rt.clone()),
        ..Default::default()
    }
}

/// Camera mapping the unit square onto a render target (for full-screen passes).
fn unit_cam(rt: &RenderTarget) -> Camera2D {
    Camera2D {
        target: vec2(0.5, 0.5),
        zoom: vec2(2.0, 2.0),
        render_target: Some(rt.clone()),
        ..Default::default()
    }
}

fn blit(tex: &Texture2D) {
    draw_texture_ex(tex, 0.0, 0.0, WHITE, DrawTextureParams { dest_size: Some(vec2(1.0, 1.0)), ..Default::default() });
}

impl Gfx {
    pub fn new() -> Gfx {
        // The logo art is the biggest image: decode it while the shaders compile.
        let logo_art = crate::logo::decode_embedded_async();
        let (pw, ph) = Self::physical_size();
        let world_cap = 1080.0;
        let (w, h) = Self::world_size(pw, ph, world_cap);
        let msaa = 1;
        let targets = Targets::new(w, h, msaa);
        let f1 = UniformType::Float1;
        let f4 = UniformType::Float4;
        let f2 = UniformType::Float2;
        let mat_add = mat(shaders::ADD, &[], &[], true);
        let mat_bright = mat(shaders::BRIGHT, &[("threshold", f1)], &[], false);
        let mat_blur = mat(shaders::BLUR, &[("dir", f2)], &[], false);
        let mat_post = mat(
            shaders::POST,
            &[
                ("time", f1),
                ("chroma", f1),
                ("vignette", f1),
                ("grain", f1),
                ("bloom_amt", f1),
                ("glitch", f1),
                ("desat", f1),
                ("flash", f4),
                ("resolution", f2),
                ("fxaa", f1),
                ("ripple0", f4),
                ("ripple1", f4),
                ("zoomblur", UniformType::Float3),
                ("impact", f1),
                ("tint", f4),
                ("lens", f4),
            ],
            &["bloom1", "bloom2"],
            false,
        );
        let mat_text_grad = mat(
            shaders::TEXT_GRAD,
            &[("c_top", f4), ("c_bot", f4), ("yrange", f2), ("xrange", f2), ("rainbow", f1)],
            &[],
            false,
        );
        let mat_dark = mat(shaders::DARK, &[("l0", f4), ("l1", f4), ("amount", f1)], &[], false);
        let mat_video = mat(crate::video::SHADER, &[("dim", f1), ("tint", f4), ("bt709", f1)], &["tex_u", "tex_v"], false);
        let mut g = Gfx {
            vw: VH * 16.0 / 9.0,
            vh: VH,
            scale: 1.0,
            fb_w: pw as f32,
            fb_h: ph as f32,
            ui_pass: false,
            ui_offset: Vec2::ZERO,
            world_cap,
            msaa,
            fxaa: true,
            targets,
            mat_add,
            mat_bright,
            mat_blur,
            mat_post,
            mat_text_grad,
            mat_dark,
            mat_video,
            tex_glow: png_texture(TEXTURE_FILES[0].1),
            tex_grades: GRADE_FILES.iter().map(|(g, b)| (*g, mipmapped_png(b))).collect(),
            tex_cursor: mipmapped_png(include_bytes!("../../assets/cursor/pointer.png")),
            fonts: Fonts::load(),
            post: PostFx::default(),
            bloom_enabled: true,
            time: 0.0,
            shake: Vec2::ZERO,
            cam_zoom: 1.0,
            cam_rot: 0.0,
            cam_flip: 1.0,
            tex_sphere: png_texture(TEXTURE_FILES[1].1),
            tex_spec: png_texture(TEXTURE_FILES[2].1),
            logo: crate::logo::LogoArt::upload(logo_art.join().expect("logo art")),
            capture: None,
            split: None,
            split_rt: None,
            mobile_ui: false,
            portrait: false,
            tex_balls: balls::FILES.iter().map(|(_, b)| mipmapped_png(b)).collect(),
            mat_ball: mat(balls::SHADER, &[], &[], false),
            offscreen: None,
            in_offscreen: false,
        };
        g.update_dims();
        g
    }

    fn physical_size() -> (u32, u32) {
        let dpi = screen_dpi_scale();
        ((screen_width() * dpi).round().max(64.0) as u32, (screen_height() * dpi).round().max(64.0) as u32)
    }

    fn world_size(pw: u32, ph: u32, cap: f32) -> (u32, u32) {
        let k = (cap / ph as f32).min(1.0);
        (((pw as f32) * k).round() as u32, ((ph as f32) * k).round() as u32)
    }

    fn update_dims(&mut self) {
        let (w, h) = (self.fb_w, self.fb_h);
        if self.mobile_ui {
            let short = crate::scenes::mui::SHORT;
            if h > w {
                self.vw = short;
                self.vh = short * h / w;
            } else {
                self.vh = short;
                self.vw = short * w / h;
            }
        } else if self.portrait {
            // 9:16 capture: 1080 wide, taller virtual screen
            self.vw = VH;
            self.vh = VH * h / w;
        } else {
            // At least 1920 x 1080 virtual units: a 16:9 screen gets exactly that, a wider one
            // more width, a taller one (16:10 laptops) more height, so every layout keeps the
            // room it was designed with and looks the same on a 13" laptop as on a big monitor.
            let aspect = (w / h).max(0.5);
            if aspect >= 16.0 / 9.0 {
                self.vh = VH;
                self.vw = VH * aspect;
            } else {
                self.vh = (1920.0 / aspect).min(1536.0);
                self.vw = self.vh * aspect;
            }
        }
        self.scale = self.targets.h as f32 / self.vh;
        draw::set_px(1.0 / self.scale);
    }

    /// Convert window (logical) mouse coordinates to virtual coordinates.
    pub fn mouse(&self) -> Vec2 {
        let (mx, my) = mouse_position();
        if let Some(sp) = self.split {
            // Stacked columns: back to the landscape frame's coordinates.
            let m = vec2(mx, my);
            for (dst, x0, k) in self.split_dest(sp) {
                if dst.contains(m) {
                    return (m - dst.point()) / k + vec2(x0 * self.vw, 0.0);
                }
            }
            return vec2(-1.0e5, -1.0e5);
        }
        vec2(mx / screen_width() * self.vw, my / screen_height() * self.vh)
    }

    /// Phones: show this frame as two stacked columns (`Some(split fraction)`) or not. Call
    /// before `begin_scene`. The frame is drawn landscape (16:9) into an offscreen target sized
    /// so the columns show at about one screen pixel per pixel.
    pub fn set_split(&mut self, sp: Option<(f32, f32)>) {
        let Some((f, end)) = sp else {
            if self.split.take().is_some() {
                self.capture = None;
            }
            return;
        };
        // Resolution: about one window pixel per frame pixel at the columns' scale.
        let dpi = screen_dpi_scale();
        let (sw, sh) = (screen_width() * dpi, screen_height() * dpi);
        let wide = f.max(end - f).max(0.1) * VW_LAND;
        let k = (sw / wide).min(sh / (2.0 * VH)).clamp(0.3, 2.5);
        let (tw, th) = ((VW_LAND * k).round() as u32, (VH * k).round() as u32);
        if self.split_rt.as_ref().map(|t| (t.texture.width() as u32, t.texture.height() as u32)) != Some((tw, th)) {
            let rt = render_target(tw.max(16), th.max(9));
            rt.texture.set_filter(FilterMode::Linear);
            self.split_rt = Some(rt);
        }
        self.capture = self.split_rt.clone();
        self.split = Some((f, end));
        self.portrait = false;
    }

    /// The two columns: where each goes in the window (logical pixels), where it starts in the
    /// frame (fraction of the width) and its scale. One scale for both (the wider column fills
    /// the window's width), so text is the same size top and bottom.
    fn split_dest(&self, (f, end): (f32, f32)) -> [(Rect, f32, f32); 2] {
        let (sw, sh) = (screen_width(), screen_height());
        let (wa, wb) = (f * self.vw, (end - f) * self.vw);
        let k = (sw / wa.max(wb)).min(sh / (2.0 * self.vh));
        let y0 = (sh - 2.0 * self.vh * k) / 2.0;
        [
            (Rect::new((sw - wa * k) / 2.0, y0, wa * k, self.vh * k), 0.0, k),
            (Rect::new((sw - wb * k) / 2.0, y0 + self.vh * k, wb * k, self.vh * k), f, k),
        ]
    }

    /// Draw the frame from `capture` to the window as the two stacked columns.
    pub fn present_split(&self) {
        let (Some(sp), Some(cap)) = (self.split, &self.capture) else { return };
        set_default_camera();
        clear_background(BLACK);
        let (tw, th) = (cap.texture.width(), cap.texture.height());
        let ends = [sp.0, sp.1];
        for (i, (dst, x0, _)) in self.split_dest(sp).into_iter().enumerate() {
            let src = Rect::new(x0 * tw, 0.0, (ends[i] - x0) * tw, th);
            draw_texture_ex(&cap.texture, dst.x, dst.y, WHITE, DrawTextureParams { dest_size: Some(dst.size()), source: Some(src), ..Default::default() });
        }
    }

    fn scene_cam(&self) -> Camera2D {
        let mut c = rt_cam(&self.targets.scene, self.vw, self.vh);
        c.target -= self.shake;
        c.zoom *= self.cam_zoom;
        c.zoom.y *= if self.cam_flip.abs() < 0.02 { 0.02f32.copysign(self.cam_flip) } else { self.cam_flip };
        c.rotation = self.cam_rot;
        c
    }

    /// Where a world-layer point lands on screen (virtual units), through the full scene camera
    /// (shake, zoom, roll, flip).
    fn world_screen(&self, p: Vec2) -> Vec2 {
        use macroquad::camera::Camera;
        let n = self.scene_cam().matrix().transform_point3(vec3(p.x, p.y, 0.0));
        vec2(self.vw / 2.0 + n.x * self.vw / 2.0, self.vh / 2.0 + n.y * self.vh / 2.0)
    }

    /// Size of the scene target in pixels.
    pub fn scene_size(&self) -> (f32, f32) {
        (self.targets.w as f32, self.targets.h as f32)
    }

    /// Where a world-layer point ends up on screen (approx., ignores roll).
    pub fn world_to_ui(&self, p: Vec2) -> Vec2 {
        let c = vec2(self.vw / 2.0, self.vh / 2.0);
        c + (p + self.shake - c) * self.cam_zoom
    }

    fn phys(&self) -> (u32, u32) {
        match &self.capture {
            Some(c) => (c.texture.width() as u32, c.texture.height() as u32),
            None => Self::physical_size(),
        }
    }

    pub fn begin_scene(&mut self, time: f32) {
        self.time = time;
        let (pw, ph) = self.phys();
        self.fb_w = pw as f32;
        self.fb_h = ph as f32;
        let (w, h) = Self::world_size(pw, ph, self.world_cap);
        if w != self.targets.w || h != self.targets.h || self.msaa != self.targets.msaa {
            self.targets = Targets::new(w, h, self.msaa);
        }
        // Phones turn: portrait gets the 9:16 layout (the same one the Shorts capture uses).
        if crate::mobile::active() && self.capture.is_none() {
            self.portrait = ph > pw && !self.mobile_ui;
        }
        self.update_dims();
        self.ui_pass = false;
        self.scale = self.targets.h as f32 / self.vh;
        draw::set_px(1.0 / self.scale);
        set_camera(&self.scene_cam());
        clear_background(BLACK);
    }

    /// Switch to the crisp UI layer: drawn straight to the screen at native resolution.
    pub fn begin_ui(&mut self) {
        gl_use_default_material();
        self.ui_pass = true;
        self.scale = self.fb_h / self.vh;
        draw::set_px(1.0 / self.scale);
        set_camera(&self.ui_cam());
    }

    fn ui_cam(&self) -> Camera2D {
        Camera2D {
            target: vec2(self.vw / 2.0, self.vh / 2.0) - self.ui_offset,
            zoom: vec2(2.0 / self.vw, 2.0 / self.vh),
            render_target: self.capture.clone(),
            ..Default::default()
        }
    }

    /// Re-activate the current pass camera (after rendering into an offscreen target).
    pub fn resume_scene(&self) {
        if self.ui_pass {
            set_camera(&self.ui_cam());
        } else {
            set_camera(&self.scene_cam());
        }
    }

    /// The scene camera without the lane's roll and flip (zoom and shake kept): for theme
    /// layers that stay upright while the lane turns (backdrop, lyrics, overlays).
    pub fn upright_scene(&self) {
        let mut c = rt_cam(&self.targets.scene, self.vw, self.vh);
        c.target -= self.shake;
        c.zoom *= self.cam_zoom;
        set_camera(&c);
    }

    /// Scene camera for a theme's fake game UI: the full shake and the zoom punches, but not
    /// the base zoom or the roll, so it moves with the music and still stays in frame.
    pub fn punch_scene(&self) {
        let mut c = rt_cam(&self.targets.scene, self.vw, self.vh);
        c.target -= self.shake;
        c.zoom *= 1.0 + ((self.cam_zoom - 1.03) * 0.6).clamp(-0.02, 0.05);
        set_camera(&c);
    }

    /// A lane point (drawn with the turning camera) in upright-camera coordinates.
    pub fn lane_to_upright(&self, p: Vec2) -> Vec2 {
        let c = vec2(self.vw / 2.0, self.vh / 2.0);
        let s = self.world_screen(p);
        c + (s - c) / self.cam_zoom - self.shake
    }

    pub fn end_scene(&mut self) {
        gl_use_default_material();
        let t = &self.targets;
        let bloom_on = self.bloom_enabled && self.post.bloom > 0.0;
        if bloom_on {
            set_camera(&unit_cam(&t.bright));
            gl_use_material(&self.mat_bright);
            self.mat_bright.set_uniform("threshold", self.post.threshold);
            blit(&t.scene.texture);

            gl_use_material(&self.mat_blur);
            let pass = |src: &RenderTarget, dst: &RenderTarget, horizontal: bool, m: &Material| {
                set_camera(&unit_cam(dst));
                let (sw, sh) = (src.texture.width(), src.texture.height());
                let d = if horizontal { vec2(1.0 / sw, 0.0) } else { vec2(0.0, 1.0 / sh) };
                m.set_uniform("dir", d);
                blit(&src.texture);
            };
            pass(&t.bright, &t.qa, true, &self.mat_blur);
            pass(&t.qa, &t.qb, false, &self.mat_blur);
            pass(&t.qb, &t.ea, true, &self.mat_blur);
            pass(&t.ea, &t.eb, false, &self.mat_blur);
            pass(&t.eb, &t.ea, true, &self.mat_blur);
            pass(&t.ea, &t.eb, false, &self.mat_blur);
        }

        if let Some(cap) = &self.capture {
            let (w, h) = (cap.texture.width(), cap.texture.height());
            set_camera(&Camera2D { target: vec2(w / 2.0, h / 2.0), zoom: vec2(2.0 / w, 2.0 / h), render_target: Some(cap.clone()), ..Default::default() });
        } else {
            set_default_camera();
        }
        clear_background(BLACK);
        let m = &self.mat_post;
        gl_use_material(m);
        m.set_uniform("time", self.time);
        m.set_uniform("chroma", self.post.chroma);
        m.set_uniform("vignette", self.post.vignette);
        m.set_uniform("grain", self.post.grain);
        m.set_uniform("bloom_amt", if bloom_on { self.post.bloom } else { 0.0 });
        m.set_uniform("glitch", self.post.glitch);
        m.set_uniform("desat", self.post.desat);
        let f = self.post.flash;
        m.set_uniform("flash", vec4(f.r, f.g, f.b, f.a));
        m.set_uniform("resolution", vec2(t.w as f32, t.h as f32));
        m.set_uniform("fxaa", if self.fxaa { 1.0f32 } else { 0.0 });
        m.set_uniform("ripple0", self.post.ripples[0]);
        m.set_uniform("ripple1", self.post.ripples[1]);
        m.set_uniform("zoomblur", self.post.zoom);
        m.set_uniform("impact", self.post.impact);
        m.set_uniform("tint", self.post.tint);
        m.set_uniform("lens", self.post.lens);
        m.set_texture("bloom1", t.qb.texture.clone());
        m.set_texture("bloom2", t.eb.texture.clone());
        let dest = match &self.capture {
            Some(c) => vec2(c.texture.width(), c.texture.height()),
            None => vec2(screen_width(), screen_height()),
        };
        draw_texture_ex(&t.scene.texture, 0.0, 0.0, WHITE, DrawTextureParams { dest_size: Some(dest), ..Default::default() });
        gl_use_default_material();
    }

    /// Start drawing a whole frame offscreen, in the middle of another one (the Studio's game
    /// preview): a world layer of `px` pixels (capped like the window's, with its bloom and post
    /// pass) and a UI layer, composed into a texture of exactly `px` pixels. The virtual space is
    /// `virt` units whatever the pixel size. Then draw the world layer (as a scene's `draw_bg`),
    /// call [`Gfx::end_scene`], [`Gfx::begin_ui`], draw the UI layer, and finish with
    /// [`Gfx::end_offscreen`]: it puts the outer frame back exactly as it was (targets, camera,
    /// sizes, post and camera settings) and returns the texture. The targets are kept for the
    /// next call and made again only when `px` changes. Not nestable.
    pub fn begin_offscreen(&mut self, px: (u32, u32), virt: Vec2) -> OffscreenSaved {
        assert!(!self.in_offscreen, "offscreen frames don't nest");
        gl_use_default_material();
        let saved = OffscreenSaved {
            vw: self.vw,
            vh: self.vh,
            scale: self.scale,
            fb_w: self.fb_w,
            fb_h: self.fb_h,
            ui_pass: self.ui_pass,
            post: self.post,
            shake: self.shake,
            cam_zoom: self.cam_zoom,
            cam_rot: self.cam_rot,
            cam_flip: self.cam_flip,
            capture: self.capture.take(),
            portrait: self.portrait,
            mobile_ui: self.mobile_ui,
        };
        let px = (px.0.max(1), px.1.max(1));
        let (w, h) = Self::world_size(px.0, px.1, self.world_cap);
        let mut off = match self.offscreen.take() {
            Some(o) if (o.targets.w, o.targets.h, o.targets.msaa) == (w, h, self.msaa) && (o.out.texture.width() as u32, o.out.texture.height() as u32) == px => o,
            _ => Offscreen { targets: Targets::new(w, h, self.msaa), out: make_rt(px.0, px.1) },
        };
        std::mem::swap(&mut self.targets, &mut off.targets);
        self.capture = Some(off.out.clone());
        self.offscreen = Some(off);
        self.in_offscreen = true;
        self.vw = virt.x;
        self.vh = virt.y;
        self.fb_w = px.0 as f32;
        self.fb_h = px.1 as f32;
        self.ui_pass = false;
        self.portrait = false;
        self.mobile_ui = false;
        self.scale = self.targets.h as f32 / self.vh;
        draw::set_px(1.0 / self.scale);
        self.post = PostFx::default();
        self.shake = Vec2::ZERO;
        self.cam_zoom = 1.0;
        self.cam_rot = 0.0;
        self.cam_flip = 1.0;
        set_camera(&self.scene_cam());
        clear_background(BLACK);
        saved
    }

    /// Finish the offscreen frame ([`Gfx::begin_offscreen`]): back to the outer frame, its
    /// camera active again. Returns the frame's texture (valid until the next offscreen frame).
    pub fn end_offscreen(&mut self, saved: OffscreenSaved) -> Texture2D {
        gl_use_default_material();
        let tex = self.capture.as_ref().map(|c| c.texture.clone()).expect("begin_offscreen first");
        if let Some(off) = self.offscreen.as_mut() {
            std::mem::swap(&mut self.targets, &mut off.targets);
        }
        self.in_offscreen = false;
        let s = saved;
        (self.vw, self.vh, self.scale, self.fb_w, self.fb_h, self.ui_pass) = (s.vw, s.vh, s.scale, s.fb_w, s.fb_h, s.ui_pass);
        (self.post, self.shake, self.cam_zoom, self.cam_rot, self.cam_flip) = (s.post, s.shake, s.cam_zoom, s.cam_rot, s.cam_flip);
        (self.capture, self.portrait, self.mobile_ui) = (s.capture, s.portrait, s.mobile_ui);
        draw::set_px(1.0 / self.scale);
        self.resume_scene();
        tex
    }

    pub fn additive(&self, on: bool) {
        if on {
            gl_use_material(&self.mat_add);
        } else {
            gl_use_default_material();
        }
    }

    /// Post-pass uv (0..1, y down) of a world-layer point.
    pub fn world_uv(&self, p: Vec2) -> Vec2 {
        let s = self.world_screen(p);
        vec2(s.x / self.vw, s.y / self.vh)
    }

    /// gl_FragCoord position of a world-layer point (includes shake and camera zoom).
    pub fn world_frag(&self, p: Vec2) -> Vec2 {
        self.world_screen(p) * self.scale
    }

    /// Darken the world layer except around up to two lights: (world pos, radius, intensity).
    pub fn darkness(&self, amount: f32, lights: [Option<(Vec2, f32, f32)>; 2]) {
        let m = &self.mat_dark;
        gl_use_material(m);
        let to_u = |l: Option<(Vec2, f32, f32)>| match l {
            Some((p, r, i)) => {
                let f = self.world_frag(p);
                vec4(f.x, f.y, r * self.cam_zoom * self.scale, i)
            }
            None => vec4(0.0, 0.0, 0.0, 0.0),
        };
        m.set_uniform("l0", to_u(lights[0]));
        m.set_uniform("l1", to_u(lights[1]));
        m.set_uniform("amount", amount);
        draw_rectangle(-400.0, -400.0, self.vw + 800.0, self.vh + 800.0, WHITE);
        gl_use_default_material();
    }

    /// Pixel y (gl_FragCoord space) of a virtual y in the current pass.
    pub fn frag_y(&self, vy: f32) -> f32 {
        if self.ui_pass && self.capture.is_some() {
            vy * self.scale
        } else if self.ui_pass {
            (self.vh - vy) * self.scale
        } else {
            (vy + self.shake.y) * self.scale
        }
    }
    pub fn frag_x(&self, vx: f32) -> f32 {
        if self.ui_pass {
            vx * self.scale
        } else {
            (vx + self.shake.x) * self.scale
        }
    }

    /// Save the current back buffer as PNG (debug / QA).
    pub fn screenshot(&self, path: &str) {
        get_screen_data().export_png(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// assets/textures/*.png are the generated images (±1 for other platforms' float maths).
    #[test]
    fn shipped_textures_match_generators() {
        for ((name, bytes), made) in TEXTURE_FILES.iter().zip(texture_images()) {
            let file = Image::from_file_with_format(bytes, Some(ImageFormat::Png)).unwrap();
            assert_eq!((file.width, file.height), (made.width, made.height), "{name} size");
            let diff = file.bytes.iter().zip(&made.bytes).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            assert!(diff <= 1, "{name} differs from its generator by {diff}: re-run toki --export-assets assets");
        }
    }

    /// The logo images have the layout logo.rs draws them with.
    #[test]
    fn logo_art_has_the_expected_layout() {
        for (sheet, img) in crate::logo::SHEETS.iter().zip(crate::logo::decode(crate::logo::EMBEDDED)) {
            assert_eq!((img.width as u32, img.height as u32), sheet.px_size(), "{}", sheet.file);
            assert!(img.width % 16 == 0 && img.height % 16 == 0, "{}: mip levels must halve exactly", sheet.file);
        }
    }
}
