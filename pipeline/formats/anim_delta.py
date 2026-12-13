"""Delta animation frames ("RunSkipDump", as in Deluxe Paint Animation .ANM).

Used by SSG archive 3 'D' records: each frame patches a 320-wide 8-bit canvas.

  n in 1..0x7F       copy the next n bytes
  0x00 n v           run: n copies of v
  0x81..0xFF         skip (op & 0x7F) pixels
  0x80 u16 w         w == 0        end of frame
                     w & 0x8000 == 0  skip w pixels
                     w & 0x4000     run (w & 0x3FFF) copies of the next byte
                     else           copy (w & 0x3FFF) bytes
"""
from __future__ import annotations

import struct


def apply_delta(canvas: bytearray, data: bytes) -> int:
    """Patch `canvas` in place; returns the number of bytes consumed."""
    p = 0
    pos = 0
    n = len(canvas)
    while p < len(data):
        op = data[p]
        p += 1
        if 0 < op < 0x80:
            canvas[pos : pos + op] = data[p : p + op]
            p += op
            pos += op
        elif op == 0:
            cnt, val = data[p], data[p + 1]
            p += 2
            canvas[pos : pos + cnt] = bytes([val]) * cnt
            pos += cnt
        elif op > 0x80:
            pos += op & 0x7F
        else:
            w = struct.unpack_from("<H", data, p)[0]
            p += 2
            if w == 0:
                break
            if not w & 0x8000:
                pos += w
            elif w & 0x4000:
                cnt = w & 0x3FFF
                canvas[pos : pos + cnt] = bytes([data[p]]) * cnt
                p += 1
                pos += cnt
            else:
                cnt = w & 0x3FFF
                canvas[pos : pos + cnt] = data[p : p + cnt]
                p += cnt
                pos += cnt
        if pos > n:
            raise ValueError("delta frame overruns canvas")
    return p
