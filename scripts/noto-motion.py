# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow==12.0.0"]
# ///
"""Fetches the Noto animated emoji of scripts/noto-motion.tsv and writes the small copies that
Inkterm ships (docs/specs/ai-motion.md, section 3).

Run: uv run scripts/noto-motion.py
Reads 512 px animated WebP from fonts.gstatic.com (kept in target/noto-src/), writes 96 px
animated WebP to assets/motion/<name>.webp and prints the ASSETS.md table rows.
"""

import concurrent.futures
import hashlib
import io
import pathlib
import urllib.request

from PIL import Image, ImageSequence

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "target" / "noto-src"
OUT = ROOT / "assets" / "motion"
URL = "https://fonts.gstatic.com/s/e/notoemoji/latest/{}/512.webp"
SIDE = 96


def convert(row: tuple[str, str, str]) -> str:
    code, name, group = row
    src = SRC / f"{code}.webp"
    if not src.exists():
        with urllib.request.urlopen(URL.format(code), timeout=60) as r:
            src.write_bytes(r.read())
    frames, durations = [], []
    with Image.open(io.BytesIO(src.read_bytes())) as im:
        for f in ImageSequence.Iterator(im):
            frames.append(f.convert("RGBA").resize((SIDE, SIDE), Image.Resampling.LANCZOS))
            durations.append(f.info["duration"])
    out = OUT / f"{name}.webp"
    frames[0].save(
        out, "WEBP", save_all=True, append_images=frames[1:], duration=durations, loop=0,
        quality=80, alpha_quality=90, method=6,
    )
    data = out.read_bytes()
    with Image.open(io.BytesIO(data)) as im:
        # Pillow joins equal neighbours into one longer frame: count what was written.
        written = []
        for f in ImageSequence.Iterator(im):
            f.load()  # sets the duration
            written.append(f.info["duration"])
    if sum(written) != sum(durations):
        raise SystemExit(f"{name}: {sum(written)} ms written, {sum(durations)} ms read")
    sha = hashlib.sha256(data).hexdigest()
    return f"| `motion/{name}.webp` | {group} | `{code}` | {len(written)} | {sum(written)} | `{sha}` |"


def main() -> None:
    lines = (ROOT / "scripts" / "noto-motion.tsv").read_text().splitlines()
    rows = [tuple(l.split("\t")) for l in lines if l and not l.startswith("#")]
    SRC.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        for line in pool.map(convert, rows):
            print(line)


if __name__ == "__main__":
    main()
