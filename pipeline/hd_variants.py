"""Render the palette variants the engine actually uses, ready for upscaling.

The engine (`SSG_PALETTE_LOG=<file>`) records every (picture, palette) pair it draws.
For each pair whose colours differ from the pipeline's own guess (`extracted/img_rgb`),
this writes `<stem>@<hash>.png` into the output folder. Upscale that folder into the HD
pack with upscale_comfy.py; the engine prefers these variants over plain `<stem>.png`.

usage: hd_variants.py <palette_log.json> <out_dir> [--all]
"""
import json
import os
import sys

import numpy as np
from PIL import Image

ROOT = os.path.join(os.path.dirname(__file__), "..")


def render(stem, colours):
    im = Image.open(os.path.join(ROOT, "extracted", "img", stem + ".png"))
    idx = np.array(im)
    pal = np.array(colours, dtype=np.uint8)
    rgb = pal[idx]
    alpha = np.full(idx.shape, 255, np.uint8)
    t = im.info.get("transparency")
    if isinstance(t, int):
        alpha[idx == t] = 0
    elif isinstance(t, bytes):
        alpha = np.array(t + b"\xff" * (256 - len(t)), np.uint8)[idx]
    return Image.fromarray(np.dstack([rgb, alpha]), "RGBA")


def main():
    log_path, out_dir = sys.argv[1], sys.argv[2]
    every = "--all" in sys.argv
    os.makedirs(out_dir, exist_ok=True)
    log = json.load(open(log_path))
    written = same = missing = 0
    for stem, pals in sorted(log.items()):
        if not os.path.exists(os.path.join(ROOT, "extracted", "img", stem + ".png")):
            missing += 1
            continue
        guess_path = os.path.join(ROOT, "extracted", "img_rgb", stem + ".png")
        guess = np.array(Image.open(guess_path).convert("RGBA")) if os.path.exists(guess_path) else None
        for h, colours in pals.items():
            im = render(stem, colours)
            if not every and guess is not None and np.array_equal(np.array(im), guess):
                same += 1
                continue
            im.save(os.path.join(out_dir, f"{stem}@{h}.png"))
            written += 1
    print(f"{written} variants written, {same} already matched the guess, {missing} not pictures")


if __name__ == "__main__":
    main()
