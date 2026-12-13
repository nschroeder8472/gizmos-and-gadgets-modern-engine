"""Stage 4: AI upscale of extracted RGBA images (game-agnostic).

usage: python upscale.py <in_dir> <out_dir> --model models/X.pth [--only id1,id2] [--pre 2] [--target 4]

Sprites have binary transparency. Run naively, a model smears the background colour into
the edges, so:
  1. Bleed the opaque colours into the transparent area (nearest opaque pixel) before upscaling.
  2. Upscale the RGB with the model.
  3. Upscale the alpha mask with the same model (mask as greyscale) and threshold it, so
     edges stay hard like the original, only at higher resolution.
"""
from __future__ import annotations

import argparse
import os

import numpy as np
import torch
from PIL import Image
from scipy import ndimage
from spandrel import ModelLoader


def bleed(rgb: np.ndarray, mask: np.ndarray) -> np.ndarray:
    if mask.all() or not mask.any():
        return rgb
    _, (iy, ix) = ndimage.distance_transform_edt(~mask, return_indices=True)
    return rgb[iy, ix]


def dedither(rgb: np.ndarray, mask: np.ndarray, strength: int = 2) -> np.ndarray:
    """Blend ordered/checkerboard dithering into the flat colour it imitates.

    A pixel counts as dithered when it differs from its 4-neighbours but matches its
    diagonal neighbours (checkerboard), or when it sits in a 1-pixel vertical or horizontal
    stripe. Such pixels are replaced by the 3x3 mean, so the model sees a smooth tone
    instead of amplifying the pattern into texture. Edges and solid areas are untouched.
    """
    f = rgb.astype(np.float32)
    out = f.copy()
    for _ in range(strength):
        p = np.pad(out, ((1, 1), (1, 1), (0, 0)), mode="edge")
        c = p[1:-1, 1:-1]
        n, s_, w, e = p[:-2, 1:-1], p[2:, 1:-1], p[1:-1, :-2], p[1:-1, 2:]
        nw, ne, sw, se = p[:-2, :-2], p[:-2, 2:], p[2:, :-2], p[2:, 2:]
        d = lambda a, b: np.abs(a - b).sum(-1)
        thr = 12.0
        diff4 = (d(c, n) > thr) & (d(c, s_) > thr) & (d(c, w) > thr) & (d(c, e) > thr)
        same_diag = (d(c, nw) < thr) & (d(c, se) < thr) & (d(c, ne) < thr) & (d(c, sw) < thr)
        stripe_v = (d(c, w) > thr) & (d(c, e) > thr) & (d(w, e) < thr) & (d(c, n) < thr) & (d(c, s_) < thr)
        stripe_h = (d(c, n) > thr) & (d(c, s_) > thr) & (d(n, s_) < thr) & (d(c, w) < thr) & (d(c, e) < thr)
        # only low-contrast dither (a gradient), not real 1-pixel line art
        low = np.maximum(d(c, n), d(c, w)) < 160
        hit = ((diff4 & same_diag) | stripe_v | stripe_h) & low & mask
        hit |= np.pad(hit, 1)[:-2, 1:-1] | np.pad(hit, 1)[2:, 1:-1] | np.pad(hit, 1)[1:-1, :-2] | np.pad(hit, 1)[1:-1, 2:]
        hit &= mask
        mean = sum(p[y : y + out.shape[0], x : x + out.shape[1]] for y in range(3) for x in range(3)) / 9
        out = np.where(hit[..., None], mean, out)
    return out.round().clip(0, 255).astype(np.uint8)


@torch.inference_mode()
def run(model, arr: np.ndarray) -> np.ndarray:
    t = torch.from_numpy(arr).permute(2, 0, 1)[None].float().div(255).cuda()
    if model.supports_half:
        t = t.half()
    out = model(t)
    return out[0].float().clamp(0, 1).mul(255).round().byte().permute(1, 2, 0).cpu().numpy()


def pad_reflect(arr, p):
    return np.pad(arr, ((p, p), (p, p), (0, 0)), mode="edge")


def upscale_image(model, im: Image.Image, alpha_threshold: float, pre: int = 1,
                  target: int | None = None, dedither_strength: int = 0) -> Image.Image:
    """pre > 1 enlarges with nearest-neighbour first, so the model sees each source pixel
    as a block (keeps pixel-art edges crisper). The result is resized to `target`x the
    source (defaults to the model scale)."""
    target = target or model.scale
    w0, h0 = im.size
    if pre > 1:
        im = im.resize((w0 * pre, h0 * pre), Image.NEAREST)
    rgba = np.array(im.convert("RGBA"))
    rgb, a = rgba[..., :3], rgba[..., 3] > 127
    if dedither_strength:
        rgb = dedither(rgb, a, dedither_strength)
    rgb = bleed(rgb, a)
    s = model.scale
    p = 4  # padding avoids edge artefacts on tiny sprites
    out_rgb = run(model, pad_reflect(rgb, p))[p * s : -p * s, p * s : -p * s]
    if a.all():
        alpha = np.full(out_rgb.shape[:2], 255, np.uint8)
    else:
        m = np.repeat((a * 255).astype(np.uint8)[..., None], 3, axis=2)
        up = run(model, pad_reflect(m, p))[p * s : -p * s, p * s : -p * s].mean(axis=2)
        alpha = np.where(up >= alpha_threshold * 255, 255, 0).astype(np.uint8)
    out = Image.fromarray(np.dstack([out_rgb, alpha]), "RGBA")
    if out.size != (w0 * target, h0 * target):
        rgb_part = out.convert("RGB").resize((w0 * target, h0 * target), Image.LANCZOS)
        a_part = out.getchannel("A").resize((w0 * target, h0 * target), Image.NEAREST)
        out = Image.merge("RGBA", (*rgb_part.split(), a_part))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("in_dir")
    ap.add_argument("out_dir")
    ap.add_argument("--model", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--alpha-threshold", type=float, default=0.5)
    ap.add_argument("--pre", type=int, default=1, help="nearest-neighbour prescale before the model")
    ap.add_argument("--target", type=int, default=None, help="final scale factor vs source")
    ap.add_argument("--dedither", type=int, default=0, help="de-dither passes before upscaling (0=off)")
    a = ap.parse_args()

    model = ModelLoader().load_from_file(a.model).cuda().eval()
    if model.supports_half:
        model.half()
    os.makedirs(a.out_dir, exist_ok=True)
    only = set(filter(None, a.only.split(",")))
    files = sorted(f for f in os.listdir(a.in_dir) if f.endswith(".png"))
    if only:
        files = [f for f in files if f[:-4] in only]
    for i, fn in enumerate(files):
        im = Image.open(os.path.join(a.in_dir, fn))
        upscale_image(model, im, a.alpha_threshold, a.pre, a.target, a.dedither).save(os.path.join(a.out_dir, fn))
        if i % 100 == 0:
            print(f"{i}/{len(files)} {fn}", flush=True)
    print(f"done: {len(files)} images, x{model.scale}")


if __name__ == "__main__":
    main()
