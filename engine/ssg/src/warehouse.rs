//! The warehouse (game states 6/7): rooms of the building, read from the area maps, and
//! the player walking through them.
//!
//! Rooms come in two views. Six-floor rooms (flag bit 0) use the small player (frames
//! 1032, script 1034); three-floor rooms use the large one (frames 1031, script 1033).
//! Floors start at y 9 and are 26 or 52 pixels apart.
//!
//! Handled: walking, running, turning, jumping, crouching, walls, side doors between
//! rooms, holes (within a room and down into another room) and walking into puzzle doors
//! (the puzzle itself is not there yet, so the player walks back out). Not yet: chimps,
//! parts, vents, trampolines, pipes, sound, animated room objects.

use std::rc::Rc;

use macroquad::prelude::*;
use tlc::{
    area::{Room, StaticObject},
    Area, Eseq, Palette, ResourceId,
};

use crate::anim::FRAME_SECONDS;
use crate::assets::{Assets, PicRef};
use crate::player::{st, Event, Input, Player};
use crate::screen::Screen;

/// Area map of each building level (DS:0x9e8 lists 0347-034f for levels 1-9).
pub const AREA_IDS: [u16; 9] = [0x347, 0x348, 0x349, 0x34a, 0x34b, 0x34c, 0x34d, 0x34e, 0x34f];

const FLOOR_TOP: i32 = 9;

/// Room object collision flags (Win32 notes).
mod coll {
    pub const HOLE: u16 = 0x1;
    pub const HOLE_TO_ROOM: u16 = 0x2;
    pub const OPEN_DOOR: u16 = 0x4;
    pub const CLOSED_DOOR: u16 = 0x8;
    pub const DOOR_LEFT: u16 = 0x10;
    pub const DOOR_RIGHT: u16 = 0x20;
}

/// How far from a puzzle door's centre Up still enters it.
const DOOR_REACH: i32 = 8;

/// Half the width of the player's collision box.
const HALF_BODY: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewKind {
    Large,
    Small,
}

struct View {
    kind: ViewKind,
    frames: ResourceId,
    script: Rc<Eseq>,
}

impl ViewKind {
    fn of(room: &Room) -> Self {
        if room.flags & 1 != 0 {
            ViewKind::Small
        } else {
            ViewKind::Large
        }
    }
    fn floor_height(self) -> i32 {
        match self {
            ViewKind::Large => 52,
            ViewKind::Small => 26,
        }
    }
    /// Player y on a floor, below the floor's top (from the scripts' SET_Y/MOVE_DY pairs).
    fn foot(self) -> i32 {
        match self {
            ViewKind::Large => 14,
            ViewKind::Small => 5,
        }
    }
    fn floor_y(self, floor: i32) -> i32 {
        FLOOR_TOP + floor * self.floor_height() + self.foot()
    }
    fn floor_of_y(self, y: i32) -> i32 {
        ((y - FLOOR_TOP - self.foot() + self.floor_height() / 2).div_euclid(self.floor_height())).max(0)
    }
    /// Floor of a room rectangle (collision boxes start at or just above the floor top).
    fn floor_of_rect(self, y: i16) -> i32 {
        ((y as i32 - FLOOR_TOP + 12).div_euclid(self.floor_height())).max(0)
    }
}

/// What the next script transition leads to.
#[derive(Clone, Copy, Debug)]
enum Pending {
    Door { room: usize, through_left: bool },
    Hole { room: usize },
    Puzzle { open: bool },
}

pub struct Warehouse {
    pub level: usize,
    pub room: usize,
    area: Option<Rc<Area>>,
    palette: Palette,
    views: Vec<View>,
    pub player: Option<Player>,
    pending: Option<Pending>,
    clock: f64,
    /// A notice shown over the room, with the game frames left to show it.
    pub message: Option<(String, u32)>,
}

impl Warehouse {
    pub fn new(assets: &mut Assets, level: usize, room: usize) -> Self {
        let mut views = Vec::new();
        for (kind, frames, script) in [(ViewKind::Large, 0x1031, 0x1033), (ViewKind::Small, 0x1032, 0x1034)] {
            if let Some(e) = assets.res.get(ResourceId(script)).ok().and_then(|r| Eseq::parse(&r.data).ok()) {
                views.push(View { kind, frames: ResourceId(frames), script: Rc::new(e) });
            }
        }
        let mut w = Warehouse {
            level,
            room,
            area: None,
            palette: assets.base_palette.clone(),
            views,
            player: None,
            pending: None,
            clock: 0.0,
            message: None,
        };
        w.load(assets);
        w
    }

    fn load(&mut self, assets: &mut Assets) {
        self.area = assets
            .res
            .get(ResourceId(AREA_IDS[self.level]))
            .ok()
            .and_then(|r| Area::parse(&r.data).ok())
            .map(Rc::new);
        let n = self.room_count();
        self.room = self.room.min(n.saturating_sub(1));
        self.palette = self.room_palette(assets);
    }

    pub fn room_count(&self) -> usize {
        self.area.as_ref().map(|a| a.rooms.len()).unwrap_or(0)
    }

    fn current(&self) -> Option<&Room> {
        self.area.as_ref()?.rooms.get(self.room)
    }

    fn view(&self) -> Option<&View> {
        let kind = ViewKind::of(self.current()?);
        self.views.iter().find(|v| v.kind == kind)
    }

    /// The original applies the palette fragments of every group as it loads it.
    fn room_palette(&self, assets: &Assets) -> Palette {
        let mut p = assets.base_palette.clone();
        if let Some(view) = self.view() {
            // The player's sprite group carries its own palette record (colours 64-95).
            assets.apply_group_palette(&mut p, view.frames);
        }
        if let Some(room) = self.current() {
            for id in room.statics.iter().map(|s| s.sprite).chain(room.animated.iter().map(|a| a.sprite)) {
                assets.apply_group_palette(&mut p, id);
            }
        }
        p
    }

    /// Shows another room or level without a player (the room browser).
    pub fn set(&mut self, assets: &mut Assets, level: usize, room: usize) {
        let level_changed = level != self.level;
        self.level = level.min(AREA_IDS.len() - 1);
        self.room = room;
        if level_changed {
            self.load(assets);
        } else {
            self.room = self.room.min(self.room_count().saturating_sub(1));
            self.palette = self.room_palette(assets);
        }
        self.player = None;
        self.pending = None;
    }

    fn enter_room(&mut self, assets: &mut Assets, room: usize) {
        if room < self.room_count() {
            self.room = room;
            self.palette = self.room_palette(assets);
        }
    }

    /// Puts the player in the current room: out of its open (exit) door if it has one,
    /// otherwise standing on the bottom floor.
    pub fn spawn_player(&mut self) {
        let Some(room) = self.current().cloned() else { return };
        let Some(view) = self.view() else { return };
        let (kind, script) = (view.kind, view.script.clone());
        let door = room.statics.iter().find(|s| s.coll_flags & coll::OPEN_DOOR != 0);
        let floors = 156 / kind.floor_height();
        let (x, floor, state) = match door {
            Some(d) => {
                let w = script.size(42).0;
                (d.coll.x as i32 + d.coll.w as i32 / 2 - w / 2 - 4, kind.floor_of_rect(d.coll.y), st::OUT_OF_OPEN_DOOR)
            }
            None => (150, floors - 1, st::FORWARD),
        };
        self.player = Some(Player::new(script, x, kind.floor_y(floor), state));
        self.pending = None;
    }

    /// Moves the player onto a floor at a given x, standing (for tests and captures).
    pub fn place_player(&mut self, floor: i32, x: i32) {
        let Some(kind) = self.view().map(|v| v.kind) else { return };
        if let Some(p) = self.player.as_mut() {
            p.x = x;
            p.y = kind.floor_y(floor);
            p.set(st::FORWARD);
        }
    }

    /// Advances the game by real time `dt`, in original game frames.
    pub fn update(&mut self, assets: &mut Assets, input: Input, dt: f64) {
        self.clock += dt;
        let mut steps = 0;
        while self.clock >= FRAME_SECONDS && steps < 8 {
            self.clock -= FRAME_SECONDS;
            steps += 1;
            self.game_frame(assets, input);
        }
    }

    fn game_frame(&mut self, assets: &mut Assets, input: Input) {
        if let Some((_, left)) = self.message.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.message = None;
            }
        }
        let Some(room) = self.current().cloned() else { return };
        let Some(kind) = self.view().map(|v| v.kind) else { return };
        let Some(mut p) = self.player.take() else { return };
        self.player_frame(assets, &room, kind, &mut p, input);
        if let Some(v) = self.view() {
            if !Rc::ptr_eq(&v.script, &p.script) {
                p.script = v.script.clone();
            }
        }
        self.player = Some(p);
    }

    fn player_frame(&mut self, assets: &mut Assets, room: &Room, kind: ViewKind, p: &mut Player, input: Input) {
        if p.is_standing() && input.up {
            let floor = kind.floor_of_y(p.y);
            let cx = p.center_x();
            if let Some(d) = room.statics.iter().find(|s| {
                s.coll_flags & (coll::OPEN_DOOR | coll::CLOSED_DOOR) != 0
                    && kind.floor_of_rect(s.coll.y) == floor
                    && (cx - (s.coll.x as i32 + s.coll.w as i32 / 2)).abs() <= DOOR_REACH
            }) {
                let open = d.coll_flags & coll::OPEN_DOOR != 0;
                p.x = d.coll.x as i32 + d.coll.w as i32 / 2 - p.width() / 2;
                p.set(if open { st::INTO_OPEN_DOOR } else { st::INTO_CLOSED_DOOR });
                self.pending = Some(Pending::Puzzle { open });
            }
        }
        p.control(input);

        let event = p.step();
        let floor = kind.floor_of_y(p.y);
        let cx = p.center_x();
        let on_floor = |s: &StaticObject| kind.floor_of_rect(s.coll.y) == floor;

        if p.is_walking() || p.is_jumping() {
            // Walls of this floor.
            let blocked = room.obstacles.iter().any(|o| {
                o.level as i32 == floor && cx + HALF_BODY > o.b as i32 && cx - HALF_BODY < (o.b + o.d) as i32
            });
            if blocked && p.last_dx != 0 {
                p.x -= p.last_dx;
                if p.is_walking() {
                    p.set(if p.facing_left() { st::FACE_L } else { st::FACE_R });
                }
            }
        }
        if p.is_walking() {
            let left = p.facing_left();
            let want = if left { coll::DOOR_LEFT } else { coll::DOOR_RIGHT };
            if let Some(d) = room.statics.iter().find(|s| {
                s.coll_flags & want != 0
                    && on_floor(s)
                    && if left { cx - HALF_BODY < (s.coll.x + s.coll.w) as i32 } else { cx + HALF_BODY > s.coll.x as i32 }
            }) {
                p.set(if left { st::DOOR_L } else { st::DOOR_R });
                self.pending = Some(Pending::Door { room: (d.target & 0xf) as usize, through_left: left });
            }
        }
        // In six-floor rooms the objects flagged as holes sit under vents; those are not
        // handled yet, so holes only apply to three-floor rooms.
        if kind == ViewKind::Large && (p.is_walking() || p.is_standing() || matches!(p.state, st::STOP_L | st::STOP_R)) {
            if let Some(h) = room.statics.iter().find(|s| {
                s.coll_flags & (coll::HOLE | coll::HOLE_TO_ROOM) != 0
                    && on_floor(s)
                    && cx >= s.coll.x as i32 + 2
                    && cx <= (s.coll.x + s.coll.w) as i32 - 2
            }) {
                p.hole_cx = Some(h.coll.x as i32 + h.coll.w as i32 / 2);
                let left = p.facing_left();
                if h.coll_flags & coll::HOLE_TO_ROOM != 0 && kind == ViewKind::Large {
                    p.set(if left { st::FALL_OUT_L } else { st::FALL_OUT_R });
                    self.pending = Some(Pending::Hole { room: (h.target & 0xf) as usize });
                } else {
                    p.set(if left { st::FALL_L } else { st::FALL_R });
                }
            }
        }

        if event == Some(Event::Transition) {
            let left = p.facing_left();
            match self.pending.take() {
                Some(Pending::Door { room, through_left }) => {
                    self.enter_room(assets, room);
                    p.set(if through_left { st::FROM_DOOR_R } else { st::FROM_DOOR_L });
                }
                Some(Pending::Hole { room }) => {
                    self.enter_room(assets, room);
                    p.set(if left { st::FALL_IN_L } else { st::FALL_IN_R });
                }
                Some(Pending::Puzzle { open }) => {
                    self.message = Some(("Puzzles are not implemented yet.".into(), 3 * 36));
                    p.set(if open { st::OUT_OF_OPEN_DOOR } else { st::OUT_OF_CLOSED_DOOR });
                }
                None => p.set(st::FORWARD),
            }
        }
    }

    fn picture(assets: &mut Assets, id: ResourceId) -> Option<PicRef> {
        let rec = assets.res.get(id).ok()?;
        if rec.kind == b'G' {
            return Some(PicRef { id, sub: None });
        }
        let frames = assets.frame_indices(id);
        frames.first().map(|&s| PicRef { id, sub: Some(s as u16) })
    }

    pub fn draw(&self, assets: &mut Assets, scr: &Screen) {
        let Some(room) = self.current().cloned() else { return };
        let pal = self.palette.clone();
        let items = room
            .statics
            .iter()
            .map(|s| (s.sprite, s.gfx, s.flags))
            .chain(room.animated.iter().map(|a| (a.sprite, a.gfx, a.flags)));
        for (id, gfx, flags) in items.collect::<Vec<_>>() {
            let Some(pic) = Self::picture(assets, id) else { continue };
            if let Some(s) = assets.sprite(pic, &pal) {
                scr.draw_ex(&s, vec2(gfx.x as f32, gfx.y as f32), WHITE, flags & 2 != 0);
            }
        }
        let (Some(p), Some(view)) = (self.player.as_ref(), self.view()) else { return };
        if p.hidden {
            return;
        }
        let Some((frame, dy, flip)) = p.frame else { return };
        let subs = assets.frame_indices(view.frames);
        let Some(&sub) = subs.get(frame) else { return };
        if let Some(s) = assets.sprite(PicRef { id: view.frames, sub: Some(sub as u16) }, &pal) {
            scr.draw_ex(&s, vec2(p.x as f32, (p.y + dy) as f32), WHITE, flip);
        }
    }
}
