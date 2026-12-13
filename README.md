# Super Solvers HD: remaster pipeline

The goal is a reusable pipeline that takes old 256-colour DOS games and rebuilds them at
high resolution. The pipeline extracts the assets, upscales them with AI, and runs them on a
reimplemented engine (the ScummVM-style approach). It does not recompile the original
binary: 16-bit real-mode code hard-codes 320x200.

The first target is *Super Solvers: Gizmos & Gadgets* (DOS, TLC 1993), in
`super-solvers-gizmos-gadgets/`. The original files are never modified.

## Layout

| Path | What |
|---|---|
| `pipeline/formats/` | Game-specific decoders (plugins): `tlc_mr.py` (archives and codec), `tlc_lpx.py` (images, palettes, groups), `anim_delta.py` (RunSkipDump delta frames) |
| `pipeline/extract.py` | Stage 1-2: archives to `extracted/` (manifest, raw payloads, indexed PNGs, palettes, text, animation frames) |
| `pipeline/palette_match.py` | Stage 3: palette per image. Exact pairs from code take priority, then structural rules, then a smoothness heuristic. Writes `img_rgb/` and `palette_map.json` |
| `pipeline/upscale.py` | Stage 4: AI upscale of RGBA images (any spandrel-supported model). Handles sprite alpha by bleeding colour into transparent areas and thresholding an upscaled mask |
| `pipeline/upscale_comfy.py` | Stage 4, preferred: SeedVR2 7B (one-step diffusion restoration) through a running ComfyUI server's HTTP API. Same alpha handling as `upscale.py` |
| `pipeline/compare.py`, `contact_sheet.py` | Review helpers |
| `re/unvroomm.py` | Flattens Borland VROOMM overlays into an analysis-only EXE so Ghidra sees all code |
| `re/run_ghidra.sh`, `re/ghidra_scripts/` | Headless Ghidra decompile to C (`re/ssg_flat.c`) |
| `re/find_palette_pairs.py`, `re/callsites.py` | Recover data from code patterns |
| `engine/` | Rust workspace. `tlc` is the library of format readers, cross-checked against the Python extraction. `ssg` is the engine (macroquad: one native binary for Windows, macOS and Linux) |
| `tools/` | Ghidra 12.2 and Temurin JDK 25 (portable) |
| `models/` | Upscale model weights |
| `.venv/` | Python 3.13 with torch 2.14+cu130, spandrel, capstone, numpy, pillow, scipy |

## Run

```
.venv/Scripts/python pipeline/extract.py super-solvers-gizmos-gadgets extracted
.venv/Scripts/python re/unvroomm.py super-solvers-gizmos-gadgets/ssg.exe re/ssg_flat.exe re/overlay_map.json
.venv/Scripts/python re/find_palette_pairs.py re/ssg_flat.exe extracted/palette_pairs.json
.venv/Scripts/python pipeline/palette_match.py extracted
.venv/Scripts/python pipeline/upscale.py extracted/img_rgb upscaled/siax_x4 --model models/4x_NMKD-Siax_200k.pth
# preferred: start ComfyUI first (in your ComfyUI folder: .venv/Scripts/python main.py --port 8188)
.venv/Scripts/python pipeline/upscale_comfy.py extracted/img_rgb upscaled/seedvr2_x4
```

The extract, palette_match and upscale steps run from the `pipeline/` directory, or with it as
the working directory for imports.

## Status

| Stage | Status |
|---|---|
| Container and codec | Done: 1898/1898 resources decode |
| Images (LPX v0/v1) | Done: 502 top-level images plus the images inside groups, 2959 PNGs in all |
| Palettes | Scene backgrounds are exact (12 pairs from code plus the N+1 rule). Sprites are heuristic: their true palette is whichever scene draws them, which needs scene data |
| Delta animations (archive 3 `D`) | Done: 202 frames (ending cutscene etc.) |
| Text (`S T H`) | Extracted |
| Fonts (`F`, `fnt\x1a`) | Not decoded yet: header `ver, nchars, height, ?`, a u16 offset table, then glyph bitmaps |
| `R` | Race track paths: 6-byte records (x, y, flag) |
| `A W I`, structured `D`, `L M` group sub-records | Not yet decoded. Likely scene, area and puzzle tables, to be read from the engine code |
| AI upscale | SeedVR2 7B fp8 through ComfyUI is the chosen model. It turns dithered gradients into smooth tones, keeps text legible and takes about 1 s per screen on the RTX 5090. Images under 16 px fall back to 4x_NMKD-Siax. GAN models (Siax, Remacri, Real-ESRGAN) amplify dithering into texture |
| Engine | Milestone 1: a scene viewer that loads the original data files, uses exact scene palettes, swaps in the HD pack with a toggle, and maps the mouse to 320x200 coordinates. Build with `cd engine && cargo run --release -- [game_dir] [hd_dir]` |

## Format notes (Gizmos & Gadgets, DOS)

### Executable
- **ssg.exe** is built with Borland C++ 1991, large model, with VROOMM overlays (`FBOV` at file 0x1ba00).
  - There are 35 overlay stubs, flagged 3 in the linker segment table at file offset 0xF030.
  - Overlay fixups store `segment-table index * 8`, not a segment value.
  - DGROUP is segment 0xEA7. The game uses VGA mode 13h.
- **Resource loader** is at 0x4FF:0x0D. A resource id is `(archive << 12) | index`.
  - The archive table is at DS:0x550 (gizmo000-003).
  - The cache loader applies a group's leading `P` sub-records.
- **Picture with palette** is `0x473:0x399 (image_id, palette_id)`. The palette is usually `image_id + 1`.
- **Power-on palette** is at DS:0x24E (768 bytes of 6-bit RGB). Every later palette fragment overwrites part of it.

### Archives and codec
- **MR archive**: `MR<n>\x1a`, then a u32 offset table. Record i starts at `offs[i] + 4`:
  `u8 type, u8 compressed, payload`.
- **Codec** (0xB48:0x2AA) is LZ77 plus canonical Huffman:
  - There are 286 literal/length symbols, with 4-bit code lengths.
  - Distances use a 12- or 13-bit window: a Huffman-coded high part plus 6 raw bits.
  - Full details are in `tlc_mr.py`.

### Images and palettes
- **LPX**: `LPX\x1a`, then u16 version, w, h, key and unknown fields.
  - v0 stores raw pixels.
  - v1 uses `00 n` for a run of n transparent pixels and `n ...` for n literal pixels.
- **Palette fragment** (`P`): u16 byte offset, u16 byte count, then 6-bit RGB values.
  - The engine has these slots:

    | Colours | Use |
    |---|---|
    | 0-15 | fixed |
    | 16-63 | UI and characters |
    | 64-255 | scene |
    | 192-255 | race tracks |

- **Group** (type 0x01): a u16 offset table of sub-records, each `type, 0, payload`.
- **gizmo004.dat** is a bare picture: u16 w, u16 h, then raw pixels (280x163).

## Prior art

- reverssg / ssgdecomp: reverse engineering and decompilation of the Win32 build (`ssgwin32.exe`).
  - https://codeberg.org/shuppy/reverssg
  - https://codeberg.org/shuppy/ssgdecomp
- mrcrowbar: its `supersolvers` module covers a different TLC codec. It does not match these files.
