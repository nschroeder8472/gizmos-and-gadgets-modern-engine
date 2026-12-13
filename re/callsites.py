"""List far-call sites of seg:off in the flattened exe with the preceding instructions.
usage: callsites.py flat.exe SEG OFF [ctx]"""
import sys, struct, re, capstone
d = open(sys.argv[1], 'rb').read()
seg, off = int(sys.argv[2], 0), int(sys.argv[3], 0)
ctx = int(sys.argv[4]) if len(sys.argv) > 4 else 40
hdr = struct.unpack_from('<H', d, 8)[0] * 16
img = d[hdr:]
pat = b'\x9a' + struct.pack('<HH', off, seg)
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_16)
for m in re.finditer(re.escape(pat), img):
    p = m.start()
    print(f'--- call at image {p:05x} (seg {p>>4:04x})')
    # disassemble from p-ctx, re-sync until we land on p
    for back in range(ctx, ctx - 16, -1):
        ins = list(md.disasm(img[p - back:p + 5], p - back))
        if ins and ins[-1].address == p:
            for i in ins[-12:]:
                print(f'   {i.address:05x} {i.mnemonic} {i.op_str}')
            break
