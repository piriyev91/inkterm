# sample2.py IMG X0 Y0 X1 Y1 : paper tone at sheet-relative points: 11x11 box, mean of the
# brightest half of the pixels (paper, not glyph strokes). Uses magick for raw pixels.
import subprocess, sys
img, x0, y0, x1, y1 = sys.argv[1], *map(float, sys.argv[2:6])
pts = [("UL", 0.03, 0.04), ("UL2", 0.10, 0.10), ("top", 0.50, 0.04), ("UR", 0.97, 0.04), ("UR2", 0.90, 0.10),
       ("midL", 0.03, 0.50), ("mid", 0.45, 0.55), ("midR", 0.97, 0.50), ("LL", 0.03, 0.96),
       ("pool", 0.45, 0.90), ("LR", 0.97, 0.96)]
for name, fx, fy in pts:
    x = int(x0 + (x1 - x0) * fx) - 5; y = int(y0 + (y1 - y0) * fy) - 5
    raw = subprocess.run(["magick", img, "-crop", f"11x11+{x}+{y}", "+repage", "-depth", "8", "rgb:-"], capture_output=True).stdout
    px = [tuple(raw[i:i + 3]) for i in range(0, len(raw), 3)]
    px.sort(key=lambda p: 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2], reverse=True)
    top = px[: max(1, len(px) // 2)]
    c = [round(sum(p[k] for p in top) / len(top)) for k in range(3)]
    print(name, "#%02X%02X%02X" % tuple(c))
