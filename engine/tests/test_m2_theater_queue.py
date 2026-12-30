"""Continue on the browser table: the roll, then its answer, then the omen."""
import json
import re
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request

import pytest

from tests.test_m2_frame_routes import (
    _chrome_bin, _Cdp, _close_host, _open_host, _stop_chrome, _wait_js,
)
from pathlib import Path

DOCK = Path(__file__).resolve().parent / "python_games" / "scenarios" / "nightmare_dicebound.yaml"

STEP = """(() => {
  const theater = document.getElementById('theater');
  if (theater.classList.contains('hidden')) return null;
  const label = document.getElementById('theater-die-label');
  return {
    read: document.getElementById('theater-read').innerText,
    label: label.classList.contains('hidden') ? '' : label.textContent,
    die: document.getElementById('theater-die').textContent.trim(),
    pair: !document.getElementById('theater-die-b').classList.contains('hidden'),
    focus: document.activeElement && document.activeElement.id,
  };
})()"""

# Text the player can see, with the colours it is really painted in.
PAINT = """(() => {
  const rows = [];
  const clear = (c) => /rgba\\(.*, 0\\)|transparent/.test(c);
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const text = walk.currentNode.textContent.trim();
    const el = walk.currentNode.parentElement;
    if (!text || !el || el.closest('svg, script, style')) continue;
    const box = el.getBoundingClientRect();
    if (!box.width || !box.height) continue;
    if (!el.checkVisibility({opacityProperty: true, visibilityProperty: true})) continue;
    const under = [];
    let opacity = 1;
    let image = false;
    for (let at = el; at; at = at.parentElement) {
      const style = getComputedStyle(at);
      opacity *= Number(style.opacity);
      if (!clear(style.backgroundColor)) under.push(style.backgroundColor);
      if (style.backgroundImage !== 'none' && !under.length) image = true;
    }
    rows.push({text: text.slice(0, 40), cls: el.className || el.tagName, color: getComputedStyle(el).color,
               under, opacity, image, size: getComputedStyle(el).fontSize});
  }
  return rows;
})()"""


def _colour(text):
    numbers = [float(n) for n in re.findall(r"-?\d*\.?\d+(?:e-?\d+)?", text.replace("srgb", ""))]
    if text.startswith("color("):
        numbers = [n * 255 for n in numbers[:3]] + numbers[3:]
    return numbers[:3], (numbers[3] if len(numbers) > 3 else 1.0)


def _over(top, alpha, below):
    return [t * alpha + b * (1 - alpha) for t, b in zip(top, below)]


def _light(rgb):
    parts = [v / 255 for v in rgb]
    parts = [v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4 for v in parts]
    return 0.2126 * parts[0] + 0.7152 * parts[1] + 0.0722 * parts[2]


def contrast(row):
    ground = [0, 0, 0]
    for layer in reversed(row["under"]):
        rgb, alpha = _colour(layer)
        ground = _over(rgb, alpha, ground)
    rgb, alpha = _colour(row["color"])
    ink = _over(rgb, alpha * row["opacity"], ground)
    high, low = sorted((_light(ink), _light(ground)), reverse=True)
    return (high + 0.05) / (low + 0.05)


@pytest.fixture
def table(tmp_path):
    app, httpd, port = _open_host(
        DOCK, tmp_path / "queue.db", "queue", "queue-key", manual=True, force=True,
    )
    chrome = cdp = None
    user_dir = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
    try:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            debug = sock.getsockname()[1]
        chrome = subprocess.Popen(
            [_chrome_bin(), "--headless=new", "--disable-gpu", "--no-first-run",
             "--no-default-browser-check", "--window-size=1280,900",
             f"--user-data-dir={user_dir.name}", f"--remote-debugging-port={debug}", "about:blank"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True,
        )
        pages, deadline = [], time.time() + 60
        while not pages and time.time() < deadline:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{debug}/json/list") as reply:
                    pages = [p for p in json.loads(reply.read()) if p.get("type") == "page"]
            except (urllib.error.URLError, ConnectionError, TimeoutError):
                time.sleep(0.2)
        assert pages, "Chrome DevTools did not start"
        cdp = _Cdp(pages[0]["webSocketDebuggerUrl"])
        cdp.call("Page.enable")
        cdp.call("Runtime.enable")
        yield app, cdp, f"http://127.0.0.1:{port}/classic?k=queue-key"
    finally:
        if cdp is not None:
            cdp.close()
        if chrome is not None:
            _stop_chrome(chrome)
        user_dir.cleanup()
        _close_host(app, httpd)


def _sit(cdp, url):
    cdp.call("Page.navigate", url=url)
    _wait_js(cdp, "[...document.querySelectorAll('button')].some((b) => "
                  "b.textContent.trim().startsWith('Play as ')) "
                  "|| document.querySelectorAll('button.panel-chip').length > 0")
    cdp.evaluate("(() => { const b = [...document.querySelectorAll('button')]"
                 ".find((b) => b.textContent.trim().startsWith('Play as ')); if (b) b.click(); return true; })()")
    _wait_js(cdp, "document.querySelectorAll('button.panel-chip').length > 0")
    # The seat is chosen once; its panel must be gone before the table is judged.
    _wait_js(cdp, "![...document.querySelectorAll('.cg-play, #cg-play')].some((b) => b.checkVisibility())")


def _roll(app, *, boss=False):
    """The three dice one exchange leaves behind."""
    app.last_theater = {"family": "dicebound", "mode": "d20", "action": "Strike", "d20": 12,
                        "natural": 12, "outcome": "success", "event_id": "roll-1"}
    app.last_gate = dict(app.last_theater)
    app._remember_incoming({
        "attacker_name": "Dock Rat", "d20": 17, "to_hit": 2, "total": 19, "ac": 12,
        "would_hit": True, "dice": [17, 5] if boss else [17], "tier": "boss" if boss else "",
    })
    app._remember_omen({"kind": "omen", "d20": 6, "name": "Fear", "tier": "minor",
                        "line": "Your hands shake."})


def _settled(cdp, want, die):
    _wait_js(cdp, f"document.getElementById('theater-read').innerText.toLowerCase().includes({json.dumps(want.lower())})"
                  " && !document.getElementById('theater').classList.contains('hidden')")
    # The die tumbles for under a second, longer on a busy machine; its outcome stays covered until it lands.
    _wait_js(cdp, "!document.querySelector('#theater .is-covered') && "
                  f"document.getElementById('theater-die').textContent.trim() === {json.dumps(die)}")
    return cdp.evaluate(STEP)


def _press(cdp, key, code):
    for kind in ("keyDown", "keyUp"):
        cdp.call("Input.dispatchKeyEvent", type=kind, key=key, code=key,
                 windowsVirtualKeyCode=code, **({"text": "\r"} if key == "Enter" and kind == "keyDown" else {}))


def test_requirement_15_continue_steps_through_the_roll_its_answer_and_the_omen(table):
    app, cdp, url = table
    _roll(app)
    _sit(cdp, url)

    first = _settled(cdp, "strike", "12")
    assert (first["label"], first["die"], first["focus"]) == ("", "12", "theater-ok"), first
    # Tab has nowhere to go behind the open die.
    _press(cdp, "Tab", 9)
    assert cdp.evaluate(STEP)["focus"] == "theater-ok"

    _press(cdp, "Enter", 13)
    second = _settled(cdp, "dock rat", "17")
    assert (second["label"], second["die"], second["focus"]) == ("Enemy Die", "17", "theater-ok"), second

    _press(cdp, "Enter", 13)
    third = _settled(cdp, "your hands shake", "6")
    assert (third["label"], third["die"], third["focus"]) == ("Red Die", "6", "theater-ok"), third

    _press(cdp, "Enter", 13)
    _wait_js(cdp, "document.getElementById('theater').classList.contains('hidden')")

    # A refresh is the same table, so nothing opens again.
    _sit(cdp, url)
    time.sleep(1)
    assert cdp.evaluate(STEP) is None

    # The next answer opens alone, and a boss throws a pair.
    app._remember_incoming({
        "attacker_name": "Harbour King", "d20": 9, "to_hit": 0, "total": 9, "ac": 12,
        "would_hit": False, "dice": [9, 14], "tier": "boss"})
    _sit(cdp, url)
    boss = _settled(cdp, "harbour king", "9")
    assert (boss["label"], boss["die"], boss["pair"]) == ("Boss Die", "9", True), boss


@pytest.mark.parametrize("width,height", [(1280, 900), (390, 844)])
def test_requirement_15_the_table_reads_clearly_wide_and_narrow(table, width, height):
    app, cdp, url = table
    cdp.call("Emulation.setDeviceMetricsOverride", width=width, height=height,
             deviceScaleFactor=1, mobile=width < 600)
    _sit(cdp, url)
    seen = {"table": cdp.evaluate(PAINT)}
    fits = cdp.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
    assert fits, "the table scrolls sideways"
    _roll(app)
    _sit(cdp, url)
    for name, words, die in (("roll", "strike", "12"), ("answer", "dock rat", "17"),
                             ("omen", "your hands shake", "6")):
        _settled(cdp, words, die)
        seen[name] = cdp.evaluate(PAINT)
        inside = cdp.evaluate("(() => { const b = document.getElementById('theater-ok').getBoundingClientRect();"
                              "return b.top >= 0 && b.bottom <= innerHeight && b.left >= 0 && b.right <= innerWidth; })()")
        assert inside, f"Continue is off the screen on the {name}"
        cdp.evaluate("document.getElementById('theater-ok').click()")
    faint = sorted({
        (round(contrast(row), 2), row["text"], str(row["cls"]), row["color"], tuple(row["under"][:2]))
        for rows in seen.values() for row in rows
        if not row["image"] and contrast(row) < (3 if float(row["size"][:-2]) >= 24 else 4.5)
    })
    assert not faint, "\n".join(map(str, faint))
