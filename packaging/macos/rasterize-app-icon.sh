#!/usr/bin/env bash
# Rasterize the standing-stone app icon to a PNG that sips can resize.
#
#   packaging/macos/rasterize-app-icon.sh brand/enedi/app-icon.svg out.png [size]
#
# sips cannot read SVG. Prefer rsvg-convert (librsvg). On a Mac without it,
# Quick Look can thumbnail the SVG. The mark is ink with cut openings, so the
# raster sits on bone #F5E8D0; otherwise the openings stay transparent.
set -euo pipefail

SVG="${1:?svg path}"
PNG="${2:?png path}"
SIZE="${3:-1024}"

if [[ ! -f "$SVG" ]]; then
    echo "missing app icon source: $SVG" >&2
    exit 1
fi

mkdir -p "$(dirname "$PNG")"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/enedi-icon.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
wrapped="$tmp/app-icon-on-bone.svg"
python3 - "$SVG" "$wrapped" <<'PY'
import re
import sys
from pathlib import Path

src = Path(sys.argv[1]).read_text(encoding="utf-8")
wrapped, count = re.subn(
    r"(<svg\b[^>]*>)",
    r'\1<rect width="100%" height="100%" fill="#F5E8D0"/>',
    src,
    count=1,
)
if count != 1:
    raise SystemExit(f"could not place a bone ground behind {sys.argv[1]}")
Path(sys.argv[2]).write_text(wrapped, encoding="utf-8")
PY

if command -v rsvg-convert >/dev/null; then
    rsvg-convert -w "$SIZE" -h "$SIZE" "$wrapped" -o "$PNG"
elif command -v qlmanage >/dev/null; then
    qlmanage -t -s "$SIZE" -o "$tmp" "$wrapped" >/dev/null
    src="$(find "$tmp" -name '*.png' -print -quit)"
    if [[ -z "$src" || ! -s "$src" ]]; then
        echo "qlmanage did not rasterize $SVG" >&2
        exit 1
    fi
    mv "$src" "$PNG"
else
    echo "Install librsvg (rsvg-convert) to rasterize $SVG for the macOS icon." >&2
    exit 1
fi

if [[ ! -s "$PNG" ]]; then
    echo "rasterize produced an empty icon: $PNG" >&2
    exit 1
fi
