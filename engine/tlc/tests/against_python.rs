//! Cross-checks the Rust decoders against the Python reference extraction
//! (`extracted/raw/<id>_<type>.bin`). Skipped when the game files are absent.

use std::path::PathBuf;
use tlc::{Image, ResourceSet};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_record_matches_reference() {
    let game = root().join("super-solvers-gizmos-gadgets");
    let raw = root().join("extracted/raw");
    if !game.exists() || !raw.exists() {
        eprintln!("game files or reference extraction missing; skipped");
        return;
    }
    let set = ResourceSet::open_dir(&game, "gizmo").unwrap();
    let mut refs = std::collections::HashMap::new();
    for e in std::fs::read_dir(&raw).unwrap() {
        let name = e.unwrap().file_name().into_string().unwrap();
        let parts: Vec<&str> = name.trim_end_matches(".bin").split('_').collect();
        if parts.len() == 2 {
            refs.insert(parts[0].to_string(), name);
        }
    }
    let (mut checked, mut images) = (0, 0);
    for id in set.ids() {
        let rec = set.get(id).unwrap();
        if let Some(f) = refs.get(&id.to_string()) {
            assert_eq!(rec.data, std::fs::read(raw.join(f)).unwrap(), "resource {id}");
            checked += 1;
        }
        if rec.kind == b'G' {
            Image::parse(&rec.data).unwrap();
            images += 1;
        }
    }
    assert!(checked > 1800, "only {checked} compared");
    assert_eq!(images, 502);
}

#[test]
fn animation_definitions_parse() {
    let game = root().join("super-solvers-gizmos-gadgets");
    if !game.exists() {
        eprintln!("game files missing; skipped");
        return;
    }
    let set = ResourceSet::open_dir(&game, "gizmo").unwrap();
    let mut defs = 0;
    for id in set.ids() {
        let rec = set.get(id).unwrap();
        if rec.kind != b'A' && rec.kind != b'S' {
            continue;
        }
        if let Ok(def) = tlc::AnimDef::parse(&rec.data) {
            defs += 1;
            // every frame group is a group record and every step decodes to a known op
            assert_eq!(set.get(def.frames).unwrap().kind, 0x01, "{id}: frame group");
            for s in def.sequences.iter().flat_map(|q| &q.steps) {
                assert!(!matches!(s.decode(), tlc::Op::Unknown(_)), "{id}: {s:?}");
            }
        }
    }
    assert_eq!(defs, 25);
}

#[test]
fn fonts_parse() {
    let game = root().join("super-solvers-gizmos-gadgets");
    if !game.exists() {
        eprintln!("game files missing; skipped");
        return;
    }
    let set = ResourceSet::open_dir(&game, "gizmo").unwrap();
    for id in [0x0009u16, 0x000a] {
        let f = tlc::Font::parse(&set.get(tlc::ResourceId(id)).unwrap().data).unwrap();
        assert_eq!(f.height, 9, "font {id:04x}");
        assert!(f.glyph(b'A').is_some(), "font {id:04x} has letters");
    }
}

#[test]
fn warehouse_maps_parse() {
    let game = root().join("super-solvers-gizmos-gadgets");
    if !game.exists() {
        eprintln!("game files missing; skipped");
        return;
    }
    let set = ResourceSet::open_dir(&game, "gizmo").unwrap();
    let rooms: Vec<usize> = (0x347u16..=0x34f)
        .map(|id| tlc::Area::parse(&set.get(tlc::ResourceId(id)).unwrap().data).unwrap().rooms.len())
        .collect();
    assert_eq!(rooms, [8, 12, 16, 8, 12, 16, 8, 12, 16]);
}

#[test]
fn entity_scripts_parse() {
    let game = root().join("super-solvers-gizmos-gadgets");
    if !game.exists() {
        eprintln!("game files missing; skipped");
        return;
    }
    let set = ResourceSet::open_dir(&game, "gizmo").unwrap();
    for (script, frames, states) in [(0x1033u16, 94usize, 53usize), (0x1034, 116, 68), (0x103d, 65, 36), (0x1041, 72, 36)] {
        let e = tlc::Eseq::parse(&set.get(tlc::ResourceId(script)).unwrap().data).unwrap();
        assert_eq!((e.sizes.len(), e.states.len()), (frames, states), "{script:04x}");
    }
    // The frame sizes match the player sprite group.
    let e = tlc::Eseq::parse(&set.get(tlc::ResourceId(0x1033)).unwrap().data).unwrap();
    assert_eq!(e.sizes[0], (21, 31));
}

#[test]
fn warehouse_vents_and_trampolines() {
    let game = root().join("super-solvers-gizmos-gadgets");
    if !game.exists() {
        eprintln!("game files missing; skipped");
        return;
    }
    let set = ResourceSet::open_dir(&game, "gizmo").unwrap();
    let area = tlc::Area::parse(&set.get(tlc::ResourceId(0x347)).unwrap().data).unwrap();
    let vent = &area.rooms[1].animated[0];
    assert_eq!((vent.coll_flags, vent.sequence.as_slice(), vent.looped), (0x80, &[0i16, 1, 2, 3][..], true));
    assert_eq!((vent.coll.x, vent.coll.y), (250, 56));
    let area = tlc::Area::parse(&set.get(tlc::ResourceId(0x349)).unwrap().data).unwrap();
    let tramp = &area.rooms[2].animated[0];
    assert_eq!((tramp.coll_flags, tramp.looped, tramp.sequence.len()), (0x100, false, 6));
    let jump = area.rooms[2].left_jumps[0];
    assert_eq!((jump.level, jump.a, jump.b, jump.c, jump.e), (2, 12, 118, 15, 0));
}

#[test]
fn paddles_in_the_maps() {
    let game = root().join("super-solvers-gizmos-gadgets");
    if !game.exists() {
        eprintln!("game files missing; skipped");
        return;
    }
    let set = ResourceSet::open_dir(&game, "gizmo").unwrap();
    let a = tlc::Area::parse(&set.get(tlc::ResourceId(0x349)).unwrap().data).unwrap();
    // room 3 of map 0x349: two right-flinging (0x200, kind 21) and three left (0x400, kind 22)
    let paddles: Vec<(u16, i16, i16)> =
        a.rooms[3].animated.iter().filter(|o| o.coll_flags & 0x600 != 0).map(|o| (o.coll_flags, o.kind, o.coll.x)).collect();
    assert_eq!(paddles, [(0x200, 21, 201), (0x400, 22, 99), (0x400, 22, 163), (0x400, 22, 228), (0x200, 21, 249)]);
    assert!(a.rooms[3].animated.iter().all(|o| o.sprite.0 == 0x346 && !o.looped));
}

#[test]
fn collision_lists_name_objects_on_their_floor() {
    let game = root().join("super-solvers-gizmos-gadgets");
    if !game.exists() {
        eprintln!("game files missing; skipped");
        return;
    }
    let set = ResourceSet::open_dir(&game, "gizmo").unwrap();
    let (mut n, mut bad) = (0, Vec::new());
    for id in 0x347..=0x34f {
        let a = tlc::Area::parse(&set.get(tlc::ResourceId(id)).unwrap().data).unwrap();
        for (r, room) in a.rooms.iter().enumerate() {
            for (level, list) in room.collisions.iter().enumerate() {
                for &c in list {
                    n += 1;
                    let (flags, y) = match c {
                        tlc::area::CollRef::Static(i) => room.statics.get(i).map(|o| (o.coll_flags, o.coll.y)),
                        tlc::area::CollRef::Animated(i) => room.animated.get(i).map(|o| (o.coll_flags, o.coll.y)),
                    }
                    .unwrap_or((0, -1));
                    if flags == 0 || y < 0 {
                        bad.push((id, r, level, c, flags, y));
                    }
                }
            }
        }
    }
    eprintln!("{n} entries; bad: {bad:?}");
    assert!(n > 100 && bad.is_empty());
}
