"""Stage 1: extract every resource from a TLC MR game into a manifest + files.

usage: python extract.py <game_dir> <out_dir> [--palette RESID]

Output
  out_dir/manifest.json             one record per resource
  out_dir/raw/<resid>_<type>.bin    decompressed payload
  out_dir/img/<resid>[_<sub>].png   indexed PNG (exact palette indices, key index transparent)
  out_dir/palettes/<resid>.json     palette fragments
  out_dir/text/<resid>.txt          text resources
"""
from __future__ import annotations

import argparse
import glob
import json
import os
import struct

from PIL import Image

from formats.anim_delta import apply_delta
from formats.tlc_lpx import TRANSPARENT, parse_group, parse_lpx, parse_palette
from formats.tlc_mr import read_archive

DEFAULT_PALETTE = 0x1094  # first full 256-colour palette; only used for previews


def save_indexed(img, palette, path):
    key = img.key & 0xFF
    data = bytes(key if p == TRANSPARENT else p for p in img.pixels)
    im = Image.frombytes("P", (img.width, img.height), data)
    flat = []
    for c in palette:
        flat += list(c)
    im.putpalette(flat)
    im.info["transparency"] = key
    im.save(path, transparency=key)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("game_dir")
    ap.add_argument("out_dir")
    ap.add_argument("--palette", type=lambda s: int(s, 0), default=DEFAULT_PALETTE)
    a = ap.parse_args()

    for sub in ("raw", "img", "palettes", "text"):
        os.makedirs(os.path.join(a.out_dir, sub), exist_ok=True)

    archives = sorted(glob.glob(os.path.join(a.game_dir, "gizmo00[0-3].dat")))
    entries = [e for path in archives for e in read_archive(path)]

    palette = [(i, i, i) for i in range(256)]
    by_id = {e.resource_id: e for e in entries}
    if a.palette in by_id:
        start, cols = parse_palette(by_id[a.palette].data())
        palette[start : start + len(cols)] = cols

    manifest = []
    for e in entries:
        rid = f"{e.resource_id:04x}"
        rec = {"id": rid, "archive": e.archive, "index": e.index, "type": e.type_name,
               "compressed": bool(e.compression)}
        try:
            data = e.data()
        except Exception as ex:  # keep going, record the failure
            rec["error"] = str(ex)
            manifest.append(rec)
            continue
        rec["size"] = len(data)
        open(os.path.join(a.out_dir, "raw", f"{rid}_{e.type_name}.bin"), "wb").write(data)

        if e.type_name == "G":
            img = parse_lpx(data)
            rec.update(width=img.width, height=img.height, lpx_version=img.version, key=img.key)
            save_indexed(img, palette, os.path.join(a.out_dir, "img", f"{rid}.png"))
        elif e.type == 0x01:
            subs = []
            for si, (t, c, payload) in enumerate(parse_group(data)):
                s = {"type": chr(t) if 0x20 < t < 0x7F else f"x{t:02x}", "size": len(payload)}
                if payload[:4] == b"LPX\x1a":
                    img = parse_lpx(payload)
                    s.update(width=img.width, height=img.height)
                    save_indexed(img, palette, os.path.join(a.out_dir, "img", f"{rid}_{si:02d}.png"))
                elif t == ord("P"):
                    start, cols = parse_palette(payload)
                    s.update(first_color=start, colors=len(cols))
                    json.dump({"first": start, "colors": cols},
                              open(os.path.join(a.out_dir, "palettes", f"{rid}_{si:02d}.json"), "w"))
                else:
                    open(os.path.join(a.out_dir, "raw", f"{rid}_{si:02d}_{s['type']}.bin"), "wb").write(payload)
                subs.append(s)
            rec["group"] = subs
        elif e.type_name == "P":
            start, cols = parse_palette(data)
            rec.update(first_color=start, colors=len(cols))
            json.dump({"first": start, "colors": cols},
                      open(os.path.join(a.out_dir, "palettes", f"{rid}.json"), "w"))
        elif e.type_name in ("T", "H") or (e.type_name == "S" and not e.compression):
            open(os.path.join(a.out_dir, "text", f"{rid}.txt"), "w", encoding="latin-1").write(
                data.rstrip(b"\0").decode("latin-1"))
        manifest.append(rec)

    # delta-animation frames ('D' records that parse as RunSkipDump), played in id order on
    # a 320x200 canvas; each cumulative frame is written as an indexed PNG
    os.makedirs(os.path.join(a.out_dir, "anim"), exist_ok=True)
    canvas = bytearray(320 * 200)
    for e in entries:
        if e.type_name != "D" or e.archive != 3:
            continue
        try:
            apply_delta(canvas, e.data())
        except Exception:
            continue
        im = Image.frombytes("P", (320, 200), bytes(canvas))
        im.putpalette([v for c in palette for v in c])
        im.save(os.path.join(a.out_dir, "anim", f"{e.resource_id:04x}.png"))

    # engine power-on palette: DGROUP (seg 0xEA7) offset 0x24E in ssg.exe, 768 bytes of 6-bit RGB
    exe = os.path.join(a.game_dir, "ssg.exe")
    if os.path.exists(exe):
        d = open(exe, "rb").read()
        hdr = struct.unpack_from("<H", d, 8)[0] * 16
        raw = d[hdr + 0xEA7 * 16 + 0x24E : hdr + 0xEA7 * 16 + 0x24E + 768]
        cols = [tuple(v * 255 // 63 for v in raw[i : i + 3]) for i in range(0, 768, 3)]
        json.dump({"first": 0, "colors": cols},
                  open(os.path.join(a.out_dir, "palettes", "exe_default.json"), "w"))

    # gizmo004.dat: a bare u16 w, u16 h, raw 8-bit picture
    raw_path = os.path.join(a.game_dir, "gizmo004.dat")
    if os.path.exists(raw_path):
        d = open(raw_path, "rb").read()
        w, h = struct.unpack_from("<2H", d)
        im = Image.frombytes("P", (w, h), d[4 : 4 + w * h])
        im.putpalette([v for c in palette for v in c])
        im.save(os.path.join(a.out_dir, "img", "gizmo004.png"))
        manifest.append({"id": "gizmo004", "type": "raw_image", "width": w, "height": h})

    json.dump(manifest, open(os.path.join(a.out_dir, "manifest.json"), "w"), indent=1)
    from collections import Counter
    print(len(manifest), "resources;", Counter(r["type"] for r in manifest).most_common(),
          "errors:", sum("error" in r for r in manifest))


if __name__ == "__main__":
    main()
