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

/// `ssg.exe` in `dir`, in any letter case.
pub fn find_in(dir: &Path) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("ssg.exe"))
    })
}

/// Why `raw` cannot be the original DOS `ssg.exe`, if it cannot. A Windows program (such
/// as this engine, copied over the game's own `ssg.exe`) has a PE header, and an exe too
/// small to hold the data segment is some other program.
pub fn check(raw: &[u8]) -> Result<(), String> {
    if raw.len() < 0x40 || &raw[0..2] != b"MZ" {
        return Err("ssg.exe is not a DOS program".into());
    }
    let pe = u32::from_le_bytes([raw[0x3c], raw[0x3d], raw[0x3e], raw[0x3f]]) as usize;
    if raw.get(pe..pe + 4) == Some(b"PE\0\0") {
        return Err("ssg.exe is a Windows program, not the original DOS game (was it replaced by this engine?)".into());
    }
    let image_start = u16::from_le_bytes([raw[8], raw[9]]) as usize * 16;
    if raw.len() < image_start + (DGROUP + 0x100) * 16 {
        return Err("ssg.exe is too small to be the original game".into());
    }
    Ok(())
}

impl Exe {
    pub fn load(game_dir: &Path) -> Result<Self, String> {
        let path = find_in(game_dir).ok_or_else(|| format!("no ssg.exe in {}", game_dir.display()))?;
        let raw = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        check(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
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

/// One "forms of energy" puzzle: up to four energy forms on the left (0-7: mechanical,
/// light, chemical, electrical, heat, nuclear, potential, kinetic) and up to four example
/// pictures on the right, each with the set of forms it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct EnergyPuzzle {
    pub left: [Option<u8>; 4],
    /// Picture set (first of four records: small frames, large frames, two `I`) and a
    /// bit mask of the forms it is an example of.
    pub right: [Option<(u16, u8)>; 4],
    /// Number of correct lines.
    pub matches: u16,
}

/// Layout of the energy puzzle screen (DS:0x285a-0x2a00).
#[derive(Clone, Debug)]
pub struct EnergyLayout {
    /// Click regions (x, y, w, h): board, eraser, pencil, hint, check.
    pub regions: [(i16, i16, i16, i16); 5],
    pub picture_x: i16,
    pub picture_y: [i16; 4],
    pub dot_left_x: i16,
    pub dot_right_x: i16,
    pub dot_y: [i16; 4],
    /// Right edge for the form labels.
    pub label_right: i16,
    pub names: Vec<String>,
}

impl Exe {
    /// Number of puzzles of each type (DS:0x3334, in the order of `puzzles::TYPES`).
    pub fn puzzle_counts(&self) -> Option<Vec<u16>> {
        (0..8u16).map(|i| self.ds_word(0x3334 + 2 * i)).collect()
    }

    /// Bytes at a data-segment offset.
    pub fn ds_bytes(&self, off: u16, len: usize) -> Option<&[u8]> {
        let o = self.image_start + DGROUP * 16 + off as usize;
        self.raw.get(o..o + len)
    }

    /// The 28 energy puzzles. They are not stored as data: `33cd:1274(n)` stores puzzle n
    /// with immediate moves, reached through a jump table. The overlay holding it is found by
    /// its dispatch code (`cmp bx, 0x1b; jbe; jmp exit; shl bx, 1; jmp cs:[bx + table]`), and
    /// each case is followed, recording its `mov word ptr [addr], imm` stores.
    pub fn energy_puzzles(&self) -> Option<Vec<EnergyPuzzle>> {
        const CASES: usize = 0x1c;
        // offset of the dispatch's `cmp` in its code segment (function 0x1274 + 0x2b)
        const DISPATCH: usize = 0x129f;
        let r = &self.raw;
        let p = (0..r.len().saturating_sub(16)).find(|&i| {
            r[i..i + 6] == [0x83, 0xfb, 0x1b, 0x76, 0x03, 0xe9] && r[i + 8..i + 13] == [0xd1, 0xe3, 0x2e, 0xff, 0xa7]
        })?;
        let base = p.checked_sub(DISPATCH)?;
        let rd = |a: usize| r.get(a..a + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let table = base + rd(p + 13)? as usize;
        let exit = (p as isize + 8 + rd(p + 6)? as i16 as isize) as usize;
        (0..CASES)
            .map(|n| {
                let mut at = base + rd(table + 2 * n)? as usize;
                let mut mem = std::collections::HashMap::new();
                for _ in 0..400 {
                    if at == exit {
                        break;
                    }
                    match *r.get(at)? {
                        0xc7 if r.get(at + 1) == Some(&0x06) => {
                            mem.insert(rd(at + 2)?, rd(at + 4)?);
                            at += 6;
                        }
                        0xe9 => at = (at as isize + 3 + rd(at + 1)? as i16 as isize) as usize,
                        0xeb => at = (at as isize + 2 + *r.get(at + 1)? as i8 as isize) as usize,
                        _ => return None,
                    }
                }
                let w = |a: u16| mem.get(&a).copied().unwrap_or(0);
                let mut left = [None; 4];
                let mut right = [None; 4];
                for k in 0..4u16 {
                    let f = w(0xadb8 + 0x1a * k);
                    left[k as usize] = (f < 8).then_some(f as u8);
                    let e = 0xad70 + 0x12 * k;
                    let set = w(e);
                    if set != 0 && set != 0xffff {
                        let mask = (0..8u16).filter(|f| w(e + 2 * (f + 1)) != 0).fold(0u8, |m, f| m | 1 << f);
                        right[k as usize] = Some((set, mask));
                    }
                }
                Some(EnergyPuzzle { left, right, matches: w(0xae8a) })
            })
            .collect()
    }

    pub fn energy_layout(&self) -> Option<EnergyLayout> {
        let w = |o: u16| self.ds_word(o).map(|v| v as i16);
        let mut regions = [(0, 0, 0, 0); 5];
        for (k, r) in regions.iter_mut().enumerate() {
            let o = 0x285a + 0x16 * k as u16;
            *r = (w(o + 2)?, w(o + 4)?, w(o + 6)?, w(o + 8)?);
        }
        let four = |o: u16| -> Option<[i16; 4]> { Some([w(o)?, w(o + 2)?, w(o + 4)?, w(o + 6)?]) };
        let names = (0..8u16)
            .map(|i| {
                let b = self.ds_bytes(0x28ea + 20 * i, 20)?;
                let end = b.iter().position(|&c| c == 0).unwrap_or(20);
                Some(String::from_utf8_lossy(&b[..end]).into_owned())
            })
            .collect::<Option<Vec<_>>>()?;
        Some(EnergyLayout {
            regions,
            picture_x: w(0x28c8)?,
            picture_y: four(0x28ca)?,
            dot_left_x: w(0x28d2)?,
            dot_right_x: w(0x28d4)?,
            dot_y: four(0x28d6)?,
            label_right: w(0x28de)?,
            names,
        })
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

    #[test]
    fn energy_puzzles_from_code() {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let Ok(exe) = Exe::load(&game) else {
            eprintln!("game files missing; skipped");
            return;
        };
        let ps = exe.energy_puzzles().expect("energy puzzles");
        assert_eq!(ps.len(), 28);
        // puzzle 0: mechanical, chemical, heat against 0x1100 chemical, 0x10fc heat, 0x10a8 mechanical
        assert_eq!(ps[0].left, [Some(0), Some(2), Some(4), None]);
        assert_eq!(ps[0].right[0], Some((0x1100, 1 << 2)));
        assert_eq!(ps[0].matches, 3);
        // every puzzle's match count is the number of its example flags
        for p in &ps {
            let n: u32 = p.right.iter().flatten().map(|(_, m)| m.count_ones()).sum();
            assert_eq!(n, p.matches as u32);
        }
        assert_eq!(exe.puzzle_counts().unwrap(), [30, 20, 20, 31, 32, 30, 28, 30]);
        let l = exe.energy_layout().expect("layout");
        assert_eq!(l.names[0], "Mechanical Energy");
        assert_eq!((l.dot_left_x, l.dot_right_x, l.picture_x), (180, 219, 224));
    }
}
