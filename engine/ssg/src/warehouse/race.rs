//! The race against Morty (states 10-13: `12e0:0506`, `12e0:0564`, `2fcb:0325`,
//! `2fcb:0573`), for the ground buildings (`3dd6:0762`); the aircraft races are in
//! [`super::air`].
//!
//! Both vehicles follow a path (an `R` record of x, y, frame entries; negative frames are
//! commands). Each race frame (8 ticks) a vehicle's speed changes (`3dd6:0034`) and it
//! moves as many path entries as the whole part of its speed (`3dd6:00e0`). Its
//! acceleration and top speeds come from the parts on it (`3dd6:044e`). The first over the
//! finish line wins; when both finish in the same frame the faster one does.

use macroquad::prelude::*;
use tlc::{Palette, PaletteFragment, ResourceId};

use super::*;
use crate::anim::{Actor, Finish, TICKS_PER_FRAME};
use crate::sound::{scene_play, scene_playing, scene_stop, scene_stop_all, set_scene, Group, Music};

/// Per area (DS:0x4590): the background (its palette is the next record), the frame groups
/// and paths of the player's and Morty's vehicles, and the laps after the first.
const BACKGROUNDS: u16 = 0x399a;
const PLAYER_FRAMES: u16 = 0x39b8;
const MORTY_FRAMES: u16 = 0x39d6;
const PLAYER_PATHS: u16 = 0x39f4;
const MORTY_PATHS: u16 = 0x3a12;
const LAPS: u16 = 0x3a30;
/// Per building: the music, and how many of its ticks pass before the start.
const MUSIC: u16 = 0x3994;
const COUNTDOWN: u16 = 0x3a4e;
/// The race's palette fragment (colours 32-63: the paints).
const PALETTE: u16 = 0xf6;
/// The race sounds: 0 an engine starting, 1 running (buildings with engines), and those
/// the paths start and stop.
const SOUNDS: u16 = 0xf4;
const SOUND_PRIORITY: u8 = 10;
/// Ticks of the 145.65 Hz timer per race frame (`152c:0009(0, 8)`).
const RACE_FRAME: u32 = 8;

/// Per area (DS:0x3b34, 16.16): the top speed before any part.
const TOP_SPEED: u16 = 0x3b34;
/// Speed tables of four entries (16.16), by part variant.
const T_TOP_TURNS: u16 = 0x3a54;
const T_BODY: u16 = 0x3a64;
const T_ACCEL_A: u16 = 0x3a74;
const T_DRAG_A: u16 = 0x3a84;
const T_POWER: u16 = 0x3a94;
const T_GEAR: u16 = 0x3aa4;
const T_DRAG_B: u16 = 0x3ab4;
const T_ACCEL_B: u16 = 0x3ac4;
const T_RATIO: u16 = 0x3ad4;
const T_DRAG_C: u16 = 0x3ae4;
const T_ACCEL_C: u16 = 0x3af4;
const T_DRAG_D: u16 = 0x3b04;
const T_ACCEL_D: u16 = 0x3b14;
const T_DRAG_E: u16 = 0x3b24;

/// The board after the race (`2fcb:0000`): background and palette, its covers (x01).
const BOARD: u16 = 0x1076;
const BOARD_COVERS: u16 = 0x1078;
/// Its sounds, and the music when the player won or lost.
const BOARD_SOUNDS: u16 = 0x108f;
const WIN_MUSIC: u16 = 0x1089;
const LOSE_MUSIC: u16 = 0x108b;
/// Animations: the crowd, the flag of the level (0x107f + 2 x level), and the player and
/// Morty when the player won (or lost).
const CROWD: u16 = 0x107d;
const FLAGS: u16 = 0x107f;
const WIN_ANIMS: [u16; 2] = [0x1074, 0x1079];
const LOSE_ANIMS: [u16; 2] = [0x107b, 0x1072];
/// Bonus per race won (x 1000 points), counted up over 50 frames.
const BONUS: u16 = 0x1071;
const BONUS_FRAMES: u32 = 50;
/// The rank names and the scores that reach the next rank (`2bd4:0225`).
const RANK_NAMES: u16 = 0x1f7c;
const RANK_SCORES: u16 = 0x1f9c;
/// The rank message: rank, next score, end; or for the last rank its three parts.
const RANK_TEXT: u16 = 0x1070;
/// "Oops! Morty's vehicle was faster than yours!"
const HINT_LOST: u16 = 0x104f;
/// Morty's name, then "1st -" and "2nd -".
const NAMES: u16 = 0x243c;
/// The five signs: rerun, next level, workshop, Tech Center, exit (DS:0x22fe).
const SIGNS: u16 = 0x22fe;

pub(super) const RACES: u16 = 15;

struct Car {
    /// 1 the player, 2 Morty: their bit in the finish mask (DS:0xbb22).
    id: u8,
    path: Vec<(i16, i16, i16)>,
    index: usize,
    /// 16.16 path entries per frame.
    speed: i32,
    /// Phase 1 (curves, hills): a lower top speed (`+0x1c`).
    slow: bool,
    finished: bool,
    laps: u16,
    accel: i32,
    accel_slow: i32,
    top: i32,
    top_slow: i32,
    frames: ResourceId,
    /// The last place drawn: x, y and frame.
    at: (i16, i16, i16),
}

impl Car {
    fn new(id: u8, path: Vec<(i16, i16, i16)>, laps: u16, frames: ResourceId, stats: Stats) -> Self {
        let at = path.first().copied().unwrap_or((0, 0, 0));
        Car {
            id,
            path,
            index: 0,
            speed: 0,
            slow: false,
            finished: false,
            laps,
            accel: stats.accel,
            accel_slow: stats.accel_slow,
            top: stats.top,
            top_slow: stats.top_slow,
            frames,
            at,
        }
    }

    /// `3dd6:0034`: speeds up to the top speed of the phase; above the slow phase's top it
    /// loses 0.2 a frame.
    fn speed_up(&mut self) {
        if !self.slow {
            self.speed = (self.speed + self.accel).min(self.top);
        } else if self.speed > self.top_slow {
            self.speed -= 0x3333;
        } else {
            self.speed = (self.speed + self.accel_slow).min(self.top_slow);
        }
    }

    /// `3dd6:00e0`: moves one path entry, running the commands on the way. True at the
    /// finish line on the last lap.
    fn step(&mut self, mask: &mut u8) -> bool {
        for _ in 0..self.path.len() + 1 {
            self.index += 1;
            let Some(&(x, y, f)) = self.path.get(self.index) else {
                self.finished = true;
                *mask |= self.id;
                return true;
            };
            match f {
                // finish line: done on the last lap
                -2 => {
                    if self.laps == 0 {
                        self.finished = true;
                        *mask |= self.id;
                        return true;
                    }
                }
                // lap: back to the start
                -5 => {
                    self.laps = self.laps.saturating_sub(1);
                    self.index = 0;
                }
                -3 => self.slow = true,
                -4 => self.slow = false,
                -13 => scene_play(x.max(0) as usize, false, SOUND_PRIORITY),
                -14 => scene_stop(x.max(0) as usize),
                f if f >= 0 => {
                    self.at = (x, y, f);
                    return false;
                }
                _ => {}
            }
        }
        false
    }
}

/// A vehicle's acceleration and top speeds (16.16).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stats {
    accel: i32,
    accel_slow: i32,
    top: i32,
    top_slow: i32,
}

/// `3f50:0000`: a 16.16 value divided by the whole part of another, rounded.
fn fixed_div(a: i32, b: i32) -> i32 {
    let d = b >> 16;
    if d == 0 {
        return 0;
    }
    let (q, r) = (a / d, a % d);
    q + (r.abs() >= (d.abs() + 1) / 2) as i32 * a.signum() * d.signum()
}

/// `3dd6:044e`: the speeds of a vehicle with the given parts (kind, variant). `table(t, i)`
/// reads entry i of a speed table, `frames` is the frame count of the player's vehicle,
/// which the original leaves in a register the gear parts compare with.
fn stats(area: usize, parts: &[(u16, u16)], frames: usize, table: impl Fn(u16, usize) -> i32) -> Stats {
    let mut top = table(TOP_SPEED, area);
    let mut top_slow = top;
    let mut accel = 0i32;
    let (mut power, mut ratio) = (0i32, 0i32);
    let (mut gear_a, mut gear_b) = (usize::MAX, frames);
    for &(kind, v) in parts {
        let v = v as usize;
        match kind {
            0 => top -= table(T_BODY, v),
            1 | 0x35 => top -= table(T_DRAG_A, v),
            3 => top_slow = table(T_TOP_TURNS, v),
            4 | 0x34 => accel += table(T_ACCEL_B, v),
            5 => ratio = table(T_RATIO, v),
            6 | 0x39 => gear_a = v,
            8 => top -= table(T_DRAG_C, v),
            9 => {
                top -= table(T_DRAG_B, v);
                power = table(T_POWER, v);
            }
            0x30 => accel += table(T_ACCEL_C, v),
            0x32 => top -= table(T_DRAG_D, v),
            0x33 => {
                accel += table(T_ACCEL_D, v);
                top -= table(T_DRAG_E, v);
            }
            0x37 => {
                accel += table(T_ACCEL_A, v);
                top -= table(T_BODY, v);
            }
            0x3a => gear_b = v,
            _ => {}
        }
    }
    let mut accel_slow = 0;
    match area {
        // the downhill racer only rolls
        0 => accel = 0x4ccd,
        1..=4 => {
            if area == 2 || area == 4 {
                top_slow = top;
            }
            accel += fixed_div(power, ratio);
            accel_slow = accel;
        }
        10 => accel_slow = accel,
        11..=14 => {
            let gear = table(T_GEAR, gear_a.min(gear_b));
            if ratio != 0 {
                accel += fixed_div(gear, ratio);
            }
            accel_slow = accel;
        }
        _ => {}
    }
    Stats { accel, accel_slow, top, top_slow: top_slow.min(top) }
}

pub(super) fn path(assets: &Assets, id: u16) -> Vec<(i16, i16, i16)> {
    assets
        .res
        .get(ResourceId(id))
        .map(|r| {
            r.data
                .chunks_exact(6)
                .map(|c| (i16::from_le_bytes([c[0], c[1]]), i16::from_le_bytes([c[2], c[3]]), i16::from_le_bytes([c[4], c[5]])))
                .take_while(|e| e.2 != -1)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn apply_fragment(assets: &Assets, pal: &mut Palette, id: u16) {
    if let Ok(r) = assets.res.get(ResourceId(id)) {
        if r.kind == b'P' {
            if let Ok(f) = PaletteFragment::parse(&r.data) {
                pal.apply(&f);
            }
        } else {
            assets.apply_group_palette(pal, ResourceId(id));
        }
    }
}

fn actor(assets: &mut Assets, pal: &mut Palette, id: u16) -> Option<Actor> {
    let def = assets.anim(ResourceId(id))?;
    assets.apply_group_palette(pal, def.frames);
    let frames = assets.frame_indices(def.frames);
    let mut a = Actor::new(def, frames);
    a.set_sequence(0);
    Some(a)
}

fn ds_long(assets: &Assets, off: u16) -> i32 {
    assets.exe.ds_bytes(off, 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(0)
}

fn ds_str(assets: &Assets, off: u16) -> Vec<u8> {
    assets.exe.ds_bytes(off, 40).map(|b| b.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default()
}

/// A number with commas between thousands (`2bd4:024d`).
fn with_commas(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Board {
    /// The animations' current pictures and places.
    fn shown(b: &Board) -> Vec<(PicRef, Vec2)> {
        b.crowd
            .iter()
            .chain(b.flag.iter())
            .filter(|_| b.cheering)
            .chain(b.winner.iter())
            .filter(|a| !a.hidden && a.finish != Finish::Removed)
            .filter_map(|a| a.picture().map(|p| (p, vec2(a.pos.0 as f32, a.pos.1 as f32))))
            .collect()
    }
}

/// The race board and its animations (`2fcb:0325`).
struct Board {
    palette: Palette,
    crowd: Option<Actor>,
    flag: Option<Actor>,
    winner: Vec<Actor>,
    /// The crowd and flag started.
    cheering: bool,
    music: Music,
    bonus_frames: u32,
    bonus_step: u32,
    /// The animations ended; the music plays out.
    done: bool,
}

enum Stage {
    /// The music plays its opening (`3dd6:01ca`).
    Start,
    /// An engine starts (building 1, levels after the first).
    Engine,
    Running,
    Board(Board),
    /// The signs wait for a click (`2fcb:0573`).
    Signs,
    /// After the fifteenth race won: the ending instead of the signs (main state 15).
    Ending(Box<super::ending::Ending>),
}

pub(super) struct Race {
    area: usize,
    background: u16,
    palette: Palette,
    /// The player's vehicle in its colour: 0xc1-0xc5 become 0x20 + 5 x colour + 0..4.
    player_palette: Palette,
    /// Player, Morty (ground races).
    cars: Vec<Car>,
    air: Option<super::air::Air>,
    music: Music,
    stage: Stage,
    finish: u8,
    layers: usize,
    ticks: u32,
    won: bool,
    /// Reran after the board (DS:0x455e): no bonus and no board animation.
    rerun: bool,
    /// The covers over the signs that do not apply: next level, workshop, Tech Center.
    next_level: bool,
    workshop: bool,
    all_won: bool,
    /// DS:0x16be reached 15 with this race: the board leads to the ending (`3f56:092d`).
    ends_game: bool,
    board_palette: Option<Palette>,
    /// The board's animations as they ended, still shown with the signs (their last
    /// frames stay on the screen in the original).
    board_still: Vec<(PicRef, Vec2)>,
    text: crate::text::Text,
}

/// What the signs after a race lead to.
pub(super) enum Sign {
    Rerun,
    NextLevel,
    Workshop,
    TechCenter,
    Exit,
}

impl Warehouse {
    /// The parts on the vehicle, by part number (`12e0:0506`, the list at DS:0x6616).
    fn vehicle_parts(&self) -> Vec<(u16, u16)> {
        (0..self.part_defs.len() as u16)
            .filter(|&p| self.part_flags.get(p as usize).is_some_and(|f| f & 0x8000 != 0))
            .filter_map(|p| self.part_defs.get(p as usize).map(|d| (d.kind, d.variant)))
            .collect()
    }

    /// DS:0x16c0: the vehicle's colour, the paint or its body's own.
    fn vehicle_color(&self) -> u8 {
        if let Some(p) = self.paint {
            return p as u8;
        }
        (0..4u16)
            .find(|&p| self.part_flags.get(p as usize).is_some_and(|f| f & 0x8000 != 0))
            .and_then(|p| self.part_defs.get(p as usize))
            .map(|d| d.color)
            .unwrap_or(0)
    }

    /// The race palette with the player's vehicle in its colour: 0xc1-0xc5 become
    /// 0x20 + 5 x colour + 0..4 (`1473:077e` on its frames).
    fn recoloured(&self, palette: &Palette) -> Palette {
        let mut p = palette.clone();
        let color = self.vehicle_color() as usize;
        for i in 0..5 {
            if let Some(&c) = palette.colors.get(0x20 + 5 * color + i) {
                p.colors[0xc1 + i] = c;
            }
        }
        p
    }

    /// The race door with a complete vehicle (`2dee:12fa`, states 8, 10, 11).
    pub(super) fn start_race(&mut self, assets: &mut Assets, rerun: bool) {
        // 2fcb:0640: the level is over, nothing to resume (saved by 2b5a:01ea)
        self.level_finished();
        self.save_request = true;
        self.drop_waiting_hints();
        let area = self.level;
        let building = area / 5;
        let word = |assets: &Assets, t: u16, i: usize| assets.exe.ds_word(t + 2 * i as u16).unwrap_or(0);
        let background = word(assets, BACKGROUNDS, area);
        // 2dee:055d: DS:0x5c10[area], shown on the Technology Center's map
        self.area_colors[area] = self.vehicle_color();
        if let Some(m) = self.music.as_mut() {
            m.leave_station();
        }
        let mut palette = self.station_palette().unwrap_or_else(|| self.palette.clone());
        let morty: Vec<(u16, u16)> =
            self.morty_parts.iter().filter_map(|&p| self.part_defs.get(p as usize).map(|d| (d.kind, d.variant))).collect();
        if background == 0 {
            // building 2: 3e77:0a23
            apply_fragment(assets, &mut palette, super::air::PALETTE);
            apply_fragment(assets, &mut palette, PALETTE);
            let air = super::air::Air::new(assets, area % 5, &self.vehicle_parts(), &morty, &mut palette);
            let player_palette = self.recoloured(&palette);
            let music = Music::load(assets, super::air::MUSIC);
            music.layers(1);
            music.play(true);
            set_scene(Some(Group::load(assets, super::air::SOUNDS)));
            self.race = Some(Race {
                area,
                background,
                palette,
                player_palette,
                cars: Vec::new(),
                air: Some(air),
                music,
                stage: Stage::Start,
                finish: 0,
                layers: 1,
                ticks: 0,
                won: false,
                rerun,
                next_level: false,
                workshop: false,
                all_won: false,
                ends_game: false,
                board_palette: None,
                board_still: Vec::new(),
                text: crate::text::Text::load(assets),
            });
            return;
        }
        apply_fragment(assets, &mut palette, background + 1);
        apply_fragment(assets, &mut palette, PALETTE);
        let (player_frames, morty_frames) = (word(assets, PLAYER_FRAMES, area), word(assets, MORTY_FRAMES, area));
        assets.apply_group_palette(&mut palette, ResourceId(player_frames));
        assets.apply_group_palette(&mut palette, ResourceId(morty_frames));
        let player_palette = self.recoloured(&palette);
        let frames = assets.frame_indices(ResourceId(player_frames)).len();
        let table = |t: u16, i: usize| ds_long(assets, t + 4 * i as u16);
        let mine = stats(area, &self.vehicle_parts(), frames, table);
        let theirs = stats(area, &morty, frames, table);
        let laps = word(assets, LAPS, area);
        let cars = vec![
            Car::new(1, path(assets, word(assets, PLAYER_PATHS, area)), laps, ResourceId(player_frames), mine),
            Car::new(2, path(assets, word(assets, MORTY_PATHS, area)), laps, ResourceId(morty_frames), theirs),
        ];
        let music = Music::load(assets, word(assets, MUSIC, building));
        music.layers(1);
        music.play(true);
        set_scene(Some(Group::load(assets, SOUNDS)));
        self.race = Some(Race {
            area,
            background,
            palette,
            player_palette,
            cars,
            air: None,
            music,
            stage: Stage::Start,
            finish: 0,
            layers: 1,
            ticks: 0,
            won: false,
            rerun,
            next_level: false,
            workshop: false,
            all_won: false,
            ends_game: false,
            board_palette: None,
            board_still: Vec::new(),
            text: crate::text::Text::load(assets),
        });
    }

    /// For captures: the player in the tube station with every part, the vehicle built
    /// from the best (or, with `worst`, the first) part of each needed kind, racing.
    pub fn debug_race(&mut self, assets: &mut Assets, worst: bool) {
        self.debug_vehicle(assets, worst);
        self.start_race(assets, false);
    }

    /// Opens the tube station with a vehicle built from the best (or worst) part of each
    /// kind (testing).
    pub fn debug_vehicle(&mut self, assets: &mut Assets, worst: bool) {
        self.give_parts(self.part_defs.len());
        self.station_return = Some(self.room);
        self.enter_room(assets, TUBE_STATION);
        self.open_station(assets);
        let mut kinds: Vec<u16> = self.part_defs.iter().filter(|d| d.needed).map(|d| d.kind).collect();
        kinds.dedup();
        for kind in kinds {
            let mut of_kind = (0..self.part_defs.len()).filter(|&p| self.part_defs[p].kind == kind);
            let pick = if worst { of_kind.next() } else { of_kind.max_by_key(|&p| self.part_defs[p].variant) };
            if let Some(p) = pick {
                self.part_flags[p] |= 0x8000;
                self.parts_on_vehicle += 1;
            }
        }
    }

    pub(super) fn in_race(&self) -> bool {
        self.race.is_some()
    }

    /// One game frame (4 ticks) of the race screens.
    pub(super) fn race_frame(&mut self, assets: &mut Assets) {
        let Some(race) = self.race.as_mut() else { return };
        race.ticks += TICKS_PER_FRAME;
        match &mut race.stage {
            Stage::Start if race.air.is_some() => {
                if race.ticks >= super::air::START_WAIT {
                    race.stage = Stage::Running;
                    race.ticks = 0;
                }
            }
            Stage::Start => {
                let building = race.area / 5;
                let wait = assets.exe.ds_word(COUNTDOWN + 2 * building as u16).unwrap_or(300);
                // the driver runs on the same 145.65 Hz clock; a music that loops its
                // section early is caught by the frame count
                if race.music.ticks() >= wait || race.ticks >= wait as u32 {
                    // 3dd6:01ca: building 1 after its first level starts an engine
                    if building == 0 && race.area % 5 > 0 {
                        scene_play(0, false, SOUND_PRIORITY);
                        scene_play(1, true, SOUND_PRIORITY);
                        race.stage = Stage::Engine;
                    } else {
                        race.stage = Stage::Running;
                    }
                    race.ticks = 0;
                }
            }
            Stage::Engine => {
                if !scene_playing(0) {
                    race.stage = Stage::Running;
                    race.ticks = 0;
                }
            }
            Stage::Running => {
                if race.ticks < RACE_FRAME {
                    return;
                }
                race.ticks -= RACE_FRAME;
                if let Some(air) = race.air.as_mut() {
                    race.music.layers(air.layers);
                    if let Some(won) = air.frame() {
                        race.won = won;
                        self.race_over(assets);
                    }
                    return;
                }
                race.music.layers(race.layers);
                let mut mask = race.finish;
                for car in race.cars.iter_mut() {
                    car.speed_up();
                }
                for car in race.cars.iter_mut().filter(|c| !c.finished) {
                    for _ in 0..(car.speed >> 16).max(0) {
                        if car.step(&mut mask) {
                            break;
                        }
                    }
                }
                race.finish = mask;
                // DS:0x3994's mute lists: 2 while the player leads, 3 behind
                race.layers = if race.cars[0].index < race.cars[1].index { 3 } else { 2 };
                if mask != 0 {
                    race.won = match mask {
                        1 => true,
                        2 => false,
                        _ => race.cars[0].speed >= race.cars[1].speed,
                    };
                    self.race_over(assets);
                }
            }
            Stage::Board(board) => {
                let mut rng = Rng::new(race.ticks | 1);
                for a in board.winner.iter_mut().chain(board.crowd.iter_mut()).chain(board.flag.iter_mut()) {
                    a.tick(&mut rng);
                }
                if board.bonus_frames > 0 {
                    board.bonus_frames -= 1;
                    self.score += board.bonus_step;
                }
                let first_done = board.winner.first().is_none_or(|a| a.finish != Finish::Running);
                if first_done && !board.cheering {
                    board.cheering = true;
                    for a in board.crowd.iter_mut().chain(board.flag.iter_mut()) {
                        a.set_sequence(0);
                    }
                }
                if board.cheering && board.crowd.as_ref().is_none_or(|a| a.finish != Finish::Running) {
                    board.done = true;
                }
                if board.done && !board.music.playing() {
                    self.board_over(assets);
                }
            }
            Stage::Signs if race.ends_game => {
                let pal = race.board_palette.clone().unwrap_or_else(|| race.palette.clone());
                race.music.stop();
                race.stage = Stage::Ending(Box::new(super::ending::Ending::new(assets, pal)));
            }
            Stage::Signs => {}
            Stage::Ending(e) => {
                e.tick(assets, TICKS_PER_FRAME);
                // 198d:02a5: a key or a click after the last frame; then the game is saved
                // and the program ends
                if e.finished() && (get_last_key_pressed().is_some() || is_mouse_button_pressed(MouseButton::Left)) {
                    self.game_over = true;
                }
            }
        }
    }

    /// The ending's frames are on the screen (no status bar under them).
    pub(super) fn in_ending(&self) -> bool {
        self.race.as_ref().is_some_and(|r| matches!(&r.stage, Stage::Ending(e) if e.started()))
    }

    /// `3dd6:01ca`'s end and `12e0:0564`: who won, the board.
    fn race_over(&mut self, assets: &mut Assets) {
        let Some(race) = self.race.as_mut() else { return };
        scene_stop_all();
        race.music.stop();
        let building = race.area / 5;
        if race.won && !race.rerun {
            self.races_won += 1;
            self.best[building] = self.best[building].max((race.area % 5) as i8);
        }
        let race = self.race.as_mut().unwrap();
        race.next_level = race.won && self.best[building] < 4 && self.races_won < RACES;
        race.workshop = !race.won;
        race.all_won = race.won && self.races_won >= RACES;
        // 2fcb:0325 returns 0xf instead of the signs' 0xd when DS:0x16be is 15 after the
        // race (a rerun goes through 2fcb:0315, which does not look)
        race.ends_game = !race.rerun && self.races_won == RACES;
        let mut pal = race.palette.clone();
        apply_fragment(assets, &mut pal, BOARD + 1);
        assets.apply_group_palette(&mut pal, ResourceId(BOARD_COVERS));
        if race.rerun {
            // 2fcb:0315: the board alone
            race.board_palette = Some(pal);
            race.stage = Stage::Signs;
            return;
        }
        set_scene(Some(Group::load(assets, BOARD_SOUNDS)));
        let level = (race.area % 5) as u16;
        let crowd = actor(assets, &mut pal, CROWD);
        let flag = actor(assets, &mut pal, FLAGS + 2 * level);
        let anims = if race.won { WIN_ANIMS } else { LOSE_ANIMS };
        let winner: Vec<Actor> = anims.iter().filter_map(|&id| actor(assets, &mut pal, id)).collect();
        let music = Music::load(assets, if race.won { WIN_MUSIC } else { LOSE_MUSIC });
        music.play(false);
        let (mut bonus_frames, mut bonus_step) = (0, 0);
        if race.won {
            let table = assets.res.get(ResourceId(BONUS)).map(|r| r.data.clone()).unwrap_or_default();
            let k = self.races_won.saturating_sub(1) as usize * 2;
            let n = table.get(k..k + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0) as u32;
            bonus_frames = BONUS_FRAMES;
            bonus_step = n * 1000 / BONUS_FRAMES;
        }
        let race = self.race.as_mut().unwrap();
        race.board_palette = Some(pal.clone());
        race.stage = Stage::Board(Board {
            palette: pal,
            crowd,
            flag,
            winner,
            cheering: false,
            music,
            bonus_frames,
            bonus_step,
            done: false,
        });
    }

    /// The board's music ended: the rank message or help, then the signs.
    fn board_over(&mut self, assets: &mut Assets) {
        self.save_request = true;
        let Some(race) = self.race.as_mut() else { return };
        if let Stage::Board(b) = &race.stage {
            race.board_still = Board::shown(b);
        }
        race.stage = Stage::Signs;
        if race.won {
            self.rank_message(assets);
        } else {
            self.hint(assets, HINT_LOST);
        }
    }

    /// `2fcb:01dd`: "Congratulations! You won the race and have reached the rank of ..."
    fn rank_message(&mut self, assets: &Assets) {
        let rank = (0..7u16).find(|&i| (self.score as i64) < ds_long(assets, RANK_SCORES + 4 * i) as i64).unwrap_or(7) as usize;
        if rank >= 7 {
            return;
        }
        let Some(subs) = assets.res.get(ResourceId(RANK_TEXT)).ok().and_then(|r| r.group().ok()) else { return };
        // the pieces switch the colour for the rank and the score with 0xff 3 c 0xff codes,
        // which the box draws
        let part = |i: usize| -> Vec<u8> { subs.get(i).map(|r| r.data.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default() };
        let name_ptr = assets.exe.ds_word(RANK_NAMES + 4 * rank as u16).unwrap_or(0);
        let name = ds_str(assets, name_ptr);
        let next = ds_long(assets, RANK_SCORES + 4 * rank as u16).max(0) as u32;
        let first = if rank == 6 { 3 } else { 0 };
        let mut body = part(first);
        body.extend(name);
        body.extend(part(first + 1));
        if rank != 6 {
            body.extend(with_commas(next).bytes());
        }
        body.extend(part(first + 2));
        self.messages.push(super::Message::Text { title: Vec::new(), body });
    }

    /// A click on the board's signs (`2fcb:0573`).
    pub(super) fn race_mouse(&mut self, assets: &mut Assets, at: Vec2, pressed: bool) {
        let Some(race) = self.race.as_ref() else { return };
        if !pressed || !matches!(race.stage, Stage::Signs) {
            return;
        }
        let sign = (0..5u16).find_map(|i| {
            let w = |k: u16| assets.exe.ds_word(SIGNS + 0x16 * i + 2 * k).unwrap_or(0) as f32;
            Rect::new(w(1), w(2), w(3), w(4)).contains(at).then_some(i)
        });
        let sign = match sign {
            Some(0) if !race.all_won => Sign::Rerun,
            Some(1) if race.next_level => Sign::NextLevel,
            Some(2) if race.workshop => Sign::Workshop,
            Some(3) if !race.all_won => Sign::TechCenter,
            Some(4) => Sign::Exit,
            _ => return,
        };
        self.race_sign(assets, sign);
    }

    fn race_sign(&mut self, assets: &mut Assets, sign: Sign) {
        match sign {
            Sign::Rerun => {
                self.race = None;
                self.start_race(assets, true);
            }
            Sign::NextLevel => {
                // 12e0:0820: the level after the best one won in the building
                let building = self.level / 5;
                let next = building * 5 + (self.best[building] + 1).clamp(0, 4) as usize;
                self.race = None;
                self.set(assets, next, 1);
                self.spawn_player();
                self.start_music(assets);
            }
            Sign::Workshop => {
                // 12e0:096a: back to the tube station
                self.race = None;
                self.room_music(assets);
                self.status.redraw();
            }
            Sign::TechCenter => self.open_tech(assets),
            Sign::Exit => self.exit_request = true,
        }
    }

    /// The race's palette, for the status bar under it.
    pub(super) fn race_palette(&self) -> Option<Palette> {
        let race = self.race.as_ref()?;
        Some(race.board_palette.clone().unwrap_or_else(|| race.palette.clone()))
    }

    pub(super) fn draw_race(&mut self, assets: &mut Assets, scr: &Screen) {
        if let Some(Stage::Ending(e)) = self.race.as_mut().map(|r| &mut r.stage) {
            if e.started() {
                e.draw(scr);
                return;
            }
        }
        let Some(race) = self.race.as_ref() else { return };
        if race.board_palette.is_some() {
            self.draw_board(assets, scr);
            return;
        }
        let pal = race.palette.clone();
        if let Some(air) = race.air.as_ref() {
            air.draw(assets, scr, &pal, &race.player_palette);
            return;
        }
        if let Some(s) = assets.sprite(PicRef::top(race.background), &pal) {
            scr.draw(&s, vec2(0.0, 0.0));
        }
        // 3dd6:01ca adds Morty first: the player's vehicle is drawn over his
        for (car, pal) in [(&race.cars[1], &race.palette), (&race.cars[0], &race.player_palette)] {
            let (x, y, f) = car.at;
            let frames = assets.frame_indices(car.frames);
            let Some(&sub) = frames.get(f.max(0) as usize) else { continue };
            if let Some(s) = assets.sprite(PicRef::sub(car.frames.0, sub as u16), pal) {
                scr.draw(&s, vec2(x as f32, y as f32));
            }
        }
    }

    /// `2fcb:0000`: the board, the covers over the signs that do not apply, and the names.
    fn draw_board(&mut self, assets: &mut Assets, scr: &Screen) {
        let Some(race) = self.race.as_mut() else { return };
        let pal = match &race.stage {
            Stage::Board(b) => b.palette.clone(),
            _ => race.board_palette.clone().unwrap_or_else(|| race.palette.clone()),
        };
        if let Some(s) = assets.sprite(PicRef::top(BOARD), &pal) {
            scr.draw(&s, vec2(0.0, 0.0));
        }
        let covers = assets.frame_indices(ResourceId(BOARD_COVERS));
        let cover = |assets: &mut Assets, i: usize, x: f32, y: f32| {
            if let Some(s) = covers.get(i).and_then(|&f| assets.sprite(PicRef::sub(BOARD_COVERS, f as u16), &pal)) {
                scr.draw(&s, vec2(x, y));
            }
        };
        if !race.next_level {
            cover(assets, 0, 75.0, 73.0);
            cover(assets, 2, 79.0, 58.0);
        }
        if !race.workshop {
            cover(assets, 0, 139.0, 73.0);
            cover(assets, 3, 143.0, 58.0);
        }
        if race.all_won {
            cover(assets, 0, 203.0, 73.0);
            cover(assets, 4, 207.0, 58.0);
            cover(assets, 1, 5.0, 82.0);
        }
        let shown = match &race.stage {
            Stage::Board(b) => Board::shown(b),
            Stage::Signs => race.board_still.clone(),
            _ => Vec::new(),
        };
        {
            for (p, at) in shown {
                if let Some(s) = assets.sprite(p, &pal) {
                    scr.draw(&s, at);
                }
            }
        }
        let color = |i: u8| {
            let c = pal.colors[i as usize];
            Color::from_rgba(c[0], c[1], c[2], 255)
        };
        let text = &mut race.text;
        let hd = assets.use_hd;
        let morty = ds_str(assets, NAMES);
        let me = self.player_name.as_bytes().to_vec();
        let (first, second) = if race.won { (me, morty) } else { (morty, me) };
        text.draw_line(scr, hd, 0, 5.0, 32.0, b"1st -", color(0xf), None);
        text.draw_line(scr, hd, 0, 5.0, 41.0, b"2nd -", color(0xf), None);
        text.draw_line(scr, hd, 0, 40.0, 32.0, &first, color(2), None);
        text.draw_line(scr, hd, 0, 40.0, 41.0, &second, color(4), None);
    }
}

impl Race {
    /// The race music and sounds stop (leaving for the Technology Center).
    pub(super) fn stop_music(&self) {
        self.music.stop();
        scene_stop_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(v: f64) -> i32 {
        (v * 65536.0).round() as i32
    }

    #[test]
    fn downhill_racer_rolls() {
        // area 0: 6.0 less 1.8 for body 0 and 0.6 for wheels 0
        let table = |t: u16, i: usize| match t {
            TOP_SPEED => fx(6.0),
            T_BODY => [fx(1.8), fx(1.2), fx(0.6), 0][i],
            T_DRAG_A => [fx(0.6), fx(0.4), fx(0.2), 0][i],
            _ => 0,
        };
        let s = stats(0, &[(0, 0), (1, 0), (2, 0)], 5, table);
        assert_eq!(s.accel, 0x4ccd);
        assert_eq!(s.top, fx(6.0) - fx(1.8) - fx(0.6));
        assert_eq!(s.top_slow, s.top);
    }

    #[test]
    fn fixed_division_rounds() {
        assert_eq!(fixed_div(fx(1.2), fx(4.0)), fx(0.3));
        assert_eq!(fixed_div(fx(1.0), 0), 0);
    }

    #[test]
    fn finish_on_last_lap() {
        let path = vec![(0, 0, 0), (1, 0, 0), (0, 0, -2), (2, 0, 0), (0, 0, -5)];
        let mut car = Car::new(1, path, 1, ResourceId(0), Stats::default());
        let _ = &car.frames;
        let mut mask = 0;
        assert!(!car.step(&mut mask));
        assert!(!car.step(&mut mask)); // past the line on the first lap
        assert_eq!(car.at.0, 2);
        assert!(!car.step(&mut mask)); // lap: back to entry 1
        assert_eq!(car.at.0, 1);
        assert!(car.step(&mut mask));
        assert_eq!(mask, 1);
    }
}

