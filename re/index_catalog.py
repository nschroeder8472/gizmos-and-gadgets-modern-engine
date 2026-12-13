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
    families = []
    for line in open(IDX / 'resource_loads.tsv', encoding='utf-8').read().splitlines()[1:]:
        site, func, loader, kind, value, detail, ids = (line.split('\t') + [''] * 7)[:7]
        if kind in ('const', 'table', 'sound pair', 'range'):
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
    print(len(rows), 'resources', dict(tot), len(families), 'families', len(dynamic), 'unresolved loads')

if __name__ == '__main__':
    main()
