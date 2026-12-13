//! LPX images: `LPX\x1a`, u16 version, width, height, key, unknown, then pixels.
//! v0 is raw; v1 uses `00 n` = n transparent pixels and `n bytes...` = n literal pixels.

use crate::{palette::Palette, u16le, Error};

/// Palette-indexed image. `None` pixels are transparent.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: u16,
    pub height: u16,
    pub key: u16,
    pub pixels: Vec<Option<u8>>,
}

impl Image {
    pub fn parse(d: &[u8]) -> Result<Self, Error> {
        if d.get(0..4) != Some(b"LPX\x1a") {
            return Err(Error::Corrupt("not an LPX image"));
        }
        let version = u16le(d, 4)?;
        let (width, height, key) = (u16le(d, 6)?, u16le(d, 8)?, u16le(d, 10)?);
        let n = width as usize * height as usize;
        let body = &d[14..];
        let mut pixels = Vec::with_capacity(n);
        if version == 0 {
            let raw = body.get(..n).ok_or(Error::Corrupt("truncated raw LPX"))?;
            pixels.extend(raw.iter().map(|&p| Some(p)));
        } else {
            let mut p = 0;
            while pixels.len() < n {
                let c = *body.get(p).ok_or(Error::Corrupt("truncated RLE LPX"))? as usize;
                p += 1;
                if c == 0 {
                    let run = *body.get(p).ok_or(Error::Corrupt("truncated RLE LPX"))? as usize;
                    p += 1;
                    pixels.extend(std::iter::repeat(None).take(run));
                } else {
                    let lit = body.get(p..p + c).ok_or(Error::Corrupt("truncated RLE LPX"))?;
                    pixels.extend(lit.iter().map(|&v| Some(v)));
                    p += c;
                }
            }
            if pixels.len() != n {
                return Err(Error::Corrupt("LPX RLE overrun"));
            }
        }
        Ok(Image { width, height, key, pixels })
    }

    /// Wraps a bare 8-bit picture (e.g. gizmo004.dat: u16 w, u16 h, pixels).
    pub fn from_raw(d: &[u8]) -> Result<Self, Error> {
        let (width, height) = (u16le(d, 0)?, u16le(d, 2)?);
        let n = width as usize * height as usize;
        let raw = d.get(4..4 + n).ok_or(Error::Corrupt("truncated raw picture"))?;
        Ok(Image { width, height, key: 0xFFFF, pixels: raw.iter().map(|&p| Some(p)).collect() })
    }

    pub fn to_rgba(&self, pal: &Palette) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for p in &self.pixels {
            match p {
                Some(i) => {
                    let [r, g, b] = pal.colors[*i as usize];
                    out.extend_from_slice(&[r, g, b, 255]);
                }
                None => out.extend_from_slice(&[0, 0, 0, 0]),
            }
        }
        out
    }
}
