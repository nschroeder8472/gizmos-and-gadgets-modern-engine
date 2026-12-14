//! Which puzzle a closed door asks for (DOS `38e2:0000`).
//!
//! Doors do not have puzzles of their own. Each time the player walks into a closed
//! puzzle door the game picks a puzzle type at random, `rand() * 8 / 0x8000` (`38e2:01e8`),
//! then a puzzle of that type (`38e2:0202`):
//! - normally the first three unsolved puzzles of the type, in order, are the candidates,
//!   and one of them is picked at random; a type with none left is rejected and the type
//!   is drawn again;
//! - once fewer than five puzzles are unsolved over all types (`38e2:019e`), any puzzle of
//!   the type can come up.
//!
//! The result of the puzzle module is stored in the table at DS:0x45d0 (8 types x 33
//! words) when the entry was still 0, so a puzzle counts as solved from then on.

use crate::anim::Rng;

/// How a puzzle screen ended.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Outcome {
    /// Solved; `go_through` when the player pressed Enter on the solved message ("Press
    /// Enter to go through the door", DS:0xb144), otherwise they stay in front of the door.
    /// The engine also goes through on a click on the message; the original seems to leave
    /// the player in front of the door then, which in play felt like being thrown out.
    Solved { go_through: bool },
    Left,
}

/// Puzzle types in the order of the dispatch in `38e2:00d4`, with their overlay modules.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PuzzleType {
    Electricity,     // 3083
    SimpleMachines,  // 3938
    Jigsaw,          // 3a4a
    Gear,            // 3b2f
    Balance,         // 32fe
    Force,           // 3797
    Energy,          // 33cd
    Magnet,          // 35bb
}

pub const TYPES: [PuzzleType; 8] = [
    PuzzleType::Electricity,
    PuzzleType::SimpleMachines,
    PuzzleType::Jigsaw,
    PuzzleType::Gear,
    PuzzleType::Balance,
    PuzzleType::Force,
    PuzzleType::Energy,
    PuzzleType::Magnet,
];

impl PuzzleType {
    pub fn name(self) -> &'static str {
        match self {
            PuzzleType::Electricity => "electricity",
            PuzzleType::SimpleMachines => "simple machines",
            PuzzleType::Jigsaw => "jigsaw",
            PuzzleType::Gear => "gear",
            PuzzleType::Balance => "balance",
            PuzzleType::Force => "force",
            PuzzleType::Energy => "energy",
            PuzzleType::Magnet => "magnet",
        }
    }
}

/// A 15-bit value like the C library's `rand()`.
fn rand15(rng: &mut Rng) -> u32 {
    rng.next() >> 17
}

/// `rand() * n / 0x8000`, the game's way of picking one of n.
fn pick(rng: &mut Rng, n: usize) -> usize {
    (rand15(rng) as usize * n) >> 15
}

/// Solved puzzles of every type.
pub struct Book {
    solved: Vec<Vec<bool>>,
}

impl Book {
    /// `counts`: puzzles per type, from DS:0x3334.
    pub fn new(counts: &[u16]) -> Self {
        Book { solved: TYPES.iter().enumerate().map(|(i, _)| vec![false; counts.get(i).copied().unwrap_or(0) as usize]).collect() }
    }

    /// Per type, which puzzles are solved (for saving).
    pub fn solved(&self) -> &[Vec<bool>] {
        &self.solved
    }

    /// Takes over a saved game's solved puzzles, as far as the types have puzzles.
    pub fn restore(&mut self, saved: &[Vec<bool>]) {
        for (mine, theirs) in self.solved.iter_mut().zip(saved) {
            for (m, &t) in mine.iter_mut().zip(theirs) {
                *m = t;
            }
        }
    }

    pub fn mark_solved(&mut self, t: PuzzleType, n: usize) {
        if let Some(s) = self.solved.get_mut(t as usize).and_then(|v| v.get_mut(n)) {
            *s = true;
        }
    }

    fn unsolved_total(&self) -> usize {
        self.solved.iter().flatten().filter(|s| !**s).count()
    }

    /// Picks the puzzle behind a closed door. `allowed` limits the types (the engine only
    /// draws again when it lands on a type it cannot play yet, as the original does for a
    /// type with nothing left).
    pub fn choose(&self, rng: &mut Rng, allowed: impl Fn(PuzzleType) -> bool) -> Option<(PuzzleType, usize)> {
        if !TYPES.iter().any(|&t| allowed(t) && !self.solved[t as usize].is_empty()) {
            return None;
        }
        let any = self.unsolved_total() < 5;
        loop {
            let t = TYPES[pick(rng, TYPES.len())];
            let list = &self.solved[t as usize];
            if !allowed(t) || list.is_empty() {
                continue;
            }
            if any {
                return Some((t, pick(rng, list.len())));
            }
            let candidates: Vec<usize> = list.iter().enumerate().filter(|(_, s)| !**s).map(|(i, _)| i).take(3).collect();
            if !candidates.is_empty() {
                return Some((t, candidates[pick(rng, candidates.len())]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_among_first_three_unsolved() {
        let mut book = Book::new(&[30, 20, 20, 31, 32, 30, 28, 30]);
        let mut rng = Rng::new(7);
        let energy = |t| t == PuzzleType::Energy;
        for _ in 0..50 {
            let (t, n) = book.choose(&mut rng, energy).unwrap();
            assert_eq!(t, PuzzleType::Energy);
            assert!(n < 3);
        }
        book.mark_solved(PuzzleType::Energy, 0);
        book.mark_solved(PuzzleType::Energy, 2);
        for _ in 0..50 {
            let (_, n) = book.choose(&mut rng, energy).unwrap();
            assert!([1, 3, 4].contains(&n));
        }
    }
}
