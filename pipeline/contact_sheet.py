"""Make a labelled contact sheet: python contact_sheet.py <img_dir> <out.png> id1 id2 ... (or --largest N / --random N)"""
import os, random, sys
from PIL import Image, ImageDraw
src, out, *ids = sys.argv[1:]
files = sorted(f[:-4] for f in os.listdir(src) if f.endswith('.png'))
if ids and ids[0] == '--largest':
    files.sort(key=lambda f: -Image.open(os.path.join(src, f + '.png')).size[0] * Image.open(os.path.join(src, f + '.png')).size[1])
    ids = files[: int(ids[1])]
elif ids and ids[0] == '--random':
    random.seed(1); ids = random.sample(files, int(ids[1]))
W = 1400; sheet = Image.new('RGB', (W, 3000), (255, 0, 255)); dr = ImageDraw.Draw(sheet)
x = y = rowh = 0
for i in ids:
    im = Image.open(os.path.join(src, i + '.png')).convert('RGBA')
    if im.width > W: im = im.resize((W, im.height * W // im.width))
    if x + im.width > W: x = 0; y += rowh + 14; rowh = 0
    sheet.paste(im, (x, y + 12), im); dr.text((x, y), i, fill=(255, 255, 255)); x += im.width + 6; rowh = max(rowh, im.height)
sheet.crop((0, 0, W, y + rowh + 14)).save(out)
