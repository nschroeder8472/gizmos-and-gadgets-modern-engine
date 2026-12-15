//! How the game's 320x200 picture reaches the window.
//!
//! - **Smooth**: every frame is drawn at 320x200 into a render target, then
//!   scaled to the window by an edge-directed pixel-art filter in the style of Hyllian's
//!   xBR (written for this engine): for each corner of each pixel it weighs the colour
//!   differences along the two diagonals, and where an edge runs through the corner it
//!   blends in the neighbouring colour along a 45-degree, shallow or steep line,
//!   antialiased over one window pixel. Stair-stepped edges come out as clean lines and
//!   curves while flat areas and the dithering stay as they are.
//! - **Sharp** (the default): the original pixels as crisp squares, but every square gets the same size:
//!   only the window pixel on a boundary between two source pixels is blended (sharp
//!   bilinear), so text and small sprites keep their single-pixel detail. `softness`
//!   (0-1, the [ and ] keys) widens that blend up to plain bilinear filtering.
//! - **HD**: the upscaled picture pack, drawn straight to the window.
//! - **Original**: the original pixels, enlarged as hard squares.

use macroquad::prelude::*;

use crate::screen::{Screen, LOGICAL_H, LOGICAL_W};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Smooth,
    Sharp,
    Hd,
    Original,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Smooth => "smooth",
            Mode::Sharp => "sharp",
            Mode::Hd => "HD",
            Mode::Original => "original",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        match s.to_ascii_lowercase().as_str() {
            "smooth" => Some(Mode::Smooth),
            "sharp" => Some(Mode::Sharp),
            "hd" => Some(Mode::Hd),
            "original" => Some(Mode::Original),
            _ => None,
        }
    }

    /// The next mode for the H key (HD only with a pack).
    pub fn next(self, has_hd: bool) -> Mode {
        match self {
            Mode::Sharp => Mode::Smooth,
            Mode::Smooth if has_hd => Mode::Hd,
            Mode::Smooth | Mode::Hd => Mode::Original,
            Mode::Original => Mode::Sharp,
        }
    }
}

pub struct Presenter {
    pub mode: Mode,
    /// How far sharp mode's blend at pixel boundaries reaches: 0 one window pixel, 1 the
    /// whole source pixel (bilinear).
    pub softness: f32,
    target: RenderTarget,
    material: Option<Material>,
    sharp: Option<Material>,
    /// A frame is being drawn into the render target and not yet shown.
    pending: bool,
    /// Until when (in `get_time` seconds) the picture mode is shown over the game.
    note_until: f64,
}

/// How long the picture mode stays on screen after H, [ or ].
const NOTE_SECONDS: f64 = 2.0;

impl Presenter {
    pub fn new(mode: Mode, softness: f32) -> Self {
        let target = render_target(LOGICAL_W as u32, LOGICAL_H as u32);
        target.texture.set_filter(FilterMode::Nearest);
        let material = load_material(
            ShaderSource::Glsl { vertex: VERTEX, fragment: FRAGMENT },
            MaterialParams {
                uniforms: vec![UniformDesc::new("texel", UniformType::Float2), UniformDesc::new("scale", UniformType::Float1)],
                ..Default::default()
            },
        );
        if let Err(e) = &material {
            eprintln!("smooth filter unavailable: {e:?}");
        }
        let sharp = load_material(
            ShaderSource::Glsl { vertex: VERTEX, fragment: SHARP },
            MaterialParams {
                uniforms: vec![
                    UniformDesc::new("texel", UniformType::Float2),
                    UniformDesc::new("scale", UniformType::Float1),
                    UniformDesc::new("softness", UniformType::Float1),
                ],
                ..Default::default()
            },
        );
        if let Err(e) = &sharp {
            eprintln!("sharp filter unavailable: {e:?}");
        }
        let softness = softness.clamp(0.0, 1.0);
        Presenter { mode, softness, target, material: material.ok(), sharp: sharp.ok(), pending: false, note_until: 0.0 }
    }

    /// Shows the picture mode in a corner of the window for a moment.
    pub fn show_mode(&mut self) {
        self.note_until = get_time() + NOTE_SECONDS;
    }

    /// The mode for the help line, with the softness in sharp mode.
    pub fn label(&self) -> String {
        match self.mode {
            Mode::Sharp if self.softness > 0.0 => format!("sharp, soft {:.0}%", self.softness * 100.0),
            m => m.name().to_string(),
        }
    }

    /// Changes sharp mode's softness by `d` (in sharp mode only).
    pub fn soften(&mut self, d: f32) {
        if self.mode == Mode::Sharp {
            self.softness = ((self.softness + d) * 10.0).round().clamp(0.0, 10.0) / 10.0;
        }
    }

    fn shader(&self) -> Option<&Material> {
        match self.mode {
            Mode::Smooth => self.material.as_ref(),
            Mode::Sharp => self.sharp.as_ref(),
            _ => None,
        }
    }

    fn filtering(&self) -> bool {
        self.shader().is_some()
    }

    /// Starts a frame: the screen to draw it on (the render target in smooth mode).
    pub fn begin(&mut self) -> Screen {
        let window = Screen::fit();
        clear_background(BLACK);
        if !self.filtering() {
            self.pending = false;
            return window;
        }
        let mut cam = Camera2D::from_display_rect(Rect::new(0.0, 0.0, LOGICAL_W, LOGICAL_H));
        cam.render_target = Some(self.target.clone());
        set_camera(&cam);
        clear_background(BLACK);
        self.pending = true;
        Screen::logical(&window)
    }

    /// Shows the frame drawn since `begin` in the window (once; later calls do nothing),
    /// so window-space overlays and screenshots can follow.
    pub fn finish(&mut self) {
        if !self.pending {
            return;
        }
        self.pending = false;
        set_default_camera();
        let window = Screen::fit();
        clear_background(BLACK);
        if let Some(m) = self.shader() {
            m.set_uniform("texel", vec2(1.0 / LOGICAL_W, 1.0 / LOGICAL_H));
            m.set_uniform("scale", window.scale);
            if self.mode == Mode::Sharp {
                m.set_uniform("softness", self.softness);
            }
            gl_use_material(m);
        }
        draw_texture_ex(
            &self.target.texture,
            window.origin.x,
            window.origin.y,
            WHITE,
            DrawTextureParams { dest_size: Some(vec2(LOGICAL_W, LOGICAL_H) * window.scale), flip_y: FLIP_TARGET, ..Default::default() },
        );
        gl_use_default_material();
        if get_time() < self.note_until {
            self.draw_note();
        }
    }

    /// The picture mode in a small box at the bottom left of the window.
    fn draw_note(&self) {
        let text = format!("Picture: {}", self.label());
        let size = 22.0;
        let m = measure_text(&text, None, size as u16, 1.0);
        let (pad, margin) = (8.0, 12.0);
        let (w, h) = (m.width + pad * 2.0, size + pad);
        let (x, y) = (margin, screen_height() - margin - h);
        draw_rectangle(x, y, w, h, Color::new(0.0, 0.0, 0.0, 0.7));
        draw_text(&text, x + pad, y + pad / 2.0 + m.offset_y, size, WHITE);
    }
}

/// Whether the render target's rows come out upside down when drawn to the window.
const FLIP_TARGET: bool = true;

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying highp vec2 uv;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    uv = texcoord;
}
"#;

const SHARP: &str = r#"#version 100
precision highp float;
varying highp vec2 uv;
uniform sampler2D Texture;
uniform vec2 texel;
uniform float scale;
uniform float softness;

vec4 T(vec2 p) {
    return texture2D(Texture, (p + 0.5) * texel);
}

void main() {
    vec2 pos = uv / texel;
    vec2 cell = floor(pos);
    // inside a source pixel its own colour; a band (in source pixels) around each
    // boundary blends towards the neighbour, 50% right on the boundary. It is one window
    // pixel at softness 0 and the whole source pixel (bilinear) at 1.
    float band = clamp(mix(1.0 / scale, 1.0, softness), 0.001, 1.0);
    vec2 d = pos - cell - 0.5;
    vec2 range = vec2(0.5 - 0.5 * band);
    vec2 p = cell + (d - clamp(d, -range, range)) / band;
    vec2 i = floor(p);
    vec2 w = p - i;
    vec4 c = mix(mix(T(i), T(i + vec2(1.0, 0.0)), w.x), mix(T(i + vec2(0.0, 1.0)), T(i + vec2(1.0, 1.0)), w.x), w.y);
    gl_FragColor = vec4(c.rgb, 1.0);
}
"#;

const FRAGMENT: &str = r#"#version 100
precision highp float;
varying highp vec2 uv;
uniform sampler2D Texture;
uniform vec2 texel;
uniform float scale;

vec2 base;

vec4 T(float x, float y) {
    return texture2D(Texture, base + vec2(x, y) * texel);
}

// Colour difference, weighted towards brightness as the eye sees it.
float dist(vec4 a, vec4 b) {
    vec3 d = a.rgb - b.rgb;
    float y = dot(d, vec3(0.299, 0.587, 0.114));
    float u = dot(d, vec3(-0.169, -0.331, 0.5));
    float v = dot(d, vec3(0.5, -0.419, -0.081));
    return 48.0 * abs(y) + 7.0 * abs(u) + 6.0 * abs(v);
}

bool same(vec4 a, vec4 b) {
    return dist(a, b) < 0.06;
}

// How much of a window pixel lies past a line (f > 0), f measured in source pixels along a
// normal of length len.
float cover(float f, float len) {
    return clamp(f / len * scale + 0.5, 0.0, 1.0);
}

// The corner of the centre pixel E towards s (each component +-1), with f the position
// inside E mirrored so that corner is bottom right. Neighbours, mirrored the same way:
//        B  .
//     D  E  F  F4
//     G  H  I  I4
//        H5 I5
// Returns the colour to blend in and how much.
vec4 corner(vec2 s, vec2 f) {
    vec4 E = T(0.0, 0.0);
    vec4 F = T(s.x, 0.0);
    vec4 H = T(0.0, s.y);
    vec4 I = T(s.x, s.y);
    vec4 B = T(0.0, -s.y);
    vec4 D = T(-s.x, 0.0);
    vec4 C = T(s.x, -s.y);
    vec4 G = T(-s.x, s.y);
    vec4 F4 = T(2.0 * s.x, 0.0);
    vec4 I4 = T(2.0 * s.x, s.y);
    vec4 H5 = T(0.0, 2.0 * s.y);
    vec4 I5 = T(s.x, 2.0 * s.y);

    // an edge along H-F (not E-I) when the colours change less along it than across it
    float along = dist(E, C) + dist(E, G) + dist(I, F4) + dist(I, H5) + 4.0 * dist(H, F);
    float across = dist(H, D) + dist(H, I5) + dist(F, I4) + dist(F, B) + 4.0 * dist(E, I);
    if (!(along < across) || same(E, F) || same(E, H)) {
        return vec4(0.0);
    }
    // keep single pixels and straight runs as they are
    bool keep = (!same(F, B) && !same(F, C)) || (!same(H, D) && !same(H, G))
        || (same(E, I) && ((!same(F, F4) && !same(F, I4)) || (!same(H, H5) && !same(H, I5))))
        || same(E, G) || same(E, C);
    if (!keep) {
        return vec4(0.0);
    }
    bool shallow = 2.0 * dist(F, G) <= dist(H, C) && !same(E, G) && !same(D, G);
    bool steep = 2.0 * dist(H, C) <= dist(F, G) && !same(E, C) && !same(B, C);
    float a = cover(f.x + f.y - 1.5, 1.4142);
    if (shallow) {
        a = max(a, cover(0.5 * f.x + f.y - 1.0, 1.118));
    }
    if (steep) {
        a = max(a, cover(f.x + 0.5 * f.y - 1.0, 1.118));
    }
    vec4 P = dist(E, F) <= dist(E, H) ? F : H;
    return vec4(P.rgb, a);
}

void main() {
    vec2 pos = uv / texel;
    vec2 cell = floor(pos);
    vec2 fp = pos - cell;
    base = (cell + 0.5) * texel;
    vec3 col = T(0.0, 0.0).rgb;
    vec4 c = corner(vec2(1.0, 1.0), fp);
    col = mix(col, c.rgb, c.a);
    c = corner(vec2(-1.0, 1.0), vec2(1.0 - fp.x, fp.y));
    col = mix(col, c.rgb, c.a);
    c = corner(vec2(1.0, -1.0), vec2(fp.x, 1.0 - fp.y));
    col = mix(col, c.rgb, c.a);
    c = corner(vec2(-1.0, -1.0), vec2(1.0 - fp.x, 1.0 - fp.y));
    col = mix(col, c.rgb, c.a);
    gl_FragColor = vec4(col, 1.0);
}
"#;
