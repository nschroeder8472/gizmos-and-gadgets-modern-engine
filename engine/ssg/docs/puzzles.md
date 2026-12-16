# Puzzles

There are eight puzzle types, each run by its own overlay module, 221 puzzles in all.

| type | module | where the puzzles are | puzzles | decoded |
|---|---|---|---|---|
| energy | 33cd | code: jump table in `33cd:1274` | 28 | yes, playable |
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
The Win32 version keeps most puzzles in code (one switch case per puzzle).

## Energy puzzle in the engine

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

## Gear puzzle in the engine

`engine/ssg/src/gear.rs` plays the gear puzzle (DOS module 3b2f). The Win32 version names
the same routines (`gear_*_handler`).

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

## Jigsaw puzzle in the engine

`engine/ssg/src/jigsaw.rs` plays the jigsaw puzzle (DOS module 3a4a; the Win32 version
differs: it keeps its piece offsets in code and snaps at 20 px).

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

## Balance puzzle in the engine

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

## Force puzzle in the engine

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

## Magnet puzzle in the engine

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

## Electricity puzzle in the engine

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

## Simple machines puzzle in the engine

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

## Puzzle doors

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
