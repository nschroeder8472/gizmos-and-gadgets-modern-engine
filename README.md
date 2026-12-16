# Super Solvers HD: remaster pipeline

The goal is a reusable pipeline that takes old 256-colour DOS games and rebuilds them at
high resolution. The pipeline extracts the assets, upscales them with AI, and runs them on a
reimplemented engine (the ScummVM-style approach). It does not recompile the original
binary: 16-bit real-mode code hard-codes 320x200.

The first target is *Super Solvers: Gizmos & Gadgets* (DOS, TLC 1993), in
`super-solvers-gizmos-gadgets/`. The original files are never modified.

## The game is not included, and not mine

I do not own *Super Solvers: Gizmos & Gadgets*. The game, its pictures, sounds, music, text
and program belong to its rights holders (The Learning Company and its successors). This
project contains only new code: no game files are in this repository or in its builds, and
the engine needs a copy of the original game to play.

Please support the original: get the game through legitimate means, such as a copy you
own or a store that sells it.

Please do not ask me, in issues or anywhere else, for the game's files. I will not share
them, and such requests will be closed.

## License

The code in this repository is open source under the MIT License (see `LICENSE`). The
license covers this project's own code only, not the original game or anything made from
its files (extracted pictures, HD art packs), which this repository does not distribute.

## Layout

| Path | What |
|---|---|
| `pipeline/formats/` | Game-specific decoders (plugins): `tlc_mr.py` (archives and codec), `tlc_lpx.py` (images, palettes, groups), `anim_delta.py` (RunSkipDump delta frames) |
| `pipeline/extract.py` | Stage 1-2: archives to `extracted/` (manifest, raw payloads, indexed PNGs, palettes, text, animation frames) |
| `pipeline/palette_match.py` | Stage 3: palette per image. Exact pairs from code take priority, then structural rules, then a smoothness heuristic. Writes `img_rgb/` and `palette_map.json` |
| `pipeline/upscale.py` | Stage 4: AI upscale of RGBA images (any spandrel-supported model). Handles sprite alpha by bleeding colour into transparent areas and thresholding an upscaled mask |
| `pipeline/upscale_comfy.py` | Stage 4, preferred: SeedVR2 7B (one-step diffusion restoration) through a running ComfyUI server's HTTP API. Same alpha handling as `upscale.py` |
| `pipeline/compare.py`, `contact_sheet.py` | Review helpers |
| `re/unvroomm.py` | Flattens Borland VROOMM overlays into an analysis-only EXE so Ghidra sees all code |
| `re/run_ghidra.sh`, `re/ghidra_scripts/` | Headless Ghidra decompile to C (`re/ssg_flat.c`) |
| `re/find_palette_pairs.py`, `re/callsites.py` | Recover data from code patterns |
| `engine/` | Rust workspace. `tlc` is the library of format readers, cross-checked against the Python extraction. `ssg` is the engine (macroquad: one native binary for Windows, macOS and Linux) |
| `tools/` | Ghidra 12.2 and Temurin JDK 25 (portable) |
| `models/` | Upscale model weights |
| `.venv/` | Python 3.13 with torch 2.14+cu130, spandrel, capstone, numpy, pillow, scipy |

## Run

```
.venv/Scripts/python pipeline/extract.py super-solvers-gizmos-gadgets extracted
.venv/Scripts/python re/unvroomm.py super-solvers-gizmos-gadgets/ssg.exe re/ssg_flat.exe re/overlay_map.json
.venv/Scripts/python re/find_palette_pairs.py re/ssg_flat.exe extracted/palette_pairs.json
.venv/Scripts/python pipeline/palette_match.py extracted
.venv/Scripts/python pipeline/upscale.py extracted/img_rgb upscaled/siax_x4 --model models/4x_NMKD-Siax_200k.pth
# preferred: start ComfyUI first (in your ComfyUI folder: .venv/Scripts/python main.py --port 8188)
.venv/Scripts/python pipeline/upscale_comfy.py extracted/img_rgb upscaled/seedvr2_x4
```

The extract, palette_match and upscale steps run from the `pipeline/` directory, or with it as
the working directory for imports.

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

## Format notes (Gizmos & Gadgets, DOS)

### Executable
- **ssg.exe** is built with Borland C++ 1991, large model, with VROOMM overlays (`FBOV` at file 0x1ba00).
  - There are 35 overlay stubs, flagged 3 in the linker segment table at file offset 0xF030.
  - Overlay fixups store `segment-table index * 8`, not a segment value.
  - DGROUP is segment 0xEA7. The game uses VGA mode 13h.
- **Resource loader** is at 0x4FF:0x0D. A resource id is `(archive << 12) | index`.
  - The archive table is at DS:0x550 (gizmo000-003).
  - The cache loader applies a group's leading `P` sub-records.
- **Picture with palette** is `0x473:0x399 (image_id, palette_id)`. The palette is usually `image_id + 1`.
- **Power-on palette** is at DS:0x24E (768 bytes of 6-bit RGB). Every later palette fragment overwrites part of it.

### Archives and codec
- **MR archive**: `MR<n>\x1a`, then a u32 offset table. Record i starts at `offs[i] + 4`:
  `u8 type, u8 compressed, payload`.
- **Codec** (0xB48:0x2AA) is LZ77 plus canonical Huffman:
  - There are 286 literal/length symbols, with 4-bit code lengths.
  - Distances use a 12- or 13-bit window: a Huffman-coded high part plus 6 raw bits.
  - Full details are in `tlc_mr.py`.

### Images and palettes
- **LPX**: `LPX\x1a`, then u16 version, w, h, key and unknown fields.
  - v0 stores raw pixels.
  - v1 uses `00 n` for a run of n transparent pixels and `n ...` for n literal pixels.
- **Palette fragment** (`P`): u16 byte offset, u16 byte count, then 6-bit RGB values.
  - The engine has these slots:

    | Colours | Use |
    |---|---|
    | 0-15 | fixed |
    | 16-63 | UI and characters |
    | 64-255 | scene |
    | 192-255 | race tracks |

- **Group** (type 0x01): a u16 offset table of sub-records, each `type, 0, payload`.
  - Sprite frames are numbered over the non-`P` sub-records; one whose payload starts with 0 ends the list (`15df:023b`).
- **Placement list** (`I` sub-records in a group): `I (x, y)` then the picture it places, ended by `x = -1` (`2c11:03a7`).

### Game flow
- **State runner** `12e0:000f` walks a table of far function pointers; each returns 0 (next), -1 (stop), -2 (back) or a new index.
- **Main table** DS:0xC2: 1 intro (`2c11:0913`), 2 sign-in (`2caa:1240`), 6 warehouse (`2dee:1a90`), 7 the room loop (`12e0:0619`), then races and puzzles.
- **Intro table** DS:0x20A8: title, dawn, six story pages (text 1019-101e), chimp animation, city, sign-in prompt.

### Text and players
- **Font** (`fnt\x1a`): flags (bit 0 = 1-bit glyphs), count, height, spacing, then per code `y_offset, width[, len, glyph]`. A glyph is `full_bytes, extra_bits, u16 rows` then LSB-first rows. Space advances 3; line height is height + 1.
- **Text escapes**: `ff cmd .. ff` inside strings (font, centring, underline); `\x18` is the Enter-key icon in font 0.
- **players.dat**: `USR\x1a`, u16 0x0c, u16 count, then 99 slots of `name[16], score (two words), record`; per-player records follow at 0x8a0, 0x16bd bytes each: the memory image of DS:0x4562-0x5c1f (name, u32 score 0x4572, record 0x4576, area 0x4590, building 0x4592, level 0x4594, best level per building 0x4596, level in progress 0x459c with its state at 0x47e0 + building x 0x6ba, puzzle results 0x45d0 (8 x 33 words), races won 0x5c0e, vehicle colour per area 0x5c10). The shipped file holds 99 fresh records (all zero but the record number and -1 for building and best). The engine saves (`2b5a:01ea`) after each race, on choosing a building, on signing out and on exiting, writing the fields it keeps over the record as read. Signing in loads the record (`2b5a:0198`): score, best levels, races won, vehicle colours, solved puzzles.
- **Level in progress**: quitting from a level (the exit dialog's Yes, `12e0:09aa`) keeps it in the 0x6ba bytes of its building and sets the building's word at 0x459c; the race at the end of the level clears it (`2fcb:0640`), and choosing the building in the Technology Center takes it up again (`12e0:0820`). The layout is the Win32 version's `save_file_per_building_data`: +0x000 the ten words DS:0x457c-0x458f (station flag, bananas, the station's return room, parts needed, needed parts on the vehicle, vehicle bonus given, paint or -1, two hint flags, a random choice); +0x014 per part definition (150) the entity carrying it (-1 none, 0 player, 2.. chimps) and its flags (`153f:0385`); +0x26c per room, per puzzle door, its object kind (7 closed, 9 open); +0x302 per room the package count, then x, floor and part (1000 bananas) per package (`1622:0fb3`); +0x492 words 10-0x20 of the 12 entities (x, y, state, room, floor, previous state, ..., disabled at word 11; `1834:0b5e`). The engine writes the player coming down the pipe when quit in the tube station, and keeps words it does not model from the state it resumed. The player and the chimps are written as they are: state, script step (word 7 of the 23, entity word 0x11), puzzle-door timer (word 8, entity word 0x12) and collision flag, and for the player its safe frames after a chimp hit (word 21, entity word 0x1f); taken up again, each goes on in its state from that step, as `1834:0b95` does, with what the state needs (the side door's room, the hole, the package, the vent, trampoline or paddle under it) found again as on entering it. A state the script lacks or leaves empty leaves the player standing, or sends a chimp walking.
- **Hotspots** (DS:0x20f0 etc.): `flags, x, y, w, h, ?, ?, ?, press code, hover code, ?, picture group`. Button groups hold normal, pressed and disabled frames.

### Warehouse player

The player runs the game's own entity script: 1033 (frames 1031) in three-floor rooms and
1034 (frames 1032) in six-floor rooms; the sprite groups carry their own palette record.
Floors start at y 9 and are 52 or 26 pixels apart; the player stands 14 or 5 pixels below a
floor's top. Room objects are matched by their collision flags (holes 0x1/0x2, puzzle doors
0x4/0x8, side doors 0x10/0x20, pipe 0x40, vents 0x80, trampolines 0x100, paddles
0x200/0x400), and doors and holes lead to room `target & 0xf`. Animated objects (72 bytes)
keep their frame sequence from word 19, ended by -1 (loops, vents) or -3 (plays once when
set off, trampolines and paddles); their collision flags are word 31 and box words 32-35.
 The second argument of MOVE_DY changes the floor index, so a fall counts
as the lower floor before the pixels move. The green pipe leads to the tube station
(room 0); a new game starts with the player coming down it.
Some maps keep empty room slots that no door leads to: rooms 2 and 3 of each building's
first level, room 3 of its second. The engine's room keys and capture start rooms skip them.

Each game frame the player's next state comes from the game's state tables (DS:0x127e,
`18f5:029b`): per state, a list of entries `keys, collision flags, key bits ignored, flag
bits ignored, next state`, ended by -1 -1. The first entry whose keys and flags match once
the ignored bits are cleared wins; an entry 0 0 matches anything; bit 15 of the next state
keeps the script's timing. States in mid-move (8, 9, 10-19, ...) have no list and run
their script. Key bits: 0x01 left, 0x02 right, 0x04 up, 0x08 down, 0x10 run, 0x20 throw,
0x40 idle (given once after a while without keys). So a jump is up with a direction
(up alone enters doors), and pressing down picks up only when facing a side.
The flags (`1adb:03b0`) are 0x800 for a package under the player's frame, then those of
the first object of the floor's collision list (map room header words 0x52-0x57 counts,
0x58-0x5d starts, entries from 0x5e: bit 14 animated, bits 0-1 the layer, the rest >> 2 the
index in the layer) whose collision box the frame overlaps horizontally. A hole that
reaches out only ahead of the player keeps just the hole flag.
A jump the table picks (12-15 with the left list, 16-17 with the right) whose frame
overlaps a jump-table spot (`state, x, new state, width, animated object`) becomes the
spot's state, a jump onto that trampoline.
The engine adds what each state needs from the object touched: the door or hole's target
room, the hole's centre, the vent, trampoline or paddle for the align and animate commands.
Walls (the obstacle lists, per floor level `flags, x, y, w, h`) hold the player back
without a state change. As in the original (the Win32 version's
`actor_process_obstacle_related`), the frame's whole rectangle is tested against the wall's,
so height counts: the low walls by the trampolines (23 x 2 pixels at floor level) stop a
walk, while a jump passes over them. A running jump that starts clear of a trampoline's
jump-table spots clears it going right; going left the landing touches it and bounces the
player up (LAND_L with flag 0x100 is state 58).
Chimps knock the player over through the tables too: before the collision list,
`1adb:03b0` tests the entities of DS:0x13a0 (the chimps, 2-11) that are enabled, collide,
and share the player's room and floor; the first whose frame overlaps the player's gives
0x1000 when it faces left, 0x2000 when right, and is remembered (word 0x37). The hit
states 48-51 start with HIT_BY_CHIMP (`18f5:0180`): the player is safe for 0x96 frames
(DS:0x3578, during which `18f5:029b` clears 0x3000 from the flags) and the chimp takes a
random part the player carries, putting its own elsewhere.

Paddles (sprite 0x346, kinds 21 and 22) are tipping floor flaps: running left onto a
0x400 paddle (keys 0x11) is state 60, flung up a floor; walking (keys 0x01) is 62, a hop on
the same floor; right onto a 0x200 paddle 61 and 63; standing on either hops (62 / 63);
landing from a jump (states 20 / 21) on one flings (64 / 65) when it tips the way the
player faces, otherwise hops (66 / 67). Landing facing left by a trampoline bounces (58).

Keys: arrows walk, Shift runs, Space jumps (up with the direction faced), Down crouches or
picks up, Up enters a puzzle door or the green pipe (and leaves the tube station); Ctrl or
Enter throws a banana (farther while running). SSG_TRACE_KEYS=1 prints each lookup.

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

## Chimps and bananas

Levels are the game's 15 areas (three buildings, five levels each); DS:0x9e8 gives each
area's map. DS:0x1bae holds a far pointer per area to its chimp list (count, then starting
room of each chimp: 2 chimps in a building's first level up to 10 in its fifth). Each chimp
starts (`2a80:0784`) on a random floor of its room (0-2 in a three-floor room, 0-5 in a
six-floor one), facing forward (state 0) at x 10 or 300 with even odds; its first think
picks left or right. Its y is 28 + 52 x floor (three floors) or 15 + 26 x floor (six) for
the first three levels' chimps, 24 and 14 for the others. On a 286 (DS:0x2450 = 2) the
original halves the first room of the list instead of the count, a slip the engine does
not copy. The first three
levels of a building (DS:0x44 < 3) use chimp frames 103f/1040 with scripts 1041/1042, the
others 103b/103c with 103d/103e (`2a80:051e`, `2a80:0635`). Bananas use frames 1037/1038 and scripts 1035/1036; the player's
THROW_BANANA command gives the banana's script state and x offset.

Every chimp moves each game frame, in whatever room it is, as all entities do in the
original (`process_all_actors`); a chimp coming into or leaving the shown room changes the
music's layers. Each frame a chimp's next state comes from the game's chimp tables
(`2a80:0112`), after its collision flags are gathered as the player's are (`1adb:03b0`;
its entity list is the banana, 0x1000 when the banana flies left, 0x2000 right):
- DS:0x1d2e, per state, random choices: a header (word 0 -2: keep the state; word 3 the
  count, word 4 the default next state), then 6-word entries `dx, mask, unused,
  probability in 1000, next state, disabled`. An entry probes the chimp's frame stretched
  `dx` ahead (`1adb:01ef`: packages 0x800, then every object of the floor's collision
  list); it fires when the probe finds `mask` (or always, dx -1) and the random number
  comes under the probability; the first that fires wins. Mask 4 (an open puzzle door)
  probes the chimp's middle 4 pixels, and only once its door timer has run out (0x2da
  frames after coming out of a puzzle door, `2a80:032f`). Walking chimps jump over holes
  and vents now and then (5%), jump onto trampolines and over paddles, always take a side
  door or a package underfoot, and go into an open puzzle door 30% of the time.
- A chimp carrying something does not pick up (28/29 become walking).
- DS:0x1f10, per state chosen, a flag table like the player's (only entries without keys
  count): holes (26/27, or 32/33 into the room below), vents (36/37), paddles (40/41),
  a trampoline under a fall (38/39), a banana (30/31: it sits to eat, drops what it
  carries, and its END_BANANA_C takes the banana away).
- Walking into a wall (the obstacle lists) turns the chimp round (10/11).
- ALIGN_OBJECT (the vent, trampoline and paddle states, player and chimps) places the
  entity at the object's picture position plus its arguments (x, and y unless -32768), as
  the Win32 `area_screen_animated_obj` (picture rect first) shows: a vent's picture y - 9
  is the player's floor y. Aligning to the collision box instead (6 pixels further right)
  set chimps down after a vent ride on the edge of the hole they came up through, and they
  fell back and rode up again for ever.
- Not in the original: a chimp does not ride the vent it last rode again for 300 frames.
  The tables send a chimp into any vent it touches, and where a vent's hole leads only to
  a ledge closed by a pillar (the third building's last levels) a chimp would ride up,
  fall back beside the vent and ride up again 20-40 times in a row; resting from that
  vent lets it walk across and on.
The six-floor room scripts (103e/1042) have the vent, trampoline and paddle states 36-41;
the three-floor ones (103d/1041) have 36 states, and all leave some of 13-15 and 17-19
empty. The engine does not enter a state the chimp's script lacks or leaves empty.
A chimp touching the player knocks it over (see the player's tables).

## Parts

Per area, `I` record 0x350 + area lists the packages: word 0 is the total, word n the count
in room n (room 0, the tube station, has none). `D` record 0x2f5 + area holds the part
definitions (`153f:0000`): word 1 is the count, word 3 the number of kinds of part the
vehicle needs (those kinds follow from 0x2d), word 4 the vehicle's palette fragment, word 5
the picture group of the part icons, word 6 the paint step k, words 7-10 the first body
colour of each variant, and the bytes from 0x16 whether each part (by part / 4) can be
painted. The 142-byte entries follow the kind list, at 0x2d + 2 x word 3: +0x08 kind (body,
wheels, brakes, paint 0xb, decal...), +0x0a variant, +0x0e 1 if the vehicle needs this kind,
+0x10 icon in the icon group, +0x12 the picture on the shelf, +0x14 the picture on the
vehicle, +0x16 the S record of the name ("4 wheels with metal bushings."), +0x18 the number
of pieces (4 at most) with their x at +0x1e, y at +0x26 and drawing order at +0x2e, +0x1c a
linked entry (always -1), +0x36 flags (0x4000 a recycled part, 0x8000 on the vehicle). As in DOS `153f:01b6`, the package ids
are a shuffle of 0..total, and ids past the definition count become banana packages.

`1622:0a76` places a package on a shuffled grid spot that does not touch another package,
a static object of kind > 3, or an animated object. Large rooms use 3 rows x 7 columns
(x 15 + 40c, y 46 + 52r, sprite 0x332, 20x13). Small rooms use 6 x 15 (x 10 + 20c,
y 26 + 26r, sprite 0x343, 10x7). The sprite + 1 is the recycled look, and the package sits
at the middle of its column. `1622:0df0` puts a package down at a given x and floor.

Down next to a package picks it up (player states 46/47; the PICK_UP command takes it,
`18f5:0002`). At most two parts of a kind are carried: with two already, the package stays
where it is, the two carried blink three times in the status bar (`1a04:0690`, every fourth
frame, the list scrolled to the first of them) and hint 0x1047 says to recycle one. A
banana package gives 5 bananas; the player starts with 10, and throwing needs one. When
all are used up, the original banana packages are placed again in random rooms. A walking
chimp crossing a package picks it up (states 28/29, `2a80:0000`) if it carries nothing.
Bananas are moved to another room; a part is carried. The chimps share one list of the
parts they carry (DS:0x5aec, each part marked with its chimp), and like the player hold at
most two of a kind between them. A chimp that knocks the player over takes one of the
player's parts: from a random entry of the list on, the first that is not on the vehicle
(`18f5:0180`, `2bd4:0101`); parts on the vehicle are safe, and with only those it takes
nothing. A chimp can take parts this way however many it carries; if the chimps already
hold two of that kind, the first of them they got goes to another room. A chimp eating a
banana puts down the first part it got where it is (DROP_PART in states 30/31,
`2a80:00a1`), one per banana. A chimp coming on a third part of a kind on the floor does
not take it (`1834:08d7` refuses it): the original takes the package away all the same,
so the part is lost; the engine leaves it on the floor. Solving a puzzle gives no part:
its reward is the open passage behind the door and 400 points (see Puzzle doors).

### Tube station

Room 0 is the tube station (state 6, `2dee:1a90`). Arriving, the player is seen coming out
of the tube (animation 0x1b, sequence 1) over the room's picture, with palette fragment
0x2b and the vehicle's fragment. The sign shows the building's name (picture 0x1f +
building at 5, 26) and the sector of the level (0x21 + DS:0xb2[level] at 104, 25). The
shelf on the right holds badges (x01 0x1a), picture i at x DS:0x22e2[i] and y
DS:0x22ec[building] - 2i for each level done; the engine knows only the current building. Fragment 0x2b (the paint colours) covers 0x20-0x3f, the colours of the status bar's
pictures and part icons, as do the races' palettes; the engine draws the bar with its own
fragments (0x1058 and the area's icon group) on these screens, where the original's one
hardware palette shows it in the screen's colours.

- The conveyor (`2dee:028f`, `0804`) holds the parts carried when the player arrived. The
  k-th part on the lower belt stands with its middle at x 160 - 100k (+ 100 x the current
  index), its bottom at y 113, and only x 0x5d-0xe2 is drawn. A part of a kind already
  carried stands on the upper belt instead, its bottom at y 77 and its left edge with that
  of the part of its kind carried before it: picking a part up (`1834:08d7`) sets its
  +0x1c to the index of the last carried part of its kind (or -1), and that part's +0x1c
  to the new part's index | 0x8000; parts whose +0x1c has 0x8000 set stand on the lower
  belt, the others on the upper one. The arrows at (0x71, 0x23) and (0xad, 0x23), 34 x 14,
  or Left and Right, move it by one part, 4 pixels a frame; animations 0xc and 0xd turn
  with the direction (sequence 0 left, 1 right), 0xf and 0x11 run along. Their belt strips are
  drawn behind the parts, as the still belts of the background are.
- Clicking a part on either belt picks it up (`0ee7`); it follows the mouse inside (0, 9)-
  (319, 154) and its name covers the status bar's labels. Dropped on the platform (0x48,
  0x75, 0xb4 x 0x30) it goes on the vehicle (`1188`): flag 0x8000, its pieces drawn with
  the vehicle picture, the lowest order first (`19c0:00a6` with the comparator
  `2dee:0401`, drawn by `2dee:070a`), so a higher order is in front. Dropped on the recycler (0x30, 0x61, 0x2d
  x 0x29) it is recycled as from the status bar; dropped on the shelf it goes back. A click
  on a piece of the vehicle takes the part off again (`1330`, `060f`).
- Paint (kind 0xb) is not put on the vehicle: it recolours the paintable parts
  (`2dee:01a0`). Of a body's colours base..base + 7k, colour base + j becomes
  0x20 + 7 x variant + j / k, base being word 7 + part % 4 of the record.
- When as many needed parts are on the vehicle as the area needs kinds (DS:0x4584 = word
  3), the light by the race door comes on (`00a6`, picture 0x26 at 0x132, 0x50; 0x25 off),
  the race door opens (animation 0x1d, frames x01 0x1e, sequence 0; sequence 1 closes it
  when a part is taken off) and 100 points are given once (DS:0x4586), without the score
  sound. The animation's last frame stays on the screen. A vehicle already complete on
  arrival opens the door at once, without the sounds (`00a6(0)`).
- The player arrives out of the tube (animation 0x1b, sequence 1, frames x01 0x1c), whose
  last frame, the player standing by it, stays on the screen until the player leaves
  (sequence 0 starts from that frame).
- The blue screen (0xed, 0x24, 0x2e x 0x1e) opens the terminal (`1894`); the race door
  (0x128, 0x6b) starts the race when the vehicle is complete, else shows help 0x1054; the
  green tube (0xd, 0x22, 0x1e x 0x82) or Up leaves (animation 0x1b, sequence 0), back down
  the green pipe to the room the player came from.
- Sounds (x01 0x29): 1 a part picked up or put on, 2 recycling, 3 a part taken off, 4 an
  arrow, 5 the conveyor running (when neither 4 nor 5 plays), 6 the conveyor stopping, 10
  on arrival, 12 paint, 13 and 14 the light. The room loop frees its sounds
  (`1cdd:027d`, which stops them with `1bb4:0d8f`) before the station opens, and the
  station frees its own when the player leaves, so the pipe's sound does not play on
  under the tube's.
- Help 0x1046 is put off by 0x490 ticks (8 seconds) when the station opens (`3060:0037`
  from `2dee:0c89`); the engine shows it then only if the player is still in the station.
- Parts are unpacked pictures; the key colour in their header (1) is transparent.

The terminal (`2dee:1894`) grows open with pictures 0x13-0x18 at the places listed at
DS:0x217c, ending at (18, 9). It fills (0x19, 0x1a, 0x10b x 0x87), (0x4e, 0xf, 0xd6 x 0xa)
and (0x1a, 0xf, 0x32 x 0xa) with colour 0xda, writes "Level- n" at (0x1a, 0xf) in font 0
and colour 0xf, and the title centred in the second box. Its x01 record (DS:0x22c4[area])
holds the diagram's position, the topic count n, the title, n texts, n label pictures, n
names, the hotspot count and the hotspots (kind, x, y, w, h, 0, topic; kind 1 is a circle
of radius w). The diagram picture is DS:0x22a6[area]. Clicking a hotspot shows its name and
text (wrapped at 0x101 pixels from 0x1b, 0x1c); Done (x01 0x19 at 0xf8, 0x8e) goes back to
the diagram, then closes. The music plays mute list 3 while it is open.

The engine lets only one part of each kind on the vehicle: putting another on takes the
first off.

### Race

The race door with a complete vehicle starts the race (`12e0:09aa` state 10, `12e0:0564`,
ground races `3dd6:0762`). Per area: background DS:0x399a (its palette the next record,
then fragment 0xf6), frame groups DS:0x39b8 (player) and 0x39d6 (Morty), paths (`R`
records, 6-byte x, y, frame entries) DS:0x39f4 and 0x3a12, laps after the first DS:0x3a30.
Music per building DS:0x3994 (mute list 1; 2 while the player leads, 3 behind); the race
starts after DS:0x3a4e[building] music ticks, in building 1 after its first level once
the engine sound (x01 0xf4 sound 0, then 1 looped) ends.

- Each race frame (8 ticks) both vehicles change speed (`3dd6:0034`, 16.16): up by the
  acceleration to the top speed, or in a slow phase (path command -3 until -4) down by 0.2
  while above its top speed. Then each moves as many path entries as the whole part of
  its speed (`3dd6:00e0`). Commands: -2 finish line (done when no laps are left), -5 lap
  (back to the start), -13 x / -14 x start / stop race sound x.
- Speeds (`3dd6:044e`): top speed DS:0x3b34[area], less or plus amounts from tables of
  four (by variant) at DS:0x3a54-0x3b24 per part kind; the downhill racer only rolls at
  0.3. Morty's vehicle is the part list after the area's definitions (ended by -1).
- The player's frames recolour 0xc1-0xc5 to 0x20 + 5 x colour + 0..4: the paint, or the
  body's own colour (+0x38 of its definition).
- The first over the line wins; both in the same frame, the faster. A win counts (DS:0x5c0e)
  and raises the building's best level (DS:0x4596).

The board (`2fcb:0325`, background 0x1076): "1st -" and "2nd -" with the names, covers
(x01 0x1078) over the signs that do not apply, animations 0x1074 and 0x1079 (won) or
0x107b and 0x1072 (lost), then the crowd 0x107d and the flag 0x107f + 2 x level, music
0x1089 or 0x108b. A win adds DS:I 0x1071[races won - 1] x 1000 points over 50 frames and
shows the rank message (x01 0x1070; ranks DS:0x1f7c, scores DS:0x1f9c) in a message box
(`3f56:0b1c`); a loss shows help 0x104f. The message's pieces switch the colour of the
rank and the score with 0xff 3 c 0xff: the text drawer (`2b89:007a`) reads code 3 as "colour
c - 1", so the rank and the score are colour 9 and the rest colour 0. The signs (DS:0x22fe, `2fcb:0573`): rerun race, next level (after a win, below level
5), workshop (after a loss, back to the tube station), Tech Center, exit (the exit
dialog). The animations' last frames stay on the screen with the signs (the screen
is not redrawn).

The aircraft races (building 2, `3e77:0a23`, loop `3e77:05e3`; their DS:0x399a entries are 0):

- Palette fragments 0x245 and 0xf6. Sky colour 0xe0 from y 9, ground strips 0x247 (y 131)
  and 0x246 (y 111). Scenery pictures x01 0x248, laid out by `W` 0x264 + level: a count,
  that many far entries (x, y, frame, 0), then the near list, both ended by frame -1. The
  near layer scrolls with the view; the far layer a tenth as much (`3f50:0000`, rounded).
- Per level DS:0x4594: frames of the player's and Morty's aircraft DS:0x3b82 and 0x3b8c,
  their paths DS:0x3b96 and 0x3ba0 (6-byte x, y, frame entries), frames cycled at each
  place DS:0x3b78 (propellers, rotors), how far right the leader may be for the view to
  follow DS:0x3daa (player, Morty). Music 0x262 (mute lists as the ground races), sounds
  x01 0x260. The race starts 0x92 ticks after the picture is up.
- Each race frame (8 ticks) an aircraft's speed moves towards its flight phase's top speed
  (`3e77:0428`) and is added to a 16.16 distance; it moves one path entry per whole unit
  gained (`3e77:04cc`). Commands: -8 phase 1, -9 / -11 phase 0, -10 phase 2, -12 x jump
  x - 1 entries, -13 x y start sound x (looped when y >> 8, y & 0xff), -14 x stop it,
  -2 finish line, -1 stay. The view follows the leader by its speed while it is between
  x 160 and the DS:0x3daa limit on screen.
- Speeds (`3e77:0036`): top speed DS:0x3dbe[level], less or plus amounts from tables of
  four (by variant) at DS:0x3baa-0x3d9a per part kind 0x0d-0x2f; kind 0x0f sets the
  acceleration. The glider (level 2) is pulled up at 0.3 to 5 in phase 1 (the tow, with
  the tow plane and rope x01 0x24f on paths 0x252 / 0x253 for 58 frames, sound 2 looped)
  and otherwise sinks towards 1.5 as fast as its parts make it.
- The first over the line wins; then the board as for the ground races.

### Ending

The race that makes fifteen won (DS:0x16be, counted only for a race that is not a rerun)
ends the game. Its board (`3f56:092d`) shows the rank message as usual, then returns
state 15 instead of the signs' 13. The main state table is 1 intro, 2 sign-in, 3
Technology Center, 4-5 (`12e0:0820`, `096a`), 6 warehouse, 7 room loop, 8 (`12e0:09aa`),
9 puzzle, 10-11 race, 12 board, 13 signs, 14 the board after a rerun, 15 the ending, 16
(`12e0:012f`), 17 (`12e0:0141`), and nothing after it.

State 15 (`2fcb:0640`, `engine/ssg/src/warehouse/ending.rs`) plays the movie 0x3000-0x30c9
over the board, with the board's palette: Super Solver tells Morty to take his Cyber Chimps
out of Shady Glen, and Morty flies off in his blimp with the trophy.

- Frames: D records (RunSkipDump, as `pipeline/formats/anim_delta.py`), the first a whole
  320x200 screen. Each comes 0x12 ticks after the last (`152c:0009`).
- Cues (DS:0x236c, four words: type, frame, a, b), checked after a frame is drawn, one per
  frame: 0 waits a more ticks (`152c:0072`; 1460, ten seconds, at frames 15, 17, 19 and
  116, the speech bubbles), 1 plays sound a of x01 0x108d at priority b + 0x3f, 2 stops
  it, 5 plays it looped, 6 ends the table.
- Music x01 0x30ca loops, first with mute list 1. Every 0x250 driver ticks `12e0:00ea`
  counts on from 1: at 2-4 it selects that mute list, at 5 unmutes every channel, and
  after 7 starts over.
- After the last frame the game waits for a key or a click (`198d:02a5`), stops the music,
  clears the building's level in progress, saves, and goes to state 17. State 17 returns
  0, state 18 is the end of the table, and the program ends (`12e0:0b38`).

`SSG_WINS=14` with `SSG_RACE=best` in a building's last level shows it.

### Technology Center

Main state 3 (`12e0:0148`), shown after signing in and from the race board's sign: the map
of Shady Glen where the player picks a building.

- Picture x01 0x1002 with palette 0x1004 and fragment 0xf6; animations 0x1005 and 0x1007
  (the flags and the wind vane); music 0x1020 with mute list 2.
- The vehicles won: x01 0x1003 sub 2 + area, at the positions of its subs 0 (x) and 1 (y),
  for each level up to the building's best (DS:0x4596). Colours 0x53-0x57 become
  0x20 + 5 x DS:0x5c10[area] + 0..4, the colour of the vehicle raced there (set when the
  vehicle is finished, `2dee:055d`).
- Eight hot spots (DS:0x132, 0x16 bytes: x, y, w, h at +2, command at +0x12; the last is
  tried first). Over one, the label x01 0x101f[command - 3000] follows the mouse with its
  arrow at the pointer. 3000 (the booth) signs in again (state 2); 3001 automotive, 3002
  aircraft, 3003 alternative energy go to the level after the building's best
  (state 4, `12e0:0820`), or show message 0x106e when all five are won.
- On arrival with all fifteen races won (DS:0x5c0e), message 0x106d.

### Exit dialog

Esc on the warehouse screens (0x1b in each screen's key table, `4106:00b2`) and the race
board's exit sign open message box 0x1064 with Yes / No (`3f56:0bb6`). A message resource
is a group: sub 0 the title, sub 1 the text, sub 2 a word that is 0 when "No" starts
highlighted. The box (`3f56:0000` lays it out, `3f56:0389` draws it) uses font 0:

- Text wrapped to 280 pixels; box width the widest of text, title, footer + 12, or the
  buttons, plus 10; centred on the 320x200 screen.
- White (colour 0xf), a double black frame 2 and 3 pixels in, a two-pixel grey (7) shadow
  inside the right and bottom edges; the title centred and underlined, the footer
  (DS:0x3e38, "[Esc] to Go Back", glyph 0x1f being the key cap) ruled off above.
- Buttons (labels DS:0x3dea "Yes" / "No", keys DS:0x3e16 `y` / `n`) are the widest label
  + 20 wide and a line + 2 high, 10 apart, right-aligned 6 pixels in (`4034:0000`: rounded
  black frame); the highlighted one is inverted (`4034:016b`). Left / Right move the
  highlight, Enter chooses it, Esc goes back.
- Yes saves the game and ends the program.

The new player hints (`1e3d:0025`, once per game; message resources of type `H` from 0x1043: a
designers' note and the text, each after a 0xff, carriage returns breaking lines) use the
same box without buttons (`3f56:0b1c`), titled "New Player Hint" (DS:0x2462) with the
footer "Press [Enter] to continue." (DS:0x2472, glyph 0x18), and play sound 0x1056
(priority 0x32). The rank message after a race and the Technology Center's messages
0x106d and 0x106e use it too. The game waits while it is up; Enter, Space, Esc or a click
closes it.

### Menu bar

`40a4:0000` puts the bar up from the table at DS:0x4053 (state 5, `12e0:096a`, so over the
warehouse rooms and the tube station; the puzzles' `38e2` put it up too) and takes it down
with the empty table at DS:0x405a (state 8, the Technology Center and the races have
none). The table is a count and a far pointer to 0x14-byte menus: title, title width
0x36, item count, the items' text (a line feed between items), the handlers, the list's
width and the title's x:

| title | x | items (handler) |
|---|---|---|
| File | 0 | Start New Player (`4106:00d7`, S 0x106c), Return to Technology Center (`4106:014f`, S 0x106b), Save & Exit (`4106:00b2`, S 0x1064) |
| Options | 0x36 | Sound & Music (`4106:011e`, S 0x1065), New Player Hints (`4106:00f8`, S 0x1066) |
| Help | 0x6c | About the Game (S 0x105d), Moving Around (0x1060), Building Vehicles (0x105e), Finding Parts (0x105f), Solving Puzzles (0x1062), Challenge Races (0x1061), each `411d:0000` |

- The bar is rows 0-8, black, with the titles from picture group 1 (title i, or i + 3
  while its list is open). A title opens by a click on it (hot spot x, 0, 0x38, 9, id
  0x13b + i), F1-F3 (the same codes) or Alt+H / Alt+F / Alt+O (`198d:01ca` maps 0x123,
  0x121, 0x118 to them). `198d:0106` calls the bar's hook unless DS:0x54e is set.
- The list (`40a4:056c`) is the message box laid out compact (flag 1: the text 4 pixels
  down instead of 6, the frame two pixels higher) at the title's x and y 9, the text the
  list's width wide and 10 x items - 10 + 6 high, with the footer "[Esc] to Go Back".
  Items are 10 pixels apart from y 0xd; the chosen one's row (list x + 4, 0xc + 10 x i,
  the box width - 10, 10) is exclusive-ored with 0xf (`1399:0146`).
- While it is open the game waits (`40a4:020b`): Up / Down move round the items, Left /
  Right and the other titles' keys and clicks go to the next list, the mouse over an item
  chooses it, Enter or a click takes it, Esc or a click on the footer closes the list.
  Clicks elsewhere do nothing.
- A handler that returns non-zero opens its list again: a help resource left with
  "Done", and the exit box left with Esc.
- The confirmations use the Yes / No box; `3f56:0bb6` gives 1 for Yes, 0 for No, -1 for
  Esc. Yes on "Save & Exit" saves and ends the program, wherever the bar is. Yes on
  "Return To Technology Center" and "Start New Player" sets DS:0x130e to 1 or 2, which
  `198d:0106` turns into event 0x17a2 or 0x17a3; only the room loop's key table
  (`12e0:0619`) has them, so in the tube station and the puzzles the answer does nothing.
  In the room loop they set DS:0x455a to 3 or 2 and go to state 16 (`12e0:012f`), which
  saves the game (the level is kept for its building, as the text says) and goes on to the
  Technology Center or the sign-in screen.
- "Do want the sound effects and music on?" (I 1: Yes highlighted) sets DGROUP 0x7c to 0
  for Yes and 1 for No (sound off), copied to DS:0x1ad4; Ctrl+S (0x13, `1cdd:05c8`) flips
  both. 0x7c is DS:0x45cc in the player's record, so the setting is saved with the player
  and taken up when the player signs in; a new player's record takes the one in use.
  The engine keeps sound playing unheard while it is off.

Help resources (`411d:0000`) are groups: I the page count, S the title, then per page an
I picture count and, when there are pictures, an I of their x offsets, an I of their y
offsets and the pictures; then one H text per page (carriage returns break lines, `0xff 3
n 0xff` switches the colour). `3f56:092d` shows them one at a time, the box at 19,14 with
the text 0x104 wide (and wrapped to that width) and 0x78 + 6 high, no footer:

- One page: "Done" (DS:0x3dfe, key PgDn), right-aligned. The first of several: "See Next
  Page" (DS:0x3e02), right-aligned. A middle one "Go Back a Page" and "See Next Page"
  (DS:0x3e06), the last "Go Back a Page" and "Done" (DS:0x3e0e), both centred with the
  second highlighted; PgUp and PgDn are their keys (DS:0x3e24, 0x3e28).
- Pictures are drawn at the box's x + 4 and the text's y - 2, plus their offsets (0xdb,
  2: right of the hand-broken lines).
- Esc leaves the pages (and the menu closes); past the last page the Help list opens
  again.

### Status bar

Segment 1a04 draws the bar under the room (y 165-199, colour 0x16 with a two-pixel line of
0x17 on top). Its pictures are x01 0x1058: the labels `PARTS NEEDED`, `BANANAS` and `SCORE`
at x 218 (y 166, 177, 188), the recycling can at (191, 172) and the left arrow at (2, 173),
drawn mirrored at (178, 173) for the right one. Their palette fragment, and the icon
group's, come before the room's. The numbers use the digits x01 0x105a, 11 pixels apart,
most significant first (`1a04:0058`): 2 digits for parts needed at x 297, 3 for bananas
at 286, 6 for the score at 253. The digits are green (colours 0x18-0x1a) and are
recoloured to the row's colours, from the table at DS:0x131a: 0x10-0x12 (red) and
0x13-0x15 (blue).

- Parts needed (DS:0x4582) starts at word 3 of the part record. It goes down when the
  player picks up a needed kind they had none of, and up when they lose the last one. The
  first time it reaches 0, help message 0x1050 is shown. Bananas are DS:0x457e (10 at the
  start of a building). The score is DS:0x4572 (a long).
- The parts list (`1a04:0348`, `0588`) shows the icons of the carried parts, from x 20 at
  y 168, 4 pixels apart, as many as fit in 0x99 pixels. A part picked up joins the end and
  the list is laid out around it, taking the entries before and after it in turn. The left
  arrow lays it out again from the entry before the first one shown, the right arrow from
  the entry after the last one.
- The name of a part (`1a04:0a11`, font 1, colour 0, wrapped to 0x66 pixels) covers the
  labels when it is picked up or taken from the list. It stays until the bar is drawn
  again: on entering a room, when a part is recycled or lost, or on the first frame a
  direction key is held (`18f5:029b` reads the keys with `198d:02b8`, which sets
  DS:0x16cf, and the frame's `1a04:0b69` then draws the labels and numbers). A number that
  changes in the meantime is drawn over it. Difference: the engine keeps the name of a
  part picked up in a room for 5 seconds or until the next one, whatever keys are held,
  and draws no numbers over it.
- Clicking a part in the list picks it up (`1a04:090e`); it follows the mouse inside the bar.
  Dropping it on the can recycles it (`1a04:0a82`): it gets flag 0x4000, goes back to a
  random room, and help message 0x1049 is shown the first time.
- Sounds (x01 0x105b, `1cdd:0004`, priority 5): 1 when the score changes, 3 recycling, 4
  taking a part from the list, 5 when the banana count changes, 6 scrolling. Sound 0
  belongs to the sound-off switch.
- A solved puzzle adds 4 x 100 points, one with each score tick (`38e2:03bf`, `1a04:0d36`).
  The original counts them on the puzzle's solved panel (x01 0x1091 at y 165), while the
  engine adds them when the puzzle closes, and the score sound plays once in the room.

### New player hints

The H-titled message boxes 0x1043-0x1055 ("New Player Hint", sound 0x1056 at priority
0x32) are shown once for a player: `3060:013b` shows one unless its flag at DS:0x45a4 +
2 x (id - 0x1043) is set, then sets it. The flags are part of the player's record, so they
are saved with the game. The Options menu's "New Player Hints" (S 0x1066, "Do you want the
New Player Hints off?", `4106:00f8`) sets DGROUP 0x52, which is DS:0x45a2 in the player's
record: while it is set no hint shows, but each one asked for still counts as shown.

`3060:0037(id, ticks, flag)` puts a hint off: up to five wait in a list, and each frame of
the room loop (`12e0:0619`) and the tube station loop (`2dee:0c89`) `3060:00bc` takes the
one due first once its time has passed and shows it unless the flag word is non-zero. The
list is dropped when the room loop ends (`3060:01fb`): for a puzzle, the tube station, a
race.

| hint | when | where |
|---|---|---|
| 0x1043 | the terminal opens | `2dee:0c89` |
| 0x1044 / 0x104a | a part picked up that the vehicle does not / does need (put off by 0) | `1834:0cef` |
| 0x1045 | arriving in the tube station with parts on the conveyor (DS:0x7afa) | `2dee:0d1b` |
| 0x1046 | 0x490 ticks into the tube station, unless the player has left it since the building began (DS:0x458a) | `2dee:0d09` |
| 0x1047 | a third part of a kind | `1834:0b95` |
| 0x1048 | 0x2238 ticks (60 seconds) into the room loop, unless the player has come out of a puzzle door (DS:0x458c, `18f5:04cf`) | `12e0:0619` |
| 0x1049 | a part recycled | `1a04:0a82` |
| 0x104b / 0x1055 | entity script command 43 with -1, put off 5 ticks: with chimps (DS:0x4578) / without | `1834:054a` |
| 0x104d | entity script command 43 with the id: the player's hit-by-chimp states 48-51 | `1834:054a` |
| 0x104f | a race lost, on the board | `2fcb:0325` |
| 0x1050 | parts needed reaches 0 | `1834:0d2c` |
| 0x1051 | a banana lands or is eaten with none left | `1834:03de`, `040c` |
| 0x1052 | a puzzle opens (every puzzle module) | e.g. `3b2f:1ed0` |
| 0x1053 | a part put on the vehicle once it is complete | `2dee:0dd1` |
| 0x1054 | the race door before the vehicle is complete | `2dee:0c89` |

Command 43 with -1 is only in state 53 of the six-floor rooms' player script (S 0x1034).
Nothing in the DOS program shows 0x104c ("1st time SS walks over a part") or 0x104e ("1st
time win race").

## Resource index

`re/index_resources.py` finds the resource loader (`14ff:000d`) and every function that passes
its own parameter through to it (22 loaders), then reads the machine code before each of the
272 calls to recover the id: a constant, a table in the data segment, or a family (`base +`
variable, such as `0x350 + area`). `re/index_catalog.py` joins that with ids named inside
other resources (warehouse maps, animation frame groups, part definitions) and runs of ids in
the data segment, and writes `re/index/resources.tsv` (one row per resource: type, shape,
status, what refers to it, first text) and `re/index/README.md` (counts per type, families,
loads not yet resolved, runs of records nothing refers to). The output quotes game text, so
it is not committed; run both scripts to rebuild it.

Results: 1750 of 1897 records are accounted for, and every load site is either resolved or
explained (`MANUAL_SITES` in `index_catalog.py` records what reading each function showed).
Findings so far:

- Part definitions name their picture (G 0x35-0x2f4) and name text (S records in the same
  range, e.g. "red paint") by id.
- Sound loaders (`1cdd:0024`, `012d`, `01e0` and others) add DS:0x5b88 to the id. It is 0 or 1
  depending on the sound device, so each sound or music record (`x01` groups of `C`/`S` or
  `M` sub-records) is a pair: id and id + 1.
- `1473:07d9(first, end, delay, cue table)` plays delta frames first..end-1 as a movie. The
  only movie is 0x3000-0x30c9, the ending, where Morty leaves in his blimp (main state 15,
  `2fcb:0640`: music pair 0x30ca, sound pair 0x108d, delay 0x12, cues at DS:0x236c; see
  Ending). It then clears the building's word at DS:0x459c.
- `3797:100e(a, b, mode)` loads `a + n % 3` and `b + n % 3` (n = DS:0xb124). Its callers pass
  four pairs: D 0x114b/0x114e/0x1151/0x1154 are step scripts (`0x7ffd, x, y, frame, 0`) and
  x01 0x1157-0x1162 their frames, four ramp animations (oil can, sliding disc, sand, paint
  brush), three variants each. They belong to the force (incline) puzzle: n is word 0 of the
  current force puzzle.
- Part definitions headers: word 4 is the palette of the part pictures, word 5 the parts group.
- `2c11:0000` script tables (DS:0x2090, 0x2096, 0x209c, 0x20a2) list the intro animations.
- `17ab:0083(offset, segment)` loads by id only when the segment is 0; otherwise it takes a
  far pointer into a record already loaded.
- The "forms of energy" matching puzzle (module 33cd) keeps its 28 puzzles in code:
  `33cd:1274(n)` fills them through a jump table with immediate stores.
  `re/dump_energy_puzzles.py` walks each case and prints the puzzle:
  - The left column (DS:0xadb8, four 26-byte entries) holds energy forms 0-7: mechanical,
    light, chemical, electrical, heat, nuclear, potential, kinetic.
  - The right column (DS:0xad70, four 18-byte entries; the game's 22fc:0x6820) holds picture
    sets, with word k + 1 set when the picture is an example of form k.
  - DS:0xae8a holds the number of matches.
  - A picture set is four records from 0x1098 on: small frames, large frames (87x35) and two
    `I` records.
  - Background 0x1093/0x1094. Form explanations (the hints) are the `T` sub-records of 0x1130;
    the instructions are S 0x1131/0x1132.
- Still open: most remaining `I` records, hint texts (`H`), and 147 records nothing refers to
  yet (package sprites 0x332/0x343 are set as constants in code, not loaded through a loader).

## Puzzles

There are eight puzzle types, each run by its own overlay module. `re/dump_puzzles.py` splits
each type's data into puzzles (221 in all); `--json` prints everything.

| type | module | where the puzzles are | puzzles | decoded |
|---|---|---|---|---|
| energy | 33cd | code: jump table in `33cd:1274` (`re/dump_energy_puzzles.py`) | 28 | yes, playable |
| force (incline) | 3797 | exe data DS:0x2c62, 30 bytes each, read by `3797:030c` | 30 | yes, playable |
| gear | 3b2f | F 0x2002 + n: 23x12 peg grid, u16 count, 20-byte objects | 31 | yes, playable |
| simple machines | 3938 | F 0x206d + n, 1392 bytes | 20 | yes, playable |
| jigsaw | 3a4a | F 0x209c + n: ten 18-byte piece records; pictures in group 0x2088 + n | 20 | yes, playable |
| electricity | 3083 | F 0x20bf + n, 280 bytes | 30 | yes, playable |
| balance | 32fe | D 0x211b: u16 count, 42-byte entries (sidebar counts, right-arm stacks) | 32 | yes, playable |
| magnet | 35bb | D 0x11a1: 30 outline counts, then 320 bytes each of (x, y, direction, horseshoe) outlines | 30 | yes, playable |

The modules were matched by their instruction texts (for example T 0x214d "Balance the
scale.", T 0x11c5 "Arrange the magnets..."). `38e2` draws the "You solved the puzzle"
screen. Gear objects are (type, anim, x, y, bar length, 5 more words); types follow the
Win32 tool `gear.py` (small and large gear, bars with and without teeth, crank, four
buttons), with x = -99 for a gear in the sidebar. Force puzzle words: 0 picks the ramp
animation variant, 1-8 are on/off switches, 10 is the incline (group 0x1139 + w10).
The Win32 version keeps most puzzles in code (one switch case per puzzle); field names
there (reverssg `ssgwin32.exe.c`) are the best guide for the undecoded types.

### Energy puzzle in the engine

`engine/ssg/src/energy.rs` plays the energy puzzle. The engine reads the 28 puzzles from
the player's own `ssg.exe`: it finds the overlay by its dispatch code
(`cmp bx, 0x1b; jbe; jmp; shl bx, 1; jmp cs:[bx + table]`) and follows each jump-table
case, collecting the `mov [addr], imm` stores. The screen layout comes from DS:0x285a-0x2a00:
click regions, picture and dot positions, the label edge, and the form names. The
rules follow the Win32 version:
- The pencil joins a form to a picture once, and the box shows how many lines are left (0x1097 plus digits 0x204f).
- The eraser removes a line.
- HINT shows the explanation of each form on the board (the `T` sub-records of 0x1130).
- Check passes when every line is right and all matches are drawn; the solved text is S 0x2000.

Not reproduced yet:
- the per-picture check animations and their sounds (wrong lines flash, then disappear);
- the pencil and eraser cursors (a frame marks the tool in use).

P opens a puzzle from the warehouse. `SSG_SHOT_PUZZLE` captures a scripted session (see
`main.rs`).

### Gear puzzle in the engine

`engine/ssg/src/gear.rs` plays the gear puzzle (DOS module 3b2f). The DOS decompile of that
module is mostly broken, so it was read from the disassembly; the Win32 version names the
same routines (`gear_*_handler`).

- **Data (F 0x2002 + n):** 276 grid bytes (23 x 12, 1 = axle), u16 object count at 0x114,
  20-byte objects from 0x116: type, frame, x, y, length, then run-time words (direction,
  visited, saved frame and position). Object 0 is the crank.
- **Coordinates:** gears and the crank sit on grid points 9 px apart (point (x, y) at
  (x * 9 + 0x60, y * 9 + 0x27)). Bars and buttons count along their axis in thirds of a
  point, and a bar's length counts 6-px pieces.
- **Pictures:** background 0x2021 with palette 0x2022; gears 0x2023 (small, 6 frames) and
  0x2024 (large, 8); crank 0x2026 (24 frames, 0x2025 while turning); buttons 0x2027; count
  digits 0x2028; bar pieces 0x2029. The positions come from `3b2f:024f`.
- **Picking up and putting down (`3b2f:0a22`, `0b18`, `0c2b`):** a gear goes on the axle
  under it. It is refused if it is too close to the crank or another gear (squared point
  distances at DS:0x36e2). If it meshes with a gear (offsets at DS:0x36ea) and their teeth
  would collide, it is turned one frame.
- **Cranking (`3b2f:19bf`, `185c`):** each step of the crank spreads through the handler
  table at DS:0x3902. Meshing gears turn opposite ways, gears move racks they touch, racks
  turn gears, bars push the bars in front of them, and a bar end presses or releases a
  button. A step that pushes a part two ways at once is undone.
- **Solving:** when the crank is let go, the puzzle is solved if every button is pressed
  (`3b2f:0000`). Otherwise everything springs back (`3b2f:1e46`).
- **Screen:** HINT shows T 0x202b + n, and the instruction line is T 0x202a.

Differences from the original:
- The original moves the mouse pointer onto the crank handle after each step. The engine
  can't move the pointer, so the crank turns toward the pointer's angle, one frame per
  game frame.
- A held gear is drawn centred under the pointer; the original keeps the pointer at the
  picture's corner. Where the gear lands relative to the picture is the same.
- Drawing is not clipped to the board.

Tests:
- Puzzle 1 is solved by putting the large gear on its axle, and not without it.
- A search over gear placements solves 28 of the 31 puzzles.
- Puzzle 22, an open field, is solved by a chain of small gears.
- Puzzles 25 and 26 (four racks on an open field) are too large for that search. A
  search that lays a chain of gears to each rack the crank does not reach, in every order
  and with both directions, solves each of them with 12 gears.

### Jigsaw puzzle in the engine

`engine/ssg/src/jigsaw.rs` plays the jigsaw puzzle (DOS module 3a4a, read from the
disassembly; the Win32 version differs: it keeps its piece offsets in code and snaps at
20 px).

- **Data:** F 0x209c + n holds ten 18-byte piece records (x, y, width, height, picture
  pointer, offset of the piece in the finished picture as two bytes, group, placed flag).
  Group 0x2088 + n holds the piece pictures and, last, the finished picture in colour.
- **Screen:** background 0x2084 with palette 0x2085, box lid 0x2087 at (5, 82), pieces
  left (digits 0x204f) at (37, 130). Regions: board (93, 14, 219, 142), box (5, 82, 80,
  62), HINT (26, 13, 35, 15). The instructions are T 0x20b0; the hint is T 0x20b1 with
  `%s` replaced by the machine's name from the far pointer table at DS:0x357c.
- **Rules:** clicking the box takes a random piece that is not on the board (`3a4a:0780`).
  A held piece stays inside the board. When it is dropped (`3a4a:037d`) and its place in
  the finished picture is within 10 px of the place another piece implies, it snaps there
  and the two groups merge (`3a4a:071d`). Its whole group then slides to the new place in
  5 steps, pushed back inside the board if needed (`3a4a:05b8`). Clicking a piece on the
  board picks it up; the smallest piece under the pointer wins. The puzzle is solved when
  every piece shares piece 0's picture origin (`3a4a:08f6`); the coloured machine is then
  revealed from the top, 5 rows at a time.
- **Differences:** the held piece is centred under the pointer.
- **Tests:** snapping, merging, pushing a group back onto the board, and all 20 puzzles
  going together.

### Balance puzzle in the engine

`engine/ssg/src/balance.rs` plays the balance puzzle (DOS module 32fe).

- **Data:** D 0x211b: u16 count, then 42 bytes per puzzle: how many weights of each of
  the six kinds the sidebar holds, then three slots for each right-arm hook (-1 = empty).
  The kinds' values (1, 2, 3, 4, 5, 10), sidebar places and click regions are at
  DS:0x25cc; the hook positions for each of the eleven tilts at DS:0x2638; the weights'
  x offsets at DS:0x27f0. The engine reads these tables from the player's `ssg.exe`.
- **Pictures:** background 0x2119 with palette 0x211a, scale 0x211e-0x2128 (tilt -5 to
  5) at (53, 14), stack link 0x211c, empty hook 0x211d, weights 0x2129 (sidebar),
  0x212a (left arm), 0x212b (right arm), count digits 0x212c. Hints are T 0x212d + n,
  the instructions T 0x214d.
- **Rules (`32fe:04f0`):** each side weighs value x distance from the centre. A level
  scale tips to the heavier side. A tipped scale swings over when its low side is no
  longer heavier, more slowly the closer the sides are, and comes level when they are
  equal, which solves the puzzle. The player hangs up to three weights on each left hook
  and takes back the lowest one by clicking the hook.
- **Tests:** the reactions, full hooks, and a search showing every puzzle can balance.

### Force puzzle in the engine

`engine/ssg/src/force.rs` plays the force (incline) puzzle (DOS module 3797). All its
tables are read from the player's `ssg.exe`.

- **Data (DS:0x2c62, 15 words each):** incline (0-2 adjustable, 3-5 fixed), the four
  tools offered (oil, sand, rag, brush), the four balls offered (words 7, 8, 5, 6 for balls
  0-3), starting gravity (-1 = no lever), the glowing hole, then the required incline
  (6 = any), surface (4 = any), ball (5 = any) and gravity (4 = any).
- **Distance (`3797:0b58`):** DS:0x3000[ball + surface + gravity + incline + force - 1],
  with the terms at DS:0x2fe6, 0x2fee (the fourth ball always counts 2), 0x2ff4 (normal
  without a lever) and 0x2ffa. Distances 4-11 are holes 0-7; below 4 the ball rolls back;
  12 flies past.
- **Shot (`3797:0c33`):** the climb follows DS:0x3168 with y per incline group
  (DS:0x3170, 0x321a, 0x32c4); the flight follows per-distance far pointers (x at
  DS:0x3110, y at 0x3134, 0x31e6, 0x3290). The requirements are checked after every shot
  (`3797:023c`).
- **Tools:** oil and sand replace each other; the rag removes oil, the brush sand. Each
  plays its step script (D 0x114b-0x1156: `0x7ffd x y frame 0` moves, `0x7ffe` shows,
  `0x7fff` ends) with frames from x01 0x1157-0x1162, chosen by incline % 3.
- **Controls:** the plunger is dragged right, one notch per 3 px (0-7); the gravity lever
  follows the pointer, or a label is clicked; clicking the upper or lower part of the
  incline makes it steeper or flatter.
- **Pictures:** these groups store their pictures as `P` sub-records with raw (version 0)
  LPX data, whose key colour marks the background. The frame lister and the decoder
  handle both.
- **Into the hole:** on the last flight step the ball is drawn only inside a clip of left
  edge DS:0x3044[d], top 0x11 and bottom edge DS:0x3054[d] (`3797:0c33`; both tables are
  indexed by the distance, so they run past their 8 entries), so it sinks into the hole.
- **Tests:** every puzzle has a solving setting; shot paths; tool script parsing.

### Magnet puzzle in the engine

`engine/ssg/src/magnet.rs` plays the magnet puzzle (DOS module 35bb). Every table is read
from the player's files.

- **Data:** D 0x11a1 holds 30 target counts, then 320 bytes per puzzle of 8-byte outlines
  (x, y, direction, horseshoe). Puzzle n uses data index DS:0x2ae4[n] - 1 and hint
  T 0x11a6 + DS:0x2ae4[n]. The sidebar counts are at DS:0x2a8a (three bytes per data
  index: bars and the two horseshoe kinds, whose poles are swapped).
- **Poles (DS:0x29fa):** six points per kind x 4 + direction; points 0-2 are one pole and
  3-5 the other, -1 unused.
- **Forces (`35bb:06ba`, `35bb:08ae`):** every pole of a magnet feels every pole of every
  other magnet nearer than 18 pixels, (18 - d)^3 along the line between them, away from a
  like pole and toward an unlike one. A pole one pixel from an unlike pole along an axis
  makes the magnet stick. The other magnet's unused points are not skipped, so they count
  as a pole at (x - 1, y - 1), as in the original.
- **Movement (`35bb:0efc`, `35bb:113c`):** after a magnet is put down or picked up, up to
  16 rounds of four steps, 4 ticks each. Each step moves a magnet one pixel across when
  its gathered force passes 512 (64 on odd steps, 1 on step 1), then one pixel down when
  its force passes 64 (16, 1). Magnets never leave the table or overlap, and a magnet
  whose like pole touches another is nudged.
- **Solved (`35bb:16f7`):** every outline has its own magnet of the right shape within
  4 pixels; bars match either way round.
- **Controls:** click a sidebar magnet or one on the table to hold it, ROTATE (or the
  right button) turns it, click the table to put it down or the sidebar to put it back.
- **Differences:** the pointer is not moved to the magnet's corner, the
  magnet keeps its place under the pointer instead.
- **Tests:** pull, push and placement rules; every puzzle can be laid out one magnet at
  a time with the magnets moving after each.

### Electricity puzzle in the engine

`engine/ssg/src/electricity.rs` plays the electricity puzzle (DOS module 3083).

- **Data (`3083:22bf`):** F 0x20bf + n holds 140 words: sidebar counts (battery, bulb,
  switch, junction, wire), up to 15 piece kinds (5 ends the list), their x and y, then
  for terminals 0, 1 and 2 of each piece the piece and terminal wired to it (99 = none).
  Pieces from the data cannot be moved. Hint T 0x20dd + n, instructions T 0x20fb + n.
- **Terminals (`3083:1f35`):** each kind's terminals have a click box, a wire point, a
  terminal picture offset (x02 0x20b8 near the top, 0x20b9 otherwise) and a reach; a
  piece put down with a terminal reaching a free terminal of another piece joins it
  (`3083:1850`).
- **Loops (`3083:0129`, `04c7`):** from a piece's terminal 0 the original walks the wires,
  trying each piece's terminals in turn after the one it came in by, and records every
  new way back to the piece's other terminal (at most 10). A battery is shorted when a
  loop through it has no load, or only junctions and batteries all facing the same way.
  A bulb lights when a loop without an open switch holds a working battery, no loop
  bypasses it with bare wire, and every battery on its loops faces the same way.
- **Solved (`3083:2196`):** no battery, bulb or switch left in the sidebar, every bulb
  lit, every battery and closed switch on a bulb's loops, and opening a switch (or all
  of them) puts a bulb out. It is checked after a switch is flipped and after a wire is
  laid or picked up, as in the original. Emptied slots keep their kind, as there.
- **Controls:** click a sidebar piece and then the board; click a placed piece to take
  it back; click the spool, a free terminal and another free terminal to lay a wire
  (any other click on the board puts the wire back); click a wire to pick it up; click a
  switch's lever to flip it.
- **Differences:** no cursor changes over terminals; the wire colour is
  palette index 1.
- **Tests:** a loop lights a bulb; an open switch and a bare wire across the bulb put it
  out; touching terminals join; taking pieces and wires back; every puzzle loads and the
  first solves with one wire.

### Simple machines puzzle in the engine

`engine/ssg/src/simple.rs` plays the simple machines puzzle (DOS module 3938).

- **Data:** F 0x206d + n, 1392 bytes: eight sidebar counts, the machine's x and y, then
  ten 138-byte parts (x and y of the part filled in, six 22-byte regions with kind 2 =
  unused, and the simple machine it takes; 8 = none). x01 0x2059 + n holds the machine,
  the machine glowing and each part filled in. DS:0x3402 holds each kind's sidebar
  position, count position and hot spot; DS:0x347a/0x348a its animation offset.
- **Pieces:** x01 0x2050 holds the placed pieces; x01 0x2051 + kind each kind's
  animation, whose first frame is its sidebar picture. A piece goes down with its top
  left where it is drawn, inside the board (`3938:0233`); clicking a placed piece picks
  it up again, topmost first.
- **CHECK (`3938:054d`):** each piece whose hot spot lies in a region of an unfilled part
  of its kind plays its animation (40 ticks a frame) and fills the part; the others go
  back to the sidebar in five steps. All parts filled solves the puzzle.
- **Hint (`3938:0b59`):** the introduction T 0x2083 for the first three puzzles, then the
  text from x01 0x2081 for each kind in the sidebar.
- **Differences:** the finished machine glows for a moment instead of being
  grown back from the middle.
- **Tests:** every puzzle's sidebar matches its parts; matching by kind and region.

### Sound and music in the engine

Each puzzle module loads one sound group (`3924:0020`, thunk `1e65:0020`): 0x11c6 balance,
0x11c8 gear, 0x11ca simple machines and jigsaw, 0x11cc electricity, 0x11ce force, 0x11d0
magnet, 0x11d2 energy. Like every sound record it is a pair: the id is the PC speaker
version, id + 1 the AdLib (OPL2) version, which the engine plays. Each sub-record is a
`BMF\x1a` file (`tlc::bmf`), played by a port of the AdLib driver in segment 1bb4:

- The driver runs on every second timer tick, 1193182 / 8192 / 2 = 72.8 Hz.
- Header: +0x0e channel flags (4 bytes per channel, bit 7 = used), +0x52 section count
  with (start, next, transpose) words, then the instrument count and offsets to 11-byte
  instruments (modulator 0x20/0x40/0x60/0x80/0xe0, the 0xc0 byte, carrier registers).
- Events, each followed by a delay byte (0xff: a word follows): `8c` key off, `9c`-`bc`
  note and level (the level goes to the carrier's 0x40 register), `cc`-`dc` program
  change, `ec` pitch bend, `ff` meta (type 1 ends the section). The note is note +
  transpose + bend - 12, clamped to 0..0x5f, through the F-number table at DS:0x1852.
- Rhythm mode is on: channels 6-10 are bass drum, snare, tom, cymbal and hi-hat.

- Every sound shares the one chip. Each channel has an owner (DS:0x15d8). A sound that
  starts takes each channel it uses from a sound of lower priority, which plays on
  silently there (flag bit 1); it is itself silent on a channel held at the same or
  higher priority. When a sound stops, each of its channels goes to the loudest sound
  still playing that uses it, whose instrument is loaded again (`1bb4:077c`). The game can
  also mute single channels (bit 0, `1bb4:0f01` / `0f50`).
- A callback (`1bb4:0be5`) runs when a sound has played a set number of ticks of a
  section; the count starts again with each section.

The puzzle code calls play (`1e65:00ae`, index and priority), loop (`00cb`), stop (`00e8`),
stop all (`00fc`), set transpose (`0124`, the balance swing) and wait (`005b`). `38e2:0299` plays one of four
fanfares at random when a puzzle is solved, and `38e2:03bf` then plays the score tick
four times. Every module also has a hint and an exit sound:

| group | hint | exit | fanfares | score tick |
|---|---|---|---|---|
| 0x11c6 balance | 11 | 12 | 2-5 | 13 |
| 0x11c8 gear | 9 | 10 | 5-8 | 11 |
| 0x11ca simple machines, jigsaw | 18 | 21 | 3-6 | 22 |
| 0x11cc electricity | 11 | 12 | 7-10 | 13 |
| 0x11ce force | 10 | 15 | 11-14 | 16 |
| 0x11d0 magnet | 4 | 10 | 6-9 | 11 |
| 0x11d2 energy | 38 | 48 | 39-42 | 49 |

The other sounds of each puzzle are listed at the top of its source file in
`engine/ssg/src`.

Outside the puzzles, segment 1cdd loads sounds: `012d` a group (its handle is the
*scene* group at DS:0x34f4), `0024` a piece of music, `01e0` a single sound. `03c9` plays
a scene sound at the given priority + 0x3f, so a scene sound always takes channels from
the music, which plays at priority 0. A piece of music is an x01 group of settings
records, an empty record, then the BMF. Settings start with their type: 1 a list of
channels to mute (`0423` picks the n-th list; 0 unmutes all), 3 a priority, 4 a callback
period read from +2.

| screen | music | scene sounds | what plays |
|---|---|---|---|
| intro (`2c11:0913`) | 0x1020 | 0x1022 | 12 and 13 with the two title pictures (`043f`); actor scripts; all stop after the third part (`05cf`) |
| sign-in (`2caa:1382`) | 0x1020 (DS:0x98), mute list 1 | 0x102f | 0 for every character typed (`082e`); the music plays on until a building is entered (`12e0:0820`) |
| rooms (`12e0:0619`, `1622:0411`) | 0x35f + 2 * building | 0x1039 | entity scripts (player, chimps, bananas) |
| tube station (`2dee:1a90`) | 0x27, mute list 1 | 0x29 | 10 on arrival; the room music stops |

- Room music (`1622:0411`, `03b6`, `0346`): rooms 1-3 use mute list = room, later rooms
  list 4. Channels 4 and 5 are muted, and one comes back when a chimp is in the room:
  channel 4 on levels 1-3 of a building, 5 on levels 4 and 5 (DS:0xa01c counts the chimps
  per room). The music starts if it is not playing, with section 0's transpose from
  DS:0x10e + 6 * building. Its callback (`12e0:007f`) fires once per pass (the period at
  DS:0xa06 + 2 * building is the length of the section: 1260, 3555 and 2119 ticks) and
  steps through six transposes at DS:0x10e + 12 * building + 2 * i. Going into a puzzle
  stops the music (`12e0:09aa`).
- The tube station music would switch to its second mute list on the second callback
  (`12e0:00bd`). Its type-4 record is `04 1b 05` (0x051b = 1307 ticks, the length of the
  section), but `1cdd:0024` reads the word at +2, which runs into the next record's header:
  0x4905 ticks, longer than the section. So the callback never fires and the music keeps
  its first list. The engine reads the record the same way.
- Animation scripts (`174b:019b`) and entity scripts (command 36, `1834:04a7`) play sound
  a of the scene group: the high byte of b loops it and the low byte is the priority.
  Entity scripts play only for entities in the room on screen, and only if the sound is
  not already playing. Command 37 (actors: -37) stops a sound, and actors' -45 waits for one.
- The global group 0x105b (`1cdd:0004`) holds the status bar's sounds (see Status bar).
- Not used by the engine yet: the sound-off switch `1cdd:05c8`, which loops sound 0 of
  0x105b over every channel at priority 0x7f, the screen-wipe sounds
  (`1473:0479`: 0x1039 sound 25 on, looped at priority 10).

The engine runs this driver port (`tlc::bmf::Driver`) with the `oplon` OPL2 emulator (MIT)
on the audio thread through `cpal`, so channel sharing, mutes and callbacks behave as in
the original. Without an audio device the driver runs silently on the game's clock.
Differences: waits for a sound to end do not block the game (the solved message shows at
once and the score ticks follow one another; an actor waiting on -45 waits alone); the
energy puzzle's per-picture check sounds are not played. `SSG_SOUND_WAV=<dir>` writes every
sound and one pass of each piece of music as WAV files, `SSG_SOUND_LOG=1` prints each sound
and piece of music as it starts, `SSG_MUTE=1` turns sound off and `SSG_SOUND=1` turns it on
during captures.

### Puzzle doors

Doors have no puzzle of their own. The puzzle scene (`38e2:0000`, main scene 9) picks
one each time the player walks into a closed door:
- **Type:** chosen at random, `rand() * 8 / 0x8000` (`38e2:01e8`). The order is that of
  the dispatch at `38e2:00d4`: electricity, simple machines, jigsaw, gear, balance, force,
  energy, magnet. Puzzle counts per type are at DS:0x3334.
- **Puzzle:** one of the first three unsolved puzzles of that type, at random. A type with
  none left is drawn again. Once fewer than five puzzles are unsolved over all types, any
  puzzle of the type can come up (`38e2:019e`, `38e2:0202`).
- **Solved flags:** the module's result goes into DS:0x45d0 (8 types x 33 words).

A puzzle door is one end of a passage between a hub room and a side room. Word 9 of the
static object holds the destination room in its low 4 bits and a pair number from bit 6
up; the other end is the door in the destination room with the same pair number and kind
7-11 (`1622:087f`). Kind 7 is closed (collision 0x8), kind 9 open (collision 0x4).

When a puzzle is solved, `12e0:0a24` opens both ends:
- kind 9, collision 0x4;
- picture 0x30e (782) in large rooms or 0x33c (828) in small ones.

With Enter on the solved message (DS:0xb144) the player comes out of the other end. The engine also goes through on a click on the message (not in the original, where a click seems to leave the player in front of the door). An
open door always leads to its other end.

The engine follows all of this (`puzzles.rs`, `Warehouse::solve_door`). All eight puzzle types are
playable. As in the original, the solved puzzles are kept with the player's saved game
(DS:0x45d0, `save.rs`). The scene does nothing else on a solve (`38e2:0000`, `38e2:00d4`):
no part or other reward beyond the open doors and the points.

## Animation
- **Timing**: the PIT is set to 1193182 / 8192 = 145.65 Hz. A game frame is 4 ticks (about 36.4 fps). Seconds are converted with `* 146`.
- **Animation definition** (`A`, also some `S` records), run by `174b:001a`:
  - 25-word header: word 0x0c = frame group, word 0x16 = sequence count n. Then n far-pointer slots.
  - Each sequence: 5-word header (word 0 = speed: frames between steps minus one, word 4 = step count), then 5-word steps `op, a, b, flags, slot`.
  - `op >= 0` shows that frame at base + (a, b) and ends the tick; flags bit 15 hides it.
  - Commands: -1000 end (removed), -2 hold last frame, -1 restart, -4 goto a, -8 hide, -14/-15 set base x/y,
    -12 add to x, -34/-35 random x/y in [a, b), -36 play sound a, -37 stop sound, -45 wait for sound, -39 sleep a seconds.
- **Script table** (in the exe data segment, run by `2c11:0000`): `count, far ptr` to count lists of words.
  A positive word starts that animation and waits for it to finish; `-2 n` waits n frames; `-1` ends the channel.
  Channels run in parallel and are drawn in channel order. The opening uses DS:0x2090, 0x2096, 0x209c and 0x20a2.
- **Screen buffers**: rows 0-199 are the visible screen, rows 200-399 a saved copy. `1399:02a2` saves a rectangle and `1399:0233` restores it, which is how title text is cleared.
- **gizmo004.dat** is a bare picture: u16 w, u16 h, then raw pixels (280x163).

## Prior art

The Win32 build has been studied in depth; its formats mostly match the DOS files once
pointer and entry sizes are adjusted. Copies are cloned into `tools/prior/` (not committed).
- widgets_and_doodads (ArcaneNibble, ISC): tools and notes for the Win32 v1.12 data, including warehouse maps (`area.py`), entity scripts, parts and races.
  - https://github.com/ArcaneNibble/widgets_and_doodads

- reverssg / ssgdecomp: reverse engineering and decompilation of the Win32 build (`ssgwin32.exe`).
  - https://codeberg.org/shuppy/reverssg
  - https://codeberg.org/shuppy/ssgdecomp
- mrcrowbar: its `supersolvers` module covers a different TLC codec. It does not match these files.
