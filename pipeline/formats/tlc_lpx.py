"""TLC sprite/picture formats and helpers.

LPX image ("LPX\\x1a")
  u16 version     0 = raw 8-bit pixels, 1 = transparent-run RLE
  u16 width, height
  u16 key         palette index treated as transparent (usually 1)
  u16 unknown     always 2 so far
  pixels
    v0: width*height bytes, row-major
    v1: tokens until width*height pixels:  0x00 n  -> n transparent pixels
                                           n>0     -> n literal pixel bytes follow

Palette record ('P' type)
  u16 byte offset into the 768-byte VGA DAC table, u16 byte count, then 6-bit RGB bytes.

Group record (type 0x01)
  u16 offsets[] (the first offset also gives the table size; the last is the end)
  each sub-record: u8 type, u8 compression (always 0), payload
"""
from __future__ import annotations

import struct
from dataclasses import dataclass

TRANSPARENT = -1


@dataclass
class LPXImage:
    version: int
    width: int
    height: int
    key: int
    unknown: int
    pixels: list[int]  # palette indices, TRANSPARENT for holes

    def rgba(self, palette: list[tuple[int, int, int]]) -> bytes:
        out = bytearray()
        for p in self.pixels:
            if p == TRANSPARENT:
                out += b"\0\0\0\0"
            else:
                r, g, b = palette[p]
                out += bytes((r, g, b, 255))
        return bytes(out)


def parse_lpx(data: bytes) -> LPXImage:
    if data[:4] != b"LPX\x1a":
        raise ValueError("not an LPX image")
    version, w, h, key, unk = struct.unpack_from("<5H", data, 4)
    n = w * h
    p = 14
    if version == 0:
        px = list(data[p : p + n])
        if len(px) != n:
            raise ValueError("truncated raw LPX")
        return LPXImage(version, w, h, key, unk, px)
    px: list[int] = []
    while len(px) < n:
        c = data[p]
        p += 1
        if c == 0:
            px.extend([TRANSPARENT] * data[p])
            p += 1
        else:
            px.extend(data[p : p + c])
            p += c
    if len(px) != n:
        raise ValueError("RLE overrun")
    return LPXImage(version, w, h, key, unk, px)


def parse_palette(data: bytes) -> tuple[int, list[tuple[int, int, int]]]:
    """Returns (first color index, colors as 8-bit RGB)."""
    off, n = struct.unpack_from("<2H", data, 0)
    raw = data[4 : 4 + n]
    cols = []
    for i in range(0, len(raw) - 2, 3):
        cols.append(tuple(min(255, (v & 0x3F) * 255 // 63) for v in raw[i : i + 3]))
    return off // 3, cols


def parse_group(data: bytes) -> list[tuple[int, int, bytes]]:
    first = struct.unpack_from("<H", data, 0)[0]
    offs = list(struct.unpack_from(f"<{first // 2}H", data, 0))
    if offs[-1] != len(data):
        offs.append(len(data))
    subs = []
    for a, b in zip(offs, offs[1:]):
        rec = data[a:b]
        subs.append((rec[0], rec[1], rec[2:]))
    return subs
