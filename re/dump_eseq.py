"""Dump a DOS entity script (ESEQ; format after widgets_and_doodads/eseq.py).
usage: dump_eseq.py <id> [--brief]"""
import struct, sys
CMDS = {1:"RESTART",4:"GOTO",6:"CHANGE_STATE",7:"RESTORE_STATE",8:"GFX_DISABLE",9:"LADDER_ANIM",10:"PICK_UP",11:"TRANSITION_AREAS",
        12:"MOVE_DX",13:"MOVE_DY",14:"SET_X",15:"SET_Y",16:"ENABLE_OBSTACLES",17:"DISABLE_OBSTACLES",21:"ALIGN_LADDER",22:"DUMMY22",23:"DUMMY23",
        24:"CMD24",25:"END_BANANA_B",26:"ALIGN_UP_ACTION",27:"THROW_BANANA",28:"SET_ENTITY_COLL",29:"HIT_BY_CHIMP",30:"END_BANANA_C",31:"LOOP_BEGIN",
        32:"LOOP",33:"DROP_PART",36:"PLAY_SFX",37:"STOP_SFX",40:"ALIGN_HOLE_L",41:"ALIGN_HOLE_R",42:"GOTO_IF_HOLE",43:"SHOW_HINT",46:"SET_X_RHS",1000:"END"}
def parse(d):
    n = struct.unpack_from('<H', d, 0)[0]; o = 2
    ws = struct.unpack_from(f'<{n}H', d, o); o += 2*n
    hs = struct.unpack_from(f'<{n}H', d, o); o += 2*n
    ns = struct.unpack_from('<H', d, o)[0]; o += 2
    states = []
    for _ in range(ns):
        a, b, p1, p2, cnt = struct.unpack_from('<hhHHH', d, o); o += 10
        ops = [struct.unpack_from('<hhhHH', d, o + 10*k) for k in range(cnt)]; o += 10*cnt
        states.append((a, b, ops))
    return list(zip(ws, hs)), states, o
if __name__ == '__main__':
    d = open(f'extracted/raw/{sys.argv[1]}_S.bin', 'rb').read()
    dims, states, end = parse(d)
    print(f'{sys.argv[1]}: {len(dims)} images, {len(states)} states, parsed {end}/{len(d)}')
    if '--brief' in sys.argv: sys.exit()
    for i, (a, b, ops) in enumerate(states):
        print(f'state {i} ({a},{b})')
        for k, op in enumerate(ops):
            if op[0] >= 0: print(f'   {k}: img {op[0]} +({op[1]},{op[2]}) flags {op[3]}')
            else: print(f'   {k}: {CMDS.get(-op[0], op[0])} {op[1]} {op[2]}')
