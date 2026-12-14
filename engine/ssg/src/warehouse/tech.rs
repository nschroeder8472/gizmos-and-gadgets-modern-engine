//! The Shady Glen Technology Center (`12e0:0148`, main state 3): the map of the three
//! buildings with the vehicles won in each, where the player picks the next building.
//!
//! Picture x01 0x1002 with palette 0x1004 and fragment 0xf6. The won vehicles are the
//! pictures of x01 0x1003 (sub 2 + building x 5 + level, at the positions of its subs 0 and
//! 1), drawn for each level up to the building's best (DS:0x4596), with colours 0x53-0x57
//! recoloured to 0x20 + 5 x the vehicle's colour (DS:0x5c10[area]) + 0..4. Two animations
//! (0x1005, 0x1007) run, music 0x1020 plays with mute list 2. Eight hot spots (DS:0x132,
//! 0x16 bytes: x, y, w, h at +2 and the command at +0x12) show a label by the mouse
//! (x01 0x101f[command - 3000]) and on a click: 3000 sign in, 3001-3003 the buildings.

use std::rc::Rc;

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use super::Warehouse;
use crate::anim::{Actor, Rng};
use crate::assets::{Assets, PicRef};
use crate::screen::Screen;
use crate::sound::Music;

const PICTURE: u16 = 0x1002;
const PALETTE: u16 = 0x1004;
const VEHICLES: u16 = 0x1003;
const ANIMS: [u16; 2] = [0x1005, 0x1007];
const MUSIC: u16 = 0x1020;
const LABELS: u16 = 0x101f;
const HOT_SPOTS: u16 = 0x132;
const SPOT_COUNT: u16 = 8;
/// Shown on arrival after all fifteen races are won (DS:0x5c0e == 15).
const ALL_WON: u16 = 0x106d;
/// A building whose five races are all won.
const BUILDING_DONE: u16 = 0x106e;
/// Colours recoloured to the vehicle's (`1473:077e` with 0x53-0x57).
const VEHICLE_COLORS: usize = 0x53;
const AREAS_PER_BUILDING: usize = 5;

/// What a hot spot does (its command less 3000).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    SignIn,
    Building(usize),
}

impl Spot {
    fn from_command(c: u16) -> Option<Self> {
        match c {
            3000 => Some(Spot::SignIn),
            // 0xbb9 is the automotive building (0), 0xbba aircraft (1), 0xbbb energy (2)
            3001..=3003 => Some(Spot::Building((c - 3001) as usize)),
            _ => None,
        }
    }

    fn label(self) -> u16 {
        match self {
            Spot::SignIn => 0,
            Spot::Building(b) => 1 + b as u16,
        }
    }
}

pub(super) struct Tech {
    palette: Palette,
    actors: Vec<Actor>,
    music: Music,
    spots: Vec<(Rect, Spot)>,
    rng: Rng,
    first: bool,
}

impl Tech {
    fn new(assets: &mut Assets, base: &Palette) -> Self {
        let mut palette = base.clone();
        for id in [PALETTE, 0xf6] {
            super::race::apply_fragment(assets, &mut palette, id);
        }
        let actors = ANIMS
            .iter()
            .filter_map(|&id| {
                let def: Rc<tlc::AnimDef> = assets.anim(ResourceId(id))?;
                assets.apply_group_palette(&mut palette, def.frames);
                let frames = assets.frame_indices(def.frames);
                let mut a = Actor::new(def, frames);
                a.set_sequence(0);
                Some(a)
            })
            .collect();
        for id in [VEHICLES, LABELS] {
            assets.apply_group_palette(&mut palette, ResourceId(id));
        }
        // 17ab:02de pushes each spot on the front of the list: the last one is tried first
        let spots = (0..SPOT_COUNT)
            .rev()
            .filter_map(|i| {
                let w = |k: u16| assets.exe.ds_word(HOT_SPOTS + 0x16 * i + 2 * k).unwrap_or(0);
                let rect = Rect::new(w(1) as f32, w(2) as f32, w(3) as f32, w(4) as f32);
                Spot::from_command(w(9)).map(|s| (rect, s))
            })
            .collect();
        let music = Music::load(assets, MUSIC);
        music.layers(2);
        music.play(true);
        Tech { palette, actors, music, spots, rng: Rng::new(0x1002), first: true }
    }

    fn spot(&self, at: Vec2) -> Option<Spot> {
        self.spots.iter().find(|(r, _)| r.contains(at)).map(|&(_, s)| s)
    }
}

/// A message resource's text (a group: its sub 1), on one line.
fn message_text(assets: &Assets, id: u16) -> Option<String> {
    let subs = assets.res.get(ResourceId(id)).ok()?.group().ok()?;
    let text: String = subs
        .get(1)?
        .data
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| if c < 0x20 || c > 0x7e { ' ' } else { c as char })
        .collect();
    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

impl Warehouse {
    pub(super) fn in_tech(&self) -> bool {
        self.tech.is_some()
    }

    /// Opens the Technology Center: after signing in, or from the race board's sign.
    pub fn open_tech(&mut self, assets: &mut Assets) {
        self.pause_music();
        self.music = None;
        if let Some(r) = self.race.take() {
            r.stop_music();
        }
        self.station = None;
        self.station_return = None;
        self.tech = Some(Tech::new(assets, &assets.base_palette.clone()));
    }

    pub(super) fn tech_frame(&mut self, assets: &mut Assets) {
        let all_won = self.races_won >= super::race::RACES;
        let Some(tech) = self.tech.as_mut() else { return };
        let Tech { actors, rng, .. } = tech;
        for a in actors.iter_mut() {
            a.tick(rng);
        }
        if std::mem::take(&mut tech.first) && all_won {
            if let Some(t) = message_text(assets, ALL_WON) {
                self.message = Some((t, 10 * 36));
            }
        }
    }

    pub(super) fn tech_mouse(&mut self, assets: &mut Assets, at: Vec2, pressed: bool) {
        let Some(tech) = self.tech.as_ref() else { return };
        if !pressed {
            return;
        }
        match tech.spot(at) {
            Some(Spot::SignIn) => {
                // state 2: back to the sign-in screen
                tech.music.stop();
                self.tech = None;
                self.sign_out = true;
            }
            Some(Spot::Building(b)) => self.choose_building(assets, b),
            None => {}
        }
    }

    /// `12e0:0148` 0x434-0x463 and state 4 (`12e0:0820`): the level after the building's
    /// best, unless all five are won.
    pub fn choose_building(&mut self, assets: &mut Assets, building: usize) {
        if self.best[building] >= 4 {
            if let Some(t) = message_text(assets, BUILDING_DONE) {
                self.message = Some((t, 8 * 36));
            }
            return;
        }
        if let Some(t) = self.tech.take() {
            t.music.stop();
        }
        let level = building * AREAS_PER_BUILDING + (self.best[building] + 1).max(0) as usize;
        self.set(assets, level, 1);
        self.chosen = true;
        self.save_request = true;
        self.spawn_player();
        // 12e0:0820: a level left by quitting is taken up again
        if let Some(state) = self.levels[building].clone() {
            self.resume(assets, &state);
        }
        self.start_music(assets);
    }

    pub(super) fn tech_palette(&self) -> Option<Palette> {
        self.tech.as_ref().map(|t| t.palette.clone())
    }

    pub(super) fn draw_tech(&mut self, assets: &mut Assets, scr: &Screen) {
        let Some(tech) = self.tech.as_ref() else { return };
        let pal = tech.palette.clone();
        if let Some(s) = assets.sprite(PicRef::top(PICTURE), &pal) {
            scr.draw(&s, vec2(0.0, 0.0));
        }
        let ints = |sub: u16| -> Vec<i16> {
            assets
                .res
                .get(ResourceId(VEHICLES))
                .ok()
                .and_then(|r| r.group().ok())
                .and_then(|g| g.get(sub as usize).map(|r| r.data.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()))
                .unwrap_or_default()
        };
        let (xs, ys) = (ints(0), ints(1));
        for b in 0..3 {
            for level in 0..=self.best[b].min(4) {
                if level < 0 {
                    break;
                }
                let area = b * AREAS_PER_BUILDING + level as usize;
                let color = self.area_colors[area] as usize;
                let mut p = pal.clone();
                for i in 0..5 {
                    p.colors[VEHICLE_COLORS + i] = pal.colors[(0x20 + 5 * color + i).min(255)];
                }
                let (Some(&x), Some(&y)) = (xs.get(area), ys.get(area)) else { continue };
                if let Some(s) = assets.sprite(PicRef::sub(VEHICLES, 2 + area as u16), &p) {
                    scr.draw(&s, vec2(x as f32, y as f32));
                }
            }
        }
        let shown: Vec<(PicRef, Vec2)> = tech
            .actors
            .iter()
            .filter(|a| !a.hidden)
            .filter_map(|a| a.picture().map(|p| (p, vec2(a.pos.0 as f32, a.pos.1 as f32))))
            .collect();
        for (p, at) in shown {
            if let Some(s) = assets.sprite(p, &pal) {
                scr.draw(&s, at);
            }
        }
        // the label follows the mouse, its arrow at the pointer
        if let Some(at) = scr.mouse() {
            if let Some(spot) = tech.spot(at) {
                let frames = assets.frame_indices(ResourceId(LABELS));
                if let Some(&sub) = frames.get(spot.label() as usize) {
                    if let Some(s) = assets.sprite(PicRef::sub(LABELS, sub as u16), &pal) {
                        scr.draw(&s, at.floor());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_map_to_spots() {
        assert_eq!(Spot::from_command(3000), Some(Spot::SignIn));
        assert_eq!(Spot::from_command(3001), Some(Spot::Building(0)));
        assert_eq!(Spot::from_command(3003), Some(Spot::Building(2)));
        assert_eq!(Spot::from_command(3004), None);
        assert_eq!(Spot::Building(1).label(), 2);
    }
}
