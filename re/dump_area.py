"""Dump a DOS warehouse map (A records 0347-034f; format after widgets_and_doodads/area.py,
with DOS entry sizes). usage: dump_area.py <id> [--brief]"""
import struct, sys

def parse(d):
    n = struct.unpack_from('<H', d, 0)[0]
    off = 2
    rooms = []
    for r in range(n):
        h = d[off:off + 0x120]
        w = struct.unpack('<144h', h)
        room = {'off': off, 'type': w[0] & 0xffff, 'static': [], 'anim': [], 'obst': [], 'tl': [], 'tr': []}
        off += 0x120
        statc, animc = w[1:5], w[5:9]
        obc, tlc, trc = w[9:15], w[0x1b:0x21], w[0x2d:0x33]
        for j in (3, 2, 1, 0):
            for k in range(statc[j]):
                e = struct.unpack_from('<16h', d, off); off += 32
                room['static'].append((j, e))
        for j in range(4):
            for k in range(animc[j]):
                e = struct.unpack_from('<36h', d, off); off += 72
                room['anim'].append((j, e))
        for name, cnt in (('obst', obc), ('tl', tlc), ('tr', trc)):
            for j in range(6):
                for k in range(cnt[j]):
                    room[name].append((j, struct.unpack_from('<5h', d, off))); off += 10
        room['hdr'] = w
        rooms.append(room)
    return rooms, off

if __name__ == '__main__':
    rid = sys.argv[1]
    d = open(f'extracted/raw/{rid}_A.bin', 'rb').read()
    rooms, end = parse(d)
    print(f'{rid}: {len(rooms)} rooms, parsed {end} of {len(d)} bytes')
    if '--brief' in sys.argv:
        sys.exit()
    for i, r in enumerate(rooms):
        print(f'room {i} type {r["type"]:#x} static {len(r["static"])} anim {len(r["anim"])} obst {len(r["obst"])}')
        for j, e in r['static'][:40]:
            print('   S', j, e)
        for j, e in r['anim'][:10]:
            print('   A', j, e)
        for j, e in r['obst'][:6]:
            print('   O', j, e)
