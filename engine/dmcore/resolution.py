"""Check, cost, and modifier arithmetic shared with the Rust core.

Rehearsal and the campaign executor both call ``enedi_core``. A Python pin uses
the same formulas when the wheel is not installed.
"""

from __future__ import annotations


def _core():
    try:
        import enedi_core
    except ImportError:
        return None
    return enedi_core


def margin(total: int, against: int) -> int:
    """``total - against``. The check succeeds when this is zero or more."""
    rust = _core()
    if rust is not None and hasattr(rust, "margin"):
        return int(rust.margin(int(total), int(against)))
    return int(total) - int(against)


def succeeds(margin_value: int) -> bool:
    rust = _core()
    if rust is not None and hasattr(rust, "succeeds"):
        return bool(rust.succeeds(int(margin_value)))
    return int(margin_value) >= 0


def checked_add(left: int, right: int) -> int:
    rust = _core()
    if rust is not None and hasattr(rust, "checked_add"):
        value = rust.checked_add(int(left), int(right))
        if value is None:
            raise OverflowError("overflow")
        return int(value)
    return int(left) + int(right)


def can_afford(have: int, need: int, low: int) -> bool:
    """A payment fits when ``have - need`` does not pass below ``low``."""
    rust = _core()
    if rust is not None and hasattr(rust, "can_afford"):
        return bool(rust.can_afford(int(have), int(need), int(low)))
    return int(have) - int(need) >= int(low)
