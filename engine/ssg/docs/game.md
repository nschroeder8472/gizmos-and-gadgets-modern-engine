# Game behaviour

How the original game behaves, as the engine reproduces it. Addresses like `3f56:0389` are
segment:offset locations in the original DOS program; `DS:` offsets are in its data
segment. Puzzles are in `puzzles.md`, sound and music in `sound.md`, resource ids in
`resources.md`.

## Game flow
- **State runner** `12e0:000f` walks a table of far function pointers; each returns 0 (next), -1 (stop), -2 (back) or a new index.
- **Main table** DS:0xC2: 1 intro (`2c11:0913`), 2 sign-in (`2caa:1240`), 6 warehouse (`2dee:1a90`), 7 the room loop (`12e0:0619`), then races and puzzles.
- **Intro table** DS:0x20A8: title, dawn, six story pages (text 1019-101e), chimp animation, city, sign-in prompt.

## Warehouse player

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
