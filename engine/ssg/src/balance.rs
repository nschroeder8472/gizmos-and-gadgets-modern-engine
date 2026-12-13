//! The balance puzzle (DOS module 32fe, entry `32fe:0aa0`).
//!
//! A scale with five hooks on each arm. The right arm already carries weights; the player
//! hangs weights from the sidebar on the left arm, up to three per hook. Each hook counts
//! its distance from the centre (1 to 5). Whenever a weight is hung or taken off, the
//! scale reacts; the puzzle is solved when it comes to rest level.
//!
//! Data: D 0x211b holds a u16 count and 42-byte puzzles: six words with how many weights
//! of each kind the sidebar has, then three slots for each right-arm hook (-1 = empty).
//! The executable's data segment holds the weight kinds (DS:0x25cc, 18 bytes each: value,
//! sidebar picture x, y, count digits x, y, click region x, y, w, h), the hook positions
//! for each of the eleven tilts (DS:0x2638, 10 (x, y) pairs per tilt) and the x offset of
//! each hanging weight (DS:0x27f0).
//!
//! Rules (`32fe:04f0`): left = sum of value x (5 - hook), right = sum of value x
//! (hook - 4). When the scale is level and the sides differ, the heavier side goes down.
//! When a side is down and is no longer heavier, the scale swings to the other side, or
//! comes level when the sides are equal: that solves the puzzle. A swing is slower the
//! closer the sides are (`32fe:05eb`).

use macroquad::prelude::*;

use crate::assets::Assets;
use crate::puzzle_ui::{record_text, PuzzleUi};
use crate::puzzles::Outcome;
use crate::screen::Screen;
use crate::sound::Cues;

const PUZZLES: u16 = 0x211b;
const BACKGROUND: u16 = 0x2119;
const PALETTE: u16 = 0x211a;
/// One link of a hanging stack, and the empty hook below a stack with room.
const LINK: u16 = 0x211c;
const HOOK_END: u16 = 0x211d;
/// Scale pictures for tilt -5 (right arm down) to 5 (left arm down), at (53, 14).
const SCALE: u16 = 0x2123;
const SCALE_AT: Vec2 = vec2(53.0, 14.0);
/// Weights by kind: in the sidebar and held, hanging on the left, hanging on the right.
const WEIGHTS: u16 = 0x2129;
const LEFT_WEIGHTS: u16 = 0x212a;
const RIGHT_WEIGHTS: u16 = 0x212b;
const DIGITS: u16 = 0x212c;
const HINTS: u16 = 0x212d;
const INSTRUCTIONS: u16 = 0x214d;
const BACKGROUND_Y: f32 = 10.0;
/// Screen regions (DS:0x27fc, 0x2812, 0x2828): sidebar, scale and HINT button.
const SIDEBAR: Rect = Rect { x: 8.0, y: 67.0, w: 38.0, h: 93.0 };
const BOARD: Rect = Rect { x: 53.0, y: 14.0, w: 265.0, h: 146.0 };
const HINT: Rect = Rect { x: 6.0, y: 13.0, w: 35.0, h: 15.0 };
const KINDS: usize = 6;
const HOOKS: usize = 10;
const STACK: usize = 3;
/// Rows between weights in a stack.
const STACK_STEP: f32 = 15.0;
/// Timer ticks (145.65 Hz) per step when the scale comes level.
const LEVEL_TICKS: f64 = 50.0;
const TICK: f64 = 1.0 / 145.65;
/// Sounds (`32fe:0aa0`): 0 a weight picked up (`06de`), 1 hung on a hook (`0775`), 8 and 9
/// the scale creaking one step down on the left or right, a semitone further each step
/// (`0566`, `05eb`), 10 the scale coming to rest after a swing.
const SOUNDS: u16 = 0x11c6;
const CUES: Cues = Cues { hint: 11, exit: 12, fanfare: 2, score: 13 };

#[derive(Clone, Copy, Debug, Default)]
pub struct Kind {
    pub value: i32,
    pub pic: Vec2,
    pub digits: Vec2,
    pub region: Rect,
}

/// Tables from the executable's data segment.
#[derive(Clone)]
pub struct Layout {
    pub kinds: [Kind; KINDS],
    /// Hook (x, y) for tilt -5..5.
    pub hooks: Vec<[Vec2; HOOKS]>,
    pub weight_dx: [f32; KINDS],
}

impl Layout {
    pub fn read(ds: impl Fn(u16) -> Option<i16>) -> Option<Layout> {
        let mut kinds = [Kind::default(); KINDS];
        for (i, k) in kinds.iter_mut().enumerate() {
            let w = |j: u16| ds(0x25cc + 18 * i as u16 + 2 * j).map(|v| v as f32);
            *k = Kind {
                value: ds(0x25cc + 18 * i as u16)? as i32,
                pic: vec2(w(1)?, w(2)?),
                digits: vec2(w(3)?, w(4)?),
                region: Rect::new(w(5)?, w(6)?, w(7)?, w(8)?),
            };
        }
        let mut hooks = Vec::new();
        for t in 0..11u16 {
            let mut row = [Vec2::ZERO; HOOKS];
            for (i, p) in row.iter_mut().enumerate() {
                let o = 0x2638 + t * 0x28 + 4 * i as u16;
                *p = vec2(ds(o)? as f32, ds(o + 2)? as f32);
            }
            hooks.push(row);
        }
        let mut weight_dx = [0.0; KINDS];
        for (i, d) in weight_dx.iter_mut().enumerate() {
            *d = ds(0x27f0 + 2 * i as u16)? as f32;
        }
        Some(Layout { kinds, hooks, weight_dx })
    }

    pub fn from_exe(assets: &Assets) -> Option<Layout> {
        Layout::read(|o| assets.exe.ds_word(o).map(|v| v as i16))
    }
}

/// What the scale does after a change (`32fe:04f0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reaction {
    Stay,
    /// Swing to this tilt; `ticks` per step.
    Swing { to: i16, ticks: i32 },
    /// Come level: solved.
    Level,
}

/// The puzzle state and rules, without drawing.
#[derive(Clone, Debug)]
pub struct Scale {
    pub sidebar: [i16; KINDS],
    /// Weight kinds per hook, bottom of the list = hung last; hooks 0-4 are the left arm
    /// (hook 0 farthest out), 5-9 the right arm (hook 9 farthest out).
    pub hooks: [Vec<usize>; HOOKS],
    /// -5 right arm down .. 5 left arm down.
    pub tilt: i16,
}

impl Scale {
    pub fn parse(data: &[u8], n: usize) -> Option<Scale> {
        let base = 2 + 42 * n;
        let w = |i: usize| data.get(base + 2 * i..base + 2 * i + 2).map(|b| i16::from_le_bytes([b[0], b[1]]));
        let mut sidebar = [0; KINDS];
        for (i, s) in sidebar.iter_mut().enumerate() {
            *s = w(i)?;
        }
        let mut hooks: [Vec<usize>; HOOKS] = Default::default();
        for h in 5..HOOKS {
            for k in 0..STACK {
                let v = w(KINDS + (h - 5) * STACK + k)?;
                if v < 0 {
                    break;
                }
                hooks[h].push(v as usize);
            }
        }
        Some(Scale { sidebar, hooks, tilt: -5 })
    }

    pub fn count(data: &[u8]) -> usize {
        data.get(..2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).unwrap_or(0)
    }

    pub fn sides(&self, kinds: &[Kind; KINDS]) -> (i32, i32) {
        let side = |hooks: std::ops::Range<usize>, arm: fn(usize) -> i32| {
            hooks.map(|h| self.hooks[h].iter().map(|&k| kinds[k].value * arm(h)).sum::<i32>()).sum::<i32>()
        };
        (side(0..5, |h| 5 - h as i32), side(5..10, |h| h as i32 - 4))
    }

    pub fn react(&self, kinds: &[Kind; KINDS]) -> Reaction {
        let (l, r) = self.sides(kinds);
        let ratio = || if l < r { l * 100 / r } else { r * 100 / l } + 1;
        if self.tilt == 0 {
            if l == r {
                return Reaction::Stay;
            }
            return Reaction::Swing { to: if l > r { 5 } else { -5 }, ticks: ratio() / 2 };
        }
        let right_down = self.tilt < 0;
        if (right_down && r <= l) || (!right_down && l <= r) {
            if l == r {
                return Reaction::Level;
            }
            return Reaction::Swing { to: -self.tilt, ticks: ratio() / 2 };
        }
        Reaction::Stay
    }

    /// `32fe:0775`: hangs a weight on a left hook with room.
    pub fn hang(&mut self, hook: usize, kind: usize) -> bool {
        if hook >= 5 || self.hooks[hook].len() >= STACK {
            return false;
        }
        self.hooks[hook].push(kind);
        true
    }

    /// `32fe:07c9`: takes the lowest weight off a left hook.
    pub fn take(&mut self, hook: usize) -> Option<usize> {
        if hook >= 5 {
            return None;
        }
        self.hooks[hook].pop()
    }
}

pub struct BalanceScreen {
    pub number: usize,
    scale: Scale,
    start: Scale,
    layout: Layout,
    ui: PuzzleUi,
    held: Option<usize>,
    mouse: Vec2,
    /// Tilt the scale is moving to and the time per step.
    moving: Option<(i16, f64)>,
    clock: f64,
    /// Steps of the current swing, for the creak's pitch.
    steps: u8,
    leveling: bool,
    solved: bool,
    hint: Vec<u8>,
    pub outcome: Option<Outcome>,
}

impl BalanceScreen {
    pub fn count(assets: &Assets) -> usize {
        assets.res.get(tlc::ResourceId(PUZZLES)).map(|r| Scale::count(&r.data)).unwrap_or(0)
    }

    pub fn new(assets: &mut Assets, number: usize) -> Option<Self> {
        let number = number % Self::count(assets).max(1);
        let rec = assets.res.get(tlc::ResourceId(PUZZLES)).ok()?;
        let scale = Scale::parse(&rec.data, number)?;
        let layout = Layout::from_exe(assets)?;
        let palette = assets.palette(&[PALETTE]);
        let instructions = record_text(assets, INSTRUCTIONS);
        let ui = PuzzleUi::new(assets, palette, &instructions, vec2(HINT.x, HINT.y)).with_sounds(assets, SOUNDS, CUES);
        Some(BalanceScreen {
            number,
            start: scale.clone(),
            scale,
            layout,
            ui,
            held: None,
            mouse: Vec2::ZERO,
            moving: None,
            clock: 0.0,
            steps: 0,
            leveling: false,
            solved: false,
            hint: record_text(assets, HINTS + number as u16),
            outcome: None,
        })
    }

    /// Hook regions of the left arm at the current tilt: 20 x 67 around the hook.
    fn hook_at(&self, p: Vec2) -> Option<usize> {
        let row = &self.layout.hooks[(self.scale.tilt + 5) as usize];
        (0..5).find(|&h| Rect::new(row[h].x - 10.0, row[h].y - 10.0, 20.0, 67.0).contains(p))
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
        // 32fe:0864, 0898: sidebar weights
        let kind = (0..KINDS).find(|&k| self.layout.kinds[k].region.contains(p));
        if kind.is_some() || SIDEBAR.contains(p) {
            match (self.held.take(), kind) {
                (Some(k), _) => self.scale.sidebar[k] += 1,
                (None, Some(k)) if self.scale.sidebar[k] > 0 => {
                    self.scale.sidebar[k] -= 1;
                    self.held = Some(k);
                    self.ui.play(0, 3);
                }
                _ => {}
            }
            return;
        }
        if let Some(h) = self.hook_at(p) {
            match self.held {
                Some(k) => {
                    if self.scale.hang(h, k) {
                        self.held = None;
                        self.ui.play(1, 3);
                    }
                }
                None => {
                    self.held = self.scale.take(h);
                    if self.held.is_some() {
                        self.ui.play(0, 3);
                    }
                }
            }
            self.react(assets);
        }
    }

    fn react(&mut self, _assets: &Assets) {
        match self.scale.react(&self.layout.kinds) {
            Reaction::Stay => {}
            Reaction::Swing { to, ticks } => {
                self.moving = Some((to, ticks.max(1) as f64 * TICK));
                self.clock = 0.0;
                self.steps = 0;
            }
            Reaction::Level => {
                self.moving = Some((0, LEVEL_TICKS * TICK));
                self.leveling = true;
                self.clock = 0.0;
                self.steps = 0;
            }
        }
    }

    pub fn solve_now(&mut self, assets: &Assets) {
        self.scale.tilt = 0;
        self.moving = None;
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

    pub fn reset(&mut self) {
        if !self.solved && self.moving.is_none() {
            self.scale = self.start.clone();
            self.held = None;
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
        let Some((to, step)) = self.moving else { return };
        self.clock += dt;
        while self.clock >= step && self.scale.tilt != to {
            self.clock -= step;
            let dir = (to - self.scale.tilt).signum();
            self.scale.tilt += dir;
            // the creak, a semitone higher (8) or lower (9) each step
            let k = self.steps;
            self.steps = self.steps.wrapping_add(1);
            if dir > 0 {
                self.ui.transpose(8, k);
                self.ui.play(8, 3);
            } else {
                self.ui.transpose(9, k.wrapping_neg());
                self.ui.play(9, 3);
            }
        }
        if self.scale.tilt == to {
            self.moving = None;
            if !self.leveling {
                self.ui.play(10, 4);
            }
            if std::mem::take(&mut self.leveling) && !self.solved {
                self.solved = true;
                self.ui.show_solved(assets);
            }
        }
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        self.ui.draw_pic(assets, scr, BACKGROUND, vec2(0.0, BACKGROUND_Y));
        // 32fe:0235: the sidebar
        for (k, kind) in self.layout.kinds.iter().enumerate() {
            let n = self.scale.sidebar[k];
            if n > 0 {
                self.ui.draw_frame(assets, scr, WEIGHTS, k as i16, kind.pic);
                self.ui.draw_frame(assets, scr, DIGITS, n, kind.digits);
            }
        }
        // 32fe:0375: the scale and the stacks on its hooks
        self.ui.draw_pic(assets, scr, (SCALE as i16 + self.scale.tilt) as u16, SCALE_AT);
        let row = self.layout.hooks[(self.scale.tilt + 5) as usize];
        for (h, stack) in self.scale.hooks.iter().enumerate() {
            let mut at = row[h];
            let group = if h < 5 { LEFT_WEIGHTS } else { RIGHT_WEIGHTS };
            for &k in stack {
                self.ui.draw_pic(assets, scr, LINK, at);
                self.ui.draw_frame(assets, scr, group, k as i16, vec2(at.x + self.layout.weight_dx[k], at.y + 2.0));
                at.y += STACK_STEP;
            }
            if h < 5 && !stack.is_empty() && stack.len() < STACK {
                self.ui.draw_pic(assets, scr, HOOK_END, vec2(at.x - 1.0, at.y));
            }
        }
        // the held weight hangs from the pointer (`32fe:06de`: hot spot at its top middle)
        if let Some(k) = self.held {
            let w = self.ui.frame_size(assets, WEIGHTS, k as i16).map(|s| s.x).unwrap_or(0.0);
            self.ui.draw_frame(assets, scr, WEIGHTS, k as i16, vec2((self.mouse.x - (w / 2.0).floor()).floor(), self.mouse.y));
        }
        self.ui.draw_texts(assets, scr, BOARD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds() -> [Kind; KINDS] {
        let mut k = [Kind::default(); KINDS];
        for (i, v) in [1, 2, 3, 4, 5, 10].iter().enumerate() {
            k[i].value = *v;
        }
        k
    }

    #[test]
    fn first_puzzle_balances() {
        // like puzzle 1: a 3 on the right arm's third hook and a 3 in the sidebar
        let mut s = Scale { sidebar: [0, 0, 1, 0, 0, 0], hooks: Default::default(), tilt: -5 };
        s.hooks[7].push(2); // value 3 at distance 3
        let k = kinds();
        assert_eq!(s.react(&k), Reaction::Stay);
        // a 3 at distance 2 is lighter: the right arm stays down
        s.hang(3, 2);
        assert_eq!(s.react(&k), Reaction::Stay);
        s.take(3);
        // a 3 at distance 3 balances
        s.hang(2, 2);
        assert_eq!(s.react(&k), Reaction::Level);
    }

    #[test]
    fn heavier_left_swings_and_comes_back_level() {
        let mut s = Scale { sidebar: [0; KINDS], hooks: Default::default(), tilt: -5 };
        s.hooks[5].push(0); // 1 at distance 1
        let k = kinds();
        s.hang(0, 5); // 10 at distance 5
        assert!(matches!(s.react(&k), Reaction::Swing { to: 5, .. }));
        s.tilt = 5;
        s.take(0);
        s.hang(4, 0); // 1 at distance 1
        assert_eq!(s.react(&k), Reaction::Level);
    }

    #[test]
    fn full_hook_refuses() {
        let mut s = Scale { sidebar: [0; KINDS], hooks: Default::default(), tilt: -5 };
        assert!(s.hang(1, 0) && s.hang(1, 0) && s.hang(1, 0));
        assert!(!s.hang(1, 0));
        assert!(!s.hang(6, 0));
    }

    /// Every puzzle of the game can be balanced with its sidebar weights.
    #[test]
    fn every_puzzle_can_balance() {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let Ok(res) = tlc::ResourceSet::open_dir(&game, "gizmo") else { return };
        let data = res.get(tlc::ResourceId(PUZZLES)).unwrap().data;
        let k = kinds();
        let n = Scale::count(&data);
        assert_eq!(n, 32);
        for p in 0..n {
            let s = Scale::parse(&data, p).unwrap();
            let (_, right) = s.sides(&k);
            // weights to place: every split of the sidebar over the five left hooks
            let weights: Vec<usize> = (0..KINDS).flat_map(|i| std::iter::repeat(i).take(s.sidebar[i].max(0) as usize)).collect();
            fn place(s: &mut Scale, w: &[usize], k: &[Kind; KINDS], right: i32) -> bool {
                if s.sides(k).0 == right && s.hooks[..5].iter().any(|h| !h.is_empty()) {
                    return true;
                }
                let Some((&first, rest)) = w.split_first() else { return false };
                if place(s, rest, k, right) {
                    return true;
                }
                for h in 0..5 {
                    if s.hang(h, first) {
                        if place(s, rest, k, right) {
                            return true;
                        }
                        s.take(h);
                    }
                }
                false
            }
            let mut t = s.clone();
            assert!(place(&mut t, &weights, &k, right), "puzzle {p} cannot balance");
        }
    }
}
