//! The status bar under the warehouse rooms (segment 1a04): the parts the player carries
//! with two scroll arrows and the recycling can, and the parts needed, bananas and score.
//!
//! Pictures: x01 0x1058 holds the three labels (`PARTS NEEDED`, `BANANAS`, `SCORE`), the
//! can and the arrow (the right arrow is the left one mirrored); x01 0x105a the digits
//! 0-9, drawn in the label's colours (`1a04:000e` swaps colours 0x18-0x1a of the green
//! digits for the row's, table DS:0x131a). The bar fills colour 0x16 with a two-pixel top
//! line in 0x17 (`1a04:00eb`). Sounds come from x01 0x105b (`1cdd:0004`), played at
//! priority 5 (+0x3f).

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::assets::{Assets, PicRef};
use crate::screen::Screen;
use crate::sound::Group;
use crate::text::Text;

pub const PICTURES: u16 = 0x1058;
const DIGITS: u16 = 0x105a;
const SOUNDS: u16 = 0x105b;

/// `1cdd:03c9` priority 5.
const SOUND_PRIORITY: u8 = 5 + 0x3f;
/// The score digits changed (`1a04:0b69`, flag 4).
const SOUND_SCORE: usize = 1;
/// A part went into the recycling can (`1a04:0a82`).
const SOUND_RECYCLE: usize = 3;
/// A part was taken from the list (`1a04:090e`).
const SOUND_TAKE: usize = 4;
/// The banana count changed (flag 8).
const SOUND_BANANAS: usize = 5;
/// The list scrolled (`1a04:084c`, `08ad`).
const SOUND_SCROLL: usize = 6;

pub const TOP: f32 = 165.0;
/// How long a picked-up part's name stays: 5 seconds of game frames (4 ticks of 1/146 s).
const NAME_FRAMES: u32 = 5 * crate::anim::TICKS_PER_SECOND / crate::anim::TICKS_PER_FRAME;
/// Frames between blinks less one (DS:0x41f6).
const BLINK_FRAMES: u32 = 3;
const FILL: u8 = 0x16;
const LINE: u8 = 0x17;

/// Colours of the digits per row (DS:0x131a): green, red, blue.
const SCHEMES: [[u8; 3]; 3] = [[0x18, 0x19, 0x1a], [0x10, 0x11, 0x12], [0x13, 0x14, 0x15]];

/// (label picture, y, digits x, digit count, colours) for parts needed, bananas, score
/// (`1a04:018e`, `02e9`).
const ROWS: [(usize, f32, f32, u32, usize); 3] = [(0, 166.0, 297.0, 2, 1), (1, 177.0, 286.0, 3, 0), (2, 188.0, 253.0, 6, 2)];
const LABEL_X: f32 = 218.0;

/// Hit boxes from the region table at DS:0x1330.
const LEFT_ARROW: Rect = Rect { x: 2.0, y: 173.0, w: 12.0, h: 23.0 };
const RIGHT_ARROW: Rect = Rect { x: 178.0, y: 173.0, w: 12.0, h: 23.0 };
const CAN: Rect = Rect { x: 191.0, y: 172.0, w: 22.0, h: 24.0 };

/// The list (`1a04:0348`): icons from x = 20 at y = 168, 4 apart, while they fit in 0x99.
const LIST_X: i32 = 0x14;
const LIST_Y: f32 = 168.0;
const LIST_W: i32 = 0x99;

/// What the bar shows: a part's icon (index into the area's icon group) and its name.
#[derive(Clone, Debug)]
pub struct Item {
    pub icon: u16,
    /// Width of the icon.
    pub width: i32,
    pub name: Vec<u8>,
}

/// What the player did with the bar this frame.
pub enum Action {
    /// Dropped part `part` (index in the list) into the can.
    Recycle(usize),
}

pub struct StatusBar {
    sounds: Group,
    text: Text,
    /// The area's part icons (word 5 of its part record).
    pub icon_group: u16,
    /// Per list entry: shown.
    visible: Vec<bool>,
    /// Values on screen: parts needed, bananas, score.
    shown: Option<[u32; 3]>,
    /// The name of the last part taken or picked from the list, over the labels and
    /// numbers. The original keeps it until the bar is drawn again (`1a04:0a11`), which
    /// happens on the first frame a direction key is held, and draws a row whose digits
    /// changed over it. Here the name of a part picked up stays for `NAME_FRAMES` or until
    /// the next one, whatever the player does, and no digits are drawn over it.
    name: Option<Vec<u8>>,
    /// Game frames left for a picked-up part's name; 0 for a name that stays until the bar
    /// is drawn again.
    name_frames: u32,
    /// The list entry being dragged.
    pub dragging: Option<usize>,
    /// Entries blinking (`1a04:0690`), the toggles done (odd: hidden) and the frames to
    /// the next one.
    blink: Vec<usize>,
    blink_toggles: u32,
    blink_wait: u32,
}

impl StatusBar {
    pub fn new(assets: &Assets, icon_group: u16) -> Self {
        StatusBar {
            sounds: Group::load(assets, SOUNDS),
            text: Text::load(assets),
            icon_group,
            visible: Vec::new(),
            shown: None,
            name: None,
            name_frames: 0,
            dragging: None,
            blink: Vec::new(),
            blink_toggles: 0,
            blink_wait: 0,
        }
    }

    fn play(&self, index: usize) {
        self.sounds.play(index, SOUND_PRIORITY, false);
    }

    /// The bar is drawn again (`1a04:0b69` flag 0x8000): the name goes, unless it is a
    /// picked-up part's name still in its time.
    pub fn redraw(&mut self) {
        if self.name_frames == 0 {
            self.name = None;
        }
    }

    /// The bar is set up anew: any name goes.
    fn clear(&mut self) {
        self.name = None;
        self.name_frames = 0;
    }

    /// A part's name over the labels (`1a04:0754`), until the bar is drawn again.
    pub fn show_name(&mut self, name: Vec<u8>) {
        self.name = Some(name);
        self.name_frames = 0;
    }

    /// `1a04:0690`: entries `which` blink three times, the list first scrolled to show the
    /// first of them if it is not shown. The bar's frame code (`1a04:0b69` flag 0x40)
    /// hides and shows them in turn every fourth frame, six times.
    pub fn flash(&mut self, items: &[Item], which: Vec<usize>) {
        let Some(&first) = which.first() else { return };
        if !self.visible.get(first).copied().unwrap_or(false) {
            self.visible = layout(&Self::widths(items), first, Dir::Both);
        }
        self.blink = which;
        self.blink_toggles = 0;
        self.blink_wait = BLINK_FRAMES;
    }

    /// One game frame: a picked-up part's name runs out, blinking entries blink.
    pub fn tick(&mut self) {
        if !self.blink.is_empty() {
            if self.blink_wait == 0 {
                self.blink_wait = BLINK_FRAMES;
                self.blink_toggles += 1;
                if self.blink_toggles == 6 {
                    self.blink.clear();
                }
            } else {
                self.blink_wait -= 1;
            }
        }
        if self.name_frames > 0 {
            self.name_frames -= 1;
            if self.name_frames == 0 {
                self.name = None;
            }
        }
    }

    /// The numbers changed without their sounds (`12e0:0ace` without flag 4).
    pub fn sync(&mut self, now: [u32; 3]) {
        self.shown = Some(now);
    }

    /// The numbers, once per game frame: a changed score or banana count makes its sound.
    pub fn values(&mut self, now: [u32; 3]) {
        if let Some(old) = self.shown {
            if now[2] != old[2] {
                self.play(SOUND_SCORE);
            }
            if now[1] != old[1] {
                self.play(SOUND_BANANAS);
            }
        }
        self.shown = Some(now);
    }

    fn widths(items: &[Item]) -> Vec<i32> {
        items.iter().map(|it| it.width).collect()
    }

    /// The icon picture of a part.
    pub fn icon_pic(assets: &mut Assets, group: u16, icon: u16) -> Option<PicRef> {
        let frames = assets.frame_indices(ResourceId(group));
        frames.get(icon as usize).map(|&sub| PicRef::sub(group, sub as u16))
    }

    fn icon(&self, assets: &mut Assets, icon: u16, pal: &Palette) -> Option<crate::assets::Sprite> {
        let pic = Self::icon_pic(assets, self.icon_group, icon)?;
        assets.sprite(pic, pal)
    }

    /// A part joins the end of the list: it is shown with its name (`1a04:076b`).
    pub fn added(&mut self, items: &[Item]) {
        let Some(last) = items.len().checked_sub(1) else { return };
        let w = Self::widths(items);
        self.visible = layout(&w, last, Dir::Both);
        self.name = Some(items[last].name.clone());
        self.name_frames = NAME_FRAMES;
    }

    /// A part left the list (a chimp took it, or it was recycled; `1a04:0823`, `0a82`).
    pub fn removed(&mut self, items: &[Item], at: usize) {
        self.dragging = None;
        self.blink.clear();
        self.redraw();
        if items.is_empty() {
            self.visible.clear();
            return;
        }
        let w = Self::widths(items);
        self.visible = layout(&w, at.min(items.len() - 1), Dir::Both);
    }

    /// The list on a new level or after a load.
    pub fn reset(&mut self, items: &[Item]) {
        self.dragging = None;
        self.blink.clear();
        self.clear();
        self.visible = if items.is_empty() { Vec::new() } else { layout(&Self::widths(items), 0, Dir::Next) };
    }

    fn positions(&self, items: &[Item]) -> Vec<Option<i32>> {
        let w = Self::widths(items);
        let mut x = LIST_X;
        (0..items.len())
            .map(|i| {
                self.visible.get(i).copied().unwrap_or(false).then(|| {
                    let at = x;
                    x += w[i] + 4;
                    at
                })
            })
            .collect()
    }

    /// A click (`pressed`) or a release in logical coordinates.
    pub fn mouse(&mut self, items: &[Item], at: Vec2, pressed: bool, released: bool) -> Option<Action> {
        if released {
            let d = self.dragging.take()?;
            if CAN.contains(at) && d < items.len() {
                self.play(SOUND_RECYCLE);
                return Some(Action::Recycle(d));
            }
            // 1a04:0a58: back into the list
            self.redraw();
            return None;
        }
        if !pressed {
            return None;
        }
        let first = self.visible.iter().position(|&v| v);
        let last = self.visible.iter().rposition(|&v| v);
        let w = Self::widths(items);
        if LEFT_ARROW.contains(at) {
            // 1a04:084c: from the entry before the first one shown, rightwards
            if let Some(f) = first.filter(|&f| f > 0) {
                self.play(SOUND_SCROLL);
                self.visible = layout(&w, f - 1, Dir::Next);
                self.redraw();
            }
        } else if RIGHT_ARROW.contains(at) {
            // 1a04:08ad: from the entry after the last one shown, leftwards
            if let Some(l) = last.filter(|&l| l + 1 < items.len()) {
                self.play(SOUND_SCROLL);
                self.visible = layout(&w, l + 1, Dir::Prev);
                self.redraw();
            }
        } else {
            // 1a04:090e: picks a part up, showing its name
            for (i, x) in self.positions(items).into_iter().enumerate() {
                let Some(x) = x else { continue };
                let r = Rect::new(x as f32, LIST_Y, w[i] as f32, 12.0);
                if r.contains(at) {
                    self.play(SOUND_TAKE);
                    self.dragging = Some(i);
                    self.show_name(items[i].name.clone());
                    break;
                }
            }
        }
        None
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen, pal: &Palette, items: &[Item], mouse: Option<Vec2>) {
        let color = |i: u8| {
            let c = pal.colors[i as usize];
            Color::from_rgba(c[0], c[1], c[2], 255)
        };
        let fill = |r: Rect, c: Color| {
            let p = scr.to_window(vec2(r.x, r.y));
            draw_rectangle(p.x, p.y, r.w * scr.scale, r.h * scr.scale, c);
        };
        fill(Rect::new(0.0, TOP, 320.0, 35.0), color(FILL));
        fill(Rect::new(0.0, TOP, 320.0, 2.0), color(LINE));
        let pics = assets.frame_indices(ResourceId(PICTURES));
        let pic = |assets: &mut Assets, i: usize| pics.get(i).and_then(|&s| assets.sprite(PicRef::sub(PICTURES, s as u16), pal));
        let values = self.shown.unwrap_or_default();
        if self.name.is_none() {
            for (row, &(label, y, x, n, scheme)) in ROWS.iter().enumerate() {
                if let Some(s) = pic(assets, label) {
                    scr.draw(&s, vec2(LABEL_X, y));
                }
                self.draw_digits(assets, scr, pal, values[row], vec2(x, y), n, scheme);
            }
        }
        if let Some(name) = &self.name {
            let font = 1.min(self.text.fonts.len().saturating_sub(1));
            let lines = self.text.fonts.get(font).map(|f| f.wrap(name, 0x66)).unwrap_or_default();
            let lh = self.text.fonts.get(font).map(|f| f.line_height() as f32).unwrap_or(9.0);
            for (i, line) in lines.iter().enumerate() {
                self.text.draw_line(scr, assets.use_hd, font, LABEL_X, 168.0 + i as f32 * lh, line, color(0), None);
            }
        }
        for (i, x) in self.positions(items).into_iter().enumerate() {
            let Some(x) = x else { continue };
            if self.dragging == Some(i) || (self.blink_toggles % 2 == 1 && self.blink.contains(&i)) {
                continue;
            }
            if let Some(s) = self.icon(assets, items[i].icon, pal) {
                scr.draw(&s, vec2(x as f32, LIST_Y));
            }
        }
        if let Some(s) = pic(assets, 3) {
            scr.draw(&s, vec2(CAN.x, CAN.y));
        }
        if let Some(s) = pic(assets, 4) {
            scr.draw(&s, vec2(LEFT_ARROW.x, LEFT_ARROW.y));
            scr.draw_ex(&s, vec2(RIGHT_ARROW.x, RIGHT_ARROW.y), WHITE, true);
        }
        // the dragged part follows the mouse inside the bar (`1a04:090e`, `17ab:017f`)
        if let (Some(d), Some(m)) = (self.dragging, mouse) {
            if let Some(s) = items.get(d).and_then(|it| self.icon(assets, it.icon, pal)) {
                let x = (m.x - s.logical.x / 2.0).clamp(0.0, 319.0);
                let y = (m.y - s.logical.y / 2.0).clamp(TOP, 199.0);
                scr.draw(&s, vec2(x, y));
            }
        }
    }

    /// `1a04:0058`: `n` digits, most significant first, 11 pixels apart.
    #[allow(clippy::too_many_arguments)]
    fn draw_digits(&self, assets: &mut Assets, scr: &Screen, pal: &Palette, value: u32, at: Vec2, n: u32, scheme: usize) {
        let mut p = pal.clone();
        for (i, &c) in SCHEMES[scheme].iter().enumerate() {
            p.colors[SCHEMES[0][i] as usize] = pal.colors[c as usize];
        }
        let frames = assets.frame_indices(ResourceId(DIGITS));
        let mut div = 10u32.pow(n - 1);
        for i in 0..n {
            let d = (value / div % 10) as usize;
            div = (div / 10).max(1);
            if let Some(s) = frames.get(d).and_then(|&s| assets.sprite(PicRef::sub(DIGITS, s as u16), &p)) {
                scr.draw(&s, vec2(at.x + 11.0 * i as f32, at.y));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Both,
    /// Only entries after the start (`1a04:0348` mode 2).
    Next,
    /// Only entries before it (mode 1).
    Prev,
}

/// `1a04:0348`: the start entry is shown; entries before and after it are taken in turn
/// while they fit, each needing its width plus 4.
fn layout(widths: &[i32], start: usize, dir: Dir) -> Vec<bool> {
    let mut visible = vec![false; widths.len()];
    let Some(&w0) = widths.get(start) else { return visible };
    visible[start] = true;
    let mut used = w0;
    let mut prev = if dir == Dir::Next { None } else { start.checked_sub(1) };
    let mut next = if dir == Dir::Prev { None } else { Some(start + 1).filter(|&n| n < widths.len()) };
    while prev.is_some() || next.is_some() {
        for i in [prev, next].into_iter().flatten() {
            if widths[i] + used < LIST_W {
                visible[i] = true;
                used += widths[i] + 4;
            }
        }
        prev = prev.and_then(|p| p.checked_sub(1));
        next = next.map(|n| n + 1).filter(|&n| n < widths.len());
    }
    visible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_icons_fit() {
        let w = [40; 5];
        assert_eq!(layout(&w, 0, Dir::Next), [true, true, true, false, false]);
        assert_eq!(layout(&w, 4, Dir::Both), [false, false, true, true, true]);
        assert_eq!(layout(&w, 4, Dir::Prev), [false, false, true, true, true]);
        assert_eq!(layout(&w, 2, Dir::Both), [false, true, true, true, false]);
    }
}
