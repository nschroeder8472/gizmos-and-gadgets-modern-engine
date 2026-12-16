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
    area::{CollRef, Rect16, Room},
    Area, Eseq, Palette, ResourceId,
};

use crate::anim::{Rng, FRAME_SECONDS};
use crate::assets::{Assets, PicRef};
use crate::player::{st, Event, Input, Player, IMPATIENT_FRAMES};
use crate::screen::Screen;
use crate::sound::WarehouseMusic;

mod air;
mod ending;
mod race;
mod resume;
mod tech;
mod station;
use crate::status::{Action as StatusAction, Item as StatusItem, StatusBar};

pub use crate::exe::AREA_COUNT;

const FLOOR_TOP: i32 = 9;

/// Room object collision flags (Win32 notes); the player's state tables test them all.
#[allow(dead_code)]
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
    /// Paddles: the low end lies to the right (0x200) or to the left (0x400).
    pub const PADDLE_R: u16 = 0x200;
    pub const PADDLE_L: u16 = 0x400;
    /// Set for the player over a package (not an object flag).
    pub const PACKAGE: u16 = 0x800;
    /// Set for the player touching a chimp facing left or right.
    pub const CHIMP_LEFT: u16 = 0x1000;
    pub const CHIMP_RIGHT: u16 = 0x2000;
}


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

/// Whether the player's centre passed over `x..x + w` while moving from `from` to `to`.
fn crossed(from: i32, to: i32, x: i16, w: i16) -> bool {
    let (lo, hi) = (from.min(to), from.max(to));
    let (a, b) = (x as i32 + 1, (x + w) as i32 - 1);
    lo <= b && hi >= a
}

/// What the player touches this frame (`1adb:03b0`).
#[derive(Clone, Copy, Debug, Default)]
struct Touch {
    flags: u16,
    /// The object hit: a door, hole, vent, trampoline or paddle.
    object: Option<CollRef>,
    /// The package under the player: (x, floor).
    package: Option<(i32, i32)>,
    /// The chimp running into the player.
    chimp: Option<usize>,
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
    /// Message boxes waiting to be shown over the screen, first first; the game stops
    /// while one is up, as in the original's modal `3f56:0b1c`.
    pub messages: Vec<Message>,
    /// Hints put off (`3060:0037`, at most five): id, ticks left, and what keeps it
    /// from showing.
    hint_queue: Vec<(u16, u32, HintIf)>,
    /// DS:0x458a: the player has left the tube station since the building began.
    pub(super) left_station: bool,
    /// DS:0x458c: the player has come out of a puzzle door (`18f5:04cf`).
    pub(super) door_used: bool,
    /// A closed puzzle door the player walked into: (room, static object index).
    pub puzzle_request: Option<(usize, usize)>,
    chimp_views: Vec<View>,
    banana_views: Vec<View>,
    chimps: Vec<Chimp>,
    /// Parts the chimps carry, with the chimp (index in `chimps`) carrying each: one list
    /// for all chimps, in the order they got them (DS:0x5aec, `2a80:0635`).
    chimp_parts: Vec<(u16, usize)>,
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
    /// New player hints already shown (DS:0x45a4, kept with the player).
    pub hints_shown: Vec<u16>,
    /// DS:0x52: the Options menu's "New Player Hints" off.
    pub hints_off: bool,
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
    /// The ending has been watched: the game is saved and the program ends.
    pub game_over: bool,
    /// DS:0x4562: the player's name, shown on the race board.
    pub player_name: String,
    /// Banana packages put down at the start, put down again when all are used up.
    banana_packages: usize,
    /// Package the player is picking up.
    picking: Option<(i32, i32)>,
    /// The chimp that knocked the player over (DS:0x7a8a word 0x37).
    hit_by: Option<usize>,
    /// The player's state tables (DS:0x127e).
    state_table: Rc<crate::player_table::StateTable>,
    /// The chimps' tables (DS:0x1d2e and 0x1f10).
    chimp_tables: Rc<crate::player_table::ChimpTables>,
    /// Game frames without a key held (the idle key comes once, `198d:02b8`).
    key_idle: u32,
    /// DS:0x459c and 0x47e0: per building, the level left in progress.
    pub levels: [Option<crate::save::LevelState>; 3],
    /// The kept state this level was resumed from (for the words the engine does not model).
    resumed: Option<crate::save::LevelState>,
}

/// A message box for the main loop to show.
pub enum Message {
    /// A new player hint: the message resource.
    Hint(u16),
    /// A box with an optional title (empty for none) and its text.
    Text { title: Vec<u8>, body: Vec<u8> },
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
/// "Go through the gray doors to get puzzles..." (60 seconds into the room loop).
const HINT_DOORS: u16 = 0x1048;
/// The first part picked up that the vehicle needs, or one it does not (a decoration).
const HINT_NEEDED_PART: u16 = 0x104a;
const HINT_DECORATION: u16 = 0x1044;
/// "You just used your last banana."
const HINT_NO_BANANAS: u16 = 0x1051;
/// The warehouse's moving hint, with chimps (the engine always has them).
const HINT_MOVING: u16 = 0x104b;

/// What keeps a hint put off from showing (its flag word, `3060:0037`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HintIf {
    Always,
    /// DS:0x458a.
    NotLeftStation,
    /// DS:0x458c.
    NoDoorUsed,
}
/// "You've collected all the parts you need for your vehicle!..."
const HINT_ALL_PARTS: u16 = 0x1050;
/// "You already have 2 types of that part..."
const HINT_TWO_OF_KIND: u16 = 0x1047;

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
        // Chimps of the first three levels of a building (DS:0x44 < 3), then the other kind
        // (`2a80:051e`, `2a80:0635`).
        let chimp_set = if level % 5 < 3 {
            [(ViewKind::Large, 0x103f, 0x1041), (ViewKind::Small, 0x1040, 0x1042)]
        } else {
            [(ViewKind::Large, 0x103b, 0x103d), (ViewKind::Small, 0x103c, 0x103e)]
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
            chimp_parts: Vec::new(),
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
            hints_off: false,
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
            game_over: false,
            best: { let mut b = [-1i8; 3]; b[(level / 5).min(2)] = (level % 5) as i8 - 1; b },
            player_name: String::new(),
            banana_packages: 0,
            picking: None,
            hit_by: None,
            state_table: Rc::new(crate::player_table::StateTable::load(&assets.exe)),
            chimp_tables: Rc::new(crate::player_table::ChimpTables::load(&assets.exe)),
            key_idle: 0,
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
            messages: Vec::new(),
            hint_queue: Vec::new(),
            left_station: false,
            door_used: false,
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

    /// A new player hint (`3060:013b`), once for a player: a message box titled "New
    /// Player Hint" with the sound 0x1056.
    fn hint(&mut self, _assets: &Assets, id: u16) {
        self.show_hint(id);
    }

    /// `3060:013b`: shown unless hints are off or it was shown before; either way it
    /// counts as shown from then on.
    fn show_hint(&mut self, id: u16) {
        if self.hints_shown.contains(&id) {
            return;
        }
        self.hints_shown.push(id);
        if !self.hints_off {
            self.messages.push(Message::Hint(id));
        }
    }

    /// The first puzzle's hint (0x1052), which every puzzle module asks for as it opens:
    /// true the first time.
    pub fn first_puzzle_hint(&mut self) -> bool {
        const FIRST_PUZZLE: u16 = 0x1052;
        if self.hints_shown.contains(&FIRST_PUZZLE) {
            return false;
        }
        self.hints_shown.push(FIRST_PUZZLE);
        !self.hints_off
    }

    /// `3060:0037`: a hint shown `ticks` ticks later unless `cond` holds then; one not
    /// shown yet, and at most five waiting.
    fn hint_after(&mut self, id: u16, ticks: u32, cond: HintIf) {
        if !self.hints_shown.contains(&id) && self.hint_queue.len() < 5 {
            self.hint_queue.push((id, ticks, cond));
        }
    }

    /// `3060:00bc`, each frame of the room and station loops: the hint due first, once
    /// its time has passed, shows unless its condition holds.
    fn hint_queue_frame(&mut self) {
        for h in self.hint_queue.iter_mut() {
            h.1 = h.1.saturating_sub(crate::anim::TICKS_PER_FRAME);
        }
        let Some(i) = (0..self.hint_queue.len()).min_by_key(|&i| self.hint_queue[i].1) else { return };
        if self.hint_queue[i].1 > 0 {
            return;
        }
        let (id, _, cond) = self.hint_queue.remove(i);
        let blocked = match cond {
            HintIf::Always => false,
            HintIf::NotLeftStation => self.left_station,
            HintIf::NoDoorUsed => self.door_used,
        };
        if !blocked {
            self.show_hint(id);
        }
    }

    /// `3060:01fb`: the room loop ends (a puzzle, the tube station, a race), and the hints
    /// waiting are dropped.
    pub(super) fn drop_waiting_hints(&mut self) {
        self.hint_queue.clear();
    }

    /// `12e0:0619`: the room loop begins, and puts off the doors hint by 60 seconds.
    pub fn room_loop_begins(&mut self) {
        self.hint_after(HINT_DOORS, 0x2238, HintIf::NoDoorUsed);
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

    /// Indices in the carried list of the parts of `part`'s kind (none for bananas).
    fn carried_of_kind(&self, part: u16) -> Vec<usize> {
        let Some(kind) = (part != BANANAS).then(|| self.part_defs.get(part as usize).map(|d| d.kind)).flatten() else {
            return Vec::new();
        };
        (0..self.parts.len()).filter(|&i| self.part_defs.get(self.parts[i] as usize).is_some_and(|d| d.kind == kind)).collect()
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
        self.door_used = true;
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
            fresh.messages.clear();
            fresh.score = self.score;
            fresh.races_won = self.races_won;
            fresh.area_colors = self.area_colors;
            fresh.chosen = self.chosen;
            fresh.levels = std::mem::take(&mut self.levels);
            for (b, old) in fresh.best.iter_mut().zip(self.best) {
                *b = (*b).max(old);
            }
            fresh.player_name = std::mem::take(&mut self.player_name);
            fresh.hints_shown = std::mem::take(&mut self.hints_shown);
            fresh.hints_off = self.hints_off;
            // DS:0x458a and 0x458c last through a building (12e0:0619 clears 0x458a at
            // its first level)
            if self.level / 5 == fresh.level / 5 && !fresh.level.is_multiple_of(5) {
                fresh.left_station = self.left_station;
                fresh.door_used = self.door_used;
            }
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

    /// A chimp's y on a floor (`2a80:0784`): the first three levels' chimps (frames 103f)
    /// stand 28 + 52 x floor in a three-floor room and 15 + 26 x floor in a six-floor one,
    /// the others (103b) 24 and 14.
    fn chimp_y(level: usize, kind: ViewKind, floor: i32) -> i32 {
        let early = level % 5 < 3;
        match (kind, early) {
            (ViewKind::Large, true) => 28 + 52 * floor,
            (ViewKind::Large, false) => 24 + 52 * floor,
            (ViewKind::Small, true) => 15 + 26 * floor,
            (ViewKind::Small, false) => 14 + 26 * floor,
        }
    }

    /// Places the area's chimps as the original does (`2a80:0784`): each listed room gets
    /// one on a random floor, facing forward at x 10 or 300 (even odds); its first think
    /// then sends it left or right.
    fn place_chimps(&mut self, assets: &mut Assets) {
        self.chimps.clear();
        self.chimp_parts.clear();
        let rooms = assets.exe.chimp_rooms(self.level).unwrap_or_default();
        for room in rooms {
            let room = room as usize;
            let Some(kind) = self.room_kind(room) else { continue };
            let Some(view) = Self::entity_view(&self.chimp_views, kind) else { continue };
            let floors = if kind == ViewKind::Large { 3 } else { 6 };
            let floor = (self.rng.next() % floors) as i32;
            let x = if self.rng.next() % 100 < 50 { 10 } else { 300 };
            let mut e = Player::new(view.script.clone(), x, Self::chimp_y(self.level, kind, floor), chimp::FORWARD);
            e.floor = floor;
            e.y_set = false;
            self.chimps.push(Chimp { e, room, pending: None, target: None, door_timer: -1, wall: 0, found: None, using: None, last_vent: None });
        }
    }

    /// The menu bar is up (`12e0:096a` to `12e0:09aa`): in the warehouse and the tube
    /// station, not the Technology Center or a race.
    pub fn has_menu_bar(&self) -> bool {
        !self.in_tech() && !self.in_race() && self.area.is_some()
    }

    /// In the room loop (`12e0:0619`), the only screen that acts on "Return to Technology
    /// Center" and "Start New Player" (its key table has events 0x17a2 and 0x17a3).
    pub fn in_room_loop(&self) -> bool {
        self.has_menu_bar() && !self.in_tube_station()
    }

    pub fn in_tube_station(&self) -> bool {
        self.station_return.is_some()
    }

    /// Puts the player in the current room: down the green pipe if it has one, else out of
    /// its open door, else standing on the bottom floor.
    pub fn spawn_player(&mut self) {
        self.room_loop_begins();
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

    /// Test hook: moves the first chimp to this room, walking left from `x` on `floor`.
    pub fn place_chimp(&mut self, floor: i32, x: i32) {
        let Some(kind) = self.view().map(|v| v.kind) else { return };
        let room = self.room;
        if let Some(c) = self.chimps.first_mut() {
            c.room = room;
            c.e.x = x;
            c.e.y = Self::chimp_y(self.level, kind, floor);
            c.e.floor = floor;
            c.e.y_set = false;
            c.e.set(chimp::WALK_L);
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
        // 198d:02b8 sets DS:0x16cf while a direction key is held (DS:0x218), and the
        // frame's 1a04:0b69 then draws the labels and numbers over a part's name; here a
        // picked-up part's name stays its time instead (StatusBar::tick).
        if input.left || input.right || input.up || input.down || input.jump {
            self.status.redraw();
        }
        self.status.tick();
        self.status.values([self.parts_needed(), self.bananas_left, self.score]);
        if !self.in_race() && !self.in_tech() {
            self.hint_queue_frame();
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
                self.left_station = true;
                self.enter_room(assets, back);
                self.room_loop_begins();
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
        let chimps_here = self.chimps.iter().filter(|c| c.room == self.room).count();
        self.chimps_frame();
        if let Some(kind) = self.view().map(|v| v.kind) {
            self.bananas_frame(kind);
        }
        // a chimp coming or going changes the music's layers (2a80:032f, 1622:0411)
        if self.chimps.iter().filter(|c| c.room == self.room).count() != chimps_here {
            self.room_music(assets);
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

    /// `1adb:03b0`: what the player's frame touches on its floor: a package (0x800), then
    /// the first object of the floor's collision list it overlaps.
    fn player_touches(&self, room: &Room, p: &Player) -> Touch {
        let mut t = Touch::default();
        // another entity: the first chimp of the room on this floor whose frame overlaps;
        // 0x1000 when it faces left, 0x2000 right
        if p.collides {
            if let Some((i, c)) = self.chimps.iter().enumerate().find(|(_, c)| {
                c.room == self.room && c.e.collides && !c.e.hidden && c.e.floor == p.floor && overlap(&c.e, p, 0)
            }) {
                t.flags |= if c.e.facing_left() { coll::CHIMP_LEFT } else { coll::CHIMP_RIGHT };
                t.chimp = Some(i);
            }
        }
        let o = Self::touches(room, self.packages.get(self.room).map(Vec::as_slice).unwrap_or(&[]), p);
        Touch { flags: t.flags | o.flags, chimp: t.chimp, ..o }
    }

    /// The package and room-object part of `1adb:03b0` for any entity.
    fn touches(room: &Room, packages: &[Package], p: &Player) -> Touch {
        let mut t = Touch::default();
        let (px, pw) = (p.x, p.width());
        let overlaps = |x: i16, w: i16| (x as i32) < px + pw && px < (x + w) as i32;
        if let Some(k) = packages.iter().find(|k| k.floor == p.floor && k.x < px + pw && px < k.x + k.w) {
            t.flags |= coll::PACKAGE;
            t.package = Some((k.x, k.floor));
        }
        let list = room.collisions.get(p.floor.max(0) as usize).map(Vec::as_slice).unwrap_or(&[]);
        for &c in list {
            let (flags, r) = match c {
                CollRef::Static(i) => room.statics.get(i).map(|o| (o.coll_flags, o.coll)),
                CollRef::Animated(i) => room.animated.get(i).map(|o| (o.coll_flags, o.coll)),
            }
            .unwrap_or((0, Rect16 { x: 0, y: 0, w: 0, h: 0 }));
            if !overlaps(r.x, r.w) {
                continue;
            }
            t.flags |= flags;
            if flags & (0x4c | 0x30 | 0x780 | coll::HOLE_TO_ROOM) != 0 {
                t.object = Some(c);
                return t;
            }
            if flags & coll::HOLE != 0 {
                t.object = Some(c);
                // a hole reaching out only ahead of the player hides the rest
                let sticks_left = (r.x as i32) < px;
                let sticks_right = px + pw < (r.x + r.w) as i32;
                let dir = p.script.states.get(p.state).map(|s| s.direction).unwrap_or(0);
                if (sticks_right && !sticks_left && dir == -1) || (sticks_left && !sticks_right && dir == 1) {
                    t.flags &= coll::HOLE;
                }
                return t;
            }
        }
        t
    }

    /// The keys as the original reads them (`198d:02b8`); the jump key is up with the
    /// direction faced.
    fn player_keys(&mut self, p: &Player, input: Input) -> u16 {
        use crate::player_table::key;
        let mut k = 0;
        for (on, bit) in [(input.left, key::LEFT), (input.right, key::RIGHT), (input.up || input.jump, key::UP), (input.down, key::DOWN), (input.run, key::RUN), (input.throw, key::THROW)] {
            if on {
                k |= bit;
            }
        }
        if input.jump && !input.left && !input.right {
            // even states from 2 on face left
            k |= if p.state >= 2 && p.state % 2 == 0 { key::LEFT } else { key::RIGHT };
        }
        if k == 0 {
            self.key_idle += 1;
            if self.key_idle == IMPATIENT_FRAMES {
                k = key::IDLE;
            }
        } else {
            self.key_idle = 0;
        }
        k
    }

    /// Enters the state the table chose, with what it needs from the objects touched.
    fn player_enter(&mut self, room: &Room, kind: ViewKind, p: &mut Player, next: usize, t: &Touch) {
        let object = |c: Option<CollRef>| match c {
            Some(CollRef::Static(i)) => room.statics.get(i).map(|o| (i, o.coll, o.target)),
            Some(CollRef::Animated(i)) => room.animated.get(i).map(|o| (i, o.coll, 0)),
            None => None,
        };
        match next {
            st::INTO_OPEN_DOOR | st::INTO_CLOSED_DOOR => {
                if let Some((door, r, _)) = object(t.object) {
                    p.x = r.x as i32 + r.w as i32 / 2 - p.width() / 2;
                    self.pending = Some(Pending::Puzzle { open: next == st::INTO_OPEN_DOOR, door });
                }
            }
            st::PIPE_UP => self.pending = Some(Pending::Pipe),
            st::HIT_L..=51 => self.hit_by = t.chimp,
            st::PICK_UP_L | st::PICK_UP_R => self.picking = t.package,
            st::DOOR_L | st::DOOR_R => {
                if let Some((_, _, target)) = object(t.object) {
                    self.pending = Some(Pending::Door { room: (target & 0xf) as usize, through_left: next == st::DOOR_L });
                }
            }
            st::FALL_L | st::FALL_R | st::FALL_OUT_L | st::FALL_OUT_R => {
                if let Some((_, r, target)) = object(t.object) {
                    p.hole_cx = Some(r.x as i32 + r.w as i32 / 2);
                    if matches!(next, st::FALL_OUT_L | st::FALL_OUT_R) {
                        self.pending = Some(Pending::Hole { room: (target & 0xf) as usize });
                    }
                }
            }
            st::VENT_L..=67 => {
                if let Some(Some((i, o))) = matches!(t.object, Some(CollRef::Animated(_))).then(|| object(t.object).and_then(|(i, _, _)| room.animated.get(i).map(|o| (i, o)))) {
                    // ALIGN_OBJECT measures from the object's picture (`gfx`), not its
                    // collision box: the vent's y - 9 is the player's floor y
                    p.object_x = Some(o.gfx.x as i32);
                    p.object_y = Some(o.gfx.y as i32);
                    self.using = Some(i);
                }
            }
            _ => {}
        }
        let _ = kind;
        p.set(next);
    }

    /// `18f5:029b`: a jump started over a room's jump-table spot becomes another jump
    /// (onto a trampoline): entries (state, x, new state, width, animated object).
    fn jump_spot(room: &Room, p: &Player, next: usize) -> Option<(usize, usize)> {
        let table = match next {
            12..=15 => &room.left_jumps,
            16 | 17 => &room.right_jumps,
            _ => return None,
        };
        let j = table.iter().find(|j| {
            j.level as i32 == p.floor && j.a as usize == next && p.x < (j.b + j.d) as i32 && (j.b as i32) < p.x + p.width()
        })?;
        Some((j.c.max(0) as usize, j.e.max(0) as usize))
    }

    fn player_frame(&mut self, assets: &mut Assets, room: &Room, kind: ViewKind, p: &mut Player, input: Input) {
        let mut input = input;
        input.throw &= self.bananas_left > 0;
        let mut touch = self.player_touches(room, p);
        // 18f5:029b: no chimp hits while the player is safe after one
        if self.safe_frames > 0 {
            touch.flags &= !(coll::CHIMP_LEFT | coll::CHIMP_RIGHT);
            touch.chimp = None;
        }
        let keys = self.player_keys(p, input);
        if keys != 0 && std::env::var_os("SSG_TRACE_KEYS").is_some() {
            eprintln!("keys {keys:#x} flags {:#x} state {} -> {:?}", touch.flags, p.state, self.state_table.lookup(p.state, keys, touch.flags));
        }
        if let Some(next) = self.state_table.lookup(p.state, keys, touch.flags) {
            let mut state = next.state;
            let mut spot = None;
            if let Some((to, obj)) = Self::jump_spot(room, p, state) {
                state = to;
                spot = Some(obj);
            }
            if state != p.state {
                let wait = p.wait;
                self.player_enter(room, kind, p, state, &touch);
                if let Some(t) = spot.and_then(|i| room.animated.get(i).map(|a| (i, a))) {
                    p.object_x = Some(t.1.gfx.x as i32);
                    p.object_y = Some(t.1.gfx.y as i32);
                    self.using = Some(t.0);
                }
                if next.keep_step {
                    p.wait = wait;
                }
            }
        }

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

        if p.is_walking() || p.is_jumping() {
            // Walls of this floor.
            // Only something on the side the player moves to stops it, so a player that
            // ends up overlapping a wall (a jump into it) can always step back out.
            let dx = p.last_dx;
            let ahead = |x: i32, w: i32| cx + HALF_BODY > x && cx - HALF_BODY < x + w && (x + w / 2 - (cx - dx)).signum() == dx.signum();
            // the original tests the frame's whole rectangle against a wall's (x, y, w, h)
            // (Win32 actor_process_obstacle_related), so the low walls by trampolines
            // (2 pixels at floor level) stop a walk but not a jump over them
            let (top, bottom) = p.frame_span_y();
            let level = |o: &tlc::area::LevelRecord| top < (o.c + o.e) as i32 && bottom > o.c as i32;
            if std::env::var_os("SSG_TRACE_WALLS").is_some() {
                eprintln!("state {} x {} frame y {top}..{bottom}", p.state, p.x);
            }
            let blocked = room.obstacles.iter().any(|o| o.level as i32 == floor && level(o) && ahead(o.b as i32, o.d as i32));
            // the original holds the player at the wall in the same state
            if blocked && p.last_dx != 0 {
                p.x -= p.last_dx;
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
                        let list = &self.packages[self.room];
                        let at = list.iter().position(|k| k.x == x && k.floor == f);
                        // 18f5:0002: a part of a kind carried twice stays where it is; the
                        // two carried blink in the bar (1a04:0690)
                        let same = at.map(|i| self.carried_of_kind(list[i].part)).unwrap_or_default();
                        if same.len() >= 2 {
                            let items = self.status_items();
                            self.status.flash(&items, same);
                            self.hint(assets, HINT_TWO_OF_KIND);
                        } else if let Some(i) = at {
                            let k = self.packages[self.room].remove(i);
                            if k.part == BANANAS {
                                // 12e0:0aea
                                self.bananas_left += BANANAS_PER_PACKAGE;
                            } else {
                                let before = self.parts_needed();
                                self.parts.push(k.part);
                                let items = self.status_items();
                                self.status.added(&items);
                                // 1834:0cef: put off by no time, so they come in turn
                                let needed = self.part_defs.get(k.part as usize).is_some_and(|d| d.needed);
                                self.hint_after(if needed { HINT_NEEDED_PART } else { HINT_DECORATION }, 0, HintIf::Always);
                                if before > 0 && self.parts_needed() == 0 {
                                    self.hint_after(HINT_ALL_PARTS, 0, HintIf::Always);
                                }
                            }
                        }
                    }
                }
                Event::BananaGone | Event::DropPart => {}
                Event::HitByChimp => self.hit_by_chimp(),
                Event::Hint(-1) => self.hint_after(HINT_MOVING, 5, HintIf::Always),
                Event::Hint(id) => self.hint_after(id as u16, 0, HintIf::Always),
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
                            self.drop_waiting_hints();
                            p.set(st::OUT_OF_CLOSED_DOOR);
                        }
                        Some(Pending::Pipe) => {
                            self.drop_waiting_hints();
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
            hints: std::array::from_fn(|i| self.hints_shown.contains(&(crate::save::FIRST_HINT + i as u16))),
            hints_off: self.hints_off,
            sound_off: crate::sound::muted(),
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
        self.hints_shown = (0..crate::save::HINT_COUNT as u16).filter(|&i| g.hints[i as usize]).map(|i| crate::save::FIRST_HINT + i).collect();
        self.hints_off = g.hints_off;
        // 2b5a:0198 copies DGROUP 0x7c to DS:0x1ad4: the player's sound setting
        crate::sound::set_muted(g.sound_off);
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
        // The tube station (0x2b, the paint colours) and the races load colours 0x20-0x3f
        // over the ones the bar's pictures and part icons use; with one hardware palette
        // the original shows the bar in those colours. The engine keeps the bar's own.
        let mut pal = pal;
        assets.apply_group_palette(&mut pal, ResourceId(crate::status::PICTURES));
        assets.apply_group_palette(&mut pal, ResourceId(self.status.icon_group));
        if self.in_ending() {
            return;
        }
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

    /// `18f5:0180`: the player's hit script reached HIT_BY_CHIMP: safe for 0x96 frames,
    /// and the chimp takes one of the player's parts at random. A chimp carries any number
    /// of parts, but the chimps together at most two of a kind: with two, the first of
    /// that kind they got goes to another room.
    fn hit_by_chimp(&mut self) {
        self.safe_frames = SAFE_AFTER_HIT;
        let Some(c) = self.hit_by.take() else { return };
        if self.parts.is_empty() || c >= self.chimps.len() {
            return;
        }
        // 18f5:0180 / 2bd4:0101: from a random entry on, the first part not on the vehicle;
        // parts on the vehicle are safe, and with only those nothing is taken
        let n = self.parts.len();
        let start = self.rng.next() as usize % n;
        let Some(i) = (0..n).map(|k| (start + k) % n).find(|&i| !self.on_vehicle(self.parts[i])) else { return };
        let part = self.parts[i];
        self.parts.remove(i);
        let kind = self.part_defs.get(part as usize).map(|d| d.kind);
        let same: Vec<usize> = (0..self.chimp_parts.len())
            .filter(|&j| self.part_defs.get(self.chimp_parts[j].0 as usize).map(|d| d.kind) == kind)
            .collect();
        if same.len() >= 2 {
            // 153f:0276 (the first of the kind), 1834:0990, 1622:0f4e
            let (old, _) = self.chimp_parts.remove(same[0]);
            self.place_elsewhere(old);
        }
        // 1834:08d7
        self.chimp_parts.push((part, c));
        if std::env::var_os("SSG_TRACE_STATES").is_some() {
            eprintln!("chimp {c} took part {part}; chimps carry {:?}", self.chimp_parts);
        }
        let items = self.status_items();
        self.status.removed(&items, i);
    }

    /// Runs the chimps in the shown room; chimps elsewhere wait where they are.
    /// Every chimp moves each frame, in whatever room it is (`process_all_actors`): its
    /// collision flags (`1adb:03b0`, with the banana as its entity list), its think
    /// (`2a80:0112`), then its script.
    fn chimps_frame(&mut self) {
        self.safe_frames = self.safe_frames.saturating_sub(1);
        let Some(area) = self.area.clone() else { return };
        let here = self.room;
        let tables = self.chimp_tables.clone();
        let mut chimps = std::mem::take(&mut self.chimps);
        let trace = std::env::var_os("SSG_TRACE_CHIMPS").is_some();
        for (ci, c) in chimps.iter_mut().enumerate() {
            let before = c.e.state;
            let carrying = self.chimp_parts.iter().any(|&(_, o)| o == ci);
            let r = c.room;
            let Some(room) = area.rooms.get(r) else { continue };
            let kind = ViewKind::of(room);
            let Some(script) = Self::entity_view(&self.chimp_views, kind).map(|v| v.script.clone()) else { continue };
            if !Rc::ptr_eq(&c.e.script, &script) {
                c.e.script = script.clone();
            }
            let no_packages = Vec::new();
            let packages = self.packages.get(r).unwrap_or(&no_packages);
            let mut touch = Self::touches(room, packages, &c.e);
            if r == here && c.e.collides {
                if let Some(b) = self.bananas.iter().find(|b| b.e.collides && b.e.floor == c.e.floor && overlap(&c.e, &b.e, 0)) {
                    touch.flags |= if b.e.script.states.get(b.e.state).is_some_and(|s| s.direction < 0) { coll::CHIMP_LEFT } else { coll::CHIMP_RIGHT };
                }
            }
            if let Some((_, _, left)) = c.last_vent.as_mut() {
                *left = left.saturating_sub(1);
            }
            if let Some(next) = chimp_think(c, carrying, &tables, room, packages, touch.flags, &mut self.rng) {
                let usable = script.states.get(next).is_some_and(|s| !matches!(s.ops.as_slice(), [tlc::eseq::EOp::Cmd { cmd: tlc::eseq::cmd::END, .. }]));
                // the engine's own rule: not the same vent again straight away
                let vent = match touch.object {
                    Some(CollRef::Animated(i)) => Some(i),
                    _ => c.found,
                };
                let resting = matches!(next, chimp::VENT_L | chimp::VENT_R)
                    && matches!((c.last_vent, vent), (Some((vr, vi, left)), Some(v)) if vr == r && vi == v && left > 0);
                if usable && next != c.e.state && !resting {
                    if matches!(next, chimp::VENT_L | chimp::VENT_R) {
                        c.last_vent = vent.map(|v| (r, v, VENT_REST));
                    }
                    chimp_enter(c, room, kind, next, &touch, packages);
                }
            }
            c.e.step();
            if c.e.y_set {
                c.e.floor = kind.floor_of_y(c.e.y);
                c.e.y_set = false;
            }
            if chimp::on_floor(c.e.state) {
                c.e.y = Self::chimp_y(self.level, kind, c.e.floor);
            }
            if trace && c.e.state != before {
                eprintln!("chimp {ci} room {r} {before} -> {} x {} floor {}", c.e.state, c.e.x, c.e.floor);
            }
            // walls hold the chimp back; its think turns it round (word 0x19). Only a wall
            // on the side it moves to stops it, so one that starts inside a wall (x 300 is
            // past the right one) can walk out.
            c.wall = 0;
            if c.e.last_dx != 0 {
                let (cx, floor, dx) = (c.e.center_x(), c.e.floor, c.e.last_dx);
                let (top, bottom) = c.e.frame_span_y();
                let ahead = |o: &&tlc::area::LevelRecord| {
                    let mid = o.b as i32 + o.d as i32 / 2;
                    o.level as i32 == floor
                        && top < (o.c + o.e) as i32
                        && bottom > o.c as i32
                        && cx + HALF_BODY > o.b as i32 && cx - HALF_BODY < (o.b + o.d) as i32 && (mid - (cx - dx)).signum() == dx.signum()
                };
                if room.obstacles.iter().find(ahead).is_some() {
                    c.wall = dx.signum();
                    c.e.x -= dx;
                }
            }
            for event in std::mem::take(&mut c.e.events) {
                if event == Event::BananaGone {
                    // END_BANANA_C: the chimp has the banana
                    let hit = self.bananas.iter().position(|b| b.e.floor == c.e.floor && overlap(&c.e, &b.e, 0));
                    if r == here && !self.bananas.is_empty() {
                        self.bananas.remove(hit.unwrap_or(0));
                    }
                    // 1834:040c: the last banana is eaten
                    if self.bananas_left == 0 {
                        self.hint_after(HINT_NO_BANANAS, 0, HintIf::Always);
                    }
                }
                if event == Event::PickUp {
                    if let Some((x, f)) = c.target.take() {
                        // 2a80:0000: a chimp carrying nothing takes the package; 1834:08d7
                        // takes no third part of a kind, though the original takes the
                        // package away all the same and the part is lost: here it stays
                        let part = self.packages[r].iter().find(|k| k.x == x && k.floor == f).map(|k| k.part);
                        let kind = part.and_then(|p| self.part_defs.get(p as usize)).map(|d| d.kind);
                        let full = part != Some(BANANAS)
                            && self.chimp_parts.iter().filter(|&&(p, _)| self.part_defs.get(p as usize).map(|d| d.kind) == kind).count() >= 2;
                        let carrying = self.chimp_parts.iter().any(|&(_, o)| o == ci);
                        if let Some(i) = self.packages[r].iter().position(|k| k.x == x && k.floor == f).filter(|_| !full && !carrying) {
                            let k = self.packages[r].remove(i);
                            if std::env::var_os("SSG_TRACE_STATES").is_some() {
                                eprintln!("chimp picked up package {} at x {} floor {}", k.part, k.x, k.floor);
                            }
                            if k.part == BANANAS {
                                self.place_elsewhere(BANANAS);
                            } else {
                                self.chimp_parts.push((k.part, ci));
                            }
                        }
                    }
                }
                if event == Event::AnimateObject && r == here {
                    if let Some(o) = c.using.and_then(|i| self.objects.get_mut(i)) {
                        *o = ObjectAnim { pos: 0, timer: 0, playing: true };
                    }
                }
                if event == Event::DropPart {
                    // 2a80:00a1: the first part this chimp got, put down where it is
                    if let Some(j) = self.chimp_parts.iter().position(|&(_, o)| o == ci) {
                        let (part, _) = self.chimp_parts.remove(j);
                        self.drop_package(r, c.e.center_x(), c.e.floor, part);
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
                        Some(Pending::Puzzle { door, .. }) => {
                            // 2a80:032f: out of the door's other end, and no door for a while
                            let (to_room, d) = self.partner_door(r, door).unwrap_or((r, door));
                            if let Some((to, o)) = area.rooms.get(to_room).and_then(|t| t.statics.get(d).map(|o| (t, o))) {
                                let k = ViewKind::of(to);
                                c.room = to_room;
                                c.e.x = o.gfx.x as i32 + if k == ViewKind::Large { 10 } else { 4 };
                                c.e.floor = k.floor_of_rect(o.coll.y);
                                c.e.y = Self::chimp_y(self.level, k, c.e.floor);
                                c.e.y_set = false;
                            }
                            c.e.set(chimp::OUT_OF_DOOR);
                            c.door_timer = CHIMP_DOOR_WAIT;
                        }
                        _ => c.e.set(chimp::WALK_L),
                    }
                }
            }
        }
        self.chimps = chimps;
    }

    /// Bananas fly, land, and stop a chimp they hit (it sits down to eat).
    fn bananas_frame(&mut self, kind: ViewKind) {
        let mut keep = Vec::new();
        for mut b in std::mem::take(&mut self.bananas) {
            if b.e.y_set {
                b.e.floor = kind.floor_of_y(b.e.y);
                b.e.y_set = false;
            }
            b.e.step();
            let gone = b.e.events.drain(..).any(|e| e == Event::BananaGone);
            if !gone {
                keep.push(b);
            } else if self.bananas_left == 0 {
                // 1834:03de: the last banana has landed
                self.hint_after(HINT_NO_BANANAS, 0, HintIf::Always);
            }
        }
        self.bananas = keep;
    }
}

/// Chimp script states (S 103d/103e and 1041/1042).
#[allow(dead_code)]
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
    /// Up a vent (six-floor room scripts only).
    pub const VENT_L: usize = 36;
    pub const VENT_R: usize = 37;
    /// Into an open puzzle door, and out of its other end.
    pub const INTO_DOOR: usize = 20;
    pub const OUT_OF_DOOR: usize = 21;

    /// States in which the chimp stands on its floor.
    pub fn on_floor(s: usize) -> bool {
        matches!(s, FORWARD | WALK_L | WALK_R | IDLE_L | IDLE_R | 8 | 9 | TURN_TO_R | TURN_TO_L | EAT_L | EAT_R)
    }
}

/// Frames before a chimp may ride the vent it last rode again. Not in the original, whose
/// tables send a chimp into any vent it touches: where a vent's hole leads only to a
/// ledge closed by a pillar (the third building's last levels), a chimp would ride up,
/// fall back beside the vent and ride up again for ever. Resting from the vent lets it
/// walk across and on.
const VENT_REST: u32 = 300;

/// Frames before a chimp out of a puzzle door may take one again (`2a80:032f`).
const CHIMP_DOOR_WAIT: i32 = 0x2da;

/// The original's 0x96 frames of safety after a hit.
const SAFE_AFTER_HIT: u32 = 0x96;

struct Chimp {
    e: Player,
    room: usize,
    /// Package it is picking up.
    target: Option<(i32, i32)>,
    pending: Option<Pending>,
    /// Frames before it may take a puzzle door again (word 18: 0x2da after coming out of
    /// one, counting down to -1).
    door_timer: i32,
    /// The wall it ran into on its last step: -1 on the left, 1 on the right (word 0x19).
    wall: i32,
    /// The vent, trampoline or paddle its probes or feet last found (word 0x1c), and the
    /// one it uses.
    found: Option<usize>,
    using: Option<usize>,
    /// The vent it last rode (room, object) and the frames before it may ride it again.
    /// Not in the original: see `VENT_REST`.
    last_vent: Option<(usize, usize, u32)>,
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


/// `2a80:0112`: a chimp's next state. Its state's random choices first (the first that
/// fires wins, else the default), then the flag table of the state chosen; walking into a
/// wall turns round.
fn chimp_think(c: &mut Chimp, carrying: bool, t: &crate::player_table::ChimpTables, room: &Room, packages: &[Package], flags: u16, rng: &mut Rng) -> Option<usize> {
    if c.door_timer >= 0 {
        c.door_timer -= 1;
    }
    let (keep, default, choices) = t.choices(c.e.state)?;
    let mut next = if *keep { c.e.state as i16 } else { *default };
    if !*keep {
        let left = c.e.script.states.get(c.e.state).is_some_and(|s| s.direction < 0);
        for ch in choices {
            let (mut x, mut w) = (c.e.x, c.e.width());
            let fire = if ch.mask == 4 {
                // the middle of the chimp, at an open puzzle door
                x += w / 2 - 2;
                w = 4;
                c.door_timer < 0 && chimp_probe(room, packages, c.e.floor, x, w, &mut c.found) & 4 != 0 && !ch.disabled
            } else if ch.dx == -1 {
                true
            } else {
                if left {
                    x -= ch.dx as i32;
                } else {
                    w += ch.dx as i32;
                }
                chimp_probe(room, packages, c.e.floor, x, w, &mut c.found) & ch.mask != 0 && !ch.disabled
            };
            if fire && (rng.next() % 1000) < ch.probability as u32 {
                next = ch.next;
                break;
            }
        }
    }
    // a chimp carrying something walks on
    if carrying {
        if next == chimp::PICK_UP_L as i16 {
            next = chimp::WALK_L as i16;
        } else if next == chimp::PICK_UP_R as i16 {
            next = chimp::WALK_R as i16;
        }
    }
    if next < 0 {
        return None;
    }
    let mut next = t.flag_state(next as usize, flags).unwrap_or(next as usize);
    if next == chimp::WALK_L && c.wall < 0 {
        next = chimp::TURN_TO_R;
    }
    if next == chimp::WALK_R && c.wall > 0 {
        next = chimp::TURN_TO_L;
    }
    Some(next)
}

/// `1adb:01ef`: collision flags of what lies in `x..x + w` on a floor: a package (0x800),
/// then every object of the floor's collision list.
fn chimp_probe(room: &Room, packages: &[Package], floor: i32, x: i32, w: i32, found: &mut Option<usize>) -> u16 {
    let mut flags = 0;
    if packages.iter().any(|k| k.floor == floor && k.x < x + w && x < k.x + k.w) {
        flags |= coll::PACKAGE;
    }
    for &c in room.collisions.get(floor.max(0) as usize).map(Vec::as_slice).unwrap_or(&[]) {
        let (f, r) = match c {
            CollRef::Static(i) => room.statics.get(i).map(|o| (o.coll_flags, o.coll)),
            CollRef::Animated(i) => room.animated.get(i).map(|o| (o.coll_flags, o.coll)),
        }
        .unwrap_or((0, Rect16 { x: 0, y: 0, w: 0, h: 0 }));
        if (r.x as i32) < x + w && x < (r.x + r.w) as i32 {
            flags |= f;
            if let (CollRef::Animated(i), true) = (c, f & 0x780 != 0) {
                *found = Some(i);
            }
        }
    }
    flags
}

/// Enters the state a chimp's tables chose, with what it needs.
fn chimp_enter(c: &mut Chimp, room: &Room, kind: ViewKind, next: usize, t: &Touch, packages: &[Package]) {
    let floor = c.e.floor;
    let on_floor = |y: i16| kind.floor_of_rect(y) == floor;
    match next {
        chimp::DOOR_L | chimp::DOOR_R => {
            let want = if next == chimp::DOOR_L { coll::DOOR_LEFT } else { coll::DOOR_RIGHT };
            if let Some(d) = room.statics.iter().find(|s| s.coll_flags & want != 0 && on_floor(s.coll.y)) {
                c.pending = Some(Pending::Door { room: (d.target & 0xf) as usize, through_left: next == chimp::DOOR_L });
            }
        }
        chimp::INTO_DOOR => {
            let mid = c.e.center_x();
            if let Some(d) = room.statics.iter().position(|s| {
                s.coll_flags & coll::OPEN_DOOR != 0 && on_floor(s.coll.y) && (s.coll.x as i32) < mid + 2 && mid - 2 < (s.coll.x + s.coll.w) as i32
            }) {
                c.pending = Some(Pending::Puzzle { open: true, door: d });
            }
        }
        chimp::FALL_L | chimp::FALL_R | chimp::FALL_OUT_L | chimp::FALL_OUT_R => {
            if let Some(CollRef::Static(i)) = t.object {
                if let Some(h) = room.statics.get(i) {
                    c.e.hole_cx = Some(h.coll.x as i32 + h.coll.w as i32 / 2);
                    if matches!(next, chimp::FALL_OUT_L | chimp::FALL_OUT_R) {
                        c.pending = Some(Pending::Hole { room: (h.target & 0xf) as usize });
                    }
                }
            }
        }
        // jumps onto a trampoline, vents, trampolines, paddles: the object found
        15 | 19 | 36..=41 => {
            if let Some(CollRef::Animated(i)) = t.object {
                c.found = Some(i);
            }
            if let Some(a) = c.found.and_then(|i| room.animated.get(i)) {
                c.e.object_x = Some(a.gfx.x as i32);
                c.e.object_y = Some(a.gfx.y as i32);
                c.using = c.found;
            }
        }
        chimp::PICK_UP_L | chimp::PICK_UP_R => {
            c.target = t.package.or_else(|| packages.iter().find(|k| k.floor == floor).map(|k| (k.x, k.floor)));
        }
        _ => {}
    }
    c.e.set(next);
}

