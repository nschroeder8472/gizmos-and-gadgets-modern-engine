//! The electricity puzzle (DOS module 3083, entry `3083:08a1`).
//!
//! The board holds batteries, bulbs, switches and three-way junctions; the player adds
//! pieces from the sidebar and joins their terminals with wire from the spool. A piece
//! put down with a terminal touching another piece's free terminal joins it at once. The
//! puzzle is solved when every battery, bulb and switch from the sidebar is on the board,
//! every bulb lights, every switch is closed and in the circuit, and the switches matter:
//! opening one of them (or all of them together) puts a bulb out.
//!
//! Data: F 0x20bf + n, 280 bytes of words: five sidebar counts (battery, bulb, switch,
//! junction, wire), fifteen piece kinds (5 ends the list), fifteen x, fifteen y, then for
//! terminals 0, 1 and 2 of each piece the piece and terminal it is wired to (99 = none).
//! The data segment holds the sidebar layout (DS:0x24e6, 16 bytes per kind).
//!
//! Circuits (`3083:0129`, `3083:04c7`): from a bulb's terminal 0 the original walks the
//! wiring, always trying a piece's terminals in turn after the one it came in by, and
//! records every new way back to the bulb's other terminal. A bulb lights when some loop
//! without an open switch holds a working battery, no loop bypasses it with bare wire, and
//! all batteries on its loops face the same way. A battery is shorted when a loop through
//! it holds no load, or only junctions and batteries all facing the same way.

use macroquad::prelude::*;

use crate::assets::Assets;
use crate::puzzle_ui::{record_text, PuzzleUi};
use crate::puzzles::Outcome;
use crate::screen::Screen;
use crate::sound::Cues;

const PUZZLES: u16 = 0x20bf;
const COUNT: usize = 30;
const BACKGROUND: u16 = 0x20b2;
const PALETTE: u16 = 0x20b3;
/// Pictures by kind: battery, bulb, switch (open), junction, wire spool.
const PIECES: u16 = 0x20b7;
const DIGITS: u16 = 0x20b5;
/// Terminal ends: one for terminals at a piece's top, one for the rest.
const TERMINAL_TOP: u16 = 0x20b8;
const TERMINAL: u16 = 0x20b9;
const BULB_LIT: u16 = 0x20bb;
const SWITCH_ON: u16 = 0x20bc;
const HINT_PRESSED: u16 = 0x1095;
const HINT_PRESSED_AT: Vec2 = vec2(26.0, 13.0);
const HINTS: u16 = 0x20dd;
const INSTRUCTIONS: u16 = 0x20fb;
const BACKGROUND_Y: f32 = 10.0;
/// Screen regions (DS:0x24a4, 0x24ba, 0x24d0).
const SIDEBAR: Rect = Rect { x: 7.0, y: 67.0, w: 78.0, h: 94.0 };
const BOARD: Rect = Rect { x: 91.0, y: 17.0, w: 222.0, h: 135.0 };
const HINT: Rect = Rect { x: 26.0, y: 13.0, w: 35.0, h: 15.0 };
/// Where a piece may go (`3083:172a`).
const BOARD_LEFT: i32 = 91;
const BOARD_RIGHT: i32 = 311;
const BOARD_TOP: i32 = 19;
const BOARD_BOTTOM: i32 = 150;
const SLOTS: usize = 15;
const NONE: i32 = 99;
const BATTERY: usize = 0;
const BULB: usize = 1;
const SWITCH: usize = 2;
const JUNCTION: usize = 3;
const WIRE: usize = 4;
/// Paths the original has room for, and pieces per path.
const MAX_PATHS: usize = 10;
const PATH_LEN: usize = 20;
const PRESS_TICKS: f64 = 30.0;
const TICK: f64 = 1.0 / 145.65;

/// A terminal's geometry (`3083:1f35`): click box, wire point, terminal picture offset and
/// how far down (or up, when negative) it reaches to join a touching terminal.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub hot: (i32, i32, i32, i32),
    pub wire: (i32, i32),
    pub pic: (i32, i32),
    pub reach: i32,
}

const fn shape(hot: (i32, i32, i32, i32), wire: (i32, i32), pic: (i32, i32), reach: i32) -> Shape {
    Shape { hot, wire, pic, reach }
}

const NO_END: Shape = shape((0, 0, 0, 0), (0, 0), (0, 0), 0);

/// Terminal shapes per kind, from the code at `3083:1f67`, `1fd6`, `203e` and `20a7`.
pub const SHAPES: [[Shape; 3]; 4] = [
    [shape((9, 2, 8, 10), (14, 0), (10, -1), 6), shape((9, 53, 8, 10), (14, 60), (10, 54), -6), NO_END],
    [shape((0, 36, 8, 11), (5, 44), (1, 37), -6), shape((7, 33, 8, 9), (12, 39), (8, 33), -6), NO_END],
    [shape((5, 2, 9, 12), (11, 0), (7, -2), 6), shape((5, 48, 10, 12), (11, 57), (7, 51), -6), NO_END],
    [shape((-2, 1, 8, 8), (2, 0), (-1, -1), 6), shape((6, 6, 8, 8), (11, 5), (7, 4), 6), shape((1, 26, 8, 8), (6, 31), (2, 25), -6)],
];

/// A wire end: the piece and terminal at the other end, and how the wire came about:
/// 1 = drawn from this end (data wires are drawn from both), 3 = joined by touching,
/// 0 = the other end owns it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Link {
    pub piece: i32,
    pub end: usize,
    pub kind: u8,
}

const FREE: Link = Link { piece: NONE, end: 0, kind: 0 };

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub kind: usize,
    pub x: i32,
    pub y: i32,
    pub used: bool,
    pub on: bool,
    pub fixed: bool,
    pub links: [Link; 3],
}

impl Default for Piece {
    fn default() -> Self {
        Piece { kind: 0, x: 0, y: 0, used: false, on: false, fixed: false, links: [FREE; 3] }
    }
}

/// `3083:19a9` (the same test as the magnet puzzle's `35bb:0000`).
#[allow(clippy::too_many_arguments)]
fn overlap(x1: i32, y1: i32, w1: i32, h1: i32, x2: i32, y2: i32, w2: i32, h2: i32) -> bool {
    let axis = |a: i32, aw: i32, b: i32, bw: i32| {
        if bw < aw {
            (a <= b && b < a + aw) || (a < b + bw && b + bw <= a + aw)
        } else {
            (b <= a && a < b + bw) || (b < a + aw && a + aw <= b + bw)
        }
    };
    axis(x1, w1, x2, w2) && axis(y1, h1, y2, h2)
}

/// The circuit and its rules, without drawing.
#[derive(Clone, Debug)]
pub struct Circuit {
    pub pieces: [Piece; SLOTS],
    /// Sidebar counts by kind.
    pub sidebar: [i16; 5],
    /// Picture sizes of the four piece kinds.
    pub sizes: [(i32, i32); 4],
    shorted: [bool; SLOTS],
    on_loop: [bool; SLOTS],
}

impl Circuit {
    /// `3083:22bf`.
    pub fn parse(data: &[u8], sizes: [(i32, i32); 4]) -> Option<Circuit> {
        let w = |i: usize| data.get(2 * i..2 * i + 2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32);
        let mut c = Circuit { pieces: [Piece::default(); SLOTS], sidebar: [0; 5], sizes, shorted: [false; SLOTS], on_loop: [false; SLOTS] };
        for k in 0..5 {
            c.sidebar[k] = w(k)? as i16;
        }
        for i in 0..SLOTS {
            let kind = w(5 + i)?;
            if kind == 5 {
                break;
            }
            let slot = c.add(kind as usize, w(20 + i)?, w(35 + i)?)?;
            c.pieces[slot].fixed = true;
        }
        // the data's wiring replaces whatever touching terminals joined
        for e in 0..3 {
            for i in 0..SLOTS {
                let piece = w(50 + 30 * e + i)?;
                let end = w(65 + 30 * e + i)?;
                c.pieces[i].links[e] = if piece == NONE { FREE } else { Link { piece, end: end as usize % 3, kind: 1 } };
            }
        }
        for i in 0..SLOTS {
            for e in 0..3 {
                let l = c.pieces[i].links[e];
                if l.piece != NONE && (l.piece as usize) < SLOTS {
                    let back = &mut c.pieces[l.piece as usize].links[l.end];
                    back.piece = i as i32;
                    back.end = e;
                }
            }
        }
        Some(c)
    }

    fn link(&self, p: usize, e: usize) -> Option<(usize, usize)> {
        let l = self.pieces[p].links[e];
        (l.piece != NONE && (l.piece as usize) < SLOTS).then_some((l.piece as usize, l.end))
    }

    fn size(&self, kind: usize) -> (i32, i32) {
        self.sizes[kind.min(3)]
    }

    /// `3083:1e20`: puts a piece in the first free slot, then joins touching terminals.
    pub fn add(&mut self, kind: usize, x: i32, y: i32) -> Option<usize> {
        let slot = (0..SLOTS).find(|&i| !self.pieces[i].used)?;
        self.pieces[slot] = Piece { kind, x, y, used: true, ..Default::default() };
        self.join_touching(slot);
        Some(slot)
    }

    /// `3083:1850`.
    fn join_touching(&mut self, p: usize) {
        let kind = self.pieces[p].kind;
        for e in 0..3 {
            if self.pieces[p].links[e].piece != NONE || kind > JUNCTION {
                continue;
            }
            for q in 0..SLOTS {
                if !self.pieces[q].used || q == p || self.pieces[q].kind > JUNCTION {
                    continue;
                }
                for f in 0..3 {
                    if self.pieces[q].links[f].piece != NONE {
                        continue;
                    }
                    let (a, b) = (SHAPES[self.pieces[q].kind][f], SHAPES[kind][e]);
                    let (qx, qy, px, py) = (self.pieces[q].x, self.pieces[q].y, self.pieces[p].x, self.pieces[p].y);
                    if overlap(qx + a.wire.0 - 2, qy + a.wire.1, 3, a.reach, px + b.wire.0 - 2, py + b.wire.1, 3, b.reach) {
                        self.pieces[p].links[e] = Link { piece: q as i32, end: f, kind: 3 };
                        self.pieces[q].links[f] = Link { piece: p as i32, end: e, kind: 0 };
                    }
                }
            }
        }
    }

    /// `3083:172a`: can a piece of this kind go down here?
    pub fn can_place(&self, kind: usize, x: i32, y: i32) -> bool {
        let (w, h) = self.size(kind);
        if x < BOARD_LEFT || x + w > BOARD_RIGHT || y < BOARD_TOP || y + h > BOARD_BOTTOM {
            return false;
        }
        !self.pieces.iter().filter(|p| p.used).any(|p| {
            let (pw, ph) = self.size(p.kind);
            overlap(x, y + 7, w, h - 14, p.x, p.y + 7, pw, ph - 14)
        })
    }

    /// `3083:13c5`: takes a piece off the board, unwiring it. Wires drawn to it go back
    /// on the spool. Returns its kind; fixed pieces stay.
    pub fn take(&mut self, p: usize) -> Option<usize> {
        if self.pieces[p].fixed || !self.pieces[p].used {
            return None;
        }
        for e in 0..3 {
            let l = self.pieces[p].links[e];
            if l.piece == NONE {
                continue;
            }
            let q = l.piece as usize;
            if l.kind != 3 && self.pieces[q].links[l.end].kind != 3 {
                self.sidebar[WIRE] += 1;
            }
            self.pieces[q].links[l.end] = FREE;
            self.pieces[p].links[e] = FREE;
        }
        // the slot keeps its kind, as in the original
        self.pieces[p].used = false;
        self.pieces[p].on = false;
        Some(self.pieces[p].kind)
    }

    /// `3083:1b75`: the terminal whose click box holds a point.
    pub fn terminal_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        for (i, p) in self.pieces.iter().enumerate() {
            if !p.used || p.kind > JUNCTION {
                continue;
            }
            for e in 0..3 {
                let s = SHAPES[p.kind][e];
                let (hx, hy, hw, hh) = (p.x + s.hot.0, p.y + s.hot.1, s.hot.2, s.hot.3);
                if hw > 0 && x >= hx && x < hx + hw && y >= hy && y < hy + hh {
                    return Some((i, e));
                }
            }
        }
        None
    }

    /// Wires a free terminal to another free terminal; the second one draws the wire.
    pub fn wire(&mut self, a: (usize, usize), b: (usize, usize)) -> bool {
        if a == b || self.pieces[a.0].links[a.1].piece != NONE || self.pieces[b.0].links[b.1].piece != NONE {
            return false;
        }
        self.pieces[b.0].links[b.1] = Link { piece: a.0 as i32, end: a.1, kind: 0 };
        self.pieces[a.0].links[a.1] = Link { piece: b.0 as i32, end: b.1, kind: 1 };
        true
    }

    pub fn wire_point(&self, p: usize, e: usize) -> (i32, i32) {
        let pc = &self.pieces[p];
        let s = SHAPES[pc.kind.min(3)][e];
        (pc.x + s.wire.0, pc.y + s.wire.1)
    }

    /// `3083:0d97`: the wire under a point, taken off. Returns whether one was.
    pub fn unwire_at(&mut self, x: i32, y: i32) -> bool {
        for p in 0..SLOTS {
            if !self.pieces[p].used {
                continue;
            }
            for e in 0..3 {
                let l = self.pieces[p].links[e];
                if l.piece == NONE || l.kind == 0 {
                    continue;
                }
                let (x1, y1) = self.wire_point(p, e);
                let (x2, y2) = self.wire_point(l.piece as usize, l.end);
                if wire_hit(x, y, x1, y1, x2, y2) {
                    self.pieces[l.piece as usize].links[l.end] = FREE;
                    self.pieces[p].links[e] = FREE;
                    return true;
                }
            }
        }
        false
    }

    /// `3083:0129`/`04c7`: every new loop from piece `p`'s terminal 0 back to it, each
    /// ending with `p`; `None` when terminal 0 or 1 is free.
    pub fn loops(&self, p: usize) -> Option<Vec<Vec<usize>>> {
        let start = self.link(p, 0)?;
        self.link(p, 1)?;
        let mut rows: Vec<[i32; PATH_LEN]> = Vec::new();
        let mut guard = 0;
        'all: loop {
            let mut path: Vec<usize> = vec![start.0];
            let mut ends: Vec<usize> = vec![start.1];
            let (mut cur, mut e) = start;
            loop {
                guard += 1;
                if guard > 200_000 || path.len() >= PATH_LEN - 1 {
                    break 'all;
                }
                let mut found = false;
                loop {
                    // 3083:002b: skip free terminals and ones leading back into the
                    // path, except the way this piece was entered
                    let mut tries = 0;
                    loop {
                        e = (e + 1) % 3;
                        tries += 1;
                        let skip = match self.link(cur, e) {
                            None => true,
                            Some((q, _)) => path.contains(&q) && ends.last() != Some(&e),
                        };
                        if !skip || tries > 3 {
                            break;
                        }
                    }
                    let mut retry = false;
                    if let Some((q, qe)) = self.link(cur, e) {
                        if q == p {
                            if qe == 0 {
                                break 'all;
                            }
                            let known = rows.iter().any(|r| (0..path.len()).all(|i| r[i] == path[i] as i32));
                            if known {
                                retry = true;
                            } else {
                                let mut r = [-1; PATH_LEN];
                                for (i, &v) in path.iter().enumerate() {
                                    r[i] = v as i32;
                                }
                                r[path.len()] = p as i32;
                                rows.push(r);
                                found = true;
                                if rows.len() >= MAX_PATHS {
                                    break 'all;
                                }
                            }
                        }
                    }
                    if !retry {
                        break;
                    }
                    guard += 1;
                    if guard > 200_000 {
                        break 'all;
                    }
                }
                let Some((q, qe)) = self.link(cur, e) else { break 'all };
                let depth = path.len();
                if depth > 0 && path[depth - 1] == cur && ends[depth - 1] == e {
                    path.pop();
                    ends.pop();
                } else if !path.contains(&q) {
                    path.push(q);
                    ends.push(qe);
                }
                cur = q;
                e = qe;
                if found {
                    break;
                }
            }
        }
        Some(rows.iter().map(|r| r.iter().take_while(|&&v| v != p as i32 && v >= 0).map(|&v| v as usize).collect()).collect())
    }

    /// Whether battery `b`'s terminal 0 is wired to `prev`.
    fn faces(&self, b: usize, prev: usize) -> bool {
        self.pieces[b].links[0].piece == prev as i32
    }

    /// `3083:0129`: is battery `p` shorted?
    pub fn shorted(&self, p: usize) -> bool {
        let Some(loops) = self.loops(p) else { return false };
        let mut short = false;
        for path in &loops {
            let (mut load, mut open, mut other, mut batteries) = (false, false, false, 0);
            for &q in path {
                let k = self.pieces[q].kind;
                if k == BULB {
                    load = true;
                } else if k == BATTERY {
                    load = true;
                    batteries += 1;
                } else if k == SWITCH && !self.pieces[q].on {
                    open = true;
                }
                if k != JUNCTION && k != BATTERY {
                    other = true;
                }
            }
            if !load && !open {
                short = true;
            }
            if !other && batteries > 0 {
                let (mut changed, mut last) = (false, false);
                for (i, &q) in path.iter().enumerate() {
                    if self.pieces[q].kind == BATTERY {
                        let prev = if i == 0 { p } else { path[i - 1] };
                        let o = self.faces(q, prev);
                        if o != last {
                            changed = true;
                        }
                        last = o;
                    }
                }
                if !changed {
                    short = true;
                }
            }
        }
        short
    }

    /// `3083:0492`.
    fn find_shorts(&mut self) {
        for i in 0..SLOTS {
            if self.pieces[i].used && self.pieces[i].kind == BATTERY {
                self.shorted[i] = self.shorted(i);
            }
        }
    }

    /// `3083:04c7`: does bulb `p` light? Marks the pieces on its loops.
    pub fn lit(&mut self, p: usize) -> bool {
        if self.link(p, 0).is_none() || self.link(p, 1).is_none() {
            return false;
        }
        self.find_shorts();
        let loops = self.loops(p).unwrap_or_default();
        self.on_loop = [false; SLOTS];
        self.on_loop[p] = true;
        let (mut bad, mut lit, mut first) = (false, false, None);
        for path in &loops {
            let (mut open, mut battery, mut bulb) = (false, false, false);
            for (i, &q) in path.iter().enumerate() {
                self.on_loop[q] = true;
                let k = self.pieces[q].kind;
                if k == BATTERY && !self.shorted[q] {
                    battery = true;
                    let prev = if i == 0 { p } else { path[i - 1] };
                    let o = !self.faces(q, prev);
                    match first {
                        None => first = Some(o),
                        Some(f) if f != o => bad = true,
                        _ => {}
                    }
                } else if k == SWITCH && !self.pieces[q].on {
                    open = true;
                } else if k == BULB {
                    bulb = true;
                }
            }
            if !open {
                if battery {
                    lit = true;
                } else if !bulb {
                    bad = true;
                }
            }
        }
        !bad && lit
    }

    /// `3083:216e`: does every bulb slot light? Slots keep their kind when emptied.
    fn all_lit(&mut self) -> bool {
        (0..SLOTS).all(|i| self.pieces[i].kind != BULB || self.lit(i))
    }

    /// `3083:2196`.
    pub fn solved(&mut self) -> bool {
        if self.sidebar[BATTERY] != 0 || self.sidebar[BULB] != 0 || self.sidebar[SWITCH] != 0 || !self.all_lit() {
            return false;
        }
        let mut matters = false;
        let mut has_switch = false;
        let mut switches = Vec::new();
        for i in 0..SLOTS {
            let p = self.pieces[i];
            if p.kind == BATTERY && p.used {
                if !self.on_loop[i] {
                    return false;
                }
            } else if p.kind == SWITCH {
                if !self.on_loop[i] || !p.on {
                    return false;
                }
                has_switch = true;
                self.pieces[i].on = false;
                if !self.all_lit() {
                    matters = true;
                }
                self.pieces[i].on = true;
                switches.push(i);
            }
        }
        if switches.len() > 1 && !matters {
            for &i in &switches {
                self.pieces[i].on = false;
            }
            if !self.all_lit() {
                matters = true;
            }
            for &i in &switches {
                self.pieces[i].on = true;
            }
        }
        if !has_switch {
            matters = true;
        }
        matters
    }

    /// `3083:1327`: the switch lever box.
    pub fn lever_at(&self, p: usize, x: i32, y: i32) -> bool {
        let pc = &self.pieces[p];
        pc.kind == SWITCH && x >= pc.x + 7 && x < pc.x + 16 && y >= pc.y + 20 && y < pc.y + 36
    }

    /// The board piece under a point.
    pub fn piece_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..SLOTS).find(|&i| {
            let p = &self.pieces[i];
            let (w, h) = self.size(p.kind);
            p.used && x >= p.x && x < p.x + w && y >= p.y && y < p.y + h
        })
    }
}

/// `3083:0f18`: is a point on the three-pixel wire across from (x1, y1) and then down to
/// (x2, y2)?
fn wire_hit(px: i32, py: i32, x1: i32, y1: i32, x2: i32, y2: i32) -> bool {
    let inside = |rx: i32, ry: i32, w: i32, h: i32| px >= rx && px < rx + w && py >= ry && py < ry + h;
    (x1 < x2 && inside(x1, y1 - 1, x2 - x1 - 1, 3))
        || (x1 > x2 && inside(x2, y1 - 1, x1 - x2, 3))
        || (y1 < y2 && inside(x2 - 1, y1, 3, y2 - y1))
        || (y1 > y2 && inside(x2 - 1, y2, 3, y1 - y2))
}

#[derive(Clone, Copy, Debug, Default)]
struct Kind {
    pic: Vec2,
    digits: Vec2,
    hot: Vec2,
}

pub struct ElectricityScreen {
    pub number: usize,
    circuit: Circuit,
    start: Circuit,
    kinds: [Kind; 5],
    ui: PuzzleUi,
    /// The kind in hand (99 = none).
    held: usize,
    /// While wiring: the terminal the wire starts at.
    wiring: Option<(usize, usize)>,
    lit: [bool; SLOTS],
    mouse: Vec2,
    pressed: f64,
    solved: bool,
    hint: Vec<u8>,
    pub outcome: Option<Outcome>,
}

const EMPTY: usize = 99;
/// Sounds (`3083:08a1`): 0 a piece picked up (`13c5`, `15ad`), 1 a bulb lighting
/// (`0844`), 2 and 3 a switch closed and opened, 4 a piece put down (`172a`) or a wire
/// started or joined, 5 a wire taken off the board (`0d97`).
const SOUNDS: u16 = 0x11cc;
const CUES: Cues = Cues { hint: 11, exit: 12, fanfare: 7, score: 13 };

impl ElectricityScreen {
    pub fn new(assets: &mut Assets, number: usize) -> Option<Self> {
        let number = number % COUNT;
        let palette = assets.palette(&[PALETTE]);
        let instructions = record_text(assets, INSTRUCTIONS + number as u16);
        let ui = PuzzleUi::new(assets, palette, &instructions, vec2(HINT.x, HINT.y)).with_sounds(assets, SOUNDS, CUES);
        let mut sizes = [(0, 0); 4];
        for (k, s) in sizes.iter_mut().enumerate() {
            let v = ui.frame_size(assets, PIECES, k as i16)?;
            *s = (v.x as i32, v.y as i32);
        }
        let data = assets.res.get(tlc::ResourceId(PUZZLES + number as u16)).ok()?.data;
        let circuit = Circuit::parse(&data, sizes)?;
        let mut kinds = [Kind::default(); 5];
        for (k, kind) in kinds.iter_mut().enumerate() {
            let w = |i: u16| assets.exe.ds_word(0x24e6 + 16 * k as u16 + 2 * i).map(|v| v as i16 as f32);
            *kind = Kind { pic: vec2(w(0)?, w(1)?), digits: vec2(w(4)?, w(5)?), hot: vec2(w(6)?, w(7)?) };
        }
        let mut s = ElectricityScreen {
            number,
            start: circuit.clone(),
            circuit,
            kinds,
            ui,
            held: EMPTY,
            wiring: None,
            lit: [false; SLOTS],
            mouse: Vec2::ZERO,
            pressed: 0.0,
            solved: false,
            hint: record_text(assets, HINTS + number as u16),
            outcome: None,
        };
        s.relight_quietly();
        Some(s)
    }

    /// `3083:1c99`: works out which bulbs light. A bulb that comes on rings (`3083:0844`).
    fn relight(&mut self) {
        if self.relight_quietly() {
            self.ui.play(1, 4);
        }
    }

    /// Whether a bulb came on.
    fn relight_quietly(&mut self) -> bool {
        let mut on = false;
        for i in 0..SLOTS {
            let p = self.circuit.pieces[i];
            let lit = p.used && p.kind == BULB && self.circuit.lit(i);
            on |= lit && !self.lit[i];
            self.lit[i] = lit;
        }
        on
    }

    fn check(&mut self, assets: &Assets) {
        if !self.solved && self.circuit.solved() {
            self.solved = true;
            self.ui.show_solved(assets);
        }
        self.relight();
    }

    pub fn press(&mut self, assets: &Assets, p: Vec2) {
        self.mouse = p;
        if self.ui.overlay.take().is_some() {
            if self.solved {
                self.outcome = Some(Outcome::Solved { go_through: false });
            }
            return;
        }
        let (x, y) = (p.x as i32, p.y as i32);
        // 3083:0b15: finishing a wire
        if let Some(a) = self.wiring {
            if !BOARD.contains(p) {
                return;
            }
            match self.circuit.terminal_at(x, y) {
                Some(b) if b == a => self.wiring = None,
                Some(b) => {
                    if self.circuit.wire(a, b) {
                        self.wiring = None;
                        self.held = EMPTY;
                        self.ui.play(4, 3);
                        self.check(assets);
                    }
                }
                None => {
                    // a click off any terminal puts the wire back
                    self.wiring = None;
                    self.held = EMPTY;
                    self.circuit.sidebar[WIRE] += 1;
                    self.check(assets);
                }
            }
            return;
        }
        if self.held == EMPTY && HINT.contains(p) {
            let hint = self.hint.clone();
            self.ui.hint(&hint);
            self.pressed = PRESS_TICKS * TICK;
            return;
        }
        // 3083:15ad: a sidebar piece
        if self.held == EMPTY {
            for k in 0..5 {
                let at = self.kinds[k].pic;
                let size = self.ui_size(k);
                if Rect::new(at.x, at.y, size.0 as f32, size.1 as f32).contains(p) && self.circuit.sidebar[k] > 0 {
                    self.circuit.sidebar[k] -= 1;
                    self.held = k;
                    self.ui.play(0, 3);
                    return;
                }
            }
        }
        // 3083:156a: back to the sidebar
        if SIDEBAR.contains(p) {
            if self.held != EMPTY {
                self.circuit.sidebar[self.held] += 1;
                self.held = EMPTY;
            }
            return;
        }
        if !BOARD.contains(p) {
            return;
        }
        match self.held {
            // 3083:0b15: starting a wire at a free terminal
            WIRE => {
                if let Some(t) = self.circuit.terminal_at(x, y) {
                    if self.circuit.pieces[t.0].links[t.1].piece == NONE {
                        self.wiring = Some(t);
                        self.ui.play(4, 3);
                    }
                }
            }
            // 3083:08a1: a switch's lever, or taking a piece; 3083:0d97: taking a wire
            EMPTY => {
                if let Some(i) = self.circuit.piece_at(x, y) {
                    if self.circuit.lever_at(i, x, y) {
                        let on = &mut self.circuit.pieces[i].on;
                        *on = !*on;
                        let on = *on;
                        self.check(assets);
                        self.ui.play(if on { 2 } else { 3 }, 3);
                    } else if let Some(k) = self.circuit.take(i) {
                        self.held = k;
                        self.ui.play(0, 3);
                        self.relight();
                    }
                } else if self.circuit.unwire_at(x, y) {
                    self.held = WIRE;
                    self.ui.play(5, 3);
                    self.check(assets);
                }
            }
            // 3083:172a: putting a piece down
            k => {
                if self.circuit.can_place(k, x, y) && self.circuit.add(k, x, y).is_some() {
                    self.held = EMPTY;
                    self.relight();
                    self.ui.play(4, 3);
                }
            }
        }
    }

    fn ui_size(&self, kind: usize) -> (i32, i32) {
        match kind {
            WIRE => (38, 30),
            k => self.circuit.sizes[k],
        }
    }

    pub fn solve_now(&mut self, assets: &Assets) {
        self.solved = true;
        self.ui.show_solved(assets);
    }

    pub fn press_enter(&mut self, assets: &Assets) {
        if self.solved {
            self.ui.overlay = None;
            self.outcome = Some(Outcome::Solved { go_through: true });
        } else {
            self.press(assets, vec2(-1.0, -1.0));
        }
    }

    pub fn reset(&mut self) {
        if !self.solved {
            self.circuit = self.start.clone();
            self.held = EMPTY;
            self.wiring = None;
            self.relight_quietly();
        }
    }

    pub fn update(&mut self, assets: &Assets, scr: &Screen, dt: f64) {
        if let Some(m) = scr.mouse() {
            self.mouse = m;
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            let p = self.mouse;
            self.press(assets, p);
        }
        if is_key_pressed(KeyCode::Escape) && self.held == EMPTY {
            self.ui.leave();
            self.outcome = Some(Outcome::Left);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
            self.press_enter(assets);
        }
        self.tick(dt);
    }

    pub fn tick(&mut self, dt: f64) {
        self.ui.tick(dt);
        self.pressed = (self.pressed - dt).max(0.0);
    }

    /// `3083:10ac`: a wire three pixels thick, across at y1 and down at x2.
    fn draw_wire(&self, scr: &Screen, x1: i32, y1: i32, x2: i32, y2: i32) {
        let c = self.ui.color(1);
        let (x1, y1, x2, y2) = (x1 as f32, y1 as f32, x2 as f32, y2 as f32);
        if x1 != x2 {
            let (a, len) = if x1 < x2 { (x1, x2 - x1 + 1.0) } else { (x2, x1 - x2) };
            self.ui.fill(scr, Rect::new(a, y1 - 1.0, len, 3.0), c);
        }
        if y1 != y2 {
            let (a, len) = if y1 < y2 { (y1, y2 - y1) } else { (y2, y1 - y2) };
            self.ui.fill(scr, Rect::new(x2 - 1.0, a, 3.0, len), c);
        }
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        self.ui.draw_pic(assets, scr, BACKGROUND, vec2(0.0, BACKGROUND_Y));
        if self.pressed > 0.0 {
            self.ui.draw_pic(assets, scr, HINT_PRESSED, HINT_PRESSED_AT);
        }
        // 3083:163c: the sidebar with its counts
        for k in 0..5 {
            let n = self.circuit.sidebar[k];
            if n > 0 {
                let kind = self.kinds[k];
                self.ui.draw_frame(assets, scr, PIECES, k as i16, kind.pic);
                self.ui.draw_frame(assets, scr, DIGITS, n % 10, kind.digits);
                if n / 10 > 0 {
                    self.ui.draw_frame(assets, scr, DIGITS, n / 10, kind.digits - vec2(2.0, 0.0));
                }
            }
        }
        // 3083:1c99: the pieces, then 3083:0fcf: wires and terminals
        for (i, p) in self.circuit.pieces.iter().enumerate() {
            if !p.used {
                continue;
            }
            let at = vec2(p.x as f32, p.y as f32);
            match p.kind {
                BULB if self.lit[i] => self.ui.draw_pic(assets, scr, BULB_LIT, at),
                SWITCH if p.on => self.ui.draw_pic(assets, scr, SWITCH_ON, at),
                k => self.ui.draw_frame(assets, scr, PIECES, k as i16, at),
            }
        }
        for i in 0..SLOTS {
            let p = self.circuit.pieces[i];
            if !p.used {
                continue;
            }
            for e in 0..3 {
                let l = p.links[e];
                if l.piece == NONE {
                    continue;
                }
                if l.kind == 1 {
                    let (x1, y1) = self.circuit.wire_point(i, e);
                    let (x2, y2) = self.circuit.wire_point(l.piece as usize, l.end);
                    self.draw_wire(scr, x1, y1, x2, y2);
                }
                if l.kind != 0 {
                    for (q, f) in [(l.piece as usize, l.end), (i, e)] {
                        let pc = self.circuit.pieces[q];
                        let s = SHAPES[pc.kind.min(3)][f];
                        let pic = if s.pic.1 < 6 { TERMINAL_TOP } else { TERMINAL };
                        self.ui.draw_pic(assets, scr, pic, vec2((pc.x + s.pic.0) as f32, (pc.y + s.pic.1) as f32));
                    }
                }
            }
        }
        // the wire being laid follows the pointer
        if let Some((p, e)) = self.wiring {
            let (x1, y1) = self.circuit.wire_point(p, e);
            self.draw_wire(scr, x1, y1, self.mouse.x as i32, self.mouse.y as i32);
        }
        if self.held != EMPTY {
            let at = self.mouse - self.kinds[self.held].hot;
            self.ui.draw_frame(assets, scr, PIECES, self.held as i16, at.floor());
        }
        self.ui.draw_texts(assets, scr, BOARD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(i32, i32); 4] = [(24, 60), (24, 44), (19, 57), (11, 31)];

    fn empty() -> Circuit {
        Circuit { pieces: [Piece::default(); SLOTS], sidebar: [0; 5], sizes: SIZES, shorted: [false; SLOTS], on_loop: [false; SLOTS] }
    }

    /// A battery at slot 0 and a bulb at slot 1, far apart.
    fn battery_and_bulb() -> Circuit {
        let mut c = empty();
        c.add(BATTERY, 100, 60).unwrap();
        c.add(BULB, 220, 30).unwrap();
        c
    }

    #[test]
    fn a_closed_loop_lights_the_bulb() {
        let mut c = battery_and_bulb();
        assert!(c.wire((0, 0), (1, 0)));
        assert!(!c.lit(1));
        assert!(c.wire((0, 1), (1, 1)));
        assert!(c.lit(1));
        assert!(c.solved());
    }

    #[test]
    fn an_open_switch_puts_the_bulb_out() {
        let mut c = battery_and_bulb();
        let s = c.add(SWITCH, 160, 80).unwrap();
        c.wire((0, 0), (1, 0));
        c.wire((0, 1), (s, 0));
        c.wire((s, 1), (1, 1));
        assert!(!c.lit(1));
        c.pieces[s].on = true;
        assert!(c.lit(1));
        assert!(c.solved());
    }

    #[test]
    fn a_wire_across_the_bulb_shorts_it() {
        let mut c = battery_and_bulb();
        let j = c.add(JUNCTION, 160, 100).unwrap();
        let k = c.add(JUNCTION, 280, 100).unwrap();
        c.wire((0, 0), (j, 0));
        c.wire((j, 1), (1, 0));
        c.wire((0, 1), (k, 0));
        c.wire((k, 1), (1, 1));
        assert!(c.lit(1));
        // bare wire from one side of the bulb to the other
        c.wire((j, 2), (k, 2));
        assert!(!c.lit(1));
    }

    #[test]
    fn touching_terminals_join() {
        let mut c = empty();
        c.add(BATTERY, 120, 30).unwrap();
        // a switch whose top terminal reaches just past the battery's bottom one
        let s = c.add(SWITCH, 123, 87).unwrap();
        assert_eq!(c.pieces[s].links[0].piece, 0);
        assert_eq!(c.pieces[0].links[1].piece, s as i32);
    }

    #[test]
    fn taking_a_piece_returns_its_wires() {
        let mut c = battery_and_bulb();
        c.wire((0, 0), (1, 0));
        c.wire((0, 1), (1, 1));
        assert_eq!(c.take(1), Some(BULB));
        assert_eq!(c.sidebar[WIRE], 2);
        assert_eq!(c.pieces[0].links[0], FREE);
    }

    #[test]
    fn wires_can_be_picked_up() {
        let mut c = battery_and_bulb();
        c.wire((0, 0), (1, 0));
        // the wire runs across from the battery's terminal
        let (x1, y1) = c.wire_point(0, 0);
        assert!(c.unwire_at(x1 + 1, y1));
        assert_eq!(c.pieces[1].links[0], FREE);
    }

    /// Every puzzle loads, and the first one solves with one wire.
    #[test]
    fn puzzles_load() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let Ok(res) = tlc::ResourceSet::open_dir(&dir, "gizmo") else { return };
        for n in 0..COUNT {
            let data = res.get(tlc::ResourceId(PUZZLES + n as u16)).unwrap().data;
            let mut c = Circuit::parse(&data, SIZES).unwrap();
            let placed = c.pieces.iter().filter(|p| p.used).count();
            assert!(placed + c.sidebar[..4].iter().sum::<i16>() as usize > 0, "puzzle {n} is empty");
            if n == 0 {
                assert!(!c.solved());
                c.sidebar[WIRE] -= 1;
                assert!(c.wire((0, 1), (1, 1)));
                assert!(c.solved());
            }
        }
    }
}
