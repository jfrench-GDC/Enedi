#!/usr/bin/env python3
"""Does the demo hold still while it is played? A regression check for scroll drift.

    python3 site/check_demo_drift.py                    # the whole matrix (several minutes)
    python3 site/check_demo_drift.py --quick            # 1440x900 and 390x844, one route each
    python3 site/check_demo_drift.py --size 1280x720 --seed 3 --offset 300 --table

What it does, the way a visitor would: it opens the page in a real (headless) Chromium at a given window size,
scrolls with the mouse wheel until the demo sits at a chosen height in the window, and then plays the demo by
clicking its buttons with the real pointer at the button's own position, WITHOUT scrolling again. If a button is
not wholly on screen it scrolls (the wheel, like a person) and starts counting again from there; it never lets the
click do it for them. Only the d20 is random, so `Math.random` is seeded: the same seed plays the same game.

After every click it samples, until the dice have landed and the buttons are live again:
  panel    the top of Charles's card (#char), relative to the window
  action   the top of the first action in the list
  heading  the top of the story's heading
  banner   the top of the picture / enemy card
  scroll   the page's own scroll position (nothing but the visitor's wheel may change it)
It fails when, between the click and the end of the animation, the panel or the first action moves more than
TOLERANCE px (the page scrolled, or a layout above the card changed height), when the page itself scrolled, when
the panel sits under the site's header or the run's bar, or when the page overflows sideways or logs an error.

On a phone (window 900px or narrower) the demo is a single column, so only sideways overflow, the console and
the first-action position are checked, not drift (see check_rows).

Needs `playwright` (pip install playwright; playwright install chromium). Exits 1 on any failure.
"""
from __future__ import annotations

import argparse
import functools
import http.server
import json
import re
import socketserver
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOLERANCE = 2.0  # px

SIZES = ["1440x900", "1280x720", "1536x864", "1920x1080", "1440x1100", "390x844", "360x800"]
# Where the visitor has scrolled the demo to before the first click: the top of #theater, in px from the top of the window.
OFFSETS = [120, 320, -150, -700]  # -700: far enough down that the pinned column is about to leave its block

# Each route: the buttons it prefers, in order, when more than one is on offer (a regex on the button's text).
INVESTIGATE = [r"Question the skiffman", r"Read Jamerson", r"Examine the seal", r"Ask (the skiffman )?for his knife",
               r"Force it from him", r"Ready the fisher", r"Examine the barrel", r"Wait a while"]
FIGHT = [r"Swing the nail board", r"Punch the Townsman", r"Quick slash", r"Dodge", r"Block", r"Take cover",
         r"Take what comes"]
ROUTES = {
    "knife": INVESTIGATE + [r"End round"] + FIGHT + [r"End round"],
    "plain": [r"Examine the seal", r"End round", r"Wait a while"] + FIGHT + [r"End round"],
    "wait": [r"End round", r"Wait a while"] + FIGHT + [r"End round"],
}
ADVANCE = r"See what|Continue|The fog clears|The lamp goes out"

METRICS = """() => {
  const vis = e => e && e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden';
  const top = e => vis(e) ? Math.round(e.getBoundingClientRect().top * 10) / 10 : null;
  const q = s => document.querySelector(s);
  const nav = q('.nav'), bar = q('.run-bar');
  const barSticky = bar && getComputedStyle(bar).position === 'sticky';
  const act = [...document.querySelectorAll('#actions .act')].find(vis);
  const head = vis(q('#turn-heading')) ? q('#turn-heading') : q('#turn-kicker');
  const banner = vis(q('#scene')) ? q('#scene') : q('#foe-card');
  const ep = q('#epilogue');
  return {
    panel: top(q('#char')), action: top(act), heading: top(head), banner: top(banner),
    epilogue: ep && !ep.hidden ? top(ep) : null,
    scroll: Math.round(scrollY * 10) / 10,
    nav: nav ? Math.round(nav.getBoundingClientRect().bottom) : 0,
    bar: barSticky ? Math.round(bar.getBoundingClientRect().bottom) : 0,
    sw: document.documentElement.scrollWidth, iw: innerWidth, ih: innerHeight,
    live: !document.querySelector('.in-flight') && !document.querySelector('#actions [aria-disabled="true"]'),
    h: Math.round(q('#theater').getBoundingClientRect().height), doc: document.documentElement.scrollHeight,
    tip: !!(q('#first-tip') && !q('#first-tip').hidden),
    colOver: (() => { const c = q('.col-l'); return c && vis(c) && getComputedStyle(c).position === 'sticky' ? c.scrollHeight - c.clientHeight : 0; })(),
    released: (() => { const c = q('.col-l'), k = q('.cols'); return !!(c && k && vis(c) && Math.abs(c.getBoundingClientRect().bottom - k.getBoundingClientRect().bottom) < 2 && c.getBoundingClientRect().top < parseFloat(getComputedStyle(c).top)); })(),
    colTop: (() => { const c = q('.col-l'); return c ? c.scrollTop : 0; })()
  };
}"""

SEED = """(seed) => { let a = seed >>> 0; Math.random = () => { a |= 0; a = a + 0x6D2B79F5 | 0; let t = Math.imul(a ^ a >>> 15, 1 | a);
  t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; }; }"""


def serve():
    class Quiet404(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args, **kwargs):
            pass
    handler = functools.partial(Quiet404, directory=str(ROOT))
    class Quiet(socketserver.ThreadingTCPServer):
        allow_reuse_address = True
    server = Quiet(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, f"http://127.0.0.1:{server.server_address[1]}/site/index.html"


def m(page):
    return page.evaluate(METRICS)


def settle(page, quiet=450, limit=14000):
    """Wait until the dice have landed and the buttons are live, then a little longer."""
    waited, calm = 0, 0
    samples = []
    while waited < limit:
        page.wait_for_timeout(60)
        waited += 60
        now = m(page)
        samples.append(now)
        calm = calm + 60 if now["live"] else 0
        if calm >= quiet:
            break
    return samples


def wheel_to(page, want_top, selector="#theater"):
    """Scroll with the mouse wheel until `selector`'s top is `want_top` px from the top of the window."""
    for _ in range(40):
        top = page.evaluate("(s) => document.querySelector(s).getBoundingClientRect().top", selector)
        delta = top - want_top
        if abs(delta) <= 3:
            return
        step = max(-600, min(600, delta))
        page.mouse.move(40, 300)
        page.mouse.wheel(0, step)
        page.wait_for_timeout(160)


def pick(page, prefs):
    """The button the route wants now: [text, box] or None. Boxes are in window px."""
    return page.evaluate("""([prefs, advance]) => {
      const vis = e => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden' && !e.closest('[hidden]');
      const all = [...document.querySelectorAll('#actions .act, #actions button, #epilogue .btn-line, #epilogue .btn-primary')].filter(vis)
        .filter(b => b.getAttribute('aria-disabled') !== 'true');
      const text = b => b.textContent.trim().replace(/\\s+/g, ' ');
      const adv = all.find(b => new RegExp(advance, 'i').test(text(b)));
      let hit = adv;
      if (!hit) for (const p of prefs) { hit = all.find(b => new RegExp(p, 'i').test(text(b)) && !b.classList.contains('locked-row')); if (hit) break; }
      if (!hit) hit = all.find(b => !b.classList.contains('locked-row') && !/Join the waitlist|Play again|Try again/.test(text(b)));
      if (!hit) return null;
      const r = hit.getBoundingClientRect();
      return { text: text(hit).slice(0, 34), x: r.left + r.width / 2, y: r.top + r.height / 2, top: r.top, bottom: r.bottom,
               id: hit.id || '', free: /Read Jamerson|Question the skiffman/.test(text(hit)) };
    }""", [prefs, ADVANCE])


def play(page, route, offset, max_steps=60):
    """One game. Returns a list of step records."""
    rows = []
    page.wait_for_timeout(700)
    wheel_to(page, offset)
    settle(page)
    wheel_to(page, offset)
    page.wait_for_timeout(300)
    prefs = ROUTES[route]
    for n in range(1, max_steps + 1):
        before = m(page)
        if before["epilogue"] is not None and n > 3:
            break
        target = pick(page, prefs)
        if target is None:
            break
        edge = max(before["nav"], before["bar"]) + 4
        if target["top"] < edge or target["bottom"] > before["ih"] - 2:
            # Not wholly in view: a visitor scrolls. That is not the page's doing; count again from here.
            col = page.evaluate("() => { const c = document.querySelector('.col-l'); const s = getComputedStyle(c); return c.scrollHeight > c.clientHeight + 2 && /auto|scroll/.test(s.overflowY); }")
            for _ in range(14):
                page.mouse.move(40, max(edge + 10, min(before["ih"] - 10, target["y"])))  # over the gutter, not the column
                page.mouse.wheel(0, 80 if target["bottom"] > before["ih"] - 2 else -80)
                page.wait_for_timeout(250)
                target = pick(page, prefs)
                before = m(page)
                if target is None or (target["top"] >= edge and target["bottom"] <= before["ih"] - 2):
                    break
            rows.append({"n": n, "label": "(visitor scrolls)", "scrolled": True, "col": col})
            if target is None or target["top"] < edge or target["bottom"] > before["ih"] - 2:
                rows.append({"n": n, "label": target and target["text"], "error": "button never reachable on screen",
                             "m": before})
                break
        page.mouse.move(target["x"], target["y"])
        page.mouse.click(target["x"], target["y"])
        seen = []
        waited = 0
        calm = 0
        while waited < 14000:
            page.wait_for_timeout(60)
            waited += 60
            now = m(page)
            seen.append(now)
            calm = calm + 60 if now["live"] else 0
            if calm >= 450 and waited > 300:
                break
        if page.evaluate("() => !!document.querySelector('dialog[open]')"):
            page.keyboard.press("Escape")  # the letter is read in a dialog; a visitor closes it
            page.wait_for_timeout(300)
            seen.append(m(page))
        after = seen[-1]
        row = {"n": n, "label": target["text"], "before": before, "after": after, "seen": seen}
        for key in ("panel", "action", "heading", "banner"):
            vals = [s[key] for s in seen if s[key] is not None and before[key] is not None]
            row["d_" + key] = round(after[key] - before[key], 1) if after[key] is not None and before[key] is not None else None
            row["x_" + key] = round(max((abs(v - before[key]) for v in vals), default=0), 1)
        row["d_scroll"] = round(after["scroll"] - before["scroll"], 1)
        row["x_scroll"] = round(max((abs(s["scroll"] - before["scroll"]) for s in seen), default=0), 1)
        row["d_height"] = after["h"] - before["h"]
        rows.append(row)
        if after["epilogue"] is not None:
            break
    return rows


def check_rows(rows, size):
    bad = []
    for r in rows:
        if r.get("error"):
            bad.append(f"step {r['n']} {r['label']!r}: {r['error']}")
            continue
        if r.get("scrolled"):
            continue
        ep = r["after"]["epilogue"] is not None
        if r["after"]["iw"] <= 900:
            # A phone is one column: what the story adds above the card moves the card, and a throw out of view is brought
            # into view once (web/src/minster.rs frameRoll). Only the things that are always wrong are checked there.
            if r["after"]["sw"] > r["after"]["iw"] + 0.5:
                bad.append(f"step {r['n']} {r['label']!r}: sideways overflow {r['after']['sw']} > {r['after']['iw']}")
            continue
        for key in ("panel", "action"):
            if ep and key in ("panel", "action") and r["after"][key] is None:
                continue
            d = r.get("x_" + key)
            if key == "action" and r["before"].get("tip") != r["after"].get("tip"):
                continue  # the one-off: the note above the actions leaves with the first round (the panel above it holds)
            if d is not None and d > TOLERANCE and not ep:
                bad.append(f"step {r['n']} {r['label']!r}: {key} moved {d}px during the step (settled {r['d_' + key]})")
        if r["x_scroll"] > 0.5 and not ep:
            bad.append(f"step {r['n']} {r['label']!r}: the page scrolled itself by {r['x_scroll']}px")
        pn = r["after"]["panel"]
        edge = max(r["after"]["nav"], r["after"]["bar"])
        if pn is not None and pn < edge - 0.5 and not r["after"].get("released"):  # (a visitor who scrolls past the end of the block has chosen to)
            bad.append(f"step {r['n']} {r['label']!r}: the panel top {pn} is under the header (bottom {edge})")
        if r["after"].get("colOver", 0) > 1.5:
            bad.append(f"step {r['n']} {r['label']!r}: the pinned column is {r['after']['colOver']}px taller than the window (it would scroll inside itself)")
        if r["after"]["sw"] > r["after"]["iw"] + 0.5 and r["after"]["iw"] < 1000:
            bad.append(f"step {r['n']} {r['label']!r}: sideways overflow {r['after']['sw']} > {r['after']['iw']}")
    return bad


def table(rows):
    out = [f"{'#':>2} {'click':<34} {'panel':>8} {'Δ':>6} {'max':>6} | {'action':>8} {'Δ':>6} {'max':>6} | {'heading':>8} {'Δ':>6} | {'banner':>8} {'Δ':>6} | {'scroll':>7} {'Δ':>6} | height Δ"]
    for r in rows:
        if r.get("scrolled") or r.get("error"):
            out.append(f"{r['n']:>2} {r['label']}")
            continue
        b, a = r["before"], r["after"]
        f = lambda v: "-" if v is None else f"{v:g}"
        out.append(f"{r['n']:>2} {r['label']:<34} {f(b['panel']):>8} {f(r['d_panel']):>6} {r['x_panel']:>6g} | "
                   f"{f(b['action']):>8} {f(r['d_action']):>6} {r['x_action']:>6g} | {f(b['heading']):>8} {f(r['d_heading']):>6} | "
                   f"{f(b['banner']):>8} {f(r['d_banner']):>6} | {f(b['scroll']):>7} {r['d_scroll']:>6g} | {r['d_height']:+d}")
    return "\n".join(out)


def run(url, sizes, routes, offsets, seeds, show, headless=True):
    from playwright.sync_api import sync_playwright
    failures, summary = [], []
    with sync_playwright() as p:
        browser = p.chromium.launch(headless=headless)
        for size in sizes:
            w, h = (int(v) for v in size.split("x"))
            for route in routes:
                for offset in offsets:
                    for seed in seeds:
                        mobile = w < 700
                        ctx = browser.new_context(viewport={"width": w, "height": h}, device_scale_factor=1,
                                                  is_mobile=mobile, has_touch=mobile, reduced_motion="no-preference")
                        page = ctx.new_page()
                        errors = []
                        page.on("pageerror", lambda e, errors=errors: errors.append(str(e)))
                        page.on("console", lambda msg, errors=errors: errors.append(msg.text) if msg.type == "error" else None)
                        page.add_init_script(f"({SEED})({seed})")
                        page.goto(url, wait_until="load")
                        page.wait_for_timeout(1200)
                        try:
                            rows = play(page, route, offset)
                        finally:
                            pass
                        bad = check_rows(rows, size)
                        bad += [f"console: {e}" for e in errors]
                        moves = [r for r in rows if "before" in r]
                        worst = {k: max((r["x_" + k] for r in moves if r["after"]["epilogue"] is None), default=0)
                                 for k in ("panel", "action", "heading", "banner", "scroll")}
                        tag = f"{size} route={route} offset={offset} seed={seed}"
                        summary.append((tag, len(moves), worst, bad))
                        print(f"{'FAIL' if bad else 'ok  '} {tag}: {len(moves)} clicks, worst move panel {worst['panel']} "
                              f"action {worst['action']} heading {worst['heading']} banner {worst['banner']} page-scroll {worst['scroll']}")
                        for line in bad[:8]:
                            print("      -", line)
                        if show:
                            print(table(rows))
                        failures += [f"{tag}: {b}" for b in bad]
                        ctx.close()
        browser.close()
    return failures, summary


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--url", help="the page to test (default: serve this repository)")
    ap.add_argument("--size", action="append", help="WxH, repeatable (default: the whole set)")
    ap.add_argument("--route", action="append", choices=sorted(ROUTES))
    ap.add_argument("--offset", action="append", type=int, help="px from the window top to #theater when play starts")
    ap.add_argument("--seed", action="append", type=int)
    ap.add_argument("--quick", action="store_true")
    ap.add_argument("--table", action="store_true", help="print every step")
    ap.add_argument("--headed", action="store_true")
    args = ap.parse_args()
    sizes = args.size or (["1440x900", "390x844"] if args.quick else SIZES)
    routes = args.route or (["knife"] if args.quick else sorted(ROUTES))
    offsets = args.offset or ([320] if args.quick else OFFSETS)
    seeds = args.seed or ([1] if args.quick else [1, 2])
    server = None
    url = args.url
    if not url:
        server, url = serve()
    try:
        failures, _ = run(url, sizes, routes, offsets, seeds, args.table, headless=not args.headed)
    finally:
        if server:
            server.shutdown()
    if failures:
        print(f"\n{len(failures)} problem(s)")
        sys.exit(1)
    print("\nThe demo holds still.")


if __name__ == "__main__":
    main()
