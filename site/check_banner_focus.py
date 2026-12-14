#!/usr/bin/env python3
"""Does every cropped picture on the page keep what it is a picture OF?

    python3 site/check_banner_focus.py              # the whole matrix, at the standard widths
    python3 site/check_banner_focus.py --quick      # 1440x900, 1280x720 and 390x844 only
    python3 site/check_banner_focus.py --suggest    # also print the object-position range that would pass
    python3 site/check_banner_focus.py --table      # print every row, not only the failures

The demo's banner (and the foe card's picture, the epilogue's picture, the Table section's phone art, the Studio poster) are
wide, short boxes filled with `object-fit: cover`, so some of the source picture is always cut off. This script opens the
real page in headless Chromium at each window size, reads each picture's box, natural size and computed `object-position`,
works out which rectangle of the SOURCE is visible (cover scale, then the position's offset), and checks that rectangle
against a table of focal regions measured from the art itself (FOCUS, below: fractions of the source's width and height).

  must   the part the picture is about (a face from brow to chin, the lantern's glass, the wax seal's mark). Failing fails the check.
  want   the nicer frame (the whole cap, the lantern's handle). Reported as a percentage of the region's area that shows; a
         tall enough box shows all of it, a short one gives some up; never a failure.

It also plays the first click the way a visitor does ("Play the demo"), and checks, on the desktop sizes, that the first whole
action is still wholly above the fold, and that every beat's picture shares one box (the banner never changes height between beats).

Needs `playwright` (pip install playwright; playwright install chromium). Exits 1 on any failure.
"""
from __future__ import annotations

import argparse
import functools
import http.server
import socketserver
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# (width, height) of the window. The first block is the standard set; the second varies the height of a desktop window,
# because the demo's banner height follows it (the first action must stay above the fold).
SIZES = ["1920x1080", "1440x900", "1280x720", "1024x768", "768x1024", "390x844", "360x800", "320x640"]
EXTRA = ["1366x768", "1280x800", "1536x864", "1440x1100", "1920x1200", "1024x600", "800x1000", "414x896", "375x667"]
QUICK = ["1440x900", "1280x720", "390x844"]

# Focal regions, as (x0, y0, x1, y1) fractions of the source picture, keyed by the file the page actually loads.
# Measured by eye on the art (see site/make_assets.py for where the files come from). A banner is wider than any of these
# pictures, so only the vertical range ever has to be chosen; the x ranges are checked all the same.
FOCUS = {
    # the Red Townsman, 900x448: cap (top), bloodshot eyes, nose, mouth, chin
    "townsman.webp": {
        "must": [("face, brim to chin", (0.30, 0.17, 0.55, 0.48))],
        "want": [("face with the cap", (0.28, 0.02, 0.57, 0.49))],
    },
    # the Slipway with the fog thinning, 900x448: the lantern on the barrel
    "empty-slipway.webp": {
        "must": [("lantern, glass and base", (0.81, 0.24, 0.92, 0.52))],
        "want": [("lantern with its handle, barrel rim", (0.81, 0.14, 0.92, 0.62))],
    },
    # the opening plate, 911x480: the skiffman in his boat (left) and the lantern on the barrel (right)
    "slipway.webp": {
        "must": [("lantern", (0.84, 0.28, 0.93, 0.52)), ("skiffman, head and back", (0.11, 0.37, 0.25, 0.58))],
        "want": [("lantern with its handle, the boat", (0.11, 0.19, 0.93, 0.70))],
    },
    # the skiffman, 780x425: eyes, nose, mouth, beard
    "skiffman.webp": {
        "must": [("eyes to mouth", (0.13, 0.31, 0.52, 0.58))],
        "want": [("face, brow to chin", (0.13, 0.26, 0.52, 0.75)), ("whole head with the cap", (0.09, 0.07, 0.54, 0.75))],
    },
    # the barrel, 780x427: the lantern (glass .12-.50) and the crimson wax that has run over the rim (.62-.93)
    "barrel.webp": {
        "must": [("wax seal on the rim", (0.52, 0.62, 0.76, 0.90))],
        "want": [("lantern glass", (0.38, 0.12, 0.68, 0.50)), ("lantern base and rim", (0.38, 0.45, 0.68, 0.62))],
    },
    # the seal close-up, 780x426: the leaf-and-diamond mark inside the wax
    "seal.webp": {
        "must": [("mark, diamond and arms", (0.44, 0.27, 0.66, 0.54))],
        "want": [("whole mark", (0.42, 0.24, 0.68, 0.74)), ("whole seal", (0.28, 0.08, 0.82, 0.97))],
    },
    # the Townsman's card picture, 720x416
    "enemy-card.webp": {
        "must": [("face, brim to chin", (0.33, 0.12, 0.62, 0.55))],
        "want": [("face with the cap", (0.31, 0.02, 0.64, 0.55))],
    },
    # the Studio poster: the board of cards in the middle of the screen (desktop) / the cards (mobile crop)
    "studio-poster.jpg": {"must": [("board of cards", (0.34, 0.52, 0.68, 0.86))], "want": []},
    "studio-poster-mobile.jpg": {"must": [("the four cards", (0.09, 0.03, 0.97, 0.875))], "want": []},
    # the library covers: a 4:5 plate in a 3:4 box loses a sliver at each side; nothing lives there
    "cover": {"must": [("plate without its edges", (0.04, 0.0, 0.96, 1.0))], "want": []},
    # the Table section's phone: a small box, so the lantern (the scene) and the first of the wax
    "barrel-phone": {"must": [("lantern, glass and base", (0.38, 0.14, 0.68, 0.57))], "want": [("wax seal on the rim", (0.52, 0.62, 0.76, 0.90))]},
    "charles.webp": {"must": [("face", (0.28, 0.08, 0.78, 0.72))], "want": []},
}

# What to measure: (label, selector, setup JS run once before, [how to name the focus table key])
STAGES = [(f"print-{n}", f"#print-{n}") for n in ("slipway", "skiffman", "barrel", "seal", "empty", "townsman")]
OTHERS = [
    ("foe-art", "#foe-art", "(() => { const c = document.getElementById('foe-card'); c.hidden = false; c.dataset.open = 'true'; })()"),
    ("ep-art-won", "#ep-art-won", "(() => { const t = document.getElementById('theater'), e = document.getElementById('epilogue'); t.dataset.end = 'won'; e.dataset.ending = 'won'; e.hidden = false; document.getElementById('ep-art-won').hidden = false; document.getElementById('ep-art-dead').hidden = true; })()"),
    ("ep-art-dead", "#ep-art-dead", "(() => { const t = document.getElementById('theater'), e = document.getElementById('epilogue'); t.dataset.end = 'dead'; e.dataset.ending = 'dead'; e.hidden = false; document.getElementById('ep-art-won').hidden = true; document.getElementById('ep-art-dead').hidden = false; })()"),
    ("phone-art", ".phone-art", "(() => { const f = document.getElementById('table-frame'); if (f) f.dataset.view = 'player'; })()"),
    ("studio-poster", ".film-open img", None),
    ("cover (library)", ".cover img", None),
    ("portrait", "#portrait", None),
]

MEASURE = """(sel) => {
  const img = document.querySelector(sel);
  if (!img) return null;
  const cs = getComputedStyle(img), r = img.getBoundingClientRect();
  const bl = parseFloat(cs.borderLeftWidth) + parseFloat(cs.paddingLeft), br = parseFloat(cs.borderRightWidth) + parseFloat(cs.paddingRight);
  const bt = parseFloat(cs.borderTopWidth) + parseFloat(cs.paddingTop), bb = parseFloat(cs.borderBottomWidth) + parseFloat(cs.paddingBottom);
  return { src: (img.currentSrc || img.src).split('/').pop(), nw: img.naturalWidth, nh: img.naturalHeight,
           w: r.width - bl - br, h: r.height - bt - bb, fit: cs.objectFit, pos: cs.objectPosition, shown: r.width > 0 && r.height > 0 };
}"""

FOLD = """() => {
  const vis = e => e && e.getClientRects().length;
  const a = [...document.querySelectorAll('#actions .act')].find(vis);
  const r = a && a.getBoundingClientRect();
  const p = document.getElementById('prints').getBoundingClientRect();
  const boxes = [...document.querySelectorAll('#prints img')].map(i => { const b = i.getBoundingClientRect(); return [Math.round(b.width * 10) / 10, Math.round(b.height * 10) / 10]; });
  return { ih: innerHeight, top: r && Math.round(r.top), bottom: r && Math.round(r.bottom), banner: [Math.round(p.width), Math.round(p.height)],
           boxes, sw: document.documentElement.scrollWidth, iw: innerWidth, doc: document.documentElement.scrollHeight };
}"""


def parse_pos(token: str, free: float) -> float:
    """One axis of a computed object-position -> the offset of the picture from the box's start edge, in px (<= 0 for cover)."""
    token = token.strip()
    if token.endswith("%"):
        return free * float(token[:-1]) / 100.0
    return float(token[:-2])  # px


def visible(m: dict) -> tuple[float, float, float, float]:
    """The visible rectangle of the source, as fractions of its width and height."""
    nw, nh, w, h = m["nw"], m["nh"], m["w"], m["h"]
    if m["fit"] != "cover":
        return (0.0, 0.0, 1.0, 1.0)
    s = max(w / nw, h / nh)
    dw, dh = nw * s, nh * s
    px, py = m["pos"].split()[:2]
    ox, oy = parse_pos(px, w - dw), parse_pos(py, h - dh)
    return (-ox / dw, -oy / dh, (-ox + w) / dw, (-oy + h) / dh)


def inside(region, vis, eps=0.004):
    return region[0] >= vis[0] - eps and region[1] >= vis[1] - eps and region[2] <= vis[2] + eps and region[3] <= vis[3] + eps


def covered(region, vis):
    x0, y0, x1, y1 = max(region[0], vis[0]), max(region[1], vis[1]), min(region[2], vis[2]), min(region[3], vis[3])
    area = (region[2] - region[0]) * (region[3] - region[1])
    return 0.0 if x1 <= x0 or y1 <= y0 or area <= 0 else (x1 - x0) * (y1 - y0) / area


def feasible_y(m: dict, regions):
    """The object-position y (in %) range that keeps every region wholly visible, or None."""
    s = max(m["w"] / m["nw"], m["h"] / m["nh"])
    dh = m["nh"] * s
    free = m["h"] - dh
    if free >= -0.5:
        return (0.0, 100.0)
    f = m["h"] / dh
    lo, hi = 0.0, 1.0
    for (_, y0, _, y1) in regions:
        # offset(frac of dh) = p*(1-f); need offset <= y0 and offset + f >= y1
        lo = max(lo, (y1 - f) / (1 - f))
        hi = min(hi, y0 / (1 - f))
    return (round(lo * 100, 1), round(hi * 100, 1)) if lo <= hi else None


def key_for(label: str, m: dict) -> str:
    if label.startswith("cover"):
        return "cover"
    if label == "phone-art":
        return "barrel-phone"
    return m["src"]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--quick", action="store_true")
    ap.add_argument("--table", action="store_true")
    ap.add_argument("--suggest", action="store_true")
    ap.add_argument("--size", action="append", help="WxH (repeatable) instead of the standard set")
    args = ap.parse_args()
    sizes = args.size or (QUICK if args.quick else SIZES + EXTRA)

    from playwright.sync_api import sync_playwright

    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *a):
            pass

    srv = socketserver.TCPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=str(ROOT)))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{srv.server_address[1]}/site/index.html"

    fails: list[str] = []
    warns: list[str] = []
    rows = 0
    worst_want: dict[str, float] = {}
    with sync_playwright() as p:
        browser = p.chromium.launch()
        for size in sizes:
            w, h = map(int, size.split("x"))
            page = browser.new_page(viewport={"width": w, "height": h})
            errors: list[str] = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.goto(url)
            page.wait_for_timeout(400)
            page.evaluate("document.querySelectorAll('img[loading=lazy]').forEach(i => i.loading = 'eager')")
            page.wait_for_timeout(900)
            print(f"== {size}")
            targets = [(lbl, sel, None) for lbl, sel in STAGES] + OTHERS
            for label, sel, setup in targets:
                if setup:
                    page.evaluate(setup)
                    page.wait_for_timeout(120)
                m = page.evaluate(MEASURE, sel)
                if not m or not m["nw"]:
                    continue
                if not m["shown"]:
                    if args.table:
                        print(f"   {label:16} (not shown at this size)")
                    continue
                key = key_for(label, m)
                focus = FOCUS.get(key)
                if focus is None:
                    warns.append(f"{size} {label}: no focal region for {key}")
                    continue
                vis = visible(m)
                rows += 1
                bad = [(n, r) for n, r in focus["must"] if not inside(r, vis)]
                wants = [(n, covered(r, vis)) for n, r in focus["want"]]
                wpct = min((c for _, c in wants), default=1.0)
                worst_want[label] = min(worst_want.get(label, 1.0), wpct)
                ba = m["w"] / m["h"]
                line = (f"   {label:16} {key:24} box {m['w']:.0f}x{m['h']:.0f} (1:{1 / ba:.2f})"
                        f" sees y {vis[1]:.2f}-{vis[3]:.2f}" + (f" x {vis[0]:.2f}-{vis[2]:.2f}" if vis[2] - vis[0] < 0.995 else "")
                        + f"  pos {m['pos']:12} must {'ok' if not bad else 'FAIL'}"
                        + ("  want " + " / ".join(f"{c * 100:.0f}%" for _, c in wants) if wants else ""))
                if bad:
                    fails.append(f"{size} {label}: {', '.join(n for n, _ in bad)} not in frame (sees y {vis[1]:.2f}-{vis[3]:.2f}, x {vis[0]:.2f}-{vis[2]:.2f})")
                if args.table or bad or args.suggest:
                    print(line)
                if args.suggest and focus["must"]:
                    fy = feasible_y(m, [r for _, r in focus["must"]])
                    want_all = feasible_y(m, [r for _, r in focus["must"]] + [r for _, r in focus["want"]]) if focus["want"] else fy
                    print(f"      object-position y that keeps the must-keep: {fy};  and the want-regions too: {want_all}")
            # the first click and the banner's one box
            page2 = browser.new_page(viewport={"width": w, "height": h})
            page2.goto(url)
            page2.wait_for_timeout(500)
            page2.click('a.btn.btn-primary[href="#play"]')
            page2.wait_for_timeout(2400)
            f = page2.evaluate(FOLD)
            same = len({tuple(b) for b in f["boxes"]}) == 1
            desktop = w >= 1024 and h >= 700
            tag = "" if f["bottom"] is None else f" first action {f['top']}-{f['bottom']} of {f['ih']}px"
            ok_fold = not desktop or (f["bottom"] is not None and f["bottom"] <= f["ih"])
            print(f"   banner {f['banner'][0]}x{f['banner'][1]} (1:{f['banner'][0] / max(f['banner'][1], 1):.2f}),{tag}, page {f['doc']}px, "
                  f"one box for all beats: {'yes' if same else 'NO'}")
            if not ok_fold:
                fails.append(f"{size}: the first action's bottom edge ({f['bottom']}) is not above the fold ({f['ih']})")
            if not same:
                fails.append(f"{size}: the beats' pictures do not share one box: {f['boxes']}")
            if f["sw"] > f["iw"]:
                fails.append(f"{size}: sideways overflow ({f['sw']} > {f['iw']})")
            if errors:
                fails.append(f"{size}: page errors {errors[:2]}")
            page2.close()
            page.close()
        browser.close()

    print()
    print("least of the 'want' regions that show, over every size: " + ", ".join(f"{k} {v * 100:.0f}%" for k, v in worst_want.items()))
    for wmsg in warns:
        print("warn:", wmsg)
    if fails:
        print(f"\n{len(fails)} problem(s) in {rows} measurements:")
        for x in fails:
            print("  FAIL", x)
        return 1
    print(f"\nEvery must-keep region is in frame ({rows} measurements over {len(sizes)} window sizes).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
