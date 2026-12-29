"""Rust checks a character being made the way Python does.

Each ruleset's ready-made characters are pulled about at random: numbers moved,
picks swapped for another class's, parts taken out or filled with nonsense. Both
have to come to the same sheet, the same budgets and the same complaints.
Requirement 24.
"""

from __future__ import annotations

import json
import random
from copy import deepcopy
from functools import cache
from pathlib import Path

import enedi_core
import pytest

from dmcore import creation
from dmcore.systems import list_profiles, profile_for
from dmcore.serve import build_app

from .test_catalogue_play_parity import CHECKED, SCENARIOS, _asked, _differences, _fight_scene

RULESETS = [row["id"] for row in list_profiles()]
TABLES = json.loads((Path(__file__).resolve().parents[2] / "core/data/character_tables.json")
                    .read_text(encoding="utf-8"))
NONSENSE = ["", None, "Nobody", " 7 ", "x", -3, 0, 1, 5, 12, 99, 4.0, True, [], {}, ["Nobody"], {"Nobody": 2}]
TURNS = 150
ROLLS = {"percentile": ["characteristics", "luck"], "osr": ["rolled", "hp"]}
# Books an author has tuned.
TUNED = {
    "written": {"character": {
        "fields": [{"id": "grit", "min": 1, "max": 6, "initial": 2}, {"id": "luck", "max": 3}, {"id": " "}, 4],
        "tracks": [{"id": "wounds", "max": 4}, {"id": "heat", "min": 1, "max": 2}],
        "budget": 5, "loadout": 1}},
    "pool": {"creation": {"attribute_points": 12, "archetypes": {
        "Diver": {"attribute": "Wits", "skills": ["Scout", "Move"], "talents": ["Deep Breath"]}}}},
    "percentile": {"creation": {"edition": "brp", "occupations": {
        "Pilgrim": {"points": "EDU*2 + POW|INT*2", "skills": ["Science", "Language", "any", "Climb|Swim"]},
        "Reeve": {"credit": [5, 8], "skills": ["interpersonal"]}}}},
    "fate": {"creation": {"names": "lattice", "pyramid": {"3": 1, "1": 2}, "free_stunts": 1, "refresh": 2}},
    "storyteller": {"creation": {"splat": "vampire", "attributes": [6, 5], "freebies": 10}},
    "quorum": {"creation": {"attention": 5}, "rules": {"abilities": ["STR", "WIT"]}},
    "d20": {"creation": {"point_buy": "32"}},
}


@cache
def _words(kind: str) -> list[str]:
    """Every word this kind of sheet knows."""
    found: list[str] = []

    def walk(value) -> None:
        if isinstance(value, str):
            found.append(value)
        elif isinstance(value, dict):
            found.extend(value)
            walk(list(value.values()))
        elif isinstance(value, list):
            for row in value:
                walk(row)

    walk(TABLES.get(kind, {}))
    return sorted(set(found)) or ["brave"]


def _changed(draft: dict, others: list[dict], kind: str, pick: random.Random) -> dict:
    """The draft with a few things done to it, any of which a player's browser could send."""
    draft, words = deepcopy(draft), _words(kind)
    for _ in range(pick.randrange(5)):
        other = pick.choice(others)
        key = pick.choice(sorted({*draft, *other}))
        value = draft.get(key)
        change = pick.randrange(8)
        if change == 0:
            draft.pop(key, None)
        elif change == 1:
            # Python writes a list out as code where it wants a word. Rust reads no word.
            words_only = isinstance(other.get(key, value), (str, int, type(None)))
            draft[key] = pick.choice([row for row in NONSENSE
                                      if not (words_only and isinstance(row, (list, dict)))])
        elif change == 2 and key in other:
            draft[key] = deepcopy(other[key])
        elif isinstance(value, dict):
            name = pick.choice([*value, *words]) if change < 7 else pick.choice([" ", "Science (Maths)", "Climb (x)"])
            old = value.get(name)
            value[name] = old + pick.choice((-1, 1, 2, 5)) if isinstance(old, int) and change < 6 \
                else pick.choice([0, 1, 2, 3, 6, 60, "4", "four", None])
        elif isinstance(value, list):
            if value and change < 5:
                value.pop(pick.randrange(len(value)))
            else:
                word = pick.choice(words)
                value.insert(pick.randrange(len(value) + 1), pick.choice(
                    [word, word, f"{word} (3)", f"{word} [-10]", f"{word} [ +5 ]", {"name": word}, {"text": word}, "", 4]))
        elif isinstance(value, int):
            draft[key] = value + pick.choice((-9, -1, 1, 3))
        else:
            draft[key] = pick.choice([*words, f" {pick.choice(words)}"][-30:] if change == 7 else words)
    return draft


def _same(kind: str, profile: dict, sheet: dict, roll: str, seed: int, monkeypatch) -> bool:
    monkeypatch.setattr(creation.secrets, "randbelow", lambda _most: seed - 1)
    ours = json.loads(enedi_core.play_catalogue(json.dumps({"profile": profile, "draft": {
        "template": kind, "sheet": sheet, "roll": roll, "seed": seed}})))
    try:
        draft, result = creation.check_draft(profile["id"], sheet, roll=roll or None, profile=profile)
    except (TypeError, KeyError):  # Python stops at a draft it cannot read. Rust goes on without that part.
        return ours["result"]["ok"]
    theirs = json.loads(json.dumps({"draft": draft, "result": result}))
    assert ours["result"]["issues"] == theirs["result"]["issues"], sheet
    assert not (unlike := _differences(ours, theirs)), (unlike, sheet)
    return result["ok"]


@pytest.mark.parametrize("ruleset", RULESETS)
def test_a_character_being_made_is_checked_the_same(ruleset, monkeypatch):
    pick, base = random.Random(ruleset), profile_for(ruleset)
    kind = creation.template_id(ruleset, base)
    cast = [row["draft"] for row in creation.premades(ruleset, base)] or [
        {"name": "Ada", "traits": ["brave"], "gear": ["rope", "lamp"], "grit": 3, "wounds": 1}]
    profiles = [base, {**base, **TUNED[kind]}] if kind in TUNED else [base]
    for profile in profiles:
        assert _same(kind, profile, {}, "", 1, monkeypatch) is False
        fine = [_same(kind, profile, sheet, "", 1, monkeypatch) for sheet in cast]
        assert profile is not base or any(fine)
        for turn in range(TURNS):
            sheet = _changed(pick.choice(cast), cast, kind, pick)
            roll = pick.choice(["", "", *ROLLS.get(kind, []), "nothing"])
            _same(kind, profile, sheet, roll, turn + 1, monkeypatch)


@pytest.mark.parametrize("ruleset", [*CHECKED, "dicebound"])
def test_choosing_a_character_answers_and_saves_the_same(ruleset, tmp_path):
    kind = creation.template_id(ruleset)
    path = SCENARIOS / "nightmare_dicebound.yaml" if kind == "dicebound" else _fight_scene(ruleset, tmp_path)
    app = build_app(str(path), seed=1, manual=True, reset=True)
    app._hold_live_rolls()
    app.engine.session_host = None
    # Something for the new sheet to clear away, and something for it to keep.
    seat = app._party_pcs()[0].id
    app.engine.campaign.entities[seat].data.update(clan="Lost", feats=["Old"], quorum_free_challenge=True)
    cast, pick = app._character_options()[1], random.Random(ruleset)
    drafts = [row["draft"] for row in cast]
    choices = [{"mode": "written"}, {"mode": "forge"}, *({"mode": "premade", "id": row["id"]} for row in cast),
               *({"mode": "build", "sheet": {**draft, "tracks": {"heat": 2}}} for draft in drafts)]
    wrong = [{}, {"mode": "premade", "id": "no'body"}, {"mode": "build"}, {"mode": "build", "sheet": {"name": "Ada"}}]
    checks = [{}, {"sheet": drafts[0], "rev": 3}, {"sheet": _changed(drafts[1], drafts, kind, pick)}]
    asked = [("choose", body) for body in wrong] + [("check", body) for body in checks]
    missing: set[str] = set()
    for choice in choices:
        app.engine.campaign.entities[seat].data["sheet_chosen"] = False
        app.__dict__.pop("_character_drafts", None)
        for part, body in [*asked, ("choose", choice), ("choose", {"mode": "written"}), asked[-1]]:
            request = {"method": "POST", "path": f"/api/character/{part}", "seat": seat, "gm": False, "body": body}
            _asked(app, request, missing)
        done = app.engine.campaign.entities[seat].data["sheet_chosen"]
        assert done or choice["mode"] == "forge"
    assert not missing
