"""Stage 4 (diffusion variant): upscale through a running ComfyUI server with SeedVR2.

SeedVR2 is a one-step diffusion restoration model. It redraws detail instead of
sharpening pixels, which handles dithering and thin features far better than GAN
upscalers. ComfyUI (0.4x) ships native SeedVR2 nodes; this script builds the image
workflow, queues one job per image over the HTTP API and collects the results.

Transparency is handled outside the model, as in upscale.py: the RGB is colour-bled
under transparent areas before upscaling, and the alpha mask is upscaled separately
(Lanczos plus threshold) and reattached.

usage: python upscale_comfy.py <in_dir> <out_dir> [--only ids] [--scale 4]
         [--unet seedvr2_7b_fp8_e4m3fn.safetensors] [--resize lanczos|nearest-exact]
         [--color lab|wavelet|adain|none] [--server http://127.0.0.1:8188]
"""
from __future__ import annotations

import argparse
import io
import json
import os
import time
import urllib.parse
import urllib.request
import uuid

import numpy as np
from PIL import Image

from upscale import bleed, dedither


def workflow(image_name, scale, unet, vae, resize, color, seed=1):
    return {
        "1": {"class_type": "LoadImage", "inputs": {"image": image_name}},
        "2": {"class_type": "ResizeImageMaskNode", "inputs": {
            "input": ["1", 0], "resize_type": "scale by multiplier",
            "resize_type.multiplier": scale, "scale_method": resize}},
        "3": {"class_type": "SeedVR2Preprocess", "inputs": {"resized_images": ["2", 0]}},
        "4": {"class_type": "VAELoader", "inputs": {"vae_name": vae}},
        "5": {"class_type": "VAEEncodeTiled", "inputs": {
            "pixels": ["3", 0], "vae": ["4", 0], "tile_size": 512, "overlap": 128,
            "temporal_size": 64, "temporal_overlap": 8}},
        "6": {"class_type": "UNETLoader", "inputs": {"unet_name": unet, "weight_dtype": "default"}},
        "7": {"class_type": "SeedVR2Conditioning", "inputs": {"model": ["6", 0], "vae_conditioning": ["5", 0]}},
        "8": {"class_type": "KSampler", "inputs": {
            "model": ["6", 0], "positive": ["7", 0], "negative": ["7", 1], "latent_image": ["5", 0],
            "seed": seed, "steps": 1, "cfg": 1, "sampler_name": "euler", "scheduler": "simple",
            "denoise": 1}},
        "9": {"class_type": "VAEDecodeTiled", "inputs": {
            "samples": ["8", 0], "vae": ["4", 0], "tile_size": 512, "overlap": 128,
            "temporal_size": 64, "temporal_overlap": 8}},
        "10": {"class_type": "SeedVR2PostProcessing", "inputs": {
            "images": ["9", 0], "original_resized_images": ["2", 0], "color_correction_method": color}},
        "11": {"class_type": "SaveImage", "inputs": {"images": ["10", 0], "filename_prefix": "ssg_up"}},
    }


class Comfy:
    def __init__(self, server):
        self.server = server.rstrip("/")
        self.client = str(uuid.uuid4())

    def _req(self, path, data=None, headers=None):
        req = urllib.request.Request(self.server + path, data=data, headers=headers or {})
        with urllib.request.urlopen(req) as r:
            return r.read()

    def upload(self, png_bytes, name):
        boundary = uuid.uuid4().hex
        body = (f"--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"{name}\"\r\n"
                f"Content-Type: image/png\r\n\r\n").encode() + png_bytes + (
                f"\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"subfolder\"\r\n\r\nssg"
                f"\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"overwrite\"\r\n\r\ntrue"
                f"\r\n--{boundary}--\r\n").encode()
        r = json.loads(self._req("/upload/image", body,
                                 {"Content-Type": f"multipart/form-data; boundary={boundary}"}))
        return f"{r['subfolder']}/{r['name']}" if r.get("subfolder") else r["name"]

    def run(self, wf, timeout=600):
        r = json.loads(self._req("/prompt", json.dumps({"prompt": wf, "client_id": self.client}).encode(),
                                 {"Content-Type": "application/json"}))
        pid = r["prompt_id"]
        t0 = time.time()
        while time.time() - t0 < timeout:
            h = json.loads(self._req(f"/history/{pid}"))
            if pid in h:
                st = h[pid].get("status", {})
                if st.get("status_str") == "error":
                    raise RuntimeError(json.dumps(st.get("messages"))[:2000])
                for out in h[pid]["outputs"].values():
                    for img in out.get("images", []):
                        q = urllib.parse.urlencode(img)
                        return Image.open(io.BytesIO(self._req(f"/view?{q}")))
            time.sleep(0.5)
        raise TimeoutError(pid)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("in_dir")
    ap.add_argument("out_dir")
    ap.add_argument("--only", default="")
    ap.add_argument("--scale", type=float, default=4)
    ap.add_argument("--unet", default="seedvr2_7b_fp8_e4m3fn.safetensors")
    ap.add_argument("--vae", default="seedvr2_ema_vae_fp16.safetensors")
    ap.add_argument("--resize", default="lanczos")
    ap.add_argument("--color", default="lab")
    ap.add_argument("--dedither", type=int, default=0)
    ap.add_argument("--min-side", type=int, default=16, help="skip images smaller than this (use GAN result)")
    ap.add_argument("--pad-small", type=int, default=0,
                    help="pad images smaller than this many pixels (edge colours) instead of skipping them")
    ap.add_argument("--skip-existing", action="store_true")
    ap.add_argument("--server", default="http://127.0.0.1:8188")
    a = ap.parse_args()

    c = Comfy(a.server)
    os.makedirs(a.out_dir, exist_ok=True)
    only = set(filter(None, a.only.split(",")))
    files = sorted(f for f in os.listdir(a.in_dir) if f.endswith(".png") and (not only or f[:-4] in only))
    for i, fn in enumerate(files):
        if a.skip_existing and os.path.exists(os.path.join(a.out_dir, fn)):
            continue
        im = Image.open(os.path.join(a.in_dir, fn)).convert("RGBA")
        if min(im.size) < max(a.min_side, 1) and not a.pad_small:
            continue
        rgba = np.array(im)
        mask = rgba[..., 3] > 127
        rgb = rgba[..., :3]
        if a.dedither:
            rgb = dedither(rgb, mask, a.dedither)
        rgb = bleed(rgb, mask)
        if a.pad_small and min(im.size) < a.pad_small:
            pw, ph = max(0, a.pad_small - im.width), max(0, a.pad_small - im.height)
            rgb = np.pad(rgb, ((0, ph), (0, pw), (0, 0)), mode="edge")
        buf = io.BytesIO()
        Image.fromarray(rgb).save(buf, "PNG")
        name = c.upload(buf.getvalue(), fn)
        t0 = time.time()
        out = c.run(workflow(name, a.scale, a.unet, a.vae, a.resize, a.color)).convert("RGB")
        tw, th = round(im.width * a.scale), round(im.height * a.scale)
        if a.pad_small and min(im.size) < a.pad_small:
            out = out.crop((0, 0, tw, th))
        if out.size != (tw, th):  # SeedVR2 pads to multiples of 16
            out = out.crop((0, 0, tw, th)) if out.width >= tw and out.height >= th else out.resize((tw, th), Image.LANCZOS)
        if mask.all():
            alpha = Image.new("L", (tw, th), 255)
        else:
            alpha = Image.fromarray((mask * 255).astype(np.uint8)).resize((tw, th), Image.LANCZOS)
            alpha = alpha.point(lambda v: 255 if v >= 128 else 0)
        Image.merge("RGBA", (*out.split(), alpha)).save(os.path.join(a.out_dir, fn))
        print(f"{i + 1}/{len(files)} {fn} {time.time() - t0:.1f}s", flush=True)


if __name__ == "__main__":
    main()
