"""A game whose rulebook was changed or copied plays on the Rust host, without Python, by its author's rules."""

from __future__ import annotations

import json
import os

import pytest

from dmcore import serve, systems
from dmcore.creation import premades
from dmcore.provider import ScriptedProvider
from dmcore.serve import build_app

from . import test_catalogue_live_table as live
from .test_catalogue_play_parity import _differences

FAMILY_BOOKS = {name: {"family": name, "sheet": sheet} for name, sheet in systems._AUTHORED_FAMILIES.items()}
HOUSE = {
    "name": "House Rules", "voice": "Short words.", "art": "own.yaml|cover.jpg", "notes": "Ours.",
    "labels": {"look": "Peer"}, "wait": {"narration": "Hold on."}, "credit": {"designer": " Ada "},
    "journal": ["help", "gear", "nonsense"], "rail": {"play": "Go", "hands": None},
    "layout": {"player": {"play": ["sheet", "journal", "nonsense"], "off": ["seen"]}, "gm": {"scene": ["readouts"]}},
    "kit": {"items": {"rope": {"id": "rope", "name": "Rope", "notes": "Fifty feet."}}},
    "world": {"climates": {"murk": {"label": "Murk", "severity": 2, "vision": -1, "sanity": 0, "entry_heal": 0}}},
}
CHANGED = {
    "d20": {"attributes": ["STR", "DEX", "CON", "INT", "WIS", "CHA", "LCK"], "rules": {"crit_mult": 3}},
    "storyteller": {"rules": {"difficulty": 7, "attributes": ["Strength", "Wits", "Nerve"], "abilities": ["Brawl", "Hexes"]}},
    "pool": {"rules": {"attributes": ["Strength", "Wits"], "skills": ["Fight", "Endure", "Shoot"], "success_on": 5}},
    "ore": {"attributes": ["Body", "Mind"]},
    "brp": {"forked_from": "brp"},
    "dicebound": {"rules": {
        "attributes": ["Grit", "Finesse", "Insight"], "die_sides": 6, "face_cap": 2, "fist_attributes": ["Finesse"],
        "fist_damage": 3, "crit_natural": 19, "crit_multiplier": 3, "recall_cost": {"Grit": 2}, "bargain_die": "coal", "bargain_seed": 9}},
    "fate": {"forked_from": "contextbound", "hands": True},
}


def _program(family: str) -> dict:
    """A copy saved in Studio keeps the check of the game it was made from."""
    if family == "pool":
        return {"check_program": "thresholds", "characters": [
            {"id": row["id"], **row["draft"]} for row in premades("year-zero")]}
    source = next(row for row in systems.PROFILES.values() if row["family"] == family)
    cast = [{"id": row["id"], **row["draft"]} for row in premades(source["id"], source)]
    return {"characters": cast,
            **{key: source[key] for key in ("check_program", "action_programs") if key in source}}


@pytest.mark.parametrize("changed", [False, True], ids=["copied", "changed"])
@pytest.mark.parametrize("family", sorted(FAMILY_BOOKS))
def test_a_copied_rulebook_plays_without_python(family, changed, tmp_path, monkeypatch):
    book = {**FAMILY_BOOKS[family], **_program(family), "name": f"My {family}"}
    if changed:
        book |= {**HOUSE, **CHANGED.get(family, {})}
    _plays(f"my-{family}", book, tmp_path, monkeypatch)


@pytest.mark.parametrize("game", ["d20", "coc7", "ember-lite", "contextbound", "storyteller", "dicebound"])
def test_a_changed_shipped_rulebook_plays_without_python(game, tmp_path, monkeypatch):
    _plays(game, {**HOUSE, **CHANGED.get(game, {})}, tmp_path, monkeypatch)


DICE_BOOKS = {
    "a_world": {"world": HOUSE["world"]},
    "numbers": CHANGED["dicebound"],
    "words": {"name": "Ours"},
    "light": {"rules": {"env_severity": {"dim": 0, "deep fog": 1, "fog": 1, "night": 4}, "env_sanity": {"night": -2, "lit": 1}}},
    "free": {"rules": {"bargain_npc": "", "bargain": {}, "recall_cost": {}, "fist_attributes": ["Nothing"], "fumble_natural": 2}},
    "party": {"starter_party": [{"name": "Ash", "dice": [{"id": "oak", "faces": [{"Brawn": 1}, "blank", 3]}]}]},
}


@pytest.mark.parametrize("name", sorted(DICE_BOOKS))
def test_a_changed_dice_game_writes_the_same_procedures(name, tmp_path, monkeypatch):
    """The game's own document is what Rust plays the pool by, so it is compared whole."""
    _plays("dicebound", DICE_BOOKS[name], tmp_path, monkeypatch)
    pins = []
    for file in ("table.sqlite.catalog.sqlite", "python.sqlite"):
        pins.append(live._campaign(tmp_path / file).runtime["dicebound"])
    assert not _differences(*pins)


def _plays(ruleset: str, book: dict, tmp_path, monkeypatch) -> None:
    books = tmp_path / "rulesets"
    books.mkdir()
    (books / f"{ruleset}.json").write_text(json.dumps(book), encoding="utf-8")
    monkeypatch.setattr(systems, "OVERLAY_DIR", books)
    path = tmp_path / "yard.yaml"
    path.write_text(live.FIGHT.format(ruleset=ruleset), encoding="utf-8")
    app = build_app(str(path), db=str(tmp_path / "python.sqlite"), campaign_id="table", seed=5, manual=True,
                    provider=ScriptedProvider(), validate=True)
    app._hold_live_rolls()
    seat = app._party_pcs()[0].id
    gm, player = live.Seat("host-of-this-test"), live.Seat("guest-of-this-test")
    monkeypatch.setitem(os.environ, "ENEDI_TABLE_CONTENT", str(tmp_path))
    with live._host(path, tmp_path / "table.sqlite", gm, player):
        assert player.ask("/api/seats/claim", {"seat": seat})[0] == 200
        asked = {"method": "GET", "path": "/api/state", "seat": seat, "gm": False}
        ours, theirs = player.ask("/api/state")[1], serve.catalog_dispatch(app, asked)[1]
        # No desk reads a family's rules written out as procedures, only the names on the sheet.
        unlike = [line for line in _differences(ours["system"], json.loads(json.dumps(theirs["system"])))
                  if not line.startswith(".procedures.") or line.startswith(".procedures.sheet.")]
        assert not unlike
        theirs = json.loads(json.dumps(theirs))
        for key in ("schema", "premades", "template", "ruleset_name"):
            assert not _differences((ours["character_choice"] or {}).get(key), (theirs["character_choice"] or {}).get(key)), key
        for who, route, body in live._presses(app.scenario):
            if route == "/api/character/check" or not body.get("id", True):
                continue
            status, reply = {"gm": gm, "player": player}[who].ask(route, body)
            wanted = {"method": "POST", "path": route, "body": body, "gm": who == "gm",
                      "seat": "" if who == "gm" else seat}
            expected, answer = serve.catalog_dispatch(app, wanted)
            assert (status, reply.get("error")) == (expected, answer.get("error")), (who, route, body)
    app.store.close()
    ours, theirs = tmp_path / "table.sqlite.catalog.sqlite", tmp_path / "python.sqlite"
    assert not _differences(live._saved(ours), live._saved(theirs))
    assert not _differences(live._log(ours), live._log(theirs))
