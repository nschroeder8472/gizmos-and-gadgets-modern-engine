"""TLC "MR" resource archives (Super Solvers: Gizmos & Gadgets, DOS 1993).

Reverse engineered from ssg.exe (Borland C++ 1991):
  - loader:       segment 0x4ff  (offset 0x0d)
  - decompressor: segment 0xb48  (offset 0x2aa)

Archive layout
  magic   "MR<n>\\x1a"                 n = archive index digit
  u32[]   offset table; entry i's record begins at file offset (offs[i] + 4).
          The table length is implied by the first offset.
Record
  u8      type tag  (e.g. 'G' graphic, 'P' palette, 'S' string, 0x01 group ...)
  u8      compression (0 = stored, non-zero = LZ/Huffman below)
  ...     payload

Resource ids used by the engine: (archive_index << 12) | entry_index.

Compressed payload
  u32 LE  decompressed size (top two bits are flags, masked off)
  then an MSB-first bitstream:
    1 bit   window flag: window_bits = 12 + bit; distance symbol count = 1 << (window_bits - 6)
    16 bits ignored
    286 literal/length code lengths: 1 bit present? then 4 bits (length - 1)
    1 bit   explicit distance lengths?  yes: 4 bits per distance symbol
                                         no:  built-in table (DIST_DEFAULTS)
    symbols until output is full:
      sym < 256      literal byte
      sym == 285     sym += next 8 bits
      sym >= 256     match length = sym - 256 + 3
                     distance = (dist_sym << 6 | next 6 bits) + 1
  Huffman codes are canonical (shorter first, then symbol order), first branch = bit 0.
"""
from __future__ import annotations

import struct
from dataclasses import dataclass

# Word tables at DGROUP:0x13d0, one per window size (12, 13 bits).
DIST_DEFAULTS = {
    12: (2, 1, 2, 4, 7, 17, 34),
    13: (2, 1, 1, 3, 6, 13, 31, 78),
}
NUM_LITLEN = 0x11E


class BitReader:
    def __init__(self, data: bytes, pos: int = 0):
        self.data = data
        self.bitpos = pos * 8

    def read(self, n: int) -> int:
        v = 0
        for _ in range(n):
            byte_index = self.bitpos >> 3
            bit = 0
            if byte_index < len(self.data):
                bit = (self.data[byte_index] >> (7 - (self.bitpos & 7))) & 1
            v = (v << 1) | bit
            self.bitpos += 1
        return v


class Huffman:
    """Canonical Huffman decoder: dict keyed by (length, code)."""

    def __init__(self, lengths: list[int]):
        self.table: dict[tuple[int, int], int] = {}
        code = 0
        maxlen = max(lengths) if lengths else 0
        for length in range(1, maxlen + 1):
            for sym, l in enumerate(lengths):
                if l == length:
                    self.table[(length, code)] = sym
                    code += 1
            code <<= 1
        self.maxlen = maxlen

    def decode(self, br: BitReader) -> int:
        code = 0
        for length in range(1, self.maxlen + 1):
            code = (code << 1) | br.read(1)
            sym = self.table.get((length, code))
            if sym is not None:
                return sym
        raise ValueError("invalid Huffman code")


def default_dist_lengths(window_bits: int, count: int) -> list[int]:
    words = DIST_DEFAULTS[window_bits] + (0,) * 16
    cur = words[0]
    idx = 1
    out = []
    for sym in range(count):
        while words[idx] == sym:
            cur += 1
            idx += 1
        out.append(cur)
    return out


def decompress(payload: bytes) -> bytes:
    size = struct.unpack_from("<I", payload, 0)[0] & 0x3FFFFFFF
    br = BitReader(payload, 4)
    window_bits = 12 + br.read(1)
    ndist = 1 << (window_bits - 6)
    br.read(16)
    lit_lengths = [(br.read(4) + 1) if br.read(1) else 0 for _ in range(NUM_LITLEN)]
    if br.read(1):
        dist_lengths = [br.read(4) for _ in range(ndist)]
    else:
        dist_lengths = default_dist_lengths(window_bits, ndist)
    lit = Huffman(lit_lengths)
    dist = Huffman(dist_lengths)

    out = bytearray()
    while len(out) < size:
        sym = lit.decode(br)
        if sym == 0x11D:
            sym += br.read(8)
        if sym < 0x100:
            out.append(sym)
            continue
        length = sym - 0x100 + 3
        d = (dist.decode(br) << 6) | br.read(6)
        src = len(out) - d - 1
        if src < 0:
            raise ValueError("distance before start of output")
        for i in range(length):
            out.append(out[src + i])
    return bytes(out[:size])


@dataclass
class Entry:
    archive: int
    index: int
    type: int
    compression: int
    raw: bytes  # payload as stored (after type/compression bytes)

    @property
    def resource_id(self) -> int:
        return (self.archive << 12) | self.index

    @property
    def type_name(self) -> str:
        return chr(self.type) if 0x20 < self.type < 0x7F else f"x{self.type:02x}"

    def data(self) -> bytes:
        return decompress(self.raw) if self.compression else self.raw


def read_archive(path: str) -> list[Entry]:
    d = open(path, "rb").read()
    if d[:2] != b"MR" or d[3] != 0x1A:
        raise ValueError(f"{path}: not an MR archive")
    archive = int(chr(d[2]))
    first = struct.unpack_from("<I", d, 4)[0]
    n = (first - 4) // 4
    offs = list(struct.unpack_from(f"<{n}I", d, 4))
    ends = offs[1:] + [len(d) - 4]
    entries = []
    for i, (a, b) in enumerate(zip(offs, ends)):
        rec = d[a + 4 : b + 4]
        if len(rec) < 2:
            entries.append(Entry(archive, i, 0, 0, b""))
            continue
        entries.append(Entry(archive, i, rec[0], rec[1], rec[2:]))
    return entries
