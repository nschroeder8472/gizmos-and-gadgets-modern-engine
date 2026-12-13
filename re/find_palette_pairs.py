"""Scan code for `push <palette>; push <image>; call far LoadPictureWithPalette` and write
the exact (image -> palette) pairs the engine uses.  For SSG the loader is xxxx:0399
(seg 0x473 in the main image; overlays reach it through a different segment alias).

usage: find_palette_pairs.py flat.exe out.json [call_offset]"""
import json, re, struct, sys
d = open(sys.argv[1], 'rb').read()
off = int(sys.argv[3], 0) if len(sys.argv) > 3 else 0x399
img = d[struct.unpack_from('<H', d, 8)[0] * 16:]
pat = re.compile(rb'\x68(..)\x68(..)\x9a' + re.escape(struct.pack('<H', off)) + rb'..', re.S)
pairs = {}
for m in pat.finditer(img):
    pal, pic = struct.unpack('<H', m.group(1))[0], struct.unpack('<H', m.group(2))[0]
    pairs.setdefault(f'{pic:04x}', [])
    if f'{pal:04x}' not in pairs[f'{pic:04x}']:
        pairs[f'{pic:04x}'].append(f'{pal:04x}')
json.dump(pairs, open(sys.argv[2], 'w'), indent=1)
print(pairs)
