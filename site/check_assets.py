"""Every local file the homepage and its demo point at must exist: python3 site/check_assets.py

The same missing-file and outside-site results, without the vendor or git notes below, are:
    cargo run --locked --manifest-path site/asset-check/Cargo.toml -- --site site
build_minster.py runs that Rust command. This script remains the equivalent check.
The same vendor stale list, without copying, is:
    cargo run --locked --manifest-path site/vendor-check/Cargo.toml -- --site site
build_minster.py runs that command before it writes. This script still warns through
sync_vendor.py. Pillow covers and vendor-manifest.json stay in that script.
dice.js, icon.svg, and audio are copied by copy-vendor-bytes.

Reads index.html, faq.html, privacy.html, the stylesheets, minster.js and minster-data.js, and lists each local
src / href / poster / srcset / data-src* / url() / script it finds. It also expands the demo's built names (the dice
pack's marks, a d20 per result, the row icons) so a renamed or deleted picture cannot go unnoticed.
It also fails on any reference that leaves site/ (a "../" path, or a root-absolute one), so the folder deploys on its
own, and warns when a vendored copy (assets/enedi/vendor, library, audio, brand) is older than its source in the repo,
with the command that refreshes it (python3 site/sync_vendor.py).
Exit status 1 and a list of what is missing or outside site/, otherwise silence. build_minster.py runs the Rust checker on every build and --check.
"""
import re
import sys
from pathlib import Path

SITE = Path(__file__).resolve().parent
PAGES = ["index.html", "faq.html", "privacy.html", "sketch-gothic.html"]
STYLES = ["minster.css", "sections.css", "page.css"]
SCRIPTS = ["minster.js", "sections.js", "waitlist.js", "minster-data.js"]
MARKS = ["brawn", "finesse", "vision", "insight", "empty"]  # minster.js: marks
REMOTE = re.compile(r"^(?:[a-z][a-z0-9+.-]*:|//|#|%23|data:|mailto:|tel:|javascript:)", re.I)
ATTR = re.compile(r"""\b(?:src|href|poster|data-[\w-]*src[\w-]*)\s*=\s*(["'])(.*?)\1""", re.I | re.S)
SRCSET = re.compile(r"""\bsrcset\s*=\s*(["'])(.*?)\1""", re.I | re.S)
URL = re.compile(r"""url\(\s*(["']?)([^)"']+)\1\s*\)""", re.I)
LITERAL = re.compile(r"""["'`]((?:\.\./)?assets/[^"'`$\s]+?\.[a-z0-9]{2,5})["'`]""", re.I)
UP = re.compile(r"""["'`(]\s*(\.\./[^"'`)\s]*)""")  # any quoted "../something" in a script or page


def refs(text, pattern, group=2):
    for match in pattern.finditer(text):
        yield match.group(group)


def local(ref):
    ref = ref.strip().split("#")[0].split("?")[0]
    return ref if ref and not REMOTE.match(ref) else None


def collect():
    found = {}  # path relative to SITE -> where it was named

    def add(name, ref, base=SITE):
        ref = local(ref)
        if ref:
            found.setdefault((base / ref).resolve(), set()).add(name)

    for page in PAGES:
        path = SITE / page
        if not path.exists():
            continue
        text = path.read_text(encoding="utf-8")
        for ref in refs(text, ATTR):
            add(page, ref)
        for blob in refs(text, SRCSET):
            for item in blob.split(","):
                add(page, item.strip().split(" ")[0])
        for ref in refs(text, URL, 2):
            add(page, ref)
    for sheet in STYLES:
        path = SITE / sheet
        if path.exists():
            for ref in refs(path.read_text(encoding="utf-8"), URL, 2):
                add(sheet, ref)
    for script in SCRIPTS:
        path = SITE / script
        if path.exists():
            for ref in refs(path.read_text(encoding="utf-8"), LITERAL, 1):
                add(script, ref)

    # Names the demo builds at run time (minster.js: art, play, marks, dieFile, ROW_ICON, the portrait).
    js = (SITE / "minster.js").read_text(encoding="utf-8")
    art = re.search(r'const art = "([^"]+)"', js).group(1)
    play = re.search(r'const play = "([^"]+)"', js).group(1)
    for mark in MARKS:
        add("minster.js (pool dice)", f"{art}{mark}.svg")
    add("minster.js (spent die)", f"{art}used-overlay.svg")
    for face in range(1, 21):
        for kind in ("bone", "obsidian"):
            add("minster.js (d20)", f"{art}d20/{kind}-{face}.svg")
    for icon in re.findall(r'(?:letter|ask|knife): "([^"]+\.(?:webp|png|svg))"', js):
        add("minster.js (row icons)", f"{play}{icon}")
    # The scene mixer and ambience play the tracks minster-data.js names, from assets/enedi/audio.
    data = (SITE / "minster-data.js").read_text(encoding="utf-8")
    block = re.search(r'"tracks"\s*:\s*\{(.*?)\}', data, re.S)
    for track in re.findall(r'"([\w.-]+\.mp3)"', block.group(1)) if block else []:
        add("minster-data.js (tracks)", f"assets/enedi/audio/{track}")
    return found


def outside():
    """Every reference that resolves outside site/, plus any quoted "../" path in the pages, styles and scripts."""
    bad = []
    for path, where in sorted(collect().items()):
        if SITE not in path.parents:
            bad.append(f"{path}  (named in {', '.join(sorted(where))})")
    for name in PAGES + STYLES + SCRIPTS:
        path = SITE / name
        if path.exists():
            for hit in sorted(set(UP.findall(path.read_text(encoding="utf-8")))):
                bad.append(f"{hit}  (named in {name})")
    return sorted(set(bad))


def missing():
    bad = []
    for path, where in sorted(collect().items()):
        if SITE not in path.parents:
            continue  # reported by outside()
        if not path.exists() or (path.is_file() and path.stat().st_size == 0):
            try:
                shown = path.relative_to(SITE)
            except ValueError:
                shown = path
            bad.append(f"{shown}  (named in {', '.join(sorted(where))})")
    return bad


def untracked():
    """Referenced files git does not know yet: fine on this machine, a broken picture on any checkout or deploy without them."""
    import subprocess
    try:
        out = subprocess.run(["git", "ls-files", "--others", "--exclude-standard", "--full-name", "-z", "--", str(SITE)],
                             capture_output=True, text=True, check=True, cwd=SITE).stdout
    except (OSError, subprocess.CalledProcessError):
        return []
    root = Path(subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, cwd=SITE).stdout.strip())
    loose = {(root / name).resolve() for name in out.split("\0") if name}
    return sorted(str(p.relative_to(SITE)) for p in collect() if p in loose and p.exists())


if __name__ == "__main__":
    bad = missing()
    if bad:
        sys.exit("Missing site assets:\n  " + "\n  ".join(bad))
    out = outside()
    if out:
        sys.exit("References that leave site/ (copy the file into site/assets/enedi and name it there; see sync_vendor.py):\n  " + "\n  ".join(out))
    try:
        import sync_vendor
        old = sync_vendor.stale()
    except Exception as err:  # Pillow or the repo's other folders may be absent; the check is advisory
        old = []
        print(f"note: could not compare vendored copies with their sources ({err})", file=sys.stderr)
    if old:
        print("warning: vendored copies are out of date; refresh with: python3 site/sync_vendor.py\n  " + "\n  ".join(old), file=sys.stderr)
    loose = untracked()
    if loose:
        print(f"note: {len(loose)} referenced files are not in git yet (add them before deploying), e.g. {loose[0]}", file=sys.stderr)
