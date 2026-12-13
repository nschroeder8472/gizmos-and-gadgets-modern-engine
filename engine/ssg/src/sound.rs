//! Sound effects: BMF records played through an emulated OPL2 (`oplon`), as on a Sound
//! Blaster.
//!
//! Each puzzle loads one x01 group of sounds (`3924:0000`: the id plus DS:0x5b88, which is 1
//! for FM cards) and plays them by index with a priority (`3924:00ae`), loops one
//! (`00cb`), stops one (`00e8`), changes section 0's transpose (`0124`) or waits for one to
//! end (`005b`). Here each sound is rendered once, through the driver port in
//! `tlc::bmf` and a chip of its own, into a WAV that macroquad plays.
//!
//! The driver shares one chip between sounds: a sound that starts takes the OPL channels
//! it uses from sounds of lower priority, and is silent where a sound of the same or
//! higher priority holds them. Here a sound replaces the sounds of lower priority that
//! share a channel with it, and does not play when one of the same or higher priority
//! holds every channel it needs. A sound started again starts over.

use std::cell::Cell;
use std::collections::HashMap;
use std::task::{Context, Poll, Waker};

use macroquad::audio::{load_sound_from_bytes, play_sound, stop_sound, PlaySoundParams, Sound};
use tlc::bmf::{init_opl, Bmf, OplWrite, Player, TICK_HZ};
use tlc::ResourceId;

use crate::assets::Assets;

/// Output sample rate (macroquad mixes at 44100 Hz).
const RATE: u32 = 44_100;
/// Longest release tail kept after a sound's last event, in seconds.
const TAIL: f64 = 2.0;
/// OPL output is about ±4084 per operator; this keeps a few voices inside 16 bits.
const GAIN: i32 = 2;
/// Channels the driver plays on the OPL.
const CHANNELS: usize = 11;

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static LOG: Cell<bool> = const { Cell::new(false) };
}

/// Turns playback on (after the window is up); until then sounds are silent, as in tests.
pub fn enable(on: bool) {
    ENABLED.with(|e| e.set(on));
    LOG.with(|l| l.set(std::env::var_os("SSG_SOUND_LOG").is_some()));
}

fn enabled() -> bool {
    ENABLED.with(|e| e.get())
}

struct Chip(oplon::Opl2);

impl OplWrite for Chip {
    fn write(&mut self, reg: u8, val: u8) {
        self.0.write_reg(reg, val);
    }
}

/// A sound rendered to 16-bit mono samples, and how long the driver keeps its channels
/// (until its last event) in seconds.
pub struct Rendered {
    pub samples: Vec<i16>,
    pub busy: f64,
}

/// Plays `section` of `bmf` once (or one pass of a loop) and renders it.
pub fn render(bmf: &Bmf, transpose: Option<u8>, looping: bool) -> Rendered {
    let mut chip = Chip(oplon::Opl2::new(RATE));
    init_opl(&mut chip);
    let mut player = Player::new(bmf, 0, false, transpose);
    let per_tick = RATE as f64 / TICK_HZ;
    let mut samples = Vec::new();
    let mut due = 0.0;
    let mut ticks = 0u32;
    // at most a minute of events
    while !player.finished() && ticks < 60 * 73 {
        player.tick(&mut chip);
        ticks += 1;
        due += per_tick;
        while (samples.len() as f64) < due {
            samples.push(sample(&mut chip));
        }
    }
    let busy = samples.len() as f64 / RATE as f64;
    if !looping {
        let end = samples.len() + (TAIL * RATE as f64) as usize;
        while samples.len() < end && chip.0.any_active() {
            samples.push(sample(&mut chip));
        }
    }
    Rendered { samples, busy }
}

fn sample(chip: &mut Chip) -> i16 {
    let (l, _) = chip.0.render_frame();
    (l * GAIN).clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// 16-bit mono PCM in a WAV container.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

/// Runs a future that is ready at once (macroquad's sound loading is, off the web).
fn now<T>(f: impl std::future::Future<Output = T>) -> Option<T> {
    let mut f = std::pin::pin!(f);
    match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(v) => Some(v),
        Poll::Pending => None,
    }
}

/// The FM records of a sound group (`id + 1`).
pub fn load_group(assets: &Assets, id: u16) -> Vec<Option<Bmf>> {
    assets
        .res
        .get(ResourceId(id + 1))
        .and_then(|r| r.group())
        .map(|subs| subs.iter().map(|s| Bmf::parse(&s.data).ok()).collect())
        .unwrap_or_default()
}

/// The sound groups of the puzzles, by DOS module: balance, gear, simple machines and
/// jigsaw, electricity, force, magnet, energy.
pub const PUZZLE_GROUPS: [u16; 7] = [0x11c6, 0x11c8, 0x11ca, 0x11cc, 0x11ce, 0x11d0, 0x11d2];

/// Writes `<group>_<index>.wav` for every puzzle sound.
pub fn dump_puzzle_sounds(assets: &Assets, dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    for group in PUZZLE_GROUPS {
        for (i, b) in load_group(assets, group).iter().enumerate() {
            if let Some(b) = b {
                let _ = std::fs::write(dir.join(format!("{group:04x}_{i:02}.wav")), wav(&render(b, None, false).samples));
            }
        }
    }
}

struct Playing {
    index: usize,
    sound: Sound,
    priority: u8,
    channels: u16,
    started: f64,
    busy: f64,
    looping: bool,
}

/// One puzzle's sounds.
pub struct Sounds {
    group: u16,
    bmfs: Vec<Option<Bmf>>,
    transpose: HashMap<usize, u8>,
    cache: HashMap<(usize, Option<u8>, bool), (Sound, f64)>,
    playing: Vec<Playing>,
    clock: f64,
}

impl Sounds {
    pub fn new(assets: &Assets, group: u16) -> Self {
        Sounds {
            group,
            bmfs: load_group(assets, group),
            transpose: HashMap::new(),
            cache: HashMap::new(),
            playing: Vec::new(),
            clock: 0.0,
        }
    }

    /// Moves the clock that tells when sounds end.
    pub fn tick(&mut self, dt: f64) {
        self.clock += dt;
        let now = self.clock;
        self.playing.retain(|p| p.looping || now - p.started < p.busy);
    }

    fn channels(&self, index: usize) -> u16 {
        self.bmfs
            .get(index)
            .and_then(|b| b.as_ref())
            .map_or(0, |b| (0..CHANNELS).filter(|&c| b.uses_channel(c)).fold(0, |m, c| m | 1 << c))
    }

    /// `3924:00ae`: plays sound `index` once.
    pub fn play(&mut self, index: usize, priority: u8) {
        self.start(index, priority, false);
    }

    /// `3924:00cb`: plays sound `index` over and over.
    pub fn play_looped(&mut self, index: usize, priority: u8) {
        self.start(index, priority, true);
    }

    /// `3924:00e8`.
    pub fn stop(&mut self, index: usize) {
        self.playing.retain(|p| {
            if p.index == index {
                stop_sound(&p.sound);
            }
            p.index != index
        });
    }

    /// `3924:00fc`.
    pub fn stop_all(&mut self) {
        for p in self.playing.drain(..) {
            stop_sound(&p.sound);
        }
    }

    /// `3924:0124`: section 0's transpose for later plays of `index`.
    pub fn set_transpose(&mut self, index: usize, transpose: u8) {
        self.transpose.insert(index, transpose);
    }

    /// `3924:005b` waits for this.
    pub fn is_playing(&self, index: usize) -> bool {
        self.playing.iter().any(|p| p.index == index)
    }

    fn start(&mut self, index: usize, priority: u8, looping: bool) {
        if LOG.with(|l| l.get()) {
            eprintln!("sound {:04x}[{index}] priority {priority}{}", self.group, if looping { " looped" } else { "" });
        }
        self.stop(index);
        let wanted = self.channels(index);
        // channels held by sounds that do not give way
        let held = self.playing.iter().filter(|p| p.priority >= priority).fold(0u16, |m, p| m | p.channels);
        let channels = wanted & !held;
        if wanted != 0 && channels == 0 {
            return;
        }
        // sounds of lower priority lose these channels, and stop when they have none left
        self.playing.retain_mut(|p| {
            if p.priority < priority {
                p.channels &= !channels;
            }
            let keep = p.channels != 0 || wanted == 0;
            if !keep {
                stop_sound(&p.sound);
            }
            keep
        });
        if !enabled() {
            return;
        }
        let transpose = self.transpose.get(&index).copied();
        let key = (index, transpose, looping);
        if !self.cache.contains_key(&key) {
            let Some(bmf) = self.bmfs.get(index).and_then(|b| b.as_ref()) else { return };
            let r = render(bmf, transpose, looping);
            let Some(Ok(sound)) = now(load_sound_from_bytes(&wav(&r.samples))) else { return };
            self.cache.insert(key, (sound, r.busy));
        }
        let (sound, busy) = &self.cache[&key];
        play_sound(sound, PlaySoundParams { looped: looping, volume: 1.0 });
        self.playing.push(Playing {
            index,
            sound: sound.clone(),
            priority,
            channels,
            started: self.clock,
            busy: *busy,
            looping,
        });
    }
}

impl Drop for Sounds {
    /// Loops stop with the puzzle; a sound already started plays out.
    fn drop(&mut self) {
        if enabled() {
            for p in self.playing.iter().filter(|p| p.looping) {
                stop_sound(&p.sound);
            }
        }
    }
}

/// The sounds every puzzle module plays at the same moments, by index in its group.
#[derive(Clone, Copy, Debug)]
pub struct Cues {
    /// The HINT button (priority 5).
    pub hint: usize,
    /// Leaving the puzzle without solving it (priority 5).
    pub exit: usize,
    /// The first of four fanfares; `38e2:0299` plays one at random when the puzzle is
    /// solved.
    pub fanfare: usize,
    /// `38e2:03bf`: four times, each after the last has ended, while 100 points at a time
    /// go on the score.
    pub score: usize,
}

/// A puzzle's sounds and the cues they share.
pub struct PuzzleSounds {
    pub sounds: Sounds,
    cues: Cues,
    score_left: u8,
    rng: crate::anim::Rng,
}

impl PuzzleSounds {
    pub fn new(assets: &Assets, group: u16, cues: Cues) -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() | 1);
        PuzzleSounds { sounds: Sounds::new(assets, group), cues, score_left: 0, rng: crate::anim::Rng::new(seed) }
    }

    pub fn tick(&mut self, dt: f64) {
        self.sounds.tick(dt);
        if self.score_left > 0 && !self.sounds.is_playing(self.cues.score) {
            self.score_left -= 1;
            self.sounds.play(self.cues.score, 5);
        }
    }

    pub fn play(&mut self, index: usize, priority: u8) {
        self.sounds.play(index, priority);
    }

    pub fn hint(&mut self) {
        self.sounds.play(self.cues.hint, 5);
    }

    pub fn leave(&mut self) {
        self.sounds.play(self.cues.exit, 5);
    }

    /// `38e2:0299` passes no priority; the word the stack holds there makes it 0.
    pub fn solved(&mut self) {
        let k = self.rng.next() as usize % 4;
        self.sounds.play(self.cues.fanfare + k, 0);
        self.score_left = 4;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets() -> Option<Assets> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        Assets::open(&dir, None).ok()
    }

    #[test]
    fn every_puzzle_sound_renders() {
        let Some(a) = assets() else { return };
        for group in PUZZLE_GROUPS {
            let bmfs = load_group(&a, group);
            assert!(!bmfs.is_empty(), "group {group:04x}");
            for (i, b) in bmfs.iter().enumerate() {
                let b = b.as_ref().unwrap_or_else(|| panic!("{group:04x}[{i}] does not parse"));
                let r = render(b, None, false);
                assert!(r.busy > 0.0 && r.busy < 10.0, "{group:04x}[{i}] lasts {}", r.busy);
                let peak = r.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                assert!(peak > 300, "{group:04x}[{i}] is silent ({peak})");
            }
        }
    }
}
