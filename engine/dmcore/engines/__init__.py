"""Runnable resolution engines for every ruleset family.

Each module is a pure dice/procedure library. The campaign engine rolls dice,
reads character numbers, and applies outcomes — these modules never touch state.

Profile ids in ``systems.PROFILES`` are the engines a scenario may name. Family
ids in ``book.FAMILIES`` match them (``coc7`` and ``ember-lite`` keep their
existing scenario ids and map to ``brp`` / ``ember``).
"""
from __future__ import annotations

from . import (
    amber,
    brp,
    d20sys,
    fate,
    fifth,
    fitd,
    fourth,
    gumshoe,
    gurps,
    icrpg,
    ore,
    osr,
    pool,
    quorum,
    storyteller,
    tiny,
)
from .common import Outcome

# family id → module
BY_FAMILY = {
    "brp": brp,
    "ore": ore,
    "fitd": fitd,
    "gumshoe": gumshoe,
    "osr": osr,
    "tiny": tiny,
    "icrpg": icrpg,
    "gurps": gurps,
    "d20": d20sys,
    "fourth": fourth,
    "fifth": fifth,
    "fate": fate,
    "storyteller": storyteller,
    "amber": amber,
    "quorum": quorum,
    "pool": pool,
}

# scenario / profile id → family id
PROFILE_FAMILY = {
    "dicebound": "dicebound",
    "coc7": "brp",
    "ember-lite": "ember",
    "brp": "brp",
    "ore": "ore",
    "fitd": "fitd",
    "gumshoe": "gumshoe",
    "osr": "osr",
    "tiny": "tiny",
    "icrpg": "icrpg",
    "gurps": "gurps",
    "d20": "d20",
    "fourth": "fourth",
    "fifth": "fifth",
    "fate": "fate",
    "contextbound": "fate",
    "storyteller": "storyteller",
    "amber": "amber",
    "quorum": "quorum",
    "pool": "pool",
}


def family_for(ruleset: str) -> str:
    """Map a scenario/profile id to a resolution family.

    Built-ins use ``PROFILE_FAMILY``. Custom overlays (authored pool books, etc.)
    store ``family`` on disk — read that when the id is unknown here.
    """
    key = str(ruleset or "").strip().lower()
    if key in PROFILE_FAMILY:
        return PROFILE_FAMILY[key]
    try:
        from ..systems import overlay_family
        fam = overlay_family(key)
    except Exception:
        fam = None
    if fam and (fam in BY_FAMILY or fam == "pool"):
        return fam
    return key


def module_for(ruleset: str):
    return BY_FAMILY.get(family_for(ruleset))


__all__ = [
    "BY_FAMILY", "PROFILE_FAMILY", "Outcome", "family_for", "module_for",
    "amber", "brp", "d20sys", "fate", "fifth", "fitd", "fourth",
    "gumshoe", "gurps", "icrpg", "ore", "osr", "pool", "quorum", "storyteller",
    "tiny",
]
