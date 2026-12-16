// Release builds on Windows open no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Super Solvers: Gizmos & Gadgets, reimplemented engine.
//!
//! Plays the opening sequence (animated, from the original scripts), then a scene viewer.
//! It loads the original data files, renders with the exact palettes, swaps in HD art when
//! a pack is present, and maps the mouse to the original 320x200 coordinates.
//!
//! usage: ssg [game_dir] [hd_dir]
//!   game_dir  folder with gizmo00N.dat and ssg.exe (default: SSG_GAME_DIR, the folder
//!             chosen before, or one found nearby; else the player is asked for it)
//!   hd_dir    folder of upscaled PNGs (optional)
//! keys: Enter/click = next intro page, Space/Esc = skip intro, Left/Right = scene, I = replay intro,
//!       H = next picture mode, [ ] = sharp mode's softness (both shown for 2 s), Esc = quit,
//!       F11 or Alt+Enter = full screen (kept in settings.txt);
//!       in the warehouse, the tube station and the puzzles the original's menu bar:
//!       F1/Alt+H Help, F2/Alt+F File, F3/Alt+O Options, or a click on a title
//! The help line across the top is drawn in debug builds only, or with SSG_HUD=1.
//!
//! Testing hooks: SSG_SHOT=<prefix> saves every viewer scene and exits;
//! SSG_SHOT_INTRO=<prefix> saves the intro every half second and exits when it ends;
//! SSG_SHOT_SIGNIN=<prefix> saves the sign-in screen with a typed name and exits;
//! SSG_SHOT_WALK=<prefix> plays the key script SSG_WALK (e.g. "R60 r40 J20 L60": R/L walk,
//! r/l run, J jump, X/x running jump right/left, U up, D down, T throw, W wait, Mx,y a click for one frame; numbers are game frames) in room SSG_WALK_ROOM
//! ("area,room", 0-based; areas are building * 5 + level), optionally standing at SSG_WALK_AT ("floor,x"), carrying the first SSG_GIVE_PARTS parts (SSG_RACE=best or worst: straight into the race with a built vehicle; station-best or station-worst: the tube station with it), saving every 6th frame;
//! SSG_WINS=<n> (with SSG_SHOT_WALK) sets the races won before, so SSG_WINS=14 with a race won leads to the ending;
//! SSG_CHIMP_AT ("floor,x") moves the level's first chimp there, walking left;
//! SSG_TRACE_STATES=1 prints every player state change;
//! SSG_TRACE_CHIMPS=1 prints every chimp state change with the chimp's number and room;
//! SSG_TECH="b0,b1,b2" (with SSG_SHOT_WALK) opens the Technology Center with those best levels won;
//! SSG_EXIT (with SSG_SHOT_WALK) opens the exit dialog after 30 frames;
//! SSG_MENU="m,i:c,c,..." (with SSG_SHOT_WALK) opens menu m (0 Help, 1 File, 2 Options) at
//! item i after 60 frames, takes the item 30 frames later, then every 30 frames answers the
//! box it opened with button c (0, 1, ...) or e for Esc;
//! SSG_SUSPEND=<frame> (with SSG_SHOT_WALK) quits the level through a saved record at that frame and resumes it;
//! SSG_SHOT_ROOMS=<prefix> saves every warehouse room of every level and exits;
//! SSG_PALETTE_LOG=<file.json> records every (picture, palette) pair drawn, written on exit;
//! SSG_SOUND_WAV=<dir> writes every sound and each piece of music as WAV files and exits;
//! SSG_SOUND_LOG=1 prints each sound and piece of music as it starts; SSG_MUTE=1 turns sound off (captures are silent unless SSG_SOUND=1);
//! SSG_SHOT_PUZZLE=<prefix> opens puzzle SSG_PUZZLE (0-based) of type SSG_PUZZLE_TYPE
//! (a type name such as gear or "simple machines", default energy), plays the inputs in
//! SSG_CLICKS (logical coordinates, one every 10 frames: "x,y" click, "x,y>x2,y2" drag,
//! "enter", "-" wait) and saves a picture after each. A walk capture that enters a closed
//! puzzle door solves the puzzle at once and goes through the door.

mod anim;
mod assets;
mod balance;
mod electricity;
mod dialog;
mod energy;
mod exe;
mod force;
mod gamedir;
mod gear;
mod intro;
mod jigsaw;
mod magnet;
mod menu;
mod player;
mod player_table;
mod present;
mod players;
mod puzzle_screen;
mod puzzle_ui;
mod puzzles;
mod recolor;
mod save;
mod screen;
mod settings;
mod signin;
mod simple;
mod sound;
mod status;
mod text;
mod warehouse;

use std::path::PathBuf;

use assets::{Assets, PicRef};
use intro::Intro;
use signin::{Outcome, SignIn};
use warehouse::Warehouse;
use macroquad::prelude::*;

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

/// The developer's help line across the top of the window: in debug builds only, or
/// with SSG_HUD set.
fn draw_hud(text: &str) {
    static SHOW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *SHOW.get_or_init(|| cfg!(debug_assertions) || std::env::var_os("SSG_HUD").is_some()) {
        draw_rectangle(0.0, 0.0, screen_width(), 26.0, Color::new(0.0, 0.0, 0.0, 0.6));
        draw_text(text, 8.0, 19.0, 22.0, WHITE);
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Super Solvers: Gizmos & Gadgets".into(),
        window_width: 1280,
        window_height: 800,
        high_dpi: true,
        window_resizable: true,
        // captures always run in a window
        fullscreen: !std::env::vars().any(|(k, _)| k.starts_with("SSG_SHOT"))
            && settings::Settings::load(&players::save_dir()).fullscreen,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut args = std::env::args().skip(1);
    let game_arg = args.next();
    let hd_dir = find_dir(args.next(), &["upscaled/seedvr2_x4", "hd"], "1002.png");
    // the player's own copy of the game: no game data comes with the engine
    let game_dir = match gamedir::find(game_arg, &players::save_dir()) {
        Some(d) => d,
        None => match gamedir::ask(&players::save_dir()).await {
            Some(d) => d,
            None => return,
        },
    };

    let mut assets = match Assets::open(&game_dir, hd_dir)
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

    // The picture: the saved settings, overridden by SSG_SCALE (sharp, smooth, hd or
    // original) and SSG_SOFTNESS (0-1); H cycles the mode, [ and ] change the softness.
    // Captures neither read nor write the saved settings.
    let capture = std::env::vars().any(|(k, _)| k.starts_with("SSG_SHOT"));
    let saved = if capture { settings::Settings::default() } else { settings::Settings::load(&players::save_dir()) };
    let start_mode = std::env::var("SSG_SCALE").ok().and_then(|v| present::Mode::parse(&v)).unwrap_or(saved.picture);
    let start_mode = if start_mode == present::Mode::Hd && !assets.has_hd() { present::Mode::Sharp } else { start_mode };
    let softness = std::env::var("SSG_SOFTNESS").ok().and_then(|v| v.parse().ok()).unwrap_or(saved.softness);
    let mut present = present::Presenter::new(start_mode, softness);
    // only a key press writes the file, so a run with SSG_SCALE does not change it
    let mut fullscreen = !capture && saved.fullscreen;
    let mut saved = settings::Settings { picture: present.mode, softness: present.softness, fullscreen };
    assets.use_hd = present.mode == present::Mode::Hd;

    if let Ok(dir) = std::env::var("SSG_SOUND_WAV") {
        sound::dump_sounds(&assets, std::path::Path::new(&dir));
        return;
    }
    let quiet = std::env::vars().any(|(k, _)| k.starts_with("SSG_SHOT")) || std::env::var_os("SSG_MUTE").is_some();
    sound::enable(std::env::var_os("SSG_SOUND").is_some() || !quiet);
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
    let walk_shot = std::env::var("SSG_SHOT_WALK").ok();
    let walk_script = walk_shot.as_ref().map(|_| std::env::var("SSG_WALK").unwrap_or_else(|_| "R60 r40 J20 L60 D20 U30".into()));
    let mut warehouse: Option<Warehouse> = None;
    // the exit dialog (4106:00b2), over the warehouse screens
    let mut exit_dialog: Option<dialog::Dialog> = None;
    // a message box over the warehouse screens, with its sound and the frames it has been up
    let mut notice: Option<(dialog::Dialog, sound::Group, u32)> = None;
    let exit_shot = std::env::var_os("SSG_EXIT").is_some();
    // the menu bar (40a4) and the boxes its items open
    let mut menus = menu::Menus::load(&assets);
    let menu_script = std::env::var("SSG_MENU").ok().and_then(|v| MenuScript::parse(&v));
    let suspend_at: Option<u32> = std::env::var("SSG_SUSPEND").ok().and_then(|v| v.parse().ok());
    if rooms_shot.is_some() {
        intro = None;
        warehouse = Some(Warehouse::new(&mut assets, 0, 0));
    }
    if walk_shot.is_some() {
        intro = None;
        let (level, room) = std::env::var("SSG_WALK_ROOM")
            .ok()
            .and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
            .unwrap_or((0usize, 1usize));
        let mut wh = Warehouse::new(&mut assets, level, room);
        wh.spawn_player();
        wh.start_music(&assets);
        if let Some(n) = std::env::var("SSG_GIVE_PARTS").ok().and_then(|v| v.parse().ok()) {
            wh.give_parts(n);
        }
        if let Some(n) = std::env::var("SSG_WINS").ok().and_then(|v| v.parse().ok()) {
            wh.races_won = n;
        }
        if let Ok(v) = std::env::var("SSG_RACE") {
            wh.player_name = "Ada".into();
            if let Some(w) = v.strip_prefix("station-") {
                wh.debug_vehicle(&mut assets, w == "worst");
            } else {
                wh.debug_race(&mut assets, v == "worst");
            }
        }
        if let Ok(v) = std::env::var("SSG_TECH") {
            // best level won per building, e.g. "4,1,-1"
            for (b, n) in wh.best.iter_mut().zip(v.split(',')) {
                *b = n.trim().parse().unwrap_or(-1);
            }
            wh.races_won = wh.best.iter().map(|&b| (b + 1).max(0) as u16).sum();
            wh.open_tech(&mut assets);
        }
        if let Some((f, x)) = std::env::var("SSG_WALK_AT").ok().and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))) {
            wh.place_player(f, x);
        }
        if let Some((f, x)) = std::env::var("SSG_CHIMP_AT").ok().and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))) {
            wh.place_chimp(f, x);
        }
        warehouse = Some(wh);
    }
    let puzzle_shot = std::env::var("SSG_SHOT_PUZZLE").ok();
    let mut puzzle: Option<(puzzle_screen::PuzzleScreen, Option<(usize, usize)>)> = None;
    // the first puzzle's new player hint over the puzzle screen, with its sound
    let mut puzzle_notice: Option<(dialog::Dialog, sound::Group)> = None;
    let mut book = puzzles::Book::new(&assets.exe.puzzle_counts().unwrap_or_default());
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(1);
    let mut puzzle_rng = anim::Rng::new(seed);
    // The picker draws again when it lands on a type that is not playable yet.
    let playable = puzzle_screen::PuzzleScreen::playable;
    if puzzle_shot.is_some() {
        intro = None;
        let n = std::env::var("SSG_PUZZLE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let t = match std::env::var("SSG_PUZZLE_TYPE").as_deref() {
            Ok(name) => puzzles::TYPES.iter().copied().find(|t| t.name().eq_ignore_ascii_case(name)).unwrap_or(puzzles::PuzzleType::Energy),
            _ => puzzles::PuzzleType::Energy,
        };
        puzzle = puzzle_screen::PuzzleScreen::new(&mut assets, t, n).map(|mut p| {
            p.seed(1);
            (p, None)
        });
    }
    let clicks: Vec<puzzle_screen::ScriptInput> =
        std::env::var("SSG_CLICKS").unwrap_or_default().split_whitespace().filter_map(puzzle_screen::ScriptInput::parse).collect();
    let (mut frame, mut shot_clock, mut shot_n) = (0u32, 0.0f32, 0u32);
    let mut scene = 0usize;
    loop {
        sound::update(get_frame_time() as f64);
        let alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
        if is_key_pressed(KeyCode::F11) || (alt && is_key_pressed(KeyCode::Enter)) {
            fullscreen = !fullscreen;
            set_fullscreen(fullscreen);
        }
        // Alt+H is the Help menu
        if is_key_pressed(KeyCode::H) && !alt {
            present.mode = present.mode.next(assets.has_hd());
            assets.use_hd = present.mode == present::Mode::Hd;
            present.show_mode();
        }
        if is_key_pressed(KeyCode::LeftBracket) {
            present.soften(-0.1);
            present.show_mode();
        }
        if is_key_pressed(KeyCode::RightBracket) {
            present.soften(0.1);
            present.show_mode();
        }
        let now = settings::Settings { picture: present.mode, softness: present.softness, fullscreen };
        if now != saved && !capture {
            if let Err(e) = now.save(&players::save_dir()) {
                eprintln!("settings.txt: {e}");
            }
            saved = now;
        }
        let scr = present.begin();
        let mode = present.label();
        let mode_name = present.mode.name();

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
                    present.finish();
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
            present.finish();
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
                    present.finish();
                    get_screen_data().export_png(&format!("{prefix}_{mode_name}.png"));
                    break;
                }
            }
            match si.outcome.take() {
                Some(Outcome::Start(p)) => {
                    signin = None;
                    let mut wh = Warehouse::new(&mut assets, 0, 1);
                    wh.player_name = p.name.clone();
                    // 2b5a:0198: the player's saved game
                    let counts = assets.exe.puzzle_counts().unwrap_or_default();
                    book = puzzles::Book::new(&counts);
                    let roster = players::Roster::load(&players::save_dir());
                    if let Some(g) = roster.record(p.record).and_then(|d| save::SaveGame::parse(&d, &counts)) {
                        wh.restore(&g);
                        wh.player_name = p.name.clone();
                        book.restore(&g.puzzles);
                    }
                    player = Some(p.name);
                    // state 2 returns to state 3: the Technology Center
                    wh.open_tech(&mut assets);
                    warehouse = Some(wh);
                }
                Some(Outcome::Quit) => break,
                None => {}
            }
            present.finish();
            next_frame().await;
            continue;
        }

        if let Some((pz, door)) = puzzle.as_mut() {
            // 38e2 puts the menu bar up over the puzzle; Save & Exit works here too
            let was_busy = menus.busy();
            match menus.update(&assets, &scr, puzzle_notice.is_none()) {
                Some(menu::Command::Exit) => {
                    if let Some(wh) = warehouse.as_mut() {
                        wh.suspend();
                        save_progress(wh, &book);
                    }
                    break;
                }
                Some(c) => {
                    if let Some(wh) = warehouse.as_mut() {
                        menu_setting(wh, c);
                    }
                }
                None => {}
            }
            let menu_busy = was_busy || menus.busy();
            if menu_busy {
                pz.draw(&mut assets, &scr);
                { let pal = assets.base_palette.clone(); menus.draw(&mut assets, &scr, &pal); }
                present.finish();
                next_frame().await;
                continue;
            }
            if walk_shot.is_some() {
                // a walk capture solves the puzzle and goes through the door
                pz.solve_and_go_through(&mut assets);
            } else if puzzle_shot.is_some() {
                pz.tick(&mut assets, 1.0 / 60.0);
            } else {
                pz.update(&mut assets, &scr, get_frame_time().min(0.1) as f64);
            }
            pz.draw(&mut assets, &scr);
            { let pal = assets.base_palette.clone(); menus.draw(&mut assets, &scr, &pal); }
            if let Some((d, _)) = puzzle_notice.as_mut() {
                // 3060:013b is modal: the puzzle waits under it
                d.draw(&scr, &assets.base_palette, assets.use_hd);
                if walk_shot.is_some() || puzzle_shot.is_some() || d.closed() {
                    puzzle_notice = None;
                }
                present.finish();
                next_frame().await;
                continue;
            }
            let hud = format!("{} puzzle {}  {mode}   {}", pz.kind().name(), pz.number() + 1, pz.help());
            present.finish();
            draw_hud(&hud);
            if let Some(prefix) = &puzzle_shot {
                frame += 1;
                if frame % 10 == 0 {
                    let k = (frame / 10) as usize;
                    present.finish();
                    get_screen_data().export_png(&format!("{prefix}_{k:02}.png"));
                    match clicks.get(k - 1) {
                        Some(c) => pz.script(&mut assets, c),
                        None => break,
                    }
                }
            }
            if let Some(out) = pz.outcome() {
                if let puzzles::Outcome::Solved { go_through } = out {
                    book.mark_solved(pz.kind(), pz.number());
                    if let (Some(wh), Some((room, d))) = (warehouse.as_mut(), *door) {
                        wh.solve_door(&mut assets, room, d, go_through);
                    }
                }
                puzzle = None;
                if let Some(wh) = warehouse.as_mut() {
                    wh.resume_music(&assets);
                    // state 8 leads back into the room loop (12e0:0619)
                    wh.room_loop_begins();
                }
            }
            present.finish();
            next_frame().await;
            continue;
        }

        if let Some(wh) = warehouse.as_mut() {
            if suspend_at == Some(frame) {
                wh.suspend_and_resume(&mut assets);
            }
            if exit_shot && frame == 30 && exit_dialog.is_none() {
                wh.exit_request = true;
            }
            if std::mem::take(&mut wh.save_request) {
                save_progress(wh, &book);
            }
            if wh.game_over {
                // 2fcb:0640: saved, then the state table runs out and the program ends
                save_progress(wh, &book);
                break;
            }
            if std::mem::take(&mut wh.exit_request) {
                exit_dialog = dialog::Dialog::yes_no(&assets, dialog::EXIT);
            }
            if notice.is_none() && exit_dialog.is_none() && !wh.messages.is_empty() {
                let d = match wh.messages.remove(0) {
                    warehouse::Message::Hint(id) => dialog::Dialog::hint(&assets, id),
                    warehouse::Message::Text { title, body } => dialog::Dialog::notice(&assets, &title, &body),
                };
                if let Some(d) = d {
                    // 1e3d:0025: the hint sound, priority 0x32
                    let s = sound::Group::single(&assets, 0x1056);
                    s.play(0, 0x32 + 0x3f, false);
                    notice = Some((d, s, 0));
                }
            }
            if let Some((d, _, shown)) = notice.as_mut() {
                wh.draw(&mut assets, &scr);
                if wh.has_menu_bar() {
                    menus.draw(&mut assets, &scr, &wh.screen_palette());
                }
                d.draw(&scr, &wh.screen_palette(), assets.use_hd);
                *shown += 1;
                // captures close it after a second
                let closed = if walk_script.is_some() { *shown >= 36 } else { d.closed() };
                if let Some(prefix) = &walk_shot {
                    frame += 1;
                    if frame % 6 == 0 {
                        present.finish();
                        get_screen_data().export_png(&format!("{prefix}_{:04}.png", frame / 6));
                    }
                    if frame >= walk_frames(walk_script.as_deref().unwrap_or("")) {
                        break;
                    }
                }
                if closed {
                    notice = None;
                }
                present.finish();
                next_frame().await;
                continue;
            }
            if let Some(d) = exit_dialog.as_mut() {
                wh.draw(&mut assets, &scr);
                if wh.has_menu_bar() {
                    menus.draw(&mut assets, &scr, &wh.screen_palette());
                }
                d.draw(&scr, &wh.screen_palette(), assets.use_hd);
                let answer = match walk_script.as_deref().and_then(|s| script_click(s, frame)) {
                    Some(at) => d.click(at).map(|i| if i == 0 { dialog::Answer::Yes } else { dialog::Answer::No }),
                    None => d.update(&scr),
                };
                if let Some(prefix) = &walk_shot {
                    frame += 1;
                    if frame % 6 == 0 {
                        present.finish();
                        get_screen_data().export_png(&format!("{prefix}_{:04}.png", frame / 6));
                    }
                    if frame >= walk_frames(walk_script.as_deref().unwrap_or("")) {
                        break;
                    }
                }
                match answer {
                    // "Yes": the game is saved and the program ends
                    Some(dialog::Answer::Yes) => {
                        wh.suspend();
                        save_progress(wh, &book);
                        break;
                    }
                    Some(_) => exit_dialog = None,
                    None => {}
                }
                present.finish();
                next_frame().await;
                continue;
            }
            if wh.has_menu_bar() {
                let was_busy = menus.busy();
                let mut command = menus.update(&assets, &scr, true);
                if let (Some(ms), Some(_)) = (&menu_script, &walk_shot) {
                    command = command.or(ms.step(&mut menus, &assets, frame));
                }
                match command {
                    Some(menu::Command::Exit) => {
                        wh.suspend();
                        save_progress(wh, &book);
                        break;
                    }
                    // state 16 (12e0:012f): the game saved, then the Technology Center
                    Some(menu::Command::TechCenter) if wh.in_room_loop() => {
                        wh.suspend();
                        save_progress(wh, &book);
                        wh.open_tech(&mut assets);
                    }
                    // state 16, then the sign-in screen
                    Some(menu::Command::NewPlayer) if wh.in_room_loop() => {
                        wh.suspend();
                        wh.sign_out = true;
                    }
                    Some(c) => menu_setting(wh, c),
                    None => {}
                }
                if (was_busy || menus.busy()) && !wh.sign_out {
                    // 40a4:020b: the game waits while a list or a box is open
                    wh.draw(&mut assets, &scr);
                    if wh.has_menu_bar() {
                        menus.draw(&mut assets, &scr, &wh.screen_palette());
                    }
                    if let Some(prefix) = &walk_shot {
                        frame += 1;
                        if frame % 6 == 0 {
                            present.finish();
                            get_screen_data().export_png(&format!("{prefix}_{:04}.png", frame / 6));
                        }
                        if frame >= walk_frames(walk_script.as_deref().unwrap_or("")).max(menu_script.as_ref().map_or(0, |m| m.end())) {
                            break;
                        }
                    }
                    present.finish();
                    next_frame().await;
                    continue;
                }
            }
            let request = wh.puzzle_request.take().map(Some).or_else(|| is_key_pressed(KeyCode::P).then_some(None));
            if let Some(door) = request {
                if let Some((t, n)) = book.choose(&mut puzzle_rng, playable) {
                    puzzle = puzzle_screen::PuzzleScreen::new(&mut assets, t, n).map(|p| (p, door));
                    if puzzle.is_some() {
                        wh.pause_music();
                        // every puzzle module asks for hint 0x1052 as it opens
                        if wh.first_puzzle_hint() {
                            if let Some(d) = dialog::Dialog::hint(&assets, 0x1052) {
                                let s = sound::Group::single(&assets, 0x1056);
                                s.play(0, 0x32 + 0x3f, false);
                                puzzle_notice = Some((d, s));
                            }
                        }
                    }
                }
            }
            let (mut level, mut room) = (wh.level, wh.room);
            if is_key_pressed(KeyCode::PageDown) {
                room = wh.step_room(room, 1);
            }
            if is_key_pressed(KeyCode::PageUp) {
                room = wh.step_room(room, -1);
            }
            if is_key_pressed(KeyCode::End) {
                level = (level + 1).min(warehouse::AREA_COUNT - 1);
            }
            if is_key_pressed(KeyCode::Home) {
                level = level.saturating_sub(1);
            }
            if (level, room) != (wh.level, wh.room) {
                wh.set(&mut assets, level, room);
                if rooms_shot.is_none() {
                    wh.spawn_player();
                    wh.start_music(&assets);
                }
            }
            let keys = if let Some(script) = &walk_script {
                script_input(script, frame)
            } else {
                player::Input {
                    left: is_key_down(KeyCode::Left),
                    right: is_key_down(KeyCode::Right),
                    up: is_key_down(KeyCode::Up),
                    down: is_key_down(KeyCode::Down),
                    run: is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift),
                    jump: is_key_down(KeyCode::Space),
                    throw: is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl) || (is_key_down(KeyCode::Enter) && !alt),
                }
            };
            let dt = if walk_script.is_some() { warehouse_step() } else { get_frame_time().min(0.1) as f64 };
            match walk_script.as_deref().and_then(|s| script_click(s, frame)) {
                Some(at) => wh.status_mouse(&mut assets, Some(at), true, false),
                None => wh.status_mouse(&mut assets, scr.mouse(), is_mouse_button_pressed(MouseButton::Left), is_mouse_button_released(MouseButton::Left)),
            }
            wh.update(&mut assets, keys, dt);
            wh.draw(&mut assets, &scr);
            if wh.has_menu_bar() {
                menus.draw(&mut assets, &scr, &wh.screen_palette());
            }
            let who = player.as_deref().map(|p| format!("{p}  ")).unwrap_or_default();
            let at = wh.player.as_ref().map(|p| format!(" x {} y {} state {}", p.x, p.y, p.state)).unwrap_or_default();
            let hud = format!("{who}building {} level {} room {}/{}  {}{at}  {mode}   arrows walk, Shift run, Space jump, Ctrl throw, Down pick up, Up door, P puzzle, PgUp/PgDn room, Home/End level, V viewer, Esc quit", wh.level / 5 + 1, wh.level % 5 + 1, wh.room, wh.room_count(), wh.status());
            present.finish();
            draw_hud(&hud);
            if let Some(prefix) = &walk_shot {
                frame += 1;
                if frame % 6 == 0 {
                    present.finish();
                    get_screen_data().export_png(&format!("{prefix}_{:04}.png", frame / 6));
                }
                if frame >= walk_frames(walk_script.as_deref().unwrap_or("")) {
                    break;
                }
            }
            if let Some(prefix) = &rooms_shot {
                frame += 1;
                if frame % 3 == 0 {
                    present.finish();
                    get_screen_data().export_png(&format!("{prefix}_A{:02}_R{:02}.png", wh.level, wh.room));
                    if wh.step_room(wh.room, 1) != wh.room {
                        let (l, r) = (wh.level, wh.step_room(wh.room, 1));
                        wh.set(&mut assets, l, r);
                    } else if wh.level + 1 < warehouse::AREA_COUNT {
                        let l = wh.level + 1;
                        wh.set(&mut assets, l, 0);
                    } else {
                        break;
                    }
                }
            }
            if wh.sign_out {
                save_progress(wh, &book);
                warehouse = None;
                signin = Some(SignIn::new(&mut assets));
                present.finish();
                next_frame().await;
                continue;
            }
            if is_key_pressed(KeyCode::Escape) {
                // 0x1b in each screen's key table: 0x421, 4106:00b2
                wh.exit_request = true;
            }
            // 198d:01c2: Ctrl+S turns the sound on and off
            if (is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl)) && is_key_pressed(KeyCode::S) {
                sound::set_muted(!sound::muted());
            }
            if is_key_pressed(KeyCode::V) {
                warehouse = None;
            }
            present.finish();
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
        let hud = format!("{who}{name}  [{pic:04x}]  {mode}  {mouse}   <-/-> scene, I intro, H picture mode, [ ] softness, Esc quit");
        present.finish();
        draw_hud(&hud);
        if let Some(prefix) = &shot {
            frame += 1;
            if frame % 3 == 0 {
                present.finish();
                get_screen_data().export_png(&format!("{prefix}_{scene:02}_{mode_name}.png"));
                // each scene in every mode
                present.mode = present.mode.next(assets.has_hd());
                assets.use_hd = present.mode == present::Mode::Hd;
                if present.mode == start_mode {
                    scene += 1;
                    if scene == SCENES.len() {
                        break;
                    }
                }
            }
        }
        present.finish();
        next_frame().await;
    }
    if let Some(p) = palette_log {
        if let Err(e) = assets.write_palette_log(&p) {
            eprintln!("palette log {}: {e}", p.display());
        }
    }
}

/// The Options menu's settings (`4106:00f8`, `4106:011e`); the other commands only act
/// where the caller handles them.
fn menu_setting(wh: &mut Warehouse, c: menu::Command) {
    match c {
        menu::Command::Sound(on) => sound::set_muted(!on),
        menu::Command::HintsOff(off) => wh.hints_off = off,
        _ => {}
    }
}

/// SSG_MENU: a menu, an item and the buttons for the boxes it opens.
struct MenuScript {
    menu: usize,
    item: usize,
    answers: Vec<dialog::Choice>,
}

impl MenuScript {
    const OPEN: u32 = 60;
    const STEP: u32 = 30;

    fn parse(v: &str) -> Option<Self> {
        let (head, tail) = v.split_once(':').unwrap_or((v, ""));
        let (m, i) = head.split_once(',')?;
        let answers = tail
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| if s == "e" { Some(dialog::Choice::Escape) } else { s.parse().ok().map(dialog::Choice::Button) })
            .collect::<Option<Vec<_>>>()?;
        Some(MenuScript { menu: m.parse().ok()?, item: i.parse().ok()?, answers })
    }

    /// The frame after the last step.
    fn end(&self) -> u32 {
        Self::OPEN + Self::STEP * (self.answers.len() as u32 + 2)
    }

    fn step(&self, menus: &mut menu::Menus, assets: &Assets, frame: u32) -> Option<menu::Command> {
        let k = frame.checked_sub(Self::OPEN)?;
        if k == 0 {
            menus.open(assets, self.menu, self.item);
        } else if k == Self::STEP {
            return menus.script_take(assets);
        } else if k % Self::STEP == 0 {
            let a = *self.answers.get((k / Self::STEP - 2) as usize)?;
            return menus.script_choose(assets, a);
        }
        None
    }
}

/// One game frame of time, for scripted captures.
fn warehouse_step() -> f64 {
    anim::FRAME_SECONDS + 1e-9
}

fn parse_walk(script: &str) -> Vec<(char, u32)> {
    script
        .split_whitespace()
        .filter_map(|t| {
            let mut c = t.chars();
            let k = c.next()?;
            if k == 'M' {
                return Some(('M', 1));
            }
            Some((k, c.as_str().parse().ok()?))
        })
        .collect()
}

fn walk_frames(script: &str) -> u32 {
    parse_walk(script).iter().map(|&(_, n)| n).sum::<u32>() + 1
}

/// A click of a walk script ("Mx,y", one frame) at a given game frame.
/// `2b5a:01ea`: writes the player's progress into their record in `players.dat`.
fn save_progress(wh: &Warehouse, book: &puzzles::Book) {
    // captures never touch the player's saves
    if wh.player_name.is_empty() || std::env::vars().any(|(k, _)| k.starts_with("SSG_SHOT")) {
        return;
    }
    let mut roster = players::Roster::load(&players::save_dir());
    let Some(i) = roster.players.iter().position(|p| p.name.eq_ignore_ascii_case(&wh.player_name)) else { return };
    let record = roster.players[i].record;
    let mut d = roster.record(record).unwrap_or_else(|| save::fresh_record(record));
    wh.to_save(record, book.solved().to_vec()).write(&mut d);
    roster.set_record(record, &d);
    // the slot repeats the record's start: the score's two words
    roster.players[i].level = wh.score as u16 as i16;
    roster.players[i].state = (wh.score >> 16) as i16;
    if let Err(e) = roster.save() {
        eprintln!("players.dat: {e}");
    }
}

fn script_click(script: &str, frame: u32) -> Option<Vec2> {
    let mut t = 0;
    for tok in script.split_whitespace() {
        let n = match tok.strip_prefix('M') {
            Some(xy) => {
                if frame == t {
                    let (x, y) = xy.split_once(',')?;
                    return Some(vec2(x.parse().ok()?, y.parse().ok()?));
                }
                1
            }
            None => tok.get(1..).and_then(|n| n.parse().ok()).unwrap_or(0),
        };
        t += n;
    }
    None
}

/// Keys held at a given game frame of a walk script.
fn script_input(script: &str, frame: u32) -> player::Input {
    let mut t = 0;
    for (k, n) in parse_walk(script) {
        if frame < t + n {
            let mut i = player::Input::default();
            match k {
                'R' => i.right = true,
                'L' => i.left = true,
                'r' => (i.right, i.run) = (true, true),
                'l' => (i.left, i.run) = (true, true),
                'J' => i.jump = true,
                'X' => (i.right, i.run, i.jump) = (true, true, true),
                'x' => (i.left, i.run, i.jump) = (true, true, true),
                'U' => i.up = true,
                'D' => i.down = true,
                'T' => i.throw = true,
                _ => {}
            }
            return i;
        }
        t += n;
    }
    player::Input::default()
}
