# python cmp.py tauri.png gpui_window.png out_prefix [x y w h]
# GPUI capture includes the 8 px invisible borders: the client is cropped at (8, 0).
import sys
from PIL import Image, ImageChops, ImageDraw
t = Image.open(sys.argv[1]).convert("RGB")
g = Image.open(sys.argv[2]).convert("RGB")
g = g.crop((8, 0, 8 + t.width, t.height))
x, y, w, h = (map(int, sys.argv[4:8]) if len(sys.argv) > 7 else (0, 0, t.width, t.height))
ct, cg = t.crop((x, y, x + w, y + h)), g.crop((x, y, x + w, y + h))
diff = ImageChops.difference(ct, cg)
img = Image.new("RGB", (w, h * 3 + 16), (255, 0, 255))
img.paste(ct, (0, 0)); img.paste(cg, (0, h + 8)); img.paste(diff.point(lambda v: min(255, v * 4)), (0, 2 * h + 16))
img.save(sys.argv[3] + ".png")
px = sum(1 for p in diff.getdata() if max(p) > 24)
print(f"differing pixels: {px} / {w*h} ({100*px/(w*h):.1f}%)")
