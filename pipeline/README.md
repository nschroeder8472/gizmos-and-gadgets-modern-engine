# Remaster pipeline

Extracts the game's pictures and upscales them into an HD art pack the engine can load.
Run each step from this folder, or with it as the working directory for imports.

| Path | What |
|---|---|
| `pipeline/formats/` | Game-specific decoders (plugins): `tlc_mr.py` (archives and codec), `tlc_lpx.py` (images, palettes, groups), `anim_delta.py` (RunSkipDump delta frames) |
| `pipeline/extract.py` | Stage 1-2: archives to `extracted/` (manifest, raw payloads, indexed PNGs, palettes, text, animation frames) |
| `pipeline/palette_match.py` | Stage 3: palette per image. Exact pairs from code take priority, then structural rules, then a smoothness heuristic. Writes `img_rgb/` and `palette_map.json` |
| `pipeline/upscale.py` | Stage 4: AI upscale of RGBA images (any spandrel-supported model). Handles sprite alpha by bleeding colour into transparent areas and thresholding an upscaled mask |
| `pipeline/upscale_comfy.py` | Stage 4, preferred: SeedVR2 7B (one-step diffusion restoration) through a running ComfyUI server's HTTP API. Same alpha handling as `upscale.py` |
| `pipeline/compare.py`, `contact_sheet.py` | Review helpers |

## Run

```
.venv/Scripts/python pipeline/extract.py super-solvers-gizmos-gadgets extracted
.venv/Scripts/python pipeline/palette_match.py extracted
.venv/Scripts/python pipeline/upscale.py extracted/img_rgb upscaled/siax_x4 --model models/4x_NMKD-Siax_200k.pth
# preferred: start ComfyUI first (in your ComfyUI folder: .venv/Scripts/python main.py --port 8188)
.venv/Scripts/python pipeline/upscale_comfy.py extracted/img_rgb upscaled/seedvr2_x4
```

`palette_match.py` also takes exact (picture, palette) pairs from
`extracted/palette_pairs.json` when present. Better palettes come from the engine itself:
`SSG_PALETTE_LOG=<file.json>` records every picture with the palette it is drawn with, and
`hd_variants.py` renders those for upscaling as `<stem>@<hash>.png`.

SeedVR2 7B fp8 through ComfyUI is the chosen model: it turns dithered gradients into smooth
tones and keeps text legible. Images under 16 px fall back to 4x_NMKD-Siax. GAN models
(Siax, Remacri, Real-ESRGAN) amplify dithering into texture.

The engine loads a pack with `cargo run --release -- <game_dir> <hd_dir>` (see
`../engine/README.md`). Packs are made from the game's pictures, so they are never shared.
