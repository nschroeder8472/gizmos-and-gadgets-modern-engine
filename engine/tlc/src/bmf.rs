//! BMF sound and music records, and the OPL (AdLib / Sound Blaster FM) half of the
//! sound driver that plays them (DOS segment 1bb4).
//!
//! A record starts `BMF\x1a`; the driver keeps a pointer 16 bytes in (the *base*), and
//! every offset below is from the base:
//!
//! - `+0` device: 0 raw speaker divisors, 1 speaker, 2 Tandy, 3 OPL, 4 MIDI. Each sound
//!   comes as a pair of records, id + 0 for the speaker and id + 1 for OPL.
//! - `+1` ticks to the next event, `+5` read offset, `+0xd` loop flag (driver state).
//! - `+0xe + 4 * ch`, 16 channels: flags (bit 7 used, bit 1 lost to a louder sound,
//!   bit 0 muted), program, pitch bend (low byte fine tune 0-7, high byte semitones).
//! - `+0x4e` first section, `+0x4f` current section, `+0x50` transpose.
//! - `+0x52` section count n, then n entries of (u16 offset, next section, transpose).
//! - Then, for OPL, an instrument count and u16 offsets of 11-byte instruments:
//!   five operator registers (0x20, 0x40, 0x60, 0x80, 0xe0), the 0xc0 register, and five
//!   more for the second operator.
//! - A section starts with one byte (0xff: two more follow), then MIDI-like events, each
//!   followed by a delay byte (0: the next event is now; 0xff: a u16 delay follows):
//!   `8c` key off (no note byte), `9c..bc note level` key on (level is the carrier's
//!   0x40 register), `cc..dc program`, `ec fine semitones` pitch bend, and
//!   `ff u16 length, data` meta events. Meta type 1 ends section `data[1]`.
//!
//! The driver runs at every second tick of the 145.65 Hz timer, 72.8 times a second.
//! OPL channels 6 to 10 are the rhythm-mode drums (bass, snare, tom, cymbal, hi-hat).

use std::sync::Arc;

use crate::{u16le, Error};

/// Driver ticks per second.
pub const TICK_HZ: f64 = 1_193_182.0 / 8192.0 / 2.0;

/// Somewhere to write OPL registers.
pub trait OplWrite {
    fn write(&mut self, reg: u8, val: u8);
}

/// Device numbers at `+0`.
pub const DEVICE_SPEAKER: u8 = 1;
pub const DEVICE_OPL: u8 = 3;

/// Operator offsets (DS:0x16fb) and each channel's two operators (DS:0x16e5, 0xff = none).
const OP_OFFSET: [u8; 18] = [0, 1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 16, 17, 18, 19, 20, 21];
const CHANNEL_OPS: [[u8; 2]; 11] =
    [[0, 3], [1, 4], [2, 5], [6, 9], [7, 10], [8, 11], [12, 15], [16, 255], [14, 255], [17, 255], [13, 255]];
/// Registers of an instrument's five operator bytes (DS:0x170d).
const OP_REGS: [u8; 5] = [0x20, 0x40, 0x60, 0x80, 0xe0];
/// F-numbers by fine tune (rows of 12 semitones, DS:0x1852).
const FNUM: [u16; 96] = [
    343, 364, 385, 408, 433, 459, 486, 515, 546, 579, 614, 650, 344, 365, 387, 410, 434, 460, 488, 517, 548, 581,
    615, 652, 345, 365, 387, 410, 435, 461, 489, 518, 549, 582, 617, 653, 346, 366, 388, 411, 436, 462, 490, 519,
    550, 583, 618, 655, 346, 367, 389, 412, 437, 463, 491, 520, 551, 584, 619, 657, 347, 368, 390, 413, 438, 464,
    492, 522, 553, 586, 621, 658, 348, 369, 391, 415, 439, 466, 493, 523, 554, 587, 622, 660, 349, 370, 392, 415,
    440, 467, 495, 524, 556, 589, 624, 661,
];
/// OPL channels the driver plays (DS:0x1658 for device 3).
const OPL_CHANNELS: usize = 11;

/// One section: where its events start, the section after it (0xff = none) and its
/// transpose.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub start: usize,
    pub next: u8,
    pub transpose: u8,
}

/// A parsed BMF record.
#[derive(Clone, Debug)]
pub struct Bmf {
    /// The record from the base (16 bytes in).
    base: Vec<u8>,
    pub device: u8,
    pub sections: Vec<Section>,
    /// Offsets of the 11-byte instruments.
    pub instruments: Vec<usize>,
}

impl Bmf {
    pub fn parse(data: &[u8]) -> Result<Self, Error> {
        if data.get(..4) != Some(b"BMF\x1a") {
            return Err(Error::Corrupt("not a BMF record"));
        }
        let base = data.get(16..).ok_or(Error::Corrupt("BMF header"))?.to_vec();
        let at = |o: usize| base.get(o).copied().ok_or(Error::Corrupt("BMF header"));
        let device = at(0)?;
        let n = at(0x52)? as usize;
        let sections = (0..n)
            .map(|i| {
                Ok(Section { start: u16le(&base, 0x53 + 4 * i)? as usize, next: at(0x55 + 4 * i)?, transpose: at(0x56 + 4 * i)? })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let ni = at(0x53 + 4 * n)? as usize;
        let instruments =
            (0..ni).map(|i| u16le(&base, 0x54 + 4 * n + 2 * i).map(|v| v as usize)).collect::<Result<Vec<_>, _>>()?;
        Ok(Bmf { base, device, sections, instruments })
    }

    /// Channels the record uses (flag bit 7).
    pub fn uses_channel(&self, ch: usize) -> bool {
        self.base.get(0xe + 4 * ch).is_some_and(|f| f & 0x80 != 0)
    }
}

/// The driver's start-up writes (`1bb4:00de`): rhythm mode on, everything else cleared,
/// waveform select enabled.
pub fn init_opl(opl: &mut impl OplWrite) {
    opl.write(0xbd, 0x20);
    opl.write(0x08, 0);
    for ch in 0..9 {
        opl.write(0xa0 + ch, 0);
        opl.write(0xb0 + ch, 0);
    }
    for &op in &OP_OFFSET {
        for reg in [0xe0, 0x20, 0x40, 0x60, 0x80] {
            opl.write(reg + op, 0);
        }
    }
    opl.write(0x01, 0x20);
}

/// What a callback asks the driver to do (the game's callbacks call back into it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// `1bb4:0d26`: a section's transpose.
    Transpose { section: u8, value: u8 },
    /// `1cdd:0423`: every channel unmuted, then these muted.
    Mutes(Vec<u8>),
}

/// Called when a sound has played `period` ticks of a section (`1bb4:0be5`, `0db3`).
pub type Callback = Box<dyn FnMut() -> Vec<Action> + Send>;

/// Index of a loaded sound.
pub type Handle = usize;

/// A loaded sound: the driver's per-record state (what it keeps from `+1` to `+0x51`).
struct Voice {
    bmf: Arc<Bmf>,
    /// DS:0x1558: playing.
    active: bool,
    /// DS:0x1598.
    priority: u8,
    /// Forgotten when it stops (the game let go of it while it played on).
    release: bool,
    delay: u32,
    /// `+3`: ticks since the section started; `+7` the callback's period.
    ticks: u16,
    period: u16,
    callback: Option<Callback>,
    pos: usize,
    section: u8,
    first: u8,
    looping: bool,
    /// Section transposes: the record's table, which `1bb4:0d26` changes.
    transposes: Vec<u8>,
    transpose: u8,
    running: u8,
    /// `+0xe + 4 * ch`: flags (bit 7 used, bit 1 lost to a louder sound, bit 0 muted by
    /// the game), program, pitch bend.
    flags: [u8; 16],
    program: [u8; 16],
    bend: [u16; 16],
    /// Note playing on each channel; 0x80 and up: none (DS:0x1673).
    note: [u8; 16],
}

impl Voice {
    fn byte(&self, o: usize) -> u8 {
        self.bmf.base.get(o).copied().unwrap_or(0xff)
    }

    fn word(&self, o: usize) -> u16 {
        self.byte(o) as u16 | (self.byte(o + 1) as u16) << 8
    }

    fn used(&self, ch: usize) -> bool {
        self.flags[ch] & 0x80 != 0
    }

    fn silent(&self, ch: usize) -> bool {
        ch >= OPL_CHANNELS || self.flags[ch] & 3 != 0
    }

    /// `1bb4:0045`.
    fn start_section(&mut self, s: u8) -> bool {
        self.delay = 1;
        self.ticks = 0;
        self.section = s;
        self.bend = [0; 16];
        let Some(sec) = self.bmf.sections.get(s as usize).copied() else { return false };
        self.transpose = self.transposes.get(s as usize).copied().unwrap_or(0);
        let mut si = sec.start;
        if self.byte(si) == 0xff {
            si += 2;
        }
        self.pos = si + 1;
        true
    }
}

/// The OPL half of the sound driver (DOS segment 1bb4). Every loaded sound shares one
/// chip. A sound that starts takes each channel it uses from a sound of lower priority,
/// which plays on without it, and is silent itself on channels that a sound of the same
/// or higher priority holds. A channel that is let go returns to the loudest sound still
/// playing that uses it.
pub struct Driver {
    voices: Vec<Option<Voice>>,
    /// DS:0x15d8: the sound holding each channel, and its priority.
    owner: [Option<(Handle, u8)>; OPL_CHANNELS],
    /// Last 0xb0 value per melodic channel (DS:0x16de) and the 0xbd register (DS:0x16e4).
    b0: [u8; 6],
    bd: u8,
}

impl Default for Driver {
    fn default() -> Self {
        Driver { voices: Vec::new(), owner: [None; OPL_CHANNELS], b0: [0; 6], bd: 0x20 }
    }
}

impl Driver {
    pub fn new() -> Self {
        Self::default()
    }

    /// `1bb4:0ebc`: makes a record playable. Speaker records load but never play.
    pub fn load(&mut self, bmf: Arc<Bmf>) -> Handle {
        let mut flags = [0u8; 16];
        for (ch, f) in flags.iter_mut().enumerate() {
            *f = bmf.base.get(0xe + 4 * ch).copied().unwrap_or(0) & 0x80;
        }
        let v = Voice {
            transposes: bmf.sections.iter().map(|s| s.transpose).collect(),
            bmf,
            active: false,
            priority: 0,
            release: false,
            delay: 1,
            ticks: 0,
            period: 0,
            callback: None,
            pos: 0,
            section: 0,
            first: 0,
            looping: false,
            transpose: 0,
            running: 0,
            flags,
            program: [0xff; 16],
            bend: [0; 16],
            note: [0x80; 16],
        };
        match self.voices.iter().position(|v| v.is_none()) {
            Some(h) => {
                self.voices[h] = Some(v);
                h
            }
            None => {
                self.voices.push(Some(v));
                self.voices.len() - 1
            }
        }
    }

    fn voice(&mut self, h: Handle) -> Option<&mut Voice> {
        self.voices.get_mut(h).and_then(|v| v.as_mut())
    }

    /// `1bb4:0d8f`: stops the sound and forgets it.
    pub fn unload(&mut self, h: Handle, opl: &mut impl OplWrite) {
        self.stop(h, opl);
        if let Some(v) = self.voices.get_mut(h) {
            *v = None;
        }
    }

    /// Forgets the sound once it has played out; a loop stops now.
    pub fn release(&mut self, h: Handle, opl: &mut impl OplWrite) {
        let Some(v) = self.voice(h) else { return };
        if v.active && !v.looping {
            v.release = true;
        } else {
            self.unload(h, opl);
        }
    }

    /// `1bb4:0c1e`.
    pub fn playing(&self, h: Handle) -> bool {
        self.voices.get(h).and_then(|v| v.as_ref()).is_some_and(|v| v.active)
    }

    /// `1bb4:0c0c`: ticks since the current section started.
    pub fn ticks(&self, h: Handle) -> u16 {
        self.voices.get(h).and_then(|v| v.as_ref()).map_or(0, |v| v.ticks)
    }

    /// Channels the sound uses, as a mask.
    pub fn channels(&self, h: Handle) -> u16 {
        self.voices
            .get(h)
            .and_then(|v| v.as_ref())
            .map_or(0, |v| (0..OPL_CHANNELS).filter(|&c| v.used(c)).fold(0, |m, c| m | 1 << c))
    }

    /// `1bb4:10c1`: plays from `section` (when the record has it), over and over with
    /// `looping`. A sound already playing starts over.
    pub fn play(&mut self, h: Handle, section: u8, priority: u8, looping: bool, opl: &mut impl OplWrite) {
        let Some(v) = self.voice(h) else { return };
        if v.bmf.device != DEVICE_OPL || v.bmf.sections.is_empty() {
            return;
        }
        v.looping = looping;
        v.release = false;
        if (section as usize) < v.bmf.sections.len() {
            v.first = section;
        }
        let first = v.first;
        if v.active {
            for ch in 0..OPL_CHANNELS {
                let v = self.voices[h].as_ref().unwrap();
                if v.used(ch) && v.flags[ch] & 3 == 0 {
                    self.key_off(opl, ch);
                }
            }
            self.voices[h].as_mut().unwrap().start_section(first);
            return;
        }
        v.start_section(first);
        for ch in 0..OPL_CHANNELS {
            if !self.voices[h].as_ref().unwrap().used(ch) {
                continue;
            }
            if let Some((other, p)) = self.owner[ch] {
                if priority <= p {
                    self.voices[h].as_mut().unwrap().flags[ch] |= 2;
                    continue;
                }
                if let Some(o) = self.voice(other) {
                    o.flags[ch] |= 2;
                }
                self.key_off(opl, ch);
            }
            let v = self.voices[h].as_mut().unwrap();
            v.flags[ch] &= !2;
            v.program[ch] = 0xff;
            self.owner[ch] = Some((h, priority));
        }
        let v = self.voices[h].as_mut().unwrap();
        v.priority = priority;
        v.active = true;
    }

    /// `1bb4:084a` / `077c`: stops the sound and hands its channels on.
    pub fn stop(&mut self, h: Handle, opl: &mut impl OplWrite) {
        let Some(v) = self.voice(h) else { return };
        if !v.active {
            return;
        }
        v.active = false;
        let mut freed = [false; OPL_CHANNELS];
        for (ch, f) in freed.iter_mut().enumerate() {
            let v = self.voices[h].as_mut().unwrap();
            if v.used(ch) && v.flags[ch] & 2 == 0 {
                v.flags[ch] |= 2;
                let audible = v.flags[ch] & 1 == 0;
                self.owner[ch] = None;
                *f = true;
                if audible {
                    self.key_off(opl, ch);
                }
            }
        }
        for ch in (0..OPL_CHANNELS).filter(|&c| freed[c]) {
            // the loudest sound still playing on the channel; the lowest handle wins a tie
            let mut best: Option<(Handle, u8)> = None;
            for (i, o) in self.voices.iter().enumerate().rev() {
                let Some(o) = o else { continue };
                if o.active && o.used(ch) && best.is_none_or(|(_, p)| p <= o.priority) {
                    best = Some((i, o.priority));
                }
            }
            if let Some((i, p)) = best {
                self.owner[ch] = Some((i, p));
                let o = self.voices[i].as_mut().unwrap();
                o.flags[ch] &= !2;
                let (program, audible) = (o.program[ch], o.flags[ch] & 1 == 0);
                if program < 0x80 && audible {
                    self.instrument(opl, i, ch, program);
                }
            }
        }
        if self.voices[h].as_ref().is_some_and(|v| v.release) {
            self.voices[h] = None;
        }
    }

    /// `1bb4:0f01`: the game mutes one channel of the sound.
    pub fn mute(&mut self, h: Handle, ch: usize, opl: &mut impl OplWrite) {
        let Some(v) = self.voice(h) else { return };
        if ch >= 16 {
            return;
        }
        let audible = v.active && v.used(ch) && v.flags[ch] & 3 == 0;
        v.flags[ch] |= 1;
        if audible {
            self.key_off(opl, ch);
        }
    }

    /// `1bb4:0f50`.
    pub fn unmute(&mut self, h: Handle, ch: usize) {
        if let Some(v) = self.voice(h) {
            if ch < 16 {
                v.flags[ch] &= !1;
            }
        }
    }

    /// `1cdd:0423`: unmutes every channel, then mutes `channels`.
    pub fn mutes(&mut self, h: Handle, channels: &[u8], opl: &mut impl OplWrite) {
        for ch in 0..16 {
            self.unmute(h, ch);
        }
        for &ch in channels {
            self.mute(h, ch as usize, opl);
        }
    }

    /// `1bb4:0d26`: a section's transpose; the playing section takes it at once.
    pub fn set_transpose(&mut self, h: Handle, section: u8, value: u8) {
        let Some(v) = self.voice(h) else { return };
        if let Some(t) = v.transposes.get_mut(section as usize) {
            *t = value;
            if v.section == section {
                v.transpose = value;
            }
        }
    }

    /// `1bb4:0be5`: `callback` runs whenever the sound has played `period` ticks of a
    /// section.
    pub fn set_callback(&mut self, h: Handle, period: u16, callback: Callback) {
        if let Some(v) = self.voice(h) {
            v.period = period;
            v.callback = Some(callback);
        }
    }

    /// One driver tick (`1bb4:0db3`).
    pub fn tick(&mut self, opl: &mut impl OplWrite) {
        for h in 0..self.voices.len() {
            let Some(v) = self.voices[h].as_mut() else { continue };
            if !v.active {
                continue;
            }
            v.ticks = v.ticks.wrapping_add(1);
            if v.ticks == v.period {
                let actions = v.callback.as_mut().map(|cb| cb()).unwrap_or_default();
                for a in actions {
                    match a {
                        Action::Transpose { section, value } => self.set_transpose(h, section, value),
                        Action::Mutes(chs) => self.mutes(h, &chs, opl),
                    }
                }
            }
            let v = self.voices[h].as_mut().unwrap();
            v.delay = v.delay.wrapping_sub(1) & 0xffff;
            if v.delay == 0 {
                self.events(h, opl);
            }
        }
    }

    /// `1bb4:0ad6`.
    fn events(&mut self, h: Handle, opl: &mut impl OplWrite) {
        let mut si = self.voices[h].as_ref().unwrap().pos;
        // a broken stream must not spin forever
        for _ in 0..10_000 {
            let v = self.voices[h].as_mut().unwrap();
            // 1bb4:093f
            let (mut al, mut ah) = (v.byte(si), v.byte(si + 1));
            si += 2;
            if al < 0x80 {
                ah = al;
                si -= 1;
                al = v.running;
            }
            v.running = al;
            let ch = (al & 0xf) as usize;
            let silent = v.silent(ch);
            if al < 0x90 {
                si -= 1;
                if !silent {
                    v.note[ch] = al;
                    self.key_off(opl, ch);
                }
            } else if al < 0xc0 {
                let level = v.byte(si);
                si += 1;
                if !silent {
                    self.level(opl, ch, level);
                    self.key_on(opl, h, ch, ah);
                }
            } else if al < 0xe0 {
                if ah != v.program[ch] {
                    v.program[ch] = ah;
                    if !silent {
                        self.instrument(opl, h, ch, ah);
                    }
                }
            } else if al < 0xf0 {
                let bend = ah as u16 | (v.byte(si) as u16) << 8;
                si += 1;
                if bend != v.bend[ch] {
                    v.bend[ch] = bend;
                    let note = v.note[ch];
                    if !silent && note < 0x80 {
                        self.key_on(opl, h, ch, note);
                    }
                }
            } else {
                // 1bb4:08ef
                si -= 1;
                let len = v.word(si) as usize;
                si += 2;
                let (kind, arg) = (v.byte(si), v.byte(si + 1));
                si += len;
                if kind == 1 && arg == v.section {
                    let next = v.bmf.sections.get(v.section as usize).map_or(0xff, |s| s.next);
                    let next = if next != 0xff {
                        next
                    } else if v.looping {
                        v.first
                    } else {
                        self.stop(h, opl);
                        return;
                    };
                    if !v.start_section(next) {
                        self.stop(h, opl);
                        return;
                    }
                    si = v.pos;
                    continue;
                }
            }
            // the delay
            let v = self.voices[h].as_mut().unwrap();
            let d = v.byte(si);
            si += 1;
            match d {
                0 => continue,
                0xff => {
                    v.delay = v.word(si) as u32;
                    si += 2;
                }
                d => v.delay = d as u32,
            }
            v.pos = si;
            return;
        }
        self.stop(h, opl);
    }

    /// `1bb4:0218`: the level byte goes to the carrier's 0x40 register (the driver's master
    /// and channel volumes are at full).
    fn level(&self, opl: &mut impl OplWrite, ch: usize, level: u8) {
        let ops = CHANNEL_OPS[ch];
        let op = if ops[1] == 0xff { ops[0] } else { ops[1] };
        opl.write(0x40 + OP_OFFSET[op as usize], level);
    }

    /// `1bb4:0270`.
    fn instrument(&self, opl: &mut impl OplWrite, h: Handle, ch: usize, program: u8) {
        let Some(v) = self.voices[h].as_ref() else { return };
        let Some(&at) = v.bmf.instruments.get(program as usize) else { return };
        let ops = CHANNEL_OPS[ch];
        let mut si = at;
        for (k, reg) in OP_REGS.iter().enumerate() {
            opl.write(reg + OP_OFFSET[ops[0] as usize], v.byte(si + k));
        }
        si += 5;
        // the 0xc0 register: melodic channels and the drums' own channels (7 and 9 have none)
        let c0 = match ch {
            0..=6 => Some(ch),
            8 => Some(8),
            10 => Some(7),
            _ => None,
        };
        if let Some(c) = c0 {
            opl.write(0xc0 + c as u8, v.byte(si));
            si += 1;
        }
        if ops[1] != 0xff {
            for (k, reg) in OP_REGS.iter().enumerate() {
                opl.write(reg + OP_OFFSET[ops[1] as usize], v.byte(si + k));
            }
        }
    }

    /// `1bb4:0343`.
    fn key_on(&mut self, opl: &mut impl OplWrite, h: Handle, ch: usize, note: u8) {
        let v = self.voices[h].as_mut().unwrap();
        v.note[ch] = note;
        if note >= 0x80 {
            return;
        }
        let [fine, semis] = v.bend[ch].to_le_bytes();
        let n = (note as i16 + v.transpose as i8 as i16 + semis as i16 - 12).clamp(0, 0x5f) as usize;
        let (octave, semi) = (n / 12, n % 12);
        let fnum = FNUM.get(fine as usize * 12 + semi).copied().unwrap_or(FNUM[semi]);
        let lo = fnum as u8;
        let hi = (fnum >> 8) as u8 | (octave as u8) << 2;
        if ch < 6 {
            let hi = hi | 0x20;
            opl.write(0xa0 + ch as u8, lo);
            self.b0[ch] = hi;
            opl.write(0xb0 + ch as u8, hi);
        } else {
            let reg = match ch {
                9 => 8,
                10 => 7,
                c => c as u8,
            };
            opl.write(0xa0 + reg, lo);
            opl.write(0xb0 + reg, hi);
            self.bd |= 1 << (10 - ch);
            opl.write(0xbd, self.bd);
        }
    }

    /// `1bb4:0302`.
    fn key_off(&mut self, opl: &mut impl OplWrite, ch: usize) {
        if ch < 6 {
            opl.write(0xb0 + ch as u8, self.b0[ch] & 0xdf);
        } else if ch < OPL_CHANNELS {
            self.bd &= !(1 << (10 - ch));
            opl.write(0xbd, self.bd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Log(Vec<(u8, u8)>);
    impl OplWrite for Log {
        fn write(&mut self, reg: u8, val: u8) {
            self.0.push((reg, val));
        }
    }

    /// Electricity sound 0 (x01 0x11cd, sub-record 0): one note on channel 0.
    const ONE_NOTE: &str = "424d461a000000000000000000000000030000000000000000000000000080ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000ff000000000000016500ff00015a000200a749020c0100776b0000c0000090400c068000ff02000100";

    fn one_note() -> Bmf {
        let bytes: Vec<u8> = (0..ONE_NOTE.len()).step_by(2).map(|i| u8::from_str_radix(&ONE_NOTE[i..i + 2], 16).unwrap()).collect();
        Bmf::parse(&bytes).unwrap()
    }

    #[test]
    fn parses_header() {
        let b = one_note();
        assert_eq!(b.device, DEVICE_OPL);
        assert_eq!(b.sections.len(), 1);
        assert_eq!(b.sections[0].start, 0x65);
        assert_eq!(b.instruments, vec![0x5a]);
        assert!(b.uses_channel(0) && !b.uses_channel(1));
    }

    #[test]
    fn plays_one_note() {
        let mut d = Driver::new();
        let h = d.load(Arc::new(one_note()));
        let mut log = Log(vec![]);
        d.play(h, 0, 0, false, &mut log);
        d.tick(&mut log);
        // instrument, level, then note 0x40 (E4: f-number 433, block 4) keyed on
        assert_eq!(&log.0[..5], &[(0x20, 0x02), (0x40, 0x00), (0x60, 0xa7), (0x80, 0x49), (0xe0, 0x02)]);
        assert_eq!(log.0[5], (0xc0, 0x0c));
        assert_eq!(log.0[11], (0x43, 0x0c));
        assert_eq!(&log.0[12..], &[(0xa0, 433u16 as u8), (0xb0, 0x20 | 4 << 2 | 1)]);
        log.0.clear();
        for _ in 0..5 {
            d.tick(&mut log);
        }
        assert!(log.0.is_empty() && d.playing(h));
        d.tick(&mut log);
        assert_eq!(log.0, vec![(0xb0, 4 << 2 | 1), (0xb0, 4 << 2 | 1)]);
        assert!(!d.playing(h));
    }

    #[test]
    fn louder_sound_takes_the_channel_and_gives_it_back() {
        let mut d = Driver::new();
        let quiet = d.load(Arc::new(one_note()));
        let loud = d.load(Arc::new(one_note()));
        let mut log = Log(vec![]);
        d.play(quiet, 0, 1, true, &mut log);
        d.play(loud, 0, 5, false, &mut log);
        log.0.clear();
        // the quiet sound runs on without its channel: none of its writes reach the chip
        d.tick(&mut log);
        assert_eq!(log.0.iter().filter(|w| w.0 == 0xb0).count(), 1);
        assert!(d.playing(quiet) && d.playing(loud));
        log.0.clear();
        d.stop(loud, &mut log);
        // the channel is back with the quiet sound's instrument
        assert!(log.0.contains(&(0x20, 0x02)));
        assert!(d.playing(quiet));
    }

    #[test]
    fn same_priority_does_not_take_a_channel() {
        let mut d = Driver::new();
        let a = d.load(Arc::new(one_note()));
        let b = d.load(Arc::new(one_note()));
        let mut log = Log(vec![]);
        d.play(a, 0, 3, true, &mut log);
        d.play(b, 0, 3, false, &mut log);
        log.0.clear();
        d.tick(&mut log);
        assert_eq!(log.0.iter().filter(|w| w.0 == 0xb0).count(), 1);
    }

    #[test]
    fn muted_channel_stays_quiet_and_callback_runs() {
        let mut d = Driver::new();
        let h = d.load(Arc::new(one_note()));
        let mut log = Log(vec![]);
        d.play(h, 0, 0, true, &mut log);
        d.mutes(h, &[0], &mut log);
        log.0.clear();
        d.tick(&mut log);
        assert!(log.0.iter().all(|w| w.0 != 0xb0));
        d.set_callback(h, 2, Box::new(|| vec![Action::Mutes(vec![])]));
        d.tick(&mut log);
        d.tick(&mut log);
        log.0.clear();
        // unmuted at tick 2; the next note keys on
        for _ in 0..8 {
            d.tick(&mut log);
        }
        assert!(log.0.iter().any(|w| w.0 == 0xb0 && w.1 & 0x20 != 0));
    }
}
