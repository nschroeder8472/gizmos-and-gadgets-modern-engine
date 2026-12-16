# tlc: format notes

Readers for the DOS resource formats of *Super Solvers: Gizmos & Gadgets* (1993), and the
notes behind them. The Python extraction in `pipeline/formats/` reads the same formats;
`tests/against_python.rs` checks the two agree.

## Executable
- **ssg.exe** is built with Borland C++ 1991, large model, with VROOMM overlays (`FBOV` at file 0x1ba00).
  - There are 35 overlay stubs, flagged 3 in the linker segment table at file offset 0xF030.
  - Overlay fixups store `segment-table index * 8`, not a segment value.
  - DGROUP is segment 0xEA7. The game uses VGA mode 13h.
- **Resource loader** is at 0x4FF:0x0D. A resource id is `(archive << 12) | index`.
  - The archive table is at DS:0x550 (gizmo000-003).
  - The cache loader applies a group's leading `P` sub-records.
- **Picture with palette** is `0x473:0x399 (image_id, palette_id)`. The palette is usually `image_id + 1`.
- **Power-on palette** is at DS:0x24E (768 bytes of 6-bit RGB). Every later palette fragment overwrites part of it.

## Archives and codec
- **MR archive**: `MR<n>\x1a`, then a u32 offset table. Record i starts at `offs[i] + 4`:
  `u8 type, u8 compressed, payload`.
- **Codec** (0xB48:0x2AA) is LZ77 plus canonical Huffman:
  - There are 286 literal/length symbols, with 4-bit code lengths.
  - Distances use a 12- or 13-bit window: a Huffman-coded high part plus 6 raw bits.
  - Full details are in `tlc_mr.py`.

## Images and palettes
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

## Text and players
- **Font** (`fnt\x1a`): flags (bit 0 = 1-bit glyphs), count, height, spacing, then per code `y_offset, width[, len, glyph]`. A glyph is `full_bytes, extra_bits, u16 rows` then LSB-first rows. Space advances 3; line height is height + 1.
- **Text escapes**: `ff cmd .. ff` inside strings (font, centring, underline); `\x18` is the Enter-key icon in font 0.
- **players.dat**: `USR\x1a`, u16 0x0c, u16 count, then 99 slots of `name[16], score (two words), record`; per-player records follow at 0x8a0, 0x16bd bytes each: the memory image of DS:0x4562-0x5c1f (name, u32 score 0x4572, record 0x4576, area 0x4590, building 0x4592, level 0x4594, best level per building 0x4596, level in progress 0x459c with its state at 0x47e0 + building x 0x6ba, puzzle results 0x45d0 (8 x 33 words), races won 0x5c0e, vehicle colour per area 0x5c10). The shipped file holds 99 fresh records (all zero but the record number and -1 for building and best). The engine saves (`2b5a:01ea`) after each race, on choosing a building, on signing out and on exiting, writing the fields it keeps over the record as read. Signing in loads the record (`2b5a:0198`): score, best levels, races won, vehicle colours, solved puzzles.
- **Level in progress**: quitting from a level (the exit dialog's Yes, `12e0:09aa`) keeps it in the 0x6ba bytes of its building and sets the building's word at 0x459c; the race at the end of the level clears it (`2fcb:0640`), and choosing the building in the Technology Center takes it up again (`12e0:0820`). The layout is the Win32 version's `save_file_per_building_data`: +0x000 the ten words DS:0x457c-0x458f (station flag, bananas, the station's return room, parts needed, needed parts on the vehicle, vehicle bonus given, paint or -1, two hint flags, a random choice); +0x014 per part definition (150) the entity carrying it (-1 none, 0 player, 2.. chimps) and its flags (`153f:0385`); +0x26c per room, per puzzle door, its object kind (7 closed, 9 open); +0x302 per room the package count, then x, floor and part (1000 bananas) per package (`1622:0fb3`); +0x492 words 10-0x20 of the 12 entities (x, y, state, room, floor, previous state, ..., disabled at word 11; `1834:0b5e`). The engine writes the player coming down the pipe when quit in the tube station, and keeps words it does not model from the state it resumed. The player and the chimps are written as they are: state, script step (word 7 of the 23, entity word 0x11), puzzle-door timer (word 8, entity word 0x12) and collision flag, and for the player its safe frames after a chimp hit (word 21, entity word 0x1f); taken up again, each goes on in its state from that step, as `1834:0b95` does, with what the state needs (the side door's room, the hole, the package, the vent, trampoline or paddle under it) found again as on entering it. A state the script lacks or leaves empty leaves the player standing, or sends a chimp walking.
- **Hotspots** (DS:0x20f0 etc.): `flags, x, y, w, h, ?, ?, ?, press code, hover code, ?, picture group`. Button groups hold normal, pressed and disabled frames.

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
