//! The opening sequence, ported from overlay `2c11` (`043f`, `05cf`, `0630`, `077f`, `07e5`,
//! `084c`, driven by the state table at DS:0x20a8).
//!
//! Each part draws a background into the saved screen, optionally adds pictures, boxes and
//! text to the visible screen only, then runs an animation script table until a timeout,
//! a key, or until one script channel ends. Some parts fade to black when they end.

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::anim::{Director, Rng, FRAME_SECONDS, TICKS_PER_FRAME, TICKS_PER_SECOND};
use crate::assets::{palette_hash, Assets, PicRef};
use crate::screen::Screen;
use crate::text::Text;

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
    /// Wait for Enter or a click, or this many seconds (`152c:0009(1, 0x111c)` = 30 s).
    Key(u32),
}

#[derive(Clone, Copy)]
enum Add {
    /// Clear everything drawn on the visible screen only (`1473:0365` restores the saved screen).
    Restore,
    /// The I/G placement list of a group (`2c11:03a7`).
    Placements(u16),
    /// Picture: (resource, sub-record or None, x, y).
    Picture(u16, Option<u16>, i16, i16),
    /// Filled rectangle in a palette colour (`1399:0100`).
    Fill { x: i16, y: i16, w: i16, h: i16, color: u8 },
    /// A text resource. `wrap` is the box width (`2b89:0000`); without it the line is drawn
    /// as is, centred on x when `center` is set (`2b89:0056` + `2b16:029c`).
    Text { res: u16, font: usize, color: u8, x: i16, y: i16, wrap: Option<i16>, center: bool, spacing: Option<i16> },
}

struct Part {
    background: Option<u16>,
    palette: &'static [u16],
    add: &'static [Add],
    /// Data-segment offset of the animation script table in `ssg.exe`.
    script: Option<u16>,
    entry: Entry,
    exit: Exit,
    fade_out: bool,
    /// Part of the same original routine as the next part: Enter skips both.
    chained: bool,
}

const BLIMP_BOX: Add = Add::Fill { x: 0x39, y: 0x26, w: 0xb1, h: 0x35, color: 0xa3 };

const fn page(res: u16) -> Add {
    Add::Text { res, font: 1, color: 0, x: 0x39, y: 0x26, wrap: Some(0xb1), center: false, spacing: None }
}

macro_rules! blimp_page {
    ($res:expr) => {
        Part { background: None, palette: &[], add: &[BLIMP_BOX, page($res)], script: None, entry: Entry::Cut, exit: Exit::Key(30), fade_out: false, chained: false }
    };
}

/// The intro state table at DS:0x20a8 (run by `12e0:000f`): title, dawn, six blimp pages,
/// blimp animation, city, sign-in prompt.
const PARTS: &[Part] = &[
    // 043f: title over the city at night
    Part { background: Some(0x1002), palette: &[0x1000], add: &[Add::Placements(0x1001)], script: Some(0x2090), entry: Entry::FromBlack, exit: Exit::Seconds(1), fade_out: false, chained: true },
    Part { background: None, palette: &[], add: &[Add::Picture(0x1028, Some(0), 59, 9)], script: Some(0x2090), entry: Entry::Cut, exit: Exit::Seconds(3), fade_out: false, chained: true },
    Part {
        background: None,
        palette: &[],
        add: &[Add::Picture(0x1028, Some(1), 52, 51), Add::Picture(0x1028, Some(2), 99, 138), Add::Picture(0x1028, Some(3), 0, 181)],
        script: Some(0x2090),
        entry: Entry::Cut,
        exit: Exit::Seconds(5),
        fade_out: false,
        chained: false,
    },
    // 05cf: dawn, cross-fade to the day palette
    Part { background: None, palette: &[0x1004], add: &[Add::Restore], script: Some(0x2096), entry: Entry::Cross, exit: Exit::Channel(0), fade_out: true, chained: false },
    // 0630, first call: the blimp, "Press Enter to go on", first page of the story
    Part {
        background: Some(0x1009),
        palette: &[0x100a],
        add: &[
            Add::Restore,
            Add::Text { res: 0x1024, font: 0, color: 15, x: 160, y: 0xbe, wrap: None, center: true, spacing: Some(1) },
            BLIMP_BOX,
            page(0x1019),
        ],
        script: None,
        entry: Entry::FromBlack,
        exit: Exit::Key(30),
        fade_out: false,
        chained: false,
    },
    // 0630, later calls: the next page in the box
    blimp_page!(0x101a),
    blimp_page!(0x101b),
    blimp_page!(0x101c),
    blimp_page!(0x101d),
    blimp_page!(0x101e),
    // 077f: text removed, Morty's chimps leave the blimp
    Part { background: None, palette: &[], add: &[Add::Restore], script: Some(0x209c), entry: Entry::Cut, exit: Exit::Channel(2), fade_out: true, chained: false },
    // 07e5: back over the city by day
    Part { background: Some(0x1002), palette: &[0x1004], add: &[Add::Restore], script: Some(0x20a2), entry: Entry::FromBlack, exit: Exit::Channel(0), fade_out: true, chained: false },
    // 084c: sign-in prompt over the title picture
    Part {
        background: Some(0x1029),
        palette: &[0x102a],
        add: &[Add::Restore, Add::Picture(0x1026, None, 0x5d, 0x21), Add::Text { res: 0x1025, font: 0, color: 15, x: 0x4a, y: 0x79, wrap: None, center: false, spacing: None }],
        script: None,
        entry: Entry::FromBlack,
        exit: Exit::Key(30),
        fade_out: true,
        chained: false,
    },
];

enum Layer {
    Picture(PicRef, Vec2),
    Fill(Rect, u8),
    Text { font: usize, color: u8, at: Vec2, lines: Vec<Vec<u8>>, line_height: f32, spacing: Option<i16> },
}

/// Palette fades take 8 VGA palette writes (`1473:015c`), one per 70 Hz retrace.
const FADE_SECONDS: f32 = 8.0 / 70.0;

enum Phase {
    Running,
    /// Part ended without a fade; start the next one.
    Next,
    FadingOut(f32),
}

/// The intro's sounds (x01 0x1022) and music (x01 0x1020), loaded by `2c11:0913`.
const SOUNDS: u16 = 0x1022;
const MUSIC: u16 = 0x1020;

pub struct Intro {
    music: crate::sound::Music,
    part: usize,
    director: Option<Director>,
    background: Option<PicRef>,
    layers: Vec<Layer>,
    text: Text,
    /// Game frames since the part started (for parts without a director).
    frames: u32,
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
        crate::sound::set_scene(Some(crate::sound::Group::load(assets, SOUNDS)));
        let music = crate::sound::Music::load(assets, MUSIC);
        music.play(true);
        let mut intro = Intro {
            music,
            part: 0,
            director: None,
            background: None,
            layers: Vec::new(),
            text: Text::load(assets),
            frames: 0,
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
        // 2c11:043f plays a sound with each of the two title pictures; 2c11:05cf stops the
        // intro's sounds when it ends
        match self.part {
            1 => crate::sound::scene_play(0xc, false, 4),
            2 => crate::sound::scene_play(0xd, false, 4),
            4 => crate::sound::scene_stop_all(),
            _ => {}
        }
        let previous = self.palette.clone();
        if let Some(bg) = p.background {
            self.background = Some(PicRef::top(bg));
        }
        for a in p.add {
            self.add_layer(*a, assets);
        }
        let director = p.script.map(|t| Director::new(assets.exe.script_table(t).unwrap_or_default(), assets));
        let mut pal = self.palette.clone();
        let fragments: Vec<u16> = p.palette.to_vec();
        for f in fragments {
            if let Ok(rec) = assets.res.get(ResourceId(f)) {
                if let Ok(frag) = tlc::PaletteFragment::parse(&rec.data) {
                    pal.apply(&frag);
                }
            }
        }
        for g in director.iter().flat_map(|d| d.groups()) {
            assets.apply_group_palette(&mut pal, g);
        }
        self.palette = pal;
        self.director = director;
        self.frames = 0;
        self.fade_t = 0.0;
        self.fade_from = match p.entry {
            Entry::Cut => None,
            Entry::FromBlack => Some(Palette { colors: [[0; 3]; 256] }),
            Entry::Cross => Some(previous),
        };
        self.phase = Phase::Running;
    }

    fn add_layer(&mut self, a: Add, assets: &Assets) {
        match a {
            Add::Restore => self.layers.clear(),
            Add::Placements(g) => self.layers.extend(assets.placements(g).into_iter().map(|(p, v)| Layer::Picture(p, v))),
            Add::Picture(id, sub, x, y) => {
                let pic = match sub {
                    Some(s) => PicRef::sub(id, s),
                    None => PicRef::top(id),
                };
                self.layers.push(Layer::Picture(pic, vec2(x as f32, y as f32)))
            }
            Add::Fill { x, y, w, h, color } => self.layers.push(Layer::Fill(Rect::new(x as f32, y as f32, w as f32, h as f32), color)),
            Add::Text { res, font, color, x, y, wrap, center, spacing } => {
                let Ok(rec) = assets.res.get(ResourceId(res)) else { return };
                let raw: Vec<u8> = rec.data.iter().copied().take_while(|&c| c != 0).collect();
                let Some(f) = self.text.fonts.get(font) else { return };
                let lines = match wrap {
                    Some(w) => f.wrap(&raw, w),
                    None => vec![raw],
                };
                let mut at = vec2(x as f32, y as f32);
                if center {
                    at.x -= (self.text.width(font, &lines[0], spacing) / 2.0).floor();
                }
                let line_height = f.line_height() as f32;
                self.layers.push(Layer::Text { font, color, at, lines, line_height, spacing });
            }
        }
    }

    /// Space or Esc: leave the intro (the original returns -1 to the state runner).
    pub fn skip(&mut self) {
        self.done = true;
    }

    /// Enter or a click: end the current routine early, as the original does on key 0x0d.
    pub fn advance(&mut self) {
        if !matches!(self.phase, Phase::Running) {
            return;
        }
        while PARTS.get(self.part).is_some_and(|p| p.chained) {
            self.part += 1;
        }
        let fade = PARTS.get(self.part).is_some_and(|p| p.fade_out);
        self.phase = if fade { Phase::FadingOut(0.0) } else { Phase::Next };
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
        if let Some(d) = self.director.as_mut() {
            d.step(&mut self.rng);
        }
        self.frames += 1;
        let elapsed = |s: u32| self.frames * TICKS_PER_FRAME >= s * TICKS_PER_SECOND;
        let ended = match p.exit {
            Exit::Seconds(s) | Exit::Key(s) => elapsed(s),
            Exit::Channel(c) => self.director.as_ref().is_none_or(|d| d.channel_ended(c)),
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

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        let (pal, bright) = self.display();
        assets.log_suspended = palette_hash(&pal) != palette_hash(&self.palette);
        let tint = if assets.use_hd { Color::new(bright, bright, bright, 1.0) } else { WHITE };
        let color = |i: u8| {
            let c = pal.colors[i as usize];
            Color::from_rgba(c[0], c[1], c[2], 255)
        };
        if let Some(bg) = self.background {
            if let Some(s) = assets.sprite(bg, &pal) {
                scr.draw_tinted(&s, Vec2::ZERO, tint);
            }
        }
        let hd = assets.use_hd;
        for layer in &self.layers {
            match layer {
                Layer::Picture(pic, at) => {
                    if let Some(s) = assets.sprite(*pic, &pal) {
                        scr.draw_tinted(&s, *at, tint);
                    }
                }
                Layer::Fill(r, c) => {
                    let p = scr.to_window(r.point());
                    draw_rectangle(p.x, p.y, r.w * scr.scale, r.h * scr.scale, color(*c));
                }
                Layer::Text { font, color: c, at, lines, line_height, spacing } => {
                    for (i, line) in lines.iter().enumerate() {
                        self.text.draw_line(scr, hd, *font, at.x, at.y + i as f32 * line_height, line, color(*c), *spacing);
                    }
                }
            }
        }
        for (pic, at) in self.director.iter().flat_map(|d| d.pictures()).collect::<Vec<_>>() {
            if let Some(s) = assets.sprite(pic, &pal) {
                scr.draw_tinted(&s, at, tint);
            }
        }
        assets.log_suspended = false;
    }

    /// Game frames spent waiting in a part that ends on a key press, if in one.
    pub fn key_wait_frames(&self) -> Option<u32> {
        matches!(PARTS.get(self.part)?.exit, Exit::Key(_)).then_some(self.frames)
    }

    pub fn part(&self) -> usize {
        self.part
    }
}

impl Drop for Intro {
    /// `2c11:0913` lets go of the intro's sounds and music.
    fn drop(&mut self) {
        self.music.stop();
        if crate::sound::scene_id() == Some(SOUNDS) {
            crate::sound::set_scene(None);
        }
    }
}
