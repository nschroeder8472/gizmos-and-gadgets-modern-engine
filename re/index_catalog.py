"""Build the resource catalog: one row per resource with what refers to it.

Sources:
  code    re/index/resource_loads.tsv (run index_resources.py first): constants, tables
          in the data segment, and families (base + variable, e.g. 0x350 + area)
  map     sprite ids in the warehouse area maps (A 0347-034f)
  engine  hex constants in the engine sources that name a resource (a hint, not proof)

usage: python re/index_catalog.py     (writes re/index/resources.tsv and re/index/README.md)
"""
import json, re, struct
from collections import defaultdict, Counter
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
IDX = ROOT / 're' / 'index'
sys.path.insert(0, str(ROOT / 're'))
from dump_area import parse as parse_area  # noqa: E402

FAMILY_MAX = 64

# Loads whose id the scripts cannot recover, worked out by reading the function. Each entry:
# site -> (ids, note). ids may be empty when the call is not a resource load at all.
def _r(a, b):
    return list(range(a, b + 1))

MANUAL_SITES = {
    '2e51b': (_r(0xdf, 0xe4), 'building picture and palette pair from the table at DS:0x399a'),
    '1c7dd': (_r(0x1019, 0x101e), 'intro: Morty texts, DS:0x5afe counts up from 0x1019 (2c11:0630)'),
    '200c9': (_r(0x1089, 0x108c), 'race result sound pair 0x1089 or 0x108b (2fcb:0325)'),
    '1dfcd': ([0x25], 'constant passed in DX (2dee:00a6)'),
    '1dfe8': ([0x1d], 'constant passed in SI (2dee:00a6)'),
    '1fa4d': (_r(0x1f, 0x21), 'warehouse: 0x1f + building (2dee:1a90)'),
    '1e18b': ([], 'part definitions header word 4: the parts palette (see part headers)'),
    '054be': ([], 'part definitions field, loaded per part (1536:007c)'),
    '0547e': ([], 'part definitions header word 5: the parts group (see part headers)'),
    '066b8': ([], 'item package sprite, set from constants 0x332/0x343 (1622:0a76)'),
    '067d7': ([], 'item package sprite (1622)'),
    '0711e': ([], 'item package sprite (1622:0df0)'),
    '066d2': ([], 'map object sprite (1622:0411), named by the area map'),
    '06726': ([], 'map object sprite (1622:0411), named by the area map'),
    '1e1c7': ([], 'map object sprite field (2dee:028f), named by the area map'),
    '1e3e6': ([], 'map object sprite field (2dee:046d), named by the area map'),
    '1e621': ([], 'map object sprite field (2dee:070a), named by the area map'),
    '07840': ([], 'frame group of an animation definition (word 0x0c), see anim refs'),
    '1c192': ([], 'animation id from a script table (see script tables)'),
    '04f24': ([], 'inside the movie player 1473:07d9 (see movie range)'),
    '04f60': ([], 'inside the movie player 1473:07d9 (see movie range)'),
    '28996': (_r(0x114b, 0x1156), '3797:100e(a, b, mode) loads a + n % 3 (n = DS:0xb124); its 8 near '
              'callers pass a = 0x114b, 0x114e, 0x1151, 0x1154: step scripts of four ramp animations'),
    '289bb': (_r(0x1157, 0x1162), '3797:100e: b + n % 3 with b = 0x1157, 0x115a, 0x115d, 0x1160: frames '
              'of the ramp animations (oil can, sliding disc, sand, paint brush)'),
    '1df56': (_r(0x13, 0x15), 'sign-in: loop loading 0x13 + i (2caa:13f6)'),
    '30558': ([0x102c, 0x102d], 'button structs at DS:0x20f0 and DS:0x2110, word 11 (4034:0201)'),
    '08b2e': ([], 'actor frame group + variant, from the run-time actor table (1834:07ad)'),
    '08b4f': ([], 'actor frame group + variant, from the run-time actor table (1834:07ad)'),
    '240b1': ([], 'energy puzzle picture set + 1 (see energy puzzles)'),
    '240ca': ([], 'energy puzzle picture set + 2 (see energy puzzles)'),
    '240e3': ([], 'energy puzzle picture set + 3 (see energy puzzles)'),
    '25a81': ([], 'energy puzzle picture set (see energy puzzles)'),
    '1f2dc': ([], 'the code before this call does not disassemble cleanly; not read yet'),
}
# 17ab:0083 takes (offset, segment): segment 0 means a resource id, otherwise it is a far
# pointer into a record already in memory, so these calls load nothing.
POINTER_LOADER = 'FUN_17ab_0083'
# Script tables (run by 2c11:0000): u16 count, far pointer to count far pointers to word
# lists. A positive word starts that animation; -2 n waits n frames; -1 ends the list.
SCRIPT_TABLES = (0x2090, 0x2096, 0x209c, 0x20a2)

def load_manifest():
    m = [r for r in json.load(open(ROOT / 'extracted' / 'manifest.json')) if re.fullmatch(r'[0-9a-f]{4}', r['id'])]
    return {r['id']: r for r in m}

def describe(r):
    if r.get('width'):
        return f"{r['width']}x{r['height']}"
    if r.get('group'):
        subs = Counter(s['type'] for s in r['group'])
        g = [s for s in r['group'] if s['type'] == 'G']
        dims = f" {g[0]['width']}x{g[0]['height']}" if g else ''
        return ' '.join(f'{t}x{n}' for t, n in sorted(subs.items())) + dims
    return ''

def text_of(rid):
    p = ROOT / 'extracted' / 'text' / f'{rid}.txt'
    if p.exists():
        t = ' / '.join(x.strip() for x in p.read_text(encoding='latin-1').splitlines() if x.strip())
        t = re.sub(r'\s+', ' ', t)
        return t[:60]
    return ''

def main():
    man = load_manifest()
    refs = defaultdict(list)
    dynamic = []
    notes = []
    families = []
    for line in open(IDX / 'resource_loads.tsv', encoding='utf-8').read().splitlines()[1:]:
        site, func, loader, kind, value, detail, ids = (line.split('\t') + [''] * 7)[:7]
        if site in MANUAL_SITES:
            for i in MANUAL_SITES[site][0]:
                refs[f'{i:04x}'].append(f'code {func} (read by hand)')
            notes.append((site, func, MANUAL_SITES[site][1]))
        elif loader == POINTER_LOADER and kind not in ('passthrough', 'const'):
            notes.append((site, func, 'pointer into a loaded record, not a load'))
        elif kind in ('const', 'table', 'sound pair', 'range'):
            note = {'table': f' (table DS:{value})', 'sound pair': ' (sound, per device)',
                    'range': f' (movie {value} {detail})'}.get(kind, '')
            for i in ids.split():
                refs[i].append(f'code {func}{note}')
        elif kind == 'base+var' and int(value, 16) < 0x20:
            # a small constant added to an id from a structure, not a family base
            dynamic.append((site, func, loader, f'id+{value}', detail))
        elif kind == 'base+var':
            base = int(value, 16)
            families.append((base, func, detail))
            first = f'{base:04x}'
            if first in man:
                t = man[first]['type']
                for k in range(FAMILY_MAX):
                    rid = f'{base + k:04x}'
                    if rid not in man or man[rid]['type'] != t:
                        break
                    refs[rid].append(f'family {base:#x}+{detail} in {func}')
        elif kind != 'passthrough':
            dynamic.append((site, func, loader, kind, detail))
    # sprites placed by the warehouse maps
    for a in range(0x347, 0x350):
        rid = f'{a:04x}'
        raw = list((ROOT / 'extracted' / 'raw').glob(f'{rid}_*.bin'))
        if not raw:
            continue
        rooms, _ = parse_area(raw[0].read_bytes())
        for r in rooms:
            for _, e in r['static']:
                if e[7] > 0:
                    refs[f'{e[7]:04x}'].append(f'map {rid} static')
            for _, e in r['anim']:
                if e[7] > 0:
                    refs[f'{e[7]:04x}'].append(f'map {rid} animated')
    # animation definitions (A, and S records in the same format) name their frame group
    for rid, r in man.items():
        if r['type'] not in ('A', 'S'):
            continue
        raw = list((ROOT / 'extracted' / 'raw').glob(f'{rid}_*.bin'))
        d = raw[0].read_bytes() if raw else b''
        if len(d) >= 50:
            g = f"{struct.unpack_from('<H', d, 24)[0]:04x}"
            if man.get(g, {}).get('type') in ('G', 'x01'):
                refs[g].append(f'frames of anim {rid}')
    # part definitions (D 0x2f5 + area: word 1 = count, 142-byte entries at the end) name
    # their pictures (G) and name texts (S) by id; field use varies by part kind
    for a in range(0x2f5, 0x304):
        raw = list((ROOT / 'extracted' / 'raw').glob(f'{a:04x}_*.bin'))
        if not raw:
            continue
        d = raw[0].read_bytes()
        n = struct.unpack_from('<h', d, 2)[0]
        base = len(d) - n * 142
        for k in range(n):
            for w in struct.unpack_from('<71H', d, base + k * 142):
                rid = f'{w:04x}'
                if 0x30 <= w < 0x400 and man.get(rid, {}).get('type') in ('G', 'S'):
                    refs[rid].append(f'part def {a:04x}')
    exe0 = (ROOT / 're' / 'ssg_flat.exe').read_bytes()
    img0 = exe0[struct.unpack_from('<H', exe0, 8)[0] * 16:]
    for t in SCRIPT_TABLES:
        p = 0xEA7 * 16 + t
        count, off, seg = struct.unpack_from('<HHH', img0, p)
        for i in range(count):
            lo, ls = struct.unpack_from('<HH', img0, seg * 16 + off + 4 * i)
            q, n = ls * 16 + lo, 0
            while n < 64:
                w = struct.unpack_from('<h', img0, q)[0]
                q += 2
                n += 1
                if w == -1:
                    break
                if w == -2:
                    q += 2
                    continue
                if w > 0:
                    refs[f'{w:04x}'].append(f'script table DS:{t:#x}')
    # the "forms of energy" puzzles are stored in code (33cd:1274); each picture set is four
    # records: id (small frames), id + 1 (large frames), id + 2 and id + 3 (`I`)
    from dump_energy_puzzles import puzzles
    for pz in puzzles():
        for r in pz['right']:
            base = int(r['set'], 16)
            for k in range(4):
                refs[f'{base + k:04x}'].append(f"energy puzzle {pz['puzzle']}")
    # part definitions header: word 4 = palette of the part pictures, word 5 = parts group
    for a in range(0x2f5, 0x304):
        raw = list((ROOT / 'extracted' / 'raw').glob(f'{a:04x}_*.bin'))
        if raw:
            w = struct.unpack_from('<6H', raw[0].read_bytes(), 0)
            refs[f'{w[4]:04x}'].append(f'part header {a:04x} (palette)')
            refs[f'{w[5]:04x}'].append(f'part header {a:04x} (group)')
    # runs of words in the exe's data segment that name resources of archives 1-3
    # (ids >= 0x1000 are distinctive enough; archive 0 ids are not)
    exe = (ROOT / 're' / 'ssg_flat.exe').read_bytes()
    img = exe[struct.unpack_from('<H', exe, 8)[0] * 16:]
    ds = img[0xEA7 * 16:]
    words = [struct.unpack_from('<H', ds, o)[0] for o in range(0, len(ds) - 1, 2)]
    i = 0
    while i < len(words):
        j = i
        while j < len(words) and words[j] >= 0x1000 and f'{words[j]:04x}' in man:
            j += 1
        if j - i >= 2:
            for k in range(i, j):
                refs[f'{words[k]:04x}'].append(f'ds table {2 * i:#x}')
        i = max(j, i + 1)
    engine = defaultdict(set)
    for p in (ROOT / 'engine').glob('*/src/**/*.rs'):
        for m in re.finditer(r'0x([0-9a-f]{3,4})\b', p.read_text(encoding='utf-8')):
            rid = m.group(1).rjust(4, '0')
            if rid in man:
                engine[rid].add(p.stem)
    rows = []
    for rid, r in sorted(man.items()):
        rs = sorted(set(refs.get(rid, [])))
        # collapse long lists of the same kind
        short = rs if len(rs) <= 4 else rs[:3] + [f'... {len(rs) - 3} more']
        if any(x.startswith('code') for x in rs):
            status = 'code'
        elif any(x.startswith('family') for x in rs):
            status = 'family'
        elif rs:
            status = 'data'
        else:
            status = 'unreferenced'
        rows.append(dict(id=rid, type=r['type'], size=r['size'], shape=describe(r), text=text_of(rid),
                         status=status, engine=','.join(sorted(engine.get(rid, []))), refs='; '.join(short)))
    with open(IDX / 'resources.tsv', 'w', encoding='utf-8') as f:
        cols = ['id', 'type', 'size', 'shape', 'status', 'engine', 'refs', 'text']
        f.write('\t'.join(cols) + '\n')
        for row in rows:
            f.write('\t'.join(str(row[c]) for c in cols) + '\n')
    # summary
    by_type = defaultdict(Counter)
    for row in rows:
        by_type[row['type']][row['status']] += 1
        by_type[row['type']]['total'] += 1
        if row['engine']:
            by_type[row['type']]['engine'] += 1
    out = ['# Resource index (generated)', '',
           'Built by `re/index_resources.py` then `re/index_catalog.py`. Do not edit by hand.', '',
           '`status`: **code** = the program loads it by a constant or a table; **family** = it '
           'falls in a run loaded as base + variable (likely, not certain); **data** = only a '
           'resource or a data-segment table refers to it (maps, animations, id runs); '
           '**unreferenced** = nothing found yet. `engine` names the engine files that mention '
           'the id (a hint only).', '',
           '| type | total | code | family | data | unreferenced | in engine |', '|---|---|---|---|---|---|---|']
    for t, c in sorted(by_type.items(), key=lambda kv: -kv[1]['total']):
        out.append(f"| {t} | {c['total']} | {c['code']} | {c['family']} | {c['data']} | {c['unreferenced']} | {c['engine']} |")
    out += ['', '## Families (base + variable)', '',
            'A family is a load of `base + something`; the catalog assigns the run of same-type '
            'records from the base. The variable is named by its data-segment address or register.', '',
            '| base | type | function | variable |', '|---|---|---|---|']
    for base, func, detail in sorted(set(families)):
        t = man.get(f'{base:04x}', {}).get('type', '?')
        out.append(f'| {base:#06x} | {t} | {func} | `{detail}` |')
    out += ['', '## Loads not resolved to an id', '',
            'The id comes from a register, a structure field or a computed value. Each needs a look at '
            'its function.', '', '| site | function | loader | kind | detail |', '|---|---|---|---|---|']
    for site, func, loader, kind, detail in dynamic:
        out.append(f'| {site} | {func} | {loader} | {kind} | `{detail}` |')
    out += ['', '## Loads explained by hand', '',
            'Loads whose id the scripts cannot follow, with what reading the function showed.', '',
            '| site | function | note |', '|---|---|---|']
    for site, func, note in notes:
        out.append(f'| {site} | {func} | {note} |')
    out += ['', '## Unreferenced runs', '',
            'Runs of three or more consecutive records of one type that nothing refers to yet: the '
            'next places to look. `text` is the first record\'s text, when it has any.', '',
            '| ids | type | count | shape | text |', '|---|---|---|---|---|']
    run = None
    runs = []
    for row in rows:
        i = int(row['id'], 16)
        key = (row['type'], row['status'])
        if run and key == run['key'] and i == run['last'] + 1:
            run['last'] = i
        else:
            run = dict(first=i, last=i, key=key, shape=row['shape'], text=row['text'][:40])
            runs.append(run)
    for r in runs:
        if r['key'][1] == 'unreferenced' and r['last'] - r['first'] >= 2:
            out.append(f"| {r['first']:04x}-{r['last']:04x} | {r['key'][0]} | {r['last'] - r['first'] + 1} "
                       f"| {r['shape']} | {r['text'].replace('|', '/')} |")
    (IDX / 'README.md').write_text('\n'.join(out) + '\n', encoding='utf-8')
    tot = Counter(r['status'] for r in rows)
    print(len(rows), 'resources', dict(tot), len(families), 'families', len(dynamic), 'unresolved loads',
          len(notes), 'explained by hand')

if __name__ == '__main__':
    main()
