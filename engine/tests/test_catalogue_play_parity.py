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
from dmcore.systems import PROFILES, profile_for
from dmcore.wave3_play import catalog_procedure_pin

SCENARIOS = Path(__file__).resolve().parents[1] / "scenarios"
SCENES = ["ember_hollow", "army-of-the-damned", "the_haunting", "year_zero_smoke",
          "vampire_smoke", "lattice_handshake", "furnished"]
# What these scenes hold that only the Python table plays so far.
NOT_YET = {"a place that has to be forced open is not on this host yet"}
STAMP = re.compile(r"\d{4}-\d\d-\d\dT[0-9:.]+(?:Z|\+00:00)?")
MADE_ID = re.compile(r"\b(ev|f|r|roll|st|atk)_[0-9a-f]{8,}\b")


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


def _save(campaign: dict) -> dict:
    save = _plain(campaign)
    save.pop("updated_at", None)
    save["edges"] = sorted(json.dumps(edge, sort_keys=True) for edge in save["edges"])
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


def _rust(engine, spec: dict) -> dict:
    return json.loads(enedi_core.play_catalogue(json.dumps({
        "profile": profile_for(engine.campaign.ruleset), "campaign": engine.campaign.to_dict(),
        "spec": spec,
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
    unlike = _differences(_save(native["campaign"]), _save(trial.campaign.to_dict()))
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
