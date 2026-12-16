# Project index

A new engine for *Super Solvers: Gizmos & Gadgets* (DOS, 1993) that plays the original
game's data files from the player's own copy, plus a pipeline that turns the game's
pictures into an HD art pack. `README.md` is for players only: what is needed, download,
install, keys, saves.

## Where things are

| Path | What | Notes |
|---|---|---|
| `engine/` | Rust workspace (engine) | `engine/README.md`: build, run, tests, packaging, game folder lookup, status, picture modes, credits |
| `engine/tlc/` | Readers for the original resource formats | `engine/tlc/README.md`: executable layout, archives and codec, images and palettes, fonts, `players.dat`, animations |
| `engine/ssg/` | The game (macroquad) | `engine/ssg/docs/game.md` (warehouse, chimps, parts, tube station, races, ending, Technology Center, dialogs, menu bar, status bar, hints), `puzzles.md`, `sound.md`, `resources.md` |
| `engine/ssg/src/main.rs` | Entry point | The header lists every scripted-capture and debug environment variable (`SSG_SHOT_*`, `SSG_WALK`, `SSG_MENU`, ...) |
| `pipeline/` | Extraction and AI upscale (Python) | `pipeline/README.md` |
| `dist/` | Files shipped in the packages | `dist/PLAYING.txt` (the player's guide in each package; keep it in step with `README.md`), `dist/macos/Info.plist` |
| `.github/workflows/build.yml` | CI | Builds and tests Windows, Linux and macOS packages; a `v*` tag publishes a release |

Not committed: `super-solvers-gizmos-gadgets/` (the original game, used by tests and
captures), `extracted/`, `upscaled/`, `work/`, `tools/`, `models/`, `re/` (a local
analysis workspace), `deleted/`.

## Conventions

- The engine is Rust + macroquad: compiled, installable, cross-platform. No Python at run
  time; Python is only for the offline pipeline.
- No game data in the repository or the builds. Tests that need it skip when
  `super-solvers-gizmos-gadgets/` is missing.
- Committed docs and comments describe what the original game does and where (addresses
  such as `3f56:0389`, `DS:` offsets), never the methods or tools used to study the
  original program. Analysis tooling stays in the uncommitted `re/` workspace.
- Do not delete files: move them to `deleted/` instead.
- When behaviour changes, update the matching doc above (and `README.md` /
  `dist/PLAYING.txt` for anything a player sees).
- Captures (`SSG_SHOT_*`) never read or write the player's saves or settings.

## Check before committing

```
cd engine
cargo test --release
cargo clippy --release --all-targets
```
