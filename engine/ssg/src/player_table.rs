//! The player's state tables (DS:0x127e, read by `18f5:029b` every game frame): per script
//! state, a list of entries `keys, collision flags, key bits ignored, flag bits ignored,
//! next state`, ended by -1 -1. The first entry whose keys and flags match (after the
//! ignored bits are cleared) gives the next state; an entry of 0 0 matches anything. A
//! next state with bit 15 set keeps the script's step.

use crate::exe::Exe;

const TABLES: u16 = 0x127e;
const STATES: usize = 68;

/// Key bits (`198d:02b8`, the keyboard handler's DS:0x218).
pub mod key {
    pub const LEFT: u16 = 0x01;
    pub const RIGHT: u16 = 0x02;
    pub const UP: u16 = 0x04;
    pub const DOWN: u16 = 0x08;
    pub const RUN: u16 = 0x10;
    pub const THROW: u16 = 0x20;
    /// No key for a while: given once.
    pub const IDLE: u16 = 0x40;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub keys: u16,
    pub flags: u16,
    pub key_mask: u16,
    pub flag_mask: u16,
    pub next: u16,
}

impl Entry {
    fn matches(&self, keys: u16, flags: u16) -> bool {
        (self.keys == 0 && self.flags == 0) || (self.keys == keys & !self.key_mask && self.flags == flags & !self.flag_mask)
    }
}

#[derive(Clone, Debug, Default)]
pub struct StateTable {
    states: Vec<Vec<Entry>>,
}

/// A state the table chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Next {
    pub state: usize,
    /// Bit 15: the script goes on from its current step.
    pub keep_step: bool,
}

impl StateTable {
    pub fn load(exe: &Exe) -> Self {
        let states = (0..STATES)
            .map(|s| {
                let mut list = Vec::new();
                let Some(mut at) = exe.ds_word(TABLES + 2 * s as u16).filter(|&p| p != 0) else { return list };
                loop {
                    let w = |i: u16| exe.ds_word(at + 2 * i);
                    let (Some(keys), Some(flags), Some(key_mask), Some(flag_mask), Some(next)) = (w(0), w(1), w(2), w(3), w(4)) else { break };
                    if keys == 0xffff && flags == 0xffff || list.len() > 64 {
                        break;
                    }
                    list.push(Entry { keys, flags, key_mask, flag_mask, next });
                    at += 12;
                }
                list
            })
            .collect();
        StateTable { states }
    }

    pub fn entries(&self, state: usize) -> &[Entry] {
        self.states.get(state).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn lookup(&self, state: usize, keys: u16, flags: u16) -> Option<Next> {
        let e = self.entries(state).iter().find(|e| e.matches(keys, flags))?;
        Some(Next { state: (e.next & 0x7fff) as usize, keep_step: e.next & 0x8000 != 0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(keys: u16, flags: u16, key_mask: u16, flag_mask: u16, next: u16) -> Entry {
        Entry { keys, flags, key_mask, flag_mask, next }
    }

    #[test]
    fn first_match_wins_and_masks_ignore_bits() {
        let t = StateTable {
            states: vec![vec![
                entry(0, 0x80, 0x3f, 0xff7f, 54),
                entry(0x11, 0x400, 0, 0x84c, 60),
                entry(1, 0, 0, 0x84c, 2),
                entry(0, 0, 0, 0, 6),
            ]],
        };
        // a vent, whatever the keys
        assert_eq!(t.lookup(0, key::LEFT | key::RUN, 0x80 | 0x4).map(|n| n.state), Some(54));
        // running left onto a paddle, past a door
        assert_eq!(t.lookup(0, key::LEFT | key::RUN, 0x400 | 0x4).map(|n| n.state), Some(60));
        // walking with a package under foot
        assert_eq!(t.lookup(0, key::LEFT, 0x800).map(|n| n.state), Some(2));
        // down as well: no exact match, the default
        assert_eq!(t.lookup(0, key::LEFT | key::DOWN, 0).map(|n| n.state), Some(6));
        assert_eq!(t.lookup(1, 0, 0), None);
    }

    #[test]
    fn original_tables() {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let Ok(exe) = Exe::load(&game) else {
            eprintln!("game files missing; skipped");
            return;
        };
        let t = StateTable::load(&exe);
        let next = |s, k, f| t.lookup(s, k, f).map(|n| n.state);
        // walking left: up jumps, ctrl runs, onto a left paddle running flings
        assert_eq!(next(2, key::LEFT | key::UP, 0), Some(12));
        assert_eq!(next(2, key::LEFT | key::RUN, 0), Some(4));
        assert_eq!(next(4, key::LEFT | key::RUN, 0x400), Some(60));
        // standing: up at a closed door, down over a package, a vent whatever the keys
        assert_eq!(next(6, key::UP, 0x8), Some(34));
        assert_eq!(next(7, key::DOWN, 0x800), Some(47));
        assert_eq!(next(6, key::LEFT, 0x80), Some(54));
        // forward: idle goes impatient, which keeps its step
        assert_eq!(next(0, key::IDLE, 0), Some(1));
        assert_eq!(t.lookup(1, key::IDLE, 0), Some(Next { state: 1, keep_step: true }));
        // a chimp facing left (0x1000) or right (0x2000) knocks the player over
        assert_eq!(next(0, 0, 0x1000), Some(51));
        assert_eq!(next(2, key::LEFT, 0x2000), Some(50));
        assert_eq!(next(7, key::RIGHT, 0x1000), Some(51));
        // mid-jump states have no table
        assert!(t.entries(12).is_empty());
    }
}
