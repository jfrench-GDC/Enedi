"""The Rust table under the names that the older table tests use.

A scene is seated with ``Scenario``, played with ``execute_action`` and read
with ``panel``. Each of these asks ``rust_table``, which plays on the same desk
that a browser uses. Nothing here decides a rule.
"""

import json
import os
import random
import tempfile
from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace

from tests import rust_table
from tests.rust_table import Refused as EngineError
from tests.rust_table import call

__all__ = ["EngineError", "Engine", "compile_profile", "FakeRoller", "Held", "Runner", "OwnDice", "Roller", "Scenario", "StateStore", "call",
           "diagnose", "execute_action", "panel", "publication_errors", "replay_playthrough", "resume", "run", "seat", "systems"]


# --- rulebooks


class Systems:
    """The shelf that a test saves its rulebooks on."""

    OVERLAY_DIR = None

    @property
    def folder(self):
        return Path(self.OVERLAY_DIR or Path(rust_table.shelf()) / "rulesets")

    def save_profile(self, book):
        book = {key: value for key, value in book.items() if key not in ("procedures_intent", "revision")}
        rust_table.save_book(self.folder, {"name": book["id"], **book}, inside=True)
        return self.profile_for(book["id"])

    def profile_for(self, name, book=False):
        return json.loads((self.folder / f"{name}.json").read_text(encoding="utf-8"))


systems = Systems()


def diagnose(document):
    return call("diagnose", document)


def resume(result, choice):
    return call("resume", result["session"], choice)


def run(document, procedure, inputs=None, *, actor="table", force=None, seed=1, choices=None, listeners=None):
    """One rule by itself, with no table."""
    session = {"document": document, "seed_state": {"state": seed}, "force": force or {}, "queue": choices or []}
    return call("run", session, procedure, inputs or {}, actor, listeners or [])


def publication_errors(document):
    """What keeps a book from being saved."""
    return [*diagnose(document), *call("unplayable", document)]


class Runner:
    """One rulebook's state with no table, played a procedure at a time."""

    def __init__(self, document, seed=1, force=None, listeners=None):
        self.session = {"document": document, "seed_state": {"state": seed}, "force": force or {}}
        self.values, self.listeners = {}, listeners or []

    @property
    def force(self):
        return self.session["force"]

    @force.setter
    def force(self, faces):
        self.session["force"] = faces

    def start(self, procedure, inputs=None, *, actor="table"):
        values = {json.dumps(list(key)): value for key, value in self.values.items()}
        result = call("run", {**self.session, "values": values}, procedure, inputs or {}, actor, self.listeners)
        self.session = result["session"]
        self.values = {tuple(json.loads(key)): value for key, value in self.session["values"].items()}
        return result


class Held:
    """What a table holds for its seats between two actions."""

    def __init__(self, engine):
        self.document, session = engine.procedure_doc, engine.table.session
        self.session = session
        self.values = {tuple(json.loads(key)): value for key, value in (session.get("values") or {}).items()}
        for part in ("dice", "pool", "blows", "wounds", "zones"):
            setattr(self, part, deepcopy(session.get(part) or {}))

    def ensure_actor(self, actor):
        """A seat that has not acted yet holds what the rulebook gives it."""
        for part in ("dice", "pool"):
            staged = self.document.get("pools") or self.document.get("pool") if part == "pool" else self.document.get(part)
            if staged:
                getattr(self, part).setdefault(actor, deepcopy(staged))
        dealt = {row["id"]: {key: row.get(key) or 0 for key in ("face", "ac", "to_hit", "defence")}
                 for row in self.document.get("blows") or []}
        for blow in dealt.values():
            blow["would_hit"] = blow["face"] + blow["to_hit"] >= blow["ac"] + blow["defence"]
        if dealt:
            self.blows.setdefault(actor, dealt)


# --- dice


class FakeRoller:
    """Faces in order, then tens held to the size of the die."""

    def __init__(self, faces=None):
        self.faces, self.table, self.thrown = list(faces or []), None, []
        # What an action that waits for an answer has thrown so far.
        self.waiting = []

    def seat(self, table):
        self.table = table
        self.lay()
        table.on_act = self.note

    def lay(self):
        self.table.dice.queue = self.faces

    @property
    def queue(self):
        return self.table.dice.queue if self.table else self.faces

    @queue.setter
    def queue(self, faces):
        self.faces = list(faces)
        if self.table:
            self.lay()

    def note(self, session):
        tape = session.get("tape") or []
        told = len(self.waiting) if tape[:len(self.waiting)] == self.waiting else 0
        self.waiting = tape if session.get("pause") else []
        for row in tape[told:]:
            faces = row.get("faces")
            if isinstance(faces, list) and faces not in ([],):
                self.thrown.append(faces)

    @property
    def history(self):
        return [SimpleNamespace(dice=(face,), total=face) for faces in self.thrown for face in faces]


class Roller(FakeRoller):
    """The faces a seed gives. A book with dice of several sizes throws the table's own."""

    def __init__(self, seed=None):
        super().__init__()
        self.seed = seed

    def lay(self):
        rolls = {"roll": None, "strike": 20}
        sizes = {node.get("sides", rolls[node["op"]]) for node in _nodes(self.table.campaign["document"])
                 if node.get("op") in rolls}
        sizes = {side for side in sizes if isinstance(side, int)}
        if len(sizes) == 1:
            side, = sizes
            drawn = random.Random(self.seed)
            self.table.dice.queue = [drawn.randint(1, side) for _ in range(400)]


class OwnDice(FakeRoller):
    """The dice that the table itself throws, noted as they fall."""

    def lay(self):
        pass


def _nodes(value):
    if isinstance(value, dict):
        yield value
        value = list(value.values())
    if isinstance(value, list):
        for one in value:
            yield from _nodes(one)


# --- the table


class Entity:
    def __init__(self, campaign, name):
        self.campaign, self.id = campaign, name

    @property
    def data(self):
        return next(row for row in self.campaign.people() if row["id"] == self.id)

    @property
    def name(self):
        return self.data.get("name")

    @property
    def hp(self):
        return self.data.get("hp")

    @hp.setter
    def hp(self, value):
        self.data["hp"] = value

    @property
    def inventory(self):
        return self.data.get("inventory") or []


class Campaign:
    """A seated scene. Its state is read from the table each time."""

    def __init__(self, scene, name, seed):
        self.scene, self.id, self.seed, self.table = scene, name, seed, None

    @property
    def entities(self):
        return {row["id"]: Entity(self, row["id"]) for row in self.people()}

    def people(self):
        scene = self.table.campaign["scenario"] if self.table else self.scene
        rows = [*(scene.get("party") or []), *(scene.get("npcs") or [])]
        return rows + [foe for fight in scene.get("encounters") or [] for foe in fight.get("enemies") or []]

    @property
    def procedure_state(self):
        session = self.table.session
        return {**session, "pending": {"session": session, **session["pause"]} if session.get("pause") else None}

    @property
    def runtime(self):
        return {"document": self.table.campaign["document"]}

    @property
    def facts(self):
        return self.table.campaign["facts"]

    @property
    def roll_log(self):
        """What the last action threw, one row for each roll."""
        return [SimpleNamespace(dice=row["faces"]) for row in self.table.session.get("tape") or []]

    @property
    def status(self):
        return self.table.campaign["status"]

    def state_signature(self):
        return self.table.game


class Scenario:
    def __init__(self, scene):
        self.scene = scene

    @classmethod
    def from_dict(cls, scene):
        return cls(deepcopy(scene))

    def build_campaign(self, name, seed=None):
        return Campaign(self.scene, name, seed)


class StateStore:
    """The folder that a test's tables are saved in."""

    def __init__(self, path=None, **_):
        self.kept = tempfile.TemporaryDirectory()
        self.folder = Path(self.kept.name)
        self.held = {}

    def upsert_scenario_version(self, name, scene, source=None):
        return call("revision", json.dumps(scene, sort_keys=True))

    def create_campaign(self, campaign):
        self.held[campaign.id] = campaign

    def load_campaign(self, name):
        """The campaign as its file holds it, for a table opened again."""
        campaign = self.held[name]
        campaign.table.reload()
        return campaign

    def close(self):
        for campaign in self.held.values():
            if campaign.table:
                campaign.table.close()
        self.held.clear()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def seat(document, name, party=None, faces=()):
    """A one-room game of a rulebook that holds only ``document``, already open.

    With no ``faces`` to set out, the table throws its own dice."""
    folder = tempfile.TemporaryDirectory()
    before, systems.OVERLAY_DIR = systems.OVERLAY_DIR, Path(folder.name)
    try:
        systems.save_profile({"id": name, "name": name, "family": "blank", "procedures": document})
        return _one_room(name, folder, party, faces)
    finally:
        systems.OVERLAY_DIR = before


def _one_room(name, folder, party, faces):
    scene = {
        "id": "room", "title": "Room", "ruleset": name, "starting_location": "hall",
        "locations": [{"id": "hall", "name": "Hall"}],
        "party": party or [{"id": "pc", "name": "Charles", "hp": 10}],
    }
    store = StateStore()
    store.shelf = folder
    campaign = Scenario.from_dict(scene).build_campaign("camp-" + name, seed=7)
    store.create_campaign(campaign)
    return Engine(campaign, store=store, roller=OwnDice() if faces is None else FakeRoller(faces))


class Engine:
    """One open table."""

    def __init__(self, campaign, store=None, roller=None):
        self.campaign, self.store = campaign, store
        if campaign.table is None:
            shelf = store.folder / "rulesets"
            if not shelf.exists():
                os.symlink(systems.folder, shelf)
            campaign.table = rust_table.Table(store.folder, campaign.scene, seed=campaign.seed, name=campaign.id)
        self._roller = None
        if roller is not None:
            self.roller = roller

    @property
    def table(self):
        return self.campaign.table

    @property
    def roller(self):
        return self._roller

    @roller.setter
    def roller(self, roller):
        self._roller = roller
        roller.seat(self.table)

    @property
    def procedure_doc(self):
        return self.table.campaign["document"]

    def knows(self, actor, fact):
        """Whether one seat has learned a fact, as its own screen lists it."""
        return fact in [row["id"] for row in self.table.ask(actor, "/api/state")["facts"]]

    def press(self, actor, action, **more):
        return execute_action({"type": "kernel_action", "actor": actor, "action": action, **more}, self)

    def offers(self, actor):
        """Why each action is held back, or an empty text."""
        return {row["id"]: row["blocked"] for row in self.table.panel(actor)["actions"]}

    def choose_character(self, actor, mode, premade=None, sheet=None):
        self.table.ask(actor, "/api/character/choose", {"mode": mode, "id": premade, "sheet": sheet})

    def journal_for(self, actor):
        return self.table.ask(actor, "/api/state")["journal"]

    def _resolve(self, name):
        return self.campaign.entities[name]


def panel(engine, entity):
    return engine.table.panel(entity.id)


def execute_action(spec, engine):
    """Press one action as its seat, and say what came of it."""
    spec = dict(spec)
    kind, actor = spec.pop("type"), spec.pop("actor")
    assert kind == "kernel_action", kind
    table = engine.table
    command = spec.get("command_id")
    again = command is not None and command in table.commands
    told = table.act(actor, spec.pop("action"), **spec)
    session = table.session
    tape = [row for row in session.get("tape") or [] if row.get("faces")]
    first = tape[0]["name"] if tape else ""
    thrown = [face for row in tape if row["name"] in (first, first + ".explode") for face in row["faces"]]
    won = told["outputs"].get("success")
    return {**told, "hit": won if isinstance(won, bool) else None,
            "roll": sum(thrown) if thrown and all(isinstance(face, int) for face in thrown) else None,
            **({"margin": told["outputs"]["margin"]} if "margin" in told["outputs"] else {}),
            **({"duplicate": True} if again else {})}


def replay_playthrough(store, name):
    """Play the same requests at a fresh table, and compare how both end."""
    campaign = store.held[name]
    return {"ok": campaign.table.replay() == campaign.table.campaign}


def compile_profile(book):
    """Whether a rulebook can be played, and the rules a table would pin."""
    faults = publication_errors(book["procedures"])
    document = None if faults else call("lower", book["procedures"])
    return {"ok": not faults, "diagnostics": faults, "plan": {"document": document}}
