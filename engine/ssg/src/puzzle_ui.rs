//! Drawing and text shared by the puzzle screens: the background, pictures by group
//! frame, the instruction line under the board, the HINT button flash and the white
//! message box (hints and the solved message).

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::assets::{Assets, PicRef};
use crate::screen::Screen;
use crate::sound::{Cues, PuzzleSounds};
use crate::text::Text;

/// "Congratulations! You solved the puzzle. Press Enter to go through the door."
pub const SOLVED_TEXT: u16 = 0x2000;
/// The HINT button drawn pressed.
pub const HINT_PRESSED: u16 = 0x1095;

/// Text of a T record, up to its terminating zero.
pub fn record_text(assets: &Assets, id: u16) -> Vec<u8> {
    assets.res.get(ResourceId(id)).map(|r| r.data.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default()
}

/// Zero-terminated string in the executable's data segment.
pub fn ds_string(assets: &Assets, off: u16) -> Vec<u8> {
    assets.exe.ds_bytes(off, 256).map(|b| b.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default()
}

pub struct PuzzleUi {
    pub palette: Palette,
    pub text: Text,
    status: Vec<Vec<u8>>,
    pub overlay: Option<Vec<Vec<u8>>>,
    hint_flash: f64,
    hint_at: Vec2,
    pub sound: Option<PuzzleSounds>,
}

impl PuzzleUi {
    pub fn new(assets: &Assets, palette: Palette, instructions: &[u8], hint_at: Vec2) -> Self {
        let mut ui =
            PuzzleUi { palette, text: Text::load(assets), status: Vec::new(), overlay: None, hint_flash: 0.0, hint_at, sound: None };
        ui.status = ui.wrap(instructions, 300);
        ui
    }

    /// Loads the puzzle's sound group.
    pub fn with_sounds(mut self, assets: &Assets, group: u16, cues: Cues) -> Self {
        self.sound = Some(PuzzleSounds::new(assets, group, cues));
        self
    }

    /// Plays one of the puzzle's sounds.
    pub fn play(&mut self, index: usize, priority: u8) {
        if let Some(s) = &mut self.sound {
            s.play(index, priority);
        }
    }

    /// Plays one of the puzzle's sounds over and over.
    pub fn play_looped(&mut self, index: usize, priority: u8) {
        if let Some(s) = &mut self.sound {
            s.sounds.play_looped(index, priority);
        }
    }

    pub fn stop(&mut self, index: usize) {
        if let Some(s) = &mut self.sound {
            s.sounds.stop(index);
        }
    }

    /// `3924:0124`: section 0's transpose for later plays of a sound.
    pub fn transpose(&mut self, index: usize, transpose: u8) {
        if let Some(s) = &mut self.sound {
            s.sounds.set_transpose(index, transpose);
        }
    }

    /// The sound for leaving the puzzle.
    pub fn leave(&mut self) {
        if let Some(s) = &mut self.sound {
            s.leave();
        }
    }

    pub fn wrap(&self, text: &[u8], width: i16) -> Vec<Vec<u8>> {
        match self.text.fonts.first() {
            Some(f) => f.wrap(text, width),
            None => vec![text.to_vec()],
        }
    }

    /// Shows a message in the box over the board.
    pub fn show(&mut self, text: &[u8]) {
        self.overlay = Some(self.wrap(text, 206));
    }

    pub fn show_solved(&mut self, assets: &Assets) {
        let t = record_text(assets, SOLVED_TEXT);
        self.show(&t);
        if let Some(s) = &mut self.sound {
            s.solved();
        }
    }

    /// Shows a hint and flashes the HINT button.
    pub fn hint(&mut self, text: &[u8]) {
        self.hint_flash = 0.25;
        self.show(text);
        if let Some(s) = &mut self.sound {
            s.hint();
        }
    }

    pub fn tick(&mut self, dt: f64) {
        self.hint_flash = (self.hint_flash - dt).max(0.0);
        if let Some(s) = &mut self.sound {
            s.tick(dt);
        }
    }

    pub fn color(&self, i: u8) -> Color {
        let c = self.palette.colors[i as usize];
        Color::from_rgba(c[0], c[1], c[2], 255)
    }

    pub fn frame(assets: &mut Assets, group: u16, frame: i16) -> Option<PicRef> {
        let frames = assets.frame_indices(ResourceId(group));
        frames.get(frame.max(0) as usize).map(|&s| PicRef::sub(group, s as u16))
    }

    /// Size of a group frame in logical pixels.
    pub fn frame_size(&self, assets: &mut Assets, group: u16, frame: i16) -> Option<Vec2> {
        let pic = Self::frame(assets, group, frame)?;
        assets.sprite(pic, &self.palette).map(|s| s.logical)
    }

    pub fn draw_frame(&self, assets: &mut Assets, scr: &Screen, group: u16, frame: i16, at: Vec2) {
        if let Some(pic) = Self::frame(assets, group, frame) {
            if let Some(s) = assets.sprite(pic, &self.palette) {
                scr.draw(&s, at);
            }
        }
    }

    pub fn draw_frame_clipped(&self, assets: &mut Assets, scr: &Screen, group: u16, frame: i16, at: Vec2, clip: Rect) {
        if let Some(pic) = Self::frame(assets, group, frame) {
            if let Some(s) = assets.sprite(pic, &self.palette) {
                scr.draw_clipped(&s, at, clip);
            }
        }
    }

    pub fn draw_pic(&self, assets: &mut Assets, scr: &Screen, id: u16, at: Vec2) {
        if let Some(s) = assets.sprite(PicRef::top(id), &self.palette) {
            scr.draw(&s, at);
        }
    }

    pub fn fill(&self, scr: &Screen, r: Rect, c: Color) {
        let p = scr.to_window(vec2(r.x, r.y));
        draw_rectangle(p.x, p.y, r.w * scr.scale, r.h * scr.scale, c);
    }

    /// The HINT flash, the instruction line and the message box. `board` is the area the
    /// message box covers; it grows down over the instructions for a long text.
    pub fn draw_texts(&mut self, assets: &mut Assets, scr: &Screen, board: Rect) {
        if self.hint_flash > 0.0 {
            self.draw_pic(assets, scr, HINT_PRESSED, self.hint_at);
        }
        let hd = assets.use_hd;
        let lh = self.text.fonts.first().map(|f| f.line_height() as f32).unwrap_or(9.0);
        let white = self.color(15);
        let black = self.color(0);
        for (i, line) in self.status.iter().enumerate() {
            self.text.draw_line(scr, hd, 0, 10.0, 172.0 + i as f32 * lh, line, white, None);
        }
        if let Some(lines) = self.overlay.clone() {
            let (x, top) = (board.x + 4.0, board.y - 6.0);
            let h = (lines.len() as f32 * lh + 8.0).min(198.0 - top);
            self.fill(scr, Rect::new(x, top, board.w - 8.0, h), white);
            for (i, line) in lines.iter().enumerate() {
                let y = top + 4.0 + i as f32 * lh;
                if y + lh > top + h {
                    break;
                }
                self.text.draw_line(scr, hd, 0, x + 6.0, y, line, black, None);
            }
        }
    }
}
