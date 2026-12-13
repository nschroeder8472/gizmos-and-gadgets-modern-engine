"""Guess which palette each indexed image is drawn with (game-agnostic heuristic).

Indexed games swap palettes per scene, often as fragments that each overwrite part of
the 256-colour table. Real artwork is locally smooth in RGB, so we score a palette by
the mean colour distance between neighbouring opaque pixels. The score is evaluated
cheaply from a 256x256 co-occurrence matrix of neighbouring index pairs.

Search, for each image:
  1. Pick the best full palette as the base.
  2. Greedily overlay fragments while the score improves. A palette stored in the same
     group as the image gets a bonus.
Used indices that no chosen palette defines are heavily penalised.

Exact (image -> palette) pairs recovered from the engine code (palette_pairs.json,
see re/find_palette_pairs.py) override the heuristic. Downstream stages read only
palette_map.json.

usage: python palette_match.py <extracted_dir>
"""
from __future__ import annotations

import json
import os
import sys

import numpy as np
from PIL import Image

UNDEFINED_PENALTY = 1e4
BASE = "exe_default"  # optional palettes/exe_default.json written by the game plugin


def load_palettes(ext_dir):
    pals = {}
    pdir = os.path.join(ext_dir, "palettes")
    for fn in sorted(os.listdir(pdir)):
        p = json.load(open(os.path.join(pdir, fn)))
        pals[fn[:-5]] = (p["first"], np.array(p["colors"], dtype=np.float32).reshape(-1, 3))
    return pals


def cooccurrence(idx, mask):
    c = np.zeros((256, 256), np.float64)
    for a, b, m in ((idx[:, 1:], idx[:, :-1], mask[:, 1:] & mask[:, :-1]),
                    (idx[1:], idx[:-1], mask[1:] & mask[:-1])):
        np.add.at(c, (a[m], b[m]), 1)
    return c / max(c.sum(), 1)


def score(stats, used, pal, defined):
    """Neighbour colour distance relative to the distance between random pixel pairs.

    A bare neighbour distance favours dark, low-contrast palettes. Dividing by the
    image-wide spread rewards palettes where neighbours are similar *and* the picture
    as a whole has contrast. stats = (cooc, outer): both restricted to used indices.
    """
    cooc, outer = stats
    undefined = (~defined[used]).sum()
    p = pal[used]
    d = np.abs(p[:, None, :] - p[None, :, :]).sum(-1)
    return float((cooc * d).sum() + 1.0) / float((outer * d).sum() + 30.0) + UNDEFINED_PENALTY * undefined


def apply(base, defined, frag):
    start, cols = frag
    b, d = base.copy(), defined.copy()
    b[start : start + len(cols)] = cols
    d[start : start + len(cols)] = True
    return b, d


def match(cooc, used, pals, group_id):
    full = [k for k, (s, c) in pals.items() if s == 0 and len(c) >= 255]
    frags = [k for k in pals if k not in full]
    empty = (np.zeros((256, 3), np.float32), np.zeros(256, bool))
    if BASE in pals:  # engine's power-on palette: everything else is drawn over it
        empty = apply(*empty, pals[BASE])
    best_name, best = [], empty
    best_s = score(cooc, used, *empty)
    for k in full:
        if k == BASE:
            continue
        cand = apply(*empty, pals[k])
        s = score(cooc, used, *cand)
        if s < best_s:
            best_name, best, best_s = [k], cand, s
    improved = True
    while improved:
        improved = False
        for k in frags:
            if k in best_name:
                continue
            cand = apply(*best, pals[k])
            s = score(cooc, used, *cand)
            if group_id and k.startswith(group_id + "_"):
                s *= 0.9
            if s < best_s - 1e-6:
                best_name, best, best_s, improved = best_name + [k], cand, s, True
    return best_name, best


def image_stats(path):
    im = Image.open(path)
    idx = np.array(im)
    key = im.info.get("transparency")
    mask = idx != key if isinstance(key, int) else np.ones_like(idx, bool)
    return idx, mask


def joint_stats(items):
    """Sum co-occurrence and histogram over several images that share one palette."""
    cooc = np.zeros((256, 256))
    hist = np.zeros(256)
    for idx, mask in items:
        if mask.sum() < 2:
            continue
        n = mask.sum()
        cooc += cooccurrence(idx, mask) * n
        hist += np.bincount(idx[mask].ravel(), minlength=256)
    used = np.nonzero(hist)[0]
    if len(used) == 0:
        return None
    hist = hist[used] / hist.sum()
    c = cooc[np.ix_(used, used)]
    return used, (c / max(c.sum(), 1e-9), np.outer(hist, hist))


def main():
    """Images in one group (files named <group>_<n>.png) share a palette and are matched jointly."""
    ext = sys.argv[1]
    pals = load_palettes(ext)
    os.makedirs(os.path.join(ext, "img_rgb"), exist_ok=True)
    clusters = {}
    for fn in sorted(os.listdir(os.path.join(ext, "img"))):
        name = fn[:-4]
        clusters.setdefault(name.split("_")[0] if "_" in name else name, []).append(name)
    # exact pairs recovered from the engine code take precedence over the heuristic
    pairs_path = os.path.join(ext, "palette_pairs.json")
    pairs = json.load(open(pairs_path)) if os.path.exists(pairs_path) else {}
    # structural rules from the loader: (1) a group's own leading P records are applied
    # when the group loads; (2) TLC stores a picture's palette as the next resource (N+1)
    for cid in clusters:
        own = sorted(k for k in pals if k.startswith(cid + "_"))
        if own and cid not in pairs:
            pairs[cid] = ["+".join(own)]
        nxt = f"{int(cid, 16) + 1:04x}" if all(c in "0123456789abcdef" for c in cid) else None
        if nxt in pals and cid not in pairs:
            pairs[cid] = [nxt]
    result = {}
    for cid, names in clusters.items():
        items = {n: image_stats(os.path.join(ext, "img", n + ".png")) for n in names}
        js = joint_stats(items.values())
        if js is None:
            continue
        used, stats = js
        if cid in pairs and all(k in pals for k in pairs[cid][0].split("+")):
            chosen = pairs[cid][0].split("+")
            pal, defined = apply(np.zeros((256, 3), np.float32), np.zeros(256, bool), pals[BASE])
            for k in chosen:
                pal, defined = apply(pal, defined, pals[k])
            if pals[chosen[0]][0] != 0:  # fragment only: let the heuristic pick the base under it
                base_names, _ = match(stats, used, {k: v for k, v in pals.items()
                                                    if v[0] == 0 or k == BASE}, None)
                for k in base_names + chosen:
                    pal, defined = apply(pal, defined, pals[k])
                chosen = base_names + chosen
        else:
            chosen, (pal, _) = match(stats, used, pals, cid if len(names) > 1 else None)
        pal8 = pal.astype(np.uint8)
        for n, (idx, mask) in items.items():
            result[n] = chosen
            rgba = np.dstack([pal8[idx], (mask * 255).astype(np.uint8)])
            Image.fromarray(rgba, "RGBA").save(os.path.join(ext, "img_rgb", n + ".png"))
    json.dump(result, open(os.path.join(ext, "palette_map.json"), "w"), indent=1)
    from collections import Counter
    print(len(result), "images;", Counter("+".join(v) for v in result.values()).most_common(12))


if __name__ == "__main__":
    main()
