"""An original book, published and installed, then played by two seats.

``proof`` reopens the campaign from disk, repeats every accepted command, and
replays the log. It is the reload, retry and replay half of each case.
"""

from __future__ import annotations

from contextlib import contextmanager
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

from tests import host
from tests.host import EngineError, FakeRoller, OwnDice, Roller, Scenario, StateStore, compile_profile, panel, systems
from tests.steps import construct, document

SEATS = ("ada", "bo")


def action(name, steps, **extra):
    """A player action named by its id."""
    target = extra.pop("target", None)
    row = construct(name, name.replace("-", " ").capitalize(), steps, **extra)
    row["player_action"] = True
    if target:
        row["target"] = target
    return row


def lit(value):
    return {"lit": value}


def ref(name):
    return {"ref": name}


def total(roll, reading="sum"):
    return {"read": roll, "reading": reading}


def calc(op, *of, **extra):
    return {"calc": op, "of": [node if isinstance(node, dict) else lit(node) for node in of], **extra}


def adjust(resource, amount, **extra):
    return {"op": "adjust", "resource": resource,
            "amount": amount if isinstance(amount, dict) else lit(amount), **extra}


def roll(name="die", sides=6, count=1, **extra):
    return {"op": "roll", "as": name, "count": lit(count), "sides": sides, **extra}


def branch(when, then, otherwise=None):
    row = {"op": "branch", "when": when, "then": then}
    if otherwise:
        row["else"] = otherwise
    return row


def resource(name, initial, maximum=9, owner="personal", **extra):
    return {"id": name, "label": name.capitalize(), "min": extra.pop("min", 0), "max": maximum,
            "initial": initial, "owner": owner, **extra}


class Table:
    """One installed campaign. Commands are remembered so ``proof`` can repeat them."""

    def __init__(self, book, scene, seed):
        self.book, self.key = book, book["id"] + "-table"
        self.sent: list[tuple[dict, dict]] = []
        self.store = StateStore()
        # A tuple names the opening faces, and ``None`` leaves the dice to the table.
        named = not isinstance(seed, int)
        campaign = Scenario.from_dict(scene).build_campaign(self.key, seed=1 if named else seed)
        self.store.create_campaign(campaign)
        self.dice = Roller(seed=seed) if not named else FakeRoller(seed) if seed else OwnDice()
        self.engine = host.Engine(campaign, store=self.store, roller=self.dice)

    @property
    def drawn(self):
        """Every throw at this table, across reloads."""
        return self.dice.thrown

    # --- what a seat sees

    def view(self, seat="ada"):
        return panel(self.engine, self.engine.campaign.entities[seat])

    def offers(self, seat="ada"):
        return {row["id"] for row in self.view(seat)["actions"]
                if not row["blocked"] and row["id"] != "end-turn"}

    def blocked(self, name, seat="ada"):
        return next(row["blocked"] for row in self.view(seat)["actions"] if row["id"] == name)

    def balance(self, name, seat="ada"):
        return next(row["current"] for row in self.view(seat)["resources"] if row["id"] == name)

    def zone(self, name, seat="ada"):
        held = self.state().get("zones") or {}
        return held.get(f"{seat}/{name}", held.get(name, []))

    def state(self):
        return self.engine.campaign.procedure_state or {}

    def rolls(self):
        """Every face drawn so far, in order."""
        return [face for dice in self.drawn for face in dice]

    # --- play

    def play(self, name, seat="ada", **extra):
        spec = {"type": "kernel_action", "actor": seat, "action": name,
                "command_id": f"c{len(self.sent)}-{name}", **extra}
        result = host.execute_action(deepcopy(spec), self.engine)
        self.sent.append((spec, result))
        return result

    def answers(self, seat="ada"):
        """The answers this seat is offered for the open decision, by label."""
        return {row["label"]: row["id"] for row in self.view(seat)["actions"]
                if not row["blocked"] and self.state().get("pending")}

    def answer(self, label, seat="ada"):
        return self.play(self.answers(seat)[label], seat)

    def refuse(self, name, seat="ada", **extra):
        """A refusal draws nothing and changes nothing. Returns the reason."""
        saved, rolls = _play_state(self.engine.campaign), len(self.drawn)
        spec = {"type": "kernel_action", "actor": seat, "action": name,
                "command_id": f"no{len(self.sent)}-{name}", **extra}
        with TestCase().assertRaises(EngineError) as caught:
            host.execute_action(spec, self.engine)
        self.engine.table.forget()
        assert _play_state(self.engine.campaign) == saved, "a refusal changed the table"
        assert len(self.drawn) == rolls, "a refusal drew a die"
        return str(caught.exception)

    def reload(self):
        self.engine = host.Engine(self.store.load_campaign(self.key), store=self.store)
        return self

    def proof(self):
        """Reopen, repeat every command, and replay. Nothing may move."""
        before = {seat: self.view(seat) for seat in self.seats()}
        played, drawn = deepcopy(_play_state(self.engine.campaign)), len(self.drawn)
        self.reload()
        assert {seat: self.view(seat) for seat in self.seats()} == before, "a reload changed a view"
        for spec, _ in self.sent:
            again = host.execute_action(deepcopy(spec), self.engine)
            assert again.get("duplicate") is True, again
        assert _play_state(self.engine.campaign) == played, "a repeated command changed the table"
        assert len(self.drawn) == drawn, "a repeated command drew a die"
        replayed = host.replay_playthrough(self.store, self.key)
        assert replayed["ok"], replayed

    def seats(self):
        return [seat for seat in SEATS if seat in self.engine.campaign.entities]


def _play_state(campaign):
    state = deepcopy(campaign.procedure_state or {})
    for key in ("command_log", "force", "seed_state"):
        state.pop(key, None)
    return state


def book(name, procedures, **parts):
    profile = parts.pop("profile", {})
    return {"id": name, "name": name.capitalize(), "family": "blank", "procedures_intent": "replace",
            "procedures": document(procedures, revision=parts.pop("revision", "1"), **parts), **profile}


@contextmanager
def published(authored, *, seed=1, party=None, scene=None):
    """Publish ``authored``, install it, and open a two-seat table."""
    with TemporaryDirectory() as directory, patch.object(
        systems, "OVERLAY_DIR", Path(directory)
    ):
        saved = systems.save_profile(deepcopy(authored))
        compiled = compile_profile(systems.profile_for(authored["id"]))
        assert compiled["ok"], compiled["diagnostics"]
        place = {
            "id": authored["id"] + "-scene", "title": "Table", "ruleset": authored["id"],
            "starting_location": "room", "locations": [{"id": "room", "name": "Room"}],
            "party": party or [{"id": seat, "name": seat.capitalize(), "hp": 10} for seat in SEATS],
            **(scene or {}),
        }
        table = Table(authored, place, seed)
        table.saved = saved
        try:
            yield table
        finally:
            table.store.close()


def refused_publication(authored):
    """The reasons a book cannot be published, or an empty list."""
    with TemporaryDirectory() as directory, patch.object(systems, "OVERLAY_DIR", Path(directory)):
        try:
            systems.save_profile(deepcopy(authored))
        except Exception as error:  # the refusal text is what an author reads
            rows = getattr(error, "diagnostics", None) or [{"message": str(error)}]
            return [str(row.get("message") if isinstance(row, dict) else row) for row in rows] + [str(error)]
        compiled = compile_profile(systems.profile_for(authored["id"]))
        return [] if compiled["ok"] else [str(row["message"]) for row in compiled["diagnostics"]]


def seed_for(*faces, sides=6):
    """The dice that a table opens with."""
    assert all(1 <= face <= sides for face in faces)
    return faces
