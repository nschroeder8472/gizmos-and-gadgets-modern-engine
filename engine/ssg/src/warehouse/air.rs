//! The aircraft races of building 2 (`3e77:0a23`, loop `3e77:05e3`).
//!
//! Both aircraft follow a path (`R` records) through a scrolling landscape. Each race frame
//! (8 ticks) an aircraft's speed moves towards the top speed of its flight phase
//! (`3e77:0428`) and is added to a 16.16 distance; it moves one path entry for every whole
//! unit the distance gains (`3e77:04cc`). The view scrolls with the leader once it is past
//! the middle of the screen; a far layer of scenery scrolls at a tenth of the speed.

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::assets::{Assets, PicRef};
use crate::screen::Screen;
use crate::sound::{scene_play, scene_playing, scene_stop};

/// The race's palette fragments (`1473:041c(0x245)`, then 0xf6).
pub const PALETTE: u16 = 0x245;
/// Ground strips: 0x247 at y 131 and 0x246 at y 111, over a sky of colour 0xe0 from y 9.
const GROUND: u16 = 0x247;
const HORIZON: u16 = 0x246;
const SKY: u8 = 0xe0;
/// Scenery pictures and its layout per level (`W` 0x264 + level): a count, then that many
/// far entries (x, y, frame, 0), then a count and the near entries, each list ending with
/// frame -1.
pub const SCENERY: u16 = 0x248;
const LAYOUTS: u16 = 0x264;
/// Music and sounds.
pub const MUSIC: u16 = 0x262;
pub const SOUNDS: u16 = 0x260;
/// Per level (DS:0x4594): frame groups and paths of the player's and Morty's aircraft.
const PLAYER_FRAMES: u16 = 0x3b82;
const MORTY_FRAMES: u16 = 0x3b8c;
const PLAYER_PATHS: u16 = 0x3b96;
const MORTY_PATHS: u16 = 0x3ba0;
/// Per level: frames an aircraft cycles through at each place (propellers, wings).
const CYCLES: u16 = 0x3b78;
/// Per level: how far right on screen the leader may be for the view to follow, for the
/// player and for Morty.
const FOLLOW: u16 = 0x3daa;
/// Per level (16.16): the top speed before any part.
const TOP_SPEED: u16 = 0x3dbe;
/// Level 2 (the glider): its launch, two more objects (frames 0x24f, paths 0x252/0x253)
/// shown for the first 58 frames with sound 2 looping.
const LAUNCH_FRAMES: u16 = 0x24f;
const LAUNCH_PATHS: [u16; 2] = [0x252, 0x253];
const LAUNCH_LENGTH: usize = 0x3a;
/// Ticks shown before the start (`152c:0072(0x92)`).
pub const START_WAIT: u32 = 0x92;

struct Plane {
    path: Vec<(i16, i16, i16)>,
    index: usize,
    /// 16.16.
    speed: i32,
    distance: i64,
    /// Flight phase 0-2, set by path commands -9/-11, -8 and -10.
    phase: usize,
    finished: bool,
    top: [i32; 3],
    accel: [i32; 3],
    frames: ResourceId,
}

impl Plane {
    fn new(path: Vec<(i16, i16, i16)>, frames: ResourceId, (top, accel): ([i32; 3], [i32; 3])) -> Self {
        let distance = (path.first().map_or(0, |e| e.0) as i64) << 16;
        Plane { path, index: 0, speed: 0, distance, phase: 0, finished: false, top, accel, frames }
    }

    /// `3e77:0428`: towards the phase's top speed, from below when accelerating, from
    /// above when slowing.
    fn speed_up(&mut self) {
        let (a, top) = (self.accel[self.phase], self.top[self.phase]);
        self.speed += a;
        if (a >> 16) < 0 {
            if self.speed < top {
                self.speed = top;
            }
        } else if self.speed > top {
            self.speed = top;
        }
    }

    /// `3e77:04cc`: one path entry, running commands on the way. True on the finish line.
    fn step(&mut self) -> bool {
        let mut finished = false;
        for _ in 0..self.path.len() + 1 {
            self.index += 1;
            let Some(&(x, y, f)) = self.path.get(self.index) else {
                self.index = self.path.len().saturating_sub(1);
                return finished;
            };
            match f {
                -14 => scene_stop(x.max(0) as usize),
                -13 => {
                    let n = x.max(0) as usize;
                    if !scene_playing(n) {
                        scene_play(n, y >> 8 != 0, y as u8);
                    }
                }
                -12 => self.index = (self.index as isize + x as isize - 1).max(0) as usize,
                -11 | -9 => self.phase = 0,
                -10 => self.phase = 2,
                -8 => self.phase = 1,
                -7 | -6 => {}
                -2 => {
                    self.finished = true;
                    finished = true;
                }
                -1 => {
                    self.index -= 1;
                    return finished;
                }
                _ => return finished,
            }
        }
        finished
    }

    fn at(&self) -> (i16, i16, i16) {
        self.path.get(self.index).copied().unwrap_or((0, 0, 0))
    }
}

/// `3e77:0036`: top speeds and accelerations of the three flight phases.
fn stats(level: usize, parts: &[(u16, u16)], table: impl Fn(u16, usize) -> i32) -> ([i32; 3], [i32; 3]) {
    let mut top = table(TOP_SPEED, level);
    let mut accel = 0i32;
    for &(kind, v) in parts {
        let v = v as usize;
        let (t, add) = match kind {
            0x0d => (0x3baa, false),
            0x0e => (0x3bb6, false),
            0x0f => {
                accel = table(0x3bc6, v);
                continue;
            }
            0x10 => (0x3bce, true),
            0x11 => (0x3bde, true),
            0x12 => (0x3bee, true),
            0x13 => (0x3bfa, true),
            0x14 => (0x3c0a, true),
            0x15 => (0x3c1a, true),
            0x16 => (0x3c2a, true),
            0x17 => (0x3c3a, true),
            0x18 | 0x19 => (0x3c4a, false),
            0x1a => (0x3c6a, false),
            0x1b => (0x3c7a, false),
            0x1c => (0x3c8a, false),
            0x1d => (0x3c9a, false),
            0x1e => (0x3d2a, false),
            0x1f => (0x3d3a, false),
            0x20 => (0x3d4a, true),
            0x21 => (0x3d5a, false),
            0x24 => (0x3d6a, false),
            0x25 => (0x3d7a, false),
            0x26 => (0x3d8a, false),
            0x27 => (0x3d9a, false),
            0x28 => (0x3caa, false),
            0x29 => (0x3cba, false),
            0x2a => (0x3cca, false),
            0x2b => (0x3cda, false),
            0x2c => (0x3cea, true),
            0x2d => (0x3cfa, true),
            0x2e => (0x3d0a, false),
            0x2f => (0x3d1a, false),
            _ => continue,
        };
        if add {
            accel += table(t, v);
        } else {
            top -= table(t, v);
        }
    }
    if level == 1 {
        // the glider: pulled up at 0.3 to 5 on the launch, otherwise sinking towards 1.5
        // as fast as its parts make it
        let glide = 0x18000;
        return ([glide, 5 << 16, glide], [-accel, 0x4ccd, -accel]);
    }
    ([top; 3], [accel; 3])
}

fn path(assets: &Assets, id: u16) -> Vec<(i16, i16, i16)> {
    super::race::path(assets, id)
}

/// Scenery entries (x, y, frame) up to the frame -1 that ends the list.
fn scenery(words: &[i16], from: usize) -> Vec<(i16, i16, i16)> {
    words
        .get(from..)
        .unwrap_or(&[])
        .chunks_exact(4)
        .map(|c| (c[0], c[1], c[2]))
        .take_while(|e| e.2 != -1)
        .collect()
}

pub(super) struct Air {
    level: usize,
    /// Player, Morty.
    planes: [Plane; 2],
    far: Vec<(i16, i16, i16)>,
    near: Vec<(i16, i16, i16)>,
    /// 16.16 scroll of the near layer; the far layer moves a tenth as much.
    scroll: i64,
    /// Frame cycled through at each place, below DS:0x3b78[level].
    cycle: usize,
    cycles: usize,
    follow: [i16; 2],
    launch: Option<[Vec<(i16, i16, i16)>; 2]>,
    launch_frame: usize,
    pub layers: usize,
}

impl Air {
    /// Loads the level's race. `parts` and `morty` are the vehicles' (kind, variant) lists.
    pub fn new(assets: &mut Assets, level: usize, parts: &[(u16, u16)], morty: &[(u16, u16)], palette: &mut Palette) -> Self {
        let word = |t: u16| assets.exe.ds_word(t + 2 * level as u16).unwrap_or(0);
        let (pf, mf) = (word(PLAYER_FRAMES), word(MORTY_FRAMES));
        let (pp, mp) = (word(PLAYER_PATHS), word(MORTY_PATHS));
        let cycles = word(CYCLES).max(1) as usize;
        let follow = [
            assets.exe.ds_word(FOLLOW + 4 * level as u16).unwrap_or(1140) as i16,
            assets.exe.ds_word(FOLLOW + 4 * level as u16 + 2).unwrap_or(1170) as i16,
        ];
        let table = |t: u16, i: usize| {
            assets.exe.ds_bytes(t + 4 * i as u16, 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(0)
        };
        let mine = stats(level, parts, table);
        let theirs = stats(level, morty, table);
        let planes = [Plane::new(path(assets, pp), ResourceId(pf), mine), Plane::new(path(assets, mp), ResourceId(mf), theirs)];
        let layout: Vec<i16> = assets
            .res
            .get(ResourceId(LAYOUTS + level as u16))
            .map(|r| r.data.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
            .unwrap_or_default();
        let count = layout.first().copied().unwrap_or(0).max(0) as usize;
        let far = scenery(&layout, 1);
        let near = scenery(&layout, 2 + 4 * count);
        for g in [SCENERY, pf, mf] {
            assets.apply_group_palette(palette, ResourceId(g));
        }
        let launch = (level == 1).then(|| {
            assets.apply_group_palette(palette, ResourceId(LAUNCH_FRAMES));
            LAUNCH_PATHS.map(|p| path(assets, p))
        });
        Air { level, planes, far, near, scroll: 0, cycle: 0, cycles, follow, launch, launch_frame: 0, layers: 1 }
    }

    /// One race frame of `3e77:05e3`. Some(won) when an aircraft finished.
    pub fn frame(&mut self) -> Option<bool> {
        for p in self.planes.iter_mut() {
            p.speed_up();
        }
        for p in self.planes.iter_mut() {
            let before = p.distance >> 16;
            p.distance += p.speed as i64;
            if p.finished {
                continue;
            }
            for _ in 0..((p.distance >> 16) - before).max(0) {
                if p.step() {
                    break;
                }
            }
        }
        if self.launch.is_some() && self.launch_frame < LAUNCH_LENGTH {
            if self.launch_frame == 0 {
                scene_play(2, true, 3);
            }
            self.launch_frame += 1;
            if self.launch_frame == LAUNCH_LENGTH {
                scene_stop(2);
            }
        }
        // the view follows the leader once it is past the middle of the screen
        let screen_x = |p: &Plane| (p.at().0 as i64 - (self.scroll >> 16)) as i16;
        let [me, morty] = &self.planes;
        let mut follow = 0;
        if me.index >= morty.index {
            self.layers = 2;
            let x = screen_x(me);
            if x > 0xa0 && x < self.follow[0] {
                follow = me.speed;
            }
        }
        if morty.index > me.index {
            self.layers = 3;
            let x = screen_x(morty);
            if x > 0xa0 && x < self.follow[1] {
                follow = morty.speed;
            }
        }
        self.scroll += follow as i64;
        self.cycle = (self.cycle + 1) % self.cycles;
        match (me.finished, morty.finished) {
            (true, _) => Some(true),
            (false, true) => Some(false),
            _ => None,
        }
    }

    pub fn draw(&self, assets: &mut Assets, scr: &Screen, pal: &Palette, player_pal: &Palette) {
        let c = pal.colors[SKY as usize];
        let p = scr.to_window(vec2(0.0, 9.0));
        draw_rectangle(p.x, p.y, 320.0 * scr.scale, 156.0 * scr.scale, Color::from_rgba(c[0], c[1], c[2], 255));
        for (id, y) in [(GROUND, 131.0), (HORIZON, 111.0)] {
            if let Some(s) = assets.sprite(PicRef::top(id), pal) {
                scr.draw(&s, vec2(0.0, y));
            }
        }
        let near = (self.scroll >> 16) as i32;
        // 3e77:03c7 with a tenth of the scroll, rounded (3f50:0000)
        let far = ((self.scroll / 10 + 0x8000) >> 16) as i32;
        let scenery = assets.frame_indices(ResourceId(SCENERY));
        for (list, off) in [(&self.far, far), (&self.near, near)] {
            for &(x, y, f) in list.iter() {
                let x = x as i32 - off;
                if !(-400..=400).contains(&x) {
                    continue;
                }
                if let Some(s) = scenery.get(f.max(0) as usize).and_then(|&sub| assets.sprite(PicRef::sub(SCENERY, sub as u16), pal)) {
                    scr.draw(&s, vec2(x as f32, y as f32));
                }
            }
        }
        for (plane, pal) in [(&self.planes[0], player_pal), (&self.planes[1], pal)] {
            let (x, y, f) = plane.at();
            let frames = assets.frame_indices(plane.frames);
            let Some(&sub) = frames.get(f.max(0) as usize + self.cycle) else { continue };
            if let Some(s) = assets.sprite(PicRef::sub(plane.frames.0, sub as u16), pal) {
                scr.draw(&s, vec2((x as i32 - near) as f32, y as f32));
            }
        }
        if let (Some(paths), true) = (&self.launch, self.launch_frame < LAUNCH_LENGTH) {
            let frames = assets.frame_indices(ResourceId(LAUNCH_FRAMES));
            for path in paths {
                let Some(&(x, y, f)) = path.get(self.launch_frame) else { continue };
                if let Some(s) = frames.get(f.max(0) as usize).and_then(|&sub| assets.sprite(PicRef::sub(LAUNCH_FRAMES, sub as u16), pal)) {
                    scr.draw(&s, vec2((x as i32 - near) as f32, y as f32));
                }
            }
        }
        let _ = self.level;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glider_sinks_after_launch() {
        let (top, accel) = stats(1, &[(0x10, 0)], |t, _| if t == TOP_SPEED { 4 << 16 } else { 0x100 });
        assert_eq!(top, [0x18000, 5 << 16, 0x18000]);
        assert_eq!(accel, [-0x100, 0x4ccd, -0x100]);
        let mut p = Plane::new(vec![(0, 0, 0)], ResourceId(0), (top, accel));
        p.phase = 1;
        for _ in 0..30 {
            p.speed_up();
        }
        assert_eq!(p.speed, 5 << 16);
        p.phase = 0;
        p.speed_up();
        assert_eq!(p.speed, (5 << 16) - 0x100);
    }

    #[test]
    fn steps_follow_whole_distance() {
        let path = vec![(0, 0, 0), (1, 0, 0), (2, 0, 0), (0, 0, -2), (3, 0, 0), (0, 0, -1)];
        let mut p = Plane::new(path, ResourceId(0), ([2 << 16; 3], [0x18000; 3]));
        assert!(!p.step());
        assert!(!p.step());
        assert!(p.step());
        assert_eq!(p.at().0, 3);
        assert!(!p.step());
        assert_eq!(p.at().0, 3);
    }
}
