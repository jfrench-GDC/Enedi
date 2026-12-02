"""Forged in the Dark: keep the highest d6; position and effect frame the result.

0 dice → roll 2 keep lowest. Critical is two or more 6s on a normal pool.
Resistance: stress taken is 6 − highest; a critical clears 1 stress.

Party YAML keys: ``actions`` (action → 0–4 dots), optional ``stress`` /
``max_stress`` / ``trauma`` / ``harm`` (list of levelled lines). Attributes
(Insight / Prowess / Resolve) are derived from actions via
:func:`attribute_from_actions`.

Deferred (``runs=False``): turn/no-order scene passing; downtime entanglement
and activity picks; enemy tier/scale fiction — all GM table procedures, not dice.
"""
from __future__ import annotations

from .common import Outcome

POSITIONS = ("controlled", "risky", "desperate")
EFFECTS = ("limited", "standard", "great")
EFFECT_TICKS = {"limited": 1, "standard": 2, "great": 3}
STRESS_MAX = 9
TRAUMA_MAX = 4
STRESS_COSTS = {"push": 2, "assist": 1}

# Action rows that form each resistance attribute (dots ≥ 1 count as one).
ATTRIBUTE_ACTIONS = {
    "Insight": ("Hunt", "Study", "Survey", "Tinker"),
    "Prowess": ("Finesse", "Prowl", "Skirmish", "Wreck"),
    "Resolve": ("Attune", "Command", "Consort", "Sway"),
}

HARM_LEVELS = {
    1: {"level": 1, "penalty": "lessen_effect", "fatal": False,
        "text": "Lessens effect."},
    2: {"level": 2, "penalty": "minus_die", "fatal": False,
        "text": "Takes a die."},
    3: {"level": 3, "penalty": "need_help", "fatal": False,
        "text": "Needs help to act."},
    4: {"level": 4, "penalty": "fatal", "fatal": True,
        "text": "Fatal."},
}


def _pool(dice: list[int], *, zero_dice: bool) -> tuple[int, list[int]]:
    faces = [max(1, min(6, int(d))) for d in dice]
    if zero_dice:
        return (min(faces) if faces else 1), faces
    return (max(faces) if faces else 1), faces


def _norm_effect(effect: str) -> str:
    effect = str(effect or "standard").lower()
    return effect if effect in EFFECTS else "standard"


def _norm_position(position: str) -> str:
    position = str(position or "risky").lower()
    return position if position in POSITIONS else "risky"


def attribute_from_actions(actions: dict | None, attribute: str) -> int:
    """Attribute rating = number of actions in its row with at least one dot."""
    key = str(attribute or "").strip()
    row = ATTRIBUTE_ACTIONS.get(key)
    if row is None:
        lowered = {name.lower(): name for name in ATTRIBUTE_ACTIONS}
        canon = lowered.get(key.lower())
        row = ATTRIBUTE_ACTIONS.get(canon or "", ())
    actions = actions or {}
    count = 0
    for name in row:
        raw = actions.get(name)
        if raw is None:
            for label, value in actions.items():
                if str(label).strip().lower() == name.lower():
                    raw = value
                    break
        try:
            if int(raw or 0) >= 1:
                count += 1
        except (TypeError, ValueError):
            continue
    return count


def stress_cost(kind: str) -> int:
    """Fixed stress spends. Push costs 2; assist costs 1. Resist uses the roll."""
    key = str(kind or "").strip().lower()
    if key in ("resist", "resistance"):
        return -1  # caller must use resistance_roll; not a fixed cost
    return int(STRESS_COSTS.get(key, 0))


def apply_stress(current: int, amount: int, *,
                 max_stress: int = STRESS_MAX,
                 trauma: int = 0,
                 max_trauma: int = TRAUMA_MAX) -> dict:
    """Apply stress. A full track marks trauma and takes the character out."""
    current = max(0, int(current))
    amount = int(amount)
    max_stress = max(1, int(max_stress))
    trauma = max(0, int(trauma))
    max_trauma = max(1, int(max_trauma))
    cleared = 0
    taken_out = False
    retired = False
    if amount < 0:
        # Critical resistance clears stress (amount is negative clear).
        cleared = min(current, -amount)
        current = max(0, current + amount)
    else:
        current += amount
        while current >= max_stress:
            current = 0
            trauma += 1
            taken_out = True
            if trauma >= max_trauma:
                retired = True
                break
    return {
        "stress": current,
        "trauma": trauma,
        "cleared": cleared,
        "taken_out": taken_out,
        "retired": retired,
        "max_stress": max_stress,
        "max_trauma": max_trauma,
    }


def harm_level(level: int) -> dict:
    """Harm line at level 1–3 (or 4 fatal)."""
    level = int(level)
    if level in HARM_LEVELS:
        return dict(HARM_LEVELS[level])
    if level <= 0:
        return {"level": 0, "penalty": "none", "fatal": False, "text": "No harm."}
    return dict(HARM_LEVELS[4])


def clock_ticks(effect: str = "standard", *, critical: bool = False) -> int:
    """Segments a progress clock advances: limited 1, standard 2, great 3.

    A critical bumps effect one step (great critical fills 4).
    """
    effect = _norm_effect(effect)
    order = list(EFFECTS)
    idx = order.index(effect)
    if critical:
        idx += 1
    if idx >= len(order):
        return EFFECT_TICKS["great"] + 1
    return EFFECT_TICKS[order[idx]]


def tick_clock(filled: int, size: int, effect: str = "standard", *,
               critical: bool = False) -> dict:
    """Advance a progress clock; ``full`` when segments are filled."""
    size = max(1, int(size))
    filled = max(0, int(filled))
    ticks = clock_ticks(effect, critical=critical)
    new_filled = min(size, filled + ticks)
    return {
        "filled": new_filled,
        "size": size,
        "ticks": ticks,
        "full": new_filled >= size,
        "effect": _norm_effect(effect),
        "critical": bool(critical),
    }


def heat_track(current: int, amount: int = 1, *, max_heat: int = 9) -> dict:
    """Heat from a score. A full track raises wanted and empties."""
    current = max(0, int(current))
    amount = int(amount)
    max_heat = max(1, int(max_heat))
    current += amount
    wanted = 0
    while current >= max_heat:
        current -= max_heat
        wanted += 1
    return {"heat": current, "wanted": wanted, "max_heat": max_heat}


def devils_bargain() -> dict:
    """Take a complication now for one more die on the roll."""
    return {"extra_dice": 1, "complication": True}


def xp_mark(*, position: str = "risky", session_trigger: bool = False) -> int:
    """Marks earned: 1 for a desperate action roll, plus session triggers."""
    marks = 0
    if _norm_position(position) == "desperate":
        marks += 1
    if session_trigger:
        marks += 1
    return marks


def action_roll(dice: list[int], *, rating: int = 0, extra_dice: int = 0,
                position: str = "risky", effect: str = "standard") -> Outcome:
    rating = max(0, int(rating))
    extra = max(0, int(extra_dice))
    pool_size = rating + extra
    zero = pool_size <= 0
    if not dice:
        dice = [1, 1] if zero else [1]
    highest, faces = _pool(dice, zero_dice=zero)
    sixes = sum(1 for d in faces if d == 6)
    if not zero and sixes >= 2:
        level = "critical"
        success = True
    elif highest == 6:
        level = "success"
        success = True
    elif highest >= 4:
        level = "partial"
        success = True
    else:
        level = "failure"
        success = False
    position = _norm_position(position)
    effect = _norm_effect(effect)
    critical = level == "critical"
    return Outcome(
        success=success, natural=highest, total=highest, modifier=rating,
        difficulty=position, level=level, margin=highest - 3,
        detail={
            "dice": faces, "rating": rating, "extra_dice": extra,
            "position": position, "effect": effect, "zero_dice": zero,
            "clock_ticks": clock_ticks(effect, critical=critical),
            "xp": xp_mark(position=position),
        },
    )


def resistance_roll(dice: list[int], *, rating: int = 0) -> Outcome:
    rating = max(0, int(rating))
    zero = rating <= 0
    if not dice:
        dice = [1, 1] if zero else [1]
    highest, faces = _pool(dice, zero_dice=zero)
    sixes = sum(1 for d in faces if d == 6)
    critical = (not zero) and sixes >= 2
    stress = 0 if critical else max(0, 6 - highest)
    clear = 1 if critical else 0
    return Outcome(
        success=True, natural=highest, total=highest, modifier=rating,
        difficulty="resist", level="critical" if critical else "resist",
        margin=-stress if not critical else clear,
        detail={
            "dice": faces, "rating": rating, "stress": stress,
            "clear": clear, "critical": critical,
        },
    )


def fortune_roll(dice: list[int], *, zero_dice: bool | None = None) -> Outcome:
    """Fortune reads like an action roll; the GM supplies the pool size."""
    if zero_dice is None:
        zero_dice = not dice
    if not dice:
        dice = [1, 1]
        zero_dice = True
    rating = 0 if zero_dice else max(1, len(dice))
    out = action_roll(dice, rating=rating, position="risky", effect="standard")
    detail = dict(out.detail)
    detail["fortune"] = True
    return Outcome(
        success=out.success, natural=out.natural, total=out.total,
        modifier=out.modifier, difficulty="fortune", level=out.level,
        margin=out.margin, detail=detail,
    )
