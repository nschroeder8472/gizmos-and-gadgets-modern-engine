//! The magnet puzzle (DOS module 35bb, entry `35bb:1c03`).
//!
//! The table shows an outline; the player takes bar and horseshoe magnets from the
//! sidebar, turns them with the ROTATE button and puts them on the table. Every time a
//! magnet is put down or picked up, the magnets pull on and push each other until they
//! stop or stick together. The puzzle is solved when a magnet of the right shape and
//! direction lies on every outline.
//!
//! Data: D 0x11a1 holds 30 target counts, then 320 bytes per puzzle of 8-byte targets
//! (x, y, direction, horseshoe). Puzzle n uses the data at DS:0x2ae4[n] - 1, with the
//! hint T 0x11a6 + DS:0x2ae4[n]. The executable's data segment holds the sidebar counts
//! (DS:0x2a8a, three bytes per data index), the sidebar picture and count positions
//! (DS:0x29e2, 0x29ee) and the six pole points of every magnet picture (DS:0x29fa,
//! 12 bytes per kind x 4 + direction; the first three are one pole, the last three the
//! other, -1 = unused).
//!
//! Magnets (`35bb:06ba`): each pole of a magnet feels every pole of every other magnet
//! nearer than 18 pixels: like poles push it away and unlike poles pull it, with a
//! strength of (18 - distance)^3. A magnet whose pole touches an unlike pole (one pixel
//! apart along an axis) sticks. `35bb:0efc` moves magnets one pixel at a time once their
//! gathered force passes a threshold that depends on the step; magnets never leave the
//! table or overlap.

use macroquad::prelude::*;

use crate::assets::Assets;
use crate::puzzle_ui::{record_text, PuzzleUi};
use crate::puzzles::Outcome;
use crate::screen::Screen;
use crate::sound::Cues;

const PUZZLES: u16 = 0x11a1;
const BACKGROUND: u16 = 0x119f;
const PALETTE: u16 = 0x11a0;
/// The ROTATE button pressed.
const ROTATE_PRESSED: u16 = 0x11a2;
const DIGITS: u16 = 0x11a3;
/// Magnets by kind x 4 + direction, and their shadows.
const MAGNETS: u16 = 0x11a4;
const SHADOWS: u16 = 0x11a5;
/// Outlines by horseshoe x 2 + direction.
const OUTLINES: u16 = 0x11a6;
const HINTS: u16 = 0x11a6;
const INSTRUCTIONS: u16 = 0x11c5;
const BACKGROUND_Y: f32 = 10.0;
/// Screen regions (DS:0x298a, 0x29a0, 0x29b6, 0x29cc).
const SIDEBAR: Rect = Rect { x: 8.0, y: 47.0, w: 58.0, h: 75.0 };
const BOARD: Rect = Rect { x: 70.0, y: 23.0, w: 239.0, h: 128.0 };
const HINT: Rect = Rect { x: 13.0, y: 13.0, w: 36.0, h: 15.0 };
const ROTATE: Rect = Rect { x: 3.0, y: 124.0, w: 61.0, h: 29.0 };
const ROTATE_AT: Vec2 = vec2(3.0, 128.0);
/// Table edges a magnet and its two-pixel shadow must stay inside (`35bb:09a5`).
const LEFT: i32 = 70;
const TOP: i32 = 23;
const RIGHT: i32 = 309;
const BOTTOM: i32 = 151;
const KINDS: usize = 3;
const SLOTS: usize = 64;
const TARGETS: usize = 40;
/// Pole reach in pixels.
const REACH: i32 = 18;
/// At most 16 rounds of four steps, 4 timer ticks each (`35bb:113c`).
const ROUNDS: usize = 16;
/// Sounds (`35bb:1c03`): 1 hums while the magnets move (`113c`), 2 a magnet picked up
/// (`12c4`, `13a7`), 3 one let go (`126f`), 5 ROTATE (`16b6`, after 3).
const SOUNDS: u16 = 0x11d0;
const CUES: Cues = Cues { hint: 4, exit: 10, fanfare: 6, score: 11 };
const STEP_TICKS: f64 = 4.0;
const TICK: f64 = 1.0 / 145.65;
const PRESS_TICKS: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub x: i32,
    pub y: i32,
    pub dir: i16,
    pub horseshoe: bool,
}

/// Tables from the executable's data segment.
#[derive(Clone, Debug)]
pub struct Tables {
    /// Pole (dx, dy) per kind x 4 + direction; poles 0-2 and 3-5 are opposite poles.
    pub poles: [[(i32, i32); 6]; 12],
    /// Sidebar counts per data index.
    pub counts: Vec<[i16; KINDS]>,
    /// Data index + 1 per puzzle number.
    pub map: Vec<u8>,
    pub sidebar: [Vec2; KINDS],
    pub digits: [Vec2; KINDS],
}

impl Tables {
    pub fn read(byte: impl Fn(u16) -> Option<u8>) -> Option<Tables> {
        let word = |o: u16| Some(i16::from_le_bytes([byte(o)?, byte(o + 1)?]));
        let mut poles = [[(0, 0); 6]; 12];
        for (k, row) in poles.iter_mut().enumerate() {
            for (p, pole) in row.iter_mut().enumerate() {
                let o = 0x29fa + 12 * k as u16 + 2 * p as u16;
                *pole = (byte(o)? as i8 as i32, byte(o + 1)? as i8 as i32);
            }
        }
        let map: Vec<u8> = (0..30).map(|n| byte(0x2ae4 + n)).collect::<Option<_>>()?;
        let mut counts = Vec::new();
        for i in 0..30u16 {
            let mut c = [0; KINDS];
            for (k, v) in c.iter_mut().enumerate() {
                *v = byte(0x2a8a + 3 * i + k as u16)? as i8 as i16;
            }
            counts.push(c);
        }
        let mut sidebar = [Vec2::ZERO; KINDS];
        let mut digits = [Vec2::ZERO; KINDS];
        for k in 0..KINDS {
            let o = 4 * k as u16;
            sidebar[k] = vec2(word(0x29e2 + o)? as f32, word(0x29e4 + o)? as f32);
            digits[k] = vec2(word(0x29ee + o)? as f32, word(0x29f0 + o)? as f32);
        }
        Some(Tables { poles, counts, map, sidebar, digits })
    }

    pub fn from_exe(assets: &Assets) -> Option<Tables> {
        Tables::read(|o| assets.exe.ds_bytes(o, 1).map(|b| b[0]))
    }
}

/// Targets of one data index.
pub fn targets(data: &[u8], index: usize) -> Option<Vec<Target>> {
    let w = |o: usize| data.get(o..o + 2).map(|b| i16::from_le_bytes([b[0], b[1]]));
    let n = w(2 * index)?.clamp(0, TARGETS as i16) as usize;
    (0..n)
        .map(|t| {
            let o = 0x3c + 320 * index + 8 * t;
            Some(Target { x: w(o)? as i32, y: w(o + 2)? as i32, dir: w(o + 4)?, horseshoe: w(o + 6)? != 0 })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Magnet {
    pub kind: usize,
    pub dir: usize,
    pub x: i32,
    pub y: i32,
    fx: i16,
    fy: i16,
    stuck: bool,
}

impl Magnet {
    pub fn new(kind: usize, dir: usize, x: i32, y: i32) -> Magnet {
        Magnet { kind, dir, x, y, ..Default::default() }
    }

    fn frame(&self) -> usize {
        self.kind * 4 + self.dir
    }
}

/// `35bb:0000`: do two boxes overlap? Tests whether an end of the narrower one lies in
/// the wider one, on both axes.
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

/// `35bb:05be`: integer square root, at least 1.
fn isqrt(n: i32) -> i32 {
    if n < 4 {
        return 1;
    }
    let mut r = (n as f64).sqrt() as i32;
    while r * r > n {
        r -= 1;
    }
    while (r + 1) * (r + 1) <= n {
        r += 1;
    }
    r
}

/// The magnets on the table and the rules that move them.
#[derive(Clone, Debug)]
pub struct Table {
    /// Slots in the original's order; `None` = empty.
    pub slots: Vec<Option<Magnet>>,
    pub poles: [[(i32, i32); 6]; 12],
    /// Picture size per kind x 4 + direction.
    pub sizes: [(i32, i32); 12],
}

impl Table {
    pub fn new(poles: [[(i32, i32); 6]; 12], sizes: [(i32, i32); 12]) -> Table {
        Table { slots: vec![None; SLOTS], poles, sizes }
    }

    fn size(&self, m: &Magnet) -> (i32, i32) {
        self.sizes[m.frame()]
    }

    fn pole(&self, m: &Magnet, p: usize) -> Option<(i32, i32)> {
        let (dx, dy) = self.poles[m.frame()][p];
        (dx != -1).then_some((m.x + dx, m.y + dy))
    }

    /// The pole point even when unused: `35bb:06ba` reads the other magnet's six
    /// entries without the -1 test, so an unused one counts as a pole at (x - 1, y - 1).
    fn pole_raw(&self, m: &Magnet, p: usize) -> (i32, i32) {
        let (dx, dy) = self.poles[m.frame()][p];
        (m.x + dx, m.y + dy)
    }

    /// `35bb:0271` with mode 1: do two magnets' bodies overlap?
    fn bodies_overlap(&self, a: &Magnet, b: &Magnet) -> bool {
        let (aw, ah) = self.size(a);
        let (bw, bh) = self.size(b);
        overlap(a.x, a.y, aw - 2, ah - 1, b.x, b.y, bw - 2, bh - 1)
    }

    /// `35bb:09a5`: may magnet `i` lie where it is?
    fn fits(&self, i: usize) -> bool {
        let Some(m) = self.slots[i] else { return true };
        let (w, h) = self.size(&m);
        if m.x < LEFT || m.y < TOP || m.x + w + 2 > RIGHT || m.y + h + 2 > BOTTOM {
            return false;
        }
        !self.slots.iter().enumerate().any(|(j, o)| j != i && o.is_some_and(|o| self.bodies_overlap(&o, &m)))
    }

    /// `35bb:14f5`: can a magnet be put down here?
    pub fn can_place(&self, m: &Magnet) -> bool {
        let (w, h) = self.size(m);
        if !(m.x > LEFT - 1 && m.y > TOP - 1 && m.x + w + 2 < RIGHT + 1 && m.y + h + 2 < BOTTOM + 1) {
            return false;
        }
        !self.slots.iter().flatten().any(|o| self.bodies_overlap(m, o))
    }

    /// Puts a magnet in the first free slot.
    pub fn place(&mut self, m: Magnet) -> bool {
        if !self.can_place(&m) {
            return false;
        }
        match self.slots.iter_mut().find(|s| s.is_none()) {
            Some(s) => {
                *s = Some(m);
                true
            }
            None => false,
        }
    }

    /// `35bb:13a7`: the magnet under a point, taken off the table.
    pub fn take(&mut self, x: i32, y: i32) -> Option<Magnet> {
        let i = (0..SLOTS).find(|&i| {
            self.slots[i].is_some_and(|m| {
                let (w, h) = self.size(&m);
                m.x <= x && m.y <= y && x < m.x + w && y < m.y + h
            })
        })?;
        self.slots[i].take()
    }

    /// `35bb:113c`: clears the forces before the magnets move.
    pub fn start_moving(&mut self) {
        for m in self.slots.iter_mut().flatten() {
            m.fx = 0;
            m.fy = 0;
            m.stuck = false;
        }
    }

    /// `35bb:06ba`: the force of magnet `j` on pole `p` of magnet `i`.
    fn feel(&mut self, i: usize, p: usize, at: (i32, i32), j: usize) {
        let (Some(_), Some(mj)) = (self.slots[i], self.slots[j]) else { return };
        let first = p < 3;
        let (mut fx, mut fy) = (0i16, 0i16);
        for q in 0..6 {
            let other = self.pole_raw(&mj, q);
            let like = (q < 3) == first;
            let (dx, dy) = if like { (at.0 - other.0, at.1 - other.1) } else { (other.0 - at.0, other.1 - at.1) };
            if !like && ((dx.abs() == 1 && dy == 0) || (dx == 0 && dy.abs() == 1)) {
                let m = self.slots[i].as_mut().unwrap();
                m.stuck = true;
                m.fx = 0;
                m.fy = 0;
                return;
            }
            let d = isqrt(dx * dx + dy * dy);
            if d < REACH {
                let f = (REACH - d).pow(3);
                fx = fx.wrapping_add((f * dx / d) as i16);
                fy = fy.wrapping_add((f * dy / d) as i16);
            }
        }
        let m = self.slots[i].as_mut().unwrap();
        m.fx = m.fx.wrapping_add(fx);
        m.fy = m.fy.wrapping_add(fy);
    }

    /// `35bb:08ae`: gathers the forces on magnet `i`.
    fn gather(&mut self, i: usize) {
        let Some(m) = self.slots[i] else { return };
        for p in 0..6 {
            let Some(at) = self.pole(&m, p) else { continue };
            for j in 0..SLOTS {
                if self.slots[i].is_some_and(|m| m.stuck) {
                    break;
                }
                if j != i && self.slots[j].is_some() {
                    self.feel(i, p, at, j);
                }
            }
        }
    }

    /// Pole points of other magnets one pixel from a pole of `i` along an axis; `unlike`
    /// picks the opposite poles (`35bb:0aa4`) or the like poles (`35bb:0c78`).
    fn touching(&self, i: usize, unlike: bool) -> bool {
        let Some(m) = self.slots[i] else { return false };
        for p in 0..6 {
            let (px, py) = self.pole_raw(&m, p);
            for (j, o) in self.slots.iter().enumerate() {
                let Some(o) = o else { continue };
                if j == i {
                    continue;
                }
                let range = if (p < 3) == unlike { 3..6 } else { 0..3 };
                for q in range {
                    let Some((qx, qy)) = self.pole(o, q) else { continue };
                    if ((qx - px).abs() == 1 && qy == py) || ((qy - py).abs() == 1 && qx == px) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `35bb:0c78`: when a pole of `i` touches a like pole, sets the push on the other
    /// axis to +1 if the magnet could move that way and -1 if not. `vertical` picks the
    /// y force.
    fn nudge(&mut self, i: usize, vertical: bool) -> bool {
        if !self.touching(i, false) {
            return false;
        }
        let m = self.slots[i].as_mut().unwrap();
        if vertical { m.y += 1 } else { m.x += 1 }
        let ok = self.fits(i);
        let m = self.slots[i].as_mut().unwrap();
        if vertical {
            m.y -= 1;
            m.fy = if ok { 1 } else { -1 };
        } else {
            m.x -= 1;
            m.fx = if ok { 1 } else { -1 };
        }
        true
    }

    /// `35bb:0efc`: moves magnets whose force passes this step's threshold one pixel,
    /// first across, then down. Returns whether any moved.
    fn shift(&mut self, step: usize) -> bool {
        let mut moved = false;
        for vertical in [false, true] {
            for i in 0..SLOTS {
                let Some(m) = self.slots[i] else { continue };
                let f = if vertical { m.fy } else { m.fx } as i32;
                let a = f.abs();
                let (big, mid) = if vertical { (0x41, 0x11) } else { (0x201, 0x41) };
                let over = a >= big || (a >= mid && step % 2 == 1) || (a >= 1 && step == 1);
                // the x pass nudges along y and the y pass along x, as the original does
                let go = (over && !m.stuck && !self.touching(i, true)) || self.nudge(i, !vertical);
                if !go {
                    continue;
                }
                let m = self.slots[i].as_mut().unwrap();
                let f = if vertical { m.fy } else { m.fx };
                let d = if f < 0 { -1 } else { 1 };
                if vertical { m.y += d } else { m.x += d }
                if self.fits(i) {
                    moved = true;
                } else {
                    let m = self.slots[i].as_mut().unwrap();
                    if vertical { m.y -= d } else { m.x -= d }
                }
                let m = self.slots[i].as_mut().unwrap();
                if vertical { m.fy = 0 } else { m.fx = 0 }
            }
        }
        moved
    }

    /// One step of `35bb:113c`: forces, then movement.
    pub fn step(&mut self, step: usize) -> bool {
        for i in 0..SLOTS {
            if self.slots[i].is_some() {
                self.gather(i);
            }
        }
        self.shift(step)
    }

    /// Runs all of `35bb:113c` at once.
    #[cfg(test)]
    pub fn settle(&mut self) {
        self.start_moving();
        for _ in 0..ROUNDS {
            let mut any = false;
            for s in 0..4 {
                any |= self.step(s);
            }
            if !any {
                break;
            }
        }
    }

    /// `35bb:16f7`: does a magnet of the right shape and direction lie within 4 pixels of
    /// every outline? Each magnet counts once, the nearest first.
    pub fn solved(&self, targets: &[Target]) -> bool {
        let mut used = [false; SLOTS];
        for t in targets {
            let mut best: Option<(usize, i32)> = None;
            for (i, m) in self.slots.iter().enumerate() {
                let Some(m) = m else { continue };
                let horseshoe = m.kind > 0;
                let dir = m.dir % if horseshoe { 4 } else { 2 };
                let (dx, dy) = ((m.x - t.x).abs(), (m.y - t.y).abs());
                if !used[i] && horseshoe == t.horseshoe && dir as i16 == t.dir && dx < 5 && dy < 5 && best.is_none_or(|(_, d)| dx + dy < d) {
                    best = Some((i, dx + dy));
                }
            }
            let Some((i, _)) = best else { return false };
            used[i] = true;
        }
        true
    }

    /// `35bb:0456`: drawing order. A magnet is drawn once every magnet whose shadow
    /// reaches it has been drawn.
    pub fn draw_order(&self) -> Vec<usize> {
        let live: Vec<usize> = (0..SLOTS).filter(|&i| self.slots[i].is_some()).collect();
        let mut done = vec![false; SLOTS];
        let mut order = Vec::new();
        while order.len() < live.len() {
            let before = order.len();
            for &i in &live {
                if done[i] {
                    continue;
                }
                let m = self.slots[i].unwrap();
                let (w, h) = self.size(&m);
                let blocked = live.iter().any(|&j| {
                    let o = self.slots[j].unwrap();
                    let (ow, oh) = self.size(&o);
                    j != i && !done[j] && overlap(o.x, o.y, ow + 2, oh + 2, m.x, m.y, w - 2, h - 1)
                });
                if !blocked {
                    done[i] = true;
                    order.push(i);
                }
            }
            if order.len() == before {
                // a cycle; the original would wait forever
                order.extend(live.iter().filter(|&&i| !done[i]));
                break;
            }
        }
        order
    }
}

/// A held magnet and where the pointer holds it.
#[derive(Clone, Copy, Debug)]
struct Held {
    magnet: Magnet,
    grab: Vec2,
}

pub struct MagnetScreen {
    pub number: usize,
    tables: Tables,
    table: Table,
    targets: Vec<Target>,
    sidebar: [i16; KINDS],
    ui: PuzzleUi,
    held: Option<Held>,
    mouse: Vec2,
    /// Moving magnets: round, step within the round, whether any moved this round.
    moving: Option<(usize, usize, bool)>,
    clock: f64,
    pressed: f64,
    solved: bool,
    hint: Vec<u8>,
    pub outcome: Option<Outcome>,
}

impl MagnetScreen {
    pub fn new(assets: &mut Assets, number: usize) -> Option<Self> {
        let tables = Tables::from_exe(assets)?;
        let number = number % tables.map.len();
        let code = tables.map[number] as usize;
        let index = code.checked_sub(1)?;
        let data = assets.res.get(tlc::ResourceId(PUZZLES)).ok()?.data;
        let targets = targets(&data, index)?;
        let palette = assets.palette(&[PALETTE]);
        let instructions = record_text(assets, INSTRUCTIONS);
        let ui = PuzzleUi::new(assets, palette, &instructions, vec2(HINT.x, HINT.y)).with_sounds(assets, SOUNDS, CUES);
        let mut sizes = [(0, 0); 12];
        for (f, s) in sizes.iter_mut().enumerate() {
            let v = ui.frame_size(assets, MAGNETS, f as i16)?;
            *s = (v.x as i32, v.y as i32);
        }
        Some(MagnetScreen {
            number,
            table: Table::new(tables.poles, sizes),
            sidebar: tables.counts[index],
            tables,
            targets,
            ui,
            held: None,
            mouse: Vec2::ZERO,
            moving: None,
            clock: 0.0,
            pressed: 0.0,
            solved: false,
            hint: record_text(assets, HINTS + code as u16),
            outcome: None,
        })
    }

    fn start_moving(&mut self) {
        self.table.start_moving();
        self.moving = Some((0, 0, false));
        self.clock = 0.0;
        self.ui.play_looped(1, 5);
    }

    pub fn press(&mut self, assets: &Assets, p: Vec2) {
        self.mouse = p;
        if self.ui.overlay.take().is_some() {
            if self.solved {
                self.outcome = Some(Outcome::Solved { go_through: false });
            }
            return;
        }
        if self.moving.is_some() {
            return;
        }
        if HINT.contains(p) {
            let hint = self.hint.clone();
            self.ui.hint(&hint);
            return;
        }
        // 35bb:198e: ROTATE turns the held magnet
        if ROTATE.contains(p) {
            if let Some(h) = self.held.as_mut() {
                h.magnet.dir = (h.magnet.dir + 1) % 4;
                self.pressed = PRESS_TICKS * TICK;
                self.ui.play(3, 3);
                self.ui.play(5, 3);
            }
            return;
        }
        if SIDEBAR.contains(p) {
            match self.held {
                // 35bb:1387: back to the sidebar
                Some(h) => {
                    self.sidebar[h.magnet.kind] += 1;
                    self.held = None;
                    self.ui.play(3, 3);
                }
                // 35bb:12c4: take one; the pointer moves to the magnet's corner
                None => {
                    for k in 0..KINDS {
                        let at = self.tables.sidebar[k];
                        let (w, h) = self.table.sizes[k * 4];
                        if Rect::new(at.x, at.y, w as f32, h as f32).contains(p) && self.sidebar[k] > 0 {
                            self.sidebar[k] -= 1;
                            self.held = Some(Held { magnet: Magnet::new(k, 0, 0, 0), grab: p - at });
                            self.ui.play(2, 3);
                            break;
                        }
                    }
                }
            }
            return;
        }
        if BOARD.contains(p) {
            match self.held {
                // 35bb:14f5: put it down where it is held
                Some(h) => {
                    let at = (p - h.grab).floor();
                    let m = Magnet::new(h.magnet.kind, h.magnet.dir, at.x as i32, at.y as i32);
                    if self.table.place(m) {
                        self.held = None;
                        self.ui.play(3, 3);
                        self.start_moving();
                    }
                }
                // 35bb:13a7: pick one up; the others react
                None => {
                    if let Some(m) = self.table.take(p.x as i32, p.y as i32) {
                        let grab = p - vec2(m.x as f32, m.y as f32);
                        self.held = Some(Held { magnet: Magnet::new(m.kind, m.dir, 0, 0), grab });
                        self.ui.play(2, 3);
                        self.start_moving();
                    }
                }
            }
        }
        let _ = assets;
    }

    pub fn solve_now(&mut self, assets: &Assets) {
        if let Some(h) = self.held.take() {
            self.sidebar[h.magnet.kind] += 1;
        }
        self.table.slots = vec![None; SLOTS];
        for (i, t) in self.targets.iter().enumerate() {
            let kind = if t.horseshoe { 1 } else { 0 };
            self.table.slots[i] = Some(Magnet::new(kind, t.dir as usize, t.x, t.y));
        }
        self.moving = None;
        self.ui.stop(1);
        self.solved = true;
        self.ui.show_solved(assets);
    }

    pub fn press_enter(&mut self, assets: &Assets) {
        if self.solved && self.moving.is_none() {
            self.ui.overlay = None;
            self.outcome = Some(Outcome::Solved { go_through: true });
        } else {
            self.press(assets, vec2(-1.0, -1.0));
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
        if is_mouse_button_pressed(MouseButton::Right) {
            self.press(assets, ROTATE.point());
        }
        if is_key_pressed(KeyCode::Escape) && self.held.is_none() {
            self.ui.leave();
            self.outcome = Some(Outcome::Left);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
            self.press_enter(assets);
        }
        self.tick(assets, dt);
    }

    pub fn tick(&mut self, assets: &Assets, dt: f64) {
        self.ui.tick(dt);
        self.pressed = (self.pressed - dt).max(0.0);
        let Some((mut round, mut step, mut any)) = self.moving else { return };
        self.clock += dt;
        while self.clock >= STEP_TICKS * TICK {
            self.clock -= STEP_TICKS * TICK;
            any |= self.table.step(step);
            step += 1;
            if step == 4 {
                step = 0;
                round += 1;
                if !any || round >= ROUNDS {
                    self.moving = None;
                    self.ui.stop(1);
                    // 35bb:18fe: checked after every table click
                    if !self.solved && self.table.solved(&self.targets) {
                        self.solved = true;
                        self.ui.show_solved(assets);
                    }
                    return;
                }
                any = false;
            }
        }
        self.moving = Some((round, step, any));
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        self.ui.draw_pic(assets, scr, BACKGROUND, vec2(0.0, BACKGROUND_Y));
        // 35bb:1b59: the outlines
        for t in &self.targets {
            let f = t.horseshoe as i16 * 2 + t.dir;
            self.ui.draw_frame(assets, scr, OUTLINES, f, vec2(t.x as f32, t.y as f32));
        }
        // 35bb:01ac: the sidebar with its counts
        for k in 0..KINDS {
            let n = self.sidebar[k];
            if n > 0 {
                self.ui.draw_frame(assets, scr, MAGNETS, (k * 4) as i16, self.tables.sidebar[k]);
                self.draw_number(assets, scr, n, self.tables.digits[k]);
            }
        }
        if self.pressed > 0.0 {
            self.ui.draw_frame(assets, scr, ROTATE_PRESSED, 0, ROTATE_AT);
        }
        // 35bb:0456: each magnet with its shadow two pixels down and right
        for i in self.table.draw_order() {
            let m = self.table.slots[i].unwrap();
            let f = m.frame() as i16;
            let at = vec2(m.x as f32, m.y as f32);
            self.ui.draw_frame(assets, scr, SHADOWS, f, at + vec2(2.0, 2.0));
            self.ui.draw_frame(assets, scr, MAGNETS, f, at);
        }
        if let Some(h) = self.held {
            let at = (self.mouse - h.grab).floor();
            self.ui.draw_frame(assets, scr, MAGNETS, h.magnet.frame() as i16, at);
        }
        self.ui.draw_texts(assets, scr, BOARD);
    }

    /// `35bb:0127`: a count of one or two digits.
    fn draw_number(&self, assets: &mut Assets, scr: &Screen, n: i16, at: Vec2) {
        let mut x = at.x;
        if n / 10 > 0 {
            let f = n / 10;
            self.ui.draw_frame(assets, scr, DIGITS, f, vec2(x, at.y));
            x += self.ui.frame_size(assets, DIGITS, f).map(|s| s.x).unwrap_or(0.0) + 1.0;
        }
        self.ui.draw_frame(assets, scr, DIGITS, n % 10, vec2(x, at.y));
    }

    pub fn reset(&mut self) {
        if self.solved || self.moving.is_some() {
            return;
        }
        let index = self.tables.map[self.number] as usize - 1;
        self.sidebar = self.tables.counts[index];
        self.table.slots = vec![None; SLOTS];
        self.held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Picture sizes of x01 0x11a4.
    const SIZES: [(i32, i32); 12] =
        [(26, 12), (13, 25), (26, 12), (13, 25), (26, 23), (24, 25), (26, 23), (24, 25), (26, 23), (24, 25), (26, 23), (24, 25)];

    fn game() -> Option<(tlc::ResourceSet, Tables)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let res = tlc::ResourceSet::open_dir(&dir, "gizmo").ok()?;
        let exe = crate::exe::Exe::load(&dir).ok()?;
        let tables = Tables::read(|o| exe.ds_bytes(o, 1).map(|b| b[0]))?;
        Some((res, tables))
    }

    #[test]
    fn overlap_and_isqrt() {
        assert!(overlap(0, 0, 10, 10, 5, 5, 10, 10));
        assert!(overlap(0, 0, 10, 10, 2, 2, 3, 3));
        assert!(!overlap(0, 0, 10, 10, 10, 0, 10, 10));
        assert_eq!([isqrt(0), isqrt(3), isqrt(4), isqrt(8), isqrt(9), isqrt(324)], [1, 1, 2, 2, 3, 18]);
    }

    fn bar_table() -> Table {
        // bar facing right: one pole at its left end, the other at its right end
        let mut poles = [[(-1, -1); 6]; 12];
        poles[0] = [(5, 0), (5, 10), (0, 5), (18, 0), (23, 5), (18, 10)];
        poles[2] = [(18, 0), (23, 5), (18, 10), (5, 0), (5, 10), (0, 5)];
        Table::new(poles, SIZES)
    }

    #[test]
    fn unlike_ends_pull_together_and_stick() {
        let mut t = bar_table();
        assert!(t.place(Magnet::new(0, 0, 100, 60)));
        assert!(t.place(Magnet::new(0, 0, 134, 60)));
        t.settle();
        let (a, b) = (t.slots[0].unwrap(), t.slots[1].unwrap());
        assert!(b.x - a.x < 34, "the bars did not pull together: {} {}", a.x, b.x);
    }

    #[test]
    fn like_ends_push_apart() {
        let mut t = bar_table();
        assert!(t.place(Magnet::new(0, 0, 100, 60)));
        assert!(t.place(Magnet::new(0, 2, 134, 60)));
        t.settle();
        let (a, b) = (t.slots[0].unwrap(), t.slots[1].unwrap());
        assert!(b.x - a.x > 34, "the bars did not push apart: {} {}", a.x, b.x);
    }

    #[test]
    fn no_overlap_or_leaving_the_table() {
        let mut t = bar_table();
        assert!(t.place(Magnet::new(0, 0, 100, 60)));
        assert!(!t.place(Magnet::new(0, 0, 110, 62)));
        assert!(!t.place(Magnet::new(0, 0, 60, 60)));
        assert!(!t.place(Magnet::new(0, 0, 290, 60)));
    }

    /// Every puzzle can be laid out with its sidebar magnets, one at a time, the magnets
    /// moving after each: bars may face either way along their outline and horseshoes
    /// come in two kinds with opposite poles, so the search tries both.
    #[test]
    fn every_puzzle_can_be_solved() {
        let Some((res, tables)) = game() else { return };
        let data = res.get(tlc::ResourceId(PUZZLES)).unwrap().data;
        fn near(t: &Table, targets: &[Target]) -> bool {
            t.solved(targets)
        }
        fn lay(t: &Table, targets: &[Target], k: usize, left: [i16; KINDS], budget: &mut u32) -> bool {
            if k == targets.len() {
                return true;
            }
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            let g = targets[k];
            let options: Vec<(usize, usize)> = if g.horseshoe {
                vec![(1, g.dir as usize), (2, g.dir as usize)]
            } else {
                vec![(0, g.dir as usize), (0, g.dir as usize + 2)]
            };
            for (kind, dir) in options {
                if left[kind] <= 0 {
                    continue;
                }
                // the spot may be taken by a magnet that moved: try a few pixels off
                for (dx, dy) in [(0, 0), (-2, 0), (2, 0), (0, -2), (0, 2), (-3, -3), (3, 3), (-3, 3), (3, -3)] {
                    let mut next = t.clone();
                    if !next.place(Magnet::new(kind, dir, g.x + dx, g.y + dy)) {
                        continue;
                    }
                    next.settle();
                    if !near(&next, &targets[..=k]) {
                        continue;
                    }
                    let mut l = left;
                    l[kind] -= 1;
                    if lay(&next, targets, k + 1, l, budget) {
                        return true;
                    }
                }
            }
            false
        }
        let mut stuck = Vec::new();
        for (n, &code) in tables.map.iter().enumerate() {
            let index = code as usize - 1;
            let targets = targets(&data, index).unwrap();
            // a player puts the pieces down in some order: try the data's order, then
            // top to bottom, then left to right
            let mut orders = vec![targets.clone()];
            let mut by_y = targets.clone();
            by_y.sort_by_key(|t| (t.y, t.x));
            orders.push(by_y);
            let mut by_x = targets.clone();
            by_x.sort_by_key(|t| (t.x, t.y));
            orders.push(by_x);
            let reversed: Vec<Vec<Target>> = orders.iter().map(|o| o.iter().rev().copied().collect()).collect();
            orders.extend(reversed);
            let found = orders.iter().any(|order| {
                let mut budget = 400;
                lay(&Table::new(tables.poles, SIZES), order, 0, tables.counts[index], &mut budget)
            });
            if !found {
                stuck.push(n);
            }
        }
        assert!(stuck.is_empty(), "no layout found for puzzles {stuck:?}");
    }
}
