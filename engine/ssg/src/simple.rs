//! The simple machines puzzle (DOS module 3938, entry `3938:0000`).
//!
//! The board shows an everyday machine; the player puts simple machines from the sidebar
//! (lever, pulley, wheel and axle, and so on) on the parts of it they belong to, then
//! clicks CHECK. Each piece that sits on a matching part plays its animation and fills
//! that part in; the others go back to the sidebar. The puzzle is solved when every part
//! is filled.
//!
//! Data: F 0x206d + n, 1392 bytes: eight sidebar counts (bytes), the machine's x and y
//! (words), then ten 138-byte parts: x and y of its filled-in picture, six 22-byte click
//! regions (kind 2 = unused; then x, y, w, h) and the kind of simple machine it takes
//! (8 = nothing). x01 0x2059 + n holds the machine (frame 0), the machine when finished
//! (frame 1) and each part filled in (frame 2 + part). The executable's data segment holds
//! each kind's sidebar position, count position and hot spot (DS:0x3402, 15 bytes per
//! kind) and its animation offset (DS:0x347a, 0x348a).

use macroquad::prelude::*;

use crate::assets::Assets;
use crate::puzzle_ui::{record_text, PuzzleUi};
use crate::puzzles::Outcome;
use crate::screen::Screen;
use crate::sound::Cues;

const PUZZLES: u16 = 0x206d;
const COUNT: usize = 20;
const MACHINES: u16 = 0x2059;
const BACKGROUND: u16 = 0x204a;
const PALETTE: u16 = 0x204b;
/// Pieces by kind, as placed and held.
const PIECES: u16 = 0x2050;
/// Each kind's animation; frame 0 is its sidebar picture.
const ANIMATIONS: u16 = 0x2051;
const DIGITS: u16 = 0x204f;
const CHECK_PRESSED: u16 = 0x1096;
const HINT_PRESSED: u16 = 0x1095;
/// Hint parts: one per kind, and an introduction for the first three puzzles.
const KIND_HINTS: u16 = 0x2081;
const INSTRUCTIONS: u16 = 0x2082;
const INTRO_HINT: u16 = 0x2083;
const BACKGROUND_Y: f32 = 10.0;
/// Screen regions (DS:0x33aa, 0x33c0, 0x33d6, 0x33ec).
const BOARD: Rect = Rect { x: 66.0, y: 14.0, w: 245.0, h: 142.0 };
/// Sounds (`3938:0000`): 0 a piece taken (`09df`, `0345`), 1 put down (`0233`, `099f`),
/// 14 CHECK (`054d`), 17 a piece flying back (`0671`), 19 the finished machine
/// (`0750`); each kind's animation loops its own sound (DS:0x3402 + 15 * kind + 13).
const SOUNDS: u16 = 0x11ca;
const CUES: Cues = Cues { hint: 18, exit: 21, fanfare: 3, score: 22 };
const CHECK: Rect = Rect { x: 10.0, y: 150.0, w: 36.0, h: 13.0 };
const SIDEBAR: Rect = Rect { x: 4.0, y: 49.0, w: 48.0, h: 98.0 };
const HINT: Rect = Rect { x: 11.0, y: 13.0, w: 35.0, h: 15.0 };
const KINDS: usize = 8;
const PARTS: usize = 10;
const SLOTS: usize = 10;
const DONE: i16 = 8;
const NONE: usize = 9;
/// Timer ticks: per animation frame, per step back to the sidebar (5 steps), and the
/// CHECK button flash.
const FRAME_TICKS: f64 = 40.0;
const FLY_TICKS: f64 = 5.0;
const FLY_STEPS: i32 = 5;
const PRESS_TICKS: f64 = 30.0;
/// The finished machine glows before the plain picture comes back (`3938:0750` grows it
/// back from the middle in about 40 steps of 3 ticks).
const GLOW_TICKS: f64 = 120.0;
const TICK: f64 = 1.0 / 145.65;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Zone {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub x: i32,
    pub y: i32,
    pub zones: Vec<Zone>,
    /// The kind it takes; 8 once filled (or when unused).
    pub kind: i16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub sidebar: [i16; KINDS],
    pub at: (i32, i32),
    pub parts: Vec<Part>,
}

impl Machine {
    pub fn parse(d: &[u8]) -> Option<Machine> {
        let w = |o: usize| d.get(o..o + 2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32);
        let mut sidebar = [0; KINDS];
        for (k, s) in sidebar.iter_mut().enumerate() {
            *s = *d.get(k)? as i8 as i16;
        }
        let mut parts = Vec::new();
        for t in 0..PARTS {
            let b = 12 + 138 * t;
            let mut zones = Vec::new();
            for j in 0..6 {
                let z = b + 4 + 22 * j;
                if w(z)? != 2 {
                    zones.push(Zone { x: w(z + 2)?, y: w(z + 4)?, w: w(z + 6)?, h: w(z + 8)? });
                }
            }
            parts.push(Part { x: w(b)?, y: w(b + 2)?, zones, kind: w(b + 0x88)? as i16 });
        }
        Some(Machine { sidebar, at: (w(8)?, w(10)?), parts })
    }

    /// `3938:0a64`: the unfilled part taking this kind with a region holding the point.
    pub fn part_at(&self, kind: usize, x: i32, y: i32) -> Option<usize> {
        self.parts.iter().position(|p| {
            p.kind == kind as i16 && p.zones.iter().any(|z| z.x <= x && x < z.x + z.w && z.y <= y && y < z.y + z.h)
        })
    }

    /// `3938:0750`.
    pub fn finished(&self) -> bool {
        self.parts.iter().all(|p| p.kind == DONE)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Kind {
    /// Sound looped while the kind's animation plays.
    sound: usize,
    pic: Vec2,
    digits: Vec2,
    hot: Vec2,
    anim: Vec2,
}

/// A piece on the board (`3938:0233`).
#[derive(Clone, Copy, Debug)]
struct Placed {
    kind: usize,
    x: i32,
    y: i32,
}

/// What CHECK is showing.
#[derive(Clone, Copy, Debug)]
enum Show {
    /// A matching piece's animation, then the part fills in.
    Play { kind: usize, at: Vec2, frame: i16, frames: i16, part: usize },
    /// A piece flying back to the sidebar (`3938:0671`).
    Fly { kind: usize, from: Vec2, step: i32 },
}

pub struct SimpleScreen {
    pub number: usize,
    machine: Machine,
    start: Machine,
    kinds: [Kind; KINDS],
    placed: [Option<Placed>; SLOTS],
    ui: PuzzleUi,
    held: usize,
    mouse: Vec2,
    /// While checking: the next slot to look at and what is showing.
    checking: Option<usize>,
    show: Option<Show>,
    clock: f64,
    pressed: f64,
    hint_pressed: f64,
    glow: f64,
    solved: bool,
    hint: Vec<u8>,
    pub outcome: Option<Outcome>,
}

impl SimpleScreen {
    pub fn new(assets: &mut Assets, number: usize) -> Option<Self> {
        let number = number % COUNT;
        let data = assets.res.get(tlc::ResourceId(PUZZLES + number as u16)).ok()?.data;
        let machine = Machine::parse(&data)?;
        let palette = assets.palette(&[PALETTE]);
        let instructions = record_text(assets, INSTRUCTIONS);
        let ui = PuzzleUi::new(assets, palette, &instructions, vec2(HINT.x, HINT.y)).with_sounds(assets, SOUNDS, CUES);
        let mut kinds = [Kind::default(); KINDS];
        for (k, kind) in kinds.iter_mut().enumerate() {
            let o = 0x3402 + 15 * k as u16;
            let w = |i: u16| assets.exe.ds_word(i).map(|v| v as i16 as f32);
            *kind = Kind {
                sound: assets.exe.ds_word(o + 13)? as usize,
                pic: vec2(w(o)?, w(o + 2)?),
                digits: vec2(w(o + 5)?, w(o + 7)?),
                hot: vec2(w(o + 9)?, w(o + 11)?),
                anim: vec2(w(0x347a + 2 * k as u16)?, w(0x348a + 2 * k as u16)?),
            };
        }
        // 3938:0b59: the hint lists the machines in the sidebar
        let mut hint = Vec::new();
        if number < 3 {
            hint.extend(record_text(assets, INTRO_HINT));
            hint.extend_from_slice(b"\n\n");
        }
        if let Ok(group) = assets.res.get(tlc::ResourceId(KIND_HINTS)).and_then(|r| r.group()) {
            for (k, sub) in group.iter().enumerate().take(KINDS) {
                if machine.sidebar[k] != 0 {
                    hint.extend(sub.data.iter().copied().take_while(|&c| c != 0));
                    hint.extend_from_slice(b"\n\n");
                }
            }
        }
        while hint.last() == Some(&b'\n') {
            hint.pop();
        }
        Some(SimpleScreen {
            number,
            start: machine.clone(),
            machine,
            kinds,
            placed: [None; SLOTS],
            ui,
            held: NONE,
            mouse: Vec2::ZERO,
            checking: None,
            show: None,
            clock: 0.0,
            pressed: 0.0,
            hint_pressed: 0.0,
            glow: 0.0,
            solved: false,
            hint,
            outcome: None,
        })
    }

    fn piece_size(&self, assets: &mut Assets, kind: usize) -> (i32, i32) {
        self.ui.frame_size(assets, PIECES, kind as i16).map(|s| (s.x as i32, s.y as i32)).unwrap_or((0, 0))
    }

    pub fn press(&mut self, assets: &mut Assets, p: Vec2) {
        self.mouse = p;
        if self.ui.overlay.take().is_some() {
            if self.solved {
                self.outcome = Some(Outcome::Solved { go_through: false });
            }
            return;
        }
        if self.checking.is_some() || self.solved {
            return;
        }
        if self.held == NONE && HINT.contains(p) {
            let hint = self.hint.clone();
            self.ui.hint(&hint);
            self.hint_pressed = PRESS_TICKS * TICK;
            return;
        }
        if self.held == NONE && CHECK.contains(p) {
            self.pressed = PRESS_TICKS * TICK;
            self.checking = Some(0);
            self.ui.play(14, 3);
            return;
        }
        if SIDEBAR.contains(p) {
            if self.held != NONE {
                // 3938:099f: back to the sidebar
                self.machine.sidebar[self.held] += 1;
                self.held = NONE;
                self.ui.play(1, 3);
                return;
            }
            // 3938:09df: take one
            for k in 0..KINDS {
                let at = self.kinds[k].pic;
                let size = self.ui.frame_size(assets, ANIMATIONS + k as u16, 0).unwrap_or(Vec2::ZERO);
                if Rect::new(at.x, at.y, size.x, size.y).contains(p) && self.machine.sidebar[k] > 0 {
                    self.machine.sidebar[k] -= 1;
                    self.held = k;
                    self.ui.play(0, 3);
                    return;
                }
            }
            return;
        }
        if !BOARD.contains(p) {
            return;
        }
        if self.held == NONE {
            // 3938:0345: pick up the topmost piece under the pointer
            for i in (0..SLOTS).rev() {
                let Some(pc) = self.placed[i] else { continue };
                let (w, h) = self.piece_size(assets, pc.kind);
                if pc.x <= p.x as i32 && (p.x as i32) < pc.x + w && pc.y <= p.y as i32 && (p.y as i32) < pc.y + h {
                    self.held = pc.kind;
                    self.placed[i] = None;
                    self.ui.play(0, 3);
                    return;
                }
            }
        } else {
            // 3938:0233: put it down where it is drawn, inside the board
            let at = (p - self.kinds[self.held].hot).floor();
            let (x, y) = (at.x as i32, at.y as i32);
            let (w, h) = self.piece_size(assets, self.held);
            if x >= 66 && y >= 14 && x + w <= 311 && y + h <= 156 {
                if let Some(slot) = self.placed.iter().position(|s| s.is_none()) {
                    self.placed[slot] = Some(Placed { kind: self.held, x, y });
                    self.held = NONE;
                    self.ui.play(1, 3);
                }
            }
        }
    }

    /// `3938:054d`: looks at the next piece on the board.
    fn check_next(&mut self, assets: &mut Assets) {
        let Some(mut i) = self.checking else { return };
        while i < SLOTS && self.placed[i].is_none() {
            i += 1;
        }
        if i >= SLOTS {
            self.checking = None;
            if self.machine.finished() {
                // 3938:0750 plays its sound; the solved message follows it
                self.solved = true;
                self.glow = GLOW_TICKS * TICK;
                self.ui.play(19, 5);
            }
            return;
        }
        let pc = self.placed[i].take().unwrap();
        self.checking = Some(i + 1);
        let hot = self.kinds[pc.kind].hot;
        let at = vec2(pc.x as f32, pc.y as f32);
        self.clock = 0.0;
        self.show = Some(match self.machine.part_at(pc.kind, pc.x + hot.x as i32, pc.y + hot.y as i32) {
            Some(part) => {
                self.ui.play_looped(self.kinds[pc.kind].sound, 7);
                let frames = (0..64).take_while(|&f| PuzzleUi::frame(assets, ANIMATIONS + pc.kind as u16, f).is_some()).count().max(2) as i16;
                Show::Play { kind: pc.kind, at: at - self.kinds[pc.kind].anim, frame: 1, frames, part }
            }
            None => {
                self.ui.play(17, 3);
                Show::Fly { kind: pc.kind, from: at, step: 0 }
            }
        });
    }

    pub fn tick(&mut self, assets: &mut Assets, dt: f64) {
        self.ui.tick(dt);
        self.pressed = (self.pressed - dt).max(0.0);
        self.hint_pressed = (self.hint_pressed - dt).max(0.0);
        if self.glow > 0.0 {
            self.glow = (self.glow - dt).max(0.0);
            if self.glow == 0.0 {
                self.ui.stop(19);
                self.ui.show_solved(assets);
            }
        }
        if self.checking.is_none() {
            return;
        }
        self.clock += dt;
        match self.show {
            None => self.check_next(assets),
            Some(Show::Play { kind, at, frame, frames, part }) => {
                if self.clock >= FRAME_TICKS * TICK {
                    self.clock = 0.0;
                    if frame + 1 < frames {
                        self.show = Some(Show::Play { kind, at, frame: frame + 1, frames, part });
                    } else {
                        self.machine.parts[part].kind = DONE;
                        self.show = None;
                        self.ui.stop(self.kinds[kind].sound);
                    }
                }
            }
            Some(Show::Fly { kind, from, step }) => {
                if self.clock >= FLY_TICKS * TICK {
                    self.clock = 0.0;
                    if step + 1 < FLY_STEPS {
                        self.show = Some(Show::Fly { kind, from, step: step + 1 });
                    } else {
                        self.machine.sidebar[kind] += 1;
                        self.show = None;
                    }
                }
            }
        }
    }

    pub fn solve_now(&mut self, assets: &Assets) {
        for p in self.machine.parts.iter_mut() {
            p.kind = DONE;
        }
        self.placed = [None; SLOTS];
        self.held = NONE;
        self.checking = None;
        self.show = None;
        self.solved = true;
        self.ui.show_solved(assets);
    }

    pub fn press_enter(&mut self, assets: &mut Assets) {
        if self.solved && self.glow == 0.0 {
            self.ui.overlay = None;
            self.outcome = Some(Outcome::Solved { go_through: true });
        } else {
            self.press(assets, vec2(-1.0, -1.0));
        }
    }

    pub fn reset(&mut self) {
        if !self.solved && self.checking.is_none() {
            self.machine = self.start.clone();
            self.placed = [None; SLOTS];
            self.held = NONE;
        }
    }

    pub fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        if let Some(m) = scr.mouse() {
            self.mouse = m;
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            let p = self.mouse;
            self.press(assets, p);
        }
        if is_key_pressed(KeyCode::Escape) && self.held == NONE && self.checking.is_none() {
            self.ui.leave();
            self.outcome = Some(Outcome::Left);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
            self.press_enter(assets);
        }
        self.tick(assets, dt);
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        self.ui.draw_pic(assets, scr, BACKGROUND, vec2(0.0, BACKGROUND_Y));
        let machine = MACHINES + self.number as u16;
        let at = vec2(self.machine.at.0 as f32, self.machine.at.1 as f32);
        // 3938:0750: the finished machine glows (frame 1), then shows plain again
        self.ui.draw_frame(assets, scr, machine, if self.glow > 0.0 { 1 } else { 0 }, at);
        if !self.solved {
            for (t, p) in self.start.parts.iter().enumerate() {
                if p.kind != DONE && self.machine.parts[t].kind == DONE {
                    self.ui.draw_frame(assets, scr, machine, t as i16 + 2, vec2(p.x as f32, p.y as f32));
                }
            }
        }
        if self.pressed > 0.0 {
            self.ui.draw_pic(assets, scr, CHECK_PRESSED, vec2(CHECK.x, CHECK.y));
        }
        if self.hint_pressed > 0.0 {
            self.ui.draw_pic(assets, scr, HINT_PRESSED, vec2(HINT.x, HINT.y));
        }
        // 3938:0d63: the sidebar
        for k in 0..KINDS {
            let n = self.machine.sidebar[k];
            if n > 0 {
                self.ui.draw_frame(assets, scr, ANIMATIONS + k as u16, 0, self.kinds[k].pic);
                self.ui.draw_frame(assets, scr, DIGITS, n % 10, self.kinds[k].digits);
            }
        }
        // 3938:040f: the pieces on the board
        for pc in self.placed.iter().flatten() {
            self.ui.draw_frame(assets, scr, PIECES, pc.kind as i16, vec2(pc.x as f32, pc.y as f32));
        }
        match self.show {
            Some(Show::Play { kind, at, frame, .. }) => {
                self.ui.draw_frame(assets, scr, ANIMATIONS + kind as u16, frame, at);
            }
            Some(Show::Fly { kind, from, step }) => {
                // 3938:0671: a fifth of the way to the sidebar picture per step
                let to = self.kinds[kind].pic;
                let d = ((from - to) / 5.0).trunc();
                self.ui.draw_frame(assets, scr, PIECES, kind as i16, from - d * step as f32);
            }
            None => {}
        }
        if self.held != NONE {
            let at = (self.mouse - self.kinds[self.held].hot).floor();
            self.ui.draw_frame(assets, scr, PIECES, self.held as i16, at);
        }
        self.ui.draw_texts(assets, scr, BOARD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every puzzle reads, has a part for every machine in its sidebar, and each part has
    /// a region to put a piece on.
    #[test]
    fn puzzles_read_and_match_their_sidebars() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let Ok(res) = tlc::ResourceSet::open_dir(&dir, "gizmo") else { return };
        for n in 0..COUNT {
            let data = res.get(tlc::ResourceId(PUZZLES + n as u16)).unwrap().data;
            assert_eq!(data.len(), 1392);
            let m = Machine::parse(&data).unwrap();
            let mut need = [0i16; KINDS];
            for p in m.parts.iter().filter(|p| p.kind != DONE) {
                need[p.kind as usize] += 1;
                assert!(!p.zones.is_empty(), "puzzle {n}: a part has no region");
            }
            assert_eq!(need, m.sidebar, "puzzle {n}: sidebar and parts differ");
            assert!(!m.finished());
        }
    }

    #[test]
    fn pieces_match_by_kind_and_region() {
        let m = Machine {
            sidebar: [0, 0, 1, 0, 0, 0, 0, 0],
            at: (0, 0),
            parts: vec![Part { x: 0, y: 0, zones: vec![Zone { x: 177, y: 117, w: 11, h: 22 }], kind: 2 }],
        };
        assert_eq!(m.part_at(2, 180, 120), Some(0));
        assert_eq!(m.part_at(1, 180, 120), None);
        assert_eq!(m.part_at(2, 188, 120), None);
    }
}
