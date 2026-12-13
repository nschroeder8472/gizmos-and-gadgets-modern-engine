//! Read-only access to tables inside the player's own `ssg.exe`.
//!
//! The engine does not ship game data. Some data (animation scripts, the power-on palette)
//! lives in the executable's data segment, so it is read from the original exe at run time.

use std::path::Path;

/// Paragraph of the data segment (DGROUP) in the load image of the 1993 release.
pub const DGROUP: usize = 0xEA7;

pub struct Exe {
    pub raw: Vec<u8>,
    image_start: usize,
}

impl Exe {
    pub fn load(game_dir: &Path) -> Result<Self, String> {
        let raw = std::fs::read(game_dir.join("ssg.exe"))
            .or_else(|_| std::fs::read(game_dir.join("SSG.EXE")))
            .map_err(|e| format!("ssg.exe: {e}"))?;
        if raw.len() < 0x20 || &raw[0..2] != b"MZ" {
            return Err("ssg.exe: not a DOS executable".into());
        }
        let image_start = u16::from_le_bytes([raw[8], raw[9]]) as usize * 16;
        Ok(Exe { raw, image_start })
    }

    fn word_at(&self, linear: usize) -> Option<u16> {
        let o = self.image_start + linear;
        self.raw.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    /// Word at a far address `seg:off` of the load image.
    pub fn word(&self, seg: u16, off: u16) -> Option<u16> {
        self.word_at(seg as usize * 16 + off as usize)
    }

    /// Word at a data-segment offset.
    pub fn ds_word(&self, off: u16) -> Option<u16> {
        self.word(DGROUP as u16, off)
    }

    /// An animation script table at `DS:off`: `{ i16 count; far ptr to count far ptrs }`,
    /// each pointing to a list of words ending in -1. Words are animation resource ids,
    /// or -2 followed by a delay in game frames. Used by the director at `2c11:0000`.
    pub fn script_table(&self, off: u16) -> Option<Vec<Vec<i16>>> {
        let count = self.ds_word(off)? as usize;
        let (toff, tseg) = (self.ds_word(off + 2)?, self.ds_word(off + 4)?);
        if count == 0 || count > 32 {
            return None;
        }
        (0..count)
            .map(|i| {
                let (o, s) = (self.word(tseg, toff + 4 * i as u16)?, self.word(tseg, toff + 4 * i as u16 + 2)?);
                let mut list = Vec::new();
                for k in 0..256u16 {
                    let w = self.word(s, o + 2 * k)? as i16;
                    list.push(w);
                    if w == -1 {
                        return Some(list);
                    }
                }
                None
            })
            .collect()
    }
}
