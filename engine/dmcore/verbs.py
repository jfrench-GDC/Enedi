"""Published overlay verbs. Unknown kinds never save or run.

Clock ``do`` verbs match scenario linger clocks. Card ``effect.kind`` and icon
ids are the conservative set the kernel host already publishes. O-023: fuller
LCG card effect.kind vocabulary stays provisional until design freezes it.
"""
from __future__ import annotations

from .kernels import EFFECTS, ICONS

# Scenario place-clock beats the engine can run (see Scenario._validate_clocks).
CLOCK_VERBS = frozenset({
    "cast_off", "close_in", "draw", "wake", "note",
    "climate", "status", "emit_event", "unlock_ability", "break_item", "effect",
})

# Overlay card plays may declare these effect.kind values (kernel host set).
CARD_EFFECT_KINDS = frozenset(EFFECTS)

# Overlay cards / plays may declare these icon ids (kernel struggle set).
CARD_ICONS = frozenset(ICONS)


def published() -> dict:
    """Frozen lists for editors and tests."""
    return {
        "clock_verbs": sorted(CLOCK_VERBS),
        "effect_kinds": sorted(CARD_EFFECT_KINDS),
        "icons": sorted(CARD_ICONS),
    }


def check_book(book: dict) -> None:
    """Hard-refuse unknown effect kinds, icons, or clock verbs in a stored book."""
    if not isinstance(book, dict):
        return
    for chapter, rows in book.items():
        if not isinstance(rows, list):
            continue
        for index, entry in enumerate(rows):
            if not isinstance(entry, dict):
                continue
            where = f"book.{chapter}[{index}]"
            kind = entry.get("kind")
            if kind == "card":
                _check_card(entry, where)
            elif kind == "clock":
                _check_clock(entry, where)


def _check_clock(entry: dict, where: str) -> None:
    verb = entry.get("do")
    if verb is None or verb == "":
        return
    if not isinstance(verb, str) or verb not in CLOCK_VERBS:
        known = ", ".join(sorted(CLOCK_VERBS))
        raise ValueError(
            f"{where}.do: clock verb {verb!r} is not supported (known: {known})"
        )


def _check_card(entry: dict, where: str) -> None:
    icons = entry.get("icons")
    if isinstance(icons, list):
        for i, icon in enumerate(icons):
            _check_icon(icon, f"{where}.icons[{i}]")
    elif isinstance(icons, dict):
        for icon in icons:
            _check_icon(icon, f"{where}.icons.{icon}")
    plays = entry.get("plays") if isinstance(entry.get("plays"), list) else []
    for i, play in enumerate(plays):
        if not isinstance(play, dict):
            continue
        at = f"{where}.plays[{i}]"
        if "icon" in play:
            _check_icon(play.get("icon"), f"{at}.icon")
        effect = play.get("effect")
        if isinstance(effect, dict):
            _check_effect(effect, f"{at}.effect")


def _check_icon(icon, path: str) -> None:
    if icon not in CARD_ICONS:
        known = ", ".join(sorted(CARD_ICONS))
        raise ValueError(f"{path}: unknown icon {icon!r} (known: {known})")


def _check_effect(effect: dict, path: str) -> None:
    if "operation" in effect:
        _check_operation(effect, path)
        if effect.get("kind") is None:
            return
    kind = effect.get("kind")
    if kind not in CARD_EFFECT_KINDS:
        known = ", ".join(sorted(CARD_EFFECT_KINDS))
        raise ValueError(
            f"{path}.kind: unknown effect kind {kind!r} (known: {known})"
        )


def _check_operation(effect: dict, path: str) -> None:
    """A versioned effect names an operation the procedure runner already evaluates."""
    from .procedures import OPS

    operation = effect.get("operation")
    if operation not in OPS:
        raise ValueError(f"{path}.operation: no evaluator for {operation!r}")
    if "target" in effect and not isinstance(effect.get("target"), str):
        raise ValueError(f"{path}.target: an effect target is a name")
    amount = effect.get("amount")
    if "amount" in effect and (isinstance(amount, bool) or not isinstance(amount, int)):
        raise ValueError(f"{path}.amount: an effect amount is a whole number")
    if "parameters" in effect and not isinstance(effect.get("parameters"), dict):
        raise ValueError(f"{path}.parameters: effect parameters are a map")
