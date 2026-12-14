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
//! there yet, so the player walks back out) and paddles (flung up a floor or hopping, by the
//! state tables at DS:0x127e). The status bar is in `status.rs`.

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
use crate::sound::WarehouseMusic;

mod air;
mod race;
mod resume;
mod tech;
mod station;
use crate::status::{Action as StatusAction, Item as StatusItem, StatusBar};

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
    /// Paddles that fling a player moving right (0x200) or left (0x400).
    pub const PADDLE_R: u16 = 0x200;
    pub const PADDLE_L: u16 = 0x400;
}

/// The paddle rules of the player's state tables (DS:0x127e: per state, entries of keys,
/// collision flags, the bits of each to ignore, and the next state; `18f5:029b` takes the
/// first that matches the keys and the flags `1adb:03b0` collected). Walking or running
/// towards a paddle's low end (left onto 0x400, right onto 0x200): running flings the
/// player up a floor, walking only hops; standing on one hops; landing from a jump on one
/// flings when it tips the way the player faces. Other combinations have no entry.
fn paddle_state(state: usize, flags: u16, input: Input) -> Option<usize> {
    let left_paddle = flags & coll::PADDLE_L != 0;
    let keys_only = |dir: bool| dir && !input.up && !input.down && !input.jump && !input.throw;
    match state {
        st::WALK_L | st::RUN_L if left_paddle && keys_only(input.left && !input.right) => {
            Some(if input.run { st::PADDLE_UP_L } else { st::PADDLE_HOP_L })
        }
        st::WALK_R | st::RUN_R if !left_paddle && keys_only(input.right && !input.left) => {
            Some(if input.run { st::PADDLE_UP_R } else { st::PADDLE_HOP_R })
        }
        st::FACE_L | st::FACE_R => Some(if left_paddle { st::PADDLE_HOP_L } else { st::PADDLE_HOP_R }),
        st::LAND_L => Some(if left_paddle { st::PADDLE_LAND_UP_L } else { st::PADDLE_LAND_HOP_L }),
        st::LAND_R => Some(if left_paddle { st::PADDLE_LAND_HOP_R } else { st::PADDLE_LAND_UP_R }),
        _ => None,
    }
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
    Puzzle { open: bool, door: usize },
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
    /// A closed puzzle door the player walked into: (room, static object index).
    pub puzzle_request: Option<(usize, usize)>,
    chimp_views: Vec<View>,
    banana_views: Vec<View>,
    chimps: Vec<Chimp>,
    bananas: Vec<Banana>,
    /// Game frames left in which chimps cannot knock the player over.
    safe_frames: u32,
    /// The building's music and the room sounds, while a game is played.
    music: Option<WarehouseMusic>,
    rng: Rng,
    /// Packages lying in each room.
    packages: Vec<Vec<Package>>,
    /// Parts the player carries (part definition indices).
    pub parts: Vec<u16>,
    pub bananas_left: u32,
    /// Flags of the area's part definitions (0x4000: recycled).
    part_flags: Vec<u16>,
    /// The area's part definitions.
    part_defs: Vec<PartDef>,
    /// Kinds of part the vehicle needs (word 3 of the part record).
    kinds_needed: u32,
    pub score: u32,
    /// The status bar under the room.
    status: StatusBar,
    /// First-time help messages already shown (H records).
    hints_shown: Vec<u16>,
    vehicle: VehicleInfo,
    /// Needed parts on the vehicle (DS:0x4584).
    parts_on_vehicle: u32,
    /// The vehicle's paint (DS:0x4588).
    paint: Option<u16>,
    /// The 100 points for a complete vehicle were given (DS:0x4586).
    vehicle_bonus: bool,
    /// The tube station screen while the player is there.
    station: Option<station::Station>,
    race: Option<race::Race>,
    /// The Technology Center screen (main state 3).
    tech: Option<tech::Tech>,
    /// DS:0x5c10: per area, the colour of the vehicle raced there.
    area_colors: [u8; 15],
    /// The Technology Center's sign-in spot was clicked: back to the sign-in screen.
    pub sign_out: bool,
    /// The race board's exit sign was clicked: the exit dialog opens.
    pub exit_request: bool,
    /// Progress worth saving was made (a race ended, a building was chosen).
    pub save_request: bool,
    /// A building was chosen in the Technology Center (DS:0x4592 >= 0).
    chosen: bool,
    /// Morty's vehicle in this area.
    morty_parts: Vec<u16>,
    /// DS:0x4596: per building, the best level won (-1 none).
    pub best: [i8; 3],
    /// DS:0x5c0e: races won in the game.
    pub races_won: u16,
    /// DS:0x4562: the player's name, shown on the race board.
    pub player_name: String,
    /// Banana packages put down at the start, put down again when all are used up.
    banana_packages: usize,
    /// Package the player is picking up.
    picking: Option<(i32, i32)>,
    /// DS:0x459c and 0x47e0: per building, the level left in progress.
    pub levels: [Option<crate::save::LevelState>; 3],
    /// The kept state this level was resumed from (for the words the engine does not model).
    resumed: Option<crate::save::LevelState>,
}

/// A package lying in a room: a vehicle part, or bananas.
#[derive(Clone, Copy, Debug)]
struct Package {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    floor: i32,
    part: u16,
}

/// What the game uses of a part definition.
#[derive(Clone, Debug, Default)]
struct PartDef {
    /// +0x08: the kind (body, wheels, ...).
    kind: u16,
    /// +0x0e: the vehicle needs a part of this kind (`153f:0189`).
    needed: bool,
    /// +0x10: icon in the area's icon group.
    icon: u16,
    icon_width: i32,
    /// +0x16: the S record of the name.
    name: Vec<u8>,
    /// +0x0a: the variant (for paint, the colour 0-3).
    variant: u16,
    /// +0x12: the picture on the tube station's shelf.
    shelf_pic: u16,
    /// +0x14: the picture of each piece on the vehicle.
    vehicle_pic: u16,
    /// +0x18: pieces on the vehicle (4 wheels...), each at (+0x1e, +0x26) with draw order
    /// +0x2e (higher first).
    pieces: Vec<(i16, i16, i16)>,
    /// +0x38: a body's own colour, used in the race when it is not painted.
    color: u8,
}

/// What the tube station needs of the area's part record.
#[derive(Clone, Debug, Default)]
struct VehicleInfo {
    /// Word 4: the vehicle's palette record.
    palette: u16,
    /// Word 6: colours per paint step (1 or 2).
    paint_step: u16,
    /// Words 7-10: first colour of each body variant (`2dee:01a0`).
    body_colors: [u16; 4],
    /// Bytes 0x16..: parts 4n..4n+3 take paint.
    paintable: Vec<u8>,
}

/// Part id of a banana package.
const BANANAS: u16 = 1000;
const BANANAS_PER_PACKAGE: u32 = 5;
const START_BANANAS: u32 = 10;
/// Part definitions per area: D records 0x2f5 + area (word 1 = count, word 3 = kinds needed,
/// word 5 = icon group; the needed kinds' words from 0x2d, then the 142-byte entries, as
/// `153f:0000` reads them). Packages per room: I records 0x350 + area (word 0 = total,
/// word n = room n).
const PART_DEFS: u16 = 0x2f5;
const PART_COUNTS: u16 = 0x350;
const PART_DEF_SIZE: usize = 0x8e;
/// The needed kinds start here; the definitions follow them.
const PART_KINDS: usize = 0x2d;
/// "You just recycled a part..."
const HINT_RECYCLED: u16 = 0x1049;
/// "You've collected all the parts you need for your vehicle!..."
const HINT_ALL_PARTS: u16 = 0x1050;

/// Package grid of a room kind (DOS `1622:0a76`): rows, first x, columns, first y, row
/// height, sprite, package width, column width, height.
struct Grid {
    rows: i32,
    x0: i32,
    cols: i32,
    y0: i32,
    row_h: i32,
    sprite: u16,
    w: i32,
    col_w: i32,
    h: i32,
}

impl ViewKind {
    fn grid(self) -> Grid {
        match self {
            ViewKind::Large => Grid { rows: 3, x0: 15, cols: 7, y0: 46, row_h: 52, sprite: 0x332, w: 20, col_w: 40, h: 13 },
            ViewKind::Small => Grid { rows: 6, x0: 10, cols: 15, y0: 26, row_h: 26, sprite: 0x343, w: 10, col_w: 20, h: 7 },
        }
    }
}

fn rects_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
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
            music: None,
            safe_frames: 0,
            rng: Rng::new(seed),
            packages: Vec::new(),
            parts: Vec::new(),
            bananas_left: START_BANANAS,
            part_flags: Vec::new(),
            part_defs: Vec::new(),
            kinds_needed: 0,
            score: 0,
            status: StatusBar::new(assets, 0),
            hints_shown: Vec::new(),
            vehicle: VehicleInfo::default(),
            parts_on_vehicle: 0,
            paint: None,
            vehicle_bonus: false,
            station: None,
            race: None,
            tech: None,
            area_colors: [0; 15],
            sign_out: false,
            exit_request: false,
            save_request: false,
            chosen: false,
            morty_parts: Vec::new(),
            races_won: 0,
            best: { let mut b = [-1i8; 3]; b[(level / 5).min(2)] = (level % 5) as i8 - 1; b },
            player_name: String::new(),
            banana_packages: 0,
            picking: None,
            levels: Default::default(),
            resumed: None,
            level,
            room,
            area: None,
            puzzle_request: None,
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
        self.room = self.usable_room(self.room.min(n.saturating_sub(1)));
        self.room_changed(assets);
        self.place_chimps(assets);
        self.place_packages_at_start(assets);
        // the part icons' colours are known now
        self.palette = self.room_palette(assets);
    }

    /// Puts the area's packages down as the original does at the start of a level: the
    /// package ids are a shuffle of 0..total, ids past the part definitions are bananas.
    fn place_packages_at_start(&mut self, assets: &mut Assets) {
        let n = self.room_count();
        self.packages = vec![Vec::new(); n];
        let area = self.level as u16;
        let record = assets.res.get(ResourceId(PART_DEFS + area)).map(|r| r.data.clone()).unwrap_or_default();
        let word = |o: usize| record.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0);
        let count = word(2) as usize;
        self.kinds_needed = word(6) as u32;
        self.status.icon_group = word(10);
        let mut defs = Vec::new();
        let mut flags = Vec::new();
        let base = PART_KINDS + 2 * self.kinds_needed as usize;
        self.vehicle = VehicleInfo {
            palette: word(8),
            paint_step: word(12),
            body_colors: [word(14), word(16), word(18), word(20)],
            paintable: record.get(0x16..PART_KINDS).map(|b| b.to_vec()).unwrap_or_default(),
        };
        for i in 0..count {
            let o = base + i * PART_DEF_SIZE;
            if o + PART_DEF_SIZE > record.len() {
                break;
            }
            let icon = word(o + 0x10);
            let icon_width = StatusBar::icon_pic(assets, self.status.icon_group, icon)
                .and_then(|p| assets.sprite(p, &self.palette))
                .map(|s| s.logical.x as i32)
                .unwrap_or(40);
            let name = assets
                .res
                .get(ResourceId(word(o + 0x16)))
                .map(|r| r.data.iter().copied().take_while(|&c| c != 0).collect())
                .unwrap_or_default();
            let n = (word(o + 0x18) as usize).min(4);
            let pieces = (0..n).map(|j| (word(o + 0x1e + 2 * j) as i16, word(o + 0x26 + 2 * j) as i16, word(o + 0x2e + 2 * j) as i16)).collect();
            defs.push(PartDef {
                kind: word(o + 8),
                needed: word(o + 0xe) != 0,
                icon,
                icon_width,
                name,
                variant: word(o + 0xa),
                shelf_pic: word(o + 0x12),
                vehicle_pic: word(o + 0x14),
                pieces,
                color: record.get(o + 0x38).copied().unwrap_or(0),
            });
            flags.push(word(o + 0x36));
        }
        self.part_defs = defs;
        self.part_flags = flags;
        // Morty's vehicle: part numbers after the definitions, ended by -1 (DS:0x6634)
        let mut at = base + count * PART_DEF_SIZE;
        self.morty_parts.clear();
        while at + 2 <= record.len() && word(at) != 0xffff {
            self.morty_parts.push(word(at));
            at += 2;
        }
        let items = self.status_items();
        self.status.reset(&items);
        let counts: Vec<u16> = assets
            .res
            .get(ResourceId(PART_COUNTS + area))
            .map(|r| r.data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect())
            .unwrap_or_default();
        let total = counts.first().copied().unwrap_or(0) as usize;
        let mut ids: Vec<u16> = (0..total as u16).collect();
        self.shuffle(&mut ids);
        for id in ids.iter_mut() {
            if *id as usize >= self.part_flags.len() {
                *id = BANANAS;
            }
        }
        self.banana_packages = ids.iter().filter(|&&i| i == BANANAS).count();
        let mut next = ids.into_iter();
        for room in 1..n {
            for _ in 0..counts.get(room).copied().unwrap_or(0) {
                if let Some(id) = next.next() {
                    self.place_package(room, id);
                }
            }
        }
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.rng.next() as usize) % (i + 1);
            v.swap(i, j);
        }
    }

    /// Puts a package on a free grid spot of a room: not on another package, a gap, a door
    /// or a vent (the original's checks). Returns false when no spot is free.
    fn place_package(&mut self, room: usize, part: u16) -> bool {
        let Some(r) = self.area.as_ref().and_then(|a| a.rooms.get(room)).cloned() else { return false };
        let g = ViewKind::of(&r).grid();
        let mut spots: Vec<i32> = (0..g.rows * g.cols).collect();
        self.shuffle(&mut spots);
        for spot in spots {
            let (row, col) = (spot / g.cols, spot % g.cols);
            let test = (g.x0 + col * g.col_w, g.y0 + row * g.row_h, g.col_w, g.h);
            let blocked = self.packages[room].iter().any(|p| rects_overlap(test, (p.x, p.y, p.w, p.h)))
                || r.statics.iter().any(|s| s.kind > 3 && rects_overlap(test, (s.gfx.x as i32, s.gfx.y as i32, s.gfx.w as i32, s.gfx.h as i32)))
                || r.animated.iter().any(|a| rects_overlap(test, (a.gfx.x as i32, a.gfx.y as i32, a.gfx.w as i32, a.gfx.h as i32)));
            if !blocked {
                let x = test.0 + g.col_w / 2;
                self.packages[room].push(Package { x, y: test.1, w: g.w, h: g.h, floor: row, part });
                return true;
            }
        }
        false
    }

    /// Puts a package where an entity dropped it (DOS `1622:0df0`).
    fn drop_package(&mut self, room: usize, center_x: i32, floor: i32, part: u16) {
        let Some(kind) = self.room_kind(room) else { return };
        let g = kind.grid();
        let x = (center_x - g.w / 2).clamp(4, 316 - g.w);
        self.packages[room].push(Package { x, y: g.y0 + floor * g.row_h, w: g.w, h: g.h, floor, part });
    }

    /// Moves a package to a random other room that starts with packages.
    fn place_elsewhere(&mut self, part: u16) {
        let n = self.room_count();
        let rooms: Vec<usize> = (1..n).filter(|&r| r != self.room).collect();
        if rooms.is_empty() {
            return;
        }
        for _ in 0..32 {
            let room = rooms[self.rng.next() as usize % rooms.len()];
            if self.room_kind(room).is_some() && self.place_package(room, part) {
                return;
            }
        }
    }

    pub fn status(&self) -> String {
        format!("bananas {}  parts {}/{}", self.bananas_left, self.parts.len(), self.part_flags.len())
    }

    /// What the status bar lists: the parts carried, in the order they were picked up.
    fn status_items(&self) -> Vec<StatusItem> {
        self.parts
            .iter()
            .map(|&p| {
                let d = self.part_defs.get(p as usize).cloned().unwrap_or_default();
                StatusItem { icon: d.icon, width: d.icon_width, name: d.name }
            })
            .collect()
    }

    /// Parts still needed (DS:0x4582): set to the record's kind count at the start of a
    /// level (`153f:0316`), less one for each needed kind the player carries a part of
    /// (`18f5` picking up, `1a04:0823` / `0a82` losing the last one).
    pub fn parts_needed(&self) -> u32 {
        let mut kinds: Vec<u16> =
            self.parts.iter().filter_map(|&p| self.part_defs.get(p as usize)).filter(|d| d.needed).map(|d| d.kind).collect();
        kinds.sort_unstable();
        kinds.dedup();
        self.kinds_needed.saturating_sub(kinds.len() as u32)
    }

    /// A first-time help message (`0e3d:002a`): its text after the title, once a game.
    fn hint(&mut self, assets: &Assets, id: u16) {
        if self.hints_shown.contains(&id) {
            return;
        }
        self.hints_shown.push(id);
        let Ok(r) = assets.res.get(ResourceId(id)) else { return };
        let body = r.data.split(|&c| c == 0xff).nth(2).unwrap_or(&[]);
        let text: String = body.iter().take_while(|&&c| c != 0).map(|&c| if c == b'\r' { ' ' } else { c as char }).collect();
        self.message = Some((text.split_whitespace().collect::<Vec<_>>().join(" "), 8 * 36));
    }

    /// The mouse over the status bar: scrolling the list, dragging a part to the can.
    pub fn status_mouse(&mut self, assets: &mut Assets, at: Option<Vec2>, pressed: bool, released: bool) {
        if self.in_tech() {
            if let Some(p) = at {
                self.tech_mouse(assets, p, pressed);
            }
            return;
        }
        if self.in_race() {
            if let Some(p) = at.filter(|p| p.y < crate::status::TOP) {
                self.race_mouse(assets, p, pressed);
            }
            return;
        }
        if self.station.is_some() {
            if let Some(p) = at.filter(|p| p.y < crate::status::TOP) {
                self.station_mouse(assets, p, pressed, released);
                return;
            }
        }
        let Some(at) = at else {
            if released {
                self.status.dragging = None;
            }
            return;
        };
        let items = self.status_items();
        if let Some(StatusAction::Recycle(i)) = self.status.mouse(&items, at, pressed, released) {
            self.recycle(assets, i);
        }
    }

    /// Test hook (`SSG_GIVE_PARTS=n`): the player carries the first n parts.
    pub fn give_parts(&mut self, n: usize) {
        for p in 0..n.min(self.part_defs.len()) {
            self.parts.push(p as u16);
            let items = self.status_items();
            self.status.added(&items);
        }
    }

    /// `1a04:0a82`: the part goes back into the warehouse as a recycled part.
    fn recycle(&mut self, assets: &Assets, i: usize) {
        if i >= self.parts.len() {
            return;
        }
        let part = self.parts[i];
        self.off_vehicle(part);
        self.parts.remove(i);
        if let Some(f) = self.part_flags.get_mut(part as usize) {
            *f |= 0x4000;
        }
        self.place_elsewhere(part);
        let items = self.status_items();
        self.status.removed(&items, i);
        self.hint(assets, HINT_RECYCLED);
    }

    fn room_changed(&mut self, assets: &mut Assets) {
        self.palette = self.room_palette(assets);
        let n = self.current().map(|r| r.animated.len()).unwrap_or(0);
        self.objects = vec![ObjectAnim::default(); n];
        self.using = None;
    }

    /// Some maps keep empty room slots that no door leads to (rooms 2 and 3 of a
    /// building's first level, room 3 of its second).
    pub fn room_in_use(&self, room: usize) -> bool {
        self.area.as_ref().and_then(|a| a.rooms.get(room)).is_some_and(|r| !r.statics.is_empty() || !r.animated.is_empty())
    }

    /// The next room in use from `from` in direction `dir` (+1 or -1), or `from` if none.
    pub fn step_room(&self, from: usize, dir: isize) -> usize {
        let mut r = from as isize + dir;
        while r >= 0 && (r as usize) < self.room_count() {
            if self.room_in_use(r as usize) {
                return r as usize;
            }
            r += dir;
        }
        from
    }

    /// `room`, or the nearest room in use after it (else before it).
    fn usable_room(&self, room: usize) -> usize {
        if self.room_in_use(room) || self.room_count() == 0 {
            return room;
        }
        let up = self.step_room(room, 1);
        if up != room {
            return up;
        }
        self.step_room(room, -1)
    }

    pub fn room_count(&self) -> usize {
        self.area.as_ref().map(|a| a.rooms.len()).unwrap_or(0)
    }

    /// The other end of a puzzle door: the door in its target room (word 9, low 4 bits)
    /// with the same pair number (word 9 >> 6), as `1622:087f` finds it (kinds 7-11).
    fn partner_door(&self, room: usize, door: usize) -> Option<(usize, usize)> {
        let area = self.area.as_ref()?;
        let target = area.rooms.get(room)?.statics.get(door)?.target as u16;
        let to = (target & 0xf) as usize;
        let i = area.rooms.get(to)?.statics.iter().position(|s| (7..12).contains(&s.kind) && (s.target as u16) >> 6 == target >> 6)?;
        Some((to, i))
    }

    /// Opens a solved puzzle door and its other end, as `12e0:0a24` does: object kind 7
    /// becomes 9, collision flag 0x8 becomes 0x4, and the picture becomes the open door of
    /// the room's view (0x30e = 782 in large rooms, 0x33c = 828 in small ones). Kept until
    /// the level is reloaded. With `go_through` (Enter on the solved screen, DS:0xb144) the
    /// player comes out of the other end.
    pub fn solve_door(&mut self, assets: &mut Assets, room: usize, door: usize, go_through: bool) {
        // 38e2:03bf: four times 100 points while the score sound plays (1a04:0d36)
        self.score += 400;
        let partner = self.partner_door(room, door);
        for (r, d) in [Some((room, door)), partner].into_iter().flatten() {
            self.open_door(r, d);
        }
        if go_through {
            if let (Some((r, d)), Some(mut p)) = (partner, self.player.take()) {
                self.come_out_of_door(assets, r, d, &mut p);
                self.player = Some(p);
            }
        }
    }

    fn open_door(&mut self, r: usize, d: usize) {
        let large = self.room_kind(r) == Some(ViewKind::Large);
        let Some(area) = self.area.as_mut() else { return };
        let Some(s) = Rc::make_mut(area).rooms.get_mut(r).and_then(|r| r.statics.get_mut(d)) else { return };
        if s.kind == 7 {
            s.kind = 9;
            s.coll_flags = (s.coll_flags & !coll::CLOSED_DOOR) | coll::OPEN_DOOR;
            s.sprite = ResourceId(if large { 782 } else { 828 });
        }
    }

    /// Moves the player into a room, coming out of one of its doors.
    fn come_out_of_door(&mut self, assets: &mut Assets, room: usize, door: usize, p: &mut Player) {
        self.enter_room(assets, room);
        let Some(view) = self.view() else { return };
        let (kind, w) = (view.kind, view.script.size(42).0);
        let Some(d) = self.current().and_then(|r| r.statics.get(door)).cloned() else { return };
        p.x = d.coll.x as i32 + d.coll.w as i32 / 2 - w / 2 - 4;
        p.floor = kind.floor_of_rect(d.coll.y);
        p.y = kind.floor_y(p.floor);
        p.y_set = false;
        p.set(st::OUT_OF_OPEN_DOOR);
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
        // the status bar's pictures (loaded at the start, 1a04:025b) and the area's part
        // icons (153f:0000) bring their colours before the room's
        assets.apply_group_palette(&mut p, ResourceId(crate::status::PICTURES));
        assets.apply_group_palette(&mut p, ResourceId(self.status.icon_group));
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
            fresh.score = self.score;
            fresh.races_won = self.races_won;
            fresh.area_colors = self.area_colors;
            fresh.chosen = self.chosen;
            fresh.levels = std::mem::take(&mut self.levels);
            for (b, old) in fresh.best.iter_mut().zip(self.best) {
                *b = (*b).max(old);
            }
            fresh.player_name = std::mem::take(&mut self.player_name);
            *self = fresh;
        } else {
            self.room = self.usable_room(self.room.min(self.room_count().saturating_sub(1)));
            self.room_changed(assets);
        }
        self.player = None;
        self.pending = None;
        self.station_return = None;
        self.music = None;
    }

    fn enter_room(&mut self, assets: &mut Assets, room: usize) {
        if room < self.room_count() {
            self.room = room;
            self.room_changed(assets);
            self.bananas.clear();
            self.room_music(assets);
            // 12e0:096a draws the whole bar again
            self.status.redraw();
        }
    }

    /// Starts the building's music and room sounds (`12e0:0820`, then the room entry).
    pub fn start_music(&mut self, assets: &Assets) {
        self.music = Some(WarehouseMusic::new(assets, self.level / 5));
        self.room_music(assets);
    }

    /// `1622:0411`: the music's layers for the room and its chimps.
    fn room_music(&mut self, assets: &Assets) {
        let chimps = self.chimps.iter().filter(|c| c.room == self.room).count();
        let (room, level) = (self.room, self.level % 5);
        if let Some(m) = self.music.as_mut() {
            m.enter_room(assets, room, chimps, level);
        }
    }

    /// `12e0:09aa`: a puzzle stops the music.
    pub fn pause_music(&mut self) {
        if let Some(m) = self.music.as_ref() {
            m.pause();
        }
    }

    /// Back from a puzzle: the room is entered again.
    pub fn resume_music(&mut self, assets: &Assets) {
        self.room_music(assets);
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
            self.chimps.push(Chimp { e, room, idle: 0, pending: None, held: None, target: None });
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
        self.status.values([self.parts_needed(), self.bananas_left, self.score]);
        if let Some((_, left)) = self.message.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.message = None;
            }
        }
        if self.in_tech() {
            self.tech_frame(assets);
            return;
        }
        if self.in_race() {
            self.race_frame(assets);
            return;
        }
        self.animate_objects();
        if let Some(back) = self.station_return {
            if self.station_frame(assets, input) {
                // 2dee:0e4a, state 8: back down the green pipe
                self.station = None;
                self.station_return = None;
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
            if let Some(door) = room.statics.iter().position(|s| {
                s.coll_flags & (coll::OPEN_DOOR | coll::CLOSED_DOOR) != 0
                    && kind.floor_of_rect(s.coll.y) == floor
                    && (cx - (s.coll.x as i32 + s.coll.w as i32 / 2)).abs() <= DOOR_REACH
            }) {
                let d = &room.statics[door];
                let open = d.coll_flags & coll::OPEN_DOOR != 0;
                p.x = d.coll.x as i32 + d.coll.w as i32 / 2 - p.width() / 2;
                p.set(if open { st::INTO_OPEN_DOOR } else { st::INTO_CLOSED_DOOR });
                self.pending = Some(Pending::Puzzle { open, door });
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
        if p.is_standing() && input.down {
            let cx = p.center_x();
            if let Some(pk) = self.packages[self.room].iter().find(|k| k.floor == floor && cx >= k.x - 3 && cx <= k.x + k.w + 3) {
                self.picking = Some((pk.x, pk.floor));
                p.set(if p.facing_left() { st::PICK_UP_L } else { st::PICK_UP_R });
            }
        }
        let mut input = input;
        input.throw &= self.bananas_left > 0;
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
        let cx = p.center_x();
        let touching = |a: &&tlc::area::AnimatedObject| {
            on_floor(a.coll.y) && cx + HALF_BODY > a.coll.x as i32 && cx - HALF_BODY < (a.coll.x + a.coll.w) as i32
        };
        if let Some((i, a)) = room
            .animated
            .iter()
            .enumerate()
            .find(|(_, a)| a.coll_flags & (coll::PADDLE_L | coll::PADDLE_R) != 0 && touching(a))
        {
            if let Some(next) = paddle_state(p.state, a.coll_flags, input) {
                p.object_x = Some(a.coll.x as i32);
                self.using = Some(i);
                p.set(next);
            }
        } else if p.state == st::LAND_L {
            // state 20's entry for a trampoline (0x100) under the landing
            if let Some((i, a)) = room.animated.iter().enumerate().find(|(_, a)| a.coll_flags & coll::TRAMPOLINE != 0 && touching(a)) {
                p.object_x = Some(a.coll.x as i32);
                self.using = Some(i);
                p.set(st::TRAMPOLINE_LAND_L);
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
                    self.bananas_left = self.bananas_left.saturating_sub(1);
                    if self.bananas_left == 0 && !self.packages.iter().flatten().any(|k| k.part == BANANAS) {
                        for _ in 0..self.banana_packages {
                            self.place_elsewhere(BANANAS);
                        }
                    }
                    if let Some(v) = Self::entity_view(&self.banana_views, kind) {
                        let mut b = Player::new(v.script.clone(), p.x + dx, p.y, state);
                        b.floor = p.floor;
                        b.y_set = false;
                        self.bananas.push(Banana { e: b });
                    }
                }
                Event::PickUp => {
                    if let Some((x, f)) = self.picking.take() {
                        let list = &mut self.packages[self.room];
                        if let Some(i) = list.iter().position(|k| k.x == x && k.floor == f) {
                            let k = list.remove(i);
                            if k.part == BANANAS {
                                // 12e0:0aea
                                self.bananas_left += BANANAS_PER_PACKAGE;
                            } else {
                                let before = self.parts_needed();
                                self.parts.push(k.part);
                                let items = self.status_items();
                                self.status.added(&items);
                                if before > 0 && self.parts_needed() == 0 {
                                    self.hint(assets, HINT_ALL_PARTS);
                                }
                            }
                        }
                    }
                }
                Event::BananaGone | Event::DropPart => {}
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
                        Some(Pending::Puzzle { open: true, door }) => match self.partner_door(self.room, door) {
                            // An open door leads to its other end.
                            Some((r, d)) => self.come_out_of_door(assets, r, d, p),
                            None => p.set(st::OUT_OF_OPEN_DOOR),
                        },
                        Some(Pending::Puzzle { open: false, door }) => {
                            // A closed door asks for a puzzle; the player is back in front of
                            // the door when the puzzle screen closes.
                            self.puzzle_request = Some((self.room, door));
                            p.set(st::OUT_OF_CLOSED_DOOR);
                        }
                        Some(Pending::Pipe) => {
                            self.station_return = Some(self.room);
                            self.enter_room(assets, TUBE_STATION);
                            self.open_station(assets);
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

    /// The player's progress for their saved record.
    pub fn to_save(&self, record: u16, puzzles: Vec<Vec<bool>>) -> crate::save::SaveGame {
        crate::save::SaveGame {
            name: self.player_name.clone(),
            score: self.score,
            record,
            building: if self.chosen { (self.level / 5) as i16 } else { -1 },
            level: if self.chosen { (self.level % 5) as i16 } else { 0 },
            best: self.best,
            puzzles,
            races_won: self.races_won,
            area_colors: self.area_colors,
            levels: self.levels.clone(),
        }
    }

    /// `2b5a:0198`: a saved game's score, races and colours.
    pub fn restore(&mut self, g: &crate::save::SaveGame) {
        self.player_name = g.name.clone();
        self.score = g.score;
        self.best = g.best;
        self.races_won = g.races_won;
        self.area_colors = g.area_colors;
        self.levels = g.levels.clone();
        self.chosen = g.building >= 0;
    }

    /// The palette of what is on screen, for a message box over it.
    pub fn screen_palette(&self) -> Palette {
        self.tech_palette()
            .or_else(|| self.in_race().then(|| self.race_palette()).flatten())
            .or_else(|| self.station_palette())
            .unwrap_or_else(|| self.palette.clone())
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        if self.in_tech() {
            // full screen, no status bar
            self.draw_tech(assets, scr);
            return;
        }
        let pal = if self.in_race() {
            self.draw_race(assets, scr);
            self.race_palette().unwrap_or_else(|| self.palette.clone())
        } else {
            self.draw_room(assets, scr);
            self.draw_station(assets, scr);
            self.station_palette().unwrap_or_else(|| self.palette.clone())
        };
        let items = self.status_items();
        self.status.draw(assets, scr, &pal, &items, scr.mouse());
    }

    fn draw_room(&self, assets: &mut Assets, scr: &Screen) {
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
        let base = kind.grid().sprite;
        for k in self.packages.get(self.room).cloned().unwrap_or_default() {
            let recycled = k.part != BANANAS && self.part_flags.get(k.part as usize).is_some_and(|f| f & 0x4000 != 0);
            let id = ResourceId(base + recycled as u16);
            if let Some(s) = assets.sprite(PicRef { id, sub: None }, &pal) {
                scr.draw(&s, vec2(k.x as f32, k.y as f32));
            }
        }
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
            if chimp::walking(c.e.state) {
                let cx = c.e.center_x();
                if let Some(k) = self.packages[here].iter().find(|k| {
                    k.floor == c.e.floor && (k.part == BANANAS || c.held.is_none()) && crossed(before, cx, k.x as i16, k.w as i16)
                }) {
                    c.target = Some((k.x, k.floor));
                    c.e.set(if c.e.facing_left() { chimp::PICK_UP_L } else { chimp::PICK_UP_R });
                }
            }
            for event in std::mem::take(&mut c.e.events) {
                if event == Event::PickUp {
                    if let Some((x, f)) = c.target.take() {
                        if let Some(i) = self.packages[here].iter().position(|k| k.x == x && k.floor == f) {
                            let k = self.packages[here].remove(i);
                            if std::env::var_os("SSG_TRACE_STATES").is_some() {
                                eprintln!("chimp picked up package {} at x {} floor {}", k.part, k.x, k.floor);
                            }
                            if k.part == BANANAS {
                                self.place_elsewhere(BANANAS);
                            } else if let Some(old) = c.held.replace(k.part) {
                                self.place_elsewhere(old);
                            }
                        }
                    }
                }
                if event == Event::DropPart {
                    if let Some(part) = c.held.take() {
                        self.drop_package(here, c.e.center_x(), c.e.floor, part);
                    }
                }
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
                    // The chimp grabs one of the player's parts at random.
                    if !self.parts.is_empty() {
                        let i = self.rng.next() as usize % self.parts.len();
                        let part = self.parts[i];
                        self.off_vehicle(part);
                        self.parts.remove(i);
                        if let Some(old) = c.held.replace(part) {
                            self.place_elsewhere(old);
                        }
                        let items = self.status_items();
                        self.status.removed(&items, i);
                    }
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
    pub const PICK_UP_L: usize = 28;
    pub const PICK_UP_R: usize = 29;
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

/// The original's 0x96 frames of safety after a hit.
const SAFE_AFTER_HIT: u32 = 0x96;

struct Chimp {
    e: Player,
    room: usize,
    /// Part the chimp carries (dropped when it eats a banana).
    held: Option<u16>,
    /// Package it is picking up.
    target: Option<(i32, i32)>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paddles_follow_the_state_tables() {
        let left_run = Input { left: true, run: true, ..Default::default() };
        let left = Input { left: true, ..Default::default() };
        let right_run = Input { right: true, run: true, ..Default::default() };
        // running left onto a left paddle flings, walking hops, the other paddle does nothing
        assert_eq!(paddle_state(st::RUN_L, coll::PADDLE_L, left_run), Some(st::PADDLE_UP_L));
        assert_eq!(paddle_state(st::WALK_L, coll::PADDLE_L, left), Some(st::PADDLE_HOP_L));
        assert_eq!(paddle_state(st::RUN_L, coll::PADDLE_R, left_run), None);
        assert_eq!(paddle_state(st::RUN_R, coll::PADDLE_R, right_run), Some(st::PADDLE_UP_R));
        // standing hops either way; landing flings when the paddle tips the way the player faces
        assert_eq!(paddle_state(st::FACE_R, coll::PADDLE_L, Input::default()), Some(st::PADDLE_HOP_L));
        assert_eq!(paddle_state(st::LAND_L, coll::PADDLE_L, Input::default()), Some(st::PADDLE_LAND_UP_L));
        assert_eq!(paddle_state(st::LAND_R, coll::PADDLE_L, Input::default()), Some(st::PADDLE_LAND_HOP_R));
        assert_eq!(paddle_state(st::LAND_R, coll::PADDLE_R, Input::default()), Some(st::PADDLE_LAND_UP_R));
    }
}
