//! The playable puzzle screens behind one interface.

use macroquad::prelude::*;

use crate::assets::Assets;
use crate::balance::BalanceScreen;
use crate::energy::EnergyScreen;
use crate::electricity::ElectricityScreen;
use crate::force::ForceScreen;
use crate::magnet::MagnetScreen;
use crate::simple::SimpleScreen;
use crate::gear::GearScreen;
use crate::jigsaw::JigsawScreen;
use crate::puzzles::{Outcome, PuzzleType};
use crate::screen::Screen;

/// What main needs from a puzzle screen.
pub trait Puzzle {
    fn number(&self) -> usize;
    fn outcome(&self) -> Option<Outcome>;
    /// One line of help for the overlay at the top of the window.
    fn help(&self) -> &'static str;
    /// Reads the mouse and keyboard, then advances time.
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64);
    /// Advances time only (scripted captures).
    fn tick(&mut self, assets: &mut Assets, dt: f64);
    fn draw(&mut self, assets: &mut Assets, scr: &Screen);
    /// A scripted mouse click.
    fn click(&mut self, assets: &mut Assets, p: Vec2);
    /// A scripted drag: press at the first point and move through the others.
    fn drag(&mut self, _assets: &mut Assets, _points: &[Vec2]) {}
    fn press_enter(&mut self, assets: &mut Assets);
    /// Marks the puzzle solved (scripted walk captures).
    fn solve_now(&mut self, assets: &mut Assets);
    /// Back to the starting position (R key).
    fn reset(&mut self) {}
    /// Makes random choices repeatable (scripted captures).
    fn seed(&mut self, _seed: u32) {}
}

pub struct PuzzleScreen {
    kind: PuzzleType,
    inner: Box<dyn Puzzle>,
}

/// A scripted input for captures: a click, a drag (press, move, let go) or Enter.
pub enum ScriptInput {
    Click(Vec2),
    Drag(Vec<Vec2>),
    Enter,
    /// Nothing: lets time pass.
    Wait,
}

impl ScriptInput {
    /// "x,y", "x,y>x2,y2>..." (press at the first point, move through the others),
    /// "enter" or "-" (wait).
    pub fn parse(s: &str) -> Option<Self> {
        let point = |p: &str| p.split_once(',').and_then(|(a, b)| Some(vec2(a.parse().ok()?, b.parse().ok()?)));
        match s {
            "enter" => return Some(ScriptInput::Enter),
            "-" => return Some(ScriptInput::Wait),
            _ => {}
        }
        let points = s.split('>').map(point).collect::<Option<Vec<_>>>()?;
        match points.len() {
            1 => Some(ScriptInput::Click(points[0])),
            _ => Some(ScriptInput::Drag(points)),
        }
    }
}

impl PuzzleScreen {
    /// Types this engine can play.
    pub fn playable(t: PuzzleType) -> bool {
        matches!(t, PuzzleType::Energy | PuzzleType::Gear | PuzzleType::Jigsaw | PuzzleType::Balance | PuzzleType::Force | PuzzleType::Magnet | PuzzleType::Electricity | PuzzleType::SimpleMachines)
    }

    pub fn new(assets: &mut Assets, kind: PuzzleType, n: usize) -> Option<Self> {
        let inner: Box<dyn Puzzle> = match kind {
            PuzzleType::Energy => Box::new(EnergyScreen::new(assets, n)?),
            PuzzleType::Gear => Box::new(GearScreen::new(assets, n)?),
            PuzzleType::Jigsaw => Box::new(JigsawScreen::new(assets, n)?),
            PuzzleType::Balance => Box::new(BalanceScreen::new(assets, n)?),
            PuzzleType::Force => Box::new(ForceScreen::new(assets, n)?),
            PuzzleType::Magnet => Box::new(MagnetScreen::new(assets, n)?),
            PuzzleType::Electricity => Box::new(ElectricityScreen::new(assets, n)?),
            PuzzleType::SimpleMachines => Box::new(SimpleScreen::new(assets, n)?),
        };
        Some(PuzzleScreen { kind, inner })
    }

    pub fn kind(&self) -> PuzzleType {
        self.kind
    }

    pub fn number(&self) -> usize {
        self.inner.number()
    }

    pub fn outcome(&self) -> Option<Outcome> {
        self.inner.outcome()
    }

    pub fn help(&self) -> &'static str {
        self.inner.help()
    }

    pub fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        if is_key_pressed(KeyCode::R) {
            self.inner.reset();
        }
        self.inner.update(assets, scr, dt)
    }

    pub fn tick(&mut self, assets: &mut Assets, dt: f64) {
        self.inner.tick(assets, dt)
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        self.inner.draw(assets, scr)
    }

    pub fn seed(&mut self, seed: u32) {
        self.inner.seed(seed)
    }

    pub fn script(&mut self, assets: &mut Assets, input: &ScriptInput) {
        match input {
            ScriptInput::Click(c) => self.inner.click(assets, *c),
            ScriptInput::Drag(points) => self.inner.drag(assets, points),
            ScriptInput::Enter => self.inner.press_enter(assets),
            ScriptInput::Wait => {}
        }
    }

    /// Solves at once and goes through the door (scripted walk captures).
    pub fn solve_and_go_through(&mut self, assets: &mut Assets) {
        self.inner.solve_now(assets);
        self.inner.press_enter(assets);
    }
}

impl Puzzle for EnergyScreen {
    fn number(&self) -> usize {
        self.number
    }
    fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    fn help(&self) -> &'static str {
        "click dots to draw lines, HINT, check, Esc leave"
    }
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        EnergyScreen::update(self, assets, scr, dt)
    }
    fn tick(&mut self, _assets: &mut Assets, dt: f64) {
        EnergyScreen::tick(self, dt)
    }
    fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        EnergyScreen::draw(self, assets, scr)
    }
    fn click(&mut self, assets: &mut Assets, p: Vec2) {
        EnergyScreen::click(self, assets, p)
    }
    fn press_enter(&mut self, assets: &mut Assets) {
        EnergyScreen::press_enter(self, assets)
    }
    fn solve_now(&mut self, assets: &mut Assets) {
        EnergyScreen::solve_now(self, assets)
    }
}

impl Puzzle for GearScreen {
    fn number(&self) -> usize {
        self.number
    }
    fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    fn help(&self) -> &'static str {
        "click a gear to pick it up, click an axle to put it down, drag the crank handle, HINT, R reset, Esc leave"
    }
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        GearScreen::update(self, assets, scr, dt)
    }
    fn tick(&mut self, _assets: &mut Assets, dt: f64) {
        GearScreen::tick(self, dt)
    }
    fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        GearScreen::draw(self, assets, scr)
    }
    fn click(&mut self, assets: &mut Assets, p: Vec2) {
        self.press(assets, p)
    }
    fn drag(&mut self, assets: &mut Assets, points: &[Vec2]) {
        self.drag_crank(assets, points);
        self.release();
        self.show_result(assets);
    }
    fn press_enter(&mut self, assets: &mut Assets) {
        GearScreen::press_enter(self, assets)
    }
    fn solve_now(&mut self, assets: &mut Assets) {
        GearScreen::solve_now(self, assets)
    }
    fn reset(&mut self) {
        GearScreen::reset(self)
    }
}

impl Puzzle for JigsawScreen {
    fn number(&self) -> usize {
        self.number
    }
    fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    fn help(&self) -> &'static str {
        "click the box for a piece, click to put it down or pick it up again, HINT, R reset, Esc leave"
    }
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        JigsawScreen::update(self, assets, scr, dt)
    }
    fn tick(&mut self, assets: &mut Assets, dt: f64) {
        JigsawScreen::tick(self, assets, dt)
    }
    fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        JigsawScreen::draw(self, assets, scr)
    }
    fn click(&mut self, assets: &mut Assets, p: Vec2) {
        self.press(assets, p)
    }
    fn press_enter(&mut self, assets: &mut Assets) {
        JigsawScreen::press_enter(self, assets)
    }
    fn solve_now(&mut self, assets: &mut Assets) {
        JigsawScreen::solve_now(self, assets)
    }
    fn reset(&mut self) {
        JigsawScreen::reset(self)
    }
    fn seed(&mut self, seed: u32) {
        self.set_seed(seed)
    }
}

impl Puzzle for BalanceScreen {
    fn number(&self) -> usize {
        self.number
    }
    fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    fn help(&self) -> &'static str {
        "click a weight, then a hook on the left arm; click a hung weight to take it back, HINT, R reset, Esc leave"
    }
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        BalanceScreen::update(self, assets, scr, dt)
    }
    fn tick(&mut self, assets: &mut Assets, dt: f64) {
        BalanceScreen::tick(self, assets, dt)
    }
    fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        BalanceScreen::draw(self, assets, scr)
    }
    fn click(&mut self, assets: &mut Assets, p: Vec2) {
        self.press(assets, p)
    }
    fn press_enter(&mut self, assets: &mut Assets) {
        BalanceScreen::press_enter(self, assets)
    }
    fn solve_now(&mut self, assets: &mut Assets) {
        BalanceScreen::solve_now(self, assets)
    }
    fn reset(&mut self) {
        BalanceScreen::reset(self)
    }
}

impl Puzzle for ForceScreen {
    fn number(&self) -> usize {
        self.number
    }
    fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    fn help(&self) -> &'static str {
        "pick a ball, use the tools, click the incline, drag the plunger right and let go, HINT, Esc leave"
    }
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        ForceScreen::update(self, assets, scr, dt)
    }
    fn tick(&mut self, assets: &mut Assets, dt: f64) {
        ForceScreen::tick(self, assets, dt)
    }
    fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        ForceScreen::draw(self, assets, scr)
    }
    fn click(&mut self, assets: &mut Assets, p: Vec2) {
        self.press(assets, p);
        self.release();
    }
    fn drag(&mut self, assets: &mut Assets, points: &[Vec2]) {
        let Some((&first, rest)) = points.split_first() else { return };
        self.press(assets, first);
        for &p in rest {
            ForceScreen::drag(self, p);
        }
        self.release();
    }
    fn press_enter(&mut self, assets: &mut Assets) {
        ForceScreen::press_enter(self, assets)
    }
    fn solve_now(&mut self, assets: &mut Assets) {
        ForceScreen::solve_now(self, assets)
    }
}

impl Puzzle for MagnetScreen {
    fn number(&self) -> usize {
        self.number
    }
    fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    fn help(&self) -> &'static str {
        "click a magnet, ROTATE (or right click) turns it, click the table to put it down, HINT, R reset, Esc leave"
    }
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        MagnetScreen::update(self, assets, scr, dt)
    }
    fn tick(&mut self, assets: &mut Assets, dt: f64) {
        MagnetScreen::tick(self, assets, dt)
    }
    fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        MagnetScreen::draw(self, assets, scr)
    }
    fn click(&mut self, assets: &mut Assets, p: Vec2) {
        self.press(assets, p)
    }
    fn press_enter(&mut self, assets: &mut Assets) {
        MagnetScreen::press_enter(self, assets)
    }
    fn solve_now(&mut self, assets: &mut Assets) {
        MagnetScreen::solve_now(self, assets)
    }
    fn reset(&mut self) {
        MagnetScreen::reset(self)
    }
}

impl Puzzle for ElectricityScreen {
    fn number(&self) -> usize {
        self.number
    }
    fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    fn help(&self) -> &'static str {
        "click a piece and the board to put it down; with the wire, click two terminals; click a switch's lever, HINT, R reset, Esc leave"
    }
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        ElectricityScreen::update(self, assets, scr, dt)
    }
    fn tick(&mut self, _assets: &mut Assets, dt: f64) {
        ElectricityScreen::tick(self, dt)
    }
    fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        ElectricityScreen::draw(self, assets, scr)
    }
    fn click(&mut self, assets: &mut Assets, p: Vec2) {
        self.press(assets, p)
    }
    fn press_enter(&mut self, assets: &mut Assets) {
        ElectricityScreen::press_enter(self, assets)
    }
    fn solve_now(&mut self, assets: &mut Assets) {
        ElectricityScreen::solve_now(self, assets)
    }
    fn reset(&mut self) {
        ElectricityScreen::reset(self)
    }
}

impl Puzzle for SimpleScreen {
    fn number(&self) -> usize {
        self.number
    }
    fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
    fn help(&self) -> &'static str {
        "click a simple machine, click where it belongs on the machine, then CHECK; HINT, R reset, Esc leave"
    }
    fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        SimpleScreen::update(self, assets, scr, dt)
    }
    fn tick(&mut self, assets: &mut Assets, dt: f64) {
        SimpleScreen::tick(self, assets, dt)
    }
    fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        SimpleScreen::draw(self, assets, scr)
    }
    fn click(&mut self, assets: &mut Assets, p: Vec2) {
        self.press(assets, p)
    }
    fn press_enter(&mut self, assets: &mut Assets) {
        SimpleScreen::press_enter(self, assets)
    }
    fn solve_now(&mut self, assets: &mut Assets) {
        SimpleScreen::solve_now(self, assets)
    }
    fn reset(&mut self) {
        SimpleScreen::reset(self)
    }
}
