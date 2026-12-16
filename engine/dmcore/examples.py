"""Worked examples.

The Tidal Archive is one Restore procedure. Scenario bindings, including what
Hush means, sit outside that document. The v1 pair and gap are the small
baseline the plan store already runs.
"""

from __future__ import annotations

import copy
import tempfile
from pathlib import Path

from . import core_bridge
from .contract import executable_document, publish, scenario_record
from .procedures import ProcedureError, construct, document
from .runtime import Archive, Host


def restore_document() -> dict:
    """Attention, contributed symbols, tokens, then one optional Prism."""
    restore = construct(
        "restore", "Restore",
        [
            {"op": "set", "name": "provisional", "type": "number", "value": {
                "calc": "add", "of": [
                    {"ref": "input.attention"},
                    {"ref": "input.symbols"},
                    {"ref": "input.tokens"},
                ],
            }},
            {"op": "choice", "as": "focus", "type": "number", "prompt": "Prism", "options": [
                {"id": "pass", "value": 0},
                {"id": "focus", "value": 1},
            ]},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [{"ref": "provisional"}, {"ref": "focus"}],
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"}, "right": {"ref": "input.noise"}},
            {"op": "set", "name": "passed", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
            }},
            {"op": "branch", "when": {"ref": "passed"}, "then": [
                {"op": "adjust", "resource": "supply", "amount": {"lit": -1}},
                {"op": "adjust", "resource": "fragments", "amount": {"lit": 1}},
            ]},
            {"op": "branch", "when": {"calc": "gt", "of": [{"ref": "focus"}, {"lit": 0}]}, "then": [
                {"op": "adjust", "resource": "prism", "amount": {"lit": -1}},
            ]},
        ],
        inputs=[
            {"name": "attention", "type": "number"},
            {"name": "noise", "type": "number"},
            {"name": "symbols", "type": "number"},
            {"name": "tokens", "type": "number"},
        ],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "passed", "type": "boolean"},
        ],
        cost=[{"resource": "actions", "amount": 1}],
    )
    # TA-01: the active archivist starts Restore. Saying so on the procedure keeps
    # its bytes the same whether a book, a room or this fixture publishes it.
    restore["player_action"] = True
    return document(
        [restore],
        revision="ta-01",
        resources=[
            {"id": "actions", "label": "Actions", "min": 0, "max": 2, "initial": 2, "owner": "personal"},
            {"id": "fragments", "label": "Fragments", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
            {"id": "supply", "label": "Room fragments", "min": 0, "max": 9, "initial": 2, "owner": "shared"},
            {"id": "prism", "label": "Prism", "min": 0, "max": 1, "initial": 1, "owner": "personal"},
        ],
    )


CARDS = {
    "N1": {"id": "N1", "owner": "mara", "icons": ["focus"]},
    "C1": {"id": "C1", "owner": "ivo", "icons": ["focus", "wild"]},
    "M1": {"id": "M1", "owner": "ivo", "icons": ["travel"]},
}
TOKENS = {"H1": "hush", "R1": "ripple", "Z1": "zero", "G1": "plus"}
BINDINGS = {
    "hush": {"value": -2, "again": True},
    "ripple": {"value": 2, "again": False},
    "zero": {"value": 0, "again": False},
    "plus": {"value": 1, "again": False},
}
DRAW_LIMIT = 4


def icon_count(card_id: str) -> int:
    """Matching and wild icons. A travel icon does not contribute."""
    return sum(1 for icon in CARDS[card_id]["icons"] if icon in ("focus", "wild"))


class ArchiveTable:
    """Mara and Ivo at the Listening Room. Restore is pinned, not copied per room."""

    def __init__(self, *, noise: int = 6, ivo_here: bool = True, bindings: dict | None = None,
                 prism: bool = True):
        self.doc = restore_document()
        self.procedure = executable_document(self.doc)
        self.bindings = copy.deepcopy(bindings or BINDINGS)
        published = publish(self.doc, ruleset_id="tidal")
        self.digest = published["digest"]
        self.scenario = scenario_record("listening", ruleset_digest=self.digest, bindings=self.bindings)
        self.mara = {"attention": 2, "actions": 2, "fragments": 0, "hand": ["N1"], "discard": [], "place": "listening"}
        self.ivo = {
            "actions": 2, "hand": ["C1", "M1"], "discard": [],
            "place": "listening" if ivo_here else "stacks",
        }
        self.room = {"noise": int(noise), "fragments": 2}
        self.bag = ["H1", "R1", "Z1", "G1"]
        self.held: list[str] = []
        self.staged: list[str] = []
        self.draws = 0
        self.prism = {"equipped": bool(prism), "ready": bool(prism)}
        self.applied: set[str] = set()
        self._dir = tempfile.TemporaryDirectory()
        self.host = Host(
            Archive(str(Path(self._dir.name) / "tidal.sqlite")),
            published, campaign_id="listening",
            executor=core_bridge.for_new_campaign(),
        )

    def exclusion(self, who: str) -> list:
        """Why a card in this seat's hand cannot be staged. The other seat does not see it."""
        hand = self.mara["hand"] if who == "mara" else self.ivo["hand"] if who == "ivo" else []
        rows = []
        for card_id in hand:
            if icon_count(card_id) == 0:
                rows.append({"card": card_id, "reason": "no matching icon"})
        return rows

    def view(self, who: str) -> dict:
        shown = {
            "noise": self.room["noise"],
            "fragments": self.room["fragments"] + self.mara["fragments"],
            "bag": len(self.bag),
            "prompt": self.host.archive.session("listening") is not None
            and str(self.host.archive.session("listening")["phase"]).startswith("waiting"),
        }
        if who in ("mara", "ivo", "gm"):
            shown["exclusions"] = self.exclusion(who) if who != "gm" else (
                self.exclusion("mara") + self.exclusion("ivo")
            )
        if who == "gm":
            shown["order"] = list(self.bag)
        return shown

    def accept(self, mara_cards: list, ivo_cards: list, order: list) -> dict:
        """Pay one action, stage cards, draw the forced tokens, and open Restore."""
        if self.mara["actions"] < 1 or self.room["fragments"] < 1 or self.mara["place"] != "listening":
            raise ProcedureError("UNAFFORDABLE")
        if ivo_cards and self.ivo["place"] != "listening":
            raise ProcedureError("INVALID_TARGET")
        if len(ivo_cards) > 1:
            raise ProcedureError("INVALID_TARGET")
        chosen = list(mara_cards) + list(ivo_cards)
        for card_id in chosen:
            if icon_count(card_id) < 1:
                raise ProcedureError("INVALID_TARGET")
            owner = self.mara if CARDS[card_id]["owner"] == "mara" else self.ivo
            if card_id not in owner["hand"]:
                raise ProcedureError("INVALID_TARGET")
        symbols = 0
        for card_id in chosen:
            owner = self.mara if CARDS[card_id]["owner"] == "mara" else self.ivo
            owner["hand"].remove(card_id)
            self.staged.append(card_id)
            symbols += icon_count(card_id)
        tokens, held = _draw(self.bag, order, self.bindings)
        self.bag = [token for token in self.bag if token not in held]
        self.held = held
        self.draws = len(held)
        opened = self.host.command({
            "command_id": "open",
            "kind": "start",
            "procedure": "restore",
            "seat": "mara",
            "inputs": {
                "attention": self.mara["attention"],
                "noise": self.room["noise"],
                "symbols": symbols,
                "tokens": tokens,
            },
        })
        self._sync()
        return opened

    def answer(self, option: str, command_id: str = "prism") -> dict:
        if command_id not in self.applied and option == "focus" and not (
            self.prism["equipped"] and self.prism["ready"]
        ):
            raise ProcedureError("the prism is not ready")
        result = self.host.command({
            "command_id": command_id,
            "kind": "answer",
            "seat": "mara",
            "choice": {"option": option},
        })
        if command_id not in self.applied and result.get("status") == "completed":
            self.applied.add(command_id)
            self._finish(option, result)
        self._sync()
        return result

    def _pools(self) -> dict:
        current = self.host.archive.session("listening")
        if current is None:
            return {}
        return (current.get("session") or {}).get("values") or {}

    def _sync(self) -> None:
        values = self._pools()
        if not values:
            return
        self.mara["actions"] = int(values.get('["mara", "actions"]', self.mara["actions"]))
        self.mara["fragments"] = int(values.get('["mara", "fragments"]', self.mara["fragments"]))
        self.room["fragments"] = int(values.get('["shared", "supply"]', self.room["fragments"]))
        self.prism["ready"] = int(values.get('["mara", "prism"]', 1 if self.prism["ready"] else 0)) > 0

    def _finish(self, option: str, result: dict) -> None:
        for card_id in self.staged:
            owner = self.mara if CARDS[card_id]["owner"] == "mara" else self.ivo
            owner["discard"].append(card_id)
        self.staged = []
        self.bag.extend(self.held)
        self.held = []


def _draw(bag: list, order: list, bindings: dict) -> tuple[int, list]:
    """Draw without replacement. One symbol requests at most one further draw."""
    total = 0
    held = []
    again = True
    cursor = 0
    while again and len(held) < DRAW_LIMIT and cursor < len(order):
        token = order[cursor]
        cursor += 1
        if token not in bag or token in held:
            break
        face = TOKENS[token]
        binding = bindings[face]
        total += int(binding["value"])
        held.append(token)
        again = bool(binding["again"])
    return total, held
