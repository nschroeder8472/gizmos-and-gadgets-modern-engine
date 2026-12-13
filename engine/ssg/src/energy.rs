//! The "forms of energy" matching puzzle (DOS module 33cd).
//!
//! Up to four energy forms on the left, up to four animated example pictures on the
//! right; the player draws lines from forms to their examples with the pencil, removes
//! them with the eraser and clicks the check button. The puzzles come from the player's
//! own `ssg.exe` ([`crate::exe::Exe::energy_puzzles`]), the layout from its data segment.
//!
//! Resources: background 0x1093 with palette 0x1094; pencil 0x1097 and the digits of
//! 0x204f show how many lines are left to draw; example pictures are the frames of
//! group `set + 1`; form explanations (the hint) are the `T` sub-records of 0x1130; S
//! 0x1131 and 0x1132 are the instructions.
//!
//! Follows the Win32 rules (reverssg `energy_puzzle_*`): a line joins a form and a picture
//! that are not joined yet and uses up one of the puzzle's match count; the eraser gives
//! it back. Not reproduced yet: the per-picture check animations and sounds, the custom
//! cursors. A wrong answer is shown by flashing the wrong lines and removing them.

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::assets::{Assets, PicRef};
use crate::exe::{EnergyLayout, EnergyPuzzle};
use crate::puzzles::Outcome;
use crate::screen::Screen;
use crate::sound::{Cues, PuzzleSounds};
use crate::text::Text;

const BACKGROUND: u16 = 0x1093;
const PALETTE: u16 = 0x1094;
const PENCIL: u16 = 0x1097;
/// Sounds (`33cd:0000`): 22 the pencil or eraser picked up (`0db4`, `0c71`), 23 a form or
/// picture clicked, 24 a line drawn (`099c`, `0ae7`), 11 a line erased (`0ca3`), 43 CHECK,
/// 3 wrong lines going away (`0ee7`; 2 when drawn the other way).
const SOUNDS: u16 = 0x11d2;
const CUES: Cues = Cues { hint: 38, exit: 48, fanfare: 39, score: 49 };
const DIGITS: u16 = 0x204f;
const EXPLANATIONS: u16 = 0x1130;
const INSTRUCTIONS: u16 = 0x1132;
const SOLVED_TEXT: u16 = 0x2000;
/// `1399:0335(..., 10, 0)`: the background is drawn 10 rows down.
const BACKGROUND_Y: f32 = 10.0;
/// Pictures step every 30 ticks of the 145.65 Hz timer (`152c:0009(7, 0x1e)`).
const ANIM_SECONDS: f64 = 30.0 / 145.65;
/// Pencil and digit positions in the pencil box (`33cd:1135`).
const PENCIL_AT: (f32, f32) = (14.0, 63.0);
const DIGIT_AT: (f32, f32) = (37.0, 70.0);
/// Fill colour that hides the dot of an empty slot (`DAT_01f4 = 0x9d`).
const EMPTY_FILL: u8 = 0x9d;
const DOT: f32 = 7.0;
const FLASH_SECONDS: f64 = 1.2;

const BOARD: usize = 0;
const ERASER: usize = 1;
const PENCIL_REGION: usize = 2;
const HINT: usize = 3;
const CHECK: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pencil,
    Eraser,
}

pub struct EnergyScreen {
    pub number: usize,
    puzzle: EnergyPuzzle,
    layout: EnergyLayout,
    palette: Palette,
    text: Text,
    /// Lines drawn: (left slot, right slot).
    pub lines: Vec<(usize, usize)>,
    tool: Tool,
    /// First end of a line being drawn: (is left side, slot).
    start: Option<(bool, usize)>,
    mouse: Vec2,
    frames: [usize; 4],
    clock: f64,
    /// Text shown over the board until the next click.
    overlay: Option<Vec<Vec<u8>>>,
    status: Vec<Vec<u8>>,
    flash: Option<(Vec<(usize, usize)>, f64)>,
    sound: PuzzleSounds,
    solved: bool,
    pub outcome: Option<Outcome>,
}

fn record_text(assets: &Assets, id: u16) -> Vec<u8> {
    assets.res.get(ResourceId(id)).map(|r| r.data.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default()
}

fn inside(p: Vec2, r: (i16, i16, i16, i16)) -> bool {
    p.x >= r.0 as f32 && p.y >= r.1 as f32 && p.x < (r.0 + r.2) as f32 && p.y < (r.1 + r.3) as f32
}

fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

impl EnergyScreen {
    pub fn new(assets: &mut Assets, number: usize) -> Option<Self> {
        let puzzles = assets.exe.energy_puzzles()?;
        let puzzle = puzzles.get(number % puzzles.len())?.clone();
        let layout = assets.exe.energy_layout()?;
        let palette = assets.palette(&[PALETTE]);
        let text = Text::load(assets);
        let mut s = EnergyScreen {
            number: number % puzzles.len(),
            puzzle,
            layout,
            palette,
            text,
            lines: Vec::new(),
            tool: Tool::Pencil,
            start: None,
            mouse: Vec2::ZERO,
            frames: [0; 4],
            clock: 0.0,
            overlay: None,
            status: Vec::new(),
            flash: None,
            sound: PuzzleSounds::new(assets, SOUNDS, CUES),
            solved: false,
            outcome: None,
        };
        let raw = record_text(assets, INSTRUCTIONS);
        let msg = String::from_utf8_lossy(&raw).replace("%d", &s.puzzle.matches.to_string());
        s.status = s.wrap(msg.as_bytes(), 300);
        Some(s)
    }

    fn wrap(&self, text: &[u8], width: i16) -> Vec<Vec<u8>> {
        match self.text.fonts.first() {
            Some(f) => text.split(|&c| c == b'\n' || c == b'\r').flat_map(|p| f.wrap(p, width)).collect(),
            None => vec![text.to_vec()],
        }
    }

    pub fn left_to_draw(&self) -> i32 {
        self.puzzle.matches as i32 - self.lines.len() as i32
    }

    fn dot(&self, left: bool, slot: usize) -> Vec2 {
        let x = if left { self.layout.dot_left_x } else { self.layout.dot_right_x };
        vec2(x as f32, self.layout.dot_y[slot] as f32)
    }

    /// The layout's dot coordinates are the centres of the dots in the background
    /// (measured against the drawn picture; the original's 7x7 click regions start there).
    fn dot_center(&self, left: bool, slot: usize) -> Vec2 {
        self.dot(left, slot) + vec2(0.5, 0.5)
    }

    fn slot_used(&self, left: bool, slot: usize) -> bool {
        if left { self.puzzle.left[slot].is_some() } else { self.puzzle.right[slot].is_some() }
    }

    fn dot_at(&self, p: Vec2) -> Option<(bool, usize)> {
        for left in [true, false] {
            for slot in 0..4 {
                let d = self.dot_center(left, slot);
                if self.slot_used(left, slot) && (p - d).abs().max_element() <= DOT {
                    return Some((left, slot));
                }
            }
        }
        None
    }

    fn correct(&self, (l, r): (usize, usize)) -> bool {
        match (self.puzzle.left[l], self.puzzle.right[r]) {
            (Some(f), Some((_, mask))) => mask & (1 << f) != 0,
            _ => false,
        }
    }

    /// Handles a click at a logical position (also used by scripted captures).
    pub fn click(&mut self, assets: &Assets, p: Vec2) {
        if self.overlay.take().is_some() {
            if self.solved {
                self.outcome = Some(Outcome::Solved { go_through: false });
            }
            return;
        }
        if self.flash.is_some() {
            return;
        }
        let r = self.layout.regions;
        if inside(p, r[PENCIL_REGION]) {
            self.tool = Tool::Pencil;
            self.start = None;
            self.sound.play(22, 3);
        } else if inside(p, r[ERASER]) {
            self.tool = Tool::Eraser;
            self.start = None;
            self.sound.play(22, 3);
        } else if inside(p, r[HINT]) {
            self.start = None;
            self.overlay = Some(self.hint_text(assets));
            self.sound.hint();
        } else if inside(p, r[CHECK]) {
            self.start = None;
            self.sound.play(43, 5);
            self.check(assets);
        } else if inside(p, r[BOARD]) {
            if self.dot_at(p).is_some() {
                self.sound.play(23, 3);
            }
            match self.tool {
                Tool::Pencil => self.pencil(p),
                Tool::Eraser => self.erase(p),
            }
        }
    }

    fn pencil(&mut self, p: Vec2) {
        let Some((left, slot)) = self.dot_at(p) else {
            self.start = None;
            return;
        };
        match self.start {
            None if self.left_to_draw() > 0 => self.start = Some((left, slot)),
            Some((l0, s0)) if l0 != left => {
                let line = if l0 { (s0, slot) } else { (slot, s0) };
                if !self.lines.contains(&line) {
                    self.lines.push(line);
                    self.sound.play(24, 3);
                }
                self.start = None;
            }
            _ => self.start = None,
        }
    }

    fn erase(&mut self, p: Vec2) {
        let hit = self.lines.iter().position(|&(l, r)| segment_distance(p, self.dot_center(true, l), self.dot_center(false, r)) <= 3.0);
        if let Some(i) = hit {
            self.lines.remove(i);
            self.sound.play(11, 3);
        }
    }

    /// Instructions and the explanation of every form on the board (`33cd:0735`).
    fn hint_text(&self, assets: &Assets) -> Vec<Vec<u8>> {
        let subs = assets.res.get(ResourceId(EXPLANATIONS)).and_then(|r| r.group()).unwrap_or_default();
        let texts: Vec<Vec<u8>> = subs.iter().filter(|r| r.kind == b'T').map(|r| r.data.iter().copied().take_while(|&c| c != 0).collect()).collect();
        let mut out = Vec::new();
        for f in self.puzzle.left.iter().flatten() {
            if let Some(t) = texts.get(*f as usize) {
                out.extend(self.wrap(t, 236));
                out.push(Vec::new());
            }
        }
        out
    }

    fn check(&mut self, assets: &Assets) {
        let wrong: Vec<_> = self.lines.iter().copied().filter(|&l| !self.correct(l)).collect();
        if wrong.is_empty() && self.lines.len() == self.puzzle.matches as usize {
            self.solved = true;
            self.overlay = Some(self.wrap(&record_text(assets, SOLVED_TEXT), 236));
            self.sound.solved();
        } else if !wrong.is_empty() {
            self.flash = Some((wrong, FLASH_SECONDS));
            self.sound.play(3, 3);
        } else {
            self.overlay = Some(self.wrap(b"Some matches are still missing.", 236));
        }
    }

    pub fn update(&mut self, assets: &Assets, scr: &Screen, dt: f64) {
        if let Some(m) = scr.mouse() {
            self.mouse = m;
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            let p = self.mouse;
            self.click(assets, p);
        }
        if is_key_pressed(KeyCode::Escape) {
            self.sound.leave();
            self.outcome = Some(Outcome::Left);
        }
        if (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space)) && self.overlay.is_some() {
            self.press_enter(assets);
        }
        self.tick(dt);
    }

    /// Draws every correct line and checks (scripted captures only).
    pub fn solve_now(&mut self, assets: &Assets) {
        self.overlay = None;
        self.lines = (0..4).flat_map(|l| (0..4).map(move |r| (l, r))).filter(|&l| self.correct(l)).collect();
        self.check(assets);
    }

    /// Enter: closes a message; on the solved message it goes through the door.
    pub fn press_enter(&mut self, assets: &Assets) {
        if self.solved && self.overlay.is_some() {
            self.overlay = None;
            self.outcome = Some(Outcome::Solved { go_through: true });
        } else {
            self.click(assets, Vec2::ZERO);
        }
    }

    pub fn tick(&mut self, dt: f64) {
        self.sound.tick(dt);
        self.clock += dt;
        while self.clock >= ANIM_SECONDS {
            self.clock -= ANIM_SECONDS;
            for f in self.frames.iter_mut() {
                *f += 1;
            }
        }
        if let Some((wrong, t)) = self.flash.as_mut() {
            *t -= dt;
            if *t <= 0.0 {
                let wrong = std::mem::take(wrong);
                self.lines.retain(|l| !wrong.contains(l));
                self.flash = None;
                self.sound.sounds.stop_all();
            }
        }
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        let pal = self.palette.clone();
        let color = |i: u8| {
            let c = pal.colors[i as usize];
            Color::from_rgba(c[0], c[1], c[2], 255)
        };
        let hd = assets.use_hd;
        if let Some(s) = assets.sprite(PicRef::top(BACKGROUND), &pal) {
            scr.draw(&s, vec2(0.0, BACKGROUND_Y));
        }
        let fill = |x: f32, y: f32, w: f32, h: f32, c: Color| {
            let p = scr.to_window(vec2(x, y));
            draw_rectangle(p.x, p.y, w * scr.scale, h * scr.scale, c);
        };
        // pencil box: the pencil and the number of lines still to draw
        let left = self.left_to_draw();
        if left > 0 {
            if let Some(s) = assets.sprite(PicRef::top(PENCIL), &pal) {
                scr.draw(&s, vec2(PENCIL_AT.0, PENCIL_AT.1));
            }
            let frames = assets.frame_indices(ResourceId(DIGITS));
            if let Some(&sub) = frames.get(left.min(9) as usize) {
                if let Some(s) = assets.sprite(PicRef::sub(DIGITS, sub as u16), &pal) {
                    scr.draw(&s, vec2(DIGIT_AT.0, DIGIT_AT.1));
                }
            }
        }
        // the selected tool (not in the original, which changes the cursor instead)
        let r = self.layout.regions[if self.tool == Tool::Pencil { PENCIL_REGION } else { ERASER }];
        let p = scr.to_window(vec2(r.0 as f32, r.1 as f32));
        draw_rectangle_lines(p.x, p.y, r.2 as f32 * scr.scale, r.3 as f32 * scr.scale, scr.scale, color(15));
        // forms, pictures and empty slots
        for slot in 0..4 {
            let dy = self.layout.dot_y[slot] as f32;
            match self.puzzle.left[slot] {
                Some(f) => {
                    let name = self.layout.names.get(f as usize).cloned().unwrap_or_default();
                    let w = self.text.width(0, name.as_bytes(), None);
                    let x = self.layout.label_right as f32 - 4.0 - w;
                    self.text.draw_line(scr, hd, 0, x, dy - 4.0, name.as_bytes(), color(0), None);
                }
                None => fill(self.layout.label_right as f32 - 4.0, dy - 4.0, 15.0, 15.0, color(EMPTY_FILL)),
            }
            match self.puzzle.right[slot] {
                Some((set, _)) => {
                    let group = ResourceId(set + 1);
                    let frames = assets.frame_indices(group);
                    if !frames.is_empty() {
                        let sub = frames[self.frames[slot] % frames.len()];
                        if let Some(s) = assets.sprite(PicRef { id: group, sub: Some(sub as u16) }, &pal) {
                            scr.draw(&s, vec2(self.layout.picture_x as f32, self.layout.picture_y[slot] as f32));
                        }
                    }
                }
                None => fill(self.layout.dot_right_x as f32 - 4.0, dy - 4.0, 15.0, 15.0, color(EMPTY_FILL)),
            }
        }
        // lines
        let flashing = self.flash.as_ref().map(|(w, t)| (w.clone(), (*t * 6.0) as i32 % 2 == 0));
        for &(l, r) in &self.lines {
            let (a, b) = (scr.to_window(self.dot_center(true, l)), scr.to_window(self.dot_center(false, r)));
            let c = match &flashing {
                Some((w, on)) if w.contains(&(l, r)) => if *on { color(12) } else { color(15) },
                _ => color(0),
            };
            draw_line(a.x, a.y, b.x, b.y, scr.scale * 1.5, c);
        }
        if let Some((left, slot)) = self.start {
            let (a, b) = (scr.to_window(self.dot_center(left, slot)), scr.to_window(self.mouse));
            draw_line(a.x, a.y, b.x, b.y, scr.scale, color(0));
        }
        // instructions under the board
        let lh = self.text.fonts.first().map(|f| f.line_height() as f32).unwrap_or(9.0);
        for (i, line) in self.status.iter().enumerate() {
            self.text.draw_line(scr, hd, 0, 10.0, 172.0 + i as f32 * lh, line, color(15), None);
        }
        // hint or result text over the board
        if let Some(lines) = &self.overlay {
            let b = self.layout.regions[BOARD];
            let h = (lines.len() as f32 * lh + 8.0).min(b.3 as f32);
            fill(b.0 as f32 + 4.0, b.1 as f32 + 4.0, b.2 as f32 - 8.0, h, color(15));
            for (i, line) in lines.iter().enumerate() {
                let y = b.1 as f32 + 8.0 + i as f32 * lh;
                if y + lh > (b.1 + b.3) as f32 {
                    break;
                }
                self.text.draw_line(scr, hd, 0, b.0 as f32 + 10.0, y, line, color(0), None);
            }
        }
    }
}
