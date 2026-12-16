# Resource notes

What the game's resource ids are used for, as far as known.

1750 of 1897 records are accounted for.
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
  Each case holds one puzzle:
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
