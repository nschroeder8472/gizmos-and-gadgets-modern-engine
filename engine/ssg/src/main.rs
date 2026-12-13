//! Super Solvers: Gizmos & Gadgets, reimplemented engine.
//!
//! Milestone 1: a scene viewer. It loads the original data files, renders the full-screen
//! scenes with their exact palettes, swaps in HD art when a pack is present, and maps
//! the mouse to the original 320x200 coordinates.
//!
//! usage: ssg [game_dir] [hd_dir]
//!   game_dir  folder with gizmo00N.dat and ssg.exe (default: auto-detect)
//!   hd_dir    folder of upscaled PNGs (optional)
//! keys: Left/Right = scene, H = toggle HD, Esc = quit

mod assets;
mod screen;

use std::path::PathBuf;

use assets::{Assets, PicRef};
use macroquad::prelude::*;
use screen::Screen;

/// Full-screen pictures and the palettes the original code loads them with
/// (recovered from `push palette; push picture; call 0473:0399` sites).
const SCENES: &[(&str, u16, &[u16])] = &[
    ("City map", 0x1002, &[0x1004]),
    ("Blimp", 0x1009, &[0x100a]),
    ("Title / player select", 0x1029, &[0x102a]),
    ("Race pit", 0x1076, &[0x1077]),
    ("Puzzle: building 1", 0x1093, &[0x1094]),
    ("Puzzle: building 2", 0x1133, &[0x1134]),
    ("Puzzle: building 3", 0x119f, &[0x11a0]),
    ("Puzzle: building 4", 0x2021, &[0x2022]),
    ("Puzzle: building 5", 0x204a, &[0x204b]),
    ("Puzzle: building 6", 0x2084, &[0x2085]),
    ("Puzzle: building 7", 0x20b2, &[0x20b3]),
    ("Puzzle: building 8", 0x2119, &[0x211a]),
    ("Race track: ramp", 0x00df, &[0x00e0]),
    ("Race track: oval", 0x00e1, &[0x00e2]),
    ("Race track: figure eight", 0x00e3, &[0x00e4]),
];

fn find_dir(arg: Option<String>, candidates: &[&str], probe: &str) -> Option<PathBuf> {
    if let Some(a) = arg {
        return Some(PathBuf::from(a));
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf()));
    let bases: Vec<PathBuf> = [Some(PathBuf::from(".")), exe_dir].into_iter().flatten().collect();
    for base in &bases {
        for c in candidates {
            for up in ["", "..", "../..", "../../.."] {
                let p = base.join(up).join(c);
                if p.join(probe).exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Super Solvers: Gizmos & Gadgets".into(),
        window_width: 1280,
        window_height: 800,
        high_dpi: true,
        window_resizable: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut args = std::env::args().skip(1);
    let game_dir = find_dir(args.next(), &["super-solvers-gizmos-gadgets", "data", "."], "gizmo000.dat");
    let hd_dir = find_dir(args.next(), &["upscaled/seedvr2_x4", "hd"], "1002.png");

    let mut assets = match game_dir.ok_or_else(|| "game data not found (pass the folder with gizmo000.dat)".to_string())
        .and_then(|d| Assets::open(&d, hd_dir))
    {
        Ok(a) => a,
        Err(e) => loop {
            clear_background(BLACK);
            draw_text(&format!("Error: {e}"), 20.0, 40.0, 24.0, RED);
            if is_key_pressed(KeyCode::Escape) {
                return;
            }
            next_frame().await;
        },
    };

    // SSG_SHOT=<prefix>: render every scene once, save <prefix>_<n>.png, then exit (for testing)
    let shot = std::env::var("SSG_SHOT").ok();
    let mut frame = 0u32;
    let mut scene = 0usize;
    loop {
        if is_key_pressed(KeyCode::Escape) {
            break;
        }
        if is_key_pressed(KeyCode::Right) {
            scene = (scene + 1) % SCENES.len();
        }
        if is_key_pressed(KeyCode::Left) {
            scene = (scene + SCENES.len() - 1) % SCENES.len();
        }
        if is_key_pressed(KeyCode::H) && assets.has_hd() {
            assets.use_hd = !assets.use_hd;
        }

        let (name, pic, pal) = SCENES[scene];
        let palette = assets.palette(pal);
        let scr = Screen::fit();
        clear_background(BLACK);
        if let Some(s) = assets.sprite(PicRef::top(pic), &palette) {
            scr.draw(&s, vec2(0.0, 0.0));
        }

        let mouse = scr.mouse().map(|m| format!("({:.0}, {:.0})", m.x, m.y)).unwrap_or_default();
        let mode = if assets.use_hd { "HD" } else { "original" };
        let hud = format!("{name}  [{pic:04x}]  {mode}  {mouse}   <-/-> scene, H toggle HD, Esc quit");
        draw_rectangle(0.0, 0.0, screen_width(), 26.0, Color::new(0.0, 0.0, 0.0, 0.6));
        draw_text(&hud, 8.0, 19.0, 22.0, WHITE);
        if let Some(prefix) = &shot {
            frame += 1;
            if frame % 3 == 0 {
                get_screen_data().export_png(&format!("{prefix}_{scene:02}_{mode}.png"));
                if assets.use_hd && assets.has_hd() {
                    assets.use_hd = false;
                } else {
                    assets.use_hd = assets.has_hd();
                    scene += 1;
                    if scene == SCENES.len() {
                        break;
                    }
                }
            }
        }
        next_frame().await;
    }
}
