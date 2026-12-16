//! Warehouse entities: `Player` runs an entity script (tlc::Eseq) for the player, the
//! chimps and the bananas; for the player it also picks script states from the keys.
//!
//! The scripts come from the game data. The player's next state for the keys and what it
//! touches comes from the original's state tables (`player_table.rs`).

use std::rc::Rc;

use tlc::eseq::{cmd, EOp, Eseq};

/// Script state numbers, the same in the three-floor and six-floor scripts.
#[allow(dead_code)]
pub mod st {
    pub const FORWARD: usize = 0;
    pub const IMPATIENT: usize = 1;
    pub const WALK_L: usize = 2;
    pub const WALK_R: usize = 3;
    pub const RUN_L: usize = 4;
    pub const RUN_R: usize = 5;
    pub const FACE_L: usize = 6;
    pub const FACE_R: usize = 7;
    pub const STOP_L: usize = 8;
    pub const STOP_R: usize = 9;
    pub const TURN_TO_R: usize = 10;
    pub const TURN_TO_L: usize = 11;
    pub const JUMP_L: usize = 12;
    pub const JUMP_L_FAR: usize = 13;
    pub const JUMP_L_FAR_ONTO: usize = 14;
    pub const JUMP_L_ONTO: usize = 15;
    pub const JUMP_R: usize = 16;
    pub const JUMP_R_FAR: usize = 17;
    pub const JUMP_R_FAR_ONTO: usize = 18;
    pub const JUMP_R_ONTO: usize = 19;
    pub const LAND_L: usize = 20;
    pub const LAND_R: usize = 21;
    pub const THROW_L: usize = 22;
    pub const THROW_R: usize = 23;
    pub const THROW_L_FAR: usize = 24;
    pub const THROW_R_FAR: usize = 25;
    pub const CROUCH_L: usize = 26;
    pub const CROUCH_R: usize = 27;
    pub const CROUCHED_L: usize = 28;
    pub const CROUCHED_R: usize = 29;
    pub const UNCROUCH_L: usize = 30;
    pub const UNCROUCH_R: usize = 31;
    pub const INTO_OPEN_DOOR: usize = 32;
    pub const OUT_OF_OPEN_DOOR: usize = 33;
    pub const INTO_CLOSED_DOOR: usize = 34;
    pub const OUT_OF_CLOSED_DOOR: usize = 35;
    pub const FALL_L: usize = 36;
    pub const FALL_R: usize = 37;
    pub const FALL_OUT_L: usize = 38;
    pub const FALL_OUT_R: usize = 39;
    pub const FALL_IN_L: usize = 40;
    pub const FALL_IN_R: usize = 41;
    pub const DOOR_L: usize = 42;
    pub const DOOR_R: usize = 43;
    pub const FROM_DOOR_L: usize = 44;
    pub const FROM_DOOR_R: usize = 45;
    pub const PICK_UP_L: usize = 46;
    pub const PICK_UP_R: usize = 47;
    pub const HIT_L: usize = 48;
    pub const HIT_R: usize = 49;
    pub const PIPE_UP: usize = 52;
    pub const PIPE_DOWN: usize = 53;
    pub const VENT_L: usize = 54;
    pub const VENT_R: usize = 55;
    // 56 and 57 (trampoline bounce) are reached from 14, 15, 18 and 19 by the scripts.
    /// Landing from a jump next to a trampoline: bounced up two floors.
    pub const TRAMPOLINE_LAND_L: usize = 58;
    /// Running onto a paddle at its low end: flung up one floor.
    pub const PADDLE_UP_L: usize = 60;
    pub const PADDLE_UP_R: usize = 61;
    /// Walking or standing on a paddle: it tips and the player hops off on the same floor.
    pub const PADDLE_HOP_L: usize = 62;
    pub const PADDLE_HOP_R: usize = 63;
    /// Landing from a jump on a paddle: flung up one floor, or a hop.
    pub const PADDLE_LAND_UP_L: usize = 64;
    pub const PADDLE_LAND_UP_R: usize = 65;
    pub const PADDLE_LAND_HOP_L: usize = 66;
    pub const PADDLE_LAND_HOP_R: usize = 67;
}

/// Game frames standing still before the impatient animation (about 8 seconds).
pub const IMPATIENT_FRAMES: u32 = 8 * 36;

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub run: bool,
    pub jump: bool,
    pub throw: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The script asked to leave the room (door, hole, pipe or puzzle door).
    Transition,
    /// The script set off the animation of the object in use.
    AnimateObject,
    /// Throw a banana: banana script state, x offset from the thrower.
    Throw { state: usize, dx: i32 },
    /// The banana is done (landed or caught).
    BananaGone,
    /// Take the package being picked up (PICK_UP).
    PickUp,
    /// Drop the part being carried (DROP_PART, chimps).
    DropPart,
    /// Knocked over by a chimp (HIT_BY_CHIMP, `18f5:0180`): it takes a part.
    HitByChimp,
    /// A new player hint (HINT): its id, or -1 for the warehouse's moving hint.
    Hint(i16),
}

pub struct Player {
    pub script: Rc<Eseq>,
    pub x: i32,
    pub y: i32,
    pub state: usize,
    pc: usize,
    pub wait: i32,
    /// Current frame: index into the sprite group, drawing offset below `y`, mirrored.
    pub frame: Option<(usize, i32, bool)>,
    pub hidden: bool,
    /// The entity is in the room on screen: only then do its sound commands play
    /// (`1834:049b`).
    pub audible: bool,
    idle: u32,
    /// Horizontal move of the last script step, undone when it runs into a wall.
    pub last_dx: i32,
    /// Centre of the hole being fallen through, for the align commands.
    pub hole_cx: Option<i32>,
    /// Floor index; MOVE_DY's second argument changes it (often before the pixels move).
    pub floor: i32,
    /// Set by SET_Y: the warehouse works the floor out from y again.
    pub y_set: bool,
    /// Set by the warehouse: a hole lies at `hole_cx` on the current floor (GOTO_IF_HOLE).
    pub hole_below: bool,
    /// Collision x of the vent or trampoline in use (ALIGN_OBJECT).
    pub object_x: Option<i32>,
    /// Picture y of that object (ALIGN_OBJECT's second argument counts from it).
    pub object_y: Option<i32>,
    pub events: Vec<Event>,
    /// Whether the entity can collide with others (SET_COLLISION).
    pub collides: bool,
    loop_start: usize,
    loop_left: u32,
}

/// Times a LOOP_BEGIN..LOOP block runs (the original count is not decoded yet).
const LOOP_TIMES: u32 = 3;

impl Player {
    pub fn new(script: Rc<Eseq>, x: i32, y: i32, state: usize) -> Self {
        let mut p = Player {
            script,
            x,
            y,
            state: 0,
            pc: 0,
            wait: 0,
            frame: None,
            hidden: false,
            audible: true,
            idle: 0,
            last_dx: 0,
            hole_cx: None,
            floor: 0,
            y_set: true,
            hole_below: false,
            object_x: None,
            object_y: None,
            events: Vec::new(),
            collides: true,
            loop_start: 0,
            loop_left: 0,
        };
        p.set(state);
        p
    }

    pub fn set(&mut self, state: usize) {
        if std::env::var_os("SSG_TRACE_STATES").is_some() {
            eprintln!("state {} -> {state} at x {} y {}", self.state, self.x, self.y);
        }
        self.state = state;
        self.pc = 0;
        self.wait = 0;
        self.idle = 0;
        self.hidden = false;
    }

    /// The script step within the state (entity word 0x11).
    pub fn step_index(&self) -> usize {
        self.pc
    }

    /// Continues the current state from step `pc` (a level taken up again, `1834:0b95`).
    pub fn resume_at(&mut self, pc: usize) {
        let len = self.script.states.get(self.state).map_or(0, |s| s.ops.len());
        self.pc = pc.min(len.saturating_sub(1));
        self.wait = 0;
    }

    pub fn facing_left(&self) -> bool {
        self.script.states.get(self.state).map(|s| s.direction < 0).unwrap_or(false)
    }

    pub fn width(&self) -> i32 {
        self.frame.map(|(f, _, _)| self.script.size(f).0).unwrap_or(0)
    }

    /// Top and bottom (exclusive) of the current frame, drawn `dy` below the position.
    pub fn frame_span_y(&self) -> (i32, i32) {
        self.frame.map_or((self.y, self.y), |(f, dy, _)| (self.y + dy, self.y + dy + self.script.size(f).1))
    }

    /// Horizontal centre of the current frame.
    pub fn center_x(&self) -> i32 {
        self.x + self.width() / 2
    }

    pub fn is_walking(&self) -> bool {
        (st::WALK_L..=st::RUN_R).contains(&self.state)
    }

    pub fn is_jumping(&self) -> bool {
        (st::JUMP_L..=19).contains(&self.state)
    }

    pub fn is_hit(&self) -> bool {
        (st::HIT_L..=51).contains(&self.state)
    }

    /// States where the player stands on the floor and keys are read.
    pub fn is_standing(&self) -> bool {
        matches!(self.state, st::FORWARD | st::IMPATIENT | st::FACE_L | st::FACE_R | st::LAND_L | st::LAND_R)
    }

    /// Runs the script for one game frame; events go to `self.events`.
    pub fn step(&mut self) {
        self.last_dx = 0;
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        let script = self.script.clone();
        for _ in 0..64 {
            let Some(state) = script.states.get(self.state) else { return };
            let Some(&op) = state.ops.get(self.pc) else { return };
            match op {
                EOp::Frame { frame, dx, dy, flags } => {
                    self.x += dx as i32;
                    self.last_dx = dx as i32;
                    self.frame = Some((frame as usize, dy as i32, flags & 2 != 0));
                    self.pc += 1;
                    self.wait = state.speed.max(1) as i32 - 1;
                    return;
                }
                EOp::Cmd { cmd, a, b } => match cmd {
                    cmd::RESTART => self.pc = 0,
                    cmd::GOTO => self.pc = a.max(0) as usize,
                    cmd::CHANGE_STATE => {
                        let idle = self.idle;
                        self.set(a.max(0) as usize);
                        self.idle = idle;
                    }
                    cmd::HIDE => {
                        self.hidden = true;
                        self.pc += 1;
                    }
                    cmd::TRANSITION => {
                        self.pc += 1;
                        self.events.push(Event::Transition);
                        return;
                    }
                    cmd::ANIMATE_OBJECT => {
                        self.events.push(Event::AnimateObject);
                        self.pc += 1;
                    }
                    cmd::ALIGN_OBJECT => {
                        if let (Some(ox), false) = (self.object_x, a == i16::MIN) {
                            self.x = ox + a as i32;
                        }
                        if let (Some(oy), false) = (self.object_y, b == i16::MIN) {
                            self.y = oy + b as i32;
                        }
                        self.pc += 1;
                    }
                    cmd::GOTO_IF_HOLE => {
                        self.pc = if self.hole_below { a.max(0) as usize } else { self.pc + 1 };
                    }
                    cmd::MOVE_DX => {
                        self.x += a as i32;
                        self.pc += 1;
                    }
                    cmd::MOVE_DY => {
                        self.y += a as i32;
                        self.floor += b as i32;
                        self.pc += 1;
                    }
                    cmd::SET_X => {
                        self.x = a as i32;
                        self.pc += 1;
                    }
                    cmd::SET_Y => {
                        self.y = a as i32;
                        self.y_set = true;
                        self.pc += 1;
                    }
                    cmd::SET_X_RIGHT => {
                        self.x = 320 - script.size(a.max(0) as usize).0 - 4;
                        self.pc += 1;
                    }
                    cmd::ALIGN_HOLE_LEFT | cmd::ALIGN_HOLE_RIGHT => {
                        if let Some(cx) = self.hole_cx {
                            self.x = cx - self.width() / 2;
                        }
                        self.pc += 1;
                    }
                    cmd::THROW_BANANA => {
                        self.events.push(Event::Throw { state: a.max(0) as usize, dx: b as i32 });
                        self.pc += 1;
                    }
                    cmd::BANANA_LANDED | cmd::BANANA_EATEN => {
                        self.events.push(Event::BananaGone);
                        self.pc += 1;
                    }
                    cmd::PICK_UP => {
                        self.events.push(Event::PickUp);
                        self.pc += 1;
                    }
                    cmd::HIT_BY_CHIMP => {
                        self.events.push(Event::HitByChimp);
                        self.pc += 1;
                    }
                    cmd::DROP_PART => {
                        self.events.push(Event::DropPart);
                        self.pc += 1;
                    }
                    cmd::SET_COLLISION => {
                        self.collides = a != 0;
                        self.pc += 1;
                    }
                    cmd::LOOP_BEGIN => {
                        self.pc += 1;
                        self.loop_start = self.pc;
                        self.loop_left = LOOP_TIMES - 1;
                    }
                    cmd::LOOP => {
                        if self.loop_left > 0 {
                            self.loop_left -= 1;
                            self.pc = self.loop_start;
                        } else {
                            self.pc += 1;
                        }
                    }
                    cmd::SOUND => {
                        // 1834:04a7: sound a of the room's group unless it is playing; b's high
                        // byte loops it, its low byte is the priority
                        if self.audible && !crate::sound::scene_playing(a.max(0) as usize) {
                            crate::sound::scene_play(a.max(0) as usize, b >> 8 != 0, b as u8);
                        }
                        self.pc += 1;
                    }
                    cmd::STOP_SOUND => {
                        if self.audible {
                            crate::sound::scene_stop(a.max(0) as usize);
                        }
                        self.pc += 1;
                    }
                    cmd::HINT => {
                        self.events.push(Event::Hint(a));
                        self.pc += 1;
                    }
                    cmd::END => return,
                    // Items and chimps are not handled yet.
                    _ => self.pc += 1,
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tlc::eseq::EState;

    fn frame(frame: u16, dx: i16) -> EOp {
        EOp::Frame { frame, dx, dy: 0, flags: 0 }
    }

    fn script() -> Rc<Eseq> {
        let c = |cmd, a| EOp::Cmd { cmd, a, b: 0 };
        let mut states = vec![EState { speed: 2, direction: 0, ops: vec![frame(0, 0), c(cmd::RESTART, 0)] }; 10];
        // Walk right: two steps, then loop back to the second one.
        states[st::WALK_R] = EState { speed: 2, direction: 2, ops: vec![frame(1, 3), frame(2, 5), c(cmd::GOTO, 1)] };
        states[st::STOP_L] = EState { speed: 1, direction: -1, ops: vec![frame(3, 0), c(cmd::CHANGE_STATE, st::FACE_L as i16)] };
        Rc::new(Eseq { sizes: vec![(10, 20); 4], states })
    }

    #[test]
    fn frames_move_and_wait_for_the_state_speed() {
        let mut p = Player::new(script(), 100, 50, st::WALK_R);
        p.step();
        assert_eq!((p.x, p.frame.map(|f| f.0)), (103, Some(1)));
        p.step(); // speed 2: the second game frame only waits
        assert_eq!(p.x, 103);
        p.step();
        p.step();
        p.step(); // GOTO 1 repeats the second step
        assert_eq!((p.x, p.frame.map(|f| f.0)), (113, Some(2)));
    }

    #[test]
    fn change_state_switches_scripts() {
        let mut p = Player::new(script(), 0, 0, st::STOP_L);
        p.step();
        p.step();
        assert_eq!(p.state, st::FACE_L);
    }

    #[test]
    fn loops_repeat_their_block() {
        let c = |cmd, a| EOp::Cmd { cmd, a, b: 0 };
        let states = vec![EState {
            speed: 1,
            direction: 0,
            ops: vec![c(cmd::LOOP_BEGIN, 0), frame(0, 1), c(cmd::LOOP, 0), c(cmd::END, 0)],
        }];
        let mut p = Player::new(Rc::new(Eseq { sizes: vec![(1, 1)], states }), 0, 0, 0);
        for _ in 0..10 {
            p.step();
        }
        assert_eq!(p.x, LOOP_TIMES as i32);
    }

    #[test]
    fn throwing_reports_the_banana() {
        let c = |cmd, a, b| EOp::Cmd { cmd, a, b };
        let states = vec![EState { speed: 1, direction: -1, ops: vec![c(cmd::THROW_BANANA, 2, 10), frame(0, 0)] }];
        let mut p = Player::new(Rc::new(Eseq { sizes: vec![(1, 1)], states }), 0, 0, 0);
        p.step();
        assert_eq!(p.events, [Event::Throw { state: 2, dx: 10 }]);
    }
}
