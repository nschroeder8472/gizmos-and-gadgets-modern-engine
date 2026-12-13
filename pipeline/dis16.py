"""Tiny 16-bit disassembly helper for MZ files: dis16.py file start_fileoff length"""
import sys, capstone
d = open(sys.argv[1], 'rb').read()
start = int(sys.argv[2], 0); ln = int(sys.argv[3], 0)
hdr = 4608
md = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_16)
for ins in md.disasm(d[start:start+ln], start - hdr):
    print(f"{ins.address+hdr:06x} [{ins.address:05x}] {ins.bytes.hex():<14} {ins.mnemonic} {ins.op_str}")
