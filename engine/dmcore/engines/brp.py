"""Basic Roleplaying / Call of Cthulhu percentile procedure.

Re-exports ``dmcore.coc`` so the engines registry has one entry point per family.
Profiles ``brp`` and ``coc7`` both dispatch here via ``Engine.system_check`` /
``Engine.coc_check``.

Party YAML keys: ``characteristics``, ``skills``, ``hp`` / ``max_hp``,
``sanity`` / ``max_sanity``, ``luck``.

Book → functions:
  percentile / levels → grade, threshold, meets, percentile, choose_tens
  opposed → opposed
  damage bonus (STR+SIZ bands) → damage_bonus
  dodge / fight back → defence, act_order
  madness (5+ / fifth) → temporary_insanity, indefinite_insanity
  skill tick → skill_tick_check, skill_tick_gain

Deferred (runs=False): chase — MOV line-of-locations scene runner not wired.
"""
from __future__ import annotations

from ..coc import (  # noqa: F401
    DEFENCE_MODES,
    DIFFICULTIES,
    LEVELS,
    PercentileOutcome,
    act_order,
    choose_tens,
    damage_bonus,
    defence,
    grade,
    indefinite_insanity,
    meets,
    opposed,
    percentile,
    skill_tick_check,
    skill_tick_gain,
    temporary_insanity,
    threshold,
    threshold_level,
)


def resolve(roll: int, value: int, difficulty: str = "regular", **kwargs) -> PercentileOutcome:
    level = grade(roll, value, **{k: kwargs[k] for k in (
        "critical", "fumble", "fumble_from", "fumble_below", "hard", "extreme"
    ) if k in kwargs})
    return PercentileOutcome(
        roll=int(roll), value=int(value), difficulty=difficulty or "regular",
        level=level, tens=tuple(kwargs.get("tens") or ()),
        units=int(kwargs.get("units") or 0),
        hard_div=int(kwargs.get("hard", 2)),
        extreme_div=int(kwargs.get("extreme", 5)),
    )
