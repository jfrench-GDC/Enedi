"""The Rust catalogue table plays each scene the way the Python table does.

Every action a player could try is given to both, from the same saved campaign,
and the answers and the saves are compared. Requirement 24.
"""

from __future__ import annotations

import json
import random
import re
from copy import copy, deepcopy
from functools import cache
from pathlib import Path

import enedi_core
import pytest

from dmcore import gm_desk, serve
from dmcore.audio import list_loops
from dmcore.dice import Roller
from dmcore.engine import Engine, EngineError, player_rejection
from dmcore.graph import sync_perception
from dmcore.scenario import Scenario, load_scenario
from dmcore.serve import build_app
from dmcore.session import execute_action
from dmcore.state import _campaign_from_snapshot
from dmcore.systems import PROFILES, profile_for
from dmcore.wave3_play import catalog_procedure_pin

SCENARIOS = Path(__file__).resolve().parent / "python_games" / "scenarios"
SCENES = ["ember_hollow", "army-of-the-damned", "the_haunting", "year_zero_smoke",
          "vampire_smoke", "lattice_handshake", "signal_accord", "furnished",
          "fixtures/relay_compact", "nightmare_dicebound"]
# What these scenes hold that only the Python table plays so far.
NOT_YET = {"a place that has to be forced open is not on this host yet"}
STAMP = re.compile(r"\d{4}-\d\d-\d\dT[0-9:.]+(?:Z|\+00:00)?")
MADE_ID = re.compile(r"\b(ev|f|r|roll|st|atk|utt|omen|enemy-[\w -]+?)_[0-9a-f]{8,}\b")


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


def _differences(ours, theirs, path=""):
    """Every place two values differ, so that a failure names the field."""
    if isinstance(ours, dict) and isinstance(theirs, dict):
        return [row for key in sorted({*ours, *theirs})
                for row in _differences(ours.get(key, "absent"), theirs.get(key, "absent"),
                                        f"{path}.{key}")]
    if isinstance(ours, list) and isinstance(theirs, list) and len(ours) == len(theirs):
        return [row for at, pair in enumerate(zip(ours, theirs))
                for row in _differences(*pair, f"{path}[{at}]")]
    if isinstance(ours, list) and isinstance(theirs, list):
        at = next((at for at, pair in enumerate(zip(ours, theirs)) if pair[0] != pair[1]),
                  min(len(ours), len(theirs)))
        return [f"{path}[{at}] on: rust {ours[at:at + 1]}, python {theirs[at:at + 1]}"]
    return [] if ours == theirs else [f"{path}: rust {ours!r}, python {theirs!r}"]


def _in_order(value, campaign: dict):
    """The same value with moves and spoken lines, which are nodes, told apart by when they came."""
    kept = [*(campaign.get("event_log") or []), *(campaign.get("utterances") or [])]
    told = {str(row["id"]): f"row-{at}" for at, row in enumerate(kept)}
    text = MADE_ID.sub(lambda found: told.get(found[0], found[0]), json.dumps(value))
    return json.loads(text)


def _save(campaign: dict) -> dict:
    save = _plain(_in_order(campaign, campaign))
    save.pop("updated_at", None)
    for row in save["event_log"]:
        # Python marks an omen as told on the very row its event was written from.
        row["payload"].pop("_shown", None)
    save["edges"] = sorted(json.dumps(edge, sort_keys=True) for edge in save["edges"])
    return save


def _off_the_table(save: dict) -> dict:
    """A save whose turns ended as at a live table, where the host tells each command the facts.

    These tests call Python's engine without that host. The live-table tests compare the facts."""
    state = save.get("procedure_state") or {}
    for row in (state.get("command_log") or {}).values():
        if row["request"]["type"] == "end_turn":
            row["request"].pop("facts", None)
    return save


FIELD = {"examine": "feature", "talk": "topic", "move": "location"}


def _spec(actor: str, action: str, target: str) -> dict:
    spec = {"type": action, "actor": actor}
    return spec if action == "glance" else {**spec, FIELD.get(action, "item"): target}


def _tries(engine, actor: str) -> list[dict]:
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
    tries += [("move", word) for ent in places for word in (ent.id, ent.name)]
    return [_spec(actor, *row) for row in tries]


def _python(engine, spec: dict):
    trial = copy(engine)
    trial.campaign = deepcopy(engine.campaign)
    trial.roller = deepcopy(engine.roller)
    trial.persist, trial.store, trial._results = False, None, []
    parked = False
    try:
        answer = execute_action(deepcopy(spec), trial)
        while (trial.campaign.procedure_state or {}).get("pending"):
            parked = True
            answer = trial.finish_parked_roll()
    except EngineError as err:
        if parked:
            # The session puts the campaign back when a held roll is refused.
            trial.campaign = deepcopy(engine.campaign)
        return trial, False, {"reason": str(err), "told": player_rejection(err)}
    trial.campaign.roller_state = trial.roller.capture()
    return trial, True, answer


@cache
@cache
def _profile(ruleset: str) -> dict:
    """The rules a table is given. A pool of dice is hurt by the omens in its book."""
    profile = profile_for(ruleset)
    if ruleset == "dicebound":
        profile["book"] = profile_for(ruleset, book=True)["book"]
    return profile


def _rust(engine, spec: dict) -> dict:
    return json.loads(enedi_core.play_catalogue(json.dumps({
        "profile": _profile(engine.campaign.ruleset), "campaign": engine.campaign.to_dict(),
        "spec": spec,
    })))


# What the desk adds itself: sounds, the seat, and how the dice of a pool are shown.
DESK = {
    "location": {"ambience", "ambience_file", "ambience_gain", "ambience_layers", "music",
                 "music_file", "music_gain", "surface", "footsteps"},
    "pc": {"pool", "pool_at_roll", "in_combat", "phase", "combat_round", "role_label"},
    "scene": {"captain", "ask_knife", "force_knife", "knife", "ask_wait", "study_mark",
              "recall_mark"},
}


def _compare_screen(app, engine, actor: str, monkeypatch):
    """The player's screen says the same, and asking for it saves the same."""
    native = _rust(engine, {"type": "screen", "actor": actor})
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
    native = _rust(engine, {"type": "note", "actor": actor, "said": said})
    engine.note_mentions(actor, said)
    engine.learn_places_mentioned(actor, said)
    assert _save(native["campaign"]) == _save(json.loads(json.dumps(engine.campaign.to_dict())))


def _compare(engine, spec: dict, missing: set[str]):
    engine.campaign.roller_state = engine.roller.capture()
    before = engine.campaign.to_dict()
    trial, ok, answer = _python(engine, spec)
    native = _rust(engine, spec)
    where = f"{engine.campaign.ruleset}, {engine.campaign.current_location}: {spec}"
    if native.get("missing"):
        missing.add(native["reason"])
        assert native["campaign"] == json.loads(json.dumps(before)), where
        return trial, ok
    assert native["ok"] == ok, (where, answer, native.get("reason"))
    if ok:
        for ours, theirs in ((native["result"], answer), (native["results"], trial._results)):
            unlike = _differences(_plain(ours), _plain(theirs))
            assert not unlike, (where, unlike)
    else:
        assert {key: native[key] for key in ("reason", "told")} == answer, where
    unlike = _differences(_off_the_table(_save(native["campaign"])),
                          _off_the_table(_save(trial.campaign.to_dict())))
    assert not unlike, (where, unlike)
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
        tries = _tries(engine, actor)
        # A different part of what could be tried at each step.
        tries = [tries[0], *pick.sample(tries[1:], min(12, len(tries) - 1))]
        for spec in tries:
            trial, ok = _compare(engine, spec, missing)
            if ok:
                played.append(trial)
                _compare_screen(app, trial, actor, monkeypatch)
        engine = pick.choice(played)
        names = [ent.name for ent in engine.campaign.entities.values()]
        _compare_note(engine, actor, "You see " + ", ".join(pick.sample(names, min(6, len(names)))))
        _compare_screen(app, engine, actor, monkeypatch)
    assert missing <= (NOT_YET if name == "furnished" else set())


# Every shipped game that checks with its own dice, apart from the two with
# rounds of their own.
CHECKED = sorted({key for key in PROFILES if key not in {"dicebound", "quorum"}}
                 | {"year-zero", "vampire-masquerade"})
SECTIONS = ("investigative", "general", "skills", "abilities", "attributes", "actions", "pools",
            "ranks", "characteristics", "stats", "proficiency", "fields", "modifiers", "saves",
            "effort")
RATED = ("Dodge", "Fight", "Insight", "Prowl", "Strength", "Warfare", "Library Use", "hunger",
         "Brawl", "CON", "SIZ", "STR")
ASKS = (None, "", 3, 12, "15", *"""
    ac action any assist auction block chance clock clue concentration contest count damage
    death defense degrees dodge door easy effort endurance evade extreme fortitude fortune hard
    harm highest initiative investigate invoke invoke-reroll listen long look medium morale
    parry power push rank reflex regular reroll resist resistance search stuff surprise thief
    to-hit trap trauma ultimate wandering will
""".split())
PROTOCOLS = ("damage_bonus", "insanity", "skill_tick", "chase", "stress", "absorb", "consequence",
             "concede", "taken_out", "aspects")


def _sheet(ruleset: str, pick: random.Random) -> dict:
    """A sheet with a rating wherever some game looks for one."""
    top = 95 if ruleset in {"coc7", "brp"} else 5
    data = {section: {name: pick.randint(0, top) for name in RATED if pick.random() < 0.7}
            for section in SECTIONS}
    data.update({key: pick.randint(0, 5) for key in (
        "stress", "trauma", "fate_points", "luck", "kept", "pushed", "rolled", "pool_size",
        "attribute_damage", "stuff", "chase_left", "health_marked", "power", "level", "bab")})
    data.update(aspects=["Old soldier"], hp=20, max_hp=20, sanity=60, mov=8, round_token=2,
                hunger=pick.randint(0, 5), damage_bonus="+1d4", build=1,
                physical_stress=[True, False, True], mental_stress=[False, True],
                chase_round=pick.choice((2, 1, None)),
                harm=pick.choice(([], 2, [{"level": 1}], ["takes a die"], [{"level": 3}], [])),
                consequences={"mild": pick.choice(("", "Bruised"))})
    return data


def _checks(actor: str, other: str, places: list[str], pick: random.Random) -> list[dict]:
    """One of each kind of roll a player or the GM's desk can ask for."""
    def some(*choices):
        return pick.choice(choices)

    def asked(kind: str) -> dict:
        spec = {"type": kind, "actor": actor, "ability": pick.choice([*RATED, "strength", "Nothing"]),
                "difficulty": pick.choice(ASKS), "dc": some(None, None, 1, 4, 14, 30),
                "bonus": some(0, 0, 1, 2), "penalty": some(0, 0, 1), "spend": some(0, 0, 1, 3),
                "invokes": some(0, 0, 1), "pool": some(None, None, 0, 2, 5),
                "position": some("risky", "controlled", "desperate"),
                "effect": some("standard", "limited", "great"), "focus": some(False, True),
                "target_rank": some(None, None, 3), "footing_changed": some(False, True),
                "purpose": some("", "help", "invoke", "reroll the lot", "force the hatch")}
        # Most requests leave most of it out.
        return {key: value for key, value in spec.items()
                if key in {"type", "actor", "ability", "difficulty"} or pick.random() < 0.5}

    rolls = [asked(kind) for kind in ("check",) * 6 + ("system_check",) * 2]
    rolls += [{**asked("system_check"), "versus": some(other, actor)},
              {**asked("check"), "aspect": some("Old soldier", "New soldier")},
              {**asked("opposed"), "target": some(other, other, actor, "")},
              {**asked("defence"), "target": other, "mode": some("dodge", "fight-back", "hide")},
              {"type": "roll", "actor": actor, "formula": some("3d6+2", "4d6kh3", "d100", "2d20 kl 1")}]
    rolls += [{"type": kind, "actor": actor, "ability": pick.choice(RATED), "mode": some(None, "add"),
               "loss": some(0, 5, 12), "day_loss": some(0, 14), "amount": some(1, 2, 6),
               "track": some("physical_stress", "mental_stress", "other"), "shifts": some(1, 2, 5),
               "use_stress": some(True, False), "severity": some("mild", "severe", "huge"),
               "aspect": some("Bruised", ""), "before_roll": some(True, False),
               "target": pick.choice([*places, "nowhere"])} for kind in PROTOCOLS]
    return rolls


@pytest.mark.parametrize("ruleset", CHECKED)
def test_each_family_rolls_answers_and_saves_the_same(ruleset, tmp_path):
    text = (SCENARIOS / "year_zero_smoke.yaml").read_text(encoding="utf-8")
    path = tmp_path / "scene.yaml"
    path.write_text(text.replace("ruleset: year-zero", f"ruleset: {ruleset}"), encoding="utf-8")
    app = build_app(str(path), seed=1, manual=True, reset=True)
    engine, actor = app.engine, app._party_pcs()[0].id
    other = next(ent.id for ent in engine.campaign.entities.values() if ent.kind == "enemy")
    places = [ent.id for ent in engine.campaign.entities.values() if ent.kind == "location"]
    pick, missing, played = random.Random(1), set(), 0
    pinned = engine._check_spec["actions"]
    for _ in range(8):
        for who in (actor, other):
            engine.campaign.entities[who].data.update(_sheet(ruleset, pick))
        for spec in _checks(actor, other, places, pick):
            if spec["type"] in PROTOCOLS and spec["type"] not in pinned:
                # Python still plays another game's rule here, for saves older than the pin.
                native = _rust(engine, spec)
                assert native["reason"] == "this pin does not run that action"
                assert native["campaign"] == json.loads(json.dumps(engine.campaign.to_dict()))
                continue
            trial, ok = _compare(engine, spec, missing)
            if ok:
                engine, played = trial, played + 1
    assert not missing
    assert played > 10


def _fight_scene(ruleset: str, folder: Path) -> str:
    """Two linked places, with clocks, gear, lights and foes that hit back in different ways."""
    text = (SCENARIOS / "year_zero_smoke.yaml").read_text(encoding="utf-8")
    path = folder / "scene.yaml"
    path.write_text(text.replace("ruleset: year-zero", f"ruleset: {ruleset}"), encoding="utf-8")
    return str(path)


EFFECT = {"damage": "1d4", "sanity": -2, "heal": 1, "learn": ["hatch-seized", "nobody-knows"],
          "journal": "The hatch groans.", "grant": ["lamp", "a loose bolt"], "condition": "shaken",
          "status": "Knocked Down", "status_rounds": 2, "echo": 3}
BEATS = [
    {"after": 1, "op": "note", "text": "The wind drops."},
    {"after": 2, "op": "climate", "climate": "fog"},
    {"after": 2, "op": "status", "status": "chilled", "rounds": 2},
    {"after": 3, "op": "draw", "encounter": "pack"},
    {"after": 3, "op": "note", "chance": 0.4, "text": "A howl.", "miss_text": "Silence.",
     "chance_refund": True},
    {"after": 4, "op": "wake"},
    {"after": 4, "op": "climate", "climate": "darkness", "text": "The sun goes."},
    {"after": 5, "op": "break_item", "item": "lamp"},
    {"after": 5, "op": "emit_event", "event": "alarm"},
    {"after": 6, "op": "effect", "effect": EFFECT},
    {"after": 7, "op": "close_in"},
    {"after": 7, "op": "note", "chance_die": "1d6", "chance_on": [1, 2, 3], "text": "Steps."},
]


def _arm(engine, actor: str, foe: str, pick: random.Random):
    """Fill the scene so that every kind of blow and clock comes up."""
    from dmcore.state import Entity

    entities = engine.campaign.entities
    here = engine.campaign.current_location
    entities[here].data.update(environment="dim", weather=["fog"])
    if pick.random() < 0.5:
        entities[here].data["clock"] = [
            {**{key: value for key, value in beat.items() if key not in {"after", "op"}},
             "after_round": beat["after"], "do": beat["op"]} for beat in BEATS]
    else:
        entities[here].data["clocks"] = [
            {"id": "linger", "shape": "schedule", "beats": BEATS, "unless": {"kind": "threat"}},
            {"id": "steps", "shape": "schedule", "beats": BEATS}]
    entities["world"] = Entity(id="world", kind="world", name="World", data={"clocks": [
        {"id": "dread", "type": "narrative", "shape": "progress", "maximum": 3,
         "when": {"any": [{"kind": "event", "event": "alarm"}, {"kind": "world_round"}]},
         "on": [{"at": 1, "op": "note", "text": "Somewhere a bell."}],
         "on_fill": {"op": "effect", "effect": {"sanity": -1}, "text": "Dread settles.",
                     "chance": 50, "chance_refund": True}},
        {"id": "walk", "when": {"kind": "move"}, "until": {"kind": "event", "event": "alarm"},
         "beats": [{"after": 1, "op": "note", "text": "You leave tracks."}]}]})
    foes = [foe]
    for number, more in enumerate((
            {"attacks": [{"id": "claw", "name": "Claw", "damage": "1d4", "sanity": -1},
                         {"id": "bite", "damage": "2d4", "line": "It bites."}],
             "attack_choice": {"die": "d6", "table": [{"range": [1, 3], "attack": "claw"},
                                                     {"range": "4-5", "attack": "bite"},
                                                     {"range": 6, "attack": "missing"}]}},
            {"tier": "boss", "attack_table": [
                {"band": "2-20", "name": "Sweep", "damage": "1d10", "line": "It sweeps."},
                {"band": "21–40", "name": "Gaze", "sanity": -3}]},
            {"attacks": [{"id": "slam", "damage": "1d8"}], "location": "elsewhere"})):
        ident = f"foe-{number}"
        entities[ident] = Entity(id=ident, kind="enemy", name=f"Foe {number}", data={
            **entities[foe].data, "encounter": "pack", "location": here, **more})
        foes.append(ident)
    for ident in foes:
        entities[ident].data.update(
            hp=pick.choice((3, 9, 30)), max_hp=30, ac=pick.choice((5, 12, 25)), to_hit=pick.randint(0, 9),
            clocks=[{"id": "hurt", "when": {"kind": "attack_count", "n": 2},
                     "beats": [{"after": 1, "op": "note", "text": "It staggers."}]},
                    {"id": "low", "when": {"kind": "stat_below", "stat": "hp", "value": 5},
                     "beats": [{"after": 1, "op": "status", "status": "confused"}]}])
    entities[foe].data["location"] = here
    data = entities[actor].data
    data.update(hp=60, max_hp=60, sanity=20, max_sanity=20, ac=pick.choice((8, 14)), damage="1d8+1",
                to_hit=pick.randint(0, 6), modifiers={"attack": 2}, health_marked=0,
                clocks=[{"id": "nerve", "when": {"kind": "stat_below", "stat": "sanity", "value": 18},
                         "beats": [{"after": 1, "op": "note", "text": "Your hands shake."}]}],
                journal_book=[{"id": "won", "title": "Won", "text": "It fell.",
                               "unlock": {"on": "defeat", "enemy": "pack"}}])
    for ident, more in {"lamp": {"light": 1, "kind": "tool"}, "torch": {"light": 2, "lit": False},
                        "tinder": {"kindles": True}, "axe": {"kind": "weapon"},
                        "saw": {"abilities": [{"name": "Cut"}]}}.items():
        entities[ident] = Entity(id=ident, kind="object", name=f"The {ident}",
                                 data={"at": here, **more})
        if pick.random() < 0.7:
            engine.add_item(actor, ident)
            entities[ident].data.update(at=None, held_by=actor)
    if pick.random() < 0.5:
        data["ailments"] = [{"id": "arm", "name": "Bad arm", "slots": 1}]


def _moves(actor: str, foes: list[str], places: list[str], pick: random.Random) -> list[dict]:
    """What a fight and the desk around it can ask for."""
    gear = ["lamp", "The torch", "tinder", "axe", "saw", "nothing"]
    attacks = [{"type": "attack", "actor": actor, "target": foe,
                **pick.choice(({}, {}, {"damage": "2d6", "purpose": "a wild swing"}))}
               for foe in pick.sample(foes, 3)]
    return [
        *attacks, {"type": "resolve", "actor": actor}, {"type": "react", "actor": actor},
        {"type": "attack", "actor": pick.choice(foes), "target": actor},
        {"type": "attack", "actor": actor, "target": "Foe 0"},
        {"type": "damage", "target": pick.choice([actor, *foes]), "amount": pick.choice((0, 2, 8)),
         "source": "a fall"},
        {"type": "heal", "target": pick.choice([actor, *foes]), "amount": pick.choice((0, 3, 99))},
        {"type": "equip", "actor": actor, "item": pick.choice(gear),
         "replace": pick.choice((None, *gear))},
        {"type": "unequip", "actor": actor, "item": pick.choice(gear)},
        {"type": "extinguish", "actor": actor, "item": pick.choice(gear)},
        {"type": "relight", "actor": actor, "item": pick.choice(gear)},
        {"type": "transfer", "from": actor, "to": pick.choice(foes), "item": pick.choice(gear)},
        {"type": "objective", "name": "Open the hatch", "status": "complete", "by": actor},
        {"type": "condition", "target": actor, pick.choice(("add", "remove")): "shaken"},
        {"type": "fact", "text": "The hatch is warm.", "known_by": [actor]},
        {"type": "move", "actor": actor, "location": pick.choice(places)},
    ]


@pytest.mark.parametrize("ruleset", CHECKED)
def test_each_family_fights_the_same(ruleset, tmp_path):
    app = build_app(_fight_scene(ruleset, tmp_path), seed=1, manual=True, reset=True)
    engine, actor = app.engine, app._party_pcs()[0].id
    pick, missing, played = random.Random(1), set(), 0
    _arm(engine, actor, next(ent.id for ent in engine.campaign.entities.values()
                             if ent.kind == "enemy"), pick)
    foes = [ent.id for ent in engine.campaign.entities.values() if ent.kind == "enemy"]
    places = [ent.id for ent in engine.campaign.entities.values() if ent.kind == "location"]
    for _ in range(8):
        for spec in _moves(actor, foes, places, pick):
            trial, ok = _compare(engine, spec, missing)
            if ok:
                engine, played = trial, played + 1
    assert not missing
    assert played > 40


HELD = ("knife", "lantern", "crowbar", "jamerson-notes", "red-seal-scrap")
DICE_FIGHT = {"the-town-square": ("Red Townsman", "The Bell-Horror"),
              "the-dock": ("market-mass-1",), "the-inn": ()}


def _dice_fight(seed: int, pick: random.Random):
    """A character with a pool of dice, armed and among foes with marks and conditions."""
    app = build_app(str(SCENARIOS / "nightmare_dicebound.yaml"), seed=seed, manual=True, reset=True)
    engine = app.engine
    folk = engine.campaign.entities
    place = pick.choice(list(DICE_FIGHT))
    engine.campaign.current_location = place
    data = folk["pc"].data
    data.update(face_points=2, hp=pick.choice((3, 15, 40)), max_hp=40, max_sanity=30,
                sanity=pick.choice((2, 10, 30)), round_token=1,
                hurt_faces=pick.choice(([], [{"die": "iron", "index": 3}])),
                ailments=[{"id": "omen-1", "name": "Shake", "does": pick.choice(
                    ("d20-1", "d20-lowest", "")), "cost": {"Brawn": 1}}],
                proficiency={"Brawn": 1}, known_weak_points={"enemy-The Bell-Horror": ["cracked-seal"]})
    for item in [item for item in HELD if item in folk]:
        folk[item].data.update(at=None, held_by="pc")
        engine.add_item("pc", item)
    for die in data["dice"]:
        die["faces"] = [face or {pick.choice(("Brawn", "Finesse")): 1} for face in die["faces"]]
    data["pool"] = {"Brawn": 3, "Finesse": 3, "Vision": 3, "Insight": 1}
    data["hands"] = ["knife", pick.choice([item for item in HELD[1:] if item in folk])]
    data["hand_ready"] = {item: 0 for item in data["hands"]}
    data["inventory"][1]["abilities"].append(
        {"name": "shout", "effect": {"status": pick.choice(("confused", "Knocked Down", "dazed")),
                                     "status_rounds": 2, "damage": 3}})
    for foe in DICE_FIGHT[place]:
        folk[f"enemy-{foe}"].data["location"] = place
        folk[f"enemy-{foe}"].data["hp"] = pick.choice((1, 3, 22))
    folk["enemy-The Bell-Horror"].data["weak_points"][1].update(
        damage_mult=1.5, on_hit={"status": "confused", "sanity": -1})
    for item in ("bottle", "plank"):
        folk[item].data["at"] = place
    scene = engine._scene(folk["pc"], create=True)
    scene.update(revealed=["bottle", "nail-board"], features=["barrel"], threat=True)
    if pick.random() < 0.7:
        engine.record_fact("character", "He is found.", ["pc"])
        engine.campaign.facts[-1].id = "jamerson-found"
    return app, engine


def _next_fight(standing: list[tuple[str, object]], pick: random.Random):
    """The fight that goes on: a blow is taken up more often than a new round."""
    blows = [trial for kind, trial in standing if kind not in
             ("roll_round", "heal", "damage", "equip", "unequip")]
    return pick.choice(blows if blows and pick.random() < 0.8 else [trial for _, trial in standing])


def _dice_moves(engine, pick: random.Random) -> list[dict]:
    foes = [ent.id for ent in engine.campaign.entities.values() if ent.kind == "enemy"]
    here = [foe for foe in foes if engine.campaign.entities[foe].alive() and
            engine.campaign.entities[foe].data.get("location") == engine.campaign.current_location]
    at = [*here * 4, *foes, "cracked seal", "bell's eye", "Red Townsman", "nobody", None]
    held = [*HELD, "nothing"]
    known = [(item, play) for item, plays in (("knife", ("quick_slash", "hard_stab", "shout")),
                                              ("jamerson-notes", ("decipher",)), ("crowbar", ("pry",)))
             for play in plays]
    plays = ["quick_slash", "hard_stab", "shout", "decipher", "assemble", "pry", "sing"]
    faces = ["Brawn", "Finesse", "Vision", "Insight"]
    spends = [None, None, {"Finesse": 2}, {"Brawn": 1, "Finesse": 2}, {"Vision": 3}, {"Brawn": 0}]
    moves = [
        {"type": "roll_round"}, {"type": "roll_round", "tick_clock": pick.random() < 0.5},
        *({"type": "strike", "target": pick.choice(at),
           "attribute": pick.choice([None, "brawn", "Finesse", "Vision"])} for _ in range(3)),
        *({"type": "use_ability", "item": pick.choice(held[:4]),
           "ability": pick.choice(plays), "target": pick.choice(at),
           "spend": pick.choice(spends)} for _ in range(5)),
        *({"type": "use_ability", "item": item, "ability": play, "target": pick.choice(at),
           "spend": pick.choice(spends[:3])} for item, play in known),
        {"type": "improvise", "item": pick.choice(["bottle", "nail-board", "plank", "knife"]),
         "target": pick.choice(at)},
        *({"type": "react", "reaction": word}
          for word in ("block", "dodge", "cover", "duck")),
        {"type": "resolve"},
        {"type": "study", "feature": pick.choice(["barrel", "crate", "bell", ""])},
        {"type": "recall", "feature": pick.choice(["barrel", "bell", ""])},
        {"type": "equip", "item": pick.choice(held), "replace": pick.choice([None, *held])},
        {"type": "unequip", "item": pick.choice(held)},
        {"type": "spend_face", "die": pick.choice(["iron", 0, 1, "9", "ash"]),
         "face": pick.randrange(6), "attribute": pick.choice([*faces, "resolve", "luck"])},
        {"type": "quilp_bargain"},
        {"type": "damage", "target": pick.choice(["pc", *foes]), "amount": pick.choice((1, 9)),
         "source": "a fall"},
        {"type": "heal", "target": pick.choice(["pc", *foes]), "amount": 3},
    ]
    return [{"actor": "pc", **move} for move in moves]


def test_no_foe_swings_at_someone_its_friend_has_just_felled():
    """The killing blow is taken, though another foe was waiting to strike."""
    pick = random.Random(4)
    _app, engine = _dice_fight(4, pick)
    folk = engine.campaign.entities
    data = folk["pc"].data
    data["hp"], data["pool"] = 1, {}
    foe = next(ent.id for ent in folk.values() if ent.kind == "enemy")
    other = next(ent.id for ent in folk.values() if ent.kind == "enemy" and ent.id != foe)
    for ent in (foe, other):
        folk[ent].data.update(location=engine.campaign.current_location, hp=5)
    data["pending_attack"] = {
        "id": "blow", "attacker": foe, "attacker_name": folk[foe].name, "target": "pc", "d20": 19,
        "to_hit": 5, "ac": 10, "damage": "1d4+9", "used": [], "reactions": [], "hit_lands": True}
    data["pending_attack_queue"] = [other]
    missing = set()
    after, ok = _compare(engine, {"type": "resolve", "actor": "pc"}, missing)
    fallen = after.campaign.entities["pc"]
    assert ok and not missing and not fallen.alive()
    assert "pending_attack" not in fallen.data and "pending_attack_queue" not in fallen.data


@pytest.mark.parametrize(("seed", "plays"), [
    (4, {"strike", "react", "resolve"}), (5, {"strike", "improvise"}),
    (101, {"strike", "quilp_bargain"}), (108, {"unequip"})])
def test_a_fight_with_a_pool_of_dice_plays_the_same(seed, plays):
    pick, missing, kinds = random.Random(seed), set(), set()
    _app, engine = _dice_fight(pick.randrange(1000), pick)
    for _ in range(3):
        played = []
        for spec in _dice_moves(engine, pick):
            trial, ok = _compare(engine, spec, missing)
            if ok:
                kinds.add(spec["type"])
                played.append((spec["type"], trial))
        standing = [play for play in played if play[1].campaign.entities["pc"].alive()]
        if not standing:
            break
        engine = _next_fight(standing, pick)
    assert not missing
    assert {"roll_round", "use_ability", *plays} <= kinds


def _tale(seed: int, pick: random.Random, place: str):
    """A character somewhere in the town, with what it takes to look, ask and force."""
    app = build_app(str(SCENARIOS / "nightmare_dicebound.yaml"), seed=seed, manual=True, reset=True)
    engine = app.engine
    folk = engine.campaign.entities
    engine.campaign.current_location = place
    data = folk["pc"].data
    data.update(face_points=1, hp=20, max_hp=40, max_sanity=30, sanity=pick.choice((2, 10, 30)),
                round_token=pick.choice((1, 3, 6)), proficiency={"Brawn": 1, "Vision": 2, "Insight": 2},
                ailments=pick.choice(([], [], [{"id": "omen-1", "name": "Shake", "does": pick.choice(
                    ("d20-1", "d20-lowest", "")), "cost": {"Brawn": 1}, "slots": pick.choice((0, 1))}])),
                pool={face: pick.choice((0, 2, 4, 4)) for face in ("Brawn", "Finesse", "Vision", "Insight")})
    for item in pick.sample([ent.id for ent in folk.values() if ent.kind == "object"], 5):
        if item in folk and pick.random() < 0.6 and item != "knife":
            folk[item].data.update(at=None, held_by="pc")
            engine.add_item("pc", item)
    scene = engine._scene(folk["pc"], create=True)
    scene["features"] = [row["id"] for row in folk[place].data.get("features") or []
                         if pick.random() < 0.6]
    scene["threat"] = pick.random() < 0.3
    if pick.random() < 0.5:
        scene["knife_mentioned"] = True
        scene["knife_refused"] = pick.random() < 0.5
    here = [ent.id for ent in folk.values() if ent.kind == "object" and ent.data.get("at") == place]
    scene["revealed"] = [item for item in here if pick.random() < 0.5]
    for fact in ("jamerson-found", "abomata-fallen", "summoning-begun"):
        if pick.random() < 0.25:
            engine._impart_fact_id(folk["pc"], fact)
    if pick.random() < 0.3:
        for foe in pick.sample([ent for ent in folk.values() if ent.kind == "enemy"], 1):
            foe.data["location"] = place
    if pick.random() < 0.2:
        engine._captain_leaves(scene, status=pick.choice(("left", "overboard")))
    return app, engine


def _tale_moves(engine, pick: random.Random) -> list[dict]:
    folk = engine.campaign.entities
    here = folk[engine.campaign.current_location]
    features = [row["id"] for row in here.data.get("features") or []]
    objects = [ent.id for ent in folk.values() if ent.kind == "object"]
    near = [ent.id for ent in folk.values() if ent.kind == "object" and ent.data.get("at") == here.id]
    exits = here.data.get("exits") or []
    places = [ent.id for ent in folk.values() if ent.kind == "location"]
    moves = [
        {"type": "glance"}, {"type": "look"}, {"type": "look"}, {"type": "depart"}, {"type": "remain"},
        *({"type": "examine", "feature": feature} for feature in [*features, "nothing"]),
        *({"type": "talk", "topic": topic} for topic in ("ask", "plea", "stay", "wait", "", "bargain", "sing")),
        *({"type": "talk", "topic": "knife", "ability": word}
          for word in ("", "ask", "Insight", "force", "Finesse", "luck")),
        *({"type": "take", "item": item} for item in [*near, pick.choice(objects), "nothing"]),
        *({"type": "read", "item": item} for item in pick.sample(objects, 4)),
        *({"type": "move", "location": place} for place in [*exits, pick.choice(places), "nowhere"]),
        *({"type": "force_exit", "location": place, "spend": pick.choice(
            [None, None, {"Brawn": 3}, {"Brawn": 0}, {"Finesse": 2}])}
          for place in [*exits, pick.choice(places), "nowhere"]),
        {"type": "roll_round"}, {"type": "roll_round", "tick_clock": True},
    ]
    return [{"actor": "pc", **move} for move in moves]


TALE = {"the-dock": {"look", "examine", "talk", "depart", "remain", "move", "take"},
        "the-causeway": {"look", "force_exit", "move"}, "the-garden": {"look", "move"},
        "the-town-square": {"look", "talk"}, "the-crypt": {"move", "read"}}


@pytest.mark.parametrize("place", TALE)
def test_a_town_with_a_pool_of_dice_plays_the_same(place):
    pick, missing, kinds = random.Random(place), set(), set()
    for _ in range(3):
        _app, engine = _tale(pick.randrange(1000), pick, place)
        for _ in range(2):
            played = []
            for spec in _tale_moves(engine, pick):
                trial, ok = _compare(engine, spec, missing)
                if ok:
                    kinds.add(spec["type"])
                    played.append(trial)
            engine = pick.choice(played)
    assert not missing
    assert TALE[place] <= kinds


WRITTEN = [ruleset for ruleset in CHECKED if catalog_procedure_pin(ruleset)]


def _written(engine, actor: str, others: list[str], pick: random.Random) -> list[dict]:
    """Every action the game writes for itself, asked for rightly and wrongly."""
    names = [row["id"] for row in engine.procedure_doc["procedures"]]
    specs = []
    for name in [*names, "end-turn", "nothing", ""]:
        spec = {"type": "kernel_action", "actor": actor, "action": name}
        target = pick.choice([None, "", actor, *others, "nobody"])
        specs.append(spec if target is None else {**spec, "target": target})
        # An action aimed at another seat gets a seat it can reach as well.
        specs.append({**spec, "target": others[0]})
    specs += [{"type": "kernel_action", "actor": pick.choice([*others, "nobody"]),
               "action": pick.choice(names)},
              {"type": "advance_turn"}, {"type": "attack", "actor": actor, "target": others[0]},
              {"type": "procedure_answer", "value": 3}, {"type": "procedure_cancel"}]
    # A request keeps its id, so that the save knows it was played.
    ask = pick.randrange(10 ** 9)
    return specs + [{"type": "kernel_action", "actor": actor, "action": pick.choice(names),
                     "command_id": f"ask-{ask}"}, {"type": "advance_turn", "command_id": f"turn-{ask}"}]


@pytest.mark.parametrize("ruleset", WRITTEN)
def test_each_game_plays_its_own_actions_the_same(ruleset, monkeypatch, tmp_path):
    from dmcore.state import Entity

    app = build_app(_fight_scene(ruleset, tmp_path), seed=1, manual=True, reset=True)
    engine, actor = app.engine, app._party_pcs()[0].id
    entities, here = engine.campaign.entities, engine.campaign.current_location
    for ident, place in (("mate", here), ("far-mate", "elsewhere")):
        entities[ident] = Entity(id=ident, kind="pc", name=ident.title(),
                                 data={"location": place, "hp": 9, "max_hp": 9, "ac": 12})
    # The host remembers each request it settled, and these trials all start from one save.
    engine.session_host = None
    foe = next(ent.id for ent in entities.values() if ent.kind == "enemy")
    pick, missing, played = random.Random(1), set(), 0
    for turn in range(4):
        for who in (actor, "mate"):
            entities = engine.campaign.entities
            entities[who].data.update(_sheet(ruleset, pick))
            entities[who].data.update(
                modifiers={name: pick.randint(-1, 4) for name in ("STR", "DEX", "CON", "WIS")},
                fields={"effort_die": pick.choice((4, "8", 12))})
        if turn == 3:
            entities[actor].data["fields"] = {"effort_die": "a big one"}
        for spec in _written(engine, actor, ["mate", "far-mate", foe], pick):
            trial, ok = _compare(engine, spec, missing)
            if ok:
                engine, played = trial, played + 1
        for who in (actor, "mate"):
            _compare_screen(app, engine, who, monkeypatch)
    assert not missing
    assert played > 20


FIELDS = {
    "item": ["axe"], "item_name": ["The axe"], "ability": ["Swing"], "name": ["Old Tom", "Dodge"],
    "result": ["success", "fail", "done", "partial"], "damage": [0, 4], "damage_dice": [[4], [2, 2]],
    "target": ["foe"], "target_name": ["The foe"], "new_hp": [0, 7], "hit": [True, False],
    "effect": [{}, {"damage": 3, "sanity": -2, "grant": ["lamp", "key"]}, {"grant": "a key", "heal": 1,
               "condition": "shaken", "journal": "x", "echo": 2}],
    "replaced": ["torch"], "from_take": [True], "d20": [1, 14], "ac": [12], "effective_ac": [15],
    "note": ["It gives.", ""], "text": ["He nods.\n", "He nods."], "line": ["It swings."],
    "attacker_name": ["Tom"], "attack_name": ["Claw"], "attack_line": ["It rakes you."],
    "attack_choice": [{"die": "d6", "face": 4, "attack_name": "Claw"}, {"die": "d6", "face": 2,
                      "attack_id": "claw"}, {"die": "d6"}],
    "dice": [[3, 14], [14]], "to_hit": [0, 5], "total": [0, 19], "tier": ["Boss", "minor"],
    "die": ["boss", "red"], "die_label": ["Red Die"], "would_hit": [True, False], "defence": [True],
    "reactions": [[{"id": "dodge", "name": "Dodge", "cost": {"Finesse": 1}},
                   {"id": "duck", "cost": {}}, {"id": "block", "cost": {"Brawn": 9}}],
                  [{"id": "dodge", "cost": {"Finesse": 1, "Brawn": 0}}]],
    "used": [["duck"], []], "table_total": [17], "fumble": [True, False], "critical": [True, False],
    "counter": [{"d20": 12, "success": True, "slipped": True, "dc": 10}, {"d20": 4, "success": False,
                "name": "Block", "text": "It lands."}, {"success": True, "d20": 9, "note": "Held."}],
    "pending_attack": [{"would_hit": True, "effective_ac": 14}, {"last_counter": {"d20": 3}}],
    "reaction": ["dodge"], "sanity_from": [9], "sanity_to": [9, 7], "perform": [True],
    "amount": [1, 3], "reason": ["a win"], "attribute": ["Brawn"], "already": [True],
    "location": ["quay"], "description": ["Wet stone."], "woke": ["Something stirs."],
    "stayed": [True, False], "opened": [True], "already_open": [True], "status": ["complete", "open"],
    "formula": ["3d6"], "from": ["pc"], "to": ["foe"], "ok": [True, False], "cost": [{"Brawn": 2}],
    "label": ["Save"], "roll": [11], "outcome": [{"label": "Success"}], "says": [["Well."]],
    "struggle": [{"strength": 3, "opposition": 2, "icon": "skulls"}], "broken": [True],
    "shown": [[{"die": "Brawn", "face": {"Brawn": 1}}, {"die": "Insight", "face": {}}]],
    "pool": [{"Brawn": 2, "Vision": 0}, {}], "clock": ["Tick."], "error": ["none"],
    "gate": [{"d20": 9, "action": "Climb", "effective_dc": 12, "bands": {"fail": "No."}},
             {"ability": "Climb", "base_dc": 8, "odd": 4}],
}
CHECKS = {
    "natural": [3, 14], "total": [9, 21], "dc": [15], "difficulty": [12, "hard", 0, 7], "level": [
        "success", "tie", "hard", "complete-success"], "success": [True, False], "roll": [44],
    "value": [60, 0], "tens": [4], "units": [4], "dice": [[1, 0, -1, 1], [6, 2, 9], [4], []],
    "successes": [0, 3], "hits": [[6, 6], 2], "sides": [6, 10, 500], "success_on": [5], "need": [1, 2],
    "margin": [2], "shifts": [1], "modifier": [3], "ability": ["Climb"], "ac": [13], "hit": [
        True, False], "critical": [True], "fumble": [True], "damage": [0, 6], "again": [10],
    "family": ["Fate", "pool"], "invokes": [1], "skill": [2],
}
LINES = ["roll_round", "clock", "use_ability", "equip", "unequip", "extinguish", "relight", "strike",
         "improvise", "check", "attack", "react", "omen", "death", "victory", "rout", "cure",
         "enemy_attack", "damage", "heal", "transfer", "take", "depart", "remain", "glance", "look",
         "study", "recall", "examine", "read", "talk", "roll", "move", "force_exit", "objective",
         "objective_update", "condition", "fact", "face_points", "spend_face", "third_die",
         "quilp_bargain", "advance_turn", "kernel_action"]


def test_the_desk_words_and_shows_each_result_the_same():
    """What a result says and which dice it shows, for results of every shape."""
    from dmcore.theater import from_incoming, theater_from_result

    pick = random.Random(7)

    def some(table: dict, part: float) -> dict:
        return {key: pick.choice(values) for key, values in table.items() if pick.random() < part}

    campaign = {"entities": {}, "ruleset": "coc7"}
    for _ in range(1500):
        kind = pick.choice([*LINES, "check", "check", "attack"])
        result = {**some(FIELDS, pick.choice((0.2, 0.5, 0.9))), "kind": kind}
        if kind in {"check", "attack"}:
            result["result"] = some(CHECKS, pick.choice((0.3, 0.6)))
        if kind != "objective":
            result.pop("status", None)
        if kind == "omen":
            # An omen's effect is a line, not a table of changes.
            result["effect"] = "Your hands go cold."
        family = pick.choice(["", "brp", "fate", "storyteller", "pool", "ember", "quorum", "dicebound"])
        pool = pick.choice([{}, {"Finesse": 2}])
        native = json.loads(enedi_core.play_catalogue(json.dumps({
            "profile": {}, "campaign": campaign,
            "spec": {"type": "words", "result": result, "family": family, "pool": pool}})))["result"]
        theirs = {"line": serve.describe_result(result),
                  "theater": theater_from_result(result, family=family),
                  "incoming": from_incoming(result, family=family or None, pool=pool)}
        unlike = _differences(*(json.loads(json.dumps({key: row[key] for key in theirs}))
                                for row in (native, theirs)))
        assert not unlike, (result, family, unlike)


REMEMBERED = ("last_shown", "last_gate", "last_theater", "last_omen", "last_incoming", "last_check",
              "last_attack", "last_held_turn", "last_callout", "last_turn_ms", "last_roll_prior_token")
ASIDES = ("omen", "death", "victory", "rout", "objective", "objective_update")
# What only the Python table answers so far.
ELSEWHERE = {
    *NOT_YET, "speech in a scene's own words is not on this host yet",
    "a page with someone's lines in it is not on this host yet",
}


def _around(app) -> dict:
    """The scenario's own words and sounds, and what the host adds to a screen."""
    scenario, schema = app.scenario, app._character_options()
    places = {place.id: {key: getattr(place, key, None) for key in (
        "ambience", "ambience_gain", "ambience_layers", "music", "music_gain", "surface")}
        for place in scenario.locations.values()}
    sounds = {row["name"]: app._loop_url(row["name"]) for row in list_loops(app.scenario_path)}
    return {
        "title": scenario.title, "scenario_id": scenario.id, "description": scenario.description,
        "scenario_revision": getattr(app, "scenario_revision", None), "ruleset": scenario.ruleset,
        "intro": scenario.setup, "sheet_schema": schema[0], "premades": schema[1],
        "shown": gm_desk.public_show(app), "sound": app.gm_desk().data.get("sound"),
        "knife": app.engine.knife_state(app._party_pcs()[0].id), "places": places,
        "sounds": sounds, "people": [ent.name for ent in app.engine.campaign.entities.values()
                                     if ent.kind == "npc"],
    }


def _memory(app) -> dict:
    return {"transcript": app.transcript, **{key: getattr(app, key, None) for key in REMEMBERED},
            "drafts": app.__dict__.get("_character_drafts", {}),
            "unshown": [row for row in app.engine._results
                        if row.get("kind") in ASIDES and not row.get("_shown")]}


def _asked(app, request: dict, missing: set[str]) -> bool:
    """One request answered by both tables, with the same reply, save and memory."""
    app.engine.campaign.roller_state = app.engine.roller.capture()
    native = json.loads(enedi_core.play_catalogue(json.dumps({
        "profile": _profile(app.engine.campaign.ruleset), "around": _around(app),
        "campaign": app.engine.campaign.to_dict(), "memory": _memory(app), "request": request,
    })))
    status, body = serve.catalog_dispatch(app, deepcopy(request))
    if native.get("missing"):
        missing.add(native["reason"])
        return status == 200
    app.engine.campaign.roller_state = app.engine.roller.capture()
    for pc in app._party_pcs():
        # Python forgets who knows the ledger when someone speaks, until it next saves a play.
        sync_perception(app.engine.campaign, pc.id)
    unlike = _differences(_event_less(_plain(native["body"])),
                          _event_less(_plain(json.loads(json.dumps(body)))))
    assert not unlike and native["status"] == status, (request, unlike)
    unlike = _differences(_held(_off_the_table(_save(native["campaign"]))),
                          _held(_off_the_table(_save(app.engine.campaign.to_dict()))))
    assert not unlike, (request, unlike)
    theirs = json.loads(json.dumps(_memory(app)))
    unlike = _differences(_event_less(_plain(native["memory"])), _event_less(_plain(theirs)))
    assert not unlike, (request, unlike)
    _hand_over(app, native)
    return status == 200


def _hand_over(app, native: dict):
    """Python goes on from what Rust saved, as it would after a table changed hosts."""
    pending = (native["campaign"].get("procedure_state") or {}).get("pending") or {}
    if native["status"] != 200 or pending.get("route") == "procedure":
        return
    campaign = _campaign_from_snapshot(native["campaign"])
    app.engine.campaign = campaign
    app.engine.roller.restore(campaign.roller_state)
    if app.last_held_turn and pending:
        app.last_held_turn["decision"] = pending["decision"]


def _held(save: dict) -> dict:
    """A save whose waiting roll is told by its command, which is all either table needs.

    Python notes the executor when it next saves a screen, and Rust when it shows one."""
    state = save.get("procedure_state") or {}
    state.setdefault("executor", "rust")
    save["procedure_state"], pending = state, state.get("pending")
    if pending:
        save["procedure_state"]["pending"] = {key: pending.get(key) for key in (
            "kind", "route", "actor", "spec")}
        if pending["route"] == "procedure":
            # Python also keeps how far the procedure had got. The roll's end is compared in full.
            save["procedure_state"] = {key: state[key] for key in ("executor", "pending")}
    return save


def _event_less(value):
    """Numbers that only tell one showing of a card from the next."""
    if isinstance(value, dict):
        value = {key: row for key, row in value.items() if key != "last_turn_ms"}
        return {key: "new" if key in ("event_id", "decision") and row else _event_less(row)
                for key, row in value.items()}
    return [_event_less(row) for row in value] if isinstance(value, list) else value


def _presses(app, actor: str, pick: random.Random) -> list[tuple[str, dict]]:
    """What a player's buttons send, rightly and wrongly."""
    entities = list(app.engine.campaign.entities.values())
    named = {kind: [ent.id for ent in entities if ent.kind == kind] or ["nothing"]
             for kind in ("object", "location", "npc", "enemy")}
    here = app.engine.campaign.entities.get(app.engine.campaign.current_location)
    scenery = [str(row.get("id")) for row in (here.data.get("features") or [])] if here else []
    look = [*scenery, *named["npc"], *named["object"], *named["enemy"], "nothing at all"]
    return [
        ("/api/glance", {}), ("/api/examine", {"feature": pick.choice(look)}),
        ("/api/examine", {"feature": " "}), ("/api/take", {"item": pick.choice(named["object"])}),
        ("/api/read", {"item": pick.choice(named["object"])}),
        ("/api/equip", {"item": pick.choice(named["object"]), "replace": pick.choice(["", "lamp"])}),
        ("/api/unequip", {"item": pick.choice(named["object"])}),
        ("/api/talk", {"topic": pick.choice(["ask", "nobody", *named["npc"]])}),
        ("/api/move", {"location": pick.choice(named["location"])}),
        ("/api/react", {"reaction": "dodge"}), ("/api/resolve", {}),
        ("/api/journal/review", {"id": pick.choice(["nothing", *named["object"]])}),
        ("/api/act", {}), ("/api/act", {"type": "attack", "target": pick.choice(named["enemy"])}),
        ("/api/act", {"type": "attack", "target": "nobody"}),
        ("/api/act", {"type": "check", "ability": pick.choice(["Listen", "STR", "Fight", "Wits"]),
                      **pick.choice([{}, {"dc": 12}, {"purpose": "invoke"}, {"difficulty": "hard"}])}),
        ("/api/act", {"type": "glance"}),
        ("/api/act", {"type": pick.choice(["extinguish", "relight"]), "item": pick.choice(
            named["object"])}),
        ("/api/act", {"type": "kernel_action", "action": pick.choice(["end-turn", "nothing", *(
            row["id"] for row in (app.engine.procedure_doc or {}).get("procedures") or [])])}),
        ("/api/act", {"type": "check", "ability": " "}), ("/api/act", {"type": "advance_turn"}),
        ("/api/act", {"type": "continue_roll"}),
    ]


def _table(app, rounds: int, pick: random.Random) -> tuple[set[str], int]:
    missing, played = set(), 0
    seats = [pc.id for pc in app._party_pcs()]
    _asked(app, {"method": "GET", "path": "/api/state", "seat": "", "gm": False}, missing)
    _asked(app, {"method": "POST", "path": "/api/glance", "seat": "", "gm": False}, missing)
    for _ in range(rounds):
        presses = _presses(app, seats[0], pick)
        for path, body in pick.sample(presses, len(presses)):
            seat, gm = pick.choice([(seats[0], False), (seats[0], False), ("", True), (seats[-1], True)])
            request = {"method": "POST", "path": path, "seat": seat, "gm": gm, "body": body}
            played += _asked(app, request, missing)
            if (app.engine.campaign.procedure_state or {}).get("pending") and pick.random() < 0.7:
                played += _asked(app, {**request, "path": "/api/act",
                                       "body": {"type": "continue_roll"}}, missing)
            if pick.random() < 0.3:
                _asked(app, {"method": "GET", "path": "/api/state", "seat": seat, "gm": gm}, missing)
    return missing, played

def _pool_presses(engine, pick: random.Random) -> list[tuple[str, dict]]:
    """What the buttons of a game with a pool of dice send, rightly and wrongly."""
    def button(spec: dict) -> tuple[str, dict]:
        body = {key: value for key, value in spec.items() if key not in ("type", "actor") and value is not None}
        path = {"roll_round": "round", "use_ability": "use", "force_exit": "force-exit", "spend_face": "upgrade",
                "quilp_bargain": "quilp"}.get(spec["type"], spec["type"])
        return f"/api/{path}", body

    moves = _tale_moves(engine, pick) + _dice_moves(engine, pick)
    told = {"roll_round", "glance", "look", "depart", "examine", "talk", "take", "read", "move", "force_exit",
            "strike", "use_ability", "improvise", "react", "resolve", "study", "recall", "equip", "unequip",
            "spend_face", "quilp_bargain"}
    presses = [button(spec) for spec in moves if spec["type"] in told]
    gm = [("/api/act", {key: value for key, value in spec.items() if key != "actor"}) for spec in moves]
    dice = deepcopy(engine.campaign.entities["pc"].data["dice"])
    ailments = engine.campaign.entities["pc"].data.get("ailments") or [{"id": "none"}]
    return [
        *presses, *pick.sample(gm, 12), ("/api/cure", {"id": pick.choice(ailments)["id"]}),
        ("/api/use", {"item": "knife"}), ("/api/upgrade", {"die": 0}), ("/api/strike", {"target": ""}),
        ("/api/character", {}), ("/api/character", {"skip": True, "hp": pick.choice((10, 0)), "sanity": 15}),
        ("/api/character", {"skip": True, "hp": 3}), ("/api/character", {"skip": True}),
        ("/api/character", {"dice": dice, "hp": 12, "sanity": 13}),
        ("/api/character", {"dice": pick.choice([dice[:2], [*dice[:3], {"faces": [{"Luck": 1}, {"Brawn": 2}]}]])}),
        ("/api/act", {"type": "continue_roll"}),
    ]


@pytest.mark.parametrize("place", ["the-dock", "the-town-square", "the-causeway", "the-warehouse"])
def test_the_buttons_of_a_pool_of_dice_answer_and_save_the_same(place):
    pick, missing, played = random.Random(place), set(), 0
    for turn in range(40):
        if played > 20 and turn > 1:
            break
        if turn % 2 == 0:  # a character can fall early, so a new game starts now and then
            app, _engine = _tale(pick.randrange(1000), pick, place)
            app._hold_live_rolls()
            app.engine.session_host = None
            for person in [ent.id for ent in app.engine.campaign.entities.values() if ent.kind in ("pc", "npc")]:
                sync_perception(app.engine.campaign, person)
        for path, body in pick.sample(presses := _pool_presses(app.engine, pick), min(40, len(presses))):
            seat, gm = ("", True) if path == "/api/act" else pick.choice([("pc", False), ("pc", True)])
            request = {"method": "POST", "path": path, "seat": seat, "gm": gm, "body": body}
            played += _asked(app, request, missing)
            if (app.engine.campaign.procedure_state or {}).get("pending") and pick.random() < 0.9:
                played += _asked(app, {**request, "path": "/api/act", "body": {"type": "continue_roll"}}, missing)
        _asked(app, {"method": "GET", "path": "/api/state", "seat": "pc", "gm": False}, missing)
    assert not missing
    assert played > 20


@pytest.mark.parametrize("name", SCENES)
def test_a_players_buttons_answer_and_save_the_same(name, tmp_path):
    path = _furnished(tmp_path) if name == "furnished" else SCENARIOS / f"{name}.yaml"
    app = build_app(str(path), seed=1, manual=True, reset=True)
    app._hold_live_rolls()
    app.engine.session_host = None
    missing, played = _table(app, 3, random.Random(1))
    assert missing <= ELSEWHERE
    assert played > 5


@pytest.mark.parametrize("ruleset", CHECKED)
def test_each_familys_buttons_answer_and_save_the_same(ruleset, tmp_path):
    app = build_app(_fight_scene(ruleset, tmp_path), seed=1, manual=True, reset=True)
    app._hold_live_rolls()
    app.engine.session_host = None
    _arm(app.engine, app._party_pcs()[0].id,
         next(ent.id for ent in app.engine.campaign.entities.values() if ent.kind == "enemy"),
         random.Random(1))
    missing, played = _table(app, 3, random.Random(1))
    assert missing <= ELSEWHERE
    assert played > 8


LINES_ARGUED = [
    "Propose a warrant: The bearing holds", "I propose citing {fact}: The guard is 12 ms", "propose",
    "I'll propose the bearing is an honest gap", "we want to seal the frame", "Seal now", "seal it now.",
    "pass", "Hold for this pulse", "hold the door", "skip my turn?", "Let me retrieve from the cache",
    "pull the cache", "pull the lever", "search the scrap", "Search for a way out", "retrieve?",
    "Challenge warrant {warrant}", "contest {warrant}", "strike the warrant", "Strike the clock",
    "Cite {fact} on {warrant}", "ground it in {fact}", "cite the clock", "Revise {warrant}: strike",
    "Revise the warrant {warrant} citing {fact}: The guard interval holds", "amend warrant {warrant} to say It holds",
    "Rewrite my warrant", "I challenge you to a race", "Put this on the frame: One seal is enough",
    "propose on the frame with cites from the ledger", "Propose a warrant citing the ledger", "Good evening, all.",
    "let's pass", "Let\u2019s hold here.", "I would like to retrieve evidence", "PROPOSE: Two\nlines citing {fact}",
    "Add a warrant: The bearing holds", "commit warrant: x",
]
COMMANDS = [
    "@propose {fact} The bearing holds", "@propose gap Nobody knows", "@propose", "@propose {fact}",
    "@cite {warrant} {fact}", "@challenge {warrant}", "@challenge", "@revise {warrant} --strike",
    "@revise {warrant} The guard is 14 ms", "@retrieve", "@seal", "@pass",
    "The lamps dim.\n@seal\n@retrieve\n@propose gap Later", "@glance\n@pass", "@retrieve\n@glance",
]


def _arguments(app, seat: str, pick: random.Random) -> list[tuple[str, dict]]:
    """What the seats of a debate press and type, rightly and wrongly."""
    state = app.engine.campaign.entities["__quorum__"].data
    named = {"fact": pick.choice([row["id"] for row in state["ledger"]] or ["nothing"]),
             "warrant": pick.choice([row["id"] for row in state["frame"]] or ["w_none"])}
    press = [{"type": kind, **more} for kind, more in [
        ("retrieve", {}), ("seal", {}), ("pass", {}), ("challenge", {"warrant": named["warrant"]}),
        ("challenge", {}), ("propose", {"text": "The bearing holds", "cites": [named["fact"]]}),
        ("propose", {"text": "Unsure", "gap": True}), ("propose", {"text": "Bare"}), ("propose", {}),
        ("cite", {"warrant": named["warrant"], "cites": [named["fact"]]}),
        ("revise", {"warrant": named["warrant"], "text": "Reworded"}), ("retrieve", {"command_id": "again"}),
        ("check", {"ability": "WIS"}), ("check", {"ability": "INT", "dc": 3})]]
    return [*(("/api/act", body) for body in press),
            *(("/api/turn", {"text": line.format(**named)}) for line in LINES_ARGUED),
            *(("/api/turn", {"text": line.format(**named), "as": "gm"}) for line in COMMANDS),
            *(("/api/turn", {"text": line.format(**named), "as": "gm"}) for line in LINES_ARGUED[:8])]


@pytest.mark.parametrize("name, seed", [
    *(("signal_accord", seed) for seed in range(1, 7)), *(("fixtures/relay_compact", seed) for seed in (1, 2, 3))])
def test_a_debate_answers_and_saves_the_same(name, seed):
    app = build_app(str(SCENARIOS / f"{name}.yaml"), seed=seed, manual=True, reset=True)
    app._hold_live_rolls()
    app.engine.session_host = None
    pick, missing, moves = random.Random(seed), set(), 0
    seats = [pc.id for pc in app._party_pcs()]
    for turn in range(45):
        seat = seats[turn % len(seats)]
        gm = pick.random() < 0.3
        if app.engine.campaign.status != "active" and pick.random() < 0.2:
            break
        path, body = pick.choice(_arguments(app, seat, pick))
        _asked(app, {"method": "POST", "path": path, "seat": seat, "gm": gm, "body": body}, missing)
        if (app.engine.campaign.procedure_state or {}).get("pending"):
            _asked(app, {"method": "POST", "path": "/api/act", "seat": seat, "gm": gm,
                         "body": {"type": "continue_roll"}}, missing)
        _asked(app, {"method": "GET", "path": "/api/state", "seat": seat, "gm": gm}, missing)
        moves = sum(row.type == "quorum_move" for row in app.engine.campaign.event_log)
    assert not missing
    if name == "signal_accord":
        assert moves > 5
    assert moves > 1


@pytest.mark.parametrize("name", ["signal_accord", "fixtures/relay_compact"])
@pytest.mark.parametrize("opening, ending", [
    ({"type": "propose", "text": "The guard interval is unknown", "gap": True}, "won"),
    ({"type": "pass"}, "lost"), ({"type": "propose", "text": "It holds"}, "lost")])
def test_a_debate_ends_the_same(name, opening, ending):
    app = build_app(str(SCENARIOS / f"{name}.yaml"), seed=1, manual=True, reset=True)
    app._hold_live_rolls()
    app.engine.session_host = None
    missing = set()
    for turn in range(40):
        seat = app._party_pcs()[turn % len(app._party_pcs())].id
        play = {"type": "seal"} if ending == "won" and turn else opening
        for body in (play, {"type": "pass"}):
            _asked(app, {"method": "POST", "path": "/api/act", "seat": seat, "gm": True, "body": body}, missing)
        _asked(app, {"method": "GET", "path": "/api/state", "seat": seat, "gm": False}, missing)
        if app.engine.campaign.status != "active":
            break
    assert not missing
    assert app.engine.campaign.status == ending


@pytest.mark.parametrize("path", sorted(
    path for path in SCENARIOS.rglob("*.yaml") if "ruleset:" in path.read_text(encoding="utf-8")),
    ids=lambda path: path.stem)
def test_a_new_game_starts_the_same(path, monkeypatch):
    scenario = load_scenario(str(path))
    profile = profile_for(scenario.ruleset)
    for seed in (1, 2, 3):
        theirs = scenario.build_campaign("table", seed=seed)
        if "checks" not in ((theirs.runtime or {}).get("kind"), (theirs.runtime or {}).get("check", {}).get("kind")):
            pytest.skip("the native host already starts this one")
        ours = json.loads(enedi_core.play_catalogue(json.dumps({
            "scenario": scenario.raw, "id": "table", "seed": seed,
            "rules": {"profile": profile, "runtime": theirs.runtime}})))
        assert ours["ok"], ours
        made = _differences(_save(ours["campaign"]), _save(json.loads(json.dumps(theirs.to_dict()))))
        assert not made
        opened = Engine(theirs, roller=Roller(seed=seed)).campaign.to_dict()
        assert not _differences(_save(ours["opened"]), _save(json.loads(json.dumps(opened))))


def _broken() -> dict:
    """A scenario with one of every mistake the built-in games look for."""
    die = {"die": "d6", "table": [{"range": [1, 3], "attack": "claw"}, {"range": "3-4", "attack": "bite"}]}
    claw = {"id": "claw", "damage": "1d4"}
    foes = [
        {"name": "Plain", "hp": 3, "ac": 9}, {"hp": 1}, {"name": "Soft", "hp": 2, "ac": 9, "damage": ""},
        {"name": "Many", "hp": 3, "ac": 9, "attacks": [claw, {"id": "claw", "damage": "x"}, {"id": "Big One"}, 4,
                                                       {"damage": "1d6", "sanity": "two"}]},
        {"name": "Chooser", "hp": 3, "ac": 9, "attacks": [claw], "attack_choice": die, "attack_table": [1]},
        {"name": "Odd die", "hp": 3, "ac": 9, "attacks": [claw],
         "attack_choice": {"die": "d7", "table": [{"range": [2, 1], "attack": "claw"}, "row", {"range": "x"}]}},
        {"name": "Wide", "hp": 3, "ac": 9, "attacks": [claw],
         "attack_choice": {"die": 4, "table": [{"range": [0, 5], "attack": "claw"}]}},
        {"name": "Empty", "hp": 3, "ac": 9, "attack_choice": {"die": "d4", "table": []}},
        {"name": "Loose", "hp": 3, "ac": 9, "attacks": [claw], "attack_choice": "d6"},
    ]
    beats = ["beat", {}, {"do": "sing", "after_round": 1}, {"do": "climate", "after_round": "soon"},
             {"do": "note", "after_round": 0}, {"do": "draw", "after_round": 2},
             {"do": "draw", "after_round": "2", "encounter": "nobody"}, {"do": "cast_off", "after_round": 1}]
    return {
        "id": "broken", "title": "Broken", "starting_location": "yard",
        "locations": [{"id": "yard", "name": "The Yard", "environment": "Foggy", "clock": beats},
                      {"id": "gate", "name": "Warden's Gate", "draws": "nobody", "environment": "Fog"}],
        "encounters": [{"id": "brawl", "name": "Brawl", "enemies": foes}],
        "reactions": ["duck", {}, {"id": "duck", "cost": {"Finesse": 1}, "defence": 2}, {"id": "duck"}],
        "verb_phase": {"study": "Combat", "dance": "either", "take": "sometimes"},
        "npcs": [{"id": f"npc-{topic}-{at}", "name": f"Npc {at}", "knife": {"revealed_by": topic, "cost": 1},
                  "lines": {"ask": line}} for at, (topic, line) in enumerate([
                      ("", ""), ("jump", ""), ("ask", ""), ("ask", "A quiet knifepoint."), ("ask", "My Knife."),
                      ("Ask", "the blade")])],
    }


@pytest.mark.parametrize("ruleset", ["ember-lite", "vampire-masquerade", "d20"])
def test_a_scenario_is_refused_for_the_same_reasons(ruleset):
    document = {**_broken(), "ruleset": ruleset}
    ours = json.loads(enedi_core.play_catalogue(json.dumps(
        {"check": document, "profile": profile_for(ruleset)})))
    theirs = Scenario.from_dict(json.loads(json.dumps(document))).builtin_issues()
    assert len(theirs) > 30
    assert ours == theirs
