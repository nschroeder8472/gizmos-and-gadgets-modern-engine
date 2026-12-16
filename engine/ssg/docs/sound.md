# Sound and music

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
