"""Flatten a Borland VROOMM-overlaid DOS EXE so static tools see all code.

The output is an analysis-only MZ executable, not something meant to run:
  * Each overlay code block (stored after the FBOV header) is appended to the load
    image at a fresh segment. Its fixups (u16 offsets after the code) point at words
    holding segment-table byte offsets (index*8); those are translated to real
    segments and added to the MZ relocation table.
  * Each stub entry `CD 3F <u16 off> 00` (int 3Fh trampoline) is rewritten as
    `EA <u16 off> <u16 seg>` (jmp far) to the relocated code, with a relocation on
    the segment word.

Overlay stub segment layout (Borland C++ 2.0-3.1):
  +0  CD 3F            int 3Fh
  +4  u32 file offset of code (relative to the end of the 16-byte FBOV header)
  +8  u16 code size
  +10 u16 relocation bytes (u16 offsets of segment words inside the code)
  +12 u16 entry count
  +32 entries, 5 bytes each

usage: python unvroomm.py in.exe out.exe [map.json]
"""
import json
import struct
import sys


def main():
    src, dst = sys.argv[1], sys.argv[2]
    d = bytearray(open(src, "rb").read())
    cblp, cp, crlc, cparhdr = struct.unpack_from("<4H", d, 2)
    lfarlc = struct.unpack_from("<H", d, 0x18)[0]
    hdr = cparhdr * 16
    img_end = (cp - 1) * 512 + (cblp or 512)
    image = bytearray(d[hdr:img_end])
    relocs = [struct.unpack_from("<HH", d, lfarlc + 4 * i) for i in range(crlc)]

    if d[img_end : img_end + 4] != b"FBOV":
        raise SystemExit("no FBOV overlay header")
    _, ovl_size, segtab, nseg = struct.unpack_from("<4sIII", d, img_end)
    ovl_base = img_end + 16

    # the segment table sits at file offset `segtab`: (seg, size, flags, x) * n
    stubs = []
    for i in range(nseg):
        seg, size, flags, _ = struct.unpack_from("<4H", d, segtab + 8 * i)
        if flags & 3 == 3:
            stubs.append(seg)

    while len(image) % 16:
        image.append(0)
    mapping = []
    for stub in stubs:
        so = stub * 16
        if image[so : so + 2] != b"\xcd\x3f":
            continue
        foff, csize, rsize, nent = struct.unpack_from("<IHHH", image, so + 4)
        code = d[ovl_base + foff : ovl_base + foff + csize]
        rel = d[ovl_base + foff + csize : ovl_base + foff + csize + rsize]
        newseg = len(image) // 16
        code = bytearray(code)
        # Overlay fixups hold a byte offset into the linker segment table (index * 8),
        # not a paragraph: translate to the real segment before relocating.
        for k in range(0, len(rel) - 1, 2):
            at = struct.unpack_from("<H", rel, k)[0]
            ref = struct.unpack_from("<H", code, at)[0]
            if ref % 8 == 0 and ref // 8 < nseg:
                real = struct.unpack_from("<H", d, segtab + ref)[0]
                struct.pack_into("<H", code, at, real)
            relocs.append((at, newseg))
        image += code
        while len(image) % 16:
            image.append(0)
        for e in range(nent):
            eo = so + 0x20 + 5 * e
            if image[eo : eo + 2] != b"\xcd\x3f":
                continue
            off = struct.unpack_from("<H", image, eo + 2)[0]
            image[eo : eo + 5] = b"\xea" + struct.pack("<HH", off, newseg)
            relocs.append((eo + 3 - so, stub))
        mapping.append({"stub": stub, "seg": newseg, "size": csize, "entries": nent,
                        "file_offset": ovl_base + foff})

    hsize = 0x40 + 4 * len(relocs)
    hsize = (hsize + 511) // 512 * 512
    total = hsize + len(image)
    h = bytearray(hsize)
    h[0:2] = b"MZ"
    struct.pack_into("<4H", h, 2, total % 512, (total + 511) // 512, len(relocs), hsize // 16)
    h[0x0A:0x18] = d[0x0A:0x18]  # min/max alloc, ss, sp, csum, ip, cs
    struct.pack_into("<HH", h, 0x18, 0x40, 0)
    for i, (o, s) in enumerate(relocs):
        struct.pack_into("<HH", h, 0x40 + 4 * i, o, s)
    open(dst, "wb").write(h + image)
    print(f"{len(mapping)} overlays flattened, image {len(image)} bytes, {len(relocs)} relocs")
    if len(sys.argv) > 3:
        json.dump(mapping, open(sys.argv[3], "w"), indent=1)


if __name__ == "__main__":
    main()
