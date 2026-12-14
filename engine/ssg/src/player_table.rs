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
        Self::load_at(exe, TABLES, STATES)
    }

    fn load_at(exe: &Exe, tables: u16, count: usize) -> Self {
        let states = (0..count)
            .map(|s| {
                let mut list = Vec::new();
                let Some(mut at) = exe.ds_word(tables + 2 * s as u16).filter(|&p| p != 0) else { return list };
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

/// A chimp's random choice (DS:0x1d2e, `2a80:0112`): with `probability` in 1000 each
/// frame, when the probe finds `mask` (or always, `dx` -1), go to `next`. The probe is the
/// chimp's frame stretched `dx` ahead; mask 4 (an open puzzle door) probes the middle
/// 4 pixels and only once the door timer has run out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub dx: i16,
    pub mask: u16,
    pub probability: i16,
    pub next: i16,
    pub disabled: bool,
}

/// Per chimp state: its random choices (None: no change; `keep`: the state stays, then
/// the flag table), and the flag table of the state chosen (DS:0x1f10, entries as the
/// player's but with no keys).
#[derive(Clone, Debug, Default)]
pub struct ChimpTables {
    choices: Vec<Option<(bool, i16, Vec<Choice>)>>,
    flags: StateTable,
}

const CHIMP_CHOICES: u16 = 0x1d2e;
const CHIMP_FLAGS: u16 = 0x1f10;
const CHIMP_STATES: usize = 36;

impl ChimpTables {
    pub fn load(exe: &Exe) -> Self {
        let choices = (0..CHIMP_STATES)
            .map(|st| {
                let p = exe.ds_word(CHIMP_CHOICES + 2 * st as u16).filter(|&p| p != 0)?;
                let w = |o: u16| exe.ds_word(p + 2 * o).unwrap_or(0) as i16;
                if w(0) == -2 {
                    return Some((true, -1, Vec::new()));
                }
                let n = w(3).clamp(0, 16) as u16;
                let list = (0..n)
                    .map(|i| {
                        let e = |o: u16| w(6 + 6 * i + o);
                        Choice { dx: e(0), mask: e(1) as u16, probability: e(3), next: e(4), disabled: e(5) != 0 }
                    })
                    .collect();
                Some((false, w(4), list))
            })
            .collect();
        let mut flags = StateTable::load_at(exe, CHIMP_FLAGS, CHIMP_STATES);
        // entries with keys never match a chimp
        for list in flags.states.iter_mut() {
            list.retain(|e| e.keys == 0);
        }
        ChimpTables { choices, flags }
    }

    /// The random choices of a state: (keep the state, default next state, choices).
    pub fn choices(&self, state: usize) -> Option<&(bool, i16, Vec<Choice>)> {
        self.choices.get(state)?.as_ref()
    }

    pub fn flag_state(&self, state: usize, flags: u16) -> Option<usize> {
        self.flags.lookup(state, 0, flags).map(|n| n.state)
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

        let c = ChimpTables::load(&exe);
        // walking left: mostly keeps walking; a package underfoot is always picked up
        let (keep, default, list) = c.choices(2).unwrap();
        assert!(!keep);
        assert_eq!(*default, 2);
        assert_eq!(list.last(), Some(&Choice { dx: 0, mask: 0x800, probability: 1000, next: 28, disabled: false }));
        // standing forward: half the time left, else right
        assert_eq!(c.choices(0).map(|c| (c.1, c.2[0].next, c.2[0].probability)), Some((3, 2, 500)));
        // a hole underfoot, a hole to the room below, a banana
        assert_eq!(c.flag_state(2, 0x1), Some(26));
        assert_eq!(c.flag_state(3, 0x2), Some(33));
        assert_eq!(c.flag_state(3, 0x1000), Some(31));
        assert_eq!(c.flag_state(2, 0), None);
        assert!(c.choices(26).unwrap().0);
    }
}
