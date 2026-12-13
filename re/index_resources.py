"""Index which code loads which resource.

Finds the resource loader (14ff:000d) and every function that passes one of its own
parameters through to it (a "loader wrapper"), then reads the machine code before each
call to a loader to recover the resource id argument: a constant, a constant plus a
variable (a family such as 0x350 + area), or a word from a table in the data segment.

usage: python re/index_resources.py            (writes re/index/resource_loads.tsv)
"""
import json, re, struct, sys
from collections import defaultdict
from pathlib import Path
import capstone

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / 're' / 'ssg_flat.exe'
DECOMP = ROOT / 're' / 'ssg_flat.c'
OUT = ROOT / 're' / 'index'
DGROUP = 0xEA7          # data segment, relative to the load segment
LOADER = ('14ff', '000d', 0)
# Sound loaders add DS:0x5b88 (0 or 1, from the sound device) to the id: every sound and
# music record comes as a pair, id for one device and id + 1 for the other.
DEVICE_VAR = 'DAT_22fc_5b88'
# Loaders whose id arguments the decompiler lost; found by reading their machine code.
# 1473:07d9 (first, end, frame delay, cue table) plays delta frames first..end-1 as a movie.
RANGE_LOADERS = {('1473', '07d9'): (0, 1)}

def parse_functions():
    """Decompiled functions: name -> (seg, off, params, body)."""
    text = DECOMP.read_text(encoding='latin-1')
    parts = re.split(r'^// ==== ([0-9a-f]{4}):([0-9a-f]{4}) (\S+)\n', text, flags=re.M)
    funcs = {}
    for i in range(1, len(parts), 4):
        seg, off, name, body = parts[i], parts[i + 1], parts[i + 2], parts[i + 3]
        funcs[name] = (seg, off, body)
    return funcs

def split_args(s, start):
    """Arguments of the call whose '(' is at s[start]; returns (args, end)."""
    depth, cur, args, i = 0, '', [], start
    while i < len(s):
        c = s[i]
        if c == '(':
            depth += 1
            if depth > 1:
                cur += c
        elif c == ')':
            depth -= 1
            if depth == 0:
                if cur.strip():
                    args.append(cur.strip())
                return args, i
            cur += c
        elif c == ',' and depth == 1:
            args.append(cur.strip())
            cur = ''
        else:
            cur += c
        i += 1
    return args, i

PAIRED = set()

def find_wrappers(funcs):
    """Loader name -> index of its resource id argument, by fixpoint over the decompile."""
    loaders = {f'FUN_{LOADER[0]}_{LOADER[1]}': LOADER[2]}
    changed = True
    while changed:
        changed = False
        for name, (_, _, body) in funcs.items():
            if name in loaders:
                continue
            # skip the signature line: look only after the first '{'
            b = body[body.find('{'):]
            for lname, idx in list(loaders.items()):
                for m in re.finditer(re.escape(lname) + r'\(', b):
                    args, _ = split_args(b, m.end() - 1)
                    if idx < len(args):
                        a = re.sub(r'\([a-z0-9_ ]+\)', '', args[idx]).strip()
                        pm = re.fullmatch(r'param_(\d+)', a)
                        pd = re.fullmatch(r'param_(\d+) \+ ' + DEVICE_VAR, a)
                        if pd:
                            PAIRED.add(name)
                            pm = pd
                        if pm:
                            loaders[name] = int(pm.group(1)) - 1
                            changed = True
                            break
                if name in loaders:
                    break
    return loaders

class Code:
    def __init__(self):
        d = EXE.read_bytes()
        hdr = struct.unpack_from('<H', d, 8)[0] * 16
        self.img = d[hdr:]
        self.md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_16)
        self.md.detail = False
        self.starts = []

    def word(self, ds_off):
        p = DGROUP * 16 + ds_off
        return struct.unpack_from('<H', self.img, p)[0] if p + 2 <= len(self.img) else None

    def before(self, p, back=80):
        """Instructions ending exactly at the call at p (best re-synchronised decode)."""
        best = []
        for b in range(back, back - 16, -1):
            if p - b < 0:
                continue
            ins = list(self.md.disasm(self.img[p - b:p + 5], p - b))
            if ins and ins[-1].address == p and len(ins) > len(best):
                best = ins
        return best[:-1]

    def calls(self, seg, off):
        pat = b'\x9a' + struct.pack('<HH', off, seg - 0x1000)
        return [m.start() for m in re.finditer(re.escape(pat), self.img)]

IMM = r'(0x[0-9a-f]+|\d+)'

def describe(ins, argi):
    """Describe the argi-th pushed argument (0 = last push) before a call."""
    pushes = [k for k, i in enumerate(ins) if i.mnemonic == 'push']
    pushes.reverse()
    if argi >= len(pushes):
        return ('unknown', None, '')
    k = pushes[argi]
    op = ins[k].op_str
    if re.fullmatch(IMM, op):
        return ('const', int(op, 0), op)
    m = re.fullmatch(r'word ptr \[(0x[0-9a-f]+)\]', op)
    if m:
        return ('var', int(m.group(1), 16), op)
    m = re.fullmatch(r'word ptr \[(bx|si|di) \+ (0x[0-9a-f]+)\]', op)
    if m:
        return ('table', int(m.group(2), 16), '')
    if re.fullmatch(r'word ptr \[bp ([+-]) (0x[0-9a-f]+|\d+)\]', op):
        return ('local', None, op)
    if op in ('ax', 'bx', 'cx', 'dx', 'si', 'di'):
        reg, base, src = op, 0, None
        for j in range(k - 1, max(k - 12, -1), -1):
            i = ins[j]
            if i.mnemonic in ('call', 'lcall', 'retf', 'ret') or i.mnemonic.startswith('j'):
                break
            parts = [x.strip() for x in i.op_str.split(',', 1)]
            if not parts or parts[0] != reg:
                continue
            arg = parts[1] if len(parts) > 1 else ''
            if i.mnemonic == 'add' and re.fullmatch(IMM, arg):
                base += int(arg, 0)
                continue
            if i.mnemonic == 'mov':
                if re.fullmatch(IMM, arg):
                    return ('const', base + int(arg, 0), i.op_str)
                m = re.fullmatch(r'word ptr \[(0x[0-9a-f]+)\]', arg)
                if m:
                    return ('base+var', base, f'[{m.group(1)}]')
                m = re.fullmatch(r'word ptr \[(bx|si|di) \+ (0x[0-9a-f]+)\]', arg)
                if m:
                    return ('table', int(m.group(2), 16), f'+{base:#x}' if base else '')
                src = arg
                break
            if i.mnemonic in ('xor', 'sub') and parts[1:] == [reg]:
                return ('const', base, 'zero')
            src = i.mnemonic + ' ' + i.op_str
            break
        if base:
            return ('base+var', base, src or reg)
        return ('reg', None, src or reg)
    return ('other', None, op)

def main():
    funcs = parse_functions()
    loaders = find_wrappers(funcs)
    addr = sorted(((int(s, 16) - 0x1000) * 16 + int(o, 16), n) for n, (s, o, _) in funcs.items())
    def owner(p):
        lo = [a for a in addr if a[0] <= p]
        return lo[-1][1] if lo else '?'
    code = Code()
    types = {r['id']: r['type'] for r in json.load(open(ROOT / 'extracted' / 'manifest.json'))}
    rows = []
    for lname, argi in sorted(loaders.items()):
        seg, off, _ = funcs[lname]
        for p in code.calls(int(seg, 16), int(off, 16)):
            kind, val, how = describe(code.before(p), argi)
            if owner(p) in loaders and kind in ('local', 'reg'):
                kind = 'passthrough'
            ids = []
            if kind == 'const':
                ids = [val]
                if lname in PAIRED:
                    kind = 'sound pair'
                    ids = [val, val + 1]
            elif kind == 'table':
                # the table is a run of words in the data segment
                base = int(how[1:], 16) if how else 0
                for t in range(64):
                    w = code.word(val + 2 * t)
                    if w is None or w == 0 or w == 0xffff or w > 0x3fff:
                        break
                    rid = f'{w + base:04x}'
                    # a table ends where the words stop naming resources of one type
                    if rid not in types or (ids and types[rid] != types[f'{ids[0]:04x}']):
                        break
                    ids.append(w + base)
            rows.append(dict(site=f'{p:05x}', func=owner(p), loader=lname, kind=kind,
                             value=(f'{val:#x}' if isinstance(val, int) else ''), how=how,
                             ids=ids))
    for (seg, off), (a0, a1) in RANGE_LOADERS.items():
        lname = f'FUN_{seg}_{off}'
        for p in code.calls(int(seg, 16), int(off, 16)):
            ins = code.before(p)
            k0, v0, _ = describe(ins, a0)
            k1, v1, _ = describe(ins, a1)
            if k0 == k1 == 'const' and 0 < v1 - v0 <= 0x400:
                rows.append(dict(site=f'{p:05x}', func=owner(p), loader=lname, kind='range',
                                 value=f'{v0:#x}', how=f'to {v1:#x} (end excluded)',
                                 ids=list(range(v0, v1))))
    OUT.mkdir(exist_ok=True)
    with open(OUT / 'resource_loads.tsv', 'w', encoding='utf-8') as f:
        f.write('site\tfunction\tloader\tkind\tvalue\tdetail\tids\n')
        for r in rows:
            f.write('\t'.join([r['site'], r['func'], r['loader'], r['kind'], r['value'], r['how'],
                               ' '.join(f'{i:04x}' for i in r['ids'])]) + '\n')
    (OUT / 'loaders.json').write_text(json.dumps(dict(loaders=loaders, sound_pairs=sorted(PAIRED)), indent=1))
    kinds = defaultdict(int)
    for r in rows:
        kinds[r['kind']] += 1
    print(len(loaders), 'loaders;', len(rows), 'call sites;', dict(kinds))

if __name__ == '__main__':
    main()
