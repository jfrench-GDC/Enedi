"""Copy and optimise the homepage run's art from the Enedi-Mobile design bundle.

    python3 site/make_assets.py [/path/to/Enedi-Mobile]

The bundle is read, never edited. What is used goes to site/assets/enedi/play (rasters),
site/assets/enedi/dice (the dice pack's marks, plus a d20 per result) and
site/assets/enedi/icons (the engraved marks). Run it again and it rewrites the same files.
"""
from __future__ import annotations

import re
import shutil
import sys
from pathlib import Path

from PIL import Image

BUNDLE = Path(sys.argv[1] if len(sys.argv) > 1 else "/tmp/enedi-mobile/Enedi-Mobile")
OUT = Path(__file__).resolve().parent / "assets" / "enedi"
PLAY, DICE, ICONS = OUT / "play", OUT / "dice", OUT / "icons"

# banner scenes: bundle file -> (output, width, webp quality). The first three are already sharp at 2x.
SCENES = {
    "slipway": ("slipway", 911, 74), "empty-slipway": ("empty-slipway", 900, 74), "townsman": ("townsman", 900, 74),
    "skiffman": ("skiffman", 780, 80), "barrel": ("barrel", 780, 80), "seal": ("seal", 780, 80),
}
# The bundle's art/ exports of the skiffman, barrel and seal banners are ~487px wide, soft at 2x on a phone.
# plates/ holds different pictures (portrait woodcuts on bone paper, not these scenes), so there is no
# sharper source for the same image: these three are enlarged once, with Lanczos and a light unsharp
# mask, which reads crisper than the browser's own bilinear stretch of the small file.
# engraved pictograms drawn on a baked dark ground: the ground is keyed out
KEYED = {"letter": "letter", "dialogue": "speech", "bell": "bell"}  # written as .webp with alpha
# icons used as they are
MARKS = ["dm-tome.svg", "dm-hourglass.svg", "vital-body.svg", "vital-sanity.svg", "face-resolve.svg", "journal-locations.svg"]
# the four d4 faces of Charles's pool (the engine's attributes), and the blank face
POOL = ["brawn", "finesse", "vision", "insight", "empty"]


def slim_icon(src, dst, eps=0.07):
    """The bundle icon is one 24-unit path of ~1,400 traced polygons with three
    decimals per point (~250 KB). It is drawn at 24px here, so the outlines are
    simplified (Douglas-Peucker, 0.07 unit = under 0.1px) and rounded to one
    decimal: visually the same, a fraction of the weight."""
    import math
    import re
    text = Path(src).read_text()
    d = re.search(r'd="(.*?)"', text, re.S)

    def dp(pts):
        if len(pts) < 3:
            return pts
        (x1, y1), (x2, y2) = pts[0], pts[-1]
        far, at = 0.0, 0
        for i in range(1, len(pts) - 1):
            x, y = pts[i]
            num = abs((y2 - y1) * x - (x2 - x1) * y + x2 * y1 - y2 * x1)
            den = math.hypot(y2 - y1, x2 - x1) or 1e-9
            if num / den > far:
                far, at = num / den, i
        if far <= eps:
            return [pts[0], pts[-1]]
        return dp(pts[: at + 1])[:-1] + dp(pts[at:])

    parts = []
    for ring in re.findall(r"M([^MZ]*)Z", d.group(1)):
        pts = [tuple(map(float, q.split(","))) for q in ring.split()]
        if len(pts) < 4:
            continue
        # a closed outline: split at the point farthest from the start so
        # the two halves have a real baseline
        k = max(range(len(pts)), key=lambda i: math.hypot(pts[i][0] - pts[0][0], pts[i][1] - pts[0][1]))
        if k == 0:
            continue
        pts = dp(pts[: k + 1])[:-1] + dp(pts[k:] + [pts[0]])[:-1]
        if len(pts) < 3:
            continue
        parts.append("M" + " ".join(f"{round(x, 1):g},{round(y, 1):g}" for x, y in pts) + "Z")
    Path(dst).write_text(text[: d.start(1)] + "".join(parts) + text[d.end(1):])


def save_webp(src: Path, dst: Path, width: int, quality: int = 80) -> None:
    from PIL import ImageFilter

    im = Image.open(src).convert("RGB")
    if im.width != width:
        up = width > im.width
        im = im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)
        if up:
            im = im.filter(ImageFilter.UnsharpMask(radius=1.0, percent=50, threshold=2))
    im.save(dst, "WEBP", quality=quality, method=6)


def key_out(src: Path, dst: Path) -> None:
    """Engraved marks on a near-black ground: let the ground go, keep the ink."""
    im = Image.open(src).convert("RGB")
    px = im.load()
    out = Image.new("RGBA", im.size)
    po = out.load()
    for y in range(im.height):
        for x in range(im.width):
            r, g, b = px[x, y]
            alpha = max(0.0, min(1.0, (max(r, g, b) - 34) / 70))
            po[x, y] = (r, g, b, round(alpha * 255))
    out.save(dst, "WEBP", quality=88, method=6)


def hull(points):
    """Andrew's monotone chain."""
    def cross(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    lower, upper = [], []
    for p in points:
        while len(lower) >= 2 and cross(lower[-2], lower[-1], p) <= 0:
            lower.pop()
        lower.append(p)
    for p in reversed(points):
        while len(upper) >= 2 and cross(upper[-2], upper[-1], p) <= 0:
            upper.pop()
        upper.append(p)
    return lower[:-1] + upper[:-1]


def die_svgs() -> None:
    """A rolled d20 for every result: bone (the investigator's) and obsidian with a blood rim (the enemy's).

    The bundle ships the bone d20 with its numeral per result and the unmarked bodies. The
    obsidian die is the unmarked obsidian body with the same numeral, inked in bone.
    """
    out = DICE / "d20"
    out.mkdir(parents=True, exist_ok=True)
    body = (BUNDLE / "dice/bodies/d20-obsidian.svg").read_text()
    for n in range(1, 21):
        rolled = (BUNDLE / f"dice/rolls/d20/{n}.svg").read_text()
        shutil.copy(BUNDLE / f"dice/rolls/d20/{n}.svg", out / f"bone-{n}.svg")
        numeral = re.search(r'<g fill="#181511" transform="[^"]*">.*?</g>(?=</svg>)', rolled, re.S)
        if not numeral:
            raise SystemExit(f"d20 {n}: numeral not found")
        mark = numeral.group(0).replace('fill="#181511"', 'fill="#F5E8D0"', 1)
        obsidian = body.replace("</svg>", mark + "</svg>")
        # the blood rim of the Townsman's die: the outline of the whole solid, drawn over the facets
        pts = sorted({(float(x), float(y)) for pair in re.findall(r'<polygon points="([^"]+)"', body)
                      for x, y in (c.split(",") for c in pair.split())})
        rim = " ".join(f"{x:.3f},{y:.3f}" for x, y in hull(pts))
        obsidian = obsidian.replace("</svg>", f'<polygon points="{rim}" fill="none" stroke="#851F1B" stroke-width="2.6" stroke-linejoin="round"/></svg>')
        (out / f"obsidian-{n}.svg").write_text(obsidian)


def main() -> None:
    PLAY.mkdir(parents=True, exist_ok=True)
    DICE.mkdir(parents=True, exist_ok=True)
    ICONS.mkdir(parents=True, exist_ok=True)
    art = BUNDLE / "art"
    for name, (stem, width, quality) in SCENES.items():
        save_webp(art / f"{name}.png", PLAY / f"{stem}.webp", width, quality)
    save_webp(art / "enemy-card.png", PLAY / "enemy-card.webp", 720)
    save_webp(art / "enemy-portrait.png", PLAY / "enemy-portrait.webp", 195, 85)
    save_webp(art / "charles.png", PLAY / "charles.webp", 180, 85)
    # the red mist either side of the Townsman's die: the die itself is left out
    roll = Image.open(art / "enemy-roll-11.png").convert("RGB")
    roll.crop((0, 0, 252, roll.height)).save(PLAY / "mist-left.webp", "WEBP", quality=80, method=6)
    roll.crop((604, 0, roll.width, roll.height)).save(PLAY / "mist-right.webp", "WEBP", quality=80, method=6)
    for name, stem in KEYED.items():
        key_out(art / f"{name}.png", PLAY / f"{stem}.webp")
    for name in MARKS:
        slim_icon(BUNDLE / "icons" / name, ICONS / name)
    for name in POOL:
        shutil.copy(BUNDLE / f"dice/rolls/dicebound/{name}.svg", DICE / f"{name}.svg")
    shutil.copy(BUNDLE / "dice/states/d4-used-overlay.svg", DICE / "used-overlay.svg")
    shutil.copy(BUNDLE / "ui/arrow-right.svg", OUT / "ui" / "arrow-right.svg")
    shutil.copy(BUNDLE / "ui/arrow-down.svg", OUT / "ui" / "arrow-down.svg")
    die_svgs()
    for path in sorted(PLAY.iterdir()):
        print(f"{path.stat().st_size:>8}  {path.relative_to(OUT)}")


if __name__ == "__main__":
    main()
