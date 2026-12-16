//! The sign-in screen (game state 2, overlay `2caa`): pick a player from the roster or
//! type a new name, then Start Game.
//!
//! Layout and rules from `2caa:053a` (drawing), `2caa:082e` (input) and the hotspot
//! tables at DS:0x20f0, 0x2110, 0x2130 (buttons), 0x2150 (list) and 0x2166 (scroll bar).

use macroquad::prelude::*;
use tlc::{Palette, PaletteFragment, ResourceId};

use crate::assets::{Assets, PicRef};
use crate::players::{save_dir, Player, Roster, MAX_NAME, MAX_PLAYERS};
use crate::save::fresh_record;
use crate::screen::Screen;
use crate::text::Text;

const LIST_X: f32 = 62.0;
const LIST_Y: f32 = 46.0;
const LIST_W: f32 = 180.0;
const ROW_H: f32 = 11.0;
const ROWS: usize = 8;
/// Names may not be wider than the column before the level figures.
const NAME_MAX_W: f32 = 98.0;

#[derive(Clone, Copy, PartialEq)]
enum ButtonId {
    Cancel,
    NewPlayer,
    Start,
}

struct Button {
    id: ButtonId,
    rect: Rect,
    group: u16,
}

const BUTTONS: [(ButtonId, f32, f32, f32, f32, u16); 3] = [
    (ButtonId::Cancel, 250.0, 172.0, 49.0, 20.0, 0x102d),
    (ButtonId::NewPlayer, 197.0, 170.0, 42.0, 24.0, 0x102c),
    (ButtonId::Start, 146.0, 170.0, 42.0, 24.0, 0x102b),
];

pub enum Outcome {
    Start(Player),
    Quit,
}

/// The key click (x01 0x102f).
const CLICK_SOUNDS: u16 = 0x102f;

pub struct SignIn {
    roster: Roster,
    selected: Option<usize>,
    /// Row being typed (a new player not yet saved).
    typing: Option<usize>,
    top: usize,
    buttons: Vec<Button>,
    pressed: Option<ButtonId>,
    palette: Palette,
    text: Text,
    pub outcome: Option<Outcome>,
}

impl SignIn {
    pub fn new(assets: &mut Assets) -> Self {
        let mut palette = assets.base_palette.clone();
        if let Ok(frag) = assets.res.get(ResourceId(0x102a)).and_then(|r| PaletteFragment::parse(&r.data)) {
            palette.apply(&frag);
        }
        for g in [0x102b, 0x102c, 0x102d, 0x102e] {
            assets.apply_group_palette(&mut palette, ResourceId(g));
        }
        let buttons = BUTTONS.iter().map(|&(id, x, y, w, h, group)| Button { id, rect: Rect::new(x, y, w, h), group }).collect();
        let roster = Roster::load(&save_dir());
        let mut s = SignIn {
            selected: (!roster.players.is_empty()).then_some(0),
            roster,
            typing: None,
            top: 0,
            buttons,
            pressed: None,
            palette,
            text: Text::load(assets),
            outcome: None,
        };
        if s.roster.players.is_empty() {
            s.new_player();
        }
        // 2caa:1382: the key click group and the title music with its first mute list
        crate::sound::set_scene(Some(crate::sound::Group::load(assets, CLICK_SOUNDS)));
        crate::sound::menu_music(assets);
        s
    }

    fn enabled(&self, id: ButtonId) -> bool {
        match id {
            ButtonId::Start => self.selected.is_some_and(|i| !self.roster.players[i].name.is_empty()),
            ButtonId::NewPlayer => self.typing.is_none() && self.roster.players.len() < MAX_PLAYERS,
            ButtonId::Cancel => self.typing.is_some(),
        }
    }

    fn new_player(&mut self) {
        if self.typing.is_some() || self.roster.players.len() >= MAX_PLAYERS {
            return;
        }
        let record = self.roster.next_record();
        self.roster.players.insert(0, Player { name: String::new(), level: -1, state: -1, record });
        self.typing = Some(0);
        self.selected = Some(0);
        self.top = 0;
    }

    fn cancel_typing(&mut self) {
        if let Some(i) = self.typing.take() {
            self.roster.players.remove(i);
            self.selected = (!self.roster.players.is_empty()).then_some(i.min(self.roster.players.len().saturating_sub(1)));
            self.scroll_to_selection();
            // with nobody left to pick, the original starts a new name straight away
            if self.roster.players.is_empty() {
                self.new_player();
            }
        }
    }

    fn scroll_to_selection(&mut self) {
        if let Some(s) = self.selected {
            if s < self.top {
                self.top = s;
            } else if s >= self.top + ROWS {
                self.top = s + 1 - ROWS;
            }
        }
        self.top = self.top.min(self.roster.players.len().saturating_sub(ROWS));
    }

    /// Re-sorts the typed row as the name changes, as `2caa:01c5` does.
    fn resort_typing(&mut self) {
        let Some(i) = self.typing else { return };
        let p = self.roster.players.remove(i);
        let at = self.roster.sorted_position(&p.name, None);
        self.roster.players.insert(at, p);
        self.typing = Some(at);
        self.selected = Some(at);
        self.scroll_to_selection();
    }

    fn type_char(&mut self, c: char) {
        let Some(i) = self.typing else { return };
        let name = &self.roster.players[i].name;
        // the first character must be a letter; it is upper-cased
        let c = if name.is_empty() { c.to_ascii_uppercase() } else { c };
        if (name.is_empty() && !c.is_ascii_uppercase()) || !(' '..='~').contains(&c) || name.len() >= MAX_NAME {
            return;
        }
        let candidate = format!("{name}{c}");
        if self.text.width(1, candidate.as_bytes(), None) > NAME_MAX_W {
            return;
        }
        self.roster.players[i].name = candidate;
        self.resort_typing();
        // 2caa:082e: a click for every character taken
        crate::sound::scene_play(0, false, 1);
    }

    /// Types a string as if from the keyboard (used by the screenshot test hook).
    pub fn type_text(&mut self, s: &str) {
        for c in s.chars() {
            self.type_char(c);
        }
    }

    fn backspace(&mut self) {
        if let Some(i) = self.typing {
            self.roster.players[i].name.pop();
            self.resort_typing();
        }
    }

    fn start(&mut self) {
        let Some(i) = self.selected else { return };
        if !self.enabled(ButtonId::Start) {
            return;
        }
        let name = self.roster.players[i].name.trim_end().to_string();
        // a name that already exists selects that player instead (2caa:082e, message 0x1068)
        if self.typing.is_some() {
            let existing = self.roster.players.iter().enumerate().find(|(j, p)| *j != i && p.name.eq_ignore_ascii_case(&name)).map(|(j, _)| j);
            if let Some(j) = existing {
                self.cancel_typing();
                // removing the typed row shifts the rows after it up by one
                self.selected = Some(if j > i { j - 1 } else { j });
                self.scroll_to_selection();
                return;
            }
        }
        let p = &mut self.roster.players[i];
        p.name = name;
        if p.state < 0 {
            // 2caa: a new player's record (2b5a:0000), written at once (2b5a:01ea)
            p.state = 0;
            p.level = 0;
            let (record, mut d) = (p.record, fresh_record(p.record));
            crate::save::set_sound_off(&mut d, crate::sound::muted());
            d[..p.name.len().min(MAX_NAME)].copy_from_slice(&p.name.as_bytes()[..p.name.len().min(MAX_NAME)]);
            self.roster.set_record(record, &d);
        }
        self.typing = None;
        if let Err(e) = self.roster.save() {
            eprintln!("players.dat: {e}");
        }
        self.outcome = Some(Outcome::Start(self.roster.players[i].clone()));
    }

    fn press(&mut self, id: ButtonId) {
        if !self.enabled(id) {
            return;
        }
        match id {
            ButtonId::Start => self.start(),
            ButtonId::NewPlayer => self.new_player(),
            ButtonId::Cancel => self.cancel_typing(),
        }
    }

    pub fn update(&mut self, scr: &Screen) {
        while let Some(c) = get_char_pressed() {
            if self.typing.is_some() && c >= ' ' && c != '\u{7f}' {
                self.type_char(c);
            }
        }
        if is_key_pressed(KeyCode::Escape) {
            self.outcome = Some(Outcome::Quit);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            self.start();
        }
        if is_key_pressed(KeyCode::Backspace) {
            self.backspace();
        }
        if self.typing.is_none() {
            let n = self.roster.players.len();
            if is_key_pressed(KeyCode::Up) {
                self.selected = self.selected.map(|s| s.saturating_sub(1));
            }
            if is_key_pressed(KeyCode::Down) && n > 0 {
                self.selected = self.selected.map(|s| (s + 1).min(n - 1));
            }
            self.scroll_to_selection();
        }
        let wheel = mouse_wheel().1;
        if wheel != 0.0 {
            let max_top = self.roster.players.len().saturating_sub(ROWS);
            self.top = if wheel > 0.0 { self.top.saturating_sub(1) } else { (self.top + 1).min(max_top) };
        }

        let mouse = scr.mouse();
        if is_mouse_button_pressed(MouseButton::Left) {
            if let Some(m) = mouse {
                self.pressed = self.buttons.iter().find(|b| b.rect.contains(m)).map(|b| b.id);
                let list = Rect::new(LIST_X, LIST_Y, LIST_W, ROW_H * ROWS as f32);
                if self.typing.is_none() && list.contains(m) {
                    let row = self.top + ((m.y - LIST_Y) / ROW_H) as usize;
                    if row < self.roster.players.len() {
                        self.selected = Some(row);
                    }
                }
            }
        }
        if is_mouse_button_released(MouseButton::Left) {
            if let (Some(id), Some(m)) = (self.pressed.take(), mouse) {
                if self.buttons.iter().any(|b| b.id == id && b.rect.contains(m)) {
                    self.press(id);
                }
            }
        }
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        let pal = self.palette.clone();
        let color = |i: u8| {
            let c = pal.colors[i as usize];
            Color::from_rgba(c[0], c[1], c[2], 255)
        };
        for (pic, at) in [(PicRef::top(0x1029), vec2(0.0, 0.0)), (PicRef::top(0x1027), vec2(65.0, 28.0))] {
            if let Some(s) = assets.sprite(pic, &pal) {
                scr.draw(&s, at);
            }
        }
        let hd = assets.use_hd;
        for k in 0..ROWS {
            let i = self.top + k;
            let Some(p) = self.roster.players.get(i) else { break };
            let y = LIST_Y + k as f32 * ROW_H;
            let selected = self.selected == Some(i);
            if selected {
                let r = scr.to_window(vec2(LIST_X, y));
                draw_rectangle(r.x, r.y, LIST_W * scr.scale, ROW_H * scr.scale, color(0));
            }
            let c = match (selected, self.typing == Some(i)) {
                (true, true) => 14,
                (true, false) => 11,
                _ => 15,
            };
            let w = self.text.draw_line(scr, hd, 1, LIST_X + 2.0, y + 1.0, p.name.as_bytes(), color(c), None);
            if self.typing == Some(i) && (get_time() * 2.0) as i64 % 2 == 0 {
                let r = scr.to_window(vec2(LIST_X + 2.0 + w, y + 2.0));
                draw_rectangle(r.x, r.y, scr.scale, 8.0 * scr.scale, color(14));
            }
        }
        let mouse = scr.mouse();
        for b in &self.buttons {
            let frames = assets.frame_indices(ResourceId(b.group));
            let state = if !self.enabled(b.id) {
                2
            } else if self.pressed == Some(b.id) && mouse.is_some_and(|m| b.rect.contains(m)) {
                1
            } else {
                0
            };
            if let Some(&sub) = frames.get(state) {
                if let Some(s) = assets.sprite(PicRef::sub(b.group, sub as u16), &pal) {
                    scr.draw(&s, b.rect.point());
                }
            }
        }
    }
}

impl Drop for SignIn {
    /// `2caa:13f6` lets go of the key click.
    fn drop(&mut self) {
        if crate::sound::scene_id() == Some(CLICK_SOUNDS) {
            crate::sound::set_scene(None);
        }
    }
}
