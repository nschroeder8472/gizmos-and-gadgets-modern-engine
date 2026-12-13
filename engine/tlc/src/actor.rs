//! Animation definitions ("actors") and placement lists.
//!
//! An animation definition is stored as an `A` or `S` record. Layout (all words little-endian):
//!
//! ```text
//! 0x00  25 words of header; the engine reuses most as runtime state.
//!       word 0x0c = resource id of the frame group, word 0x16 = sequence count n
//! 0x32  n far-pointer slots (filled at load time)
//!       n sequences, each: 5-word header (word 0 = speed, word 4 = step count),
//!       then `count` steps of 5 words: op, a, b, flags, slot
//! ```
//!
//! A step with `op >= 0` shows frame `op` of the group at `base + (a, b)` and ends the tick.
//! Negative ops are commands, see [`Op`]. Recovered from `174b:001a` in `ssg.exe`.

use crate::{u16le, Error, ResourceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub op: i16,
    pub a: i16,
    pub b: i16,
    pub flags: u16,
}

/// Decoded meaning of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Show frame `frame` at base + (dx, dy) and end the tick.
    Frame { frame: u16, dx: i16, dy: i16, flags: u16 },
    /// -1000: animation finished; the actor is removed.
    End,
    /// -2: animation finished; the actor stays on its last frame.
    Hold,
    /// -1: jump to step 0.
    Restart,
    /// -4: jump to step n.
    Goto(u16),
    /// -8: hide the actor for this tick.
    Hide,
    /// -14 / -15: set base x / base y.
    SetX(i16),
    SetY(i16),
    /// -12: add to base x (wrapping within limits the engine sets at run time).
    AddX(i16),
    /// -34 / -35: base x / base y = random value in [lo, hi).
    RandomX(i16, i16),
    RandomY(i16, i16),
    /// -36: play sound `id` (b carries channel and volume).
    Sound(i16, i16),
    /// -37: stop sound.
    StopSound(i16),
    /// -45: wait until sound finishes.
    WaitSound(i16),
    /// -39: stay hidden for n seconds.
    Sleep(i16),
    Unknown(i16),
}

impl Step {
    pub fn decode(&self) -> Op {
        match self.op {
            f if f >= 0 => Op::Frame { frame: f as u16, dx: self.a, dy: self.b, flags: self.flags },
            -1000 => Op::End,
            -2 => Op::Hold,
            -1 => Op::Restart,
            -4 => Op::Goto(self.a as u16),
            -8 => Op::Hide,
            -14 => Op::SetX(self.a),
            -15 => Op::SetY(self.a),
            -12 => Op::AddX(self.a),
            -34 => Op::RandomX(self.a, self.b),
            -35 => Op::RandomY(self.a, self.b),
            -36 => Op::Sound(self.a, self.b),
            -37 => Op::StopSound(self.a),
            -45 => Op::WaitSound(self.a),
            -39 => Op::Sleep(self.a),
            other => Op::Unknown(other),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Sequence {
    /// Game frames to wait between steps, minus one.
    pub speed: i16,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug)]
pub struct AnimDef {
    pub frames: ResourceId,
    pub sequences: Vec<Sequence>,
}

fn i16le(d: &[u8], o: usize) -> Result<i16, Error> {
    u16le(d, o).map(|v| v as i16)
}

impl AnimDef {
    pub fn parse(d: &[u8]) -> Result<Self, Error> {
        let frames = ResourceId(u16le(d, 0x18)?);
        let n = u16le(d, 0x2c)? as usize;
        if n == 0 || n > 64 {
            return Err(Error::Corrupt("animation: bad sequence count"));
        }
        let mut o = 0x32 + n * 4;
        let mut sequences = Vec::with_capacity(n);
        for _ in 0..n {
            let speed = i16le(d, o)?;
            let count = u16le(d, o + 8)? as usize;
            o += 10;
            let mut steps = Vec::with_capacity(count);
            for _ in 0..count {
                steps.push(Step { op: i16le(d, o)?, a: i16le(d, o + 2)?, b: i16le(d, o + 4)?, flags: u16le(d, o + 6)? });
                o += 10;
            }
            sequences.push(Sequence { speed, steps });
        }
        if o != d.len() {
            return Err(Error::Corrupt("animation: size mismatch"));
        }
        Ok(AnimDef { frames, sequences })
    }
}

/// An `I` record: a placement `(x, y)`, or `None` for the `ff ff` list terminator.
pub fn placement(d: &[u8]) -> Result<Option<(i16, i16)>, Error> {
    if d.first() == Some(&0xFF) {
        return Ok(None);
    }
    Ok(Some((i16le(d, 0)?, i16le(d, 2)?)))
}
