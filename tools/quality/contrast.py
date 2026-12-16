"""WCAG 2.2 contrast for the semantic pairs in design/tokens.yaml.

One brand hex is not assumed to be readable on both paper and ink. Each
pair names its surface. The checker fails below 4.5:1.
"""

from __future__ import annotations

import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
MINIMUM = 4.5


def _channel(value: float) -> float:
    value = value / 255
    if value <= 0.04045:
        return value / 12.92
    return ((value + 0.055) / 1.055) ** 2.4


def luminance(hex_colour: str) -> float:
    body = hex_colour.lstrip("#")
    red, green, blue = int(body[0:2], 16), int(body[2:4], 16), int(body[4:6], 16)
    return (
        0.2126 * _channel(red)
        + 0.7152 * _channel(green)
        + 0.0722 * _channel(blue)
    )


def contrast_ratio(foreground: str, background: str) -> float:
    lighter = max(luminance(foreground), luminance(background))
    darker = min(luminance(foreground), luminance(background))
    return (lighter + 0.05) / (darker + 0.05)


def validate(tokens: dict) -> list[str]:
    errors: list[str] = []
    surfaces = tokens.get("surfaces") or {}
    minimum = float(tokens.get("minimum") or MINIMUM)
    for pair in tokens.get("pairs") or []:
        name = pair.get("name") or "?"
        foreground = pair.get("fg")
        background = pair.get("bg")
        if background in surfaces:
            background = surfaces[background]
        if not foreground or not background:
            errors.append(f"{name}: missing colours")
            continue
        ratio = contrast_ratio(foreground, background)
        if ratio < minimum:
            errors.append(f"{name}: contrast {ratio:.2f} is below {minimum}")
    return errors


def load(root: Path = ROOT) -> dict:
    return yaml.safe_load((root / "design/tokens.yaml").read_text())


def check(root: Path = ROOT) -> list[str]:
    return validate(load(root))


def main() -> int:
    errors = check()
    if errors:
        print("\n".join(errors))
        return 1
    print("semantic contrast holds")
    return 0


if __name__ == "__main__":
    sys.exit(main())
