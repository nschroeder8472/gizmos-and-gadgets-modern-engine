//! Maps the game's 320x200 logical screen onto the window, letterboxed at 16:10.
//! All game logic works in logical pixels; only drawing knows the real resolution.

use macroquad::prelude::*;

use crate::assets::Sprite;

pub const LOGICAL_W: f32 = 320.0;
pub const LOGICAL_H: f32 = 200.0;

pub struct Screen {
    /// Drawing: window pixels per logical pixel, and where the logical screen starts.
    pub scale: f32,
    pub origin: Vec2,
    /// The same for the mouse, which always reads the window (drawing may go to a
    /// 320x200 render target instead).
    input_scale: f32,
    input_origin: Vec2,
}

impl Screen {
    pub fn fit() -> Self {
        let (w, h) = (screen_width(), screen_height());
        let scale = (w / LOGICAL_W).min(h / LOGICAL_H);
        let origin = vec2((w - LOGICAL_W * scale) / 2.0, (h - LOGICAL_H * scale) / 2.0);
        Screen { scale, origin, input_scale: scale, input_origin: origin }
    }

    /// Drawing at 320x200, one logical pixel each (a render target), with the mouse still
    /// read through the window's `window` mapping.
    pub fn logical(window: &Screen) -> Self {
        Screen { scale: 1.0, origin: Vec2::ZERO, input_scale: window.input_scale, input_origin: window.input_origin }
    }

    pub fn to_window(&self, p: Vec2) -> Vec2 {
        self.origin + p * self.scale
    }

    /// Window mouse position in logical coordinates (None outside the game area).
    pub fn mouse(&self) -> Option<Vec2> {
        let (x, y) = mouse_position();
        let p = (vec2(x, y) - self.input_origin) / self.input_scale;
        (p.x >= 0.0 && p.y >= 0.0 && p.x < LOGICAL_W && p.y < LOGICAL_H).then_some(p)
    }

    /// Draws a sprite with its top-left corner at logical position `at`.
    pub fn draw(&self, s: &Sprite, at: Vec2) {
        self.draw_tinted(s, at, WHITE);
    }

    pub fn draw_tinted(&self, s: &Sprite, at: Vec2, tint: Color) {
        self.draw_ex(s, at, tint, false);
    }

    /// Draws the part of a sprite inside `clip` (logical coordinates), as the original's
    /// clip rectangle (DS:0x1e4-0x1ea) does.
    pub fn draw_clipped(&self, s: &Sprite, at: Vec2, clip: Rect) {
        let (l, r) = (at.x.max(clip.x), (at.x + s.logical.x).min(clip.x + clip.w));
        let (t, b) = (at.y.max(clip.y), (at.y + s.logical.y).min(clip.y + clip.h));
        if r <= l || b <= t {
            return;
        }
        let k = vec2(s.texture.width() / s.logical.x, s.texture.height() / s.logical.y);
        let src = Rect::new((l - at.x) * k.x, (t - at.y) * k.y, (r - l) * k.x, (b - t) * k.y);
        let p = self.to_window(vec2(l, t));
        draw_texture_ex(&s.texture, p.x, p.y, WHITE, DrawTextureParams {
            dest_size: Some(vec2(r - l, b - t) * self.scale),
            source: Some(src),
            ..Default::default()
        });
    }

    /// Draws a sprite, optionally mirrored left-to-right.
    pub fn draw_ex(&self, s: &Sprite, at: Vec2, tint: Color, flip_x: bool) {
        let dest = s.logical * self.scale;
        draw_texture_ex(&s.texture, self.to_window(at).x, self.to_window(at).y, tint,
            DrawTextureParams { dest_size: Some(dest), flip_x, ..Default::default() });
    }
}
