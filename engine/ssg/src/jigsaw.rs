//! The jigsaw puzzle (DOS module 3a4a, entry `3a4a:0000`).
//!
//! Gray pieces of a machine come out of a box one at a time; the player puts them on the
//! board. A piece dropped close to where it belongs next to another piece snaps to it,
//! and from then on the two move together. When every piece is in place the machine is
//! drawn in colour and the puzzle is solved.
//!
//! Data: F 0x209c + n holds ten 18-byte piece records: x, y, width, height (filled in at
//! run time), a far picture pointer, the piece's offset in the finished picture (two
//! bytes), its group and a placed flag. Group 0x2088 + n holds the piece pictures followed
//! by the finished picture. The hint is T 0x20b1 with `%s` replaced by the machine's name
//! from the far pointer table at DS:0x357c.
//!
//! Rules (`3a4a:037d`): a piece is dropped with its top-left at the pointer (kept inside
//! the board). If its place in the finished picture is within 10 px of the place implied
//! by another piece on the board, it snaps there and the two groups merge
//! (`3a4a:071d`). Then every piece of its group moves to the group's new place, pushed
//! back inside the board if needed (`3a4a:05b8`). Solved (`3a4a:08f6`) when piece 0 and
//! every other piece are on the board with the same picture origin.

use macroquad::prelude::*;

use crate::anim::Rng;
use crate::assets::Assets;
use crate::puzzle_ui::{ds_string, record_text, PuzzleUi};
use crate::puzzles::Outcome;
use crate::screen::Screen;
use crate::sound::Cues;

const PUZZLES: u16 = 0x209c;
const PICTURES: u16 = 0x2088;
const BACKGROUND: u16 = 0x2084;
const PALETTE: u16 = 0x2085;
/// The box lid opening (frames 0-2) at (5, 82).
const LID: u16 = 0x2087;
const LID_AT: Vec2 = vec2(5.0, 82.0);
/// Digits of the pieces left in the box, at (37, 130).
const DIGITS: u16 = 0x204f;
const DIGITS_AT: Vec2 = vec2(37.0, 130.0);
const INSTRUCTIONS: u16 = 0x20b0;
/// Sounds (`3a4a:0000`): 0 a piece picked up (`0265`; out of the box at priority 4), 1 a
/// piece put down, 12 and 13 the box lid opening and closing (`0a88`, `0ade`), 19 the
/// machine coming into colour (`08f6`).
const SOUNDS: u16 = 0x11ca;
const CUES: Cues = Cues { hint: 18, exit: 21, fanfare: 3, score: 22 };
const HINT_TEXT: u16 = 0x20b1;
/// Far pointers to the machines' names (DS offsets).
const NAMES: u16 = 0x357c;
const BACKGROUND_Y: f32 = 10.0;
/// Screen regions (DS:0x353a, 0x3550, 0x3566): board, box and HINT button.
const BOARD: Rect = Rect { x: 93.0, y: 14.0, w: 219.0, h: 142.0 };
const BOX: Rect = Rect { x: 5.0, y: 82.0, w: 80.0, h: 62.0 };
const HINT: Rect = Rect { x: 26.0, y: 13.0, w: 35.0, h: 15.0 };
/// Pieces snap when their picture origins are less than this apart.
const SNAP: i32 = 10;
/// Timer steps of 10 ticks of the 145.65 Hz timer (`152c:0009(7, 10)`).
const STEP_SECONDS: f64 = 10.0 / 145.65;
/// A group slides to its new place in 5 steps.
const SLIDE_STEPS: i32 = 5;
/// The finished picture is revealed 5 rows at a time.
const WIPE_ROWS: f32 = 5.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Offset of the piece in the finished picture.
    pub off: (i32, i32),
    pub group: usize,
    pub placed: bool,
}

impl Piece {
    fn origin(&self) -> (i32, i32) {
        (self.x - self.off.0, self.y - self.off.1)
    }

    fn inside(&self) -> bool {
        self.x >= BOARD.x as i32 && self.y >= BOARD.y as i32 && self.x + self.w <= BOARD.right() as i32 && self.y + self.h <= BOARD.bottom() as i32
    }
}

/// The puzzle state and rules, without drawing.
#[derive(Clone)]
pub struct Jigsaw {
    pub pieces: Vec<Piece>,
    /// Pieces still in the box.
    pub in_box: usize,
}

impl Jigsaw {
    /// Piece records and the pieces' picture sizes.
    pub fn parse(data: &[u8], sizes: &[(i32, i32)]) -> Option<Jigsaw> {
        let pieces = sizes
            .iter()
            .enumerate()
            .map(|(i, &(w, h))| {
                let r = data.get(i * 18..i * 18 + 18)?;
                Some(Piece { x: 0, y: 0, w, h, off: (r[12] as i32, r[13] as i32), group: i, placed: false })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Jigsaw { in_box: pieces.len(), pieces })
    }

    /// `3a4a:0780`: a random piece that is not on the board yet comes out of the box.
    pub fn take_from_box(&mut self, rng: &mut Rng) -> Option<usize> {
        if self.in_box == 0 || self.pieces.iter().all(|p| p.placed) {
            return None;
        }
        self.in_box -= 1;
        loop {
            let i = rng.range(0, self.pieces.len() as i16) as usize;
            if !self.pieces[i].placed {
                return Some(i);
            }
        }
    }

    /// Top-left for a held piece with its centre at `p`, kept inside the board.
    pub fn held_at(&self, h: usize, p: Vec2) -> (i32, i32) {
        let pc = &self.pieces[h];
        let x = (p.x as i32 - pc.w / 2).clamp(BOARD.x as i32, BOARD.right() as i32 - pc.w);
        let y = (p.y as i32 - pc.h / 2).clamp(BOARD.y as i32, BOARD.bottom() as i32 - pc.h);
        (x, y)
    }

    /// `3a4a:037d`: drops held piece `h` with its top-left at (x, y). Returns the pieces of
    /// its group with their old and new places, or None when it does not fit on the board.
    pub fn drop(&mut self, h: usize, x: i32, y: i32) -> Option<Vec<(usize, (i32, i32), (i32, i32))>> {
        let (w, hh) = (self.pieces[h].w, self.pieces[h].h);
        if x < BOARD.x as i32 || y < BOARD.y as i32 || x + w > BOARD.right() as i32 || y + hh > BOARD.bottom() as i32 {
            return None;
        }
        self.pieces[h].x = x;
        self.pieces[h].y = y;
        let mut origin = self.pieces[h].origin();
        let mut group = self.pieces[h].group;
        for j in 0..self.pieces.len() {
            if j == h || !self.pieces[j].placed {
                continue;
            }
            let o = self.pieces[j].origin();
            if (o.0 - origin.0).abs() < SNAP && (o.1 - origin.1).abs() < SNAP {
                origin = o;
                // 3a4a:071d: both groups take the smaller number
                let (a, b) = (self.pieces[h].group, self.pieces[j].group);
                let (keep, gone) = (a.min(b), a.max(b));
                for p in &mut self.pieces {
                    if p.group == gone {
                        p.group = keep;
                    }
                }
                group = keep;
                break;
            }
        }
        // 3a4a:05b8: keep the whole group on the board
        for p in self.pieces.iter().filter(|p| p.group == group) {
            let (px, py) = (origin.0 + p.off.0, origin.1 + p.off.1);
            if px < BOARD.x as i32 {
                origin.0 += BOARD.x as i32 - px;
            } else if px + p.w > BOARD.right() as i32 {
                origin.0 -= px + p.w - BOARD.right() as i32;
            }
            if py < BOARD.y as i32 {
                origin.1 += BOARD.y as i32 - py;
            } else if py + p.h > BOARD.bottom() as i32 {
                origin.1 -= py + p.h - BOARD.bottom() as i32;
            }
        }
        let mut moves = Vec::new();
        for (i, p) in self.pieces.iter_mut().enumerate() {
            if p.group == group {
                let from = (p.x, p.y);
                p.x = origin.0 + p.off.0;
                p.y = origin.1 + p.off.1;
                moves.push((i, from, (p.x, p.y)));
            }
        }
        self.pieces[h].placed = true;
        Some(moves)
    }

    /// `3a4a:08f6`: every piece on the board, all with piece 0's picture origin.
    pub fn solved(&self) -> Option<(i32, i32)> {
        let o = self.pieces.first()?.origin();
        self.pieces.iter().all(|p| p.placed && p.origin() == o).then_some(o)
    }

    /// The placed piece under `p`: the region priority is 32000 - area / 100, so the
    /// smallest piece wins; among equals the one drawn last.
    pub fn piece_at(&self, p: Vec2, skip: Option<usize>) -> Option<usize> {
        self.pieces
            .iter()
            .enumerate()
            .filter(|&(i, pc)| pc.placed && Some(i) != skip && p.x >= pc.x as f32 && p.y >= pc.y as f32 && p.x < (pc.x + pc.w) as f32 && p.y < (pc.y + pc.h) as f32)
            .max_by_key(|&(i, pc)| (-(pc.w * pc.h / 100), i))
            .map(|(i, _)| i)
    }
}

pub struct JigsawScreen {
    pub number: usize,
    puzzle: Jigsaw,
    start: Jigsaw,
    ui: PuzzleUi,
    rng: Rng,
    held: Option<usize>,
    mouse: Vec2,
    /// Group pieces sliding into place: (piece, from, to), and the step reached.
    slide: Vec<(usize, Vec2, Vec2)>,
    slide_step: i32,
    /// Lid frame while a piece comes out of the box.
    lid: i16,
    clock: f64,
    /// Rows of the finished picture revealed so far.
    wipe: Option<f32>,
    solved: Option<(i32, i32)>,
    hint: Vec<u8>,
    pub outcome: Option<Outcome>,
}

impl JigsawScreen {
    pub fn count(assets: &Assets) -> usize {
        (0..64u16).take_while(|i| assets.res.get(tlc::ResourceId(PUZZLES + i)).map(|r| r.kind == b'F').unwrap_or(false)).count()
    }

    pub fn new(assets: &mut Assets, number: usize) -> Option<Self> {
        let number = number % Self::count(assets).max(1);
        let palette = assets.palette(&[PALETTE]);
        let instructions = record_text(assets, INSTRUCTIONS);
        let ui = PuzzleUi::new(assets, palette, &instructions, vec2(HINT.x, HINT.y)).with_sounds(assets, SOUNDS, CUES);
        let group = PICTURES + number as u16;
        let frames = assets.frame_indices(tlc::ResourceId(group)).len();
        let sizes: Vec<(i32, i32)> = (0..frames.saturating_sub(1) as i16)
            .map(|f| ui.frame_size(assets, group, f).map(|s| (s.x as i32, s.y as i32)))
            .collect::<Option<_>>()?;
        let rec = assets.res.get(tlc::ResourceId(PUZZLES + number as u16)).ok()?;
        let puzzle = Jigsaw::parse(&rec.data, &sizes)?;
        let name = assets.exe.ds_word(NAMES + 4 * number as u16).map(|o| ds_string(assets, o)).unwrap_or_default();
        let mut hint = Vec::new();
        let template = record_text(assets, HINT_TEXT);
        match template.windows(2).position(|w| w == b"%s") {
            Some(k) => {
                hint.extend_from_slice(&template[..k]);
                hint.extend_from_slice(&name);
                hint.extend_from_slice(&template[k + 2..]);
            }
            None => hint = template,
        }
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7);
        Some(JigsawScreen {
            number,
            start: puzzle.clone(),
            puzzle,
            ui,
            rng: Rng::new(seed),
            held: None,
            mouse: Vec2::ZERO,
            slide: Vec::new(),
            slide_step: 0,
            lid: 0,
            clock: 0.0,
            wipe: None,
            solved: None,
            hint,
            outcome: None,
        })
    }

    pub fn set_seed(&mut self, seed: u32) {
        self.rng = Rng::new(seed);
    }

    fn busy(&self) -> bool {
        !self.slide.is_empty() || self.wipe.is_some()
    }

    /// Mouse button pressed at a logical position.
    pub fn press(&mut self, assets: &Assets, p: Vec2) {
        self.mouse = p;
        if self.ui.overlay.take().is_some() {
            if self.solved.is_some() {
                self.outcome = Some(Outcome::Solved { go_through: false });
            }
            return;
        }
        if self.solved.is_some() || self.busy() {
            return;
        }
        if let Some(h) = self.held {
            let (x, y) = self.puzzle.held_at(h, p);
            if let Some(moves) = self.puzzle.drop(h, x, y) {
                self.held = None;
                self.ui.play(1, 3);
                // the dropped piece lands at once; the rest of its group slides after it
                self.slide = moves
                    .into_iter()
                    .filter(|&(i, from, to)| i != h && from != to)
                    .map(|(i, from, to)| (i, vec2(from.0 as f32, from.1 as f32), vec2(to.0 as f32, to.1 as f32)))
                    .collect();
                self.slide_step = 0;
                self.clock = 0.0;
                if self.slide.is_empty() {
                    self.check_solved();
                }
            }
            return;
        }
        if HINT.contains(p) {
            let hint = self.hint.clone();
            self.ui.hint(&hint);
            return;
        }
        if BOX.contains(p) {
            if let Some(i) = self.puzzle.take_from_box(&mut self.rng) {
                self.held = Some(i);
                self.lid = 2;
                self.clock = 0.0;
                self.ui.play(12, 3);
                self.ui.play(0, 4);
            }
            return;
        }
        if let Some(i) = self.puzzle.piece_at(p, None) {
            self.held = Some(i);
            self.ui.play(0, 3);
        }
        let _ = assets;
    }

    fn check_solved(&mut self) {
        if let Some(o) = self.puzzle.solved() {
            self.solved = Some(o);
            self.wipe = Some(0.0);
            self.clock = 0.0;
            self.ui.play(19, 5);
        }
    }

    /// Puts every piece in place (scripted captures).
    pub fn solve_now(&mut self, assets: &Assets) {
        let origin = (BOARD.x as i32 + 20, BOARD.y as i32 + 20);
        for p in &mut self.puzzle.pieces {
            p.x = origin.0 + p.off.0;
            p.y = origin.1 + p.off.1;
            p.placed = true;
            p.group = 0;
        }
        self.puzzle.in_box = 0;
        self.held = None;
        self.solved = Some(origin);
        self.wipe = None;
        self.ui.show_solved(assets);
    }

    pub fn press_enter(&mut self, assets: &Assets) {
        if self.solved.is_some() && !self.busy() {
            self.ui.overlay = None;
            self.outcome = Some(Outcome::Solved { go_through: true });
        } else {
            self.press(assets, vec2(-1.0, -1.0));
        }
    }

    pub fn reset(&mut self) {
        if self.solved.is_none() {
            self.puzzle = self.start.clone();
            self.held = None;
            self.slide.clear();
        }
    }

    pub fn update(&mut self, assets: &mut Assets, scr: &Screen, dt: f64) {
        if let Some(m) = scr.mouse() {
            self.mouse = m;
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            let p = self.mouse;
            self.press(assets, p);
        }
        if is_key_pressed(KeyCode::Escape) && self.held.is_none() {
            self.ui.leave();
            self.outcome = Some(Outcome::Left);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
            self.press_enter(assets);
        }
        self.tick(assets, dt);
    }

    pub fn tick(&mut self, assets: &mut Assets, dt: f64) {
        self.ui.tick(dt);
        self.clock += dt;
        while self.clock >= STEP_SECONDS {
            self.clock -= STEP_SECONDS;
            if self.lid == 1 {
                self.ui.play(13, 3);
            }
            self.lid = (self.lid - 1).max(0);
            if !self.slide.is_empty() {
                self.slide_step += 1;
                if self.slide_step >= SLIDE_STEPS {
                    self.slide.clear();
                    self.check_solved();
                }
            } else if let (Some(w), Some(_)) = (self.wipe, self.solved) {
                let h = self.finished_size(assets).y;
                if w + WIPE_ROWS >= h {
                    self.wipe = None;
                    self.ui.stop(19);
                    self.ui.show_solved(assets);
                } else {
                    self.wipe = Some(w + WIPE_ROWS);
                }
            }
        }
    }

    fn finished_size(&self, assets: &mut Assets) -> Vec2 {
        let group = PICTURES + self.number as u16;
        self.ui.frame_size(assets, group, self.puzzle.pieces.len() as i16).unwrap_or(Vec2::ZERO)
    }

    pub fn draw(&mut self, assets: &mut Assets, scr: &Screen) {
        let group = PICTURES + self.number as u16;
        self.ui.draw_pic(assets, scr, BACKGROUND, vec2(0.0, BACKGROUND_Y));
        if self.lid > 0 {
            self.ui.draw_frame(assets, scr, LID, self.lid, LID_AT);
        }
        if self.puzzle.in_box > 0 {
            self.ui.draw_frame(assets, scr, DIGITS, self.puzzle.in_box as i16, DIGITS_AT);
        }
        let t = (self.slide_step as f32 / SLIDE_STEPS as f32).min(1.0);
        let finished = self.solved.filter(|_| self.wipe.is_none());
        match finished {
            Some(o) => self.ui.draw_frame(assets, scr, group, self.puzzle.pieces.len() as i16, vec2(o.0 as f32, o.1 as f32)),
            None => {
                // 3a4a:053f: pieces on the board in order, the held one follows the pointer
                for (i, p) in self.puzzle.pieces.iter().enumerate() {
                    if !p.placed || Some(i) == self.held || !p.inside() {
                        continue;
                    }
                    let at = match self.slide.iter().find(|s| s.0 == i) {
                        Some(&(_, from, to)) => from.lerp(to, t),
                        None => vec2(p.x as f32, p.y as f32),
                    };
                    self.ui.draw_frame(assets, scr, group, i as i16, at);
                }
                if let (Some(o), Some(rows)) = (self.solved, self.wipe) {
                    // 3a4a:09f3: the coloured machine is revealed from the top
                    if let Some(pic) = PuzzleUi::frame(assets, group, self.puzzle.pieces.len() as i16) {
                        if let Some(s) = assets.sprite(pic, &self.ui.palette) {
                            let src = Rect::new(0.0, 0.0, s.texture.width(), s.texture.height() * (rows / s.logical.y).min(1.0));
                            let at = scr.to_window(vec2(o.0 as f32, o.1 as f32));
                            draw_texture_ex(&s.texture, at.x, at.y, WHITE, DrawTextureParams {
                                dest_size: Some(vec2(s.logical.x, rows.min(s.logical.y)) * scr.scale),
                                source: Some(src),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        }
        if let Some(h) = self.held {
            let (x, y) = self.puzzle.held_at(h, self.mouse);
            self.ui.draw_frame(assets, scr, group, h as i16, vec2(x as f32, y as f32));
        }
        self.ui.draw_texts(assets, scr, Rect::new(BOARD.x - 9.0, BOARD.y - 4.0, BOARD.w + 8.0, BOARD.h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Jigsaw {
        let mut data = vec![0u8; 180];
        data[18 + 12] = 4;
        data[18 + 13] = 20;
        Jigsaw::parse(&data, &[(30, 55), (113, 14)]).unwrap()
    }

    #[test]
    fn pieces_snap_and_solve() {
        let mut j = sample();
        let mut rng = Rng::new(3);
        let a = j.take_from_box(&mut rng).unwrap();
        j.drop(a, 150, 50).unwrap();
        let b = j.take_from_box(&mut rng).unwrap();
        assert_ne!(a, b);
        assert_eq!(j.in_box, 0);
        // drop the other piece 6 px away from its place next to the first one
        let o = j.pieces[a].origin();
        let (x, y) = (o.0 + j.pieces[b].off.0 + 6, o.1 + j.pieces[b].off.1 - 6);
        j.drop(b, x, y).unwrap();
        assert_eq!(j.solved(), Some(o));
        assert_eq!(j.pieces[0].group, j.pieces[1].group);
    }

    #[test]
    fn far_pieces_do_not_snap() {
        let mut j = sample();
        j.drop(0, 100, 20).unwrap();
        j.drop(1, 180, 120).unwrap();
        assert_eq!(j.solved(), None);
        assert_ne!(j.pieces[0].group, j.pieces[1].group);
    }

    #[test]
    fn group_moves_together_and_stays_on_the_board() {
        let mut j = sample();
        j.drop(0, 150, 50).unwrap();
        let o = j.pieces[0].origin();
        j.drop(1, o.0 + 4, o.1 + 20).unwrap();
        // move piece 1 to the far right: the group is pushed back so piece 1 fits
        let moves = j.drop(1, 312 - 113, 60).unwrap();
        assert_eq!(moves.len(), 2);
        assert!(j.pieces.iter().all(|p| p.inside()));
        assert_eq!(j.pieces[0].origin(), j.pieces[1].origin());
    }

    /// Every puzzle of the game: the pieces fit the board when put together, and dropping
    /// them one by one next to each other solves it.
    #[test]
    fn every_puzzle_goes_together() {
        use tlc::{archive::Record, ResourceId, ResourceSet};
        let game = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../super-solvers-gizmos-gadgets");
        let Ok(res) = ResourceSet::open_dir(&game, "gizmo") else { return };
        let mut n = 0;
        while let Ok(rec) = res.get(ResourceId(PUZZLES + n)) {
            if rec.kind != b'F' {
                break;
            }
            let subs = res.get(ResourceId(PICTURES + n)).and_then(|r| r.group()).unwrap();
            let frames = Record::frame_indices(&subs);
            let sizes: Vec<(i32, i32)> = frames[..frames.len() - 1]
                .iter()
                .map(|&f| {
                    let img = tlc::lpx::Image::parse(&subs[f].data).unwrap();
                    (img.width as i32, img.height as i32)
                })
                .collect();
            let mut j = Jigsaw::parse(&rec.data, &sizes).unwrap();
            let origin = (BOARD.x as i32 + 1, BOARD.y as i32 + 1);
            for i in 0..j.pieces.len() {
                let p = &j.pieces[i];
                let (x, y) = (origin.0 + p.off.0 + 3, origin.1 + p.off.1 - 2);
                j.drop(i, x.min(312 - p.w), y.max(14)).unwrap_or_else(|| panic!("puzzle {n} piece {i} off the board"));
            }
            assert!(j.solved().is_some(), "puzzle {n} not solved");
            n += 1;
        }
        assert_eq!(n, 20);
    }

    #[test]
    fn off_board_drop_is_refused() {
        let mut j = sample();
        assert!(j.drop(0, 80, 50).is_none());
        assert!(!j.pieces[0].placed);
    }
}
