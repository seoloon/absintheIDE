# Usage: python cmp.py <mockup.png> <app.png> <out.png> x y w h   (coords in the 2880x1800 space)
# Stacks the same crop of the mockup (top) and the app (bottom), labelled.
import sys
from PIL import Image, ImageDraw
m, a, out = Image.open(sys.argv[1]).convert("RGB"), Image.open(sys.argv[2]).convert("RGB"), sys.argv[3]
x, y, w, h = map(int, sys.argv[4:8])
a = a.resize(m.size)
cm, ca = m.crop((x, y, x + w, y + h)), a.crop((x, y, x + w, y + h))
img = Image.new("RGB", (w, h * 2 + 8), (255, 0, 255))
img.paste(cm, (0, 0)); img.paste(ca, (0, h + 8))
d = ImageDraw.Draw(img); d.text((6, 4), "MAQUETTE", fill=(255, 0, 255)); d.text((6, h + 12), "APP", fill=(255, 0, 255))
img.save(out)
