//! Bitmap fonts (`F` records starting `fnt\x1a`), loaded by `2b16:0000`.
//!
//! ```text
//! 0x00 "fnt\x1a"
//! 0x04 u16 flags   bit 0 set: glyphs are 1-bit bitmaps (drawn by 1399:0541), else LPX pictures
//! 0x06 u16 count   number of character codes
//! 0x08 u16 height
//! 0x0a u16 spacing extra advance after each glyph
//! 0x0c per code: i16 y_offset, i16 width; if width != 0: u16 len, then len bytes of glyph
//! ```
//! A 1-bit glyph is `u8 full_bytes, u8 extra_bits, u16 rows`, then per row `full_bytes`
//! bytes plus one more if `extra_bits > 0`, least significant bit leftmost.

use crate::{u16le, Error};

#[derive(Clone, Debug)]
pub struct Glyph {
    pub y_offset: i16,
    /// Advance width (before the font's spacing).
    pub width: i16,
    pub bitmap_w: u16,
    pub bitmap_h: u16,
    /// Row-major coverage, `bitmap_w * bitmap_h`.
    pub bits: Vec<bool>,
}

#[derive(Clone, Debug)]
pub struct Font {
    pub height: i16,
    pub spacing: i16,
    pub glyphs: Vec<Option<Glyph>>,
}

/// Advance of a space character, hard-coded in the text routines.
pub const SPACE_ADVANCE: i16 = 3;

impl Font {
    pub fn parse(d: &[u8]) -> Result<Self, Error> {
        if d.get(0..4) != Some(b"fnt\x1a") {
            return Err(Error::Corrupt("font: bad magic"));
        }
        let flags = u16le(d, 4)?;
        if flags & 1 == 0 {
            return Err(Error::Corrupt("font: picture glyphs not supported"));
        }
        let count = u16le(d, 6)? as usize;
        let height = u16le(d, 8)? as i16;
        let spacing = u16le(d, 10)? as i16;
        let mut o = 12;
        let mut glyphs = Vec::with_capacity(count);
        for _ in 0..count {
            let y_offset = u16le(d, o)? as i16;
            let width = u16le(d, o + 2)? as i16;
            o += 4;
            if width == 0 {
                glyphs.push(None);
                continue;
            }
            let len = u16le(d, o)? as usize;
            let g = d.get(o + 2..o + 2 + len).ok_or(Error::Corrupt("font: glyph past end"))?;
            o += 2 + len;
            let (full, extra) = (*g.first().unwrap_or(&0) as usize, *g.get(1).unwrap_or(&0) as usize);
            let rows = u16le(g, 2)? as usize;
            let stride = full + (extra > 0) as usize;
            let w = full * 8 + extra;
            let mut bits = vec![false; w * rows];
            for r in 0..rows {
                for x in 0..w {
                    let byte = *g.get(4 + r * stride + x / 8).ok_or(Error::Corrupt("font: bitmap past end"))?;
                    bits[r * w + x] = byte >> (x % 8) & 1 != 0;
                }
            }
            glyphs.push(Some(Glyph { y_offset, width, bitmap_w: w as u16, bitmap_h: rows as u16, bits }));
        }
        Ok(Font { height, spacing, glyphs })
    }

    pub fn glyph(&self, c: u8) -> Option<&Glyph> {
        self.glyphs.get(c as usize).and_then(|g| g.as_ref())
    }

    /// Advance of one character as the original measures it (`2b16:03ea`).
    pub fn advance(&self, c: u8) -> i16 {
        if c == b' ' {
            return SPACE_ADVANCE;
        }
        self.glyph(c).map(|g| g.width + self.spacing).unwrap_or(0)
    }

    pub fn width(&self, s: &[u8]) -> i16 {
        s.iter().map(|&c| self.advance(c)).sum()
    }

    /// Distance between wrapped lines (`2b16:0418`).
    pub fn line_height(&self) -> i16 {
        self.height + 1
    }

    /// Word-wraps `text` to `width` pixels like `2b89:007a`: words are separated by spaces,
    /// `\n` / `\r` force a break, and `ff .. ff` escape sequences are dropped.
    pub fn wrap(&self, text: &[u8], width: i16) -> Vec<Vec<u8>> {
        let mut clean = Vec::with_capacity(text.len());
        let mut in_escape = false;
        for &c in text {
            if c == 0 {
                break;
            }
            if c == 0xFF {
                in_escape = !in_escape;
                continue;
            }
            if !in_escape {
                clean.push(c);
            }
        }
        let mut lines = Vec::new();
        for para in clean.split(|&c| c == b'\n' || c == b'\r') {
            let mut line: Vec<u8> = Vec::new();
            for word in para.split(|&c| c == b' ').filter(|w| !w.is_empty()) {
                let candidate = if line.is_empty() { self.width(word) } else { self.width(&line) + SPACE_ADVANCE + self.width(word) };
                if !line.is_empty() && candidate > width {
                    lines.push(std::mem::take(&mut line));
                }
                if !line.is_empty() {
                    line.push(b' ');
                }
                line.extend_from_slice(word);
            }
            lines.push(line);
        }
        lines
    }
}
