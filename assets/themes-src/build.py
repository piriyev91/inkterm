#!/usr/bin/env python3
"""Renders the pictures of the ready-made themes (docs/specs/ready-themes.md, FR-RT-7).

Run: python3 assets/themes-src/build.py [name ...]     (needs Google Chrome; no network)
Draws each scene of scenes.js at 3 pixels per unit and writes assets/themes/<name>.webp: the
layer the lamp lights above the layer that shines by itself.
"""

import base64
import pathlib
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).resolve().parent
OUT = HERE.parent / "themes"
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
SCALE = 3
QUALITY = 0.86
PAGE = """<!doctype html><meta charset="utf-8"><body><script src="{js}"></script><script>
const [a, b] = render("{name}", {scale}), c = document.createElement("canvas");
c.width = a.width; c.height = 2 * a.height;
const g = c.getContext("2d"); g.drawImage(a, 0, 0); g.drawImage(b, 0, a.height);
document.body.textContent = c.toDataURL("image/webp", {quality});
</script>"""


def bake(name: str) -> str:
    with tempfile.TemporaryDirectory() as tmp:
        page = pathlib.Path(tmp) / "page.html"
        js = (HERE / "scenes.js").as_uri()
        page.write_text(PAGE.format(js=js, name=name, scale=SCALE, quality=QUALITY))
        run = subprocess.run(
            [CHROME, "--headless=new", "--use-mock-keychain", f"--user-data-dir={tmp}/profile", "--no-first-run",
             "--allow-file-access-from-files", "--virtual-time-budget=90000", "--dump-dom",
             page.as_uri()],
            capture_output=True, text=True, check=True)
    data = re.search(r"data:image/webp;base64,([A-Za-z0-9+/=]+)", run.stdout)
    if not data:
        sys.exit(f"{name}: no picture")
    webp = base64.b64decode(data.group(1))
    (OUT / f"{name}.webp").write_bytes(webp)
    return f"{name} {len(webp) // 1024} KB"


def main() -> None:
    OUT.mkdir(exist_ok=True)
    scenes = re.findall(r"^(\w+)\(g(?:,e)?(?:,R)?\)\{", (HERE / "scenes.js").read_text(), re.M)
    with ThreadPoolExecutor(4) as pool:
        for line in pool.map(bake, sys.argv[1:] or scenes):
            print(line)


if __name__ == "__main__":
    main()
