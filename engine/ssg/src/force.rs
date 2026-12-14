//! The force (incline) puzzle (DOS module 3797, entry `3797:1138`).
//!
//! A plunger shoots a ball up an incline; it flies off the top and lands in one of eight
//! holes, or short of them, or past them. The player chooses the ball, may oil or sand the
//! incline (and clean it again), may set gravity and the incline's steepness, and pulls the
//! plunger back 1 to 7 notches. The puzzle is solved when the ball lands in the glowing
//! hole with the settings the puzzle asks for.
//!
//! Data: 30 records of 15 words at DS:0x2c62: incline (0-2 adjustable, 3-5 fixed copies of
//! 2-0), which tools are offered (oil, sand, rag, brush), which balls are offered, the
//! starting gravity (-1 = no gravity lever), the glowing hole, then what is required:
//! incline (6 = any), surface (4 = any), ball (5 = any), gravity (4 = any).
//!
//! Rules (`3797:0b58`): the distance is a table lookup (DS:0x3000) of ball (DS:0x2fe6) +
//! surface (DS:0x2fee; the fourth ball ignores the surface and counts 2) + gravity
//! (DS:0x2ff4, normal without a lever) + incline (DS:0x2ffa) + force - 1. Distances 4-11
//! are holes 0-7. Below 4 the ball rolls back down; 12 flies past. `3797:023c` checks the
//! requirements after each shot.

use macroquad::prelude::*;

use crate::assets::Assets;
use crate::puzzle_ui::{record_text, PuzzleUi};
use crate::puzzles::Outcome;
use crate::screen::Screen;
use crate::sound::Cues;

const BACKGROUND: u16 = 0x1133;
const PALETTE: u16 = 0x1134;
/// Tools in the sidebar: oil, sand, rag, brush.
const TOOLS: [u16; 4] = [0x1135, 0x1136, 0x1137, 0x1138];
const TOOL_AT: [Vec2; 4] = [vec2(10.0, 53.0), vec2(37.0, 54.0), vec2(13.0, 67.0), vec2(33.0, 75.0)];
/// Glowing hole animations (8 frames each), one group per hole.
const HOLES: u16 = 0x1139;
/// Incline pictures (frame = incline) by surface: oiled, plain, sanded.
const INCLINES: [u16; 3] = [0x1143, 0x1141, 0x1142];
/// Balls 0-3 (8 rolling frames each).
const BALLS: [u16; 4] = [0x1144, 0x1147, 0x1146, 0x1145];
const BALL_AT: [Vec2; 4] = [vec2(7.0, 91.0), vec2(29.0, 104.0), vec2(30.0, 91.0), vec2(8.0, 108.0)];
const BALL_START: Vec2 = vec2(239.0, 111.0);
const PLUNGER: u16 = 0x1148;
const PLUNGER_AT: Vec2 = vec2(250.0, 122.0);
const GRAVITY_LEVER: u16 = 0x114a;
const GRAVITY_AT: Vec2 = vec2(4.0, 135.0);
const DIGITS: u16 = 0x204f;
/// Tool animations: step scripts D (base + incline % 3) with frames x01 (base + incline % 3).
const OIL_ON: (u16, u16) = (0x1151, 0x115d);
const OIL_OFF: (u16, u16) = (0x1154, 0x1160);
const SAND_ON: (u16, u16) = (0x114b, 0x1157);
const SAND_OFF: (u16, u16) = (0x114e, 0x115a);
const HINTS: u16 = 0x1163;
const INSTRUCTIONS: u16 = 0x1181;
const BACKGROUND_Y: f32 = 10.0;
const PUZZLE_TABLE: u16 = 0x2c62;
const PUZZLE_COUNT: usize = 30;
/// Screen regions (DS:0x2b02-0x2c4c).
const HINT: Rect = Rect { x: 12.0, y: 13.0, w: 36.0, h: 15.0 };
const BALL_REGIONS: [Rect; 4] = [
    Rect { x: 7.0, y: 91.0, w: 19.0, h: 16.0 },
    Rect { x: 29.0, y: 104.0, w: 26.0, h: 20.0 },
    Rect { x: 30.0, y: 91.0, w: 18.0, h: 15.0 },
    Rect { x: 8.0, y: 108.0, w: 18.0, h: 15.0 },
];
const TOOL_REGIONS: [Rect; 4] = [
    Rect { x: 10.0, y: 53.0, w: 23.0, h: 14.0 },
    Rect { x: 37.0, y: 54.0, w: 18.0, h: 14.0 },
    Rect { x: 13.0, y: 67.0, w: 18.0, h: 19.0 },
    Rect { x: 33.0, y: 75.0, w: 18.0, h: 14.0 },
];
const STEEPER: Rect = Rect { x: 225.0, y: 55.0, w: 90.0, h: 66.0 };
const FLATTER: Rect = Rect { x: 111.0, y: 97.0, w: 114.0, h: 58.0 };
const LEVER: Rect = Rect { x: 5.0, y: 135.0, w: 17.0, h: 31.0 };
const GRAVITY_LABELS: [Rect; 3] = [
    Rect { x: 22.0, y: 135.0, w: 35.0, h: 11.0 },
    Rect { x: 22.0, y: 146.0, w: 35.0, h: 10.0 },
    Rect { x: 22.0, y: 156.0, w: 35.0, h: 10.0 },
];
const PLUNGER_REGION: Rect = Rect { x: 250.0, y: 122.0, w: 54.0, h: 33.0 };
const BOARD: Rect = Rect { x: 64.0, y: 17.0, w: 251.0, h: 139.0 };
const TICK: f64 = 1.0 / 145.65;

/// Surfaces.
const OILED: i16 = 0;
const PLAIN: i16 = 1;
const SANDED: i16 = 2;
/// Sounds (`3797:1138`): 0 a ball chosen; 1 the plunger pulled (until let go, `0f33`);
/// rolling up the incline 5 oiled, 6 sanded, 4 plain; 7 the flight; landing 18, 17, 2 or
/// 3 by ball, 9 past the holes or rolling back (`0c33`); 19 wiping oil off (again at every
/// frame, `100e`), 20 brushing sand off, 21 oiling, 22 sanding.
const SOUNDS: u16 = 0x11ce;
const CUES: Cues = Cues { hint: 10, exit: 15, fanfare: 11, score: 16 };
const LANDING: [usize; 4] = [18, 17, 2, 3];

#[derive(Clone, Debug, PartialEq)]
pub struct Puzzle {
    pub incline: i16,
    /// Oil, sand, rag, brush.
    pub tools: [bool; 4],
    pub balls: [bool; 4],
    /// None: no gravity lever (normal gravity).
    pub gravity: Option<i16>,
    pub hole: i16,
    pub need_incline: i16,
    pub need_surface: i16,
    pub need_ball: i16,
    pub need_gravity: i16,
}

impl Puzzle {
    pub fn from_words(w: &[i16]) -> Option<Puzzle> {
        let w = |i: usize| w.get(i).copied();
        Some(Puzzle {
            incline: w(0)?,
            tools: [w(1)? != 0, w(2)? != 0, w(3)? != 0, w(4)? != 0],
            // DS words 7, 8, 5, 6 enable balls 0, 1, 2, 3 (`3797:09b7`)
            balls: [w(7)? != 0, w(8)? != 0, w(5)? != 0, w(6)? != 0],
            gravity: if w(9)? < 0 { None } else { Some(w(9)?) },
            hole: w(10)?,
            need_incline: w(11)?,
            need_surface: w(12)?,
            need_ball: w(13)?,
            need_gravity: w(14)?,
        })
    }
}

/// Tables from the executable's data segment.
#[derive(Clone, Debug)]
pub struct Tables {
    ball: [i16; 4],
    surface: [i16; 3],
    gravity: [i16; 3],
    incline: [i16; 3],
    distance: Vec<i16>,
    /// Short climb (distance < 4): x, and y per incline group (steep, middle, flat).
    climb_x: [i16; 4],
    climb_y: [[i16; 4]; 3],
    /// Flight per distance 4-12: x, and y per incline group.
    flight_x: Vec<Vec<i16>>,
    flight_y: [Vec<Vec<i16>>; 3],
    hole_at: [Vec2; 8],
    /// The clip on the last flight step, per distance 4-12 (`3797:0c33`): left edge
    /// DS:0x3044[d] and bottom edge DS:0x3054[d] (both tables read past their 8 entries,
    /// as the original does), top 0x11.
    hole_clip: Vec<Rect>,
    incline_at: [Vec2; 6],
    pub puzzles: Vec<Puzzle>,
}

/// Ball rotation frame at each flight step (DS:0x303a, running into the next table).
const FLIGHT_FRAMES: [i16; 9] = [0, 1, 2, 3, 4, 5, 6, 7, 7];

impl Tables {
    pub fn read(ds: impl Fn(u16) -> Option<i16>) -> Option<Tables> {
        let arr = |o: u16, n: usize| (0..n).map(|i| ds(o + 2 * i as u16)).collect::<Option<Vec<i16>>>();
        let fixed = |o: u16| -> Option<[i16; 3]> { arr(o, 3)?.try_into().ok() };
        let flight = |table: u16| -> Option<Vec<Vec<i16>>> {
            (4..=12u16).map(|d| arr(ds(table + 4 * d)? as u16, (d - 3) as usize)).collect()
        };
        let hx = arr(0x32cc, 8)?;
        let hy = arr(0x32dc, 8)?;
        let ix = arr(0x32ec, 6)?;
        let iy = arr(0x32f8, 6)?;
        let puzzles = (0..PUZZLE_COUNT).map(|n| Puzzle::from_words(&arr(PUZZLE_TABLE + 30 * n as u16, 15)?)).collect::<Option<Vec<_>>>()?;
        Some(Tables {
            ball: arr(0x2fe6, 4)?.try_into().ok()?,
            surface: fixed(0x2fee)?,
            gravity: fixed(0x2ff4)?,
            incline: fixed(0x2ffa)?,
            distance: arr(0x3000, 29)?,
            climb_x: arr(0x3168, 4)?.try_into().ok()?,
            climb_y: [arr(0x3170, 4)?.try_into().ok()?, arr(0x321a, 4)?.try_into().ok()?, arr(0x32c4, 4)?.try_into().ok()?],
            flight_x: flight(0x3110)?,
            flight_y: [flight(0x3134)?, flight(0x31e6)?, flight(0x3290)?],
            hole_at: std::array::from_fn(|i| vec2(hx[i] as f32, hy[i] as f32)),
            hole_clip: (4..=12u16)
                .map(|d| {
                    let (left, bottom) = (ds(0x3044 + 2 * d)? as f32, ds(0x3054 + 2 * d)? as f32);
                    Some(Rect::new(left, 17.0, 320.0 - left, bottom + 1.0 - 17.0))
                })
                .collect::<Option<Vec<_>>>()?,
            incline_at: std::array::from_fn(|i| vec2(ix[i] as f32, iy[i] as f32)),
            puzzles,
        })
    }

    pub fn from_exe(assets: &Assets) -> Option<Tables> {
        Tables::read(|o| assets.exe.ds_word(o).map(|v| v as i16))
    }
}

/// The settings the player controls.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub ball: Option<usize>,
    pub surface: i16,
    pub gravity: Option<i16>,
    pub incline: i16,
}

/// Incline group for the climb and flight tables: steep (2, 3), middle (1, 4), flat (0, 5).
fn incline_group(incline: i16) -> usize {
    match incline {
        2 | 3 => 0,
        1 | 4 => 1,
        _ => 2,
    }
}

impl Setup {
    pub fn new(p: &Puzzle) -> Setup {
        Setup { ball: None, surface: PLAIN, gravity: p.gravity, incline: p.incline }
    }

    /// `3797:0b58`.
    pub fn distance(&self, t: &Tables, force: i16) -> i16 {
        let Some(ball) = self.ball else { return 0 };
        let mut d = t.ball[ball];
        d += if ball == 3 { 2 } else { t.surface[self.surface as usize] };
        d += match self.gravity {
            None => t.gravity[1],
            Some(g) => t.gravity[g as usize],
        };
        d += t.incline[match self.incline {
            3 => 2,
            4 => 1,
            5 => 0,
            i => i as usize,
        }];
        d += force - 1;
        t.distance.get(d.max(0) as usize).copied().unwrap_or(12)
    }

    /// `3797:023c`.
    pub fn solves(&self, p: &Puzzle, distance: i16) -> bool {
        let Some(ball) = self.ball else { return false };
        (p.need_surface == 4 || p.need_surface == self.surface)
            && (p.need_ball == 5 || p.need_ball == ball as i16)
            && match self.gravity {
                _ if p.need_gravity == 4 => true,
                None => p.need_gravity == 1,
                Some(g) => p.need_gravity == g,
            }
            && (p.hole == -1 || p.hole == distance - 4)
            && (p.need_incline == 6 || p.need_incline == self.incline)
    }

    /// `3797:08e2`: fixed inclines stay; the others cycle through 0-2.
    pub fn tilt(&mut self, p: &Puzzle, d: i16) {
        if p.incline >= 3 {
            return;
        }
        self.incline = (self.incline + d).rem_euclid(3);
    }
}

/// One drawn step of an animation: position, frame and how long it shows.
#[derive(Clone, Copy, Debug)]
struct Step {
    at: Vec2,
    frame: i16,
    ticks: f64,
    /// Drawn only inside this (the ball dropping into a hole).
    clip: Option<Rect>,
}

/// `3797:0c33`: the ball's path for a shot.
fn shot_path(t: &Tables, s: &Setup, d: i16) -> Vec<Step> {
    let g = incline_group(s.incline);
    let mut path = Vec::new();
    if d < 4 {
        let up: Vec<usize> = (0..=d.max(0) as usize).collect();
        for &i in up.iter().chain(up.iter().rev()) {
            path.push(Step { at: vec2(t.climb_x[i] as f32, t.climb_y[g][i] as f32), frame: 0, ticks: (i * 4 + 10) as f64, clip: None });
        }
        path.push(Step { at: BALL_START, frame: 0, ticks: 0.0, clip: None });
        return path;
    }
    for i in [1, 3] {
        path.push(Step { at: vec2(t.climb_x[i] as f32, t.climb_y[0][i] as f32), frame: 0, ticks: 10.0, clip: None });
    }
    let k = (d - 4) as usize;
    let (xs, ys) = (&t.flight_x[k], &t.flight_y[g][k]);
    for i in 0..xs.len() {
        let clip = (i + 1 == xs.len()).then(|| t.hole_clip[k]);
        path.push(Step { at: vec2(xs[i] as f32, ys[i] as f32), frame: FLIGHT_FRAMES[i.min(8)], ticks: 15.0, clip });
    }
    path
}

/// A tool animation: "DA" step script of (0x7ffd, x, y, frame, 0) moves, 0x7ffe shows,
/// 0x7fff ends.
fn tool_script(data: &[u8]) -> Vec<Step> {
    let w: Vec<i16> = data.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    let mut out = Vec::new();
    let (mut at, mut frame) = (Vec2::ZERO, 0);
    let mut i = 2;
    while i < w.len() {
        match w[i] {
            0x7ffd if i + 4 < w.len() => {
                at = vec2(w[i + 1] as f32, w[i + 2] as f32);
                frame = w[i + 3];
                i += 5;
            }
            0x7ffe => {
                out.push(Step { at, frame, ticks: 0x12 as f64, clip: None });
                i += 1;
            }
            _ => break,
        }
    }
    out
}

enum Busy {
    Shot { path: Vec<Step>, i: usize, distance: i16 },
    Tool { group: u16, steps: Vec<Step>, i: usize, then: Vec<((u16, u16), i16)>, surface: i16 },
}

pub struct ForceScreen {
    pub number: usize,
    tables: Tables,
    puzzle: Puzzle,
    setup: Setup,
    ui: PuzzleUi,
    /// Plunger notches while pulling, and where the pull started.
    force: i16,
    pulling: Option<f32>,
    lever: bool,
    ball_at: Option<(Vec2, i16)>,
    ball_clip: Option<Rect>,
    busy: Option<Busy>,
    clock: f64,
    hole_clock: f64,
    hole_frame: i16,
    solved: bool,
    hint: Vec<u8>,
    mouse: Vec2,
    pub outcome: Option<Outcome>,
}

impl ForceScreen {
    pub fn new(assets: &mut Assets, number: usize) -> Option<Self> {
        let tables = Tables::from_exe(assets)?;
        let number = number % tables.puzzles.len();
        let puzzle = tables.puzzles[number].clone();
        let palette = assets.palette(&[PALETTE]);
        let instructions = record_text(assets, INSTRUCTIONS + number as u16);
        let ui = PuzzleUi::new(assets, palette, &instructions, vec2(HINT.x, HINT.y)).with_sounds(assets, SOUNDS, CUES);
        Some(ForceScreen {
            number,
            setup: Setup::new(&puzzle),
            puzzle,
            tables,
            ui,
            force: 0,
            pulling: None,
            lever: false,
            ball_at: None,
            ball_clip: None,
            busy: None,
            clock: 0.0,
            hole_clock: 0.0,
            hole_frame: 0,
            solved: false,
            hint: record_text(assets, HINTS + number as u16),
            mouse: Vec2::ZERO,
            outcome: None,
        })
    }

    fn start_tool(&mut self, assets: &Assets, mut parts: Vec<((u16, u16), i16)>) {
        if parts.is_empty() {
            return;
        }
        let ((script, group), surface) = parts.remove(0);
        let sound = match (script, group) {
            OIL_OFF => 19,
            SAND_OFF => 20,
            OIL_ON => 21,
            _ => 22,
        };
        self.ui.play(sound, 3);
        let v = (self.setup.incline % 3) as u16;
        let steps = assets.res.get(tlc::ResourceId(script + v)).map(|r| tool_script(&r.data)).unwrap_or_default();
        self.busy = Some(Busy::Tool { group: group + v, steps, i: 0, then: parts, surface });
        self.clock = 0.0;
    }

    pub fn press(&mut self, assets: &Assets, p: Vec2) {
        self.mouse = p;
        if self.ui.overlay.take().is_some() {
            if self.solved {
                self.outcome = Some(Outcome::Solved { go_through: true });
            }
            return;
        }
        if self.busy.is_some() {
            return;
        }
        if HINT.contains(p) {
            let hint = self.hint.clone();
            self.ui.hint(&hint);
            return;
        }
        for b in 0..4 {
            if self.puzzle.balls[b] && BALL_REGIONS[b].contains(p) {
                self.setup.ball = Some(b);
                self.ball_at = Some((BALL_START, 0));
                self.ball_clip = None;
                self.ui.play(0, 3);
                return;
            }
        }
        for k in 0..4 {
            if !self.puzzle.tools[k] || !TOOL_REGIONS[k].contains(p) {
                continue;
            }
            // 3797:133f, 12d7, 1287, 12af: oil and sand replace each other; rag and
            // brush clean their own coat only
            let parts = match (k, self.setup.surface) {
                (0, PLAIN) => vec![(OIL_ON, OILED)],
                (0, SANDED) => vec![(SAND_OFF, PLAIN), (OIL_ON, OILED)],
                (1, PLAIN) => vec![(SAND_ON, SANDED)],
                (1, OILED) => vec![(OIL_OFF, PLAIN), (SAND_ON, SANDED)],
                (2, OILED) => vec![(OIL_OFF, PLAIN)],
                (3, SANDED) => vec![(SAND_OFF, PLAIN)],
                _ => Vec::new(),
            };
            self.start_tool(assets, parts);
            return;
        }
        if self.setup.gravity.is_some() {
            if LEVER.contains(p) {
                self.lever = true;
                self.drag_lever(p.y);
                return;
            }
            for (i, r) in GRAVITY_LABELS.iter().enumerate() {
                if r.contains(p) {
                    self.setup.gravity = Some(2 - i as i16);
                    return;
                }
            }
        }
        if PLUNGER_REGION.contains(p) {
            self.pulling = Some(p.x);
            self.ui.play(1, 3);
            if self.setup.ball.is_some() {
                self.ball_at = Some((BALL_START, 0));
                self.ball_clip = None;
            }
            return;
        }
        if STEEPER.contains(p) {
            self.setup.tilt(&self.puzzle, 1);
        } else if FLATTER.contains(p) {
            self.setup.tilt(&self.puzzle, -1);
        }
    }

    /// `3797:0fca`: the lever follows the pointer.
    fn drag_lever(&mut self, y: f32) {
        self.setup.gravity = Some(if y < 146.0 {
            2
        } else if y > 156.0 {
            0
        } else {
            1
        });
    }

    /// `3797:0f33`: the pull follows the pointer, a notch every 3 px.
    pub fn drag(&mut self, p: Vec2) {
        self.mouse = p;
        if let Some(x0) = self.pulling {
            self.force = (((p.x - x0) / 3.0) as i16).clamp(0, 7);
        }
        if self.lever {
            self.drag_lever(p.y);
        }
    }

    /// Mouse button let go: a pulled plunger shoots.
    pub fn release(&mut self) {
        self.lever = false;
        if self.pulling.take().is_none() {
            return;
        }
        self.ui.stop(1);
        let force = std::mem::take(&mut self.force);
        if force == 0 || self.setup.ball.is_none() {
            return;
        }
        let distance = self.setup.distance(&self.tables, force);
        let path = shot_path(&self.tables, &self.setup, distance);
        if distance < 4 {
            self.ui.stop(7);
            self.ui.play(9, 3);
        } else {
            let rolling = match self.setup.surface {
                OILED => 5,
                SANDED => 6,
                _ => 4,
            };
            self.ui.play(rolling, 3);
        }
        self.busy = Some(Busy::Shot { path, i: 0, distance });
        self.clock = 0.0;
    }

    pub fn solve_now(&mut self, assets: &Assets) {
        self.solved = true;
        self.busy = None;
        self.ui.show_solved(assets);
    }

    pub fn press_enter(&mut self, assets: &Assets) {
        if self.solved && self.busy.is_none() {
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
        if self.pulling.is_some() || self.lever {
            let p = self.mouse;
            self.drag(p);
            if !is_mouse_button_down(MouseButton::Left) {
                self.release();
            }
        }
        if is_key_pressed(KeyCode::Escape) {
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
        self.hole_clock += dt;
        while self.hole_clock >= 5.0 * TICK {
            self.hole_clock -= 5.0 * TICK;
            self.hole_frame = (self.hole_frame + 1) % 8;
        }
        self.clock += dt;
        loop {
            match &mut self.busy {
                None => return,
                Some(Busy::Shot { path, i, distance }) => {
                    let Some(step) = path.get(*i).copied() else {
                        let d = *distance;
                        self.busy = None;
                        if d >= 4 {
                            self.ui.stop(7);
                            let landing = self.setup.ball.map_or(9, |b| LANDING[b]);
                            self.ui.play(if d > 11 { 9 } else { landing }, 4);
                        }
                        if d > 11 {
                            self.ball_at = None;
                        }
                        if !self.solved && self.setup.solves(&self.puzzle, d) {
                            self.solved = true;
                            self.ui.show_solved(assets);
                        }
                        return;
                    };
                    self.ball_at = Some((step.at, step.frame));
                    self.ball_clip = step.clip;
                    if self.clock < step.ticks * TICK {
                        return;
                    }
                    self.clock -= step.ticks * TICK;
                    *i += 1;
                    // off the top of the incline: the flight
                    if *i == 2 && *distance >= 4 {
                        self.ui.play(7, 3);
                    }
                }
                Some(Busy::Tool { group, steps, i, then, surface }) => {
                    let Some(step) = steps.get(*i).copied() else {
                        self.setup.surface = *surface;
                        let then = std::mem::take(then);
                        self.busy = None;
                        self.start_tool(assets, then);
                        continue;
                    };
                    if self.clock < step.ticks * TICK {
                        return;
                    }
                    self.clock -= step.ticks * TICK;
                    *i += 1;
                    if (OIL_OFF.1..OIL_OFF.1 + 3).contains(group) {
                        self.ui.play(19, 3);
                    }
                }
            }
        }
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        self.ui.draw_pic(assets, scr, BACKGROUND, vec2(0.0, BACKGROUND_Y));
        // 3797:09b7: the sidebar
        for k in 0..4 {
            if self.puzzle.tools[k] {
                self.ui.draw_pic(assets, scr, TOOLS[k], TOOL_AT[k]);
            }
            if self.puzzle.balls[k] {
                self.ui.draw_frame(assets, scr, BALLS[k], 0, BALL_AT[k]);
            }
        }
        // 3797:08b6: the gravity lever
        let lever = match self.setup.gravity {
            None => 0,
            Some(g) => 3 - g,
        };
        self.ui.draw_frame(assets, scr, GRAVITY_LEVER, lever, GRAVITY_AT);
        // 3797:0103: glowing hole, incline (or the tool at work), ball, plunger
        match &self.busy {
            Some(Busy::Tool { group, steps, i, .. }) => {
                if let Some(s) = steps.get(*i) {
                    self.ui.draw_frame(assets, scr, *group, s.frame, s.at);
                }
            }
            _ => {
                if self.puzzle.hole >= 0 && !self.solved {
                    let h = self.puzzle.hole as usize;
                    self.ui.draw_frame(assets, scr, HOLES + h as u16, self.hole_frame, self.tables.hole_at[h]);
                }
                let inc = self.setup.incline as usize;
                self.ui.draw_frame(assets, scr, INCLINES[self.setup.surface as usize], inc as i16, self.tables.incline_at[inc]);
            }
        }
        if let (Some(b), Some((at, frame))) = (self.setup.ball, self.ball_at) {
            match self.ball_clip {
                Some(clip) => self.ui.draw_frame_clipped(assets, scr, BALLS[b], frame, at, clip),
                None => self.ui.draw_frame(assets, scr, BALLS[b], frame, at),
            }
        }
        self.ui.draw_frame(assets, scr, PLUNGER, self.force, PLUNGER_AT);
        let w = self.ui.frame_size(assets, DIGITS, self.force).map(|s| s.x).unwrap_or(4.0);
        self.ui.draw_frame(assets, scr, DIGITS, self.force, vec2(((7.0 - w) / 2.0).trunc() + 283.0, 130.0));
        self.ui.draw_texts(assets, scr, BOARD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> Option<Tables> {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let exe = crate::exe::Exe::load(&game).ok()?;
        Tables::read(|o| exe.ds_word(o).map(|v| v as i16))
    }

    /// Every puzzle has a setting of the offered balls, tools, gravity, incline and force
    /// that lands in the glowing hole and meets the requirements.
    #[test]
    fn every_puzzle_can_be_solved() {
        let Some(t) = tables() else { return };
        assert_eq!(t.puzzles.len(), 30);
        for (n, p) in t.puzzles.iter().enumerate() {
            let surfaces: Vec<i16> = [PLAIN].into_iter().chain(p.tools[0].then_some(OILED)).chain(p.tools[1].then_some(SANDED)).collect();
            let gravities: Vec<Option<i16>> = if p.gravity.is_some() { vec![Some(0), Some(1), Some(2)] } else { vec![None] };
            let inclines: Vec<i16> = if p.incline >= 3 { vec![p.incline] } else { vec![0, 1, 2] };
            let mut found = false;
            for b in (0..4).filter(|&b| p.balls[b]) {
                for &s in &surfaces {
                    for &g in &gravities {
                        for &i in &inclines {
                            for f in 1..=7 {
                                let setup = Setup { ball: Some(b), surface: s, gravity: g, incline: i };
                                found |= setup.solves(p, setup.distance(&t, f));
                            }
                        }
                    }
                }
            }
            assert!(found, "force puzzle {n} cannot be solved");
        }
    }

    #[test]
    fn shots_follow_the_tables() {
        let Some(t) = tables() else { return };
        let s = Setup { ball: Some(2), surface: PLAIN, gravity: None, incline: 4 };
        let d = s.distance(&t, 4);
        let path = shot_path(&t, &s, d);
        assert!(d >= 4 && d <= 12);
        assert_eq!(path.len(), 2 + (d - 3) as usize);
        let short = shot_path(&t, &s, 2);
        assert_eq!(short.last().map(|s| s.at), Some(BALL_START));
    }

    #[test]
    fn tool_scripts_parse() {
        let mut d = b"DAM\x1a".to_vec();
        for w in [0x7ffd_i16, 212, 83, 1, 0, 0x7ffe, 0x7ffd, 212, 88, 2, 0, 0x7ffe, 0x7fff] {
            d.extend_from_slice(&w.to_le_bytes());
        }
        let s = tool_script(&d);
        assert_eq!(s.len(), 2);
        assert_eq!((s[1].at, s[1].frame), (vec2(212.0, 88.0), 2));
    }
}
