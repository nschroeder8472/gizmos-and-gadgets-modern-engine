//! Read-only access to tables inside the player's own `ssg.exe`.
//!
//! The engine does not ship game data. Some data (animation scripts, the power-on palette)
//! lives in the executable's data segment, so it is read from the original exe at run time.

use std::path::Path;

/// Paragraph of the data segment (DGROUP) in the load image of the 1993 release.
pub const DGROUP: usize = 0xEA7;

/// Number of warehouse areas (building levels).
pub const AREA_COUNT: usize = 15;
const AREA_MAPS: u16 = 0x9e8;
const CHIMP_ROOMS: u16 = 0x1bae;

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

    /// Warehouse map resource of an area (DS:0x9e8: one word per area; 15 areas, five
    /// levels for each of the three buildings).
    pub fn area_map(&self, area: usize) -> Option<u16> {
        self.ds_word(AREA_MAPS + 2 * area as u16).filter(|&id| (0x347..=0x34f).contains(&id))
    }

    /// Starting rooms of an area's chimps (DS:0x1bae: a far pointer per area to
    /// `{ i16 count; i16 room[count] }`). A room can be listed more than once.
    pub fn chimp_rooms(&self, area: usize) -> Option<Vec<u16>> {
        let at = CHIMP_ROOMS + 4 * area as u16;
        let (off, seg) = (self.ds_word(at)?, self.ds_word(at + 2)?);
        let n = self.word(seg, off)?;
        if n > 16 {
            return None;
        }
        (0..n).map(|i| self.word(seg, off + 2 + 2 * i)).collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_and_chimp_tables() {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let Ok(exe) = Exe::load(&game) else {
            eprintln!("game files missing; skipped");
            return;
        };
        let maps: Vec<u16> = (0..AREA_COUNT).map(|a| exe.area_map(a).unwrap()).collect();
        assert_eq!(maps[..5], [0x347, 0x348, 0x348, 0x349, 0x349]);
        assert_eq!(maps[14], 0x34f);
        assert_eq!(exe.chimp_rooms(0).unwrap(), [1, 5]);
        assert_eq!(exe.chimp_rooms(14).unwrap().len(), 10);
    }
}
