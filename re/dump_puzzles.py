"""Dump the puzzle data of all eight puzzle types (DOS version).

Where each type keeps its puzzles (module = the overlay code segment that runs it):

  type             module  data                                         puzzles
  energy           33cd    code: 33cd:1274 jump table (dump_energy_puzzles.py)   28
  force (incline)  3797    exe data DS:0x2c62, 30 bytes each                     30
  gear             3b2f    F 0x2002 + n: 23x12 dot grid, count, 20-byte objects  31
  simple machines  3938    F 0x206d + n, 1392 bytes each                         20
  jigsaw           3a4a    F 0x209c + n, 180 bytes each                          20
  electricity      3083    F 0x20bf + n, 280 bytes each                          30
  balance          32fe    D 0x211b: u16 count (32), then 42-byte entries        32
  magnet           35bb    D 0x11a1: 30 u16 counts, then 30 x 320-byte entries   30

Only energy and gear are decoded field by field; the other types are split into their
puzzles with the fields named where the code shows their use. Win32 names (reverssg) are
given as hints in comments.

usage: python re/dump_puzzles.py [type] [--json]
"""
import json, struct, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RAW = ROOT / 'extracted' / 'raw'
DGROUP = 0xEA7

def record(rid):
    """Payload of a plain (non-group) record."""
    p = RAW.glob(f'{rid:04x}_*.bin')
    p = [x for x in p if x.name.count('_') == 1]
    return p[0].read_bytes()

def words(b, off=0, n=None):
    n = (len(b) - off) // 2 if n is None else n
    return list(struct.unpack_from(f'<{n}h', b, off))

def exe_data(off, size):
    d = (ROOT / 're' / 'ssg_flat.exe').read_bytes()
    img = d[struct.unpack_from('<H', d, 8)[0] * 16:]
    return img[DGROUP * 16 + off:DGROUP * 16 + off + size]

GEAR_TYPES = ['small gear', 'large gear', 'h bar', 'v bar', 'h bar teeth', 'v bar teeth',
              'crank', 'button right', 'button left', 'button up', 'button down']

def gear():
    """23x12 grid of peg dots, u16 object count, then 20-byte objects
    (type, anim, x, y, bar length, 5 more words). x = -99: in the sidebar."""
    out = []
    for n in range(31):
        b = record(0x2002 + n)
        dots = [''.join('*' if b[y * 23 + x] else '.' for x in range(23)) for y in range(12)]
        count = struct.unpack_from('<H', b, 276)[0]
        objs = []
        for k in range(count):
            t, anim, x, y, ln, *rest = struct.unpack_from('<10h', b, 278 + 20 * k)
            objs.append(dict(type=GEAR_TYPES[t] if 0 <= t < len(GEAR_TYPES) else t, x=x, y=y,
                             len=ln, anim=anim, rest=rest))
        out.append(dict(puzzle=n, record=f'{0x2002 + n:04x}', dots=dots, objects=objs))
    return out

def force():
    """3797:030c reads entry n at DS:0x2c62 + 30n. Word 0 picks the ramp-animation variant
    (3797:100e, n % 3), words 1-8 go to eight setters (on/off switches; Win32 has
    puzzle_ball_enabled[4], allow_oil, allow_sand, ...), word 9 to 3797:087d, word 10 is
    the incline (group 0x1139 + w10), words 11-14 are not named yet."""
    b = exe_data(0x2c62, 30 * 30)
    return [dict(puzzle=n, variant=w[0], switches=w[1:9], w9=w[9], incline=w[10], rest=w[11:15])
            for n, w in ((n, words(b, 30 * n, 15)) for n in range(30))]

def split_records(base, count, name):
    return [dict(puzzle=n, record=f'{base + n:04x}', words=words(record(base + n)))
            for n in range(count)]

def balance():
    b = record(0x211b)
    count = struct.unpack_from('<H', b, 0)[0]
    return [dict(puzzle=n, words=words(b, 2 + 42 * n, 21)) for n in range(count)]

def magnet():
    """30 counts (magnets per puzzle, by their range 3-25), then 320 bytes per puzzle that
    start with (x, y, 0, 0) points."""
    b = record(0x11a1)
    counts = words(b, 0, 30)
    out = []
    for n in range(30):
        w = words(b, 60 + 320 * n, 160)
        pts = [tuple(w[4 * k:4 * k + 2]) for k in range(counts[n])]
        out.append(dict(puzzle=n, count=counts[n], points=pts, words=w))
    return out

def energy():
    sys.path.insert(0, str(ROOT / 're'))
    from dump_energy_puzzles import puzzles
    return puzzles()

TYPES = {
    'energy': energy,
    'force': force,
    'gear': gear,
    'simple_machines': lambda: split_records(0x206d, 20, 'simple machines'),
    'jigsaw': lambda: split_records(0x209c, 20, 'jigsaw'),
    'electricity': lambda: split_records(0x20bf, 30, 'electricity'),
    'balance': balance,
    'magnet': magnet,
}

if __name__ == '__main__':
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    names = args or list(TYPES)
    data = {t: TYPES[t]() for t in names}
    if '--json' in sys.argv:
        print(json.dumps(data, indent=1))
    else:
        for t, ps in data.items():
            print(f'{t}: {len(ps)} puzzles')
            if t == 'gear' and args:
                for p in ps[:2]:
                    print('\n'.join(p['dots']))
                    for o in p['objects']:
                        print('  ', o['type'], o['x'], o['y'], o['len'])
