//! The tube station screen (room 0, `2dee:1a90`): the parts carried stand on a conveyor
//! shelf, and the player builds the vehicle on the platform below it.
//!
//! - The shelf (`2dee:028f`, `0804`) shows one part at a time: the k-th part on the lower
//!   belt stands with its middle at x = 160 - 100k, its bottom at y = 113, drawn only
//!   between x 0x5d and 0xe2. A part of a kind already carried goes on the upper belt
//!   instead, left-aligned above the part of its kind carried last, its bottom at y = 77
//!   (picking it up, `1834:08d7` links the two through +0x1c: the newer one keeps the
//!   older one's index, the older one gets the newer one's with 0x8000, and only parts
//!   whose link has 0x8000 set, or none, stand on the lower belt). The arrows (and
//!   Left/Right) move the conveyor by 100 pixels, 4 a frame (`0880`, `0986`), running
//!   the gear animations 0xc, 0xd, 0xf and 0x11.
//! - Clicking a part on the shelf picks it up (`0ee7`); it follows the mouse inside
//!   (0, 9)-(319, 154). Dropped on the platform (0x48, 0x75, 0xb4 x 0x30) it goes on the
//!   vehicle (`1188`): each of its pieces is drawn at its own place. Paint (kind 0xb)
//!   recolours the body instead (`01a0`). Dropped on the recycler it is recycled
//!   (`10c9`); dropped back on the shelf it returns there. Clicking a piece on the vehicle
//!   takes that part off again (`1330`).
//! - When as many needed parts are on the vehicle as the area needs kinds, the light by
//!   the race door comes on and the door opens (`00a6`, animation 0x1d, whose last frame
//!   stays) and 100 points are given once; a part taken off closes it again.
//! - The blue screen opens the terminal (`1894`), the green tube (or Up) leaves.
//!
//! Sounds of x01 0x29: 1 a part picked up or put on the vehicle, 2 recycling, 3 a part
//! taken off the vehicle, 4 an arrow, 5 the conveyor running, 6 the conveyor stopping,
//! 12 paint, 13 and 14 the light.

use std::rc::Rc;

use macroquad::prelude::*;
use tlc::{AnimDef, Palette, PaletteFragment, ResourceId};

use super::*;
use crate::anim::{Actor, Finish};
use crate::sound::{scene_play, scene_playing, scene_stop};

const SHELF_LEFT: f32 = 0x5d as f32;
const SHELF_RIGHT: f32 = 0xe2 as f32;
const SHELF_BOTTOM: i32 = 0x71;
const UPPER_BOTTOM: i32 = 0x4d;
const SHELF_MIDDLE: i32 = 0xa0;
const SHELF_STEP: i32 = 100;
const SHELF: Rect = Rect { x: 0x5c as f32, y: 0x2d as f32, w: 0x88 as f32, h: 0x44 as f32 };
const LEFT_ARROW: Rect = Rect { x: 0x71 as f32, y: 0x23 as f32, w: 0x22 as f32, h: 0x0e as f32 };
const RIGHT_ARROW: Rect = Rect { x: 0xad as f32, y: 0x23 as f32, w: 0x22 as f32, h: 0x0e as f32 };
const RECYCLER: Rect = Rect { x: 0x30 as f32, y: 0x61 as f32, w: 0x2d as f32, h: 0x29 as f32 };
const SCREEN: Rect = Rect { x: 0xed as f32, y: 0x24 as f32, w: 0x2e as f32, h: 0x1e as f32 };
const RACE_DOOR: Rect = Rect { x: 0x128 as f32, y: 0x6b as f32, w: 0x18 as f32, h: 0x38 as f32 };
const TUBE: Rect = Rect { x: 0x0d as f32, y: 0x22 as f32, w: 0x1e as f32, h: 0x82 as f32 };
const PLATFORM: Rect = Rect { x: 0x48 as f32, y: 0x75 as f32, w: 0xb4 as f32, h: 0x30 as f32 };
/// The dragged part stays in this area (`17ab:017f`).
const DRAG_AREA: Rect = Rect { x: 0.0, y: 9.0, w: 319.0, h: 145.0 };

/// The station's palette (`1473:041c`).
const PALETTE: u16 = 0x2b;
/// Building names (+ building) and sector numbers (+ sector).
const BUILDING_NAMES: u16 = 0x1f;
const SECTOR_NUMBERS: u16 = 0x21;
/// Sector of each level in a building (DS:0xb2).
const SECTORS: u16 = 0xb2;
/// Badges on the right-hand shelf, one row per building (`2dee:1a90`).
const BADGES: u16 = 0x1a;
const BADGE_X: u16 = 0x22e2;
const BADGE_Y: u16 = 0x22ec;
/// The light by the race door, off and on, and the door's animation (sequence 0 opens it,
/// 1 closes it).
const LIGHT_OFF: u16 = 0x25;
const LIGHT_ON: u16 = 0x26;
const LIGHT_AT: Vec2 = Vec2 { x: 0x132 as f32, y: 0x50 as f32 };
const LIGHT_ANIM: u16 = 0x1d;
/// The player arriving by tube (sequence 1) and leaving (sequence 0).
const TUBE_ANIM: u16 = 0x1b;
/// Conveyor animations; the first two run backwards (sequence 0) to the left.
const GEARS: [u16; 4] = [0x0c, 0x0d, 0x0f, 0x11];
/// Paint parts (`2dee:1196`).
const PAINT: u16 = 0xb;

const SOUND_PICK: usize = 1;
const SOUND_RECYCLE: usize = 2;
const SOUND_TAKE_OFF: usize = 3;
const SOUND_ARROW: usize = 4;
const SOUND_CONVEYOR: usize = 5;
const SOUND_STOP: usize = 6;
const SOUND_PAINT: usize = 12;
const SOUND_LIGHT: usize = 13;
const SOUND_LIGHT_OFF: usize = 14;

/// "Welcome to the tube station..."
const HINT_STATION: u16 = 0x1046;
/// The vehicle is not complete yet.
const HINT_NOT_READY: u16 = 0x1054;
/// The terminal.
const HINT_TERMINAL: u16 = 0x1043;
/// "To build your vehicle, move the parts you want from the conveyor belt..."
const HINT_UNLOAD: u16 = 0x1045;
/// "Good job! You've finished building your vehicle!"
const HINT_BUILT: u16 = 0x1053;

struct Drag {
    part: u16,
    from_vehicle: bool,
    /// Where it was picked up, to tell a click from a drag.
    from: Vec2,
}

pub(super) struct Station {
    palette: Palette,
    /// Parts on the conveyor, in the order they were carried when the player arrived.
    shelf: Vec<u16>,
    /// Where each part of `shelf` stands.
    places: Vec<Place>,
    /// The slot of the lower belt in the middle of the shelf.
    index: usize,
    /// Conveyor offset in pixels (100 per part); moves 4 a frame towards 100 * index.
    scroll: i32,
    drag: Option<Drag>,
    light_on: bool,
    light: Option<Actor>,
    /// The race door after its animation: its last frame stays on the screen.
    door: Option<Actor>,
    gears: Vec<Actor>,
    /// The player arriving (false) or leaving (true) by tube.
    tube: Option<(Actor, bool)>,
    /// The player standing by the tube once arrived: the last frame of the arrival, which
    /// stays on the screen until the player leaves (sequence 0 starts from it).
    standing: Option<Actor>,
    terminal: Option<Terminal>,
    keys: (bool, bool, bool),
    rng: Rng,
    leave: bool,
}

/// Where a part stands on the conveyor (`2dee:028f`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// The k-th slot of the lower belt.
    Lower(usize),
    /// On the upper belt above the part at this index of the list.
    Upper(usize),
}

/// The links `1834:08d7` makes as parts of `kinds` are picked up in order, and the places
/// they give.
fn shelf_places(kinds: &[u16]) -> Vec<Place> {
    const LOWER: u16 = 0x8000;
    let mut link = vec![u16::MAX; kinds.len()];
    for i in 0..kinds.len() {
        if let Some(j) = (0..i).rev().find(|&j| kinds[j] == kinds[i]) {
            link[i] = j as u16;
            link[j] = i as u16 | LOWER;
        }
    }
    let mut slot = 0;
    link.iter()
        .map(|&l| {
            if l & LOWER != 0 {
                slot += 1;
                Place::Lower(slot - 1)
            } else {
                Place::Upper(l as usize)
            }
        })
        .collect()
}

fn actor(assets: &mut Assets, id: u16) -> Option<Actor> {
    let def: Rc<AnimDef> = assets.anim(ResourceId(id))?;
    let frames = assets.frame_indices(def.frames);
    Some(Actor::new(def, frames))
}

fn apply_palette(assets: &Assets, pal: &mut Palette, id: u16) {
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

fn picture(assets: &mut Assets, id: u16, pal: &Palette) -> Option<crate::assets::Sprite> {
    assets.sprite(PicRef::top(id), pal)
}

/// Parts are unpacked pictures with a key colour.
fn part_picture(assets: &mut Assets, id: u16, pal: &Palette) -> Option<crate::assets::Sprite> {
    assets.keyed = true;
    let s = assets.sprite(PicRef::top(id), pal);
    assets.keyed = false;
    s
}

/// Draws the part of a sprite between x0 and x1.
impl Warehouse {
    /// `2dee:1a90`: the player arrives in the tube station.
    pub(super) fn open_station(&mut self, assets: &mut Assets) {
        let mut palette = self.palette.clone();
        apply_palette(assets, &mut palette, PALETTE);
        apply_palette(assets, &mut palette, self.vehicle.palette);
        let mut gears = Vec::new();
        for id in GEARS {
            if let Some(a) = actor(assets, id) {
                let frames = a_frames(assets, id);
                assets.apply_group_palette(&mut palette, frames);
                gears.push(a);
            }
        }
        for id in [LIGHT_ANIM, TUBE_ANIM, BADGES, LIGHT_ON, LIGHT_OFF] {
            apply_palette(assets, &mut palette, id);
        }
        if let Some(f) = assets.anim(ResourceId(LIGHT_ANIM)).map(|d| d.frames) {
            assets.apply_group_palette(&mut palette, f);
        }
        let tube = actor(assets, TUBE_ANIM).map(|mut a| {
            if let Some(f) = assets.anim(ResourceId(TUBE_ANIM)).map(|d| d.frames) {
                assets.apply_group_palette(&mut palette, f);
            }
            a.set_sequence(1);
            (a, false)
        });
        let complete = self.vehicle_complete();
        let kinds: Vec<u16> = self.parts.iter().map(|&p| self.part_defs.get(p as usize).map_or(u16::MAX, |d| d.kind)).collect();
        self.station = Some(Station {
            palette,
            shelf: self.parts.clone(),
            places: shelf_places(&kinds),
            index: 0,
            scroll: 0,
            drag: None,
            // 2dee:00a6(0): a complete vehicle opens the race door on arrival, without a sound
            light_on: complete,
            light: if complete {
                actor(assets, LIGHT_ANIM).map(|mut a| {
                    a.set_sequence(0);
                    a
                })
            } else {
                None
            },
            door: None,
            gears,
            tube,
            standing: None,
            terminal: None,
            keys: (true, true, true),
            rng: Rng::new(self.rng.next()),
            leave: false,
        });
        // the room loop's waiting hints were dropped as it ended (3060:01fb)
        self.drop_waiting_hints();
        // the station loop (2dee:0c89) puts it off by 0x490 ticks (8 seconds), unless the
        // player has left the station by then (DS:0x458a); with parts on the conveyor
        // (DS:0x7afa, the parts carried) it shows how to unload them at once
        self.hint_after(HINT_STATION, 0x490, super::HintIf::NotLeftStation);
        if !self.parts.is_empty() {
            self.hint(assets, HINT_UNLOAD);
        }
    }

    fn vehicle_complete(&self) -> bool {
        self.parts_on_vehicle == self.kinds_needed
    }

    pub(super) fn on_vehicle(&self, part: u16) -> bool {
        self.part_flags.get(part as usize).is_some_and(|f| f & 0x8000 != 0)
    }

    /// Takes a part off the vehicle (`2dee:060f`).
    pub(super) fn off_vehicle(&mut self, part: u16) {
        if !self.on_vehicle(part) {
            return;
        }
        if let Some(f) = self.part_flags.get_mut(part as usize) {
            *f &= !0x8000;
        }
        if self.part_defs.get(part as usize).is_some_and(|d| d.needed) {
            self.parts_on_vehicle = self.parts_on_vehicle.saturating_sub(1);
        }
    }

    /// One game frame in the station (the loop of `2dee:0c89`). True when the player
    /// has left by tube.
    pub(super) fn station_frame(&mut self, assets: &mut Assets, input: Input) -> bool {
        let complete = self.vehicle_complete();
        let Some(st) = self.station.as_mut() else { return true };
        let mut rng = Rng::new(st.rng.next());
        for g in st.gears.iter_mut() {
            g.tick(&mut rng);
        }
        if let Some(l) = st.light.as_mut() {
            l.tick(&mut rng);
            if l.finish != Finish::Running {
                st.door = st.light.take();
            }
        }
        let edges = (input.left && !st.keys.0, input.right && !st.keys.1, input.up && !st.keys.2);
        st.keys = (input.left, input.right, input.up);
        if let Some((a, leaving)) = st.tube.as_mut() {
            a.tick(&mut rng);
            if a.finish != Finish::Running {
                let leaving = *leaving;
                let (a, _) = st.tube.take().unwrap();
                if leaving {
                    return true;
                }
                st.standing = Some(a);
            }
            return false;
        }
        if st.light.is_some() || st.terminal.as_ref().is_some_and(|t| t.opening < 6) {
            if let Some(t) = st.terminal.as_mut() {
                t.opening += 1;
            }
            return false;
        }
        if st.terminal.is_some() {
            return false;
        }
        // 2dee:0880 / 0986: the conveyor
        let target = st.index as i32 * SHELF_STEP;
        if st.scroll != target {
            if !scene_playing(SOUND_ARROW) && !scene_playing(SOUND_CONVEYOR) {
                scene_play(SOUND_CONVEYOR, false, 2);
            }
            st.scroll += (target - st.scroll).clamp(-4, 4);
            if st.scroll == target {
                st.gears.iter_mut().for_each(|g| g.finish = Finish::Held);
                scene_stop(SOUND_CONVEYOR);
                scene_play(SOUND_STOP, false, 3);
            }
        }
        // 2dee:00a6(1): the light follows the vehicle
        if complete != st.light_on {
            if let Some(mut a) = actor(assets, LIGHT_ANIM) {
                a.set_sequence(st.light_on as usize);
                st.light = Some(a);
                st.door = None;
            }
            st.light_on = complete;
            scene_play(SOUND_LIGHT, false, 3);
            if !complete {
                scene_play(SOUND_LIGHT_OFF, false, 4);
            }
        }
        let idle = st.scroll == target && st.drag.is_none();
        if idle && edges.0 {
            self.station_scroll(-1);
        } else if idle && edges.1 {
            self.station_scroll(1);
        } else if idle && edges.2 {
            self.station_leave(assets);
        }
        false
    }

    /// `2dee:0f51` / `100e`: the conveyor brings the next part to the middle.
    fn station_scroll(&mut self, dir: i32) {
        let Some(st) = self.station.as_mut() else { return };
        let next = st.index as i32 + dir;
        let lower = st.places.iter().filter(|p| matches!(p, Place::Lower(_))).count();
        if next < 0 || next >= lower as i32 {
            return;
        }
        scene_play(SOUND_ARROW, false, 1);
        st.index = next as usize;
        for (i, g) in st.gears.iter_mut().enumerate() {
            // the first two turn with the direction, the others just run
            g.set_sequence(if i < 2 { (dir > 0) as usize } else { 0 });
        }
    }

    /// `2dee:0e4a`: into the tube; the player is seen leaving first.
    fn station_leave(&mut self, assets: &mut Assets) {
        let Some(st) = self.station.as_mut() else { return };
        st.leave = true;
        st.standing = None;
        st.tube = actor(assets, TUBE_ANIM).map(|mut a| {
            a.set_sequence(0);
            (a, true)
        });
    }

    fn shelf_rect(&self, assets: &mut Assets, slot: usize) -> Option<Rect> {
        let st = self.station.as_ref()?;
        let part = *st.shelf.get(slot)?;
        let def = self.part_defs.get(part as usize)?;
        let s = part_picture(assets, def.shelf_pic, &st.palette)?;
        let (x, bottom) = match *st.places.get(slot)? {
            Place::Lower(k) => (SHELF_MIDDLE - s.logical.x as i32 / 2 - SHELF_STEP * k as i32 + st.scroll, SHELF_BOTTOM),
            Place::Upper(below) => (self.shelf_rect(assets, below)?.x as i32, UPPER_BOTTOM),
        };
        Some(Rect::new(x as f32, (bottom - s.logical.y as i32) as f32, s.logical.x, s.logical.y))
    }

    /// Pieces on the vehicle, back to front: (part, piece rectangle).
    fn vehicle_pieces(&self, assets: &mut Assets, pal: &Palette) -> Vec<(u16, Rect, i16)> {
        let mut v = Vec::new();
        for &p in &self.parts {
            if !self.on_vehicle(p) {
                continue;
            }
            let Some(def) = self.part_defs.get(p as usize) else { continue };
            let Some(s) = part_picture(assets, def.vehicle_pic, pal) else { continue };
            for &(x, y, z) in &def.pieces {
                v.push((p, Rect::new(x as f32, y as f32, s.logical.x, s.logical.y), z));
            }
        }
        // 19c0:00a6 with the comparator 2dee:0401 (called with the entry in the list and
        // the new one) inserts before the first entry of a higher order, so the list runs
        // from the lowest order up, and 2dee:070a draws it in that order: higher in front
        v.sort_by_key(|&(_, _, z)| z);
        v
    }

    /// A click (`pressed`) or a release in the station, in logical coordinates.
    pub(super) fn station_mouse(&mut self, assets: &mut Assets, at: Vec2, pressed: bool, released: bool) {
        let Some(st) = self.station.as_ref() else { return };
        if st.tube.is_some() || st.light.is_some() || st.scroll != st.index as i32 * SHELF_STEP {
            return;
        }
        if st.terminal.is_some() {
            if pressed {
                self.terminal_click(assets, at);
            }
            return;
        }
        let at = vec2(at.x.clamp(DRAG_AREA.x, DRAG_AREA.x + DRAG_AREA.w), at.y);
        if let Some(from) = st.drag.as_ref().map(|d| d.from) {
            if pressed || (released && from.distance(at) > 4.0) {
                self.station_drop(assets, at);
            }
            return;
        }
        if !pressed {
            return;
        }
        // a piece on the vehicle (region 4000 + part)
        let pal = st.palette.clone();
        if let Some(&(part, _, _)) = self.vehicle_pieces(assets, &pal).iter().rev().find(|(_, r, _)| r.contains(at)) {
            self.off_vehicle(part);
            self.station_pick(part, true, at);
            scene_play(SOUND_TAKE_OFF, false, 1);
            return;
        }
        let slots = self.station.as_ref().map_or(0, |s| s.shelf.len());
        for slot in 0..slots {
            let part = self.station.as_ref().map_or(0, |s| s.shelf[slot]);
            let Some(r) = self.shelf_rect(assets, slot) else { continue };
            let seen = (SHELF_LEFT..SHELF_RIGHT).contains(&at.x);
            if seen && r.contains(at) && self.parts.contains(&part) && !self.on_vehicle(part) {
                self.station_pick(part, false, at);
                scene_play(SOUND_PICK, false, 1);
                return;
            }
        }
        if LEFT_ARROW.contains(at) {
            self.station_scroll(-1);
        } else if RIGHT_ARROW.contains(at) {
            self.station_scroll(1);
        } else if TUBE.contains(at) {
            self.station_leave(assets);
        } else if SCREEN.contains(at) {
            self.open_terminal(assets);
        } else if RACE_DOOR.contains(at) {
            if self.vehicle_complete() {
                self.start_race(assets, false);
            } else {
                self.hint(assets, HINT_NOT_READY);
            }
        }
    }

    /// `2dee:0b3d`: the part follows the mouse; its name shows in the status bar.
    fn station_pick(&mut self, part: u16, from_vehicle: bool, at: Vec2) {
        let name = self.part_defs.get(part as usize).map(|d| d.name.clone()).unwrap_or_default();
        self.status.show_name(name);
        if let Some(st) = self.station.as_mut() {
            st.drag = Some(Drag { part, from_vehicle, from: at });
        }
    }

    fn station_drop(&mut self, assets: &mut Assets, at: Vec2) {
        let Some(d) = self.station.as_mut().and_then(|s| s.drag.take()) else { return };
        let part = d.part;
        let _ = d.from_vehicle;
        if RECYCLER.contains(at) {
            // 2dee:10c9
            scene_play(SOUND_RECYCLE, false, 1);
            if let Some(i) = self.parts.iter().position(|&p| p == part) {
                self.recycle(assets, i);
            }
        } else if PLATFORM.contains(at) {
            self.put_on_vehicle(part);
        } else if !SHELF.contains(at) {
            // anywhere else the part stays in hand
            if let Some(st) = self.station.as_mut() {
                st.drag = Some(d);
            }
            return;
        }
        // 2dee:0c4d / 1282: the bar is drawn again
        self.status.redraw();
    }

    /// `2dee:1188`.
    fn put_on_vehicle(&mut self, part: u16) {
        let Some(def) = self.part_defs.get(part as usize).cloned() else { return };
        if def.kind == PAINT {
            scene_play(SOUND_PAINT, false, 1);
            self.paint = Some(def.variant % 4);
            return;
        }
        // the engine lets one part of a kind on the vehicle: another one goes back to the
        // shelf
        let same: Vec<u16> = self
            .parts
            .iter()
            .copied()
            .filter(|&p| p != part && self.on_vehicle(p) && self.part_defs.get(p as usize).is_some_and(|d| d.kind == def.kind))
            .collect();
        for p in same {
            self.off_vehicle(p);
        }
        if let Some(f) = self.part_flags.get_mut(part as usize) {
            *f |= 0x8000;
        }
        if def.needed {
            self.parts_on_vehicle += 1;
        }
        scene_play(SOUND_PICK, false, 1);
        if self.vehicle_complete() && !self.vehicle_bonus {
            // 12e0:0ace(100, 0): no score sound
            self.vehicle_bonus = true;
            self.score += 100;
            self.status.sync([self.parts_needed(), self.bananas_left, self.score]);
        }
        // 2dee:0dd1, after a part is put on the vehicle
        if self.vehicle_bonus {
            self.show_hint(HINT_BUILT);
        }
    }

    /// A body's colours swapped for the paint's (`2dee:01a0`): colours base..base + 7k
    /// become 0x20 + 7 * paint + j / k.
    fn painted(&self, part: u16, pal: &Palette) -> Option<Palette> {
        let paint = self.paint?;
        if self.vehicle.paintable.get(part as usize / 4).copied().unwrap_or(0) == 0 {
            return None;
        }
        let base = self.vehicle.body_colors[part as usize % 4] as usize;
        let k = self.vehicle.paint_step.max(1) as usize;
        let mut p = pal.clone();
        for j in 0..7 * k {
            if let (Some(_), Some(&c)) = (p.colors.get(base + j), pal.colors.get(0x20 + paint as usize * 7 + j / k)) {
                p.colors[base + j] = c;
            }
        }
        Some(p)
    }

    pub(super) fn draw_station(&mut self, assets: &mut Assets, scr: &Screen) {
        let Some(st) = self.station.as_ref() else { return };
        let pal = st.palette.clone();
        let building = (self.level / 5) as u16;
        let in_building = self.level % 5;
        let sector = assets.exe.ds_word(SECTORS + 2 * in_building as u16).unwrap_or(1);
        for (id, at) in [(BUILDING_NAMES + building, vec2(5.0, 26.0)), (SECTOR_NUMBERS + sector, vec2(104.0, 25.0))] {
            if let Some(s) = picture(assets, id, &pal) {
                scr.draw(&s, at);
            }
        }
        // badges: the best level won in each building (DS:0x46 + 2b), badge 0 always
        let frames = assets.frame_indices(ResourceId(BADGES));
        for b in 0..3u16 {
            let done = self.best[b as usize].max(0) as usize;
            let y0 = assets.exe.ds_word(BADGE_Y + 2 * b).unwrap_or(0) as f32;
            for i in 0..=done.min(4) {
                let x = assets.exe.ds_word(BADGE_X + 2 * i as u16).unwrap_or(0) as f32;
                if let Some(s) = frames.get(i).and_then(|&f| assets.sprite(PicRef::sub(BADGES, f as u16), &pal)) {
                    scr.draw(&s, vec2(x, y0 - 2.0 * i as f32));
                }
            }
        }
        if let Some(s) = picture(assets, if st.light_on { LIGHT_ON } else { LIGHT_OFF }, &pal) {
            scr.draw(&s, LIGHT_AT);
        }
        // the running conveyor's belts (0xc, 0xd at y 75-83 and 114, 0xf at 107-115) go
        // behind the parts standing on it, as the still belts of the background do
        if st.scroll != st.index as i32 * SHELF_STEP {
            let belts: Vec<(PicRef, Vec2)> =
                st.gears.iter().filter_map(|a| a.picture().map(|p| (p, vec2(a.pos.0 as f32, a.pos.1 as f32)))).collect();
            for (p, at) in belts {
                if let Some(s) = assets.sprite(p, &pal) {
                    scr.draw(&s, at);
                }
            }
        }
        let st = self.station.as_ref().unwrap();
        // the shelf
        let dragged = st.drag.as_ref().map(|d| d.part);
        for slot in 0..st.shelf.len() {
            let part = st.shelf[slot];
            if !self.parts.contains(&part) || self.on_vehicle(part) || dragged == Some(part) {
                continue;
            }
            let Some(r) = self.shelf_rect(assets, slot) else { continue };
            let Some(def) = self.part_defs.get(part as usize) else { continue };
            if let Some(s) = part_picture(assets, def.shelf_pic, &pal) {
                scr.draw_clipped(&s, vec2(r.x, r.y), Rect::new(SHELF_LEFT, 0.0, SHELF_RIGHT - SHELF_LEFT, 200.0));
            }
        }
        // the vehicle
        for (part, r, _) in self.vehicle_pieces(assets, &pal) {
            let Some(def) = self.part_defs.get(part as usize) else { continue };
            let painted = self.painted(part, &pal);
            if let Some(s) = part_picture(assets, def.vehicle_pic, painted.as_ref().unwrap_or(&pal)) {
                scr.draw(&s, vec2(r.x, r.y));
            }
        }
        let st = self.station.as_ref().unwrap();
        let mut actors: Vec<&Actor> = Vec::new();
        actors.extend(st.light.iter());
        actors.extend(st.door.iter());
        actors.extend(st.tube.iter().map(|(a, _)| a));
        actors.extend(st.standing.iter());
        let shown: Vec<(PicRef, Vec2)> =
            actors.iter().filter_map(|a| a.picture().map(|p| (p, vec2(a.pos.0 as f32, a.pos.1 as f32)))).collect();
        for (p, at) in shown {
            if let Some(s) = assets.sprite(p, &pal) {
                scr.draw(&s, at);
            }
        }
        if st.terminal.is_some() {
            self.draw_terminal(assets, scr);
        }
        let st = self.station.as_ref().unwrap();
        if let (Some(d), Some(m)) = (st.drag.as_ref(), scr.mouse()) {
            let pal = st.palette.clone();
            if let Some(s) = self.part_defs.get(d.part as usize).and_then(|def| part_picture(assets, def.shelf_pic, &pal)) {
                let x = m.x.clamp(DRAG_AREA.x, DRAG_AREA.x + DRAG_AREA.w) - s.logical.x / 2.0;
                let y = m.y.clamp(DRAG_AREA.y, DRAG_AREA.y + DRAG_AREA.h) - s.logical.y / 2.0;
                scr.draw(&s, vec2(x, y));
            }
        }
    }

    /// The station's palette, for the status bar under it.
    pub(super) fn station_palette(&self) -> Option<Palette> {
        self.station.as_ref().map(|s| s.palette.clone())
    }
}

fn a_frames(assets: &mut Assets, id: u16) -> ResourceId {
    assets.anim(ResourceId(id)).map(|d| d.frames).unwrap_or(ResourceId(id))
}

// ---------------------------------------------------------------------------------------
// The terminal behind the blue screen (`2dee:1894`).

/// Per area: the terminal's record (DS:0x22c4) and its vehicle diagram (DS:0x22a6).
const TERMINAL_RECORDS: u16 = 0x22c4;
const TERMINAL_DIAGRAMS: u16 = 0x22a6;
/// The panel growing open (`2dee:005e`): pictures 0x13-0x18 at DS:0x217c.
const OPENING: u16 = 0x13;
const OPENING_AT: u16 = 0x217c;
/// The Done button (x01 0x19) at (0xf8, 0x8e).
const DONE: u16 = 0x19;
const DONE_AT: Vec2 = Vec2 { x: 0xf8 as f32, y: 0x8e as f32 };
const PANEL: Vec2 = Vec2 { x: 0x12 as f32, y: 9.0 };
const FILL: u8 = 0xda;
const INK: u8 = 0xf;

struct Hotspot {
    /// 0: a rectangle; 1: a circle of radius w round (x, y).
    kind: u16,
    r: Rect,
    topic: usize,
}

pub(super) struct Terminal {
    /// Frames of the opening (0-5), then 6.
    opening: usize,
    title: Vec<u8>,
    diagram: u16,
    diagram_at: Vec2,
    texts: Vec<Vec<u8>>,
    names: Vec<Vec<u8>>,
    hotspots: Vec<Hotspot>,
    topic: Option<usize>,
    text: crate::text::Text,
}

fn zstr(d: &[u8]) -> Vec<u8> {
    d.iter().copied().take_while(|&c| c != 0).collect()
}

impl Terminal {
    /// `2dee:13eb`: the record's sub-records are the diagram's position, the topic count n,
    /// the title, n texts, n labels, n names, the hotspot count and the hotspots (kind, x,
    /// y, w, h, 0, topic).
    fn load(assets: &Assets, record: u16, diagram: u16) -> Option<Self> {
        let subs = assets.res.get(ResourceId(record)).ok()?.group().ok()?;
        let word = |i: usize, o: usize| subs.get(i).and_then(|r| r.data.get(o..o + 2)).map(|b| i16::from_le_bytes([b[0], b[1]])).unwrap_or(0);
        let n = word(1, 0) as usize;
        let title = zstr(&subs.get(2)?.data);
        let texts = (0..n).map(|i| subs.get(3 + i).map(|r| zstr(&r.data)).unwrap_or_default()).collect();
        let names = (0..n).map(|i| subs.get(3 + 2 * n + i).map(|r| zstr(&r.data)).unwrap_or_default()).collect();
        let m = word(3 + 3 * n, 0) as usize;
        let hotspots = (0..m)
            .map(|i| {
                let j = 4 + 3 * n + i;
                Hotspot {
                    kind: word(j, 0) as u16,
                    r: Rect::new((word(j, 2) + 0x12) as f32, (word(j, 4) + 9) as f32, word(j, 6) as f32, word(j, 8) as f32),
                    topic: word(j, 10).max(0) as usize,
                }
            })
            .collect();
        let diagram_at = vec2((word(0, 0) + 0x12) as f32, (word(0, 2) + 9) as f32);
        Some(Terminal { opening: 0, title, diagram, diagram_at, texts, names, hotspots, topic: None, text: crate::text::Text::load(assets) })
    }
}

impl Hotspot {
    fn contains(&self, p: Vec2) -> bool {
        match self.kind {
            1 => p.distance(vec2(self.r.x, self.r.y)) <= self.r.w,
            _ => self.r.contains(p),
        }
    }
}

impl Warehouse {
    fn open_terminal(&mut self, assets: &mut Assets) {
        let area = self.level as u16;
        let record = assets.exe.ds_word(TERMINAL_RECORDS + 2 * area).unwrap_or(0x2c);
        let diagram = assets.exe.ds_word(TERMINAL_DIAGRAMS + 2 * area).unwrap_or(0x31);
        let Some(t) = Terminal::load(assets, record, diagram) else { return };
        if let Some(st) = self.station.as_mut() {
            for id in (OPENING..OPENING + 6).chain([DONE, diagram]) {
                apply_palette(assets, &mut st.palette, id);
            }
            st.terminal = Some(t);
        }
        if let Some(m) = self.music.as_ref() {
            m.station_layers(3);
        }
        self.hint(assets, HINT_TERMINAL);
    }

    fn terminal_click(&mut self, _assets: &mut Assets, at: Vec2) {
        let Some(t) = self.station.as_mut().and_then(|s| s.terminal.as_mut()) else { return };
        if t.opening < 6 {
            return;
        }
        let done = Rect::new(DONE_AT.x, DONE_AT.y, 44.0, 19.0).contains(at);
        match t.topic {
            Some(_) if done => t.topic = None,
            Some(_) => {}
            None if done => {
                if let Some(st) = self.station.as_mut() {
                    st.terminal = None;
                }
                if let Some(m) = self.music.as_ref() {
                    m.station_layers(1);
                }
            }
            None => {
                if let Some(h) = t.hotspots.iter().find(|h| h.contains(at)) {
                    t.topic = Some(h.topic);
                }
            }
        }
    }

    fn draw_terminal(&mut self, assets: &mut Assets, scr: &Screen) {
        let Some(st) = self.station.as_mut() else { return };
        let pal = st.palette.clone();
        let Some(t) = st.terminal.as_mut() else { return };
        let step = t.opening.min(5) as u16;
        let x = assets.exe.ds_word(OPENING_AT + 4 * step).unwrap_or(PANEL.x as u16) as f32;
        let y = assets.exe.ds_word(OPENING_AT + 4 * step + 2).unwrap_or(PANEL.y as u16) as f32;
        if let Some(s) = picture(assets, OPENING + step, &pal) {
            scr.draw(&s, vec2(x, y));
        }
        if t.opening < 6 {
            return;
        }
        let color = |i: u8| {
            let c = pal.colors[i as usize];
            Color::from_rgba(c[0], c[1], c[2], 255)
        };
        let fill = |r: Rect| {
            let p = scr.to_window(vec2(r.x, r.y));
            draw_rectangle(p.x, p.y, r.w * scr.scale, r.h * scr.scale, color(FILL));
        };
        // 2dee:0000
        fill(Rect::new(0x19 as f32, 0x1a as f32, 0x10b as f32, 0x87 as f32));
        fill(Rect::new(0x4e as f32, 0xf as f32, 0xd6 as f32, 0xa as f32));
        fill(Rect::new(0x1a as f32, 0xf as f32, 0x32 as f32, 0xa as f32));
        let hd = assets.use_hd;
        // "Level- n" with the level in the building
        let mut level = b"Level- ".to_vec();
        level.push(b'1' + (self.level % 5) as u8);
        t.text.draw_line(scr, hd, 0, 0x1a as f32, 0xf as f32, &level, color(INK), None);
        let title = match t.topic {
            Some(k) => t.names.get(k).cloned().unwrap_or_default(),
            None => t.title.clone(),
        };
        let w = t.text.width(0, &title, None);
        t.text.draw_line(scr, hd, 0, 0x4e as f32 + ((0xd6 as f32 - w) / 2.0).floor(), 0xf as f32, &title, color(INK), None);
        match t.topic {
            None => {
                let (id, at) = (t.diagram, t.diagram_at);
                if let Some(s) = picture(assets, id, &pal) {
                    scr.draw(&s, at);
                }
            }
            Some(k) => {
                let text = t.texts.get(k).cloned().unwrap_or_default();
                let lines = t.text.fonts.first().map(|f| f.wrap(&text, 0x101)).unwrap_or_default();
                let lh = t.text.fonts.first().map(|f| f.line_height() as f32).unwrap_or(9.0);
                for (i, line) in lines.iter().enumerate() {
                    t.text.draw_line(scr, hd, 0, 0x1b as f32, 0x1c as f32 + i as f32 * lh, line, color(INK), None);
                }
            }
        }
        let frames = assets.frame_indices(ResourceId(DONE));
        if let Some(s) = frames.first().and_then(|&f| assets.sprite(PicRef::sub(DONE, f as u16), &pal)) {
            scr.draw(&s, DONE_AT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{shelf_places, Place};

    #[test]
    fn a_second_part_of_a_kind_goes_above_the_first() {
        assert_eq!(shelf_places(&[1, 2, 1, 3]), vec![Place::Lower(0), Place::Lower(1), Place::Upper(0), Place::Lower(2)]);
    }

    #[test]
    fn a_third_goes_above_the_second() {
        assert_eq!(shelf_places(&[5, 5, 5]), vec![Place::Lower(0), Place::Lower(1), Place::Upper(1)]);
    }
}
