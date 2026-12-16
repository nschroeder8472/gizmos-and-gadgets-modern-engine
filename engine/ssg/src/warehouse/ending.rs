//! The ending (main state 15, `2fcb:0640`): after the race that makes fifteen won
//! (DS:0x16be), the board (`3f56:092d`) leads here instead of to its signs. Super Solver
//! tells Morty to leave Shady Glen, and Morty takes off in his blimp with the trophy.
//!
//! `1473:07d9(first, end, delay, cues, sounds)` plays the delta frames 0x3000-0x30c9
//! ("RunSkipDump", as the D records of [`tlc::anim`]) over the screen, which still holds
//! the board's palette. Before each frame it waits `delay` (0x12) ticks of the 145.65 Hz
//! timer after the last one; after drawing frame n it runs the next cue of DS:0x236c if
//! the cue is for frame n. A cue is four words: type, frame, a, b.
//! - 0: wait a more ticks (`152c:0072`; the speech bubbles stay 1460 ticks, ten seconds)
//! - 1: play sound a of x01 0x108d at priority b (`1cdd:03c9`, which adds 0x3f)
//! - 2: stop sound a (`1cdd:0409`)
//! - 5: play sound a looped at priority b
//! - 6: the end of the table
//!
//! Music x01 0x30ca loops with mute list 1. Every 0x250 driver ticks the callback
//! `12e0:00ea` moves a counter from 1: 2, 3 and 4 select those mute lists, 5 unmutes every
//! channel, 6 does nothing and 7 starts over at 0 (then 1, the first list).
//!
//! After the last frame the game waits for a key or a click (`198d:02a5`), stops the
//! music, clears the building's level in progress, saves (`2b5a:01ea`) and goes to state
//! 17, which leads to the end of the state table: the program ends.

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::assets::{Assets, Sprite};
use crate::screen::Screen;
use crate::sound::{Group, Music};

const FIRST: u16 = 0x3000;
const END: u16 = 0x30ca;
/// Ticks between frames.
const DELAY: u32 = 0x12;
const CUES: u16 = 0x236c;
const SOUNDS: u16 = 0x108d;
const MUSIC: u16 = 0x30ca;
/// Driver ticks between the music callback's calls.
const MUSIC_PERIOD: u16 = 0x250;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cue {
    pub kind: i16,
    pub frame: i16,
    pub a: i16,
    pub b: i16,
}

/// The cue table at DS:0x236c, up to its end entry (type 6).
pub(super) fn cues(assets: &Assets) -> Vec<Cue> {
    let mut out = Vec::new();
    for i in 0..64u16 {
        let Some(b) = assets.exe.ds_bytes(CUES + 8 * i, 8) else { break };
        let w = |k: usize| i16::from_le_bytes([b[k], b[k + 1]]);
        let cue = Cue { kind: w(0), frame: w(2), a: w(4), b: w(6) };
        if cue.kind == 6 {
            break;
        }
        out.push(cue);
    }
    out
}

pub(super) struct Ending {
    canvas: Vec<u8>,
    palette: Palette,
    /// The next frame's record.
    next: u16,
    /// Frames drawn so far (the cues' frame numbers count from 0).
    shown: i16,
    cues: Vec<Cue>,
    cue: usize,
    /// Ticks since the last frame, and the ticks until the next one.
    ticks: u32,
    due: u32,
    sprite: Option<Sprite>,
    _music: Music,
    sounds: Group,
}

impl Ending {
    pub fn new(assets: &Assets, palette: Palette) -> Self {
        let music = Music::load(assets, MUSIC);
        let lists: Vec<Vec<u8>> = (0..=4).map(|n| music.mute_list(n)).collect();
        let mut counter = 1usize;
        music.set_callback(
            MUSIC_PERIOD,
            Box::new(move || {
                counter += 1;
                let mut out = Vec::new();
                if counter < 5 {
                    out.push(tlc::bmf::Action::Mutes(lists[counter].clone()));
                } else if counter == 5 {
                    out.push(tlc::bmf::Action::Mutes(Vec::new()));
                }
                if counter == 7 {
                    counter = 0;
                }
                out
            }),
        );
        music.play(true);
        music.layers(1);
        Ending {
            canvas: vec![0; 320 * 200],
            palette,
            next: FIRST,
            shown: 0,
            cues: cues(assets),
            cue: 0,
            ticks: 0,
            due: DELAY,
            sprite: None,
            _music: music,
            sounds: Group::load(assets, SOUNDS),
        }
    }

    /// Every frame has been drawn: the game waits for a key or a click.
    pub fn finished(&self) -> bool {
        self.next >= END
    }

    /// `ticks` of the 145.65 Hz timer pass.
    pub fn tick(&mut self, assets: &Assets, ticks: u32) {
        self.ticks += ticks;
        while !self.finished() && self.ticks >= self.due {
            self.ticks -= self.due;
            self.due = DELAY + self.step(assets);
        }
    }

    /// Draws the next frame and runs its cue; returns the extra wait it asks for.
    fn step(&mut self, assets: &Assets) -> u32 {
        if let Ok(r) = assets.res.get(ResourceId(self.next)) {
            let _ = tlc::anim::apply_delta(&mut self.canvas, &r.data);
        }
        self.sprite = None;
        self.next += 1;
        let mut wait = 0;
        if let Some(&c) = self.cues.get(self.cue).filter(|c| c.frame == self.shown) {
            self.cue += 1;
            let priority = (c.b as u8).wrapping_add(0x3f);
            match c.kind {
                0 => wait = c.a.max(0) as u32,
                1 => self.sounds.play(c.a as usize, priority, false),
                2 => self.sounds.stop(c.a as usize),
                5 => self.sounds.play(c.a as usize, priority, true),
                _ => {}
            }
        }
        self.shown += 1;
        wait
    }

    pub fn draw(&mut self, scr: &Screen) {
        if self.shown == 0 {
            return;
        }
        let sprite = self.sprite.get_or_insert_with(|| {
            let rgba: Vec<u8> = self.canvas.iter().flat_map(|&i| {
                let c = self.palette.colors[i as usize];
                [c[0], c[1], c[2], 255]
            }).collect();
            let t = Texture2D::from_rgba8(320, 200, &rgba);
            t.set_filter(FilterMode::Nearest);
            Sprite { texture: t, logical: vec2(320.0, 200.0), hd: false }
        });
        scr.draw(sprite, vec2(0.0, 0.0));
    }

    /// Something has been drawn (the board stays on the screen until the first frame).
    pub fn started(&self) -> bool {
        self.shown > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets() -> Option<Assets> {
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        Assets::open(&game, None).ok()
    }

    #[test]
    fn cue_table_ends_after_the_blimp_leaves() {
        let Some(a) = assets() else {
            eprintln!("game files missing; skipped");
            return;
        };
        let c = cues(&a);
        assert_eq!(c.len(), 25);
        // the three speech bubbles before the blimp, and the one after it, stay ten seconds
        let waits: Vec<i16> = c.iter().filter(|c| c.kind == 0).map(|c| c.frame).collect();
        assert_eq!(waits, [15, 17, 19, 116]);
        assert!(c.iter().all(|c| c.kind != 0 || c.a == 1460));
        assert!(c.windows(2).all(|w| w[0].frame < w[1].frame));
    }

    #[test]
    fn every_frame_applies() {
        let Some(a) = assets() else { return };
        let mut canvas = vec![0u8; 320 * 200];
        for id in FIRST..END {
            let r = a.res.get(ResourceId(id)).unwrap();
            assert_eq!(r.kind, b'D');
            tlc::anim::apply_delta(&mut canvas, &r.data).unwrap_or_else(|e| panic!("frame {id:04x}: {e:?}"));
        }
    }
}
