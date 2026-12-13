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

/// One sound playing on the OPL, as the driver's per-sound state and its OPL handler
/// (`1bb4:0ad6`). The chip state the driver shares between sounds (key-on bits of 0xb0
/// and 0xbd) lives here too, so each player owns a chip of its own.
pub struct Player<'a> {
    bmf: &'a Bmf,
    delay: u32,
    pos: usize,
    section: u8,
    first: u8,
    looping: bool,
    /// Section 0's transpose, as `3924:0124` sets it.
    transpose0: u8,
    transpose: u8,
    running: u8,
    program: [u8; 16],
    bend: [u16; 16],
    /// Note playing on each channel; 0x80 and up: none (DS:0x1673).
    note: [u8; 16],
    /// Last 0xb0 value per melodic channel (DS:0x16de) and the 0xbd register (DS:0x16e4).
    b0: [u8; 6],
    bd: u8,
    done: bool,
}

impl<'a> Player<'a> {
    /// Starts `section` (`1bb4:10c1`); with `looping` the sound starts over from it when
    /// it ends. `transpose0` replaces section 0's transpose.
    pub fn new(bmf: &'a Bmf, section: u8, looping: bool, transpose0: Option<u8>) -> Self {
        let mut p = Player {
            bmf,
            delay: 1,
            pos: 0,
            section,
            first: section,
            looping,
            transpose0: transpose0.unwrap_or_else(|| bmf.sections.first().map_or(0, |s| s.transpose)),
            transpose: 0,
            running: 0,
            program: [0xff; 16],
            bend: [0; 16],
            note: [0x80; 16],
            b0: [0; 6],
            bd: 0x20,
            done: bmf.device != DEVICE_OPL || bmf.sections.is_empty(),
        };
        if !p.done {
            p.start_section(section);
        }
        p
    }

    pub fn finished(&self) -> bool {
        self.done
    }

    fn byte(&self, o: usize) -> u8 {
        self.bmf.base.get(o).copied().unwrap_or(0xff)
    }

    fn word(&self, o: usize) -> u16 {
        self.byte(o) as u16 | (self.byte(o + 1) as u16) << 8
    }

    /// `1bb4:0045`.
    fn start_section(&mut self, s: u8) {
        self.delay = 1;
        self.section = s;
        self.bend = [0; 16];
        let Some(sec) = self.bmf.sections.get(s as usize).copied() else {
            self.done = true;
            return;
        };
        self.transpose = if s == 0 { self.transpose0 } else { sec.transpose };
        let mut si = sec.start;
        let b = self.byte(si);
        si += 1;
        if b == 0xff {
            si += 2;
        }
        self.pos = si;
    }

    fn muted(&self, ch: usize) -> bool {
        ch >= OPL_CHANNELS
    }

    /// One driver tick (`1bb4:0db3`): counts down the delay and reads events when it runs
    /// out.
    pub fn tick(&mut self, opl: &mut impl OplWrite) {
        if self.done {
            return;
        }
        self.delay = self.delay.wrapping_sub(1) & 0xffff;
        if self.delay == 0 {
            self.events(opl);
        }
    }

    /// `1bb4:0ad6`.
    fn events(&mut self, opl: &mut impl OplWrite) {
        let mut si = self.pos;
        // a broken stream must not spin forever
        for _ in 0..10_000 {
            // 1bb4:093f
            let (mut al, mut ah) = (self.byte(si), self.byte(si + 1));
            si += 2;
            if al < 0x80 {
                ah = al;
                si -= 1;
                al = self.running;
            }
            self.running = al;
            let ch = (al & 0xf) as usize;
            if al < 0x90 {
                si -= 1;
                if !self.muted(ch) {
                    self.note[ch] = al;
                    self.key_off(opl, ch);
                }
            } else if al < 0xc0 {
                let level = self.byte(si);
                si += 1;
                if !self.muted(ch) {
                    self.level(opl, ch, level);
                    self.key_on(opl, ch, ah);
                }
            } else if al < 0xe0 {
                if ah != self.program[ch] {
                    self.program[ch] = ah;
                    if !self.muted(ch) {
                        self.instrument(opl, ch, ah);
                    }
                }
            } else if al < 0xf0 {
                let bend = ah as u16 | (self.byte(si) as u16) << 8;
                si += 1;
                if bend != self.bend[ch] {
                    self.bend[ch] = bend;
                    if !self.muted(ch) && self.note[ch] < 0x80 {
                        self.key_on(opl, ch, self.note[ch]);
                    }
                }
            } else {
                // 1bb4:08ef
                si -= 1;
                let len = self.word(si) as usize;
                si += 2;
                let (kind, arg) = (self.byte(si), self.byte(si + 1));
                si += len;
                if kind == 1 && arg == self.section {
                    let next = self.bmf.sections.get(self.section as usize).map_or(0xff, |s| s.next);
                    let next = if next != 0xff {
                        next
                    } else if self.looping {
                        self.first
                    } else {
                        self.stop(opl);
                        return;
                    };
                    self.start_section(next);
                    if self.done {
                        return;
                    }
                    si = self.pos;
                    continue;
                }
            }
            // the delay
            let d = self.byte(si);
            si += 1;
            match d {
                0 => continue,
                0xff => {
                    self.delay = self.word(si) as u32;
                    si += 2;
                }
                d => self.delay = d as u32,
            }
            self.pos = si;
            return;
        }
        self.done = true;
    }

    /// Silences every channel the sound uses (`1bb4:077c` / `0641`).
    pub fn stop(&mut self, opl: &mut impl OplWrite) {
        for ch in 0..OPL_CHANNELS {
            if self.bmf.uses_channel(ch) {
                self.key_off(opl, ch);
            }
        }
        self.done = true;
    }

    /// `1bb4:0218`: the level byte goes to the carrier's 0x40 register (the driver's master
    /// and channel volumes are at full).
    fn level(&self, opl: &mut impl OplWrite, ch: usize, level: u8) {
        let ops = CHANNEL_OPS[ch];
        let op = if ops[1] == 0xff { ops[0] } else { ops[1] };
        opl.write(0x40 + OP_OFFSET[op as usize], level);
    }

    /// `1bb4:0270`.
    fn instrument(&self, opl: &mut impl OplWrite, ch: usize, program: u8) {
        let Some(&at) = self.bmf.instruments.get(program as usize) else { return };
        let ops = CHANNEL_OPS[ch];
        let mut si = at;
        for (k, reg) in OP_REGS.iter().enumerate() {
            opl.write(reg + OP_OFFSET[ops[0] as usize], self.byte(si + k));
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
            opl.write(0xc0 + c as u8, self.byte(si));
            si += 1;
        }
        if ops[1] != 0xff {
            for (k, reg) in OP_REGS.iter().enumerate() {
                opl.write(reg + OP_OFFSET[ops[1] as usize], self.byte(si + k));
            }
        }
    }

    /// `1bb4:0343`.
    fn key_on(&mut self, opl: &mut impl OplWrite, ch: usize, note: u8) {
        self.note[ch] = note;
        if note >= 0x80 {
            return;
        }
        let [fine, semis] = self.bend[ch].to_le_bytes();
        let n = (note as i16 + self.transpose as i8 as i16 + semis as i16 - 12).clamp(0, 0x5f) as usize;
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
        let b = one_note();
        let mut p = Player::new(&b, 0, false, None);
        let mut log = Log(vec![]);
        p.tick(&mut log);
        // instrument, level, then note 0x40 (E4: f-number 433, block 4) keyed on
        assert_eq!(&log.0[..5], &[(0x20, 0x02), (0x40, 0x00), (0x60, 0xa7), (0x80, 0x49), (0xe0, 0x02)]);
        assert_eq!(log.0[5], (0xc0, 0x0c));
        assert_eq!(log.0[11], (0x43, 0x0c));
        assert_eq!(&log.0[12..], &[(0xa0, 433u16 as u8), (0xb0, 0x20 | 4 << 2 | 1)]);
        log.0.clear();
        for _ in 0..5 {
            p.tick(&mut log);
        }
        assert!(log.0.is_empty() && !p.finished());
        p.tick(&mut log);
        assert_eq!(log.0, vec![(0xb0, 4 << 2 | 1), (0xb0, 4 << 2 | 1)]);
        assert!(p.finished());
    }
}
