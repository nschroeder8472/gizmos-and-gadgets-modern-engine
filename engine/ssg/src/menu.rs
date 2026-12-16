//! The menu bar across the top of the warehouse, the tube station and the puzzles
//! (`40a4`): Help, File and Options, the confirmations their items ask for (`4106`) and the
//! help pages (`411d`).
//!
//! `40a4:0000` puts it up from the table at DS:0x4053 (a count and a far pointer to the
//! menus, 0x14 bytes each: title, title width, item count, the items' text with a line
//! feed between them, the items' handlers, the list's width and the title's x) and takes
//! it down with the empty table at DS:0x405a. The bar is the top 9 rows, black, with the
//! titles from picture group 1 (menu i, or i + 3 while its list is open, `40a4:04db`).
//!
//! A title is opened by a click on it or by F1-F3 (key codes 0x13b-0x13d, the titles' hot
//! spot ids), or Alt+H, Alt+F and Alt+O (`198d:01ca`). While a list is open the game
//! waits (`40a4:020b`): Up and Down move through the items, Left and Right to the next
//! title, Enter or a click takes the item, Esc or a click on "Esc to Go Back" closes the
//! list. An item's handler returning non-zero opens its list again: the help pages left
//! with "Done", and the exit box left with Esc.

use macroquad::prelude::*;
use tlc::{Palette, ResourceId};

use crate::assets::{Assets, PicRef};
use crate::dialog::{Choice, Dialog, PageButtons};
use crate::screen::Screen;

const TABLE: u16 = 0x4053;
const MENU_SIZE: u16 = 0x14;
/// The titles (`40a4:04db` loads resource 1).
const TITLES: u16 = 1;
const BAR_H: i32 = 9;
/// Item rows (`40a4:00ee`).
const ROW_H: i32 = 10;
const FIRST_ROW: i32 = 0xc;

/// The confirmations (`4106`).
const SAVE_EXIT: u16 = 0x1064;
const SOUND: u16 = 0x1065;
const HINTS: u16 = 0x1066;
const TECH_CENTER: u16 = 0x106b;
const NEW_PLAYER: u16 = 0x106c;
/// The first help page resource (`411d:01e0`).
const FIRST_HELP: u16 = 0x105d;

/// What an item does: its handler, a thunk in segment 0x1e97 (`4106`) or 0x1e9b (`411d`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// A help page resource.
    Help(u16),
    SaveExit,
    NewPlayer,
    TechCenter,
    Sound,
    Hints,
}

impl Item {
    /// A handler's far pointer, as stored (segments before relocation).
    fn of(seg: u16, off: u16) -> Option<Self> {
        match (seg, off) {
            (0x0e97, 0x25) => Some(Item::SaveExit),
            (0x0e97, 0x2a) => Some(Item::NewPlayer),
            (0x0e97, 0x2f) => Some(Item::Hints),
            (0x0e97, 0x34) => Some(Item::Sound),
            (0x0e97, 0x39) => Some(Item::TechCenter),
            (0x0e9b, o) if (0x20..0x20 + 6 * 5).contains(&o) && (o - 0x20) % 5 == 0 => Some(Item::Help(FIRST_HELP + (o - 0x20) / 5)),
            _ => None,
        }
    }
}

/// What the player asked for, once confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// "Save & Exit": the game is saved and the program ends (`4106:00b2`).
    Exit,
    /// Back to the Technology Center (DS:0x130e = 1, event 0x17a2).
    TechCenter,
    /// To the sign-in screen (DS:0x130e = 2, event 0x17a3).
    NewPlayer,
    /// Sound effects and music on or off (DS:0x7c, `4106:011e`).
    Sound(bool),
    /// New player hints off (DS:0x52, `4106:00f8`).
    HintsOff(bool),
}

#[derive(Clone, Debug)]
pub struct Menu {
    pub x: i32,
    pub title_w: i32,
    pub width: i32,
    pub items: Vec<Vec<u8>>,
    pub actions: Vec<Option<Item>>,
}

/// Reads the menu table at DS:0x4053.
pub fn load_table(assets: &Assets) -> Vec<Menu> {
    let exe = &assets.exe;
    let w = |o: u16| exe.ds_word(o);
    let Some(count) = w(TABLE) else { return Vec::new() };
    let Some(base) = w(TABLE + 2) else { return Vec::new() };
    (0..count)
        .filter_map(|i| {
            let m = base + i * MENU_SIZE;
            let text = crate::dialog::ds_text(assets, w(m + 8)?, 200);
            let n = w(m + 6)?;
            let handlers = w(m + 0xc)?;
            Some(Menu {
                x: w(m + 0x12)? as i32,
                title_w: w(m + 4)? as i32,
                width: w(m + 0x10)? as i32,
                items: text.split(|&c| c == b'\n').map(|s| s.to_vec()).take(n as usize).collect(),
                actions: (0..n).map(|k| Item::of(w(handlers + 4 * k + 2)?, w(handlers + 4 * k)?)).collect(),
            })
        })
        .collect()
}

/// A help page's text, and its pictures with their offsets.
type Page = (Vec<u8>, Vec<(PicRef, i32, i32)>);

/// One help resource's pages (`411d:0000`): a page count, the title, per page a picture
/// count and, when there are pictures, a record of their x offsets, one of their y offsets
/// and the pictures; then the pages' text.
pub struct HelpBook {
    title: Vec<u8>,
    pages: Vec<Page>,
    page: usize,
    dialog: Option<Dialog>,
}

impl HelpBook {
    pub fn load(assets: &Assets, id: u16) -> Option<Self> {
        let subs = assets.res.get(ResourceId(id)).ok()?.group().ok()?;
        let word = |i: usize, k: usize| -> i32 {
            subs.get(i).and_then(|r| r.data.get(2 * k..2 * k + 2)).map_or(0, |b| i16::from_le_bytes([b[0], b[1]]) as i32)
        };
        let text = |i: usize| -> Vec<u8> { subs.get(i).map(|r| r.data.iter().copied().take_while(|&c| c != 0).collect()).unwrap_or_default() };
        let count = word(0, 0).max(0) as usize;
        let mut at = 2;
        let mut pics = Vec::new();
        for _ in 0..count {
            let n = word(at, 0).max(0) as usize;
            at += 1;
            let mut page = Vec::new();
            if n > 0 {
                for k in 0..n {
                    page.push((PicRef::sub(id, (at + 2 + k) as u16), word(at, k), word(at + 1, k)));
                }
                at += 2 + n;
            }
            pics.push(page);
        }
        let pages = pics.into_iter().enumerate().map(|(i, p)| (text(at + i), p)).collect();
        let mut book = HelpBook { title: text(1), pages, page: 0, dialog: None };
        book.show(assets);
        Some(book)
    }

    fn show(&mut self, assets: &Assets) {
        let body = &self.pages[self.page].0;
        self.dialog = Dialog::page(assets, &self.title, body, PageButtons::of(self.page, self.pages.len()));
    }

    /// `3f56:092d`: Some(true) once past the last page, Some(false) after Esc.
    pub fn answer(&mut self, assets: &Assets, choice: Choice) -> Option<bool> {
        match choice {
            Choice::Escape => return Some(false),
            Choice::Button(0) if self.page == 0 => self.page = 1,
            Choice::Button(0) => self.page -= 1,
            Choice::Button(_) => self.page += 1,
        }
        if self.page >= self.pages.len() {
            return Some(true);
        }
        self.show(assets);
        None
    }

    pub fn update(&mut self, assets: &Assets, scr: &Screen) -> Option<bool> {
        let choice = self.dialog.as_mut()?.choose(scr)?;
        self.answer(assets, choice)
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen, pal: &Palette) {
        let Some(d) = self.dialog.as_mut() else { return };
        d.draw(scr, pal, assets.use_hd);
        // 3f56:0389: each picture at the box's x + 4 and the text's y - 2, plus its offsets
        let (x, ty) = (d.layout().x + 4, d.layout().text.1 - 2);
        for &(pic, dx, dy) in &self.pages[self.page].1 {
            if let Some(s) = assets.sprite(pic, pal) {
                scr.draw(&s, vec2((x + dx) as f32, (ty + dy) as f32));
            }
        }
    }

    #[cfg(test)]
    fn pages(&self) -> usize {
        self.pages.len()
    }
}

/// A box an item opened, and the menu to open again after it.
enum Modal {
    Confirm { id: u16, dialog: Dialog, menu: usize },
    Help { book: HelpBook, menu: usize },
}

struct List {
    menu: usize,
    item: usize,
    dialog: Dialog,
}

pub struct Menus {
    menus: Vec<Menu>,
    list: Option<List>,
    modal: Option<Modal>,
}

impl Menus {
    pub fn load(assets: &Assets) -> Self {
        Menus { menus: load_table(assets), list: None, modal: None }
    }

    /// A list or a box is open: the game waits.
    pub fn busy(&self) -> bool {
        self.list.is_some() || self.modal.is_some()
    }

    /// Opens menu `menu`'s list with item `item` highlighted (`40a4:020b`).
    pub fn open(&mut self, assets: &Assets, menu: usize, item: usize) {
        let Some(m) = self.menus.get(menu) else { return };
        if let Some(dialog) = Dialog::menu_list(assets, &m.items, m.x, m.width) {
            self.list = Some(List { menu, item: item.min(m.items.len().saturating_sub(1)), dialog });
        }
    }

    /// The title under `at`, if any (`40a4:0000`'s hot spots: x, 0, title width + 2, 9).
    fn title_at(&self, at: Vec2) -> Option<usize> {
        self.menus.iter().position(|m| Rect::new(m.x as f32, 0.0, (m.title_w + 2) as f32, BAR_H as f32).contains(at))
    }

    /// The key that opens a title: F1-F3 (0x13b + i), Alt+H, Alt+F, Alt+O.
    fn title_key(&self) -> Option<usize> {
        let alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
        let keys = [(KeyCode::F1, 0), (KeyCode::F2, 1), (KeyCode::F3, 2)];
        let alts = [(KeyCode::H, 0), (KeyCode::F, 1), (KeyCode::O, 2)];
        keys.iter()
            .chain(alts.iter().filter(|_| alt))
            .find(|(k, _)| is_key_pressed(*k))
            .map(|&(_, i)| i)
            .filter(|&i| i < self.menus.len())
    }

    /// One frame of the bar, its list or a box an item opened. `input` is false while the
    /// game shows a box of its own. Returns a command once confirmed.
    pub fn update(&mut self, assets: &Assets, scr: &Screen, input: bool) -> Option<Command> {
        if let Some(modal) = self.modal.as_mut() {
            return match modal {
                Modal::Confirm { id, dialog, menu } => {
                    let choice = dialog.choose(scr)?;
                    let (id, menu) = (*id, *menu);
                    self.confirmed(assets, id, menu, choice)
                }
                Modal::Help { book, menu } => {
                    let done = book.update(assets, scr)?;
                    let menu = *menu;
                    self.modal = None;
                    if done {
                        self.open(assets, menu, 0);
                    }
                    None
                }
            };
        }
        if self.list.is_some() {
            return self.list_frame(assets, scr);
        }
        if !input {
            return None;
        }
        let clicked = is_mouse_button_pressed(MouseButton::Left).then(|| scr.mouse().and_then(|at| self.title_at(at))).flatten();
        if let Some(i) = self.title_key().or(clicked) {
            self.open(assets, i, 0);
        }
        None
    }

    fn list_frame(&mut self, assets: &Assets, scr: &Screen) -> Option<Command> {
        let n_menus = self.menus.len();
        let key_title = self.title_key();
        let list = self.list.as_mut()?;
        let n = self.menus[list.menu].items.len().max(1);
        let (x, w) = (list.dialog.layout().x + 4, list.dialog.layout().w - 10);
        let mut switch = None;
        let mut take = false;
        if is_key_pressed(KeyCode::Escape) {
            self.list = None;
            return None;
        }
        if is_key_pressed(KeyCode::Up) {
            list.item = (list.item + n - 1) % n;
        }
        if is_key_pressed(KeyCode::Down) {
            list.item = (list.item + 1) % n;
        }
        if is_key_pressed(KeyCode::Left) {
            switch = Some((list.menu + n_menus - 1) % n_menus);
        }
        if is_key_pressed(KeyCode::Right) {
            switch = Some((list.menu + 1) % n_menus);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            take = true;
        }
        let row_at = |at: Vec2| -> Option<usize> {
            let r = Rect::new(x as f32, (FIRST_ROW + 1) as f32, w as f32, (n as i32 * ROW_H) as f32);
            r.contains(at).then(|| ((at.y as i32 - FIRST_ROW - 1) / ROW_H) as usize).filter(|&i| i < n)
        };
        let footer = list.dialog.layout().footer.map(|(_, fy)| Rect::new(x as f32, (fy - 2) as f32, w as f32, 0xb as f32));
        if let Some(at) = scr.mouse() {
            if let Some(i) = row_at(at) {
                list.item = i;
                take |= is_mouse_button_pressed(MouseButton::Left);
            }
            if is_mouse_button_pressed(MouseButton::Left) {
                if footer.is_some_and(|f| f.contains(at)) {
                    self.list = None;
                    return None;
                }
                let title = self.menus.iter().position(|m| Rect::new(m.x as f32, 0.0, (m.title_w + 2) as f32, BAR_H as f32).contains(at));
                switch = title.filter(|&t| t != list.menu).or(switch);
            }
        }
        if let Some(t) = key_title {
            switch = Some(t).filter(|&t| t != list.menu).or(switch);
        }
        if let Some(m) = switch {
            self.open(assets, m, 0);
            return None;
        }
        if take {
            let (menu, item) = (list.menu, list.item);
            self.list = None;
            return self.take(assets, menu, item);
        }
        None
    }

    /// An item's handler.
    fn take(&mut self, assets: &Assets, menu: usize, item: usize) -> Option<Command> {
        let action = self.menus.get(menu)?.actions.get(item).copied().flatten()?;
        let confirm = |id: u16| Dialog::yes_no(assets, id).map(|dialog| Modal::Confirm { id, dialog, menu });
        self.modal = match action {
            Item::Help(id) => HelpBook::load(assets, id).map(|book| Modal::Help { book, menu }),
            Item::SaveExit => confirm(SAVE_EXIT),
            Item::NewPlayer => confirm(NEW_PLAYER),
            Item::TechCenter => confirm(TECH_CENTER),
            Item::Sound => confirm(SOUND),
            Item::Hints => confirm(HINTS),
        };
        None
    }

    /// `4106`: what each box's answer does. 1 is "Yes" (`3f56:0bb6`), -1 Esc.
    fn confirmed(&mut self, assets: &Assets, id: u16, menu: usize, choice: Choice) -> Option<Command> {
        self.modal = None;
        let yes = choice == Choice::Button(0);
        match (id, choice) {
            // 4106:00b2 returns the answer: Esc (-1) opens the File list again
            (SAVE_EXIT, Choice::Escape) => {
                self.open(assets, menu, 0);
                None
            }
            (_, Choice::Escape) => None,
            (SAVE_EXIT, _) => yes.then_some(Command::Exit),
            (TECH_CENTER, _) => yes.then_some(Command::TechCenter),
            (NEW_PLAYER, _) => yes.then_some(Command::NewPlayer),
            (SOUND, _) => Some(Command::Sound(yes)),
            (HINTS, _) => Some(Command::HintsOff(yes)),
            _ => None,
        }
    }

    /// Scripted captures: the button a box would get.
    pub fn script_choose(&mut self, assets: &Assets, choice: Choice) -> Option<Command> {
        match self.modal.as_mut()? {
            Modal::Confirm { id, menu, .. } => {
                let (id, menu) = (*id, *menu);
                self.confirmed(assets, id, menu, choice)
            }
            Modal::Help { book, menu } => {
                let menu = *menu;
                if let Some(done) = book.answer(assets, choice) {
                    self.modal = None;
                    if done {
                        self.open(assets, menu, 0);
                    }
                }
                None
            }
        }
    }

    /// Scripted captures: Enter on the open list.
    pub fn script_take(&mut self, assets: &Assets) -> Option<Command> {
        let list = self.list.take()?;
        self.take(assets, list.menu, list.item)
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen, pal: &Palette) {
        let hd = assets.use_hd;
        let black = pal.colors[0];
        let p = scr.to_window(vec2(0.0, 0.0));
        draw_rectangle(p.x, p.y, 320.0 * scr.scale, BAR_H as f32 * scr.scale, Color::from_rgba(black[0], black[1], black[2], 255));
        let open = self.list.as_ref().map(|l| l.menu);
        let n = self.menus.len();
        for (i, m) in self.menus.iter().enumerate() {
            let pic = if open == Some(i) { i + n } else { i };
            if let Some(s) = assets.sprite(PicRef::sub(TITLES, pic as u16), pal) {
                scr.draw(&s, vec2(m.x as f32, 0.0));
            }
        }
        if let Some(list) = self.list.as_mut() {
            // 40a4:020b: the item's row inverted, at the list's x + 4
            let l = list.dialog.layout();
            list.dialog.invert = Some((l.x + 4, FIRST_ROW + list.item as i32 * ROW_H, l.w - 10, ROW_H));
            list.dialog.draw(scr, pal, hd);
        }
        match self.modal.as_mut() {
            Some(Modal::Confirm { dialog, .. }) => dialog.draw(scr, pal, hd),
            Some(Modal::Help { book, .. }) => book.draw(assets, scr, pal),
            None => {}
        }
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
    fn the_table_has_help_file_and_options() {
        let Some(a) = assets() else { return };
        let menus = load_table(&a);
        assert_eq!(menus.len(), 3);
        assert_eq!(menus.iter().map(|m| m.x).collect::<Vec<_>>(), vec![0x6c, 0, 0x36]);
        assert_eq!(menus[1].items[1], b"Return to Technology Center");
        assert_eq!(menus[1].actions, vec![Some(Item::NewPlayer), Some(Item::TechCenter), Some(Item::SaveExit)]);
        assert_eq!(menus[2].actions, vec![Some(Item::Sound), Some(Item::Hints)]);
        let help: Vec<_> = menus[0].actions.iter().map(|a| a.unwrap()).collect();
        // About, Moving Around, Building Vehicles, Finding Parts, Solving Puzzles, Races
        assert_eq!(help, [0x105d, 0x1060, 0x105e, 0x105f, 0x1062, 0x1061].map(Item::Help));
    }

    #[test]
    fn help_pages_and_pictures() {
        let Some(a) = assets() else { return };
        let about = HelpBook::load(&a, 0x105d).unwrap();
        assert_eq!(about.title, b"About the Game");
        assert_eq!(about.pages(), 4);
        assert_eq!(about.pages[0].1, vec![(PicRef::sub(0x105d, 5), 0xdb, 2)]);
        assert!(about.pages[1].1.is_empty());
        assert_eq!(about.pages[2].1, vec![(PicRef::sub(0x105d, 10), 0xdb, 2)]);
        assert!(about.pages[0].0.starts_with(b"Morty Maxwell"));
        let puzzles = HelpBook::load(&a, 0x1062).unwrap();
        assert_eq!(puzzles.pages(), 1);
    }

    #[test]
    fn pages_turn_like_3f56_092d() {
        let Some(a) = assets() else { return };
        let mut b = HelpBook::load(&a, 0x105d).unwrap();
        assert_eq!(b.answer(&a, Choice::Button(0)), None);
        assert_eq!(b.page, 1);
        assert_eq!(b.answer(&a, Choice::Button(0)), None);
        assert_eq!(b.page, 0);
        for _ in 0..3 {
            b.answer(&a, Choice::Button(if b.page == 0 { 0 } else { 1 }));
        }
        assert_eq!(b.page, 3);
        assert_eq!(b.answer(&a, Choice::Button(1)), Some(true));
        let mut b = HelpBook::load(&a, 0x1062).unwrap();
        assert_eq!(b.answer(&a, Choice::Button(0)), Some(true));
        let mut b = HelpBook::load(&a, 0x1062).unwrap();
        assert_eq!(b.answer(&a, Choice::Escape), Some(false));
    }
}
