"""The Rust catalogue table plays each scene the way the Python table does.

Every action a player could try is given to both, from the same saved campaign,
and the answers and the saves are compared. Requirement 24.
"""

from __future__ import annotations

import json
import random
import re
from copy import copy, deepcopy
from pathlib import Path

import enedi_core
import pytest

from dmcore import serve
from dmcore.engine import EngineError, player_rejection
from dmcore.serve import build_app
from dmcore.session import execute_action
from dmcore.systems import profile_for

SCENARIOS = Path(__file__).resolve().parents[1] / "scenarios"
SCENES = ["ember_hollow", "army-of-the-damned", "the_haunting", "year_zero_smoke",
          "vampire_smoke", "lattice_handshake", "furnished"]
# What these scenes hold that only the Python table plays so far.
NOT_YET = {"a place that has to be forced open is not on this host yet",
           "a page that does something when it is read is not on this host yet"}
STAMP = re.compile(r"\d{4}-\d\d-\d\dT[0-9:.]+(?:Z|\+00:00)?")
MADE_ID = re.compile(r"\b(ev|f|r)_[0-9a-f]{8,}\b")


# Ids the Python table keeps special rules for, and plain ones to use instead.
SPECIAL = {"the-captain": "the-ferryman", "the-old-ones-chamber": "the-deep-chamber",
           "skiffman-uneasy": "ferryman-uneasy", "the-dock": "the-landing"}


def _furnished(folder: Path) -> Path:
    """A scene with scenery, locks, light, clues and tools, for a game that rolls checks."""
    for name in ("nightmare_dicebound.yaml", "minster_journal.yaml"):
        text = (SCENARIOS / name).read_text(encoding="utf-8")
        for old, new in SPECIAL.items():
            text = text.replace(old, new)
        text = text.replace("ruleset: dicebound", "ruleset: coc7")
        (folder / name).write_text(text, encoding="utf-8")
    return folder / "nightmare_dicebound.yaml"


def _furnish(engine, actor: str):
    """Give the character something in every part of the sheet, and the places weather."""
    data = engine.campaign.entities[actor].data
    words = ("sex", "residence", "birthplace", "spending_level", "cash", "assets", "heritage",
             "weapon_group", "background", "look", "role", "sheet_source", "clan", "concept")
    numbers = ("luck", "age", "magic_points", "max_magic_points", "mov", "build", "stuff",
               "fate_points", "refresh", "attention", "refresh_attention", "stress", "max_stress",
               "trauma", "harm", "fp", "physical_stress", "mental_stress", "surges", "max_surges",
               "bab", "willpower", "blood", "humanity", "face_points", "generation")
    tables = ("characteristics", "skills", "modifiers", "backstory", "stats", "proficiency",
              "actions", "attributes", "fields", "effort", "ranks", "pools", "investigative",
              "general", "consequences", "saves")
    lists = ("occupation_skills", "weapons", "gear", "aspects", "stunts", "traits",
             "stance", "loot", "locations", "languages")
    data.update({key: f"some {key}" for key in words})
    data.update({key: number for number, key in enumerate(numbers, 2)})
    data.update({key: {f"{key} one": 3, "two": 0} for key in tables})
    data.update({key: [f"{key} one", {"name": "two"}] for key in lists})
    data.update(pool={"Brawn": 1, "Finesse": 1, "Vision": 1, "Insight": 1}, powers="a sixth sense",
                ailments=[{"id": "shaken", "name": "Shaken"}],
                damage_bonus="+1d4", portrait="face.png", level=3, sheet_chosen=False,
                round_token=2, reactions=[{"id": "dodge", "name": "Dodge"}],
                pending_attack={"enemy": "someone", "to_hit": 14})
    objects = [ent for ent in engine.campaign.entities.values() if ent.kind == "object"]
    tools = [ent.id for ent in objects if ent.data.get("abilities")][:2]
    lights = [ent.id for ent in objects if ent.data.get("light")][:2]
    data["inventory"] = [*data.get("inventory", []), *tools, *lights]
    data["hands"], data["hand_ready"] = [*tools[:1], *lights[:1]], {tools[0]: 5}
    for ent in objects:
        if ent.id in lights[1:]:
            ent.data["lit"] = False
    for number, ent in enumerate(engine.campaign.entities.values()):
        if ent.kind == "location":
            ent.data["weather"] = [["rain"], [], ["fog", "wind"]][number % 3]
        elif ent.kind == "enemy" and ent.data.get("weak_points"):
            marks = ent.data["weak_points"]
            data.setdefault("known_weak_points", {})[ent.id] = [
                str(marks[0].get("id") or marks[0].get("name"))]
            ent.data["location"] = engine.campaign.current_location
    loose = [ent for ent in objects if ent.data.get("at") and ent.id not in data["inventory"]]
    for ent in [*loose[:2], *(ent for ent in loose if ent.data.get("improvised"))][:4]:
        ent.data.update(at=engine.campaign.current_location, tucked=False)


def _plain(value):
    """The same value with new ids and times replaced by a fixed word."""
    text = json.dumps(value, sort_keys=True, ensure_ascii=False)
    return json.loads(MADE_ID.sub(r"\1_new", STAMP.sub("then", text)))


def _save(campaign: dict) -> dict:
    save = _plain(campaign)
    save.pop("updated_at", None)
    save["edges"] = sorted(json.dumps(edge, sort_keys=True) for edge in save["edges"])
    return save


def _tries(engine) -> list[tuple[str, str]]:
    people, things, places = [], [], []
    for ent in engine.campaign.entities.values():
        {"object": things, "location": places}.get(ent.kind, people).append(ent)
    here = engine.campaign.entities.get(engine.campaign.current_location)
    named = [str(row.get("id")) for row in (here.data.get("features") or [])] if here else []
    tries = [("glance", "")]
    tries += [("examine", word) for word in
              [*named, *(ent.id for ent in [*people, *things]), "nothing at all"]]
    tries += [(kind, ent.id) for kind in ("take", "read") for ent in things]
    tries += [("take", "nothing at all"), ("read", ""), ("talk", "ask"), ("talk", "")]
    tries += [("travel", word) for ent in places for word in (ent.id, ent.name)]
    return tries


def _python(engine, actor: str, action: str, target: str):
    trial = copy(engine)
    trial.campaign = deepcopy(engine.campaign)
    trial.roller = deepcopy(engine.roller)
    trial.persist, trial.store, trial._results = False, None, []
    field = {"examine": "feature", "talk": "topic", "travel": "location"}.get(action, "item")
    kind = "move" if action == "travel" else action
    request = {"type": kind, "actor": actor}
    if action != "glance":
        request[field] = target
    try:
        return trial, True, execute_action(request, trial)
    except EngineError as err:
        return trial, False, {"reason": str(err), "told": player_rejection(err)}


def _rust(engine, actor: str, action: str, target: str) -> dict:
    return json.loads(enedi_core.play_catalogue(json.dumps({
        "profile": profile_for(engine.campaign.ruleset), "campaign": engine.campaign.to_dict(),
        "actor": actor, "action": action, "target": target,
    })))


# What the desk adds itself: sounds, the seat, and the table that rolls a pool of
# dice, which still answers from Python.
DESK = {
    "location": {"ambience", "ambience_file", "ambience_gain", "ambience_layers", "music",
                 "music_file", "music_gain", "surface", "footsteps"},
    "pc": {"pool", "pool_at_roll", "in_combat", "phase", "combat_round", "role_label"},
    "scene": {"captain", "ask_knife", "force_knife", "knife", "ask_wait", "study_mark",
              "recall_mark"},
}


def _compare_screen(app, engine, actor: str, monkeypatch):
    """The player's screen says the same, and asking for it saves the same."""
    native = _rust(engine, actor, "screen", "")
    app.engine = engine
    monkeypatch.setattr(serve._request_ctx, "seat", actor, raising=False)
    screen = json.loads(json.dumps(app.state_payload()))
    assert native["ok"], native
    for key, ours in native["result"].items():
        theirs = screen[key]
        if key in DESK and theirs is not None:
            assert set(theirs) - set(ours) == DESK[key], key
            theirs = {name: value for name, value in theirs.items() if name not in DESK[key]}
        assert ours == theirs, (key, engine.campaign.current_location)
    assert _save(native["campaign"]) == _save(json.loads(json.dumps(engine.campaign.to_dict())))


def _compare_note(engine, actor: str, said: str):
    """What a reply put a name to is remembered the same."""
    native = _rust(engine, actor, "note", said)
    engine.note_mentions(actor, said)
    engine.learn_places_mentioned(actor, said)
    assert _save(native["campaign"]) == _save(json.loads(json.dumps(engine.campaign.to_dict())))


def _compare(engine, actor: str, action: str, target: str, missing: set[str]):
    engine.campaign.roller_state = engine.roller.capture()
    before = engine.campaign.to_dict()
    trial, ok, answer = _python(engine, actor, action, target)
    native = _rust(engine, actor, action, target)
    where = f"{engine.campaign.current_location}: {action} {target!r}"
    if native.get("missing"):
        missing.add(native["reason"])
        assert native["campaign"] == json.loads(json.dumps(before)), where
        return trial, ok
    assert native["ok"] == ok, (where, answer, native.get("reason"))
    if ok:
        assert _plain(native["result"]) == _plain(answer), where
    else:
        assert {key: native[key] for key in ("reason", "told")} == answer, where
    ours, theirs = _save(native["campaign"]), _save(trial.campaign.to_dict())
    assert {key: row for key, row in ours.items() if row != theirs.get(key)} == {
        key: row for key, row in theirs.items() if row != ours.get(key)}, where
    return trial, ok


@pytest.mark.parametrize("name", SCENES)
@pytest.mark.parametrize("seed", [1, 2])
def test_each_scene_action_answers_and_saves_the_same(name, seed, monkeypatch, tmp_path):
    path = _furnished(tmp_path) if name == "furnished" else SCENARIOS / f"{name}.yaml"
    app = build_app(str(path), seed=seed, manual=True, reset=True)
    engine, actor = app.engine, app._party_pcs()[0].id
    if name == "furnished":
        _furnish(engine, actor)
    pick, missing = random.Random(seed), set()
    for _ in range(12):
        played = []
        tries = _tries(engine)
        # A different part of what could be tried at each step.
        tries = [tries[0], *pick.sample(tries[1:], min(12, len(tries) - 1))]
        for action, target in tries:
            trial, ok = _compare(engine, actor, action, target, missing)
            if ok:
                played.append(trial)
                _compare_screen(app, trial, actor, monkeypatch)
        engine = pick.choice(played)
        names = [ent.name for ent in engine.campaign.entities.values()]
        _compare_note(engine, actor, "You see " + ", ".join(pick.sample(names, min(6, len(names)))))
        _compare_screen(app, engine, actor, monkeypatch)
    assert missing <= (NOT_YET if name == "furnished" else set())
