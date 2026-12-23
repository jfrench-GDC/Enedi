"""macOS packaging rasterizes the current standing-stone app icon.

The brand kit dropped `brand/enedi/icon.svg.png`. Packaging still named that
file, so `sips` skipped it and `iconutil` failed to write Enedi.icns.
"""
from __future__ import annotations

import shutil
import struct
import subprocess
import tempfile
import unittest
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BUILD = ROOT / "packaging" / "macos" / "build-app.sh"
RASTERIZE = ROOT / "packaging" / "macos" / "rasterize-app-icon.sh"
APP_ICON = ROOT / "brand" / "enedi" / "app-icon.svg"


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _png_pixels(path: Path) -> tuple[int, int, list[tuple[int, int, int]]]:
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise AssertionError(f"{path} is not a PNG")
    offset = 8
    width = height = bit_depth = color_type = None
    raw = bytearray()
    while offset < len(data):
        length = struct.unpack(">I", data[offset : offset + 4])[0]
        kind = data[offset + 4 : offset + 8]
        chunk = data[offset + 8 : offset + 8 + length]
        offset += 12 + length
        if kind == b"IHDR":
            width, height, bit_depth, color_type = struct.unpack(">IIBB", chunk[:10])
        elif kind == b"IDAT":
            raw.extend(chunk)
        elif kind == b"IEND":
            break
    if width is None or height is None or bit_depth != 8 or color_type not in (2, 6):
        raise AssertionError(f"{path} is not an 8-bit RGB or RGBA PNG")
    channels = 3 if color_type == 2 else 4
    decoded = zlib.decompress(bytes(raw))
    stride = width * channels
    rows: list[bytearray] = []
    cursor = 0
    previous = bytearray(stride)
    for _ in range(height):
        filter_type = decoded[cursor]
        scan = bytearray(decoded[cursor + 1 : cursor + 1 + stride])
        cursor += 1 + stride
        if filter_type == 1:
            for i in range(stride):
                left = scan[i - channels] if i >= channels else 0
                scan[i] = (scan[i] + left) & 255
        elif filter_type == 2:
            for i in range(stride):
                scan[i] = (scan[i] + previous[i]) & 255
        elif filter_type == 3:
            for i in range(stride):
                left = scan[i - channels] if i >= channels else 0
                scan[i] = (scan[i] + ((left + previous[i]) // 2)) & 255
        elif filter_type == 4:
            for i in range(stride):
                left = scan[i - channels] if i >= channels else 0
                up = previous[i]
                up_left = previous[i - channels] if i >= channels else 0
                scan[i] = (scan[i] + _paeth(left, up, up_left)) & 255
        elif filter_type != 0:
            raise AssertionError(f"{path} uses unsupported PNG filter {filter_type}")
        rows.append(scan)
        previous = scan
    pixels = []
    for y in range(height):
        row = rows[y]
        for x in range(width):
            i = x * channels
            pixels.append((row[i], row[i + 1], row[i + 2]))
    return width, height, pixels


def _pixel(path: Path, x: int, y: int) -> tuple[int, int, int]:
    width, height, pixels = _png_pixels(path)
    if not (0 <= x < width and 0 <= y < height):
        raise AssertionError(f"pixel {(x, y)} is outside {width}x{height}")
    return pixels[y * width + x]


class MacosAppIcon(unittest.TestCase):
    def test_packaging_names_the_current_app_icon(self):
        script = BUILD.read_text(encoding="utf-8")
        self.assertNotIn("icon.svg.png", script)
        self.assertIn("brand/enedi/app-icon.svg", script)
        self.assertTrue(APP_ICON.is_file(), APP_ICON)
        self.assertTrue(RASTERIZE.is_file(), RASTERIZE)

    def test_rasterize_writes_a_square_png_from_the_app_icon(self):
        if shutil.which("rsvg-convert") is None and shutil.which("qlmanage") is None:
            self.fail("rsvg-convert or qlmanage is required to rasterize the app icon")
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "app-icon.png"
            subprocess.run(
                [str(RASTERIZE), str(APP_ICON), str(out), "1024"],
                check=True,
            )
            width, height, _ = _png_pixels(out)
            self.assertEqual((width, height), (1024, 1024))
            self.assertGreater(out.stat().st_size, 100)
            bone = (0xF5, 0xE8, 0xD0)
            ink = (0x18, 0x15, 0x11)
            self.assertEqual(_pixel(out, 0, 0), bone)
            self.assertEqual(_pixel(out, 400, 400), bone)
            self.assertEqual(_pixel(out, 512, 512), ink)

    def test_rasterize_refuses_a_missing_source(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing = Path(tmp) / "missing.svg"
            out = Path(tmp) / "app-icon.png"
            result = subprocess.run(
                [str(RASTERIZE), str(missing), str(out), "64"],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("missing app icon source", result.stderr)
            self.assertFalse(out.exists())
