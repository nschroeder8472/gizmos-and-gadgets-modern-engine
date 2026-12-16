//! The gear puzzle (DOS module 3b2f, entry `3b2f:1ed0`).
//!
//! The player puts gears from the sidebar on axles (the dots of a 23 x 12 grid) and turns
//! the crank. Gears turn their neighbours, gears move racks (bars with teeth), racks push
//! bars, and bars press buttons. The puzzle is solved when every red button is pressed
//! at the same time; when the crank is let go without that, everything springs back.
//!
//! Data (F 0x2002 + n): 276 dot bytes, u16 object count at 0x114, 20-byte objects at
//! 0x116: type, frame, x, y, length, then run-time words (direction, visited, saved
//! frame and position). Object 0 is the crank. Gears and the crank sit on dots (9 px
//! apart); bars and buttons along a bar's axis are in thirds of a dot, and a bar's
//! length unit is two thirds of a dot (one 6-px piece).
//!
//! Rules: `3b2f:17c7` spreads a crank step over the objects through the handler table at
//! DS:0x3902 (rows: moving type, columns: other type). Handlers are those of the Win32
//! version (reverssg `gear_*_handler`), checked against the DOS code. A step where two
//! parts are pushed in opposite directions ("clash") is undone.

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::assets::{Assets, PicRef};
use crate::puzzles::Outcome;
use crate::screen::Screen;
use crate::sound::{Cues, PuzzleSounds};
use crate::text::Text;

const PUZZLES: u16 = 0x2002;
const BACKGROUND: u16 = 0x2021;
const PALETTE: u16 = 0x2022;
/// Gear pictures by type (small, large), frame = rotation.
const GEAR_GROUPS: [u16; 2] = [0x2023, 0x2024];
const CRANK_TURNING: u16 = 0x2025;
const CRANK_IDLE: u16 = 0x2026;
/// Buttons: frames 0-1 right, 2-3 left, 4-5 down, 6-7 up (frame + 1 = pressed).
const BUTTONS: u16 = 0x2027;
const DIGITS: u16 = 0x2028;
/// Bar pieces: 0 horizontal with teeth, 1 horizontal, 2 vertical with teeth, 3 vertical.
const BAR_PIECES: u16 = 0x2029;
const INSTRUCTIONS: u16 = 0x202a;
/// Hint text of puzzle n.
const HINTS: u16 = 0x202b;
const HINT_PRESSED: u16 = 0x1095;
const SOLVED_TEXT: u16 = 0x2000;

const COLS: i16 = 23;
const ROWS: i16 = 12;

/// Object types.
const SMALL: i16 = 0;
const LARGE: i16 = 1;
const H_BAR: i16 = 2;
const V_BAR: i16 = 3;
const H_TEETH: i16 = 4;
const V_TEETH: i16 = 5;
const CRANK: i16 = 6;
const BUTTON_R: i16 = 7;
const BUTTON_L: i16 = 8;
const BUTTON_U: i16 = 9;
const BUTTON_D: i16 = 10;
/// Sounds (`3b2f:1ed0`): 0 a gear taken or put on the board and every crank step
/// (`0b18`, `185c`), 1 a gear lifted or put back (`09b3`, `0e40`), 3 a button pressed
/// and 4 every button pressed while cranking (`024f`).
const SOUNDS: u16 = 0x11c8;
const CUES: Cues = Cues { hint: 9, exit: 10, fanfare: 5, score: 11 };
/// x of a gear in the sidebar.
const OFF_BOARD: i16 = -99;

/// Frames of a turn: small gear, large gear (DS:0x38e8); the crank has 24.
const GEAR_FRAMES: [i16; 2] = [6, 8];
const CRANK_FRAMES: i16 = 24;
/// Gear picture offsets from the dot (DS:0x38c4, 0x38c8) and the radius of its click
/// region (DS:0x38d4).
const GEAR_X: [i32; 2] = [86, 75];
const GEAR_Y: [i32; 2] = [31, 21];
const GEAR_R: [i32; 2] = [10, 20];
/// Sidebar gear pictures (DS:0x38cc, 0x38d0) and their counts (tens at x DS:0x38d8, ones
/// at 0x38dc; y at 0x38e0).
const SIDEBAR_X: [f32; 2] = [42.0, 33.0];
const SIDEBAR_Y: [f32; 2] = [129.0, 89.0];
const SIDEBAR_HIT: [(f32, f32, f32); 2] = [(52.0, 139.0, 10.0), (53.0, 109.0, 20.0)];
const COUNT_X: [f32; 2] = [8.0, 18.0];
const COUNT_Y: [f32; 2] = [133.0, 103.0];
/// Smallest squared dot distance between two gears (DS:0x36e2, [placed][other]).
const MIN_DIST2: [[i32; 2]; 2] = [[4, 9], [9, 16]];
/// Gears mesh at these dot offsets (DS:0x36ea, [a][b][dy][dx]).
const MESH: [[[[u8; 5]; 5]; 2]; 2] = [
    [
        [[0, 0, 1, 0, 0], [0, 0, 1, 0, 0], [1, 1, 0, 0, 0], [0; 5], [0; 5]],
        [[0, 0, 0, 1, 0], [0, 0, 0, 1, 0], [0; 5], [1, 1, 0, 0, 0], [0; 5]],
    ],
    [
        [[0, 0, 0, 1, 0], [0, 0, 0, 1, 0], [0; 5], [1, 1, 0, 0, 0], [0; 5]],
        [[0, 0, 0, 0, 1], [0, 0, 0, 0, 1], [0; 5], [0, 0, 0, 1, 0], [1, 1, 0, 0, 0]],
    ],
];
/// Crank handle rectangles per frame + 1 (DS:0x37f4, relative to the crank picture).
const HANDLE: [(i32, i32, i32, i32); 26] = [
    (36, 38, 52, 54), (26, 40, 42, 56), (19, 39, 35, 55), (10, 35, 26, 51), (6, 32, 22, 48),
    (3, 27, 19, 43), (1, 24, 17, 40), (0, 19, 16, 35), (2, 12, 18, 28), (4, 8, 20, 24),
    (9, 5, 25, 21), (14, 2, 30, 18), (20, 0, 36, 16), (26, 0, 42, 16), (33, 2, 49, 18),
    (37, 5, 53, 21), (40, 7, 56, 23), (43, 11, 59, 27), (46, 14, 62, 30), (47, 18, 63, 34),
    (47, 22, 63, 38), (46, 29, 62, 45), (43, 33, 59, 49), (40, 35, 56, 51), (36, 38, 52, 54),
    (26, 40, 42, 56),
];
/// Screen regions (DS:0x37b2, 0x38ec): board and HINT button.
const BOARD: Rect = Rect { x: 84.0, y: 10.0, w: 226.0, h: 151.0 };
const HINT: Rect = Rect { x: 23.0, y: 24.0, w: 36.0, h: 15.0 };
const BACKGROUND_Y: f32 = 10.0;
/// The crank follows the mouse one frame per game frame.
const STEP_SECONDS: f64 = 4.0 / 145.65;

#[derive(Clone, Debug, PartialEq)]
pub struct Obj {
    pub t: i16,
    pub frame: i16,
    pub x: i16,
    pub y: i16,
    pub len: i16,
    dir: i16,
    visited: bool,
    saved: (i16, i16, i16),
}

/// The puzzle state and rules, without drawing.
#[derive(Clone)]
pub struct Board {
    pub dots: Vec<bool>,
    pub objs: Vec<Obj>,
    clash: bool,
}

fn wrap(v: i16, n: i16) -> i16 {
    v.rem_euclid(n)
}

impl Board {
    pub fn parse(data: &[u8]) -> Option<Board> {
        let w = |o: usize| data.get(o..o + 2).map(|b| i16::from_le_bytes([b[0], b[1]]));
        let dots = data.get(..276)?.iter().map(|&b| b != 0).collect();
        let n = w(0x114)? as usize;
        let objs = (0..n.min(100))
            .map(|i| {
                let o = 0x116 + 20 * i;
                Some(Obj { t: w(o)?, frame: w(o + 2)?, x: w(o + 4)?, y: w(o + 6)?, len: w(o + 8)?, dir: 0, visited: false, saved: (0, 0, 0) })
            })
            .collect::<Option<Vec<_>>>()?;
        let mut b = Board { dots, objs, clash: false };
        // 3b2f:1da8: remember where the parts start (gears: rotation in `len`; bars:
        // position in `frame`)
        for o in &mut b.objs {
            match o.t {
                SMALL | LARGE => o.len = o.frame,
                H_BAR | H_TEETH => o.frame = o.x,
                V_BAR | V_TEETH => o.frame = o.y,
                _ => {}
            }
        }
        Some(b)
    }

    pub fn dot(&self, col: i16, row: i16) -> bool {
        (0..COLS).contains(&col) && (0..ROWS).contains(&row) && self.dots[(row * COLS + col) as usize]
    }

    pub fn sidebar_count(&self, t: i16) -> usize {
        self.objs.iter().filter(|o| o.t == t && o.x == OFF_BOARD).count()
    }

    /// Takes a gear of a type from the sidebar.
    pub fn take_from_sidebar(&self, t: i16) -> Option<usize> {
        self.objs.iter().position(|o| o.t == t && o.x == OFF_BOARD)
    }

    pub fn lift(&mut self, i: usize) {
        self.objs[i].x = OFF_BOARD;
        self.objs[i].y = OFF_BOARD;
    }

    /// `3b2f:0c2b`: puts held gear `h` on the dot under the picture whose top-left is at
    /// (x, y). Refused off a dot or too close to the crank or another gear; a gear meshing
    /// with another is turned half a tooth when their teeth would collide.
    pub fn drop(&mut self, h: usize, x: i32, y: i32) -> bool {
        let t = self.objs[h].t as usize;
        let (px, py) = (x + GEAR_R[t], y + GEAR_R[t]);
        let (col, row) = (((px - 0x5b) / 9) as i16, ((py - 0x22) / 9) as i16);
        if px < 0x5b || py < 0x22 || !self.dot(col, row) {
            return false;
        }
        let d2 = |o: &Obj| {
            let (dx, dy) = ((col - o.x).abs() as i32, (row - o.y).abs() as i32);
            (dx, dy, dx * dx + dy * dy)
        };
        if d2(&self.objs[0]).2 < MIN_DIST2[t][0] {
            return false;
        }
        let mut partner = None;
        for (j, o) in self.objs.iter().enumerate() {
            if j == h || o.x == OFF_BOARD || o.t > LARGE {
                continue;
            }
            let (dx, dy, d) = d2(o);
            if d < MIN_DIST2[t][o.t as usize] {
                return false;
            }
            if dx <= 4 && dy <= 4 && MESH[t][o.t as usize][dy as usize][dx as usize] != 0 {
                partner = Some(j);
            }
        }
        if let Some(j) = partner {
            if self.objs[h].frame & 1 == self.objs[j].frame & 1 {
                self.objs[h].frame = wrap(self.objs[h].frame + 1, GEAR_FRAMES[t]);
            }
        }
        self.objs[h].x = col;
        self.objs[h].y = row;
        true
    }

    /// `3b2f:185c`: turns the crank one frame (`dir` -1: frame + 1) and passes the motion
    /// on. Returns false when it clashed and was undone.
    pub fn crank_step(&mut self, dir: i16) -> bool {
        for o in &mut self.objs {
            let frame = if (H_BAR..=V_TEETH).contains(&o.t) { o.saved.0 } else { o.frame };
            o.saved = (frame, o.x, o.y);
        }
        let c = &mut self.objs[0];
        c.frame = wrap(c.frame + if dir == -1 { 1 } else { -1 }, CRANK_FRAMES);
        self.clash = false;
        self.objs[0].dir = dir;
        // the crank turns its neighbours like a small gear
        self.objs[0].t = SMALL;
        self.spread(0);
        self.objs[0].t = CRANK;
        for o in &mut self.objs {
            o.dir = 0;
            o.visited = false;
        }
        if self.clash {
            for o in &mut self.objs {
                if !(H_BAR..=V_TEETH).contains(&o.t) {
                    o.frame = o.saved.0;
                }
                o.x = o.saved.1;
                o.y = o.saved.2;
            }
        }
        !self.clash
    }

    /// `3b2f:1e0a`: saves gear rotations before cranking.
    pub fn start_crank(&mut self) {
        for o in &mut self.objs {
            if matches!(o.t, SMALL | LARGE | CRANK) {
                o.len = o.frame;
            }
        }
    }

    /// `3b2f:024f` while cranking: 4 when the last button went in, 3 when another did.
    pub fn button_sound(&self) -> Option<usize> {
        let pressed = self.objs.iter().any(|o| o.t >= BUTTON_R && o.frame > o.saved.0);
        match (pressed, self.solved()) {
            (true, true) => Some(4),
            (true, false) => Some(3),
            _ => None,
        }
    }

    /// `3b2f:0000`: every button pressed.
    pub fn solved(&self) -> bool {
        self.objs.iter().all(|o| o.t < BUTTON_R || o.frame != 0)
    }

    /// `3b2f:1e46`: the crank was let go without solving; everything springs back.
    pub fn spring_back(&mut self) {
        for o in &mut self.objs {
            match o.t {
                SMALL | LARGE | CRANK => o.frame = o.len,
                H_BAR | H_TEETH => o.x = o.frame,
                V_BAR | V_TEETH => o.y = o.frame,
                BUTTON_R..=BUTTON_D => o.frame = 0,
                _ => {}
            }
        }
    }

    /// `3b2f:17c7`.
    fn spread(&mut self, i: usize) {
        self.objs[i].visited = true;
        for j in 0..self.objs.len() {
            if j == i || self.objs[j].x == OFF_BOARD {
                continue;
            }
            if self.interact(i, j) && !self.objs[j].visited {
                self.spread(j);
            }
        }
    }

    /// The handler table at DS:0x3902.
    fn interact(&mut self, i: usize, j: usize) -> bool {
        let (a, b) = (self.objs[i].t, self.objs[j].t);
        match (a, b) {
            (SMALL | LARGE, SMALL | LARGE) => self.gear_to_gear(i, j),
            (SMALL | LARGE, H_TEETH) => self.gear_to_rack(i, j, false),
            (SMALL | LARGE, V_TEETH) => self.gear_to_rack(i, j, true),
            (H_BAR | H_TEETH, H_BAR | H_TEETH) => self.bar_to_bar(i, j, false),
            (V_BAR | V_TEETH, V_BAR | V_TEETH) => self.bar_to_bar(i, j, true),
            (H_BAR | H_TEETH, BUTTON_R | BUTTON_L) => self.bar_to_button(i, j, false),
            (V_BAR | V_TEETH, BUTTON_U | BUTTON_D) => self.bar_to_button(i, j, true),
            (H_TEETH, SMALL | LARGE) => self.rack_to_gear(i, j, false),
            (V_TEETH, SMALL | LARGE) => self.rack_to_gear(i, j, true),
            _ => false,
        }
    }

    fn turn(&mut self, j: usize, dir: i16) {
        let n = GEAR_FRAMES[self.objs[j].t as usize];
        let o = &mut self.objs[j];
        o.dir = dir;
        o.frame = wrap(o.frame + if dir == 1 { -1 } else { 1 }, n);
    }

    /// `3b2f:0ecc`: meshing gears turn the opposite way.
    fn gear_to_gear(&mut self, i: usize, j: usize) -> bool {
        let (p, q) = (&self.objs[i], &self.objs[j]);
        let (dx, dy) = ((p.x - q.x).abs(), (p.y - q.y).abs());
        if dx > 4 || dy > 4 || MESH[p.t as usize][q.t as usize][dy as usize][dx as usize] == 0 {
            return false;
        }
        if q.dir != 0 {
            if q.dir == p.dir {
                self.clash = true;
            }
            return true;
        }
        let d = if p.dir == -1 { 1 } else { -1 };
        self.turn(j, d);
        true
    }

    /// Position and length along a bar's axis, and its cross position.
    fn axis(&self, i: usize, vertical: bool) -> (i16, i16) {
        let o = &self.objs[i];
        if vertical { (o.y, o.x) } else { (o.x, o.y) }
    }

    fn shift(&mut self, j: usize, vertical: bool, d: i16) {
        let o = &mut self.objs[j];
        if vertical { o.y += d } else { o.x += d }
    }

    /// `3b2f:0ff9` / `3b2f:129b`: a moving bar pushes the bar in front of it.
    fn bar_to_bar(&mut self, i: usize, j: usize, vertical: bool) -> bool {
        let (pi, ci) = self.axis(i, vertical);
        let (pj, cj) = self.axis(j, vertical);
        if ci != cj {
            return false;
        }
        let (p, q) = (&self.objs[i], &self.objs[j]);
        let s = pi - p.dir;
        let touching = if pj < s {
            !(p.t == q.t && p.dir > 0) && s <= pj + q.len * 2
        } else {
            !(p.t == q.t && p.dir < 0) && pj <= p.len * 2 + s
        };
        if !touching {
            return false;
        }
        let d = p.dir;
        if self.objs[j].dir == 0 {
            self.objs[j].dir = d;
            self.shift(j, vertical, d);
        }
        if self.objs[j].dir != d {
            self.clash = true;
        }
        true
    }

    /// `3b2f:111d` / `3b2f:11dc`: a bar end reaching a button presses it; moving away
    /// releases it.
    fn bar_to_button(&mut self, i: usize, j: usize, vertical: bool) -> bool {
        let (pi, ci) = self.axis(i, vertical);
        let (pj, cj) = self.axis(j, vertical);
        if ci != cj {
            return false;
        }
        let (p, q) = (&self.objs[i], &self.objs[j]);
        let (near, far) = if vertical { (8, 9) } else { (7, 8) };
        let mut frame = None;
        if q.t == BUTTON_R || q.t == BUTTON_D {
            // button on the far (right / bottom) side: hit by the bar's leading end
            let s = pi - p.dir;
            if pj + near == s {
                if p.dir > 0 {
                    frame = Some(0);
                }
            } else if pj + far == s && p.dir < 0 {
                frame = Some(1);
            }
        } else {
            let s = pi - p.dir + p.len * 2;
            if pj + 1 == s {
                if p.dir < 0 {
                    frame = Some(0);
                }
            } else if s == pj && p.dir > 0 {
                frame = Some(1);
            }
        }
        if let Some(f) = frame {
            self.objs[j].frame = f;
        }
        false
    }

    /// `3b2f:13bf` / `3b2f:15c3`: a gear moves a rack whose teeth it touches.
    fn gear_to_rack(&mut self, i: usize, j: usize, vertical: bool) -> bool {
        let (g, r) = (&self.objs[i], &self.objs[j]);
        let t = g.t;
        let (gp, gc) = if vertical { (g.y, g.x) } else { (g.x, g.y) };
        let (rp, rc) = if vertical { (r.y, r.x) } else { (r.x, r.y) };
        let s = rc - gc;
        let sign = if vertical { -1 } else { 1 };
        let d = if s == t + 1 {
            sign * g.dir
        } else if s == -(t + 2) {
            -sign * g.dir
        } else {
            return false;
        };
        let sv = rp - r.dir + d;
        if (gp + t) * 3 + (t ^ 1) < sv || sv + r.len * 2 < (gp - t) * 3 {
            return false;
        }
        if self.objs[j].dir == 0 {
            self.objs[j].dir = d;
            self.shift(j, vertical, d);
        }
        let rp = self.axis(j, vertical).0;
        if self.objs[j].dir != d || rp < 0 {
            self.clash = true;
        }
        true
    }

    /// `3b2f:14ae` / `3b2f:16b2`: a moving rack turns a gear whose teeth it touches.
    fn rack_to_gear(&mut self, i: usize, j: usize, vertical: bool) -> bool {
        let (r, g) = (&self.objs[i], &self.objs[j]);
        let t = g.t;
        let (gp, gc) = if vertical { (g.y, g.x) } else { (g.x, g.y) };
        let (rp, rc) = if vertical { (r.y, r.x) } else { (r.x, r.y) };
        let s = rc - gc;
        let sign = if vertical { -1 } else { 1 };
        let d = if s == t + 1 {
            sign * r.dir
        } else if s == -(t + 2) {
            -sign * r.dir
        } else {
            return false;
        };
        if (gp + t) * 3 + (t ^ 1) < rp || rp + r.len * 2 < (gp - t) * 3 {
            return false;
        }
        if self.objs[j].dir == 0 {
            self.turn(j, d);
        }
        if self.objs[j].dir != d {
            self.clash = true;
        }
        true
    }
}

/// Crank picture position.
fn crank_at(o: &Obj) -> (i32, i32) {
    (o.x as i32 * 9 + 0x43, o.y as i32 * 9 + 0xa)
}

/// Centre of the handle drawn for a crank frame.
fn handle_center(o: &Obj, frame: i16) -> Vec2 {
    let (x, y) = crank_at(o);
    let r = HANDLE[frame as usize + 1];
    vec2((x + (r.0 + r.2) / 2) as f32, (y + (r.1 + r.3) / 2) as f32)
}

pub struct GearScreen {
    pub number: usize,
    board: Board,
    start: Board,
    palette: Palette,
    text: Text,
    held: Option<usize>,
    cranking: bool,
    mouse: Vec2,
    clock: f64,
    overlay: Option<Vec<Vec<u8>>>,
    status: Vec<Vec<u8>>,
    hint_flash: f64,
    sound: PuzzleSounds,
    solved: bool,
    pub outcome: Option<Outcome>,
}

fn record_text(assets: &Assets, id: u16) -> Vec<u8> {
    assets.res.get(ResourceId(id)).map(|r| r.data.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default()
}

impl GearScreen {
    pub fn count(assets: &Assets) -> usize {
        (0..64u16).take_while(|i| assets.res.get(ResourceId(PUZZLES + i)).map(|r| r.kind == b'F').unwrap_or(false)).count()
    }

    pub fn new(assets: &mut Assets, number: usize) -> Option<Self> {
        let n = Self::count(assets).max(1);
        let number = number % n;
        let rec = assets.res.get(ResourceId(PUZZLES + number as u16)).ok()?;
        let board = Board::parse(&rec.data)?;
        let palette = assets.palette(&[PALETTE]);
        let text = Text::load(assets);
        let mut s = GearScreen {
            number,
            start: board.clone(),
            board,
            palette,
            text,
            held: None,
            cranking: false,
            mouse: Vec2::ZERO,
            clock: 0.0,
            overlay: None,
            status: Vec::new(),
            hint_flash: 0.0,
            sound: PuzzleSounds::new(assets, SOUNDS, CUES),
            solved: false,
            outcome: None,
        };
        s.status = s.wrap(&record_text(assets, INSTRUCTIONS), 300);
        Some(s)
    }

    fn wrap(&self, text: &[u8], width: i16) -> Vec<Vec<u8>> {
        match self.text.fonts.first() {
            Some(f) => f.wrap(text, width),
            None => vec![text.to_vec()],
        }
    }

    /// Top-left of the held gear's picture: centred under the pointer (the original
    /// keeps the pointer at the picture's corner).
    fn held_at(&self) -> (i32, i32) {
        let t = self.held.map(|h| self.board.objs[h].t as usize).unwrap_or(0);
        (self.mouse.x as i32 - GEAR_R[t], self.mouse.y as i32 - GEAR_R[t])
    }

    /// Mouse button pressed at a logical position.
    pub fn press(&mut self, assets: &Assets, p: Vec2) {
        self.mouse = p;
        if self.overlay.take().is_some() {
            if self.solved {
                self.outcome = Some(Outcome::Solved { go_through: true });
            }
            return;
        }
        if self.solved {
            return;
        }
        if HINT.contains(p) {
            self.hint_flash = 0.25;
            let hint = record_text(assets, HINTS + self.number as u16);
            self.overlay = Some(self.wrap(&hint, 206));
            self.sound.hint();
            return;
        }
        for t in [SMALL, LARGE] {
            let (cx, cy, r) = SIDEBAR_HIT[t as usize];
            if (p - vec2(cx, cy)).length() <= r {
                // 3b2f:0a22: return the held gear, or take one
                if self.held.take().is_none() {
                    self.held = self.board.take_from_sidebar(t);
                    if self.held.is_some() {
                        self.sound.play(0, 1);
                    }
                } else {
                    self.sound.play(1, 1);
                }
                return;
            }
        }
        if let Some(h) = self.held {
            if BOARD.contains(p) {
                let (x, y) = self.held_at();
                if self.board.drop(h, x, y) {
                    self.held = None;
                    self.sound.play(0, 1);
                }
            }
            return;
        }
        // a gear on the board (circle regions 1200 + n)
        let hit = self.board.objs.iter().position(|o| {
            o.t <= LARGE && o.x != OFF_BOARD && {
                let t = o.t as usize;
                let c = vec2((GEAR_X[t] + o.x as i32 * 9 + GEAR_R[t]) as f32, (GEAR_Y[t] + o.y as i32 * 9 + GEAR_R[t]) as f32);
                (p - c).length() <= GEAR_R[t] as f32
            }
        });
        if let Some(i) = hit {
            self.board.lift(i);
            self.held = Some(i);
            self.sound.play(1, 1);
            return;
        }
        // the crank handle (region 1100 at the handle's current place)
        let c = &self.board.objs[0];
        let (x, y) = crank_at(c);
        let r = HANDLE[c.frame as usize + 1];
        if p.x >= (x + r.0) as f32 && p.x < (x + r.2) as f32 && p.y >= (y + r.1) as f32 && p.y < (y + r.3) as f32 {
            self.board.start_crank();
            self.cranking = true;
        }
    }

    /// One crank frame toward the mouse; false when there is nothing to do or it clashed.
    pub fn crank_toward(&mut self, p: Vec2) -> bool {
        let c = &self.board.objs[0];
        let centre = vec2((crank_at(c).0 + 30) as f32, (crank_at(c).1 + 30) as f32);
        let angle = |v: Vec2| (v - centre).y.atan2((v - centre).x);
        let target = (0..CRANK_FRAMES)
            .min_by(|&a, &b| {
                let da = (angle(handle_center(c, a)) - angle(p)).sin().abs() + (1.0 - (angle(handle_center(c, a)) - angle(p)).cos());
                let db = (angle(handle_center(c, b)) - angle(p)).sin().abs() + (1.0 - (angle(handle_center(c, b)) - angle(p)).cos());
                da.total_cmp(&db)
            })
            .unwrap_or(c.frame);
        if target == c.frame {
            return false;
        }
        let forward = wrap(target - c.frame, CRANK_FRAMES) <= CRANK_FRAMES / 2;
        let moved = self.board.crank_step(if forward { -1 } else { 1 });
        self.sound.play(0, 1);
        if let Some(i) = self.board.button_sound() {
            self.sound.play(i, 2);
        }
        moved
    }

    /// Mouse button let go.
    pub fn release(&mut self) {
        if !std::mem::take(&mut self.cranking) {
            return;
        }
        if self.board.solved() {
            self.solved = true;
            self.sound.solved();
        } else {
            self.board.spring_back();
        }
    }

    /// Scripted drag of the crank handle: press at the first point, then follow the
    /// others (captures).
    pub fn drag_crank(&mut self, assets: &Assets, points: &[Vec2]) {
        let Some((&first, rest)) = points.split_first() else { return };
        self.press(assets, first);
        for &p in rest {
            self.mouse = p;
            for _ in 0..CRANK_FRAMES {
                if !self.crank_toward(p) {
                    break;
                }
            }
        }
    }

    pub fn show_result(&mut self, assets: &Assets) {
        if self.solved && self.overlay.is_none() {
            self.overlay = Some(self.wrap(&record_text(assets, SOLVED_TEXT), 206));
        }
    }

    /// Marks the puzzle solved (scripted captures).
    pub fn solve_now(&mut self, assets: &Assets) {
        self.solved = true;
        self.sound.solved();
        self.show_result(assets);
    }

    pub fn press_enter(&mut self, assets: &Assets) {
        if self.solved {
            self.overlay = None;
            self.outcome = Some(Outcome::Solved { go_through: true });
        } else {
            self.press(assets, Vec2::new(-1.0, -1.0));
        }
    }

    pub fn reset(&mut self) {
        self.board = self.start.clone();
        self.held = None;
    }

    pub fn update(&mut self, assets: &Assets, scr: &Screen, dt: f64) {
        if let Some(m) = scr.mouse() {
            self.mouse = m;
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            let p = self.mouse;
            self.press(assets, p);
        }
        if self.cranking {
            self.clock += dt;
            while self.clock >= STEP_SECONDS {
                self.clock -= STEP_SECONDS;
                let m = self.mouse;
                self.crank_toward(m);
            }
            if !is_mouse_button_down(MouseButton::Left) {
                self.release();
                self.show_result(assets);
            }
        }
        if is_key_pressed(KeyCode::Escape) {
            self.sound.leave();
            self.outcome = Some(Outcome::Left);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
            self.press_enter(assets);
        }
        self.tick(dt);
    }

    pub fn tick(&mut self, dt: f64) {
        self.hint_flash = (self.hint_flash - dt).max(0.0);
        self.sound.tick(dt);
    }

    fn frame(assets: &mut Assets, group: u16, frame: i16) -> Option<PicRef> {
        let frames = assets.frame_indices(ResourceId(group));
        frames.get(frame.max(0) as usize).map(|&s| PicRef::sub(group, s as u16))
    }

    fn draw_frame(assets: &mut Assets, scr: &Screen, pal: &Palette, group: u16, frame: i16, x: f32, y: f32) {
        if let Some(pic) = Self::frame(assets, group, frame) {
            if let Some(s) = assets.sprite(pic, pal) {
                scr.draw(&s, vec2(x, y));
            }
        }
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        let pal = self.palette.clone();
        let color = |i: u8| {
            let c = pal.colors[i as usize];
            Color::from_rgba(c[0], c[1], c[2], 255)
        };
        if let Some(s) = assets.sprite(PicRef::top(BACKGROUND), &pal) {
            scr.draw(&s, vec2(0.0, BACKGROUND_Y));
        }
        let hline = |x: i32, y: i32, w: i32, c: Color| {
            let p = scr.to_window(vec2(x as f32, y as f32));
            draw_rectangle(p.x, p.y, w as f32 * scr.scale, scr.scale, c);
        };
        // 3b2f:01e4: axles in colour 7, empty grid points in colour 1
        for row in 0..ROWS {
            for col in 0..COLS {
                let c = color(if self.board.dot(col, row) { 7 } else { 1 });
                let (x, y) = (col as i32 * 9, row as i32 * 9);
                hline(x + 0x60, y + 0x27, 2, c);
                hline(x + 0x5f, y + 0x28, 4, c);
                hline(x + 0x60, y + 0x29, 2, c);
            }
        }
        // 3b2f:024f: gears, bars and the crank from the last object down, then buttons
        let crank_group = if self.cranking { CRANK_TURNING } else { CRANK_IDLE };
        for o in self.board.objs.iter().rev() {
            let (x, y) = (o.x as i32, o.y as i32);
            match o.t {
                SMALL | LARGE if o.x != OFF_BOARD => {
                    let t = o.t as usize;
                    Self::draw_frame(assets, scr, &pal, GEAR_GROUPS[t], o.frame, (GEAR_X[t] + x * 9) as f32, (GEAR_Y[t] + y * 9) as f32);
                }
                CRANK => {
                    let (cx, cy) = crank_at(o);
                    Self::draw_frame(assets, scr, &pal, crank_group, o.frame, cx as f32, cy as f32);
                }
                H_BAR | V_BAR | H_TEETH | V_TEETH => {
                    for k in 0..o.len.max(0) as i32 {
                        let (piece, px, py) = match o.t {
                            H_BAR => (1, k * 6 + x * 3 + 0x60, y * 9 + 0x2b),
                            V_BAR => (3, x * 9 + 0x63, k * 6 + y * 3 + 0x27),
                            H_TEETH => (0, k * 6 + x * 3 + 0x60, y * 9 + 0x28),
                            _ => (2, x * 9 + 0x61, k * 6 + y * 3 + 0x27),
                        };
                        Self::draw_frame(assets, scr, &pal, BAR_PIECES, piece, px as f32, py as f32);
                    }
                }
                _ => {}
            }
        }
        for o in self.board.objs.iter().skip(1) {
            let (x, y) = (o.x as i32, o.y as i32);
            let (first, px, py) = match o.t {
                BUTTON_R => (0, x * 3 + 0x60, y * 9 + 0x22),
                BUTTON_L => (2, x * 3 + 0x5e, y * 9 + 0x22),
                BUTTON_U => (6, x * 9 + 0x5b, y * 3 + 0x27),
                BUTTON_D => (4, x * 9 + 0x5b, y * 3 + 0x29),
                _ => continue,
            };
            Self::draw_frame(assets, scr, &pal, BUTTONS, first + o.frame, px as f32, py as f32);
        }
        // 3b2f:00a9: sidebar gears and how many are left
        for t in [SMALL, LARGE] {
            let i = t as usize;
            let n = self.board.sidebar_count(t) - usize::from(self.held.is_some_and(|h| self.board.objs[h].t == t));
            if n > 0 {
                Self::draw_frame(assets, scr, &pal, GEAR_GROUPS[i], 0, SIDEBAR_X[i], SIDEBAR_Y[i]);
            }
            let y = COUNT_Y[i];
            Self::draw_frame(assets, scr, &pal, DIGITS, (n / 10) as i16, COUNT_X[0], y);
            Self::draw_frame(assets, scr, &pal, DIGITS, (n % 10) as i16, COUNT_X[1], y);
        }
        if self.hint_flash > 0.0 {
            if let Some(s) = assets.sprite(PicRef::top(HINT_PRESSED), &pal) {
                scr.draw(&s, vec2(HINT.x, HINT.y));
            }
        }
        // the held gear follows the pointer
        if let Some(h) = self.held {
            let o = &self.board.objs[h];
            let (x, y) = self.held_at();
            Self::draw_frame(assets, scr, &pal, GEAR_GROUPS[o.t as usize], o.frame, x as f32, y as f32);
        }
        let hd = assets.use_hd;
        let lh = self.text.fonts.first().map(|f| f.line_height() as f32).unwrap_or(9.0);
        for (i, line) in self.status.iter().enumerate() {
            self.text.draw_line(scr, hd, 0, 10.0, 172.0 + i as f32 * lh, line, color(15), None);
        }
        if let Some(lines) = &self.overlay {
            // over the board, growing down over the instructions for a long hint
            let (x, top) = (BOARD.x + 4.0, BOARD.y - 6.0);
            let h = (lines.len() as f32 * lh + 8.0).min(198.0 - top);
            let p = scr.to_window(vec2(x, top));
            draw_rectangle(p.x, p.y, (BOARD.w - 8.0) * scr.scale, h * scr.scale, color(15));
            for (i, line) in lines.iter().enumerate() {
                let y = top + 4.0 + i as f32 * lh;
                if y + lh > top + h {
                    break;
                }
                self.text.draw_line(scr, hd, 0, x + 6.0, y, line, color(0), None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boards() -> Option<Vec<Board>> {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let res = tlc::ResourceSet::open_dir(&game, "gizmo").ok()?;
        Some((0..31u16).filter_map(|i| res.get(ResourceId(PUZZLES + i)).ok().and_then(|r| Board::parse(&r.data))).collect())
    }

    /// Cranks one way until the buttons are all pressed or it jams.
    fn crank_solves(b: &Board) -> bool {
        for dir in [-1, 1] {
            let mut b = b.clone();
            b.start_crank();
            for _ in 0..200 {
                if !b.crank_step(dir) {
                    break;
                }
                if b.solved() {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn first_puzzle_solves_with_the_large_gear() {
        let Some(bs) = boards() else {
            eprintln!("game files missing; skipped");
            return;
        };
        assert_eq!(bs.len(), 31);
        let mut b = bs[0].clone();
        assert!(!crank_solves(&b), "solved without a gear");
        let g = b.take_from_sidebar(LARGE).unwrap();
        // the only axle is at (11, 5): picture top-left = dot * 9 + offset
        assert!(b.drop(g, 75 + 11 * 9, 21 + 5 * 9));
        assert_eq!((b.objs[g].x, b.objs[g].y), (11, 5));
        assert!(crank_solves(&b), "large gear on the axle does not solve puzzle 1");
    }

    #[test]
    fn springs_back_when_unsolved() {
        let Some(bs) = boards() else { return };
        let mut b = bs[0].clone();
        let g = b.take_from_sidebar(LARGE).unwrap();
        b.drop(g, 75 + 11 * 9, 21 + 5 * 9);
        let before = b.objs.clone();
        b.start_crank();
        b.crank_step(-1);
        b.spring_back();
        assert_eq!(b.objs.iter().map(|o| (o.frame, o.x, o.y)).collect::<Vec<_>>(), before.iter().map(|o| (o.frame, o.x, o.y)).collect::<Vec<_>>());
    }

    /// Places sidebar gears on axles that mesh with the crank, a placed gear or a rack,
    /// depth first, until cranking solves.
    fn search(b: &Board, seen: &mut std::collections::HashSet<Vec<(i16, i16, i16)>>, budget: &mut u32) -> bool {
        let mut key: Vec<_> = b.objs.iter().filter(|o| o.t <= LARGE && o.x != OFF_BOARD).map(|o| (o.t, o.x, o.y)).collect();
        key.sort();
        if *budget == 0 || !seen.insert(key) {
            return false;
        }
        *budget -= 1;
        if crank_solves(b) {
            return true;
        }
        let placed: Vec<(i16, i16, i16)> = b
            .objs
            .iter()
            .filter(|o| (o.t <= LARGE && o.x != OFF_BOARD) || o.t == CRANK)
            .map(|o| (if o.t == CRANK { SMALL } else { o.t }, o.x, o.y))
            .collect();
        for t in [SMALL, LARGE] {
            let Some(g) = b.take_from_sidebar(t) else { continue };
            for row in 0..ROWS {
                for col in 0..COLS {
                    let meshes = placed.iter().any(|&(pt, px, py)| {
                        let (dx, dy) = ((col - px).abs(), (row - py).abs());
                        dx <= 4 && dy <= 4 && MESH[t as usize][pt as usize][dy as usize][dx as usize] != 0
                    });
                    let near_rack = b.objs.iter().any(|o| {
                        let (gp, gc, rp, rc) = match o.t {
                            H_TEETH => (col, row, o.x, o.y),
                            V_TEETH => (row, col, o.y, o.x),
                            _ => return false,
                        };
                        let s = rc - gc;
                        (s == t + 1 || s == -(t + 2)) && (gp + t) * 3 + (t ^ 1) >= rp && rp + o.len * 2 >= (gp - t) * 3
                    });
                    if !b.dot(col, row) || !(meshes || near_rack) {
                        continue;
                    }
                    let mut nb = b.clone();
                    let tt = t as usize;
                    if nb.drop(g, GEAR_X[tt] + col as i32 * 9, GEAR_Y[tt] + row as i32 * 9) && search(&nb, seen, budget) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Shortest chains of small gears from the crank to each axle where a small gear
    /// meshes with the rack `rack` (breadth first over (axle, chain parity)); true when
    /// one of them, placed and cranked, solves.
    fn chain_solves(b: &Board, rack: usize) -> bool {
        use std::collections::{HashMap, VecDeque};
        let steps = [(2, 0), (-2, 0), (2, 1), (2, -1), (-2, 1), (-2, -1), (0, 2), (0, -2), (1, 2), (-1, 2), (1, -2), (-1, -2)];
        let c = &b.objs[0];
        let r = &b.objs[rack];
        let reaches = |col: i16, row: i16| {
            let (gp, gc, rp, rc) = if r.t == H_TEETH { (col, row, r.x, r.y) } else { (row, col, r.y, r.x) };
            let s = rc - gc;
            (s == 1 || s == -2) && gp * 3 + 1 >= rp && rp + r.len * 2 >= gp * 3
        };
        let start = (c.x, c.y, 0u8);
        let mut prev: HashMap<(i16, i16, u8), (i16, i16, u8)> = HashMap::from([(start, start)]);
        let mut q = VecDeque::from([start]);
        let mut ends = Vec::new();
        while let Some((x, y, p)) = q.pop_front() {
            if (x, y) != (c.x, c.y) && reaches(x, y) {
                ends.push((x, y, p));
            }
            for (dx, dy) in steps {
                let n = (x + dx, y + dy, p ^ 1);
                if b.dot(n.0, n.1) && !prev.contains_key(&n) {
                    prev.insert(n, (x, y, p));
                    q.push_back(n);
                }
            }
        }
        ends.into_iter().any(|end| {
            let (mut at, mut nb) = (end, b.clone());
            while at != start {
                let Some(g) = nb.take_from_sidebar(SMALL) else { return false };
                if !nb.drop(g, GEAR_X[0] + at.0 as i32 * 9, GEAR_Y[0] + at.1 as i32 * 9) {
                    return false;
                }
                at = prev[&at];
            }
            crank_solves(&nb)
        })
    }

    #[test]
    fn open_field_puzzle_solves_with_a_gear_chain() {
        let Some(bs) = boards() else { return };
        // puzzle 22: the crank drives the bottom rack itself; a chain of small gears has
        // to reach the rack on the left edge
        let b = &bs[21];
        let rack = b.objs.iter().position(|o| o.t == V_TEETH).unwrap();
        assert!(chain_solves(b, rack));
    }

    /// Whether a gear of type `t` at (col, row) touches the teeth of rack `r` with the
    /// rack moved up to `travel` thirds of a point either way, and whether it does at the
    /// rack's starting place.
    fn rack_contact(t: i16, col: i16, row: i16, r: &Obj, travel: i16) -> (bool, bool) {
        let (gp, gc, rp, rc) = match r.t {
            H_TEETH => (col, row, r.x, r.y),
            V_TEETH => (row, col, r.y, r.x),
            _ => return (false, false),
        };
        let s = rc - gc;
        let side = s == t + 1 || s == -(t + 2);
        let within = |m: i16| (gp + t) * 3 + (t ^ 1) + m >= rp && rp + r.len * 2 + m >= (gp - t) * 3;
        (side && within(travel), side && within(0))
    }

    /// How far a rack is taken to move while cranking, in thirds of a point.
    const TRAVEL: i16 = 6;

    /// Gears on the board, with the crank as a small gear: (index, type, col, row).
    fn gears_on(b: &Board) -> Vec<(usize, i16, i16, i16)> {
        b.objs
            .iter()
            .enumerate()
            .filter(|(_, o)| (o.t <= LARGE && o.x != OFF_BOARD) || o.t == CRANK)
            .map(|(i, o)| (i, if o.t == CRANK { SMALL } else { o.t }, o.x, o.y))
            .collect()
    }

    /// Whether gears of types a and b at these points mesh.
    fn meshes(a: i16, ax: i16, ay: i16, b: i16, bx: i16, by: i16) -> bool {
        let (dx, dy) = ((ax - bx).abs(), (ay - by).abs());
        dx <= 4 && dy <= 4 && MESH[a as usize][b as usize][dy as usize][dx as usize] != 0
    }

    /// Shortest chains of gears (small or large) from any gear on the board to a point
    /// where a gear drives rack `rack`, one per (end, parity). A chain link may only mesh
    /// with the link before it, and may not touch any other rack's teeth. Parity is
    /// counted from the crank: `parity[i]` for gears on the board.
    fn chains_to(b: &Board, parity: &std::collections::HashMap<usize, u8>, rack: usize) -> Vec<Vec<(i16, i16, i16, u8)>> {
        use std::collections::{HashMap, VecDeque};
        type Node = (i16, i16, i16, u8);
        let on = gears_on(b);
        let free = |t: i16, x: i16, y: i16| {
            b.dot(x, y)
                && on.iter().all(|&(_, ot, ox, oy)| {
                    let (dx, dy) = ((x - ox) as i32, (y - oy) as i32);
                    dx * dx + dy * dy >= MIN_DIST2[t as usize][ot as usize]
                })
                && b.objs.iter().enumerate().all(|(j, o)| j == rack || !rack_contact(t, x, y, o, TRAVEL).0)
        };
        let mut prev: HashMap<Node, Option<Node>> = HashMap::new();
        let mut q = VecDeque::new();
        let mut ends = Vec::new();
        // first links: next to one gear on the board and meshing no other
        for &(i, gt, gx, gy) in &on {
            for t in [SMALL, LARGE] {
                for dy in -4..=4 {
                    for dx in -4..=4 {
                        let (x, y) = (gx + dx, gy + dy);
                        let n = (t, x, y, parity[&i] ^ 1);
                        if meshes(t, x, y, gt, gx, gy)
                            && free(t, x, y)
                            && on.iter().filter(|&&(_, ot, ox, oy)| meshes(t, x, y, ot, ox, oy)).count() == 1
                            && !prev.contains_key(&n)
                        {
                            prev.insert(n, None);
                            q.push_back(n);
                        }
                    }
                }
            }
        }
        while let Some(n @ (t, x, y, p)) = q.pop_front() {
            if rack_contact(t, x, y, &b.objs[rack], 0).1 {
                ends.push(n);
                continue;
            }
            for nt in [SMALL, LARGE] {
                for dy in -4..=4 {
                    for dx in -4..=4 {
                        let (nx, ny) = (x + dx, y + dy);
                        let m = (nt, nx, ny, p ^ 1);
                        if meshes(nt, nx, ny, t, x, y)
                            && free(nt, nx, ny)
                            && !on.iter().any(|&(_, ot, ox, oy)| meshes(nt, nx, ny, ot, ox, oy))
                            && !prev.contains_key(&m)
                        {
                            prev.insert(m, Some(n));
                            q.push_back(m);
                        }
                    }
                }
            }
        }
        ends.into_iter()
            .map(|e| {
                let mut path = vec![e];
                while let Some(Some(p)) = prev.get(path.last().unwrap()) {
                    path.push(*p);
                }
                path.reverse();
                path
            })
            .collect()
    }

    /// Places a chain; false when a link is refused, meshes a link other than the one
    /// before it, or the sidebar runs out.
    fn place_chain(b: &mut Board, parity: &mut std::collections::HashMap<usize, u8>, chain: &[(i16, i16, i16, u8)]) -> bool {
        for &(t, x, y, p) in chain {
            if gears_on(b).iter().filter(|&&(_, ot, ox, oy)| meshes(t, x, y, ot, ox, oy)).count() != 1 {
                return false;
            }
            let Some(g) = b.take_from_sidebar(t) else { return false };
            if !b.drop(g, GEAR_X[t as usize] + x as i32 * 9, GEAR_Y[t as usize] + y as i32 * 9) {
                return false;
            }
            parity.insert(g, p);
        }
        true
    }

    /// Drives every rack the crank does not reach: for each rack in turn, tries its
    /// chains (both parities, every end), depth first, until cranking solves.
    fn racks_solve(b: &Board, parity: &std::collections::HashMap<usize, u8>, racks: &[usize], budget: &mut u32) -> Option<Board> {
        let Some((&r, rest)) = racks.split_first() else {
            return crank_solves(b).then(|| b.clone());
        };
        let mut chains = chains_to(b, parity, r);
        // a few of each parity, shortest first
        chains.sort_by_key(|c| c.len());
        let mut tried = [0; 2];
        for c in chains {
            let p = c.last().unwrap().3 as usize;
            if tried[p] == 6 || *budget == 0 {
                continue;
            }
            tried[p] += 1;
            *budget -= 1;
            let (mut nb, mut np) = (b.clone(), parity.clone());
            if place_chain(&mut nb, &mut np, &c) {
                if let Some(s) = racks_solve(&nb, &np, rest, budget) {
                    return Some(s);
                }
            }
        }
        None
    }

    /// Solves a puzzle whose racks all sit on the board's edges or by the crank: the
    /// racks the crank turns at the start need nothing, the others get a gear chain.
    fn rack_puzzle_solves(b: &Board) -> Option<Board> {
        let c = &b.objs[0];
        let racks: Vec<usize> = (0..b.objs.len())
            .filter(|&j| matches!(b.objs[j].t, H_TEETH | V_TEETH) && !rack_contact(SMALL, c.x, c.y, &b.objs[j], 0).1)
            .collect();
        let parity = std::collections::HashMap::from([(0, 0)]);
        // every order of the racks
        let mut orders = vec![racks.clone()];
        let mut perm = racks;
        while next_permutation(&mut perm) {
            orders.push(perm.clone());
        }
        let mut budget = 20_000;
        orders.iter().find_map(|o| racks_solve(b, &parity, o, &mut budget))
    }

    fn next_permutation(v: &mut [usize]) -> bool {
        let Some(i) = (1..v.len()).rev().find(|&i| v[i - 1] < v[i]) else { return false };
        let j = (i..v.len()).rev().find(|&j| v[j] > v[i - 1]).unwrap();
        v.swap(i - 1, j);
        v[i..].reverse();
        true
    }

    #[test]
    fn four_rack_puzzles_solve_with_gear_chains() {
        let Some(bs) = boards() else { return };
        // puzzles 25 and 26: two racks on each side edge (and in 26 one by the crank),
        // each pair moving apart to press the buttons above and below them
        for n in [25, 26] {
            assert!(!crank_solves(&bs[n - 1]), "puzzle {n} solved without gears");
            let s = rack_puzzle_solves(&bs[n - 1]);
            let s = s.unwrap_or_else(|| panic!("no gear chains solve puzzle {n}"));
            let used = s.objs.iter().filter(|o| o.t <= LARGE && o.x != OFF_BOARD).count();
            eprintln!("puzzle {n}: solved with {used} gears");
        }
    }

    /// Puzzles 22, 25 and 26 are open fields (nearly every point an axle, 20-30 gears)
    /// that this search cannot cover; they are checked with gear chains above.
    #[test]
    fn every_puzzle_can_be_solved() {
        let Some(bs) = boards() else { return };
        let unsolved: Vec<usize> = bs
            .iter()
            .enumerate()
            .filter(|(i, _)| ![21, 24, 25].contains(i))
            .filter(|(_, b)| !search(b, &mut Default::default(), &mut 2_000_000))
            .map(|(i, _)| i + 1)
            .collect();
        assert!(unsolved.is_empty(), "no solution found for puzzles {unsolved:?}");
    }
}
