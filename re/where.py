"""Map an image offset of the flattened exe to the Ghidra function containing it.
usage: where.py <image_offset_hex> [...]"""
import json, re, sys
funcs = []
for line in open('re/ssg_flat.c', encoding='latin-1'):
    m = re.match(r'// ==== ([0-9a-f]{4}):([0-9a-f]{4}) (\S+)', line)
    if m:
        seg, off = int(m.group(1), 16), int(m.group(2), 16)
        funcs.append(((seg - 0x1000) * 16 + off, m.group(3)))
funcs.sort()
for a in sys.argv[1:]:
    x = int(a, 16)
    best = max((f for f in funcs if f[0] <= x), default=None)
    print(a, best[1] if best else '?', hex(x - best[0]) if best else '')
