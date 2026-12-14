"""Cut the phone poster for the Studio film.

    python3 site/make_studio_poster.py

The 16:9 poster shrinks to a smudge on a phone, so below 700px the page uses a crop of the
4K walkthrough instead: one board node (The Slipway) with the places and people it connects to,
taken at 27s, large enough to read. Needs ffmpeg and Pillow. Writes
site/assets/enedi/studio-poster-mobile.jpg (1200x900, 4:3).
"""
from __future__ import annotations

import subprocess
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
VIDEO = HERE / "assets" / "enedi" / "slipway-studio.mp4"
OUT = HERE / "assets" / "enedi" / "studio-poster-mobile.jpg"
AT = "27"
BOX = (1050, 820, 2250, 1720)  # left, top, right, bottom in the 3840x2160 frame


def main() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        frame = Path(tmp) / "frame.png"
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-ss", AT, "-i", str(VIDEO), "-frames:v", "1", str(frame)], check=True)
        Image.open(frame).convert("RGB").crop(BOX).save(OUT, quality=84, optimize=True, progressive=True)
    print(OUT, OUT.stat().st_size)


if __name__ == "__main__":
    main()
