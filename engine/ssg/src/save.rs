//! A player's saved game: the record after the roster in `players.dat` (`2b5a:01ea` writes,
//! `2b5a:0198` reads). A record is the memory image of DS:0x4562..0x5c1f (0x16bd bytes) at
//! 0x8a0 + record x 0x16bd, so its fields are at their DS address less 0x4562:
//!
//! ```text
//! 0x4562 name[16]          0x4572 u32 score          0x4576 u16 record
//! 0x4590 i16 area          0x4592 i16 building (-1 before the first)
//! 0x4594 i16 level in the building                   0x4596 i16 best level won [3]
//! 0x459c i16 level in progress [3] (its state at 0x47e0 + building x 0x6ba)
//! 0x45d0 i16 puzzle results [8 types x 33], non-zero once solved
//! 0x5c0e u16 races won     0x5c10 u8 vehicle colour per area [15]
//! ```
//! The roster's slot for the player repeats the first 0x16 bytes (name, score, record).
//!
//! The engine writes the fields it keeps and leaves the rest of the record as it was. It
//! does not save a level in progress (0x459c stays 0), so a saved game resumes at the
//! Technology Center and a building restarts its next level.

pub const RECORD_SIZE: usize = 0x16bd;
const BASE: usize = 0x4562;
const SCORE: usize = 0x4572 - BASE;
const RECORD: usize = 0x4576 - BASE;
const AREA: usize = 0x4590 - BASE;
const BUILDING: usize = 0x4592 - BASE;
const LEVEL: usize = 0x4594 - BASE;
const BEST: usize = 0x4596 - BASE;
const IN_PROGRESS: usize = 0x459c - BASE;
const PUZZLES: usize = 0x45d0 - BASE;
pub const PUZZLE_SLOTS: usize = 33;
const RACES_WON: usize = 0x5c0e - BASE;
const COLORS: usize = 0x5c10 - BASE;

#[derive(Clone, Debug, PartialEq)]
pub struct SaveGame {
    pub name: String,
    pub score: u32,
    pub record: u16,
    /// DS:0x4592, -1 before the first building is chosen.
    pub building: i16,
    pub level: i16,
    pub best: [i8; 3],
    /// Per puzzle type, solved puzzles.
    pub puzzles: Vec<Vec<bool>>,
    pub races_won: u16,
    pub area_colors: [u8; 15],
}

fn word(d: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([d[o], d[o + 1]])
}

fn put(d: &mut [u8], o: usize, v: i16) {
    d[o..o + 2].copy_from_slice(&v.to_le_bytes());
}

/// `2b5a:0000`: a new player's record, all zero but the building and best levels (-1).
pub fn fresh_record(record: u16) -> Vec<u8> {
    let mut d = vec![0u8; RECORD_SIZE];
    put(&mut d, RECORD, record as i16);
    put(&mut d, BUILDING, -1);
    for b in 0..3 {
        put(&mut d, BEST + 2 * b, -1);
    }
    d
}

impl SaveGame {
    /// Reads a record; `counts` is the number of puzzles per type.
    pub fn parse(d: &[u8], counts: &[u16]) -> Option<Self> {
        if d.len() < RECORD_SIZE {
            return None;
        }
        let name_len = d[..16].iter().position(|&c| c == 0).unwrap_or(16);
        let mut best = [-1i8; 3];
        for (b, v) in best.iter_mut().enumerate() {
            *v = word(d, BEST + 2 * b).clamp(-1, 4) as i8;
        }
        let puzzles = (0..8)
            .map(|t| {
                let n = (counts.get(t).copied().unwrap_or(0) as usize).min(PUZZLE_SLOTS);
                (0..n).map(|i| word(d, PUZZLES + 2 * (t * PUZZLE_SLOTS + i)) != 0).collect()
            })
            .collect();
        let mut area_colors = [0u8; 15];
        area_colors.copy_from_slice(&d[COLORS..COLORS + 15]);
        Some(SaveGame {
            name: d[..name_len].iter().map(|&c| c as char).collect(),
            score: u32::from_le_bytes([d[SCORE], d[SCORE + 1], d[SCORE + 2], d[SCORE + 3]]),
            record: word(d, RECORD) as u16,
            building: word(d, BUILDING),
            level: word(d, LEVEL),
            best,
            puzzles,
            races_won: word(d, RACES_WON) as u16,
            area_colors,
        })
    }

    /// Writes the fields into `d` (a record as read, or a fresh one).
    pub fn write(&self, d: &mut Vec<u8>) {
        if d.len() < RECORD_SIZE {
            *d = fresh_record(self.record);
        }
        d[..16].fill(0);
        let name = self.name.as_bytes();
        d[..name.len().min(15)].copy_from_slice(&name[..name.len().min(15)]);
        d[SCORE..SCORE + 4].copy_from_slice(&self.score.to_le_bytes());
        put(d, RECORD, self.record as i16);
        let area = if self.building >= 0 { self.building * 5 + self.level.max(0) } else { 0 };
        put(d, AREA, area);
        put(d, BUILDING, self.building);
        put(d, LEVEL, self.level);
        for b in 0..3 {
            put(d, BEST + 2 * b, self.best[b] as i16);
            put(d, IN_PROGRESS + 2 * b, 0);
        }
        for (t, solved) in self.puzzles.iter().enumerate().take(8) {
            for (i, &s) in solved.iter().enumerate().take(PUZZLE_SLOTS) {
                let o = PUZZLES + 2 * (t * PUZZLE_SLOTS + i);
                // the original keeps the first result; any non-zero one means solved
                if !s {
                    put(d, o, 0);
                } else if word(d, o) == 0 {
                    put(d, o, 1);
                }
            }
        }
        put(d, RACES_WON, self.races_won as i16);
        d[COLORS..COLORS + 15].copy_from_slice(&self.area_colors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_record_matches_the_original_file() {
        // PLAYERS.DAT as shipped: record 1 has only the record number and the -1 words
        let d = fresh_record(1);
        let set: Vec<usize> = d.iter().enumerate().filter(|(_, &b)| b != 0).map(|(i, _)| i + BASE).collect();
        assert_eq!(set, vec![0x4576, 0x4592, 0x4593, 0x4596, 0x4597, 0x4598, 0x4599, 0x459a, 0x459b]);
    }

    #[test]
    fn round_trip() {
        let counts = [3, 2, 0, 0, 0, 0, 0, 1];
        let mut g = SaveGame::parse(&fresh_record(4), &counts).unwrap();
        assert_eq!(g.best, [-1; 3]);
        g.name = "Ada".into();
        g.score = 123_456;
        g.building = 1;
        g.level = 2;
        g.best = [4, 1, -1];
        g.puzzles[0][1] = true;
        g.puzzles[7][0] = true;
        g.races_won = 7;
        g.area_colors[6] = 3;
        let mut d = fresh_record(4);
        g.write(&mut d);
        assert_eq!(SaveGame::parse(&d, &counts), Some(g));
        assert_eq!(word(&d, AREA), 7);
    }

    #[test]
    fn first_puzzle_result_is_kept() {
        let counts = [1];
        let mut d = fresh_record(0);
        put(&mut d, PUZZLES, 5);
        let g = SaveGame::parse(&d, &counts).unwrap();
        g.write(&mut d);
        assert_eq!(word(&d, PUZZLES), 5);
    }
}
