//! Super Solvers: Gizmos & Gadgets, reimplemented engine.
//!
//! Plays the opening sequence (animated, from the original scripts), then a scene viewer.
//! It loads the original data files, renders with the exact palettes, swaps in HD art when
//! a pack is present, and maps the mouse to the original 320x200 coordinates.
//!
//! usage: ssg [game_dir] [hd_dir]
//!   game_dir  folder with gizmo00N.dat and ssg.exe (default: auto-detect)
//!   hd_dir    folder of upscaled PNGs (optional)
//! keys: Enter/click = next intro page, Space/Esc = skip intro, Left/Right = scene, I = replay intro,
//!       H = toggle HD, Esc = quit
//!
//! Testing hooks: SSG_SHOT=<prefix> saves every viewer scene and exits;
//! SSG_SHOT_INTRO=<prefix> saves the intro every half second and exits when it ends;
//! SSG_SHOT_SIGNIN=<prefix> saves the sign-in screen with a typed name and exits;
//! SSG_SHOT_ROOMS=<prefix> saves every warehouse room of every level and exits;
//! SSG_PALETTE_LOG=<file.json> records every (picture, palette) pair drawn, written on exit.

mod anim;
mod assets;
mod exe;
mod intro;
mod players;
mod screen;
mod signin;
mod text;
mod warehouse;

use std::path::PathBuf;

use assets::{Assets, PicRef};
use intro::Intro;
use signin::{Outcome, SignIn};
use warehouse::Warehouse;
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

    let palette_log = std::env::var("SSG_PALETTE_LOG").ok().map(PathBuf::from);
    if palette_log.is_some() {
        assets.palette_log = Some(Default::default());
    }
    let shot = std::env::var("SSG_SHOT").ok();
    let intro_shot = std::env::var("SSG_SHOT_INTRO").ok();
    let signin_shot = std::env::var("SSG_SHOT_SIGNIN").ok();
    let mut intro = (shot.is_none() && signin_shot.is_none()).then(|| Intro::new(&mut assets));
    let mut signin: Option<SignIn> = signin_shot.is_some().then(|| SignIn::new(&mut assets));
    let mut player: Option<String> = None;
    let rooms_shot = std::env::var("SSG_SHOT_ROOMS").ok();
    let mut warehouse: Option<Warehouse> = None;
    if rooms_shot.is_some() {
        intro = None;
        warehouse = Some(Warehouse::new(&mut assets, 0, 0));
    }
    let (mut frame, mut shot_clock, mut shot_n) = (0u32, 0.0f32, 0u32);
    let mut scene = 0usize;
    loop {
        if is_key_pressed(KeyCode::H) && assets.has_hd() {
            assets.use_hd = !assets.use_hd;
        }
        let scr = Screen::fit();
        clear_background(BLACK);
        let mode = if assets.use_hd { "HD" } else { "original" };

        if let Some(it) = intro.as_mut() {
            if is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Escape) {
                it.skip();
            } else if is_key_pressed(KeyCode::Enter) || is_mouse_button_pressed(MouseButton::Left) {
                it.advance();
            }
            // fixed step when recording so frames are reproducible
            let dt = if intro_shot.is_some() { 1.0 / 60.0 } else { get_frame_time().min(0.1) };
            // recording does not wait 30 s on each page
            if intro_shot.is_some() && it.key_wait_frames().is_some_and(|f| f > 80) {
                it.advance();
            }
            it.update(&mut assets, dt);
            it.draw(&mut assets, &scr);
            if let Some(prefix) = &intro_shot {
                shot_clock += dt;
                if shot_clock >= 0.5 {
                    shot_clock -= 0.5;
                    get_screen_data().export_png(&format!("{prefix}_{shot_n:03}_p{}.png", it.part()));
                    shot_n += 1;
                }
            }
            if it.done {
                if intro_shot.is_some() {
                    break;
                }
                intro = None;
                signin = Some(SignIn::new(&mut assets));
            }
            next_frame().await;
            continue;
        }

        if let Some(si) = signin.as_mut() {
            si.update(&scr);
            si.draw(&mut assets, &scr);
            if let Some(prefix) = &signin_shot {
                frame += 1;
                if frame == 5 {
                    si.type_text("Ada Lovelace");
                }
                if frame == 10 {
                    get_screen_data().export_png(&format!("{prefix}_{mode}.png"));
                    break;
                }
            }
            match si.outcome.take() {
                Some(Outcome::Start(p)) => {
                    player = Some(p.name);
                    signin = None;
                    warehouse = Some(Warehouse::new(&mut assets, 0, 1));
                }
                Some(Outcome::Quit) => break,
                None => {}
            }
            next_frame().await;
            continue;
        }

        if let Some(wh) = warehouse.as_mut() {
            let (mut level, mut room) = (wh.level, wh.room);
            if is_key_pressed(KeyCode::Right) {
                room += 1;
            }
            if is_key_pressed(KeyCode::Left) {
                room = room.saturating_sub(1);
            }
            if is_key_pressed(KeyCode::Up) {
                level = (level + 1).min(warehouse::AREA_IDS.len() - 1);
            }
            if is_key_pressed(KeyCode::Down) {
                level = level.saturating_sub(1);
            }
            if (level, room) != (wh.level, wh.room) {
                wh.set(&mut assets, level, room);
            }
            wh.draw(&mut assets, &scr);
            let who = player.as_deref().map(|p| format!("{p}  ")).unwrap_or_default();
            let hud = format!("{who}warehouse level {} room {}/{}  {mode}   <-/-> room, up/down level, V viewer, H HD, Esc quit", wh.level + 1, wh.room, wh.room_count());
            draw_rectangle(0.0, 0.0, screen_width(), 26.0, Color::new(0.0, 0.0, 0.0, 0.6));
            draw_text(&hud, 8.0, 19.0, 22.0, WHITE);
            if let Some(prefix) = &rooms_shot {
                frame += 1;
                if frame % 3 == 0 {
                    get_screen_data().export_png(&format!("{prefix}_L{}_R{:02}.png", wh.level + 1, wh.room));
                    if wh.room + 1 < wh.room_count() {
                        let (l, r) = (wh.level, wh.room + 1);
                        wh.set(&mut assets, l, r);
                    } else if wh.level + 1 < warehouse::AREA_IDS.len() {
                        let l = wh.level + 1;
                        wh.set(&mut assets, l, 0);
                    } else {
                        break;
                    }
                }
            }
            if is_key_pressed(KeyCode::Escape) {
                break;
            }
            if is_key_pressed(KeyCode::V) {
                warehouse = None;
            }
            next_frame().await;
            continue;
        }

        if is_key_pressed(KeyCode::Escape) {
            break;
        }
        if is_key_pressed(KeyCode::I) {
            intro = Some(Intro::new(&mut assets));
            continue;
        }
        if is_key_pressed(KeyCode::Right) {
            scene = (scene + 1) % SCENES.len();
        }
        if is_key_pressed(KeyCode::Left) {
            scene = (scene + SCENES.len() - 1) % SCENES.len();
        }

        let (name, pic, pal) = SCENES[scene];
        let palette = assets.palette(pal);
        if let Some(s) = assets.sprite(PicRef::top(pic), &palette) {
            scr.draw(&s, vec2(0.0, 0.0));
        }

        let mouse = scr.mouse().map(|m| format!("({:.0}, {:.0})", m.x, m.y)).unwrap_or_default();
        let who = player.as_deref().map(|p| format!("player {p}  ")).unwrap_or_default();
        let hud = format!("{who}{name}  [{pic:04x}]  {mode}  {mouse}   <-/-> scene, I intro, H toggle HD, Esc quit");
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
    if let Some(p) = palette_log {
        if let Err(e) = assets.write_palette_log(&p) {
            eprintln!("palette log {}: {e}", p.display());
        }
    }
}
