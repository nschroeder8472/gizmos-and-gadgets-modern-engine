//! Text drawing with the game's bitmap fonts.
//!
//! Glyphs are 1-bit masks drawn in one palette colour. In HD mode each mask is enlarged
//! 4x with two Scale2x passes and drawn with linear filtering, which keeps the original
//! letter shapes but smooths the stair-steps.

use std::collections::HashMap;

use macroquad::prelude::*;
use tlc::{Font, ResourceId};

use crate::assets::Assets;
use crate::screen::Screen;

/// Resources of font 0 and font 1, as `2b16:021c` loads them.
const FONT_IDS: [u16; 2] = [0x0009, 0x000a];

pub struct Text {
    pub fonts: Vec<Font>,
    cache: HashMap<(usize, u8, bool), Texture2D>,
}

fn scale2x(src: &[bool], w: usize, h: usize) -> Vec<bool> {
    let at = |x: isize, y: isize| -> bool {
        let x = x.clamp(0, w as isize - 1) as usize;
        let y = y.clamp(0, h as isize - 1) as usize;
        src[y * w + x]
    };
    let mut out = vec![false; w * h * 4];
    for y in 0..h as isize {
        for x in 0..w as isize {
            let (b, d, e, f, hh) = (at(x, y - 1), at(x - 1, y), at(x, y), at(x + 1, y), at(x, y + 1));
            let (mut e0, mut e1, mut e2, mut e3) = (e, e, e, e);
            if b != hh && d != f {
                if d == b {
                    e0 = d;
                }
                if b == f {
                    e1 = f;
                }
                if d == hh {
                    e2 = d;
                }
                if hh == f {
                    e3 = f;
                }
            }
            let (ox, oy, ow) = (x as usize * 2, y as usize * 2, w * 2);
            out[oy * ow + ox] = e0;
            out[oy * ow + ox + 1] = e1;
            out[(oy + 1) * ow + ox] = e2;
            out[(oy + 1) * ow + ox + 1] = e3;
        }
    }
    out
}

impl Text {
    pub fn load(assets: &Assets) -> Self {
        let fonts = FONT_IDS
            .iter()
            .filter_map(|&id| assets.res.get(ResourceId(id)).ok().and_then(|r| Font::parse(&r.data).ok()))
            .collect();
        Text { fonts, cache: HashMap::new() }
    }

    fn glyph_texture(&mut self, font: usize, c: u8, hd: bool) -> Option<Texture2D> {
        if let Some(t) = self.cache.get(&(font, c, hd)) {
            return Some(t.clone());
        }
        let g = self.fonts.get(font)?.glyph(c)?;
        let (mut w, mut h, mut bits) = (g.bitmap_w as usize, g.bitmap_h as usize, g.bits.clone());
        if w == 0 || h == 0 {
            return None;
        }
        if hd {
            for _ in 0..2 {
                bits = scale2x(&bits, w, h);
                w *= 2;
                h *= 2;
            }
        }
        let rgba: Vec<u8> = bits.iter().flat_map(|&b| [255, 255, 255, if b { 255 } else { 0 }]).collect();
        let t = Texture2D::from_rgba8(w as u16, h as u16, &rgba);
        t.set_filter(if hd { FilterMode::Linear } else { FilterMode::Nearest });
        self.cache.insert((font, c, hd), t.clone());
        Some(t)
    }

    /// Draws one line at logical (x, y) like `2b16:029c`; `spacing` overrides the font's.
    /// Returns the advance.
    pub fn draw_line(&mut self, scr: &Screen, hd: bool, font: usize, x: f32, y: f32, s: &[u8], color: Color, spacing: Option<i16>) -> f32 {
        let Some(f) = self.fonts.get(font) else { return 0.0 };
        let sp = spacing.unwrap_or(f.spacing) as f32;
        let mut cx = x;
        let items: Vec<(u8, f32, f32, f32, f32, f32)> = s
            .iter()
            .map(|&c| match (c, f.glyph(c)) {
                (b' ', _) => (c, 0.0, 0.0, 0.0, tlc::font::SPACE_ADVANCE as f32, 0.0),
                (_, Some(g)) => (c, g.y_offset as f32, g.bitmap_w as f32, g.bitmap_h as f32, g.width as f32 + sp, 1.0),
                _ => (c, 0.0, 0.0, 0.0, 0.0, 0.0),
            })
            .collect();
        for (c, yo, w, h, adv, draw) in items {
            if draw > 0.0 {
                if let Some(t) = self.glyph_texture(font, c, hd) {
                    let p = scr.to_window(vec2(cx, y + yo));
                    draw_texture_ex(&t, p.x, p.y, color, DrawTextureParams { dest_size: Some(vec2(w, h) * scr.scale), ..Default::default() });
                }
            }
            cx += adv;
        }
        cx - x
    }

    pub fn width(&self, font: usize, s: &[u8], spacing: Option<i16>) -> f32 {
        let Some(f) = self.fonts.get(font) else { return 0.0 };
        let sp = spacing.unwrap_or(f.spacing);
        s.iter()
            .map(|&c| if c == b' ' { tlc::font::SPACE_ADVANCE } else { f.glyph(c).map(|g| g.width + sp).unwrap_or(0) })
            .sum::<i16>() as f32
    }
}
