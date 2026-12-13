//! The opening sequence, ported from overlay `2c11` (`043f`, `05cf`, `0630`, `077f`, `07e5`).
//!
//! Each part draws a background into the saved screen, optionally adds pictures to the
//! visible screen only, then runs an animation script table until a timeout or until one
//! script channel ends. The original then fades to black before the next part.
//! The blimp's speech text (from `0630`) needs the font renderer and is not drawn yet.

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::anim::{Director, Rng, FRAME_SECONDS, TICKS_PER_FRAME, TICKS_PER_SECOND};
use crate::assets::{palette_hash, Assets, PicRef};
use crate::screen::Screen;

#[derive(Clone, Copy, PartialEq)]
enum Entry {
    /// Keep the screen as it is.
    Cut,
    /// Fade in from black (`1473:02a0`).
    FromBlack,
    /// Cross-fade from the previous palette (`1473:02db`).
    Cross,
}

#[derive(Clone, Copy)]
enum Exit {
    Seconds(u32),
    Channel(usize),
}

enum Extras {
    /// Clear pictures drawn on the visible screen only (`1473:0365` restores the saved screen).
    Restore,
    /// Add the I/G placement list of a group (`2c11:03a7`).
    Placements(u16),
    /// Add pictures: (group, sub-record, x, y).
    Pictures(&'static [(u16, u16, i16, i16)]),
}

struct Part {
    background: Option<u16>,
    palette: &'static [u16],
    extras: Extras,
    /// Data-segment offset of the script table in `ssg.exe`.
    script: u16,
    entry: Entry,
    exit: Exit,
    fade_out: bool,
}

const PARTS: &[Part] = &[
    // 043f: title over the city at night
    Part { background: Some(0x1002), palette: &[0x1000], extras: Extras::Placements(0x1001), script: 0x2090, entry: Entry::FromBlack, exit: Exit::Seconds(1), fade_out: false },
    Part { background: None, palette: &[], extras: Extras::Pictures(&[(0x1028, 0, 59, 9)]), script: 0x2090, entry: Entry::Cut, exit: Exit::Seconds(3), fade_out: false },
    Part {
        background: None,
        palette: &[],
        extras: Extras::Pictures(&[(0x1028, 1, 52, 51), (0x1028, 2, 99, 138), (0x1028, 3, 0, 181)]),
        script: 0x2090,
        entry: Entry::Cut,
        exit: Exit::Seconds(5),
        fade_out: false,
    },
    // 05cf: dawn, cross-fade to the day palette
    Part { background: None, palette: &[0x1004], extras: Extras::Restore, script: 0x2096, entry: Entry::Cross, exit: Exit::Channel(0), fade_out: true },
    // 0630 + 077f: the blimp
    Part { background: Some(0x1009), palette: &[0x100a], extras: Extras::Restore, script: 0x209c, entry: Entry::FromBlack, exit: Exit::Channel(2), fade_out: true },
    // 07e5: back over the city by day
    Part { background: Some(0x1002), palette: &[0x1004], extras: Extras::Restore, script: 0x20a2, entry: Entry::FromBlack, exit: Exit::Channel(0), fade_out: true },
];

/// Palette fades take 8 VGA palette writes (`1473:015c`), one per 70 Hz retrace.
const FADE_SECONDS: f32 = 8.0 / 70.0;

enum Phase {
    Running,
    /// Part ended without a fade; start the next one.
    Next,
    FadingOut(f32),
}

pub struct Intro {
    part: usize,
    director: Option<Director>,
    background: Option<PicRef>,
    extras: Vec<(PicRef, Vec2)>,
    palette: Palette,
    /// Palette shown before the current fade-in started (black for `FromBlack`).
    fade_from: Option<Palette>,
    fade_t: f32,
    phase: Phase,
    rng: Rng,
    clock: f64,
    pub done: bool,
}

fn lerp(a: &Palette, b: &Palette, t: f32) -> Palette {
    let mut out = b.clone();
    for (o, (x, y)) in out.colors.iter_mut().zip(a.colors.iter().zip(b.colors.iter())) {
        for k in 0..3 {
            o[k] = (x[k] as f32 + (y[k] as f32 - x[k] as f32) * t).round() as u8;
        }
    }
    out
}

impl Intro {
    pub fn new(assets: &mut Assets) -> Self {
        let mut intro = Intro {
            part: 0,
            director: None,
            background: None,
            extras: Vec::new(),
            palette: assets.base_palette.clone(),
            fade_from: None,
            fade_t: 1.0,
            phase: Phase::Running,
            rng: Rng::new(0x1993),
            clock: 0.0,
            done: false,
        };
        intro.start_part(assets);
        intro
    }

    fn start_part(&mut self, assets: &mut Assets) {
        let Some(p) = PARTS.get(self.part) else {
            self.done = true;
            return;
        };
        let previous = self.palette.clone();
        if let Some(bg) = p.background {
            self.background = Some(PicRef::top(bg));
        }
        match &p.extras {
            Extras::Restore => self.extras.clear(),
            Extras::Placements(g) => self.extras.extend(assets.placements(*g)),
            Extras::Pictures(list) => {
                self.extras.extend(list.iter().map(|&(g, s, x, y)| (PicRef::sub(g, s), vec2(x as f32, y as f32))))
            }
        }
        let scripts = assets.exe.script_table(p.script).unwrap_or_default();
        let director = Director::new(scripts, assets);
        let mut pal = self.palette.clone();
        let fragments: Vec<u16> = p.palette.to_vec();
        for f in fragments {
            if let Ok(rec) = assets.res.get(ResourceId(f)) {
                if let Ok(frag) = tlc::PaletteFragment::parse(&rec.data) {
                    pal.apply(&frag);
                }
            }
        }
        for g in director.groups() {
            assets.apply_group_palette(&mut pal, g);
        }
        self.palette = pal;
        self.director = Some(director);
        self.fade_t = 0.0;
        self.fade_from = match p.entry {
            Entry::Cut => None,
            Entry::FromBlack => Some(Palette { colors: [[0; 3]; 256] }),
            Entry::Cross => Some(previous),
        };
        self.phase = Phase::Running;
    }

    pub fn skip(&mut self) {
        self.done = true;
    }

    pub fn update(&mut self, assets: &mut Assets, dt: f32) {
        if self.done {
            return;
        }
        self.fade_t = (self.fade_t + dt / FADE_SECONDS).min(1.0);
        if let Phase::FadingOut(t) = &mut self.phase {
            *t += dt / FADE_SECONDS;
            if *t >= 1.0 {
                self.part += 1;
                self.start_part(assets);
            }
            return;
        }
        self.clock += dt as f64;
        while self.clock >= FRAME_SECONDS {
            self.clock -= FRAME_SECONDS;
            if self.game_frame() {
                break;
            }
        }
        if let Phase::Next = self.phase {
            self.part += 1;
            self.start_part(assets);
        }
    }

    /// Advances one game frame; returns true when the part ended.
    fn game_frame(&mut self) -> bool {
        let p = &PARTS[self.part];
        let Some(d) = self.director.as_mut() else { return true };
        d.step(&mut self.rng);
        let ended = match p.exit {
            Exit::Seconds(s) => d.frame * TICKS_PER_FRAME >= s * TICKS_PER_SECOND,
            Exit::Channel(c) => d.channel_ended(c),
        };
        if ended {
            self.phase = if p.fade_out { Phase::FadingOut(0.0) } else { Phase::Next };
        }
        ended
    }

    /// Palette to draw with in original mode and the tint for HD art (which cannot be
    /// re-coloured, so fades become brightness changes).
    fn display(&self) -> (Palette, f32) {
        let mut pal = self.palette.clone();
        let mut bright = 1.0;
        if let Some(from) = &self.fade_from {
            if self.fade_t < 1.0 {
                pal = lerp(from, &self.palette, self.fade_t);
                if from.colors.iter().all(|c| *c == [0, 0, 0]) {
                    bright = self.fade_t;
                }
            }
        }
        if let Phase::FadingOut(t) = self.phase {
            let t = t.min(1.0);
            pal = lerp(&pal, &Palette { colors: [[0; 3]; 256] }, t);
            bright *= 1.0 - t;
        }
        (pal, bright)
    }

    pub fn draw(&self, assets: &mut Assets, scr: &Screen) {
        let (pal, bright) = self.display();
        assets.log_suspended = palette_hash(&pal) != palette_hash(&self.palette);
        let tint = if assets.use_hd { Color::new(bright, bright, bright, 1.0) } else { WHITE };
        let pics = self
            .background
            .map(|b| (b, Vec2::ZERO))
            .into_iter()
            .chain(self.extras.iter().copied())
            .chain(self.director.iter().flat_map(|d| d.pictures()));
        for (pic, at) in pics.collect::<Vec<_>>() {
            if let Some(s) = assets.sprite(pic, &pal) {
                scr.draw_tinted(&s, at, tint);
            }
        }
        assets.log_suspended = false;
    }

    pub fn part(&self) -> usize {
        self.part
    }
}
