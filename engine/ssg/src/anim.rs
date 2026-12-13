//! Actors (running animation definitions) and the director that runs scripts of them.
//!
//! Timing follows the original: the PIT runs at 1193182 / 8192 = 145.65 Hz and the
//! director advances one game frame every 4 ticks (about 36.4 frames per second).

use std::collections::HashMap;
use std::rc::Rc;

use macroquad::prelude::*;
use tlc::{AnimDef, Op, ResourceId};

use crate::assets::{Assets, PicRef};

pub const TICK_HZ: f64 = 1_193_182.0 / 8192.0;
pub const TICKS_PER_FRAME: u32 = 4;
pub const FRAME_SECONDS: f64 = TICKS_PER_FRAME as f64 / TICK_HZ;
/// Seconds-to-ticks factor the game uses (`* 0x92`).
pub const TICKS_PER_SECOND: u32 = 146;

pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(seed | 1)
    }
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    pub fn range(&mut self, lo: i16, hi: i16) -> i16 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next() % (hi - lo) as u32) as i16
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Finish {
    Running,
    /// Ended with -1000: removed from the display list.
    Removed,
    /// Ended with -2: keeps showing its last frame.
    Held,
}

pub struct Actor {
    def: Rc<AnimDef>,
    /// Group sub-record index for each frame number.
    frames: Rc<Vec<usize>>,
    seq: usize,
    step: usize,
    countdown: i32,
    reload: i32,
    base: (i16, i16),
    pub pos: (i16, i16),
    pub frame: Option<u16>,
    pub hidden: bool,
    pub finish: Finish,
}

impl Actor {
    pub fn new(def: Rc<AnimDef>, frames: Rc<Vec<usize>>) -> Self {
        let reload = def.sequences.first().map(|s| s.speed as i32).unwrap_or(0);
        Actor { def, frames, seq: 0, step: 0, countdown: 0, reload, base: (0, 0), pos: (0, 0), frame: None, hidden: true, finish: Finish::Running }
    }

    /// Starts sequence `seq` from its first step (`174b:030b`, `0285`).
    pub fn set_sequence(&mut self, seq: usize) {
        if let Some(s) = self.def.sequences.get(seq) {
            self.seq = seq;
            self.reload = s.speed as i32;
        }
        self.step = 0;
        self.countdown = 0;
        self.finish = Finish::Running;
    }

    /// One game frame (`174b:001a`).
    pub fn tick(&mut self, rng: &mut Rng) {
        if self.finish != Finish::Running {
            return;
        }
        self.countdown -= 1;
        if self.countdown >= 0 {
            return;
        }
        self.countdown = self.reload;
        let def = self.def.clone();
        let steps = &def.sequences[self.seq].steps;
        // a malformed script could loop on commands forever; the original would hang
        for _ in 0..steps.len() * 4 + 16 {
            let Some(step) = steps.get(self.step) else {
                self.finish = Finish::Removed;
                return;
            };
            match step.decode() {
                Op::Frame { frame, dx, dy, flags } => {
                    self.frame = Some(frame);
                    self.pos = (self.base.0 + dx, self.base.1 + dy);
                    self.hidden = flags & 0x8000 != 0;
                    self.step += 1;
                    return;
                }
                Op::End => {
                    self.finish = Finish::Removed;
                    return;
                }
                Op::Hold => {
                    self.finish = Finish::Held;
                    return;
                }
                Op::Restart => self.step = 0,
                Op::Goto(n) => self.step = n as usize,
                Op::Hide => {
                    self.hidden = true;
                    self.step += 1;
                    return;
                }
                Op::SetX(x) => (self.base.0, self.step) = (x, self.step + 1),
                Op::SetY(y) => (self.base.1, self.step) = (y, self.step + 1),
                Op::AddX(d) => (self.base.0, self.step) = (self.base.0 + d, self.step + 1),
                Op::RandomX(lo, hi) => (self.base.0, self.step) = (rng.range(lo, hi), self.step + 1),
                Op::RandomY(lo, hi) => (self.base.1, self.step) = (rng.range(lo, hi), self.step + 1),
                // 174b:019b: sound a of the scene group, looped by b's high byte, at b's low
                // byte as priority
                Op::Sound(a, b) => {
                    crate::sound::scene_play(a.max(0) as usize, b >> 8 != 0, b as u8);
                    self.step += 1;
                }
                Op::StopSound(a) => {
                    crate::sound::scene_stop(a.max(0) as usize);
                    self.step += 1;
                }
                // 174b:01c7 waits for the sound to end; here only this actor waits
                Op::WaitSound(a) => {
                    if crate::sound::scene_playing(a.max(0) as usize) {
                        return;
                    }
                    self.step += 1;
                }
                Op::Sleep(s) => {
                    self.countdown += s as i32 * TICKS_PER_SECOND as i32;
                    self.hidden = true;
                    self.step += 1;
                    return;
                }
                Op::Unknown(_) => self.step += 1,
            }
        }
        self.finish = Finish::Removed;
    }

    pub fn picture(&self) -> Option<PicRef> {
        if self.hidden || self.finish == Finish::Removed {
            return None;
        }
        let sub = *self.frames.get(self.frame? as usize)?;
        Some(PicRef { id: self.def.frames, sub: Some(sub as u16) })
    }
}

enum Channel {
    /// Start the item at `idx` on the next frame.
    Start(usize),
    /// Waiting until the director's frame counter passes the value, then continue at idx.
    Wait(u32, usize),
    /// Running actor `uid`; continue at idx when it finishes.
    Playing(u64, usize),
    /// Reached -1 (or a bad entry).
    Ended,
}

struct Slot {
    uid: u64,
    channel: usize,
    actor: Actor,
}

/// Runs one script table: parallel channels, each a list of actors played in turn
/// (`2c11:0000`).
pub struct Director {
    scripts: Vec<Vec<i16>>,
    channels: Vec<Channel>,
    defs: HashMap<u16, (Rc<AnimDef>, Rc<Vec<usize>>)>,
    list: Vec<Slot>,
    next_uid: u64,
    pub frame: u32,
}

impl Director {
    pub fn new(scripts: Vec<Vec<i16>>, assets: &mut Assets) -> Self {
        let mut defs = HashMap::new();
        for &w in scripts.iter().flatten() {
            if w > 0 && !defs.contains_key(&(w as u16)) {
                if let Some(d) = assets.anim(ResourceId(w as u16)) {
                    let frames = assets.frame_indices(d.frames);
                    defs.insert(w as u16, (d, frames));
                }
            }
        }
        let channels = (0..scripts.len()).map(|_| Channel::Start(0)).collect();
        Director { scripts, channels, defs, list: Vec::new(), next_uid: 0, frame: 0 }
    }

    /// Frame groups used by this script, whose palette fragments the original applies on load.
    pub fn groups(&self) -> Vec<ResourceId> {
        let mut g: Vec<ResourceId> = self.defs.values().map(|(d, _)| d.frames).collect();
        g.sort();
        g.dedup();
        g
    }

    pub fn channel_ended(&self, c: usize) -> bool {
        matches!(self.channels.get(c), Some(Channel::Ended) | None)
    }

    pub fn step(&mut self, rng: &mut Rng) {
        // start pending channel items
        for c in 0..self.channels.len() {
            let Channel::Start(idx) = self.channels[c] else { continue };
            let script = &self.scripts[c];
            self.channels[c] = match script.get(idx).copied() {
                Some(-2) => Channel::Wait(self.frame + *script.get(idx + 1).unwrap_or(&0) as u32, idx + 2),
                Some(id) if id > 0 => match self.defs.get(&(id as u16)) {
                    Some((d, f)) => {
                        let uid = self.next_uid;
                        self.next_uid += 1;
                        let at = self.list.iter().position(|s| s.channel > c).unwrap_or(self.list.len());
                        self.list.insert(at, Slot { uid, channel: c, actor: Actor::new(d.clone(), f.clone()) });
                        Channel::Playing(uid, idx + 1)
                    }
                    None => Channel::Start(idx + 1),
                },
                _ => Channel::Ended,
            };
        }
        for s in &mut self.list {
            s.actor.tick(rng);
        }
        let finished: Vec<u64> = self.list.iter().filter(|s| s.actor.finish != Finish::Running).map(|s| s.uid).collect();
        self.list.retain(|s| s.actor.finish != Finish::Removed);
        self.frame += 1;
        for ch in &mut self.channels {
            match *ch {
                Channel::Wait(until, idx) if until < self.frame => *ch = Channel::Start(idx),
                Channel::Playing(uid, idx) if finished.contains(&uid) => *ch = Channel::Start(idx),
                _ => {}
            }
        }
    }

    pub fn pictures(&self) -> impl Iterator<Item = (PicRef, Vec2)> + '_ {
        self.list
            .iter()
            .filter_map(|s| s.actor.picture().map(|p| (p, vec2(s.actor.pos.0 as f32, s.actor.pos.1 as f32))))
    }
}
