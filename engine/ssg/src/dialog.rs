//! The game's message boxes (`3f56:0000` lays one out, `3f56:0389` draws it, `3f56:0655`
//! runs it): the Yes / No box of `3f56:0bb6` that the exit dialog uses, and the box
//! without buttons of `3f56:0b1c` that shows the new player hints, the rank reached after
//! a race and the Technology Center's notes, closed by Enter.
//!
//! A message resource is a group: sub 0 the title, sub 1 the text, sub 2 a word that is 0
//! when "No" is the highlighted button (`4106:0000`). The box is centred, white (colour
//! 0xf) with a double black frame and a two-pixel grey (7) shadow; the title is underlined,
//! the text wrapped to 280 pixels, the footer ("Esc to Go Back", DS:0x3e38) ruled off
//! above, and the buttons (DS:0x3dea, keys DS:0x3e16) right-aligned at the bottom.
//!
//! The same routine draws the menu bar's lists (`40a4:056c`: placed under the menu's
//! title, the compact frame, no title or buttons) and the help pages (`3f56:092d`: a fixed
//! size at 19,14, with "See Next Page" / "Go Back a Page" / "Done" buttons and a picture).

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::assets::Assets;
use crate::screen::Screen;
use crate::text::Text;

/// `4106:00b2`: "Save & Exit".
pub const EXIT: u16 = 0x1064;
const FONT: usize = 0;
const WRAP: i16 = 0x118;
const FOOTER: u16 = 0x3e38;
/// "New Player Hint" and "Press <Enter> to continue." (`1e3d:0025`).
const HINT_TITLE: u16 = 0x2462;
const CONTINUE: u16 = 0x2472;
const LABELS: u16 = 0x3dea;
const KEYS: u16 = 0x3e16;
/// Extended key codes (0x100 + scan code) in the key lists.
const PAGE_UP: u16 = 0x149;
const PAGE_DOWN: u16 = 0x151;
const WHITE_INDEX: u8 = 0xf;
const SHADOW: u8 = 7;
const BLACK: u8 = 0;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub title: Option<(i32, i32)>,
    pub text: (i32, i32),
    pub footer: Option<(i32, i32)>,
    /// Per button: x, y, w, h.
    pub buttons: Vec<(i32, i32, i32, i32)>,
    pub compact: bool,
}

/// Where a box's buttons go (`3f56:0000`'s alignment word).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Centre,
    Right,
}

/// What `3f56:0000` lays out. Widths are in pixels; `text_h` is the wrapped text's height.
#[derive(Clone, Debug)]
pub struct Spec<'a> {
    pub title_w: Option<i32>,
    pub text_w: i32,
    pub text_h: i32,
    pub footer_w: Option<i32>,
    pub labels_w: &'a [i32],
    pub align: Align,
    /// The box's top-left corner; centred on the screen when None.
    pub at: Option<(i32, i32)>,
    /// Flag 1: two pixels less above the text and below it, the frame moved up with it.
    pub compact: bool,
}

/// `3f56:0000` for a centred box with right-aligned buttons.
pub fn layout(fh: i32, title_w: Option<i32>, text_w: i32, text_h: i32, footer_w: Option<i32>, labels_w: &[i32]) -> Layout {
    layout_spec(fh, &Spec { title_w, text_w, text_h, footer_w, labels_w, align: Align::Right, at: None, compact: false })
}

/// `3f56:0000`.
pub fn layout_spec(fh: i32, spec: &Spec) -> Layout {
    let Spec { title_w, text_w, text_h, footer_w, labels_w, .. } = *spec;
    let edge = if spec.compact { 4 } else { 6 };
    let mut w = text_w;
    let mut h = text_h + 0x11 - (6 - edge);
    let title_y = edge;
    let mut text_y = edge;
    let mut footer_y = text_h + 0xb - (6 - edge);
    let mut buttons_y = footer_y;
    if let Some(tw) = title_w {
        w = w.max(tw);
        let gap = fh + 4;
        h += gap;
        text_y += gap;
        buttons_y += gap;
        footer_y += gap;
    }
    if let Some(fw) = footer_w {
        w = w.max(fw);
        h += fh + 3;
        footer_y += 2;
    }
    w += 0xc;
    let widest = labels_w.iter().copied().max().unwrap_or(0);
    let (bw, bh) = (widest + 0x14, fh + 2);
    if !labels_w.is_empty() {
        w = w.max(labels_w.len() as i32 * (widest + 0x1e) + 10);
        h += fh + 10;
        buttons_y += 4;
        footer_y += fh + 10;
    }
    let box_w = w + 10;
    let (x, y) = spec.at.unwrap_or(((320 - box_w) / 2, (200 - h) / 2));
    let inner = w + 8;
    let title = title_w.map(|tw| (x + (inner - tw) / 2, title_y + y));
    let text = (x + (inner - text_w) / 2, text_y + y);
    let footer = footer_w.map(|fw| (x + (inner - fw) / 2, footer_y + y));
    let row = labels_w.len() as i32 * (widest + 0x1e) + 10;
    let mut bx = match spec.align {
        Align::Centre => x + (inner - row) / 2 + 10,
        Align::Right => (x + box_w - 6) - labels_w.len() as i32 * (bw + 10),
    };
    let buttons = labels_w
        .iter()
        .map(|_| {
            let b = (bx, buttons_y + y, bw, bh);
            bx += bw + 10;
            b
        })
        .collect();
    Layout { x, y, w: box_w, h, title, text, footer, buttons, compact: spec.compact }
}

/// What the player chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    Cancel,
}

/// What the player did in a box with buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Button(usize),
    /// Esc (-1 from `3f56:0655`).
    Escape,
}

pub struct Dialog {
    title: Vec<u8>,
    /// Characters with their palette colour.
    lines: Vec<Vec<(u8, u8)>>,
    footer: Vec<u8>,
    labels: Vec<Vec<u8>>,
    /// Per button: a character, or 0x100 + a scan code.
    keys: Vec<u16>,
    selected: usize,
    layout: Layout,
    text: Text,
    fh: i32,
    /// A rectangle drawn with its colours exclusive-ored with 0xf (`1399:0146`).
    pub invert: Option<(i32, i32, i32, i32)>,
}

fn plain(line: &[(u8, u8)]) -> Vec<u8> {
    line.iter().map(|&(c, _)| c).collect()
}

/// `text` with each character's colour: black until a `0xff 3 n 0xff` code switches it
/// to n - 1. Other codes (font, underline, centring) are dropped.
fn inked(text: &[u8]) -> Vec<(u8, u8)> {
    let text = &text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())];
    let mut out = Vec::new();
    let mut ink = BLACK;
    for (i, part) in text.split(|&c| c == 0xff).enumerate() {
        if i % 2 == 0 {
            out.extend(part.iter().map(|&c| (c, ink)));
        } else if let [3, n, ..] = part {
            ink = n.wrapping_sub(1);
        }
    }
    out
}

/// One paragraph broken into lines at most `width` pixels wide, as `Font::wrap` does.
fn wrap(font: &tlc::Font, para: &[(u8, u8)], width: i16) -> Vec<Vec<(u8, u8)>> {
    let mut lines = Vec::new();
    let mut line: Vec<(u8, u8)> = Vec::new();
    for word in para.split(|&(c, _)| c == b' ').filter(|w| !w.is_empty()) {
        let ww = font.width(&plain(word));
        if !line.is_empty() && font.width(&plain(&line)) + tlc::font::SPACE_ADVANCE + ww > width {
            lines.push(std::mem::take(&mut line));
        }
        if let Some(&(_, ink)) = line.last() {
            line.push((b' ', ink));
        }
        line.extend_from_slice(word);
    }
    lines.push(line);
    lines
}

pub(crate) fn ds_str(assets: &Assets, off: u16) -> Vec<u8> {
    ds_text(assets, off, 40)
}

/// A string of up to `max` bytes at a data-segment offset.
pub(crate) fn ds_text(assets: &Assets, off: u16, max: usize) -> Vec<u8> {
    let b = (1..=max).rev().find_map(|n| assets.exe.ds_bytes(off, n));
    b.map(|b| b.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default()
}

impl Dialog {
    /// The Yes / No box of message resource `id`.
    pub fn yes_no(assets: &Assets, id: u16) -> Option<Self> {
        let subs = assets.res.get(ResourceId(id)).ok()?.group().ok()?;
        let s = |i: usize| -> Vec<u8> { subs.get(i).map(|r| r.data.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default() };
        let (title, body) = (s(0), s(1));
        let yes_first = subs.get(2).map(|r| r.data.first().copied().unwrap_or(0) != 0).unwrap_or(false);
        let text = Text::load(assets);
        let font = text.fonts.get(FONT)?.clone();
        let fh = font.line_height() as i32;
        let lines: Vec<Vec<(u8, u8)>> = font.wrap(&body, WRAP).into_iter().map(|l| l.into_iter().map(|c| (c, BLACK)).collect()).collect();
        let text_w = lines.iter().map(|l| font.width(&plain(l)) as i32).max().unwrap_or(0);
        let footer = ds_str(assets, FOOTER);
        let labels: Vec<Vec<u8>> = (0..2u16)
            .map(|i| ds_str(assets, assets.exe.ds_word(LABELS + 4 * i).unwrap_or(0)))
            .collect();
        let keys = (0..2u16).map(|i| assets.exe.ds_word(KEYS + 2 * i).unwrap_or(0)).collect();
        let layout = layout(
            fh,
            (!title.is_empty()).then(|| font.width(&title) as i32),
            text_w,
            lines.len() as i32 * fh,
            (!footer.is_empty()).then(|| font.width(&footer) as i32),
            &labels.iter().map(|l| font.width(l) as i32).collect::<Vec<_>>(),
        );
        Some(Dialog { title, lines, footer, labels, keys, selected: if yes_first { 0 } else { 1 }, layout, text, fh, invert: None })
    }

    /// A box without buttons: `title` (none when empty) over `body`, whose carriage
    /// returns break lines and whose `0xff 3 n 0xff` codes switch the colour to n - 1
    /// (`2b89:007a`), and "Press <Enter> to continue." under it.
    pub fn notice(assets: &Assets, title: &[u8], body: &[u8]) -> Option<Self> {
        let text = Text::load(assets);
        let font = text.fonts.get(FONT)?.clone();
        let fh = font.line_height() as i32;
        let lines: Vec<Vec<(u8, u8)>> =
            inked(body).split(|&(c, _)| c == b'\r' || c == b'\n').flat_map(|p| wrap(&font, p, WRAP)).collect();
        let text_w = lines.iter().map(|l| font.width(&plain(l)) as i32).max().unwrap_or(0);
        let footer = ds_str(assets, CONTINUE);
        let layout = layout(
            fh,
            (!title.is_empty()).then(|| font.width(title) as i32),
            text_w,
            lines.len() as i32 * fh,
            (!footer.is_empty()).then(|| font.width(&footer) as i32),
            &[],
        );
        Some(Dialog { title: title.to_vec(), lines, footer, labels: Vec::new(), keys: Vec::new(), selected: 0, layout, text, fh, invert: None })
    }

    /// A menu's list (`40a4:056c`): the items one per line at `x`, 9, `text_w` wide and
    /// 10 x items - 10 high (plus the 6 the layout adds), compact, with "Esc to Go Back".
    pub fn menu_list(assets: &Assets, items: &[Vec<u8>], x: i32, text_w: i32) -> Option<Self> {
        let text = Text::load(assets);
        let font = text.fonts.get(FONT)?.clone();
        let fh = font.line_height() as i32;
        let lines: Vec<Vec<(u8, u8)>> = items.iter().map(|i| i.iter().map(|&c| (c, BLACK)).collect()).collect();
        let footer = ds_str(assets, FOOTER);
        let layout = layout_spec(
            fh,
            &Spec {
                title_w: None,
                text_w,
                text_h: items.len() as i32 * 10 - 10 + 6,
                footer_w: (!footer.is_empty()).then(|| font.width(&footer) as i32),
                labels_w: &[],
                align: Align::Centre,
                at: Some((x, 9)),
                compact: true,
            },
        );
        Some(Dialog { title: Vec::new(), lines, footer, labels: Vec::new(), keys: Vec::new(), selected: 0, layout, text, fh, invert: None })
    }

    /// One help page (`3f56:092d`): `title` over `body` (carriage returns and colour codes
    /// as in a notice) wrapped to 0x104 pixels in a box 0x104 x 0x78 at 19,14, with the
    /// buttons whose labels start at DS:`labels` and keys at DS:`keys`.
    pub fn page(assets: &Assets, title: &[u8], body: &[u8], buttons: PageButtons) -> Option<Self> {
        const X: i32 = 0x13;
        const Y: i32 = 0xe;
        const TEXT_W: i16 = 0x104;
        const TEXT_H: i32 = 0x78;
        let text = Text::load(assets);
        let font = text.fonts.get(FONT)?.clone();
        let fh = font.line_height() as i32;
        let lines: Vec<Vec<(u8, u8)>> =
            inked(body).split(|&(c, _)| c == b'\r' || c == b'\n').flat_map(|p| wrap(&font, p, TEXT_W)).collect();
        let n = buttons.count as u16;
        let labels: Vec<Vec<u8>> =
            (0..n).map(|i| ds_str(assets, assets.exe.ds_word(buttons.labels + 4 * i).unwrap_or(0))).collect();
        let keys = (0..n).map(|i| assets.exe.ds_word(buttons.keys + 2 * i).unwrap_or(0)).collect();
        let layout = layout_spec(
            fh,
            &Spec {
                title_w: (!title.is_empty()).then(|| font.width(title) as i32),
                text_w: TEXT_W as i32,
                text_h: TEXT_H + 6,
                footer_w: None,
                labels_w: &labels.iter().map(|l| font.width(l) as i32).collect::<Vec<_>>(),
                align: buttons.align,
                at: Some((X, Y)),
                compact: false,
            },
        );
        Some(Dialog { title: title.to_vec(), lines, footer: Vec::new(), labels, keys, selected: buttons.selected, layout, text, fh, invert: None })
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// A new player hint: message resource `id` is a note for the designers and the text,
    /// each after a 0xff (`1e3d:0025`).
    pub fn hint(assets: &Assets, id: u16) -> Option<Self> {
        let r = assets.res.get(ResourceId(id)).ok()?;
        let body: Vec<u8> = r.data.split(|&c| c == 0xff).nth(2)?.iter().copied().take_while(|&c| c != 0).collect();
        Self::notice(assets, &ds_str(assets, HINT_TITLE), &body)
    }

    /// A box without buttons closes on Enter, Space, Esc or a click.
    pub fn closed(&self) -> bool {
        is_key_pressed(KeyCode::Enter)
            || is_key_pressed(KeyCode::KpEnter)
            || is_key_pressed(KeyCode::Space)
            || is_key_pressed(KeyCode::Escape)
            || is_mouse_button_pressed(MouseButton::Left)
    }

    /// `3f56:0655`'s keys and the mouse: Some once a button is chosen or Esc pressed.
    pub fn update(&mut self, scr: &Screen) -> Option<Answer> {
        self.choose(scr).map(|c| match c {
            Choice::Button(0) => Answer::Yes,
            Choice::Button(_) => Answer::No,
            Choice::Escape => Answer::Cancel,
        })
    }

    /// `3f56:0655`: the button chosen, or Esc.
    pub fn choose(&mut self, scr: &Screen) -> Option<Choice> {
        let answer = Choice::Button;
        if is_key_pressed(KeyCode::Escape) {
            return Some(Choice::Escape);
        }
        for (i, &k) in self.keys.iter().enumerate() {
            let code = match k {
                PAGE_UP => Some(KeyCode::PageUp),
                PAGE_DOWN => Some(KeyCode::PageDown),
                _ => None,
            };
            if code.is_some_and(is_key_pressed) {
                return Some(answer(i));
            }
        }
        if is_key_pressed(KeyCode::Left) {
            self.selected = self.selected.saturating_sub(1);
        }
        if is_key_pressed(KeyCode::Right) {
            self.selected = (self.selected + 1).min(self.labels.len() - 1);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            return Some(answer(self.selected));
        }
        while let Some(c) = get_char_pressed() {
            if let Some(i) = self.keys.iter().position(|&k| k == c.to_ascii_lowercase() as u16) {
                return Some(answer(i));
            }
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            if let Some(at) = scr.mouse() {
                return self.click(at).map(answer);
            }
        }
        None
    }

    /// The button under `at`, if any.
    pub fn click(&mut self, at: Vec2) -> Option<usize> {
        let i = self.layout.buttons.iter().position(|&(x, y, w, h)| Rect::new(x as f32, y as f32, w as f32, h as f32).contains(at))?;
        self.selected = i;
        Some(i)
    }

    pub fn draw(&mut self, scr: &Screen, pal: &Palette, hd: bool) {
        let color = |i: u8| {
            let c = pal.colors[i as usize];
            Color::from_rgba(c[0], c[1], c[2], 255)
        };
        let fill = |x: i32, y: i32, w: i32, h: i32, c: Color| {
            let p = scr.to_window(vec2(x as f32, y as f32));
            draw_rectangle(p.x, p.y, w as f32 * scr.scale, h as f32 * scr.scale, c);
        };
        let frame = |x: i32, y: i32, w: i32, h: i32, c: Color| {
            fill(x, y, w, 1, c);
            fill(x, y + h - 1, w, 1, c);
            fill(x, y, 1, h, c);
            fill(x + w - 1, y, 1, h, c);
        };
        let l = &self.layout;
        let (white, black, grey) = (color(WHITE_INDEX), color(BLACK), color(SHADOW));
        // 3f56:0389; flag 1 moves the frame up two pixels and makes it two taller
        let up = if l.compact { 2 } else { 0 };
        fill(l.x, l.y, l.w, l.h, white);
        frame(l.x + 3, l.y + 3 - up, l.w - 8, l.h - 8 + up, black);
        frame(l.x + 2, l.y + 2 - up, l.w - 6, l.h - 6 + up, black);
        fill(l.x + l.w - 4, l.y + 4 - up, 2, l.h - 6 + up, grey);
        fill(l.x + 4, l.y + l.h - 4, l.w - 6, 2, grey);
        let (rx, rw) = (l.x + 4, l.w - 10);
        if let Some((tx, ty)) = l.title {
            self.text.draw_line(scr, hd, FONT, tx as f32, ty as f32, &self.title, black, None);
            fill(rx, ty + self.fh + 1, rw, 1, black);
        }
        let (tx, ty) = l.text;
        if let Some((x, y, w, h)) = self.invert {
            fill(x, y, w, h, color(WHITE_INDEX ^ 0xf));
        }
        for (i, line) in self.lines.iter().enumerate() {
            let y = ty + i as i32 * self.fh;
            let flip = self.invert.is_some_and(|(_, iy, _, ih)| y >= iy && y < iy + ih);
            let mut x = tx as f32;
            for run in line.chunk_by(|a, b| a.1 == b.1) {
                let ink = if flip { run[0].1 ^ 0xf } else { run[0].1 };
                x += self.text.draw_line(scr, hd, FONT, x, y as f32, &plain(run), color(ink), None);
            }
        }
        if let Some((fx, fy)) = l.footer {
            fill(rx, fy - 2, rw, 1, black);
            self.text.draw_line(scr, hd, FONT, fx as f32, fy as f32, &self.footer, black, None);
        }
        // 4034:0000, and 4034:016b inverting the highlighted one
        for (i, &(x, y, w, h)) in l.buttons.iter().enumerate() {
            fill(x - 1, y, w + 2, h, white);
            fill(x, y - 1, w, 1, white);
            fill(x, y + h, w, 1, white);
            fill(x + 1, y, w - 2, 1, black);
            fill(x + 1, y + h - 1, w - 2, 1, black);
            fill(x, y + 1, 1, h - 2, black);
            fill(x + w - 1, y + 1, 1, h - 2, black);
            for (cx, cy) in [(x + 1, y + 1), (x + 1, y + h - 2), (x + w - 2, y + 1), (x + w - 2, y + h - 2)] {
                fill(cx, cy, 1, 1, black);
            }
            let ink = if i == self.selected {
                fill(x + 1, y + 2, w - 2, h - 4, black);
                fill(x + 2, y + 1, w - 4, 1, black);
                fill(x + 2, y + h - 2, w - 4, 1, black);
                white
            } else {
                black
            };
            let lw = self.text.width(FONT, &self.labels[i], None) as i32;
            let lx = x + (w - lw) / 2;
            let ly = y + (h - self.fh) / 2 + 1;
            self.text.draw_line(scr, hd, FONT, lx as f32, ly as f32, &self.labels[i], ink, None);
        }
    }
}

/// The buttons of a help page (`3f56:092d`).
#[derive(Clone, Copy, Debug)]
pub struct PageButtons {
    pub count: usize,
    pub labels: u16,
    pub keys: u16,
    pub selected: usize,
    pub align: Align,
}

impl PageButtons {
    /// Page `page` of `pages`: one page has "Done"; the first of several "See Next Page"
    /// (both on the right); a middle one "Go Back a Page" and "See Next Page", the last
    /// "Go Back a Page" and "Done" (centred, the second chosen).
    pub fn of(page: usize, pages: usize) -> Self {
        let (count, labels, keys, selected, align) = match (page, pages) {
            (_, 1) => (1, 0x3dfe, 0x3e20, 0, Align::Right),
            (0, _) => (1, 0x3e02, 0x3e22, 0, Align::Right),
            (p, n) if p + 1 < n => (2, 0x3e06, 0x3e24, 1, Align::Centre),
            _ => (2, 0x3e0e, 0x3e28, 1, Align::Centre),
        };
        PageButtons { count, labels, keys, selected, align }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_list_sits_under_its_title() {
        let l = layout_spec(10, &Spec { title_w: None, text_w: 0xa4, text_h: 6 * 10 - 4, footer_w: Some(60), labels_w: &[], align: Align::Centre, at: Some((0x6c, 9)), compact: true });
        assert_eq!((l.x, l.y), (0x6c, 9));
        // the first item at 0xd, where 40a4:00ee puts its hot spot
        assert_eq!(l.text.1, 0xd);
        assert_eq!(l.w, 0xa4 + 0xc + 10);
    }

    #[test]
    fn centred_buttons() {
        let l = layout_spec(10, &Spec { title_w: Some(40), text_w: 0x104, text_h: 0x7e, footer_w: None, labels_w: &[50, 60], align: Align::Centre, at: Some((0x13, 0xe)), compact: false });
        let row = 2 * (60 + 0x1e) + 10;
        assert_eq!(l.buttons[0].0, 0x13 + (l.w - 2 - row) / 2 + 10);
        assert_eq!(l.buttons[1].0, l.buttons[0].0 + l.buttons[0].2 + 10);
    }

    #[test]
    fn exit_box_is_centred_with_buttons_on_the_right() {
        let l = layout(8, Some(50), 200, 40, Some(70), &[18, 12]);
        assert_eq!(l.w, 222);
        assert_eq!((l.x, l.y), ((320 - 222) / 2, (200 - l.h) / 2));
        assert_eq!(l.h, 40 + 0x11 + 12 + 11 + 18);
        let (bx, _, bw, bh) = l.buttons[1];
        assert_eq!(bx + bw + 10, l.x + l.w - 6);
        assert_eq!((bw, bh), (38, 10));
        assert_eq!(l.buttons[0].0 + bw + 10, bx);
    }
}
#[cfg(test)]
mod notice_strings {
    #[test]
    fn hint_title_and_footer_come_from_the_exe() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let Ok(a) = crate::assets::Assets::open(&dir, None) else { return };
        assert_eq!(super::ds_str(&a, super::HINT_TITLE), b"New Player Hint");
        assert_eq!(super::ds_str(&a, super::CONTINUE), b"Press \x18 to continue.");
        // the hint sound's FM record
        let r = a.res.get(tlc::ResourceId(0x1057)).unwrap();
        assert!(tlc::bmf::Bmf::parse(&r.data).is_ok());
    }
}
