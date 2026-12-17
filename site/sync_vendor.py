"""Copy what the page needs from outside site/ into site/assets/enedi so the folder deploys on its own.

    python3 site/sync_vendor.py            # refresh every vendored file
    python3 site/sync_vendor.py --check    # report what is stale, change nothing (check_assets.py runs this too)

The same --check report, without writing, is:
    cargo run --locked --manifest-path site/vendor-check/Cargo.toml -- --site site
site/build_minster.py runs that command before it writes. It does not copy files.

dice.js, icon.svg, and audio are copied byte for byte by:
    cargo run --locked --bin copy-vendor-bytes --manifest-path site/vendor-check/Cargo.toml -- --site site
This script still encodes covers with Pillow and still writes vendor-manifest.json.

Sources (read, never edited)                                      ->  vendored copy
  engine/dmcore/web/dice.js                                    ->  assets/enedi/vendor/dice.js       (byte for byte)
  engine/scenarios/library.art/rulesets/<slug>.png             ->  assets/enedi/library/<slug>.webp  (resized, WebP)
  engine/scenarios/nightmare_dicebound.audio/<track>.mp3       ->  assets/enedi/audio/<track>.mp3    (byte for byte)
  brand/enedi/icon.svg                                            ->  assets/enedi/brand/icon.svg       (byte for byte)

Which covers and tracks are copied is read from the page itself: every assets/enedi/library/<slug>.webp that index.html
names, and every track in minster-data.js. Add a cover to the page, run this, and it appears. The WebP output is
deterministic (same Pillow, same settings, same bytes), so running it twice changes nothing.
"""
from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

SITE = Path(__file__).resolve().parent
ROOT = SITE.parent
OUT = SITE / "assets" / "enedi"

DICE = (ROOT / "engine" / "dmcore" / "web" / "dice.js", OUT / "vendor" / "dice.js")
ICON = (ROOT / "brand" / "enedi" / "icon.svg", OUT / "brand" / "icon.svg")
COVERS_SRC = ROOT / "engine" / "scenarios" / "library.art" / "rulesets"
COVERS_OUT = OUT / "library"
AUDIO_SRC = ROOT / "engine" / "scenarios" / "nightmare_dicebound.audio"
AUDIO_OUT = OUT / "audio"

MANIFEST = OUT / "vendor-manifest.json"  # sha256 of each source when it was last copied: how --check spots a stale copy

# Covers are shown at most 19rem (304px) wide, so 2x is ~608px. Nothing is enlarged; the 819px original is reduced.
COVER_MAX_WIDTH = 640
COVER_QUALITY = 82


def cover_names() -> list[str]:
    text = (SITE / "index.html").read_text(encoding="utf-8")
    return sorted(set(re.findall(r"assets/enedi/library/([a-z0-9-]+)\.webp", text)))


def audio_names() -> list[str]:
    text = (SITE / "minster-data.js").read_text(encoding="utf-8")
    block = re.search(r'"tracks"\s*:\s*\{(.*?)\}', text, re.S)
    return sorted(set(re.findall(r'"([\w.-]+\.mp3)"', block.group(1)))) if block else []


def cover_bytes(slug: str) -> bytes:
    import io

    from PIL import Image

    with Image.open(COVERS_SRC / f"{slug}.png") as img:
        img = img.convert("RGB")
        if img.width > COVER_MAX_WIDTH:
            height = round(img.height * COVER_MAX_WIDTH / img.width)
            img = img.resize((COVER_MAX_WIDTH, height), Image.LANCZOS)
        buf = io.BytesIO()
        img.save(buf, "WEBP", quality=COVER_QUALITY, method=6)
        return buf.getvalue()


def plan() -> list[tuple[Path, Path, object]]:
    """(source, destination, how to make the bytes) for every vendored file."""
    items = [(DICE[0], DICE[1], lambda s=DICE[0]: s.read_bytes()), (ICON[0], ICON[1], lambda s=ICON[0]: s.read_bytes())]
    for slug in cover_names():
        items.append((COVERS_SRC / f"{slug}.png", COVERS_OUT / f"{slug}.webp", lambda s=slug: cover_bytes(s)))
    for name in audio_names():
        items.append((AUDIO_SRC / name, AUDIO_OUT / name, lambda s=AUDIO_SRC / name: s.read_bytes()))
    return items


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def stale() -> list[str]:
    """Vendored files that are missing, or whose source has changed since they were copied.

    Compares the source's hash with the one recorded at the last sync (so a different Pillow cannot raise a false alarm),
    and for the byte-for-byte copies also compares the copy itself. A source that is absent (the site/ folder on its own)
    is skipped: there is nothing to compare against.
    """
    try:
        known = json.loads(MANIFEST.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        known = {}
    out = []
    for src, dst, make in plan():
        name = str(dst.relative_to(SITE))
        if not dst.exists():
            out.append(f"{name}: missing")
        elif not src.exists():
            continue
        elif known.get(name) != digest(src):
            out.append(f"{name}: source {src.relative_to(ROOT)} changed")
        elif src.suffix != ".png" and dst.read_bytes() != src.read_bytes():
            out.append(f"{name}: differs from {src.relative_to(ROOT)}")
    return out


def copy_byte_files() -> int:
    """Ask Rust to copy dice.js, icon.svg, and audio. Covers are not touched."""
    command = [
        "cargo",
        "run",
        "--quiet",
        "--locked",
        "--offline",
        "--manifest-path",
        str(ROOT / "site" / "vendor-check" / "Cargo.toml"),
        "--bin",
        "copy-vendor-bytes",
        "--",
        "--site",
        str(SITE),
    ]
    try:
        completed = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    except OSError as err:
        sys.exit(f"vendor byte copy needs cargo: {err}")
    if completed.returncode:
        if completed.stderr:
            sys.stderr.write(completed.stderr)
        if completed.stdout:
            sys.stderr.write(completed.stdout)
        sys.exit(completed.returncode)
    try:
        return int(completed.stdout.strip())
    except ValueError:
        sys.exit(f"vendor byte copy returned {completed.stdout!r}")


def sync() -> int:
    wrote, known = copy_byte_files(), {}
    for src, dst, make in plan():
        name = str(dst.relative_to(SITE))
        if src.suffix == ".png":
            if not src.exists():
                sys.exit(f"Source missing: {src.relative_to(ROOT)}")
            data = make()
            if not dst.exists() or dst.read_bytes() != data:
                dst.parent.mkdir(parents=True, exist_ok=True)
                dst.write_bytes(data)
                wrote += 1
        elif not src.exists():
            sys.exit(f"Source missing: {src.relative_to(ROOT)}")
        known[name] = digest(src)
    text = json.dumps(known, indent=2, sort_keys=True) + "\n"
    if not MANIFEST.exists() or MANIFEST.read_text(encoding="utf-8") != text:
        MANIFEST.write_text(text, encoding="utf-8")
    return wrote


if __name__ == "__main__":
    if "--check" in sys.argv[1:]:
        old = stale()
        if old:
            print("Vendored files out of date (run python3 site/sync_vendor.py):\n  " + "\n  ".join(old))
            sys.exit(1)
        print("vendored files are current")
    else:
        count = sync()
        print(f"{count} vendored file(s) written, {len(plan()) - count} already current")
