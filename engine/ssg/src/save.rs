//! A player's saved game: the record after the roster in `players.dat` (`2b5a:01ea` writes,
//! `2b5a:0198` reads). A record is the memory image of DS:0x4562..0x5c1f (0x16bd bytes) at
//! 0x8a0 + record x 0x16bd, so its fields are at their DS address less 0x4562:
//!
//! ```text
//! 0x4562 name[16]          0x4572 u32 score          0x4576 u16 record
//! 0x4590 i16 area          0x4592 i16 building (-1 before the first)
//! 0x4594 i16 level in the building                   0x4596 i16 best level won [3]
//! 0x459c i16 level in progress [3] (its state at 0x47e0 + building x 0x6ba)
//! 0x45a2 i16 new player hints off (DGROUP 0x52, the Options menu, `4106:00f8`)
//! 0x45a4 i16 new player hints shown [19], for hints 0x1043..0x1055 (`3060:013b`)
//! 0x45cc i16 sound and music off (DGROUP 0x7c, `4106:011e`; a new record takes the
//!            setting in use, DS:0x1ad4)
//! 0x45d0 i16 puzzle results [8 types x 33], non-zero once solved
//! 0x5c0e u16 races won     0x5c10 u8 vehicle colour per area [15]
//! ```
//! The roster's slot for the player repeats the first 0x16 bytes (name, score, record).
//!
//! The engine writes the fields it keeps and leaves the rest of the record as it was.
//!
//! A level left by quitting is kept per building (`LevelState`, 0x6ba bytes at 0x47e0 +
//! building x 0x6ba, the layout of the Win32 version's `save_file_per_building_data`) and
//! flagged at 0x459c; choosing the building again resumes it (`12e0:0820`).

pub const RECORD_SIZE: usize = 0x16bd;
const BASE: usize = 0x4562;
const SCORE: usize = 0x4572 - BASE;
const RECORD: usize = 0x4576 - BASE;
const AREA: usize = 0x4590 - BASE;
const BUILDING: usize = 0x4592 - BASE;
const LEVEL: usize = 0x4594 - BASE;
const BEST: usize = 0x4596 - BASE;
const IN_PROGRESS: usize = 0x459c - BASE;
const HINTS_OFF: usize = 0x45a2 - BASE;
const HINTS: usize = 0x45a4 - BASE;
const SOUND_OFF: usize = 0x45cc - BASE;
/// New player hints 0x1043..=0x1055, one flag each.
pub const HINT_COUNT: usize = 19;
pub const FIRST_HINT: u16 = 0x1043;
const PUZZLES: usize = 0x45d0 - BASE;
const LEVEL_STATES: usize = 0x47e0 - BASE;
const LEVEL_STATE_SIZE: usize = 0x6ba;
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
    /// The new player hints already shown (0x1043 + i).
    pub hints: [bool; HINT_COUNT],
    pub hints_off: bool,
    pub sound_off: bool,
    pub races_won: u16,
    pub area_colors: [u8; 15],
    /// Per building, the level left in progress.
    pub levels: [Option<LevelState>; 3],
}

/// Words of an entity kept in a level in progress (`1834:0b5e`: words 10..0x20 of each of
/// the 12 entities at DS:0x7a8a; 0 is the player, 1 the thrown banana, 2.. the chimps).
pub mod actor {
    pub const X: usize = 0;
    pub const Y: usize = 1;
    pub const STATE: usize = 2;
    pub const ROOM: usize = 3;
    /// The floor (0..5; three-floor rooms may count from 3).
    pub const FLOOR: usize = 4;
    pub const PREV_STATE: usize = 5;
    pub const RELOAD_STATE_0: usize = 6;
    /// The script step within the state (entity word 0x11).
    pub const STEP: usize = 7;
    /// A chimp's puzzle-door timer (entity word 0x12).
    pub const TIMER: usize = 8;
    pub const DISABLED: usize = 11;
    pub const RELOAD_STATE_1: usize = 12;
    pub const PROCESS: usize = 13;
    pub const COLLIDE: usize = 14;
    pub const W13: usize = 16;
    pub const PREV_ROOM: usize = 20;
    /// The player's safe frames after a chimp hit (entity word 0x1f, DS:0x3578).
    pub const SAFE: usize = 21;
    pub const WORDS: usize = 23;
}

/// A level in progress (`2b5a:01ea` with `153f:0385`, `1622:0fb3` and `1834:0b5e`).
#[derive(Clone, Debug, PartialEq)]
pub struct LevelState {
    /// DS:0x457c..0x458f: station flag, bananas, the station's return room, parts needed,
    /// needed parts on the vehicle, the vehicle bonus given, paint (-1 none), two hint
    /// flags and a random choice made at the start.
    pub words: [i16; 10],
    /// Per part definition (up to 150): the entity carrying it (-1 none) and its flags
    /// (0x4000 recycled, 0x8000 on the vehicle).
    pub parts: Vec<(i16, u16)>,
    /// Per room in order, per puzzle door (object kind 7 closed, 9 open) in order: the kind.
    pub doors: Vec<u8>,
    /// Per room in order: the package count, then per package its x, floor and part
    /// (1000 bananas).
    pub items: Vec<i16>,
    pub actors: Vec<[i16; actor::WORDS]>,
}

impl Default for LevelState {
    fn default() -> Self {
        LevelState { words: [0; 10], parts: vec![(-1, 0); 150], doors: vec![0; 150], items: vec![0; 200], actors: vec![[0; actor::WORDS]; 12] }
    }
}

impl LevelState {
    fn parse(d: &[u8]) -> Self {
        let w = |o: usize| word(d, o);
        let mut s = LevelState::default();
        for (i, v) in s.words.iter_mut().enumerate() {
            *v = w(2 * i);
        }
        for (i, p) in s.parts.iter_mut().enumerate() {
            *p = (w(0x14 + 4 * i), w(0x16 + 4 * i) as u16);
        }
        s.doors.copy_from_slice(&d[0x26c..0x302]);
        for (i, v) in s.items.iter_mut().enumerate() {
            *v = w(0x302 + 2 * i);
        }
        for (a, words) in s.actors.iter_mut().enumerate() {
            for (i, v) in words.iter_mut().enumerate() {
                *v = w(0x492 + a * 2 * actor::WORDS + 2 * i);
            }
        }
        s
    }

    fn write(&self, d: &mut [u8]) {
        for (i, &v) in self.words.iter().enumerate() {
            put(d, 2 * i, v);
        }
        for (i, &(holder, flags)) in self.parts.iter().take(150).enumerate() {
            put(d, 0x14 + 4 * i, holder);
            put(d, 0x16 + 4 * i, flags as i16);
        }
        let n = self.doors.len().min(150);
        d[0x26c..0x26c + n].copy_from_slice(&self.doors[..n]);
        for (i, &v) in self.items.iter().take(200).enumerate() {
            put(d, 0x302 + 2 * i, v);
        }
        for (a, words) in self.actors.iter().take(12).enumerate() {
            for (i, &v) in words.iter().enumerate() {
                put(d, 0x492 + a * 2 * actor::WORDS + 2 * i, v);
            }
        }
    }
}

fn word(d: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([d[o], d[o + 1]])
}

fn put(d: &mut [u8], o: usize, v: i16) {
    d[o..o + 2].copy_from_slice(&v.to_le_bytes());
}

/// A new player's record takes the sound setting in use (`2b5a:0000`, DS:0x1ad4).
pub fn set_sound_off(d: &mut [u8], off: bool) {
    put(d, SOUND_OFF, off as i16);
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
        let levels = std::array::from_fn(|b| {
            let at = LEVEL_STATES + b * LEVEL_STATE_SIZE;
            (word(d, IN_PROGRESS + 2 * b) != 0).then(|| LevelState::parse(&d[at..at + LEVEL_STATE_SIZE]))
        });
        Some(SaveGame {
            name: d[..name_len].iter().map(|&c| c as char).collect(),
            score: u32::from_le_bytes([d[SCORE], d[SCORE + 1], d[SCORE + 2], d[SCORE + 3]]),
            record: word(d, RECORD) as u16,
            building: word(d, BUILDING),
            level: word(d, LEVEL),
            best,
            puzzles,
            hints: std::array::from_fn(|i| word(d, HINTS + 2 * i) != 0),
            hints_off: word(d, HINTS_OFF) != 0,
            sound_off: word(d, SOUND_OFF) != 0,
            races_won: word(d, RACES_WON) as u16,
            area_colors,
            levels,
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
            put(d, IN_PROGRESS + 2 * b, self.levels[b].is_some() as i16);
            if let Some(l) = &self.levels[b] {
                let at = LEVEL_STATES + b * LEVEL_STATE_SIZE;
                l.write(&mut d[at..at + LEVEL_STATE_SIZE]);
            }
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
        put(d, HINTS_OFF, self.hints_off as i16);
        put(d, SOUND_OFF, self.sound_off as i16);
        for (i, &h) in self.hints.iter().enumerate() {
            put(d, HINTS + 2 * i, h as i16);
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
        g.hints[0x104d - 0x1043] = true;
        g.hints_off = true;
        g.sound_off = true;
        let mut level = LevelState::default();
        level.words[1] = 7;
        level.parts[2] = (0, 0x8000);
        level.doors[0] = 9;
        level.items[..4].copy_from_slice(&[1, 120, 2, 1000]);
        level.actors[0][actor::ROOM] = 5;
        level.actors[11][actor::WORDS - 1] = -1;
        g.levels[1] = Some(level);
        let mut d = fresh_record(4);
        g.write(&mut d);
        assert_eq!(SaveGame::parse(&d, &counts), Some(g));
        assert_eq!(word(&d, AREA), 7);
        // the hint's flag where 3060:013b sets it
        assert_eq!(word(&d, 0x45a4 + 2 * (0x104d - 0x1043) - BASE), 1);
        assert_eq!((word(&d, 0x45a2 - BASE), word(&d, 0x45cc - BASE)), (1, 1));
        // the flag, and the state where the original keeps it
        assert_eq!(word(&d, 0x459e - BASE), 1);
        assert_eq!(word(&d, 0x47e0 + 0x6ba + 2 - BASE), 7);
        assert_eq!(d[0x47e0 + 0x6ba + 0x26c - BASE], 9);
        assert_eq!(word(&d, 0x47e0 + 0x6ba + 0x492 + 6 - BASE), 5);
        assert_eq!(0x47e0 + 3 * 0x6ba, 0x5c0e);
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
