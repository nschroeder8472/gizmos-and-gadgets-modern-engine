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

use crate::anim::{Rng, FRAME_SECONDS};
use crate::assets::{Assets, PicRef};
use crate::player::{st, Event, Input, Player};
use crate::screen::Screen;

pub use crate::exe::AREA_COUNT;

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
    chimp_views: Vec<View>,
    banana_views: Vec<View>,
    chimps: Vec<Chimp>,
    bananas: Vec<Banana>,
    /// Game frames left in which chimps cannot knock the player over.
    safe_frames: u32,
    rng: Rng,
}

impl Warehouse {
    pub fn new(assets: &mut Assets, level: usize, room: usize) -> Self {
        let mut views = Vec::new();
        for (kind, frames, script) in [(ViewKind::Large, 0x1031, 0x1033), (ViewKind::Small, 0x1032, 0x1034)] {
            if let Some(e) = assets.res.get(ResourceId(script)).ok().and_then(|r| Eseq::parse(&r.data).ok()) {
                views.push(View { kind, frames: ResourceId(frames), script: Rc::new(e) });
            }
        }
        let load_views = |assets: &mut Assets, list: [(ViewKind, u16, u16); 2]| {
            let mut v = Vec::new();
            for (kind, frames, script) in list {
                if let Some(e) = assets.res.get(ResourceId(script)).ok().and_then(|r| Eseq::parse(&r.data).ok()) {
                    v.push(View { kind, frames: ResourceId(frames), script: Rc::new(e) });
                }
            }
            v
        };
        // Chimps of the first three levels of a building, then the other kind (the Win32
        // build picks its chimp resources by level in building the same way).
        let chimp_set = if level % 5 < 3 {
            [(ViewKind::Large, 0x103b, 0x103d), (ViewKind::Small, 0x103c, 0x103e)]
        } else {
            [(ViewKind::Large, 0x103f, 0x1041), (ViewKind::Small, 0x1040, 0x1042)]
        };
        let chimp_views = load_views(assets, chimp_set);
        let banana_views = load_views(assets, [(ViewKind::Large, 0x1037, 0x1035), (ViewKind::Small, 0x1038, 0x1036)]);
        let seed = std::env::var("SSG_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(1)
        });
        let mut w = Warehouse {
            chimp_views,
            banana_views,
            chimps: Vec::new(),
            bananas: Vec::new(),
            safe_frames: 0,
            rng: Rng::new(seed),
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
            .get(ResourceId(assets.exe.area_map(self.level).unwrap_or(0x347)))
            .ok()
            .and_then(|r| Area::parse(&r.data).ok())
            .map(Rc::new);
        let n = self.room_count();
        self.room = self.room.min(n.saturating_sub(1));
        self.room_changed(assets);
        self.place_chimps(assets);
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
        self.level = level.min(AREA_COUNT - 1);
        self.room = room;
        if level_changed {
            // Chimp kinds change with the level.
            let mut fresh = Warehouse::new(assets, self.level, room);
            fresh.message = None;
            *self = fresh;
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
            self.bananas.clear();
        }
    }

    fn entity_view(views: &[View], kind: ViewKind) -> Option<&View> {
        views.iter().find(|v| v.kind == kind)
    }

    fn room_kind(&self, room: usize) -> Option<ViewKind> {
        self.area.as_ref()?.rooms.get(room).map(ViewKind::of)
    }

    /// Places the area's chimps as the original does: each listed room gets one on a
    /// random floor, at the left or right side.
    fn place_chimps(&mut self, assets: &mut Assets) {
        self.chimps.clear();
        let rooms = assets.exe.chimp_rooms(self.level).unwrap_or_default();
        for room in rooms {
            let room = room as usize;
            let Some(kind) = self.room_kind(room) else { continue };
            let Some(view) = Self::entity_view(&self.chimp_views, kind) else { continue };
            let floors = if kind == ViewKind::Large { 3 } else { 6 };
            let floor = (self.rng.next() % floors) as i32;
            let left_side = self.rng.next() % 100 < 50;
            let (x, state) = if left_side { (8, chimp::WALK_R) } else { (240, chimp::WALK_L) };
            let mut e = Player::new(view.script.clone(), x, kind.floor_y(floor), state);
            e.floor = floor;
            e.y_set = false;
            self.chimps.push(Chimp { e, room, idle: 0, pending: None });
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
        if let (Some(room), Some(kind)) = (self.current().cloned(), self.view().map(|v| v.kind)) {
            self.chimps_frame(&room, kind, &mut p);
            self.bananas_frame(kind);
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
                Event::Throw { state, dx } => {
                    if let Some(v) = Self::entity_view(&self.banana_views, kind) {
                        let mut b = Player::new(v.script.clone(), p.x + dx, p.y, state);
                        b.floor = p.floor;
                        b.y_set = false;
                        self.bananas.push(Banana { e: b });
                    }
                }
                Event::BananaGone => {}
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
        let Some(kind) = self.view().map(|v| v.kind) else { return };
        let chimp_frames = Self::entity_view(&self.chimp_views, kind).map(|v| v.frames);
        let banana_frames = Self::entity_view(&self.banana_views, kind).map(|v| v.frames);
        let others = self
            .chimps
            .iter()
            .filter(|c| c.room == self.room)
            .map(|c| (&c.e, chimp_frames))
            .chain(self.bananas.iter().map(|b| (&b.e, banana_frames)));
        for (e, frames) in others {
            if let Some(frames) = frames {
                Self::draw_entity(assets, scr, &pal, e, frames);
            }
        }
        let (Some(p), Some(view)) = (self.player.as_ref(), self.view()) else { return };
        if self.safe_frames > 0 && !p.is_hit() && (self.safe_frames / 4) % 2 == 1 {
            return; // blink while chimps cannot hit the player
        }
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

    fn draw_entity(assets: &mut Assets, scr: &Screen, pal: &Palette, e: &Player, frames: ResourceId) {
        if e.hidden {
            return;
        }
        let Some((frame, dy, flip)) = e.frame else { return };
        let subs = assets.frame_indices(frames);
        let Some(&sub) = subs.get(frame) else { return };
        if let Some(s) = assets.sprite(PicRef { id: frames, sub: Some(sub as u16) }, pal) {
            scr.draw_ex(&s, vec2(e.x as f32, (e.y + dy) as f32), WHITE, flip);
        }
    }

    /// Runs the chimps in the shown room; chimps elsewhere wait where they are.
    fn chimps_frame(&mut self, room: &Room, kind: ViewKind, p: &mut Player) {
        self.safe_frames = self.safe_frames.saturating_sub(1);
        let Some(view) = Self::entity_view(&self.chimp_views, kind) else { return };
        let script = view.script.clone();
        let here = self.room;
        let mut chimps = std::mem::take(&mut self.chimps);
        for c in chimps.iter_mut() {
            if c.room != here {
                continue;
            }
            if !Rc::ptr_eq(&c.e.script, &script) {
                c.e.script = script.clone();
            }
            chimp_think(c, &mut self.rng);
            let before = c.e.center_x();
            c.e.step();
            if c.e.y_set {
                c.e.floor = kind.floor_of_y(c.e.y);
                c.e.y_set = false;
            }
            if chimp::on_floor(c.e.state) {
                c.e.y = kind.floor_y(c.e.floor);
            }
            chimp_collide(c, room, kind, before);
            for event in std::mem::take(&mut c.e.events) {
                if event == Event::Transition {
                    let left = c.e.facing_left() || c.e.state == chimp::DOOR_L;
                    match c.pending.take() {
                        Some(Pending::Door { room, through_left }) => {
                            c.room = room;
                            c.e.set(if through_left { chimp::FROM_DOOR_R } else { chimp::FROM_DOOR_L });
                        }
                        Some(Pending::Hole { room }) => {
                            c.room = room;
                            c.e.set(if left { chimp::FALL_IN_L } else { chimp::FALL_IN_R });
                        }
                        _ => c.e.set(chimp::WALK_L),
                    }
                }
            }
            // A chimp running into the player knocks it over.
            if c.room == here && c.e.collides && chimp::on_floor(c.e.state) && self.safe_frames == 0 && can_be_hit(p) {
                if c.e.floor == p.floor && overlap(&c.e, p, 6) {
                    p.set(if p.facing_left() { st::HIT_L } else { st::HIT_R });
                    self.safe_frames = SAFE_AFTER_HIT;
                }
            }
        }
        self.chimps = chimps;
    }

    /// Bananas fly, land, and stop a chimp they hit (it sits down to eat).
    fn bananas_frame(&mut self, kind: ViewKind) {
        let here = self.room;
        let mut keep = Vec::new();
        for mut b in std::mem::take(&mut self.bananas) {
            if b.e.y_set {
                b.e.floor = kind.floor_of_y(b.e.y);
                b.e.y_set = false;
            }
            b.e.step();
            let mut gone = b.e.events.drain(..).any(|e| e == Event::BananaGone);
            if !gone && b.e.collides {
                if let Some(c) = self.chimps.iter_mut().find(|c| {
                    c.room == here && c.e.collides && c.e.floor == b.e.floor && chimp::on_floor(c.e.state) && overlap(&c.e, &b.e, 0)
                }) {
                    c.e.set(if c.e.facing_left() || c.e.state == chimp::IDLE_L { chimp::EAT_L } else { chimp::EAT_R });
                    c.pending = None;
                    gone = true;
                }
            }
            if !gone {
                keep.push(b);
            }
        }
        self.bananas = keep;
    }
}

/// Chimp script states (S 103d/103e and 1041/1042).
mod chimp {
    pub const FORWARD: usize = 0;
    pub const WALK_L: usize = 2;
    pub const WALK_R: usize = 3;
    pub const IDLE_L: usize = 6;
    pub const IDLE_R: usize = 7;
    pub const TURN_TO_R: usize = 10;
    pub const TURN_TO_L: usize = 11;
    pub const JUMP_L: usize = 12;
    pub const JUMP_R: usize = 16;
    pub const DOOR_L: usize = 22;
    pub const DOOR_R: usize = 23;
    pub const FROM_DOOR_L: usize = 24;
    pub const FROM_DOOR_R: usize = 25;
    pub const FALL_L: usize = 26;
    pub const FALL_R: usize = 27;
    pub const EAT_L: usize = 30;
    pub const EAT_R: usize = 31;
    pub const FALL_OUT_L: usize = 32;
    pub const FALL_OUT_R: usize = 33;
    pub const FALL_IN_L: usize = 34;
    pub const FALL_IN_R: usize = 35;

    pub fn walking(s: usize) -> bool {
        s == WALK_L || s == WALK_R
    }

    /// States in which the chimp stands on its floor.
    pub fn on_floor(s: usize) -> bool {
        matches!(s, FORWARD | WALK_L | WALK_R | IDLE_L | IDLE_R | 8 | 9 | TURN_TO_R | TURN_TO_L | EAT_L | EAT_R)
    }
}

/// Game frames after a hit in which chimps leave the player alone.
const SAFE_AFTER_HIT: u32 = 6 * 36;

struct Chimp {
    e: Player,
    room: usize,
    /// Game frames left standing still.
    idle: u32,
    pending: Option<Pending>,
}

struct Banana {
    e: Player,
}

/// Horizontal overlap of two entities' current frames, shrunk by `inset` on each side.
fn overlap(a: &Player, b: &Player, inset: i32) -> bool {
    let (ax, aw) = (a.x + inset, a.width() - 2 * inset);
    let (bx, bw) = (b.x + inset, b.width() - 2 * inset);
    aw > 0 && bw > 0 && ax < bx + bw && bx < ax + aw
}

/// The player can be knocked over while on its feet in the room.
fn can_be_hit(p: &Player) -> bool {
    !p.hidden && (p.is_standing() || p.is_walking() || matches!(p.state, st::STOP_L | st::STOP_R | 10 | 11 | 22..=31))
}

/// Random chimp behaviour. The original uses per-state probability tables (Win32
/// `chimp_rand_behavior_table`), not decoded yet; these rates are approximations.
fn chimp_think(c: &mut Chimp, rng: &mut Rng) {
    let s = c.e.state;
    let left = c.e.facing_left();
    if chimp::walking(s) {
        let r = rng.next() % 1000;
        if r < 6 {
            c.idle = 30 + rng.next() % 90;
            c.e.set(if left { chimp::IDLE_L } else { chimp::IDLE_R });
        } else if r < 10 {
            c.e.set(if left { chimp::JUMP_L } else { chimp::JUMP_R });
        } else if r < 13 {
            c.e.set(if left { chimp::TURN_TO_R } else { chimp::TURN_TO_L });
        }
    } else if matches!(s, chimp::IDLE_L | chimp::IDLE_R | chimp::FORWARD) {
        if c.idle > 0 {
            c.idle -= 1;
        } else {
            let go_left = if s == chimp::FORWARD { rng.next() % 2 == 0 } else { s == chimp::IDLE_L };
            c.e.set(if go_left { chimp::WALK_L } else { chimp::WALK_R });
        }
    }
}

/// Walls, side doors and holes for a chimp, as for the player.
fn chimp_collide(c: &mut Chimp, room: &Room, kind: ViewKind, before: i32) {
    let e = &mut c.e;
    let floor = e.floor;
    let on_floor = |y: i16| kind.floor_of_rect(y) == floor;
    let cx = e.center_x();
    let moving = chimp::walking(e.state) || (chimp::JUMP_L..=chimp::JUMP_R).contains(&e.state);
    if moving && e.last_dx != 0 {
        let blocked = room.obstacles.iter().any(|o| {
            o.level as i32 == floor && cx + HALF_BODY > o.b as i32 && cx - HALF_BODY < (o.b + o.d) as i32
        });
        if blocked {
            e.x -= e.last_dx;
            if chimp::walking(e.state) {
                e.set(if e.facing_left() { chimp::TURN_TO_R } else { chimp::TURN_TO_L });
            }
            return;
        }
    }
    if !chimp::walking(e.state) {
        return;
    }
    let left = e.facing_left();
    let want = if left { coll::DOOR_LEFT } else { coll::DOOR_RIGHT };
    if let Some(d) = room.statics.iter().find(|s| {
        s.coll_flags & want != 0
            && on_floor(s.coll.y)
            && if left { cx - HALF_BODY < (s.coll.x + s.coll.w) as i32 } else { cx + HALF_BODY > s.coll.x as i32 }
    }) {
        e.set(if left { chimp::DOOR_L } else { chimp::DOOR_R });
        c.pending = Some(Pending::Door { room: (d.target & 0xf) as usize, through_left: left });
        return;
    }
    if let Some(h) = room.statics.iter().find(|s| {
        s.coll_flags & (coll::HOLE | coll::HOLE_TO_ROOM) != 0 && on_floor(s.coll.y) && crossed(before, cx, s.coll.x, s.coll.w)
    }) {
        e.hole_cx = Some(h.coll.x as i32 + h.coll.w as i32 / 2);
        if h.coll_flags & coll::HOLE_TO_ROOM != 0 && kind == ViewKind::Large {
            e.set(if left { chimp::FALL_OUT_L } else { chimp::FALL_OUT_R });
            c.pending = Some(Pending::Hole { room: (h.target & 0xf) as usize });
        } else {
            e.set(if left { chimp::FALL_L } else { chimp::FALL_R });
        }
    }
}
