//! The player roster, `players.dat`, in the original layout (`2caa:004f`, `2b5a:004c`):
//!
//! ```text
//! 0x00 "USR\x1a"  u16 0x000c  u16 count
//! 0x08 99 slots of 0x16 bytes: name[16] (NUL padded), i16 level, i16 state, u16 record
//! ```
//! `state < 0` marks a name that has been typed but whose game record is not created yet.
//! The original keeps each player's progress after this table; the engine does not read
//! that part yet and preserves it when saving.

use std::path::{Path, PathBuf};

pub const MAX_PLAYERS: usize = 99;
const HEADER: usize = 8;
const SLOT: usize = 0x16;
const TABLE_END: usize = 0x8a0;
pub const MAX_NAME: usize = 15;

#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub name: String,
    pub level: i16,
    pub state: i16,
    pub record: u16,
}

pub struct Roster {
    pub players: Vec<Player>,
    /// Bytes after the name table (per-player progress), kept as read.
    tail: Vec<u8>,
    path: PathBuf,
}

/// Per-user folder for saves: `%APPDATA%`, `~/Library/Application Support` or
/// `$XDG_DATA_HOME` (`~/.local/share`), plus `ssg-remaster`.
pub fn save_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.unwrap_or_else(|| PathBuf::from(".")).join("ssg-remaster")
}

impl Roster {
    pub fn parse(d: &[u8], path: PathBuf) -> Option<Self> {
        if d.len() < TABLE_END || &d[0..4] != b"USR\x1a" {
            return None;
        }
        let count = (u16::from_le_bytes([d[6], d[7]]) as usize).min(MAX_PLAYERS);
        let players = (0..count)
            .map(|i| {
                let s = &d[HEADER + i * SLOT..HEADER + (i + 1) * SLOT];
                let name_len = s[..16].iter().position(|&c| c == 0).unwrap_or(16);
                let word = |o: usize| u16::from_le_bytes([s[o], s[o + 1]]);
                Player {
                    name: s[..name_len].iter().map(|&c| c as char).collect(),
                    level: word(0x10) as i16,
                    state: word(0x12) as i16,
                    record: word(0x14),
                }
            })
            .collect();
        Some(Roster { players, tail: d[TABLE_END..].to_vec(), path })
    }

    /// Loads the roster from the save folder, or starts an empty one.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("players.dat");
        std::fs::read(&path)
            .ok()
            .and_then(|d| Roster::parse(&d, path.clone()))
            .unwrap_or(Roster { players: Vec::new(), tail: Vec::new(), path })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut d = vec![0u8; TABLE_END];
        d[0..4].copy_from_slice(b"USR\x1a");
        d[4..6].copy_from_slice(&0x000cu16.to_le_bytes());
        d[6..8].copy_from_slice(&(self.players.len() as u16).to_le_bytes());
        for i in 0..MAX_PLAYERS {
            let o = HEADER + i * SLOT;
            // unused slots keep their record number so records are never reused (2caa:004f)
            let (name, level, state, record) = match self.players.get(i) {
                Some(p) => (p.name.as_bytes(), p.level, p.state, p.record),
                None => (&b""[..], 0, 0, self.free_record(i)),
            };
            d[o..o + name.len().min(MAX_NAME)].copy_from_slice(&name[..name.len().min(MAX_NAME)]);
            d[o + 0x10..o + 0x12].copy_from_slice(&level.to_le_bytes());
            d[o + 0x12..o + 0x14].copy_from_slice(&state.to_le_bytes());
            d[o + 0x14..o + 0x16].copy_from_slice(&record.to_le_bytes());
        }
        d.extend_from_slice(&self.tail);
        d
    }

    /// Record numbers not used by a player, in order, for the empty slots.
    fn free_record(&self, slot: usize) -> u16 {
        let used: Vec<u16> = self.players.iter().map(|p| p.record).collect();
        (0..MAX_PLAYERS as u16).filter(|r| !used.contains(r)).nth(slot - self.players.len()).unwrap_or(slot as u16)
    }

    pub fn next_record(&self) -> u16 {
        (0..MAX_PLAYERS as u16).find(|r| !self.players.iter().any(|p| p.record == *r)).unwrap_or(0)
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&self.path, self.to_bytes())
    }

    /// Position where `name` belongs in the alphabetical list (case-insensitive).
    pub fn sorted_position(&self, name: &str, skip: Option<usize>) -> usize {
        let key = name.to_ascii_uppercase();
        self.players
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != skip)
            .take_while(|(_, p)| p.name.to_ascii_uppercase() < key)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut r = Roster { players: Vec::new(), tail: vec![1, 2, 3], path: PathBuf::from("x") };
        r.players.push(Player { name: "ADA".into(), level: 2, state: 0, record: 0 });
        r.players.push(Player { name: "MAX".into(), level: -1, state: -1, record: 1 });
        let b = r.to_bytes();
        let back = Roster::parse(&b, PathBuf::from("x")).unwrap();
        assert_eq!(back.players, r.players);
        assert_eq!(back.tail, vec![1, 2, 3]);
        assert_eq!(back.sorted_position("BOB", None), 1);
    }
}
