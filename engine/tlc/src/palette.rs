//! VGA palettes. Records of type `P` are fragments: u16 byte offset into the 768-byte DAC
//! table, u16 byte count, then 6-bit RGB values. The engine starts from a power-on palette
//! embedded in the executable and applies fragments on top.

use crate::{u16le, Error};

#[derive(Clone, Debug)]
pub struct Palette {
    pub colors: [[u8; 3]; 256],
}

#[derive(Clone, Debug)]
pub struct PaletteFragment {
    pub first: usize,
    pub colors: Vec<[u8; 3]>,
}

fn expand(v: u8) -> u8 {
    ((v & 0x3F) as u16 * 255 / 63) as u8
}

impl Palette {
    pub fn black() -> Self {
        Palette { colors: [[0; 3]; 256] }
    }

    /// From 768 bytes of 6-bit VGA DAC data.
    pub fn from_vga(raw: &[u8]) -> Self {
        let mut p = Palette::black();
        for (i, c) in raw.chunks_exact(3).take(256).enumerate() {
            p.colors[i] = [expand(c[0]), expand(c[1]), expand(c[2])];
        }
        p
    }

    pub fn apply(&mut self, frag: &PaletteFragment) {
        for (i, c) in frag.colors.iter().enumerate() {
            if let Some(slot) = self.colors.get_mut(frag.first + i) {
                *slot = *c;
            }
        }
    }
}

impl PaletteFragment {
    pub fn parse(d: &[u8]) -> Result<Self, Error> {
        let off = u16le(d, 0)? as usize;
        let n = u16le(d, 2)? as usize;
        let raw = d.get(4..(4 + n).min(d.len())).ok_or(Error::Corrupt("truncated palette"))?;
        Ok(PaletteFragment {
            first: off / 3,
            colors: raw.chunks_exact(3).map(|c| [expand(c[0]), expand(c[1]), expand(c[2])]).collect(),
        })
    }
}

/// The power-on palette of the SSG executable (DGROUP segment 0xEA7, offset 0x24E).
pub fn ssg_exe_default(exe: &[u8]) -> Result<Palette, Error> {
    let hdr = u16le(exe, 8)? as usize * 16;
    let at = hdr + 0xEA7 * 16 + 0x24E;
    let raw = exe.get(at..at + 768).ok_or(Error::Corrupt("exe too small for palette"))?;
    Ok(Palette::from_vga(raw))
}
