//! A level left by quitting, and taken up again when its building is chosen (`2b5a:01ea`
//! keeps it, `12e0:0820` restores it). The state is kept in the original's layout
//! (`save::LevelState`); words the engine does not model are carried over from the state
//! it resumed, if any.

use super::*;
use crate::save::{actor, LevelState};

const AREAS_PER_BUILDING: usize = 5;

/// Entity slots of the chimps (0 is the player, 1 the thrown banana).
const FIRST_CHIMP: usize = 2;
const ENTITIES: usize = 12;

impl Warehouse {
    /// In a level of a chosen building (not the Technology Center or a race).
    fn in_level(&self) -> bool {
        self.chosen && !self.in_tech() && !self.in_race() && self.area.is_some()
    }

    /// The exit dialog's "Yes" in a level (`12e0:09aa`): the level is kept for its building.
    pub fn suspend(&mut self) {
        if let Some(state) = self.in_level().then(|| self.snapshot()).flatten() {
            let building = self.level / AREAS_PER_BUILDING;
            self.levels[building] = Some(state);
        }
    }

    /// The level is over (its race begins, `2fcb:0640`): nothing left to resume.
    pub(super) fn level_finished(&mut self) {
        self.levels[self.level / AREAS_PER_BUILDING] = None;
        self.resumed = None;
    }

    fn snapshot(&self) -> Option<LevelState> {
        let area = self.area.as_ref()?;
        let mut s = self.resumed.clone().unwrap_or_default();
        let room = self.station_return.unwrap_or(self.room);
        s.words[1] = self.bananas_left as i16;
        s.words[2] = if self.station_return.is_some() || self.resumed.is_none() { room as i16 } else { s.words[2] };
        s.words[3] = self.parts_needed() as i16;
        s.words[4] = self.parts_on_vehicle as i16;
        s.words[5] = self.vehicle_bonus as i16;
        s.words[6] = self.paint.map_or(-1, |p| p as i16);
        s.words[7] = self.left_station as i16;
        s.words[8] = self.door_used as i16;

        // 153f:0385: who carries each part, and its flags
        s.parts = vec![(-1, 0); 150];
        for (i, &flags) in self.part_flags.iter().enumerate().take(150) {
            s.parts[i].1 = flags;
        }
        for &p in &self.parts {
            if let Some(e) = s.parts.get_mut(p as usize) {
                e.0 = 0;
            }
        }
        for &(p, c) in &self.chimp_parts {
            if let Some(e) = s.parts.get_mut(p as usize).filter(|_| c < ENTITIES - FIRST_CHIMP) {
                e.0 = (FIRST_CHIMP + c) as i16;
            }
        }

        // 1622:0fb3: the puzzle doors, then the packages, room by room
        s.doors = area.rooms.iter().flat_map(|r| r.statics.iter().filter(|o| o.kind == 7 || o.kind == 9).map(|o| o.kind as u8)).collect();
        s.doors.resize(150, 0);
        s.items.clear();
        for packages in &self.packages {
            s.items.push(packages.len() as i16);
            for k in packages {
                s.items.extend([k.x as i16, k.floor as i16, k.part as i16]);
            }
        }
        if s.items.len() > 200 {
            return None;
        }
        s.items.resize(200, 0);

        // 1834:0b5e: the entities
        let mut actors = std::mem::take(&mut s.actors);
        actors.resize(ENTITIES, [0; actor::WORDS]);
        let fill = |a: &mut [i16; actor::WORDS], x: i32, y: i32, state: usize, room: usize, floor: i32| {
            a[actor::X] = x as i16;
            a[actor::Y] = y as i16;
            a[actor::STATE] = state as i16;
            a[actor::PREV_STATE] = state as i16;
            a[actor::ROOM] = room as i16;
            a[actor::PREV_ROOM] = room as i16;
            a[actor::FLOOR] = floor as i16;
            a[actor::RELOAD_STATE_0] = -1;
            a[actor::RELOAD_STATE_1] = -1;
            a[actor::DISABLED] = 0;
            a[actor::PROCESS] = 1;
            a[actor::COLLIDE] = 1;
            a[actor::W13] = -1;
        };
        let p = self.player.as_ref()?;
        if self.station_return.is_some() {
            // back out of the room's green pipe
            fill(&mut actors[0], 0, 0, st::PIPE_DOWN, room, 0);
        } else {
            fill(&mut actors[0], p.x, p.y, p.state, room, p.floor);
            actors[0][actor::STEP] = p.step_index() as i16;
            actors[0][actor::COLLIDE] = p.collides as i16;
            actors[0][actor::SAFE] = self.safe_frames.min(i16::MAX as u32) as i16;
        }
        actors[1][actor::DISABLED] = 1;
        for (i, a) in actors.iter_mut().enumerate().skip(FIRST_CHIMP) {
            match self.chimps.get(i - FIRST_CHIMP) {
                Some(c) => {
                    fill(a, c.e.x, c.e.y, c.e.state, c.room, c.e.floor);
                    a[actor::STEP] = c.e.step_index() as i16;
                    a[actor::TIMER] = c.door_timer.clamp(-1, i16::MAX as i32) as i16;
                    a[actor::COLLIDE] = c.e.collides as i16;
                }
                None => a[actor::DISABLED] = 1,
            }
        }
        s.actors = actors;
        Some(s)
    }

    /// Takes up a kept level: the level has just been set up afresh.
    pub(super) fn resume(&mut self, assets: &mut Assets, s: &LevelState) {
        let Some(area) = self.area.clone() else { return };
        self.bananas_left = s.words[1].max(0) as u32;
        self.parts_on_vehicle = s.words[4].max(0) as u32;
        self.vehicle_bonus = s.words[5] != 0;
        self.paint = (s.words[6] >= 0).then_some(s.words[6] as u16);
        self.left_station = s.words[7] != 0;
        self.door_used = s.words[8] != 0;

        // 153f:03c9: the parts, carried in definition order
        self.parts.clear();
        self.chimp_parts.clear();
        for (i, &(holder, flags)) in s.parts.iter().enumerate().take(self.part_flags.len()) {
            self.part_flags[i] = flags;
            match holder {
                0 => self.parts.push(i as u16),
                h if h >= FIRST_CHIMP as i16 => {
                    if h as usize - FIRST_CHIMP < self.chimps.len() {
                        self.chimp_parts.push((i as u16, h as usize - FIRST_CHIMP));
                    }
                }
                _ => {}
            }
        }
        let items = self.status_items();
        self.status.reset(&items);

        // 1622:10e7: puzzle doors and packages
        let mut doors = s.doors.iter();
        for (r, room) in area.rooms.iter().enumerate() {
            for (d, o) in room.statics.iter().enumerate() {
                if (o.kind == 7 || o.kind == 9) && doors.next() == Some(&9) {
                    self.open_door(r, d);
                }
            }
        }
        let mut items = s.items.iter().copied();
        for (r, room) in area.rooms.iter().enumerate() {
            let g = ViewKind::of(room).grid();
            let n = items.next().unwrap_or(0).max(0);
            let list = &mut self.packages[r];
            list.clear();
            for _ in 0..n {
                let (Some(x), Some(floor), Some(part)) = (items.next(), items.next(), items.next()) else { break };
                let floor = if g.rows == 3 && floor > 2 { floor - 3 } else { floor } as i32;
                list.push(Package { x: x as i32, y: g.y0 + floor * g.row_h, w: g.w, h: g.h, floor, part: part as u16 });
            }
        }
        self.banana_packages = self.packages.iter().flatten().filter(|k| k.part == BANANAS).count();

        // 1834:0b95: the entities
        let floor_of = |kind: ViewKind, a: &[i16; actor::WORDS]| {
            let f = a[actor::FLOOR] as i32;
            if kind == ViewKind::Large && f > 2 { f - 3 } else { f }.max(0)
        };
        if let Some(a) = s.actors.first() {
            let room = a[actor::ROOM].max(0) as usize;
            if room < self.room_count() {
                self.room = room;
                self.room_changed(assets);
            }
            self.spawn_player();
            if a[actor::STATE] as usize != st::PIPE_DOWN {
                self.resume_player(a, floor_of);
            }
        }
        let level = self.level;
        let mut chimps = std::mem::take(&mut self.chimps);
        for (c, a) in chimps.iter_mut().zip(s.actors.iter().skip(FIRST_CHIMP)) {
            if a[actor::DISABLED] != 0 {
                continue;
            }
            let room = a[actor::ROOM].max(0) as usize;
            let Some(kind) = area.rooms.get(room).map(ViewKind::of) else { continue };
            let Some(view) = Self::entity_view(&self.chimp_views, kind) else { continue };
            c.e.script = view.script.clone();
            c.room = room;
            c.e.floor = floor_of(kind, a);
            c.e.x = a[actor::X] as i32;
            c.e.y = a[actor::Y] as i32;
            c.e.y_set = false;
            c.target = None;
            c.pending = None;
            c.wall = 0;
            c.using = None;
            c.found = None;
            c.last_vent = None;
            c.door_timer = a[actor::TIMER] as i32;
            // 1834:0b95: the chimp goes on in its saved state, from its saved step. What the
            // state needs (a door's room, a hole, a package) is found again as on entering it.
            let state = a[actor::STATE].max(0) as usize;
            let usable = c.e.script.states.get(state).is_some_and(|s| !matches!(s.ops.as_slice(), [tlc::eseq::EOp::Cmd { cmd: tlc::eseq::cmd::END, .. }]));
            if usable {
                let room_ref = &area.rooms[room];
                let no_packages = Vec::new();
                let packages = self.packages.get(room).unwrap_or(&no_packages);
                let touch = Self::touches(room_ref, packages, &c.e);
                chimp_enter(c, room_ref, kind, state, &touch, packages);
                c.e.resume_at(a[actor::STEP].max(0) as usize);
            } else {
                c.e.set(if c.e.x > 160 { chimp::WALK_L } else { chimp::WALK_R });
            }
            c.e.collides = a[actor::COLLIDE] != 0;
            if chimp::on_floor(c.e.state) {
                c.e.y = Self::chimp_y(level, kind, c.e.floor);
            }
        }
        self.chimps = chimps;
        self.resumed = Some(s.clone());
    }
}

impl Warehouse {
    /// Test hook (`SSG_SUSPEND`): quits the level through a saved record and chooses the
    /// building again, from a freshly set up level.
    pub fn suspend_and_resume(&mut self, assets: &mut Assets) {
        let (level, building) = (self.level, self.level / AREAS_PER_BUILDING);
        self.chosen = true;
        self.trace_chimps("suspend");
        self.suspend();
        let mut d = crate::save::fresh_record(0);
        self.to_save(0, Vec::new()).write(&mut d);
        let Some(g) = crate::save::SaveGame::parse(&d, &[]) else { return };
        let other = if level % AREAS_PER_BUILDING == 0 { level + 1 } else { level - 1 };
        self.set(assets, other, 0);
        self.restore(&g);
        self.best[building] = (level % AREAS_PER_BUILDING) as i8 - 1;
        self.open_tech(assets);
        self.choose_building(assets, building);
        self.trace_chimps("resume");
    }

    /// `1834:0b95` for the player: it goes on in its saved state from its saved step, with
    /// what the state needs (a door, hole, vent or trampoline, the package) found again as
    /// on entering it; a state its script lacks or leaves empty leaves it standing.
    fn resume_player(&mut self, a: &[i16; actor::WORDS], floor_of: impl Fn(ViewKind, &[i16; actor::WORDS]) -> i32) {
        let (Some(room), Some(kind)) = (self.current().cloned(), self.view().map(|v| v.kind)) else { return };
        let Some(mut p) = self.player.take() else { return };
        p.floor = floor_of(kind, a);
        p.x = a[actor::X] as i32;
        p.y = a[actor::Y] as i32;
        p.y_set = false;
        let state = a[actor::STATE].max(0) as usize;
        let usable = p.script.states.get(state).is_some_and(|s| !matches!(s.ops.as_slice(), [tlc::eseq::EOp::Cmd { cmd: tlc::eseq::cmd::END, .. }]));
        if usable {
            let mut touch = self.player_touches(&room, &p);
            if (st::VENT_L..=67).contains(&state) && !matches!(touch.object, Some(CollRef::Animated(_))) {
                // up in the air over a vent, trampoline or paddle: the one below
                let cx = p.center_x();
                touch.object = room
                    .animated
                    .iter()
                    .position(|o| o.coll_flags & 0x780 != 0 && (o.coll.x as i32) <= cx && cx < (o.coll.x + o.coll.w) as i32)
                    .map(CollRef::Animated);
            }
            self.player_enter(&room, kind, &mut p, state, &touch);
            p.resume_at(a[actor::STEP].max(0) as usize);
        } else {
            p.set(if state % 2 == 0 { st::FACE_L } else { st::FACE_R });
        }
        p.collides = a[actor::COLLIDE] != 0;
        if p.is_standing() {
            p.y = kind.floor_y(p.floor);
        }
        self.safe_frames = a[actor::SAFE].max(0) as u32;
        self.player = Some(p);
    }

    /// With SSG_TRACE_STATES: each chimp's room, state, step, place and door timer.
    fn trace_chimps(&self, when: &str) {
        if std::env::var_os("SSG_TRACE_STATES").is_none() {
            return;
        }
        if let Some(p) = self.player.as_ref() {
            eprintln!(
                "{when} player: room {} state {} step {} x {} y {} floor {} collides {} safe {}",
                self.room, p.state, p.step_index(), p.x, p.y, p.floor, p.collides, self.safe_frames
            );
        }
        for (i, c) in self.chimps.iter().enumerate() {
            let carries: Vec<u16> = self.chimp_parts.iter().filter(|&&(_, o)| o == i).map(|&(p, _)| p).collect();
            eprintln!(
                "{when} chimp {i}: room {} state {} step {} x {} y {} floor {} timer {} carries {:?}",
                c.room, c.e.state, c.e.step_index(), c.e.x, c.e.y, c.e.floor, c.door_timer, carries
            );
        }
    }
}
