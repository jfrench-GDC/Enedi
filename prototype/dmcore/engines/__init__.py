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
}


def family_for(ruleset: str) -> str:
    key = str(ruleset or "").strip().lower()
    return PROFILE_FAMILY.get(key, key)


def module_for(ruleset: str):
    return BY_FAMILY.get(family_for(ruleset))


__all__ = [
    "BY_FAMILY", "PROFILE_FAMILY", "Outcome", "family_for", "module_for",
    "amber", "brp", "d20sys", "fate", "fifth", "fitd", "fourth",
    "gumshoe", "gurps", "icrpg", "ore", "osr", "quorum", "storyteller", "tiny",
]
