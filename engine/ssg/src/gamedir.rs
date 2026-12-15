//! Finding the player's own copy of the game. The engine ships no game data: it reads the
//! original `gizmo00N.dat` archives and `ssg.exe` from a folder the player provides.
//!
//! The folder is, in order: the first command-line argument, `SSG_GAME_DIR`, the folder
//! chosen before (kept in `game_dir.txt` next to the player's saves), or one found near the
//! working folder or the executable. When none is found, the engine asks the player to
//! choose it.

use std::path::{Path, PathBuf};

use macroquad::prelude::*;

/// Folder names looked for near the working folder and the executable.
const CANDIDATES: &[&str] = &["game", "super-solvers-gizmos-gadgets", "Gizmos", "SSG", "data", "."];

fn remembered_path(save_dir: &Path) -> PathBuf {
    save_dir.join("game_dir.txt")
}

/// Why `dir` does not hold the game, if it does not: it needs `gizmo000.dat` and the
/// original DOS `ssg.exe`, in any letter case.
pub fn check(dir: &Path) -> Result<(), String> {
    let has_data = std::fs::read_dir(dir)
        .map(|es| es.flatten().any(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case("gizmo000.dat"))))
        .unwrap_or(false);
    let exe = crate::exe::find_in(dir);
    let (true, Some(exe)) = (has_data, exe) else {
        return Err(format!("No gizmo000.dat and ssg.exe in {}", dir.display()));
    };
    let raw = std::fs::read(&exe).map_err(|e| format!("{}: {e}", exe.display()))?;
    crate::exe::check(&raw).map_err(|e| format!("In {}: {e}", dir.display()))
}

/// True when `dir` holds the game.
pub fn is_game_dir(dir: &Path) -> bool {
    check(dir).is_ok()
}

/// `dir` if it holds the game, else one of its subfolders that does (a CD or an
/// install folder chosen one level too high).
pub fn resolve(dir: &Path) -> Option<PathBuf> {
    if is_game_dir(dir) {
        return Some(dir.to_path_buf());
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subs.sort();
    subs.into_iter().find(|p| is_game_dir(p))
}

/// The game folder from the command line, the environment, the saved choice or a search.
/// A folder given on the command line is used as it is.
pub fn find(arg: Option<String>, save_dir: &Path) -> Option<PathBuf> {
    if let Some(a) = arg {
        return Some(PathBuf::from(a));
    }
    if let Some(d) = std::env::var_os("SSG_GAME_DIR") {
        return Some(PathBuf::from(d));
    }
    if let Ok(t) = std::fs::read_to_string(remembered_path(save_dir)) {
        let p = PathBuf::from(t.trim());
        if is_game_dir(&p) {
            return Some(p);
        }
    }
    search()
}

fn search() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf()));
    let bases: Vec<PathBuf> = [Some(PathBuf::from(".")), exe_dir].into_iter().flatten().collect();
    for base in &bases {
        for c in CANDIDATES {
            for up in ["", "..", "../..", "../../.."] {
                let p = base.join(up).join(c);
                if is_game_dir(&p) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Keeps the chosen folder for the next run.
pub fn remember(save_dir: &Path, dir: &Path) {
    let _ = std::fs::create_dir_all(save_dir);
    let _ = std::fs::write(remembered_path(save_dir), dir.to_string_lossy().as_bytes());
}

/// Asks the player for the game folder until one is chosen; None when they quit (Esc).
pub async fn ask(save_dir: &Path) -> Option<PathBuf> {
    let mut problem: Option<String> = None;
    loop {
        clear_background(Color::from_rgba(16, 16, 40, 255));
        let lines = [
            "Super Solvers: Gizmos & Gadgets",
            "",
            "This program does not include the game's data.",
            "It plays the files of your own copy of the original game.",
            "",
            "Click or press Enter to choose the folder that holds",
            "gizmo000.dat ... gizmo004.dat and ssg.exe.",
            "",
            "Esc quits.",
        ];
        let size = (screen_width() / 32.0).clamp(16.0, 32.0);
        let mut y = screen_height() * 0.25;
        for (i, l) in lines.iter().enumerate() {
            let c = if i == 0 { YELLOW } else { WHITE };
            draw_text(l, screen_width() * 0.08, y, size, c);
            y += size * 1.3;
        }
        if let Some(p) = &problem {
            draw_text(p, screen_width() * 0.08, y + size, size, ORANGE);
        }
        if is_key_pressed(KeyCode::Escape) {
            return None;
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_mouse_button_pressed(MouseButton::Left) {
            if let Some(chosen) = rfd::FileDialog::new().set_title("Choose the Gizmos & Gadgets folder").pick_folder() {
                match resolve(&chosen) {
                    Some(dir) => {
                        remember(save_dir, &dir);
                        return Some(dir);
                    }
                    None => problem = Some(check(&chosen).err().unwrap_or_default()),
                }
            }
        }
        next_frame().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_game_in_any_case_and_one_level_down() {
        let root = std::env::temp_dir().join(format!("ssg-gamedir-test-{}", std::process::id()));
        let game = root.join("GIZMOS");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("GIZMO000.DAT"), b"").unwrap();
        assert!(!is_game_dir(&game));
        std::fs::write(game.join("SSG.EXE"), dos_exe()).unwrap();
        assert!(is_game_dir(&game));
        assert_eq!(resolve(&root), Some(game.clone()));
        assert_eq!(resolve(&game), Some(game));
    }

    /// An MZ header (32 bytes) followed by a load image large enough for the data segment.
    fn dos_exe() -> Vec<u8> {
        let mut d = vec![0u8; 0x20 + (crate::exe::DGROUP + 0x100) * 16];
        d[0..2].copy_from_slice(b"MZ");
        d[8] = 2;
        d
    }

    #[test]
    fn a_windows_program_named_ssg_exe_is_not_the_game() {
        let game = std::env::temp_dir().join(format!("ssg-gamedir-pe-test-{}", std::process::id()));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("gizmo000.dat"), b"").unwrap();
        let mut pe = dos_exe();
        pe[0x3c] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        std::fs::write(game.join("ssg.exe"), pe).unwrap();
        assert!(check(&game).unwrap_err().contains("Windows program"));
    }
}
