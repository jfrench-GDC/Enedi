"""Compare two PNG screenshots. A changed pixel is a difference.

Native Studio still writes PNGs from the ignored shoot_* tests. This tool is
what a later baseline check calls. It does not need Pillow.
"""

from __future__ import annotations

import json
import struct
import sys
import zlib
from pathlib import Path


def _chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def encode_png(width: int, height: int, rgb: bytes) -> bytes:
    if len(rgb) != width * height * 3:
        raise ValueError("rgb length does not match the image size")
    raw = b"".join(
        b"\x00" + rgb[y * width * 3 : (y + 1) * width * 3] for y in range(height)
    )
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + _chunk(b"IHDR", ihdr)
        + _chunk(b"IDAT", zlib.compress(raw))
        + _chunk(b"IEND", b"")
    )


def _paeth(left: int, up: int, up_left: int) -> int:
    estimate = left + up - up_left
    scores = (abs(estimate - left), abs(estimate - up), abs(estimate - up_left))
    return (left, up, up_left)[scores.index(min(scores))]


def _unfilter(raw: bytes, width: int, channels: int) -> bytes:
    stride = width * channels
    rows = []
    previous = bytearray(stride)
    index = 0
    while index < len(raw):
        kind = raw[index]
        index += 1
        scan = bytearray(raw[index : index + stride])
        index += stride
        for x, value in enumerate(scan):
            left = scan[x - channels] if x >= channels else 0
            up = previous[x]
            up_left = previous[x - channels] if x >= channels else 0
            if kind == 1:
                value = (value + left) & 255
            elif kind == 2:
                value = (value + up) & 255
            elif kind == 3:
                value = (value + ((left + up) // 2)) & 255
            elif kind == 4:
                value = (value + _paeth(left, up, up_left)) & 255
            elif kind != 0:
                raise ValueError(f"unsupported png filter {kind}")
            scan[x] = value
        previous = scan
        rows.append(bytes(scan))
    return b"".join(rows)


def decode_png(data: bytes) -> tuple[int, int, bytes]:
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError("not a png")
    pos = 8
    width = height = 0
    colour = 0
    compressed = b""
    while pos < len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        tag = data[pos + 4 : pos + 8]
        chunk = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if tag == b"IHDR":
            width, height, depth, colour, _compression, _filter, interlace = struct.unpack(
                ">IIBBBBB", chunk
            )
            if depth != 8 or colour not in (2, 6) or interlace:
                raise ValueError("only 8-bit rgb or rgba pngs")
        elif tag == b"IDAT":
            compressed += chunk
        elif tag == b"IEND":
            break
    channels = 4 if colour == 6 else 3
    raw = _unfilter(zlib.decompress(compressed), width, channels)
    if channels == 3:
        return width, height, raw
    rgb = bytearray()
    for pixel in range(width * height):
        start = pixel * 4
        rgb.extend(raw[start : start + 3])
    return width, height, bytes(rgb)


def different_pixels(left: bytes, right: bytes) -> int:
    width_a, height_a, pixels_a = decode_png(left)
    width_b, height_b, pixels_b = decode_png(right)
    if (width_a, height_a) != (width_b, height_b):
        return width_a * height_a + width_b * height_b
    return sum(
        1
        for index in range(0, len(pixels_a), 3)
        if pixels_a[index : index + 3] != pixels_b[index : index + 3]
    )


def difference_report(path_a: Path, path_b: Path) -> dict:
    count = different_pixels(path_a.read_bytes(), path_b.read_bytes())
    return {"before": str(path_a), "after": str(path_b), "pixels_differ": count}


def compare(path_a: Path, path_b: Path, max_diff: int = 0) -> int:
    count = difference_report(path_a, path_b)["pixels_differ"]
    if count > max_diff:
        raise SystemExit(f"{count} pixels differ, limit is {max_diff}")
    return count


def main(argv: list[str]) -> int:
    args = argv[1:]
    report_path = None
    if "--report" in args:
        index = args.index("--report")
        if index + 1 >= len(args):
            print(
                "usage: visual_diff.py before.png after.png [max-diff] [--report file.json]",
                file=sys.stderr,
            )
            return 2
        report_path = Path(args[index + 1])
        del args[index : index + 2]
    if len(args) < 2:
        print(
            "usage: visual_diff.py before.png after.png [max-diff] [--report file.json]",
            file=sys.stderr,
        )
        return 2
    limit = int(args[2]) if len(args) > 2 else 0
    report = difference_report(Path(args[0]), Path(args[1]))
    report["limit"] = limit
    if report_path is not None:
        report_path.parent.mkdir(parents=True, exist_ok=True)
        report_path.write_text(json.dumps(report, indent=2) + "\n")
    count = report["pixels_differ"]
    print(f"{count} pixels differ")
    if count > limit:
        print(f"{count} pixels differ, limit is {limit}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
