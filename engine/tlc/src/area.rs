//! Warehouse maps ("AREA"): the large `A` records 0347-034f, one per building level
//! (table at DS:0x9e8, loader `1622:0085`).
//!
//! Layout, after ArcaneNibble's `widgets_and_doodads/area.py` (Win32 build), with the DOS
//! entry sizes:
//!
//! ```text
//! u16 room_count
//! per room:
//!   0x120-byte header (words): 0 flags (bit 0 = obverse/front view),
//!     1..=4 static object counts (4 layers), 5..=8 animated object counts (4 layers),
//!     9..=14 obstacle counts (6 floor levels), 0x1b..=0x20 left jumps, 0x2d..=0x32 right jumps,
//!     0x52..=0x57 collision counts per level, 0x58..=0x5d their start indices,
//!     0x5e.. 50 collision entries
//!   static objects, layers 3, 2, 1, 0: 16 words each
//!   animated objects, layers 0..=3: 36 words each
//!   obstacles, left jumps, right jumps: 5 words each, grouped by level
//! ```

use crate::{u16le, Error, ResourceId};

fn w(d: &[u8], o: usize) -> Result<i16, Error> {
    u16le(d, o).map(|v| v as i16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect16 {
    pub x: i16,
    pub y: i16,
    pub w: i16,
    pub h: i16,
}

/// A static room object: a picture, plus optional collision box and behaviour.
#[derive(Clone, Debug)]
pub struct StaticObject {
    pub layer: u8,
    /// Bit 1: drawn mirrored.
    pub flags: u16,
    pub gfx: Rect16,
    /// Picture: a top-level image or a group (first frame).
    pub sprite: ResourceId,
    pub kind: i16,
    /// Room reached through this object (doors), or other per-kind value.
    pub target: i16,
    pub coll_flags: u16,
    pub coll: Rect16,
}

/// An animated room object: vents (collision flag 0x80), trampolines (0x100) and paddles
/// (0x200/0x400) in the six-floor rooms. Some fields are not decoded yet (`raw`).
#[derive(Clone, Debug)]
pub struct AnimatedObject {
    pub layer: u8,
    pub flags: u16,
    pub gfx: Rect16,
    pub sprite: ResourceId,
    pub kind: i16,
    /// Game frames per animation frame.
    pub speed: i16,
    /// Frame indices into the sprite group (word 19 on), ended by a negative word.
    pub sequence: Vec<i16>,
    /// The sequence repeats on its own (ended by -1, vents); otherwise (-3) it plays once
    /// when the player sets it off.
    pub looped: bool,
    pub coll_flags: u16,
    pub coll: Rect16,
    pub raw: Vec<i16>,
}

/// Five words per floor level. Obstacles: (flags, x, y, w, h). Jump tables: a jump state
/// `a` started with the player's x in `b..b + c` lands on animated object `e`.
#[derive(Clone, Copy, Debug)]
pub struct LevelRecord {
    pub level: u8,
    pub a: i16,
    pub b: i16,
    pub c: i16,
    pub d: i16,
    pub e: i16,
}

/// An entry of a floor's collision list: the object the player is tested against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollRef {
    /// Index into `Room::statics`.
    Static(usize),
    /// Index into `Room::animated`.
    Animated(usize),
}

#[derive(Clone, Debug)]
pub struct Room {
    pub flags: u16,
    /// Per floor level (0..6), the objects tested for collisions, in the order the
    /// original tests them (`1adb:03b0` stops at the first one hit).
    pub collisions: Vec<Vec<CollRef>>,
    pub statics: Vec<StaticObject>,
    pub animated: Vec<AnimatedObject>,
    pub obstacles: Vec<LevelRecord>,
    pub left_jumps: Vec<LevelRecord>,
    pub right_jumps: Vec<LevelRecord>,
}

impl Room {
    pub fn is_obverse(&self) -> bool {
        self.flags & 1 != 0
    }
}

#[derive(Clone, Debug)]
pub struct Area {
    pub rooms: Vec<Room>,
}

fn rect(d: &[u8], o: usize) -> Result<Rect16, Error> {
    Ok(Rect16 { x: w(d, o)?, y: w(d, o + 2)?, w: w(d, o + 4)?, h: w(d, o + 6)? })
}

impl Area {
    pub fn parse(d: &[u8]) -> Result<Self, Error> {
        let n = u16le(d, 0)? as usize;
        if n == 0 || n > 16 {
            return Err(Error::Corrupt("area: bad room count"));
        }
        let mut o = 2;
        let mut rooms = Vec::with_capacity(n);
        for _ in 0..n {
            let h = o;
            let hw = |i: usize| w(d, h + i * 2);
            let flags = hw(0)? as u16;
            o += 0x120;
            let mut statics = Vec::new();
            for layer in (0..4u8).rev() {
                for _ in 0..hw(1 + layer as usize)? {
                    statics.push(StaticObject {
                        layer,
                        flags: w(d, o)? as u16,
                        gfx: rect(d, o + 2)?,
                        sprite: ResourceId(u16le(d, o + 14)?),
                        kind: w(d, o + 16)?,
                        target: w(d, o + 18)?,
                        coll_flags: w(d, o + 22)? as u16,
                        coll: rect(d, o + 24)?,
                    });
                    o += 32;
                }
            }
            let mut animated = Vec::new();
            for layer in 0..4u8 {
                for _ in 0..hw(5 + layer as usize)? {
                    let raw = (0..36).map(|i| w(d, o + i * 2)).collect::<Result<Vec<_>, _>>()?;
                    let seq_end = (19..30).find(|&i| raw[i] < 0).unwrap_or(30);
                    animated.push(AnimatedObject {
                        layer,
                        flags: raw[0] as u16,
                        gfx: Rect16 { x: raw[1], y: raw[2], w: raw[3], h: raw[4] },
                        sprite: ResourceId(raw[7] as u16),
                        kind: raw[8],
                        speed: raw[9],
                        sequence: raw[19..seq_end].to_vec(),
                        looped: raw.get(seq_end) == Some(&-1),
                        coll_flags: raw[31] as u16,
                        coll: Rect16 { x: raw[32], y: raw[33], w: raw[34], h: raw[35] },
                        raw,
                    });
                    o += 72;
                }
            }
            let mut lists: [Vec<LevelRecord>; 3] = Default::default();
            for (list, base) in lists.iter_mut().zip([9usize, 0x1b, 0x2d]) {
                for level in 0..6u8 {
                    for _ in 0..hw(base + level as usize)? {
                        list.push(LevelRecord { level, a: w(d, o)?, b: w(d, o + 2)?, c: w(d, o + 4)?, d: w(d, o + 6)?, e: w(d, o + 8)? });
                        o += 10;
                    }
                }
            }
            let [obstacles, left_jumps, right_jumps] = lists;
            // entries: bit 15 unused, bit 14 animated, bits 0-1 the layer, the rest the
            // index within the layer
            let static_counts = (0..4).map(|l| hw(1 + l)).collect::<Result<Vec<_>, _>>()?;
            let animated_counts = (0..4).map(|l| hw(5 + l)).collect::<Result<Vec<_>, _>>()?;
            let mut collisions = Vec::with_capacity(6);
            for level in 0..6 {
                let (count, start) = (hw(0x52 + level)?.max(0) as usize, hw(0x58 + level)?.max(0) as usize);
                let mut list = Vec::new();
                for i in start..(start + count).min(50) {
                    let e = hw(0x5e + i)? as u16;
                    if e & 0x8000 != 0 {
                        continue;
                    }
                    let (layer, index) = ((e & 3) as usize, ((e & 0x3fff) >> 2) as usize);
                    let r = if e & 0x4000 != 0 {
                        let before: i16 = animated_counts[..layer].iter().sum();
                        CollRef::Animated(before as usize + index)
                    } else {
                        let before: i16 = static_counts[layer + 1..].iter().sum();
                        CollRef::Static(before as usize + index)
                    };
                    list.push(r);
                }
                collisions.push(list);
            }
            rooms.push(Room { flags, collisions, statics, animated, obstacles, left_jumps, right_jumps });
        }
        if o != d.len() {
            return Err(Error::Corrupt("area: size mismatch"));
        }
        Ok(Area { rooms })
    }
}
