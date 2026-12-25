"""Thin compatibility caller for the authored wave 3 overlays.

The overlays live in ``core/wave3``. Rust loads them. Execution is the seated
procedure path. This module does not evaluate a check. A new catalog campaign
for these families pins the overlay beside its check program. A refused action
leaves state unchanged. Historical pins are not rewritten.
"""

from __future__ import annotations

import copy

from . import core_bridge

FAMILIES = ("d20", "fifth", "fourth", "osr", "tiny", "icrpg", "gurps", "ore")


def _overlay(family: str) -> dict:
    return copy.deepcopy(core_bridge.wave3_document(family))


def _set_initial(rows: list, key: str, value: int) -> None:
    for row in rows:
        if row.get("id") == key:
            row["initial"] = int(value)
            return
    raise KeyError(key)


def d20_wave3_document(*, target: int = 15, ac: int = 15) -> dict:
    doc = _overlay("d20")
    _set_initial(doc["values"], "target", target)
    _set_initial(doc["values"], "ac", ac)
    return doc


def fifth_wave3_document(*, ac: int = 15, taken: int = 12) -> dict:
    doc = _overlay("fifth")
    _set_initial(doc["values"], "ac", ac)
    _set_initial(doc["values"], "damage", taken)
    return doc


def fourth_wave3_document(*, defence: int = 15) -> dict:
    doc = _overlay("fourth")
    _set_initial(doc["values"], "defence", defence)
    return doc


def osr_wave3_document(*, attack_target: int = 15) -> dict:
    doc = _overlay("osr")
    _set_initial(doc["values"], "attack_target", attack_target)
    return doc


def tiny_wave3_document() -> dict:
    return _overlay("tiny")


def icrpg_wave3_document(*, target: int = 12, hp: int = 10) -> dict:
    doc = _overlay("icrpg")
    _set_initial(doc["values"], "target", target)
    _set_initial(doc["resources"], "hp", hp)
    return doc


def gurps_wave3_document() -> dict:
    return _overlay("gurps")


def ore_wave3_document(*, difficulty: int = 5) -> dict:
    doc = _overlay("ore")
    _set_initial(doc["values"], "difficulty", difficulty)
    return doc


DOCUMENTS = {
    "d20": d20_wave3_document,
    "fifth": fifth_wave3_document,
    "fourth": fourth_wave3_document,
    "osr": osr_wave3_document,
    "tiny": tiny_wave3_document,
    "icrpg": icrpg_wave3_document,
    "gurps": gurps_wave3_document,
    "ore": ore_wave3_document,
}


def catalog_procedure_pin(ruleset: str) -> dict | None:
    """Pin the authored overlay for a catalog ruleset. Other ids stay unpinned."""
    if ruleset not in FAMILIES:
        return None
    from .procedure_play import pin

    doc = _overlay(ruleset)
    return pin(doc, doc["revision"])


def procedure_document(runtime) -> dict | None:
    """The seated procedure document on a campaign pin, if one is stored."""
    if not isinstance(runtime, dict):
        return None
    if runtime.get("kind") == "procedures" and isinstance(runtime.get("document"), dict):
        return runtime["document"]
    nested = runtime.get("procedures")
    if isinstance(nested, dict) and nested.get("kind") == "procedures":
        document = nested.get("document")
        if isinstance(document, dict):
            return document
    return None
