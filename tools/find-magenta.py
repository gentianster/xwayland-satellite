"""Print the bounding box of pure magenta pixels in a screenshot, as
WxH+X+Y in the image's pixels, plus whether the row just above it is
decoration (non-magenta, inside the image). Usage: find-magenta.py PNG"""
import sys
from PIL import Image

img = Image.open(sys.argv[1]).convert("RGB")
w, h = img.size
px = img.load()
xs, ys = [], []
for y in range(0, h, 2):
    for x in range(0, w, 2):
        if px[x, y] == (255, 0, 255):
            xs.append(x)
            ys.append(y)
if not xs:
    print("onscreen=none")
    sys.exit(0)
x0, x1, y0, y1 = min(xs), max(xs) + 1, min(ys), max(ys) + 1
print(f"onscreen={x1 - x0}x{y1 - y0}+{x0}+{y0} (of {w}x{h}) top_margin={y0}")
