"""Checks that belong to the page that owns the field.

The book compiler and the ruleset compiler both use these. A prose cost, a
missing consumer, and a gap in a table are the same error on either path.
"""

from __future__ import annotations

PROSE_COST = "a prose cost is not an evaluator"
NEEDS_CONSUMER = "every band needs a consumer"


def coverage_messages(rows: list, low: int, high: int) -> list[tuple[str, str]]:
    """Range problems. The suffix is appended to the caller's path."""
    found: list[tuple[str, str]] = []
    intervals = []
    for row in rows:
        name = row.get("name") or row.get("result") or "row"
        start = row["min"]
        end = row["max"]
        if start > end:
            found.append((f".{name}", f"reversed coverage {start}–{end}"))
            continue
        if start < low or end > high:
            found.append((f".{name}", f"{name} is outside {low}–{high}"))
        intervals.append((start, end, name))
    intervals.sort()
    for (start, end, name), (nxt, _nxt_end, other) in zip(intervals, intervals[1:]):
        if nxt <= end:
            found.append(("", f"overlapping coverage {name} and {other}"))
    cursor = low
    for start, end, _name in intervals:
        if start > cursor:
            found.append(("", f"missing coverage {cursor}–{start - 1}"))
        cursor = max(cursor, end + 1)
    if cursor <= high:
        found.append(("", f"missing coverage {cursor}–{high}"))
    return found


def cost_message(cost) -> str | None:
    if isinstance(cost, str) and cost.strip():
        return PROSE_COST
    if isinstance(cost, dict):
        resource = str(cost.get("resource") or "").strip()
        amount = cost.get("amount")
        if isinstance(amount, bool) or not isinstance(amount, int) or amount < 1 or not resource:
            return "a cost is a resource and a positive amount"
        return None
    if cost not in (None, ""):
        return "a play names its cost"
    return None
