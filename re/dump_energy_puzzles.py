"""Dump the 28 "forms of energy" matching puzzles, which live in code, not in a resource.

33cd:1274(n) clears two tables and then, through a jump table of 28 cases, stores puzzle
n with immediate moves:
  left column  DS:0xadb8, 4 entries of 0x1a bytes: word 0 = energy form 0-7, -1 = empty
  right column DS:0xad70, 4 entries of 0x12 bytes: word 0 = picture set id (-1 = empty),
               word k + 1 = 1 when the picture is an example of form k
  DS:0xae8a    number of matches
A picture set id is the first of four records: small frames, large frames, and two `I`
records (the game loads id + 1, id + 2 and id + 3). Form names and hints are the `T`
sub-records of group 0x1130; the instructions are S 0x1131/0x1132.

usage: python re/dump_energy_puzzles.py [--json]
"""
import json, struct, sys
from pathlib import Path
import capstone

ROOT = Path(__file__).resolve().parent.parent
FUNC = (0x33cd, 0x1274)
CASES = 0x1c
LEFT, LEFT_SIZE = 0xadb8, 0x1a
RIGHT, RIGHT_SIZE = 0xad70, 0x12
COUNT = 0xae8a
FORMS = ['mechanical', 'light', 'chemical', 'electrical', 'heat', 'nuclear', 'potential', 'kinetic']

def load():
    d = (ROOT / 're' / 'ssg_flat.exe').read_bytes()
    return d[struct.unpack_from('<H', d, 8)[0] * 16:]

def run_case(img, md, addr, end):
    """Follow one case: collect `mov word ptr [x], imm` stores, follow jmps, stop at end."""
    mem, steps = {}, 0
    while addr != end and steps < 200:
        i = next(md.disasm(img[addr:addr + 8], addr))
        steps += 1
        if i.mnemonic == 'mov' and i.op_str.startswith('word ptr [0x'):
            dst, val = i.op_str[len('word ptr ['):].split('], ')
            mem[int(dst, 16)] = int(val, 0) & 0xffff
        elif i.mnemonic == 'jmp':
            addr = int(i.op_str, 16)
            continue
        else:
            raise ValueError(f'unexpected {i.mnemonic} {i.op_str} at {i.address:#x}')
        addr += i.size
    return mem

def puzzles():
    img = load()
    md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_16)
    start = (FUNC[0] - 0x1000) * 16 + FUNC[1]
    seg_base = (FUNC[0] - 0x1000) * 16
    # find the dispatch: cmp bx, 0x1b / ... / jmp word ptr cs:[bx + table]
    table = end = None
    for i in md.disasm(img[start:start + 0x60], start):
        if i.mnemonic == 'jmp' and 'cs:[bx + ' in i.op_str:
            table = seg_base + int(i.op_str.split('+ ')[1].rstrip(']'), 16)
        elif i.mnemonic == 'jmp' and end is None and table is None:
            end = int(i.op_str, 16)          # the out-of-range branch is the common exit
    out = []
    for n in range(CASES):
        target = seg_base + struct.unpack_from('<H', img, table + 2 * n)[0]
        mem = run_case(img, md, target, end)
        w = lambda a: mem.get(a, 0)
        left = [w(LEFT + LEFT_SIZE * k) for k in range(4)]
        right = []
        for k in range(4):
            base = RIGHT + RIGHT_SIZE * k
            rid = w(base)
            if rid in (0, 0xffff):
                continue
            right.append(dict(set=f'{rid:04x}', forms=[f for f in range(8) if w(base + 2 * (f + 1))]))
        out.append(dict(puzzle=n, count=w(COUNT),
                        left=[FORMS[x] for x in left if x < 8], right=right))
    return out

if __name__ == '__main__':
    ps = puzzles()
    if '--json' in sys.argv:
        print(json.dumps(ps, indent=1))
    else:
        for p in ps:
            r = ', '.join(f"{x['set']}={'/'.join(FORMS[f] for f in x['forms'])}" for x in p['right'])
            print(f"{p['puzzle']:2} matches {p['count']}  left [{', '.join(p['left'])}]  right [{r}]")
