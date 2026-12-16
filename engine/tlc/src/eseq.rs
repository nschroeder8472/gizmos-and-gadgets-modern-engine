//! Entity scripts ("ESEQ" in the Win32 build): the animation and movement scripts of the
//! warehouse player, chimps and bananas. In the DOS files they are `S` records, for example
//! 1033 (player, three-floor rooms, frames 1031) and 1034 (player, six-floor rooms,
//! frames 1032).
//!
//! Layout, after ArcaneNibble's `widgets_and_doodads/eseq.py`:
//!
//! ```text
//! u16 n; u16 width[n]; u16 height[n]      frame sizes of the matching sprite group
//! u16 state_count
//! per state: i16 speed, i16 direction, u32 (runtime pointer), u16 op_count,
//!            op_count x 5 words: frame >= 0: (frame, dx, dy, flags, _)
//!                                command < 0: (-command, a, b, _, _)
//! ```
//!
//! For a frame, `dx` moves the entity and `dy` is the drawing offset below its position;
//! flag bit 1 draws the frame mirrored.

use crate::{u16le, Error};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EOp {
    Frame { frame: u16, dx: i16, dy: i16, flags: u16 },
    /// A command: its number (positive), and two arguments.
    Cmd { cmd: u16, a: i16, b: i16 },
}

/// Command numbers, named after the Win32 notes.
pub mod cmd {
    pub const RESTART: u16 = 1;
    pub const GOTO: u16 = 4;
    pub const CHANGE_STATE: u16 = 6;
    pub const RESTORE_STATE: u16 = 7;
    pub const HIDE: u16 = 8;
    /// Sets off the animation of the object the player is using (trampoline, paddle).
    pub const ANIMATE_OBJECT: u16 = 9;
    pub const PICK_UP: u16 = 10;
    pub const TRANSITION: u16 = 11;
    pub const MOVE_DX: u16 = 12;
    pub const MOVE_DY: u16 = 13;
    pub const SET_X: u16 = 14;
    pub const SET_Y: u16 = 15;
    /// x = object x + a (a = -32768: keep x).
    pub const ALIGN_OBJECT: u16 = 21;
    /// Removes a banana that landed on the floor.
    pub const BANANA_LANDED: u16 = 25;
    /// Throws a banana: banana script state a, at x + b.
    pub const THROW_BANANA: u16 = 27;
    /// a = 0 turns the entity's collisions off, 1 on.
    pub const SET_COLLISION: u16 = 28;
    pub const HIT_BY_CHIMP: u16 = 29;
    /// Removes the banana a chimp caught.
    pub const BANANA_EATEN: u16 = 30;
    pub const LOOP_BEGIN: u16 = 31;
    pub const LOOP: u16 = 32;
    /// Plays sound a of the room's group; b: loop flag (high byte) and priority.
    pub const SOUND: u16 = 36;
    /// Stops sound a of the room's group.
    pub const STOP_SOUND: u16 = 37;
    pub const DROP_PART: u16 = 33;
    pub const ALIGN_HOLE_LEFT: u16 = 40;
    pub const ALIGN_HOLE_RIGHT: u16 = 41;
    pub const GOTO_IF_HOLE: u16 = 42;
    /// A new player hint (`1834:054a`): `a` the hint, or -1 for the warehouse's moving
    /// hint (0x104b with chimps, 0x1055 without), put off 5 ticks.
    pub const HINT: u16 = 43;
    pub const SET_X_RIGHT: u16 = 46;
    pub const END: u16 = 1000;
}

#[derive(Clone, Debug)]
pub struct EState {
    /// Game frames per script step.
    pub speed: i16,
    /// Negative: facing or moving left; positive: right.
    pub direction: i16,
    pub ops: Vec<EOp>,
}

#[derive(Clone, Debug)]
pub struct Eseq {
    pub sizes: Vec<(u16, u16)>,
    pub states: Vec<EState>,
}

impl Eseq {
    pub fn parse(d: &[u8]) -> Result<Self, Error> {
        let w = |o: usize| u16le(d, o);
        let n = w(0)? as usize;
        let mut sizes = Vec::with_capacity(n);
        for i in 0..n {
            sizes.push((w(2 + i * 2)?, w(2 + (n + i) * 2)?));
        }
        let mut o = 2 + n * 4;
        let count = w(o)? as usize;
        o += 2;
        let mut states = Vec::with_capacity(count);
        for _ in 0..count {
            let speed = w(o)? as i16;
            let direction = w(o + 2)? as i16;
            let ops_n = w(o + 8)? as usize;
            o += 10;
            let mut ops = Vec::with_capacity(ops_n);
            for _ in 0..ops_n {
                let v = |i: usize| w(o + i * 2).map(|x| x as i16);
                let op = v(0)?;
                ops.push(if op >= 0 {
                    EOp::Frame { frame: op as u16, dx: v(1)?, dy: v(2)?, flags: v(3)? as u16 }
                } else {
                    EOp::Cmd { cmd: op.unsigned_abs(), a: v(1)?, b: v(2)? }
                });
                o += 10;
            }
            states.push(EState { speed, direction, ops });
        }
        if d[o.min(d.len())..].iter().any(|&b| b != 0) {
            return Err(Error::Corrupt("eseq: trailing data"));
        }
        Ok(Eseq { sizes, states })
    }

    pub fn size(&self, frame: usize) -> (i32, i32) {
        self.sizes.get(frame).map(|&(w, h)| (w as i32, h as i32)).unwrap_or((0, 0))
    }
}
