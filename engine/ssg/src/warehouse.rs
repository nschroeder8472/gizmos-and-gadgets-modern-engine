//! The warehouse (game states 6/7): rooms of the building, read from the area maps, and
//! the player walking through them.
//!
//! Rooms come in two views. Six-floor rooms (flag bit 0) use the small player (frames
//! 1032, script 1034); three-floor rooms use the large one (frames 1031, script 1033).
//! Floors start at y 9 and are 26 or 52 pixels apart.
//!
//! Handled: walking, running, turning, jumping, crouching, walls, side doors between
//! rooms, holes (within a room, down into another room, and the floor gaps of six-floor
//! rooms), vents (up one floor), trampolines (jumped onto, up two floors), the green pipe
//! to the tube station (room 0) and walking into puzzle doors (the puzzle itself is not
//! there yet, so the player walks back out). Not yet: chimps, parts, paddles, sound, the
//! tube station's own menu.

use std::rc::Rc;

use macroquad::prelude::*;
use tlc::{
    area::Room,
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
    pub const PIPE: u16 = 0x40;
    pub const VENT: u16 = 0x80;
    pub const TRAMPOLINE: u16 = 0x100;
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
    /// Floor of a room rectangle (collision boxes lie within their floor's band).
    fn floor_of_rect(self, y: i16) -> i32 {
        ((y as i32 - FLOOR_TOP).div_euclid(self.floor_height())).max(0)
    }
}

/// What the next script transition leads to.
#[derive(Clone, Copy, Debug)]
enum Pending {
    Door { room: usize, through_left: bool },
    Hole { room: usize },
    Puzzle { open: bool },
    Pipe,
}

/// Playback of one animated room object.
#[derive(Clone, Copy, Debug, Default)]
struct ObjectAnim {
    pos: usize,
    timer: i16,
    playing: bool,
}

/// The tube station, reached by the green pipe.
const TUBE_STATION: usize = 0;

/// Jump states that land on a trampoline listed in the room's jump tables.
fn onto_trampoline(state: usize) -> Option<usize> {
    match state {
        st::JUMP_L => Some(st::JUMP_L_ONTO),
        st::JUMP_L_FAR => Some(st::JUMP_L_FAR_ONTO),
        st::JUMP_R => Some(st::JUMP_R_ONTO),
        st::JUMP_R_FAR => Some(st::JUMP_R_FAR_ONTO),
        _ => None,
    }
}

/// Whether the player's centre passed over `x..x + w` while moving from `from` to `to`.
fn crossed(from: i32, to: i32, x: i16, w: i16) -> bool {
    let (lo, hi) = (from.min(to), from.max(to));
    let (a, b) = (x as i32 + 1, (x + w) as i32 - 1);
    lo <= b && hi >= a
}

pub struct Warehouse {
    pub level: usize,
    pub room: usize,
    area: Option<Rc<Area>>,
    palette: Palette,
    views: Vec<View>,
    pub player: Option<Player>,
    pending: Option<Pending>,
    objects: Vec<ObjectAnim>,
    /// Animated object the player is using (vent or trampoline).
    using: Option<usize>,
    /// In the tube station: the room to return to.
    station_return: Option<usize>,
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
            objects: Vec::new(),
            using: None,
            station_return: None,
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
        self.room_changed(assets);
    }

    fn room_changed(&mut self, assets: &mut Assets) {
        self.palette = self.room_palette(assets);
        let n = self.current().map(|r| r.animated.len()).unwrap_or(0);
        self.objects = vec![ObjectAnim::default(); n];
        self.using = None;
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
            self.room_changed(assets);
        }
        self.player = None;
        self.pending = None;
        self.station_return = None;
    }

    fn enter_room(&mut self, assets: &mut Assets, room: usize) {
        if room < self.room_count() {
            self.room = room;
            self.room_changed(assets);
        }
    }

    pub fn in_tube_station(&self) -> bool {
        self.station_return.is_some()
    }

    /// Puts the player in the current room: down the green pipe if it has one, else out of
    /// its open door, else standing on the bottom floor.
    pub fn spawn_player(&mut self) {
        let Some(room) = self.current().cloned() else { return };
        let Some(view) = self.view() else { return };
        let (kind, script) = (view.kind, view.script.clone());
        let pipe = room.statics.iter().any(|s| s.coll_flags & coll::PIPE != 0);
        let door = room.statics.iter().find(|s| s.coll_flags & coll::OPEN_DOOR != 0);
        let floors = 156 / kind.floor_height();
        let (x, floor, state) = match (pipe, door) {
            // The pipe-down script places the player itself.
            (true, _) => (0, 0, st::PIPE_DOWN),
            (false, Some(d)) => {
                let w = script.size(42).0;
                (d.coll.x as i32 + d.coll.w as i32 / 2 - w / 2 - 4, kind.floor_of_rect(d.coll.y), st::OUT_OF_OPEN_DOOR)
            }
            (false, None) => (150, floors - 1, st::FORWARD),
        };
        let mut p = Player::new(script, x, kind.floor_y(floor), state);
        p.floor = floor;
        p.y_set = false;
        self.player = Some(p);
        self.pending = None;
        self.station_return = None;
    }

    /// Moves the player onto a floor at a given x, standing (for tests and captures).
    pub fn place_player(&mut self, floor: i32, x: i32) {
        let Some(kind) = self.view().map(|v| v.kind) else { return };
        if let Some(p) = self.player.as_mut() {
            p.x = x;
            p.y = kind.floor_y(floor);
            p.floor = floor;
            p.y_set = false;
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
        self.animate_objects();
        if let Some(back) = self.station_return {
            self.message = Some(("Tube station: destinations are not implemented yet. Down returns to the building.".into(), 2));
            if input.down {
                self.station_return = None;
                self.message = None;
                self.enter_room(assets, back);
                if let Some(p) = self.player.as_mut() {
                    p.set(st::PIPE_DOWN);
                }
            }
            return;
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

    fn animate_objects(&mut self) {
        let Some(room) = self.current().cloned() else { return };
        for (o, a) in self.objects.iter_mut().zip(&room.animated) {
            if !(a.looped || o.playing) || a.sequence.is_empty() {
                continue;
            }
            o.timer += 1;
            if o.timer >= a.speed.max(1) {
                o.timer = 0;
                o.pos += 1;
                if o.pos >= a.sequence.len() {
                    o.pos = 0;
                    o.playing = false;
                }
            }
        }
    }

    fn player_frame(&mut self, assets: &mut Assets, room: &Room, kind: ViewKind, p: &mut Player, input: Input) {
        let floor = p.floor;
        let cx = p.center_x();
        if p.is_standing() && input.up {
            if let Some(d) = room.statics.iter().find(|s| {
                s.coll_flags & (coll::OPEN_DOOR | coll::CLOSED_DOOR) != 0
                    && kind.floor_of_rect(s.coll.y) == floor
                    && (cx - (s.coll.x as i32 + s.coll.w as i32 / 2)).abs() <= DOOR_REACH
            }) {
                let open = d.coll_flags & coll::OPEN_DOOR != 0;
                p.x = d.coll.x as i32 + d.coll.w as i32 / 2 - p.width() / 2;
                p.set(if open { st::INTO_OPEN_DOOR } else { st::INTO_CLOSED_DOOR });
                self.pending = Some(Pending::Puzzle { open });
            } else if room.statics.iter().any(|s| {
                s.coll_flags & coll::PIPE != 0
                    && kind.floor_of_rect(s.coll.y) == floor
                    && cx >= s.coll.x as i32
                    && cx < (s.coll.x + s.coll.w) as i32 + DOOR_REACH
            }) {
                p.set(st::PIPE_UP);
                self.pending = Some(Pending::Pipe);
            }
        }
        p.control(input);

        // A jump started from the right spot lands on a trampoline (room jump tables).
        if p.is_jumping() && p.just_started() {
            let table = if p.facing_left() { &room.left_jumps } else { &room.right_jumps };
            if let Some(j) = table.iter().find(|j| {
                j.level as i32 == floor && j.a as usize == p.state && p.x >= j.b as i32 && p.x < (j.b + j.c) as i32
            }) {
                if let (Some(onto), Some(t)) = (onto_trampoline(p.state), room.animated.get(j.e.max(0) as usize)) {
                    p.set(onto);
                    p.object_x = Some(t.coll.x as i32);
                    self.using = Some(j.e as usize);
                }
            }
        }

        let before = p.center_x();
        p.hole_below = p.hole_cx.is_some_and(|hx| {
            room.statics.iter().any(|s| {
                s.coll_flags & coll::HOLE != 0 && kind.floor_of_rect(s.coll.y) == p.floor && crossed(hx, hx, s.coll.x, s.coll.w)
            })
        });
        p.step();
        if p.y_set {
            p.floor = kind.floor_of_y(p.y);
            p.y_set = false;
        }
        if p.is_standing() {
            p.y = kind.floor_y(p.floor);
        }
        let floor = p.floor;
        let cx = p.center_x();
        let on_floor = |y: i16| kind.floor_of_rect(y) == floor;

        if p.is_walking() || p.is_jumping() {
            // Walls of this floor; trampolines stand in the way unless jumped onto.
            let walking = p.is_walking();
            let blocked = room.obstacles.iter().any(|o| {
                o.level as i32 == floor && cx + HALF_BODY > o.b as i32 && cx - HALF_BODY < (o.b + o.d) as i32
            }) || (walking
                && room.animated.iter().any(|a| {
                    a.coll_flags & coll::TRAMPOLINE != 0
                        && on_floor(a.coll.y)
                        && cx + HALF_BODY > a.coll.x as i32
                        && cx - HALF_BODY < (a.coll.x + a.coll.w) as i32
                }));
            if blocked && p.last_dx != 0 {
                p.x -= p.last_dx;
                if p.is_walking() {
                    p.set(if p.facing_left() { st::FACE_L } else { st::FACE_R });
                }
            }
        }
        let cx = p.center_x();
        if p.is_walking() {
            let left = p.facing_left();
            let want = if left { coll::DOOR_LEFT } else { coll::DOOR_RIGHT };
            if let Some(d) = room.statics.iter().find(|s| {
                s.coll_flags & want != 0
                    && on_floor(s.coll.y)
                    && if left { cx - HALF_BODY < (s.coll.x + s.coll.w) as i32 } else { cx + HALF_BODY > s.coll.x as i32 }
            }) {
                p.set(if left { st::DOOR_L } else { st::DOOR_R });
                self.pending = Some(Pending::Door { room: (d.target & 0xf) as usize, through_left: left });
            }
        }
        if p.is_walking() || p.is_standing() || matches!(p.state, st::STOP_L | st::STOP_R) {
            let left = p.facing_left();
            if let Some(h) = room.statics.iter().find(|s| {
                s.coll_flags & (coll::HOLE | coll::HOLE_TO_ROOM) != 0 && on_floor(s.coll.y) && crossed(before, cx, s.coll.x, s.coll.w)
            }) {
                p.hole_cx = Some(h.coll.x as i32 + h.coll.w as i32 / 2);
                if h.coll_flags & coll::HOLE_TO_ROOM != 0 && kind == ViewKind::Large {
                    p.set(if left { st::FALL_OUT_L } else { st::FALL_OUT_R });
                    self.pending = Some(Pending::Hole { room: (h.target & 0xf) as usize });
                } else {
                    p.set(if left { st::FALL_L } else { st::FALL_R });
                }
            } else if let Some((i, v)) = room.animated.iter().enumerate().find(|(_, a)| {
                a.coll_flags & coll::VENT != 0 && on_floor(a.coll.y) && crossed(before, cx, a.coll.x, a.coll.w)
            }) {
                p.object_x = Some(v.coll.x as i32);
                self.using = Some(i);
                p.set(if left { st::VENT_L } else { st::VENT_R });
            }
        }

        for event in std::mem::take(&mut p.events) {
            match event {
                Event::AnimateObject => {
                    if let Some(o) = self.using.and_then(|i| self.objects.get_mut(i)) {
                        *o = ObjectAnim { pos: 0, timer: 0, playing: true };
                    }
                }
                Event::Transition => {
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
                        Some(Pending::Pipe) => {
                            self.station_return = Some(self.room);
                            self.enter_room(assets, TUBE_STATION);
                            p.hidden = true;
                        }
                        None => p.set(st::FORWARD),
                    }
                }
            }
        }
    }

    fn picture(assets: &mut Assets, id: ResourceId, frame: usize) -> Option<PicRef> {
        let rec = assets.res.get(id).ok()?;
        if rec.kind == b'G' {
            return Some(PicRef { id, sub: None });
        }
        let frames = assets.frame_indices(id);
        frames.get(frame).or(frames.first()).map(|&s| PicRef { id, sub: Some(s as u16) })
    }

    pub fn draw(&self, assets: &mut Assets, scr: &Screen) {
        let Some(room) = self.current().cloned() else { return };
        let pal = self.palette.clone();
        let statics = room.statics.iter().map(|s| (s.sprite, s.gfx, s.flags, 0usize));
        let animated = room.animated.iter().zip(&self.objects).map(|(a, o)| {
            let frame = a.sequence.get(o.pos).copied().unwrap_or(0).max(0) as usize;
            (a.sprite, a.gfx, a.flags, frame)
        });
        for (id, gfx, flags, frame) in statics.chain(animated).collect::<Vec<_>>() {
            let Some(pic) = Self::picture(assets, id, frame) else { continue };
            if let Some(s) = assets.sprite(pic, &pal) {
                scr.draw_ex(&s, vec2(gfx.x as f32, gfx.y as f32), WHITE, flags & 2 != 0);
            }
        }
        if self.in_tube_station() {
            return;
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
