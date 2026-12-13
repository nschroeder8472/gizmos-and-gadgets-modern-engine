"""Side-by-side crop comparison: python compare.py out.png id x y w h dirA [dirB ...]
First column is the source scaled with nearest-neighbour; coords are in source pixels."""
import sys
from PIL import Image, ImageDraw
out, iid, x, y, w, h, *dirs = sys.argv[1:]
x, y, w, h = map(int, (x, y, w, h))
src = Image.open(f'extracted/img_rgb/{iid}.png').convert('RGBA')
S = 4
tiles = [('nearest', src.crop((x, y, x + w, y + h)).resize((w * S, h * S), Image.NEAREST))]
for d in dirs:
    im = Image.open(f'{d}/{iid}.png').convert('RGBA')
    tiles.append((d.split('/')[-1], im.crop((x * S, y * S, (x + w) * S, (y + h) * S))))
sheet = Image.new('RGB', (len(tiles) * (w * S + 6), h * S + 14), (60, 60, 60))
dr = ImageDraw.Draw(sheet)
for i, (name, t) in enumerate(tiles):
    sheet.paste(t, (i * (w * S + 6), 14), t); dr.text((i * (w * S + 6), 0), name, fill=(255, 255, 0))
sheet.save(out)
