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
