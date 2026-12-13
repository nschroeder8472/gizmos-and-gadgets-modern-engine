//! The warehouse (game states 6/7): rooms of the building, read from the area maps.
//!
//! This first step draws a room: static objects, then the first frame of each animated
//! object. Movement, collisions, doors and chimps come later.

use std::rc::Rc;

use macroquad::prelude::*;
use tlc::{area::Room, Area, Palette, ResourceId};

use crate::assets::{Assets, PicRef};
use crate::screen::Screen;

/// Area map of each building level (DS:0x9e8 lists 0347-034f for levels 1-9).
pub const AREA_IDS: [u16; 9] = [0x347, 0x348, 0x349, 0x34a, 0x34b, 0x34c, 0x34d, 0x34e, 0x34f];

pub struct Warehouse {
    pub level: usize,
    pub room: usize,
    area: Option<Rc<Area>>,
    palette: Palette,
}

impl Warehouse {
    pub fn new(assets: &mut Assets, level: usize, room: usize) -> Self {
        let mut w = Warehouse { level, room, area: None, palette: assets.base_palette.clone() };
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

    /// The original applies the palette fragments of every group as it loads it.
    fn room_palette(&self, assets: &Assets) -> Palette {
        let mut p = assets.base_palette.clone();
        if let Some(room) = self.current() {
            for id in room.statics.iter().map(|s| s.sprite).chain(room.animated.iter().map(|a| a.sprite)) {
                assets.apply_group_palette(&mut p, id);
            }
        }
        p
    }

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
    }
}
