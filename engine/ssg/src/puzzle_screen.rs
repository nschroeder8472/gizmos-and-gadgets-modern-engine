//! The playable puzzle screens behind one interface.

use macroquad::prelude::*;

use crate::assets::Assets;
use crate::energy::EnergyScreen;
use crate::gear::GearScreen;
use crate::puzzles::{Outcome, PuzzleType};
use crate::screen::Screen;

pub enum PuzzleScreen {
    Energy(EnergyScreen),
    Gear(GearScreen),
}

/// A scripted input for captures: a click, a drag (press, move, let go) or Enter.
pub enum ScriptInput {
    Click(Vec2),
    Drag(Vec<Vec2>),
    Enter,
}

impl ScriptInput {
    /// "x,y", "x,y>x2,y2>..." (press at the first point, move through the others) or
    /// "enter".
    pub fn parse(s: &str) -> Option<Self> {
        let point = |p: &str| p.split_once(',').and_then(|(a, b)| Some(vec2(a.parse().ok()?, b.parse().ok()?)));
        if s == "enter" {
            return Some(ScriptInput::Enter);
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
        matches!(t, PuzzleType::Energy | PuzzleType::Gear)
    }

    pub fn new(assets: &mut Assets, t: PuzzleType, n: usize) -> Option<Self> {
        match t {
            PuzzleType::Energy => EnergyScreen::new(assets, n).map(PuzzleScreen::Energy),
            PuzzleType::Gear => GearScreen::new(assets, n).map(PuzzleScreen::Gear),
            _ => None,
        }
    }

    pub fn kind(&self) -> PuzzleType {
        match self {
            PuzzleScreen::Energy(_) => PuzzleType::Energy,
            PuzzleScreen::Gear(_) => PuzzleType::Gear,
        }
    }

    pub fn number(&self) -> usize {
        match self {
            PuzzleScreen::Energy(p) => p.number,
            PuzzleScreen::Gear(p) => p.number,
        }
    }

    pub fn outcome(&self) -> Option<Outcome> {
        match self {
            PuzzleScreen::Energy(p) => p.outcome,
            PuzzleScreen::Gear(p) => p.outcome,
        }
    }

    pub fn help(&self) -> &'static str {
        match self {
            PuzzleScreen::Energy(_) => "click dots to draw lines, HINT, check, Esc leave",
            PuzzleScreen::Gear(_) => "click a gear to pick it up, click an axle to put it down, drag the crank handle, HINT, R reset, Esc leave",
        }
    }

    pub fn update(&mut self, assets: &Assets, scr: &Screen, dt: f64) {
        match self {
            PuzzleScreen::Energy(p) => p.update(assets, scr, dt),
            PuzzleScreen::Gear(p) => {
                if is_key_pressed(KeyCode::R) {
                    p.reset();
                }
                p.update(assets, scr, dt)
            }
        }
    }

    pub fn tick(&mut self, dt: f64) {
        match self {
            PuzzleScreen::Energy(p) => p.tick(dt),
            PuzzleScreen::Gear(p) => p.tick(dt),
        }
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        match self {
            PuzzleScreen::Energy(p) => p.draw(assets, scr),
            PuzzleScreen::Gear(p) => p.draw(assets, scr),
        }
    }

    pub fn script(&mut self, assets: &Assets, input: &ScriptInput) {
        match (self, input) {
            (PuzzleScreen::Energy(p), ScriptInput::Click(c)) => p.click(assets, *c),
            (PuzzleScreen::Energy(p), ScriptInput::Enter) => p.press_enter(assets),
            (PuzzleScreen::Gear(p), ScriptInput::Click(c)) => p.press(assets, *c),
            (PuzzleScreen::Gear(p), ScriptInput::Drag(points)) => {
                p.drag_crank(assets, points);
                p.release();
                p.show_result(assets);
            }
            (PuzzleScreen::Gear(p), ScriptInput::Enter) => p.press_enter(assets),
            _ => {}
        }
    }

    /// Solves at once and goes through the door (scripted walk captures).
    pub fn solve_and_go_through(&mut self, assets: &Assets) {
        match self {
            PuzzleScreen::Energy(p) => {
                p.solve_now(assets);
                p.press_enter(assets);
            }
            PuzzleScreen::Gear(p) => {
                p.solve_now(assets);
                p.press_enter(assets);
            }
        }
    }
}
