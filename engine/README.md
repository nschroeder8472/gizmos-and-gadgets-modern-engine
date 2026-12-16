# Engine

A Rust workspace: `tlc` reads the original formats (notes in `tlc/README.md`), `ssg` is the
game (macroquad: one native program for Windows, macOS and Linux). Notes on how the game
behaves are in `ssg/docs/`. The scripted capture and debug environment variables are
listed at the top of `ssg/src/main.rs`.

## Build and run

```
cd engine
cargo run --release -- [game_dir] [hd_dir]
cargo test --release
```

Tests that read game data look for it in `super-solvers-gizmos-gadgets/` at the project root
and skip when it is missing.

## Builds and game data

`.github/workflows/build.yml` builds the engine on every push for Windows (x64), Linux
(x64, a tarball) and macOS (a universal `Gizmos & Gadgets.app` in a tarball), runs the tests
and uploads each package as an artifact; a tag `v*` also publishes them as a release. A
package holds the engine, `dist/PLAYING.txt` and `LICENSE` only. No game data is built into the engine
or shipped with it, and the tests that read game data skip when it is missing.

The engine reads the player's own copy of the original game at run time
(`engine/ssg/src/gamedir.rs`): the folder given on the command line, `SSG_GAME_DIR`, the
folder chosen before (`game_dir.txt` beside the saves), or a folder named `game` (or
`super-solvers-gizmos-gadgets`, `Gizmos`, `SSG`, `data`) near the working folder or the
executable. Failing those it asks for the folder with the system's folder picker (`rfd`)
and keeps the choice; a folder one level above the game's also works. The folder must hold
`gizmo000.dat` and `ssg.exe` in any letter case, and nothing in it is changed. The
`ssg.exe` must be the original DOS program: a Windows program there (the engine itself,
copied over it) is refused with a message, since the engine reads tables from the original.
Packages name the engine `gizmos` so the two cannot collide. HD art
packs, being made from the game's pictures, are not shipped either.

## Status

| Stage | Status |
|---|---|
| Container and codec | Done: 1898/1898 resources decode |
| Images (LPX v0/v1) | Done: 502 top-level images plus the images inside groups, 2959 PNGs in all |
| Palettes | Scene backgrounds are exact (12 pairs from code plus the N+1 rule). Sprites are heuristic in the pipeline; the engine logs the palette each picture is really drawn with (`SSG_PALETTE_LOG`) and `pipeline/hd_variants.py` renders those for upscaling as `<stem>@<hash>.png`. A plain `<stem>.png` (upscaled with the guessed palette, frame by frame) is recoloured when drawn: the colour the upscale gave each palette index is measured on the HD picture over the original's pixels of that index, and every HD pixel moves by real minus measured colour, blended over the four nearest original pixels (`engine/ssg/src/recolor.rs`). This fixes wrong colours (black chimps, dark doors) and colours jumping between animation frames |
| Delta animations (archive 3 `D`) | Done: 202 frames, the movie of Morty winning a race and flying off in his blimp. The extracted PNGs use a stand-in palette |
| Text (`S T H`) | Extracted |
| Fonts (`F`, `fnt\x1a`) | Done: fonts 0009 and 000a (1-bit glyphs). The other `F` records in archive 2 are not fonts |
| `R` | Race track paths: 6-byte records (x, y, flag) |
| Animations (`A`, some `S`) and placements (`I`) | Done: 25 animation definitions, script tables in the exe, `I` placement lists. See format notes |
| Warehouse maps (big `A` 0347-034f) | Done: 9 maps (8/12/16 rooms) parse exactly; static and animated objects, obstacles and jump tables. Format from ArcaneNibble's Win32 `area.py`, DOS entry sizes differ (animated objects are 72 bytes) |
| `W` | `W` 11d6-11dd are screen-wipe transitions (one picked at random); `W` 0264-0268 are race-track layouts |
| Entity scripts (`S` 1033/1034 player, 103d/103e and 1041/1042 chimps, 1035/1036 banana) | Done: frame sizes plus per-state frame and command lists, format from ArcaneNibble's Win32 `eseq.py`. Frame steps move the entity by `dx` and draw it `dy` below its position |
| Structured `D`, `L M` group sub-records | Not yet decoded |
| AI upscale | SeedVR2 7B fp8 through ComfyUI is the chosen model. It turns dithered gradients into smooth tones, keeps text legible and takes about 1 s per screen on the RTX 5090. Images under 16 px fall back to 4x_NMKD-Siax. GAN models (Siax, Remacri, Real-ESRGAN) amplify dithering into texture |
| Engine | Milestone 2: plays the opening sequence from the original animation scripts with original timing and palette fades, then a scene viewer. Loads the original data files, draws the picture as sharp pixels, smoothed by a pixel-art filter, with the HD pack, or as the original pixels (H cycles; SSG_SCALE=sharp, smooth, hd or original), maps the mouse to 320x200 coordinates. Build with `cd engine && cargo run --release -- [game_dir] [hd_dir]`. Milestone 3: full intro with story text, and the sign-in screen (player list, typing, buttons, `players.dat` in the original format, saved per user). Milestone 4 (in progress): warehouse rooms render from the area maps; the player walks, runs, turns, jumps and crouches, stops at walls, goes through side doors, falls through holes and floor gaps, rides vents and trampolines, takes the green pipe to the tube station and back, walks into puzzle doors and throws bananas; chimps ride around, use doors and holes, knock the player over and stop to eat bananas. All eight puzzle types play, with their sound effects (see Puzzles). Music and sounds play on the intro, sign-in, warehouse and tube station screens. The status bar shows the parts carried (scrolling, recycling by dragging a part to the can), the parts needed, bananas and score, with its sounds. The tube station builds the vehicle (conveyor, platform, paint, recycler, light, terminal). The ground and aircraft races run against Morty, with the board and its signs. The Technology Center shows the vehicles won and picks the building. The fifteenth race won leads to the ending movie. Esc opens the exit dialog. The menu bar (Help pages, File, Options) is up over the warehouse, the tube station and the puzzles. F11 or Alt+Enter toggles full screen, kept in `settings.txt`. Progress is saved to the player's record in `players.dat` (score, buildings, races, puzzles, and a level left by quitting, resumed when its building is chosen again). Paddles fling the player up a floor |

## Picture

Each frame is drawn at 320x200 into a render target and scaled to the window by a GPU
shader (`engine/ssg/src/present.rs`). H cycles the modes; SSG_SCALE picks the first one.

- **Sharp** (the default): the original pixels as crisp squares of equal size. Only the
  window pixel on a boundary between two source pixels is blended (sharp bilinear), so
  text and small sprites keep their single-pixel detail at any window size.
  The [ and ] keys (or SSG_SOFTNESS=0-1) widen that blend in steps of 10%, up to plain
  bilinear filtering at 100%; it starts at 30%.
- **Smooth**: an edge-directed pixel-art filter in the style of Hyllian's xBR, written for
  this engine. For each corner of each pixel it compares the colour differences along the
  two diagonals of the 4x4 neighbourhood, and where an edge runs through the corner it
  blends in the neighbouring colour along a 45-degree, shallow or steep line, antialiased
  over one window pixel. Stair-stepped edges become clean lines and curves; small text and
  tiny sprites get thicker and lose detail.
- **HD**: the upscaled picture pack, when one is present.
- **Original**: the original pixels as hard squares, uneven in size at most window sizes.

The mode and softness last chosen are kept in `settings.txt` beside `players.dat`
(`picture=sharp`, `softness=0.3`); SSG_SCALE and SSG_SOFTNESS override them for one run,
and captures (SSG_SHOT*) neither read nor write the file.

Window-space overlays and screenshots come after the scaled picture. The help line across
the top is drawn in debug builds only (or with SSG_HUD=1); pressing H, [ or ] shows the
picture mode in a small box at the bottom left for 2 seconds.

## Credits

Earlier community work on the Windows version of the game; its formats mostly match the
DOS files once pointer and entry sizes are adjusted.
- widgets_and_doodads (ArcaneNibble, ISC): tools and notes for the Win32 v1.12 data, including warehouse maps (`area.py`), entity scripts, parts and races.
  - https://github.com/ArcaneNibble/widgets_and_doodads
- reverssg: notes on the Windows version.
  - https://codeberg.org/shuppy/reverssg
- mrcrowbar: its `supersolvers` module covers a different TLC codec. It does not match these files.
