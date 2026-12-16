"""Play a published blank-book plan on the procedure host.

Catalog games keep their own runtime. A campaign opened from a complete book
pins the plan digest. Later edits to the book do not move that pin. Try It and
the table both start from the published document.
"""

from __future__ import annotations

import json
import tempfile
from pathlib import Path

from . import core_bridge
from .contract import executable_document, publish
from .examples import ArchiveTable, restore_document
from .paper_rule import search_document
from .procedures import ProcedureError, construct, document
from .runtime import Archive, Host

# Decisions the catalog campaign still executes in native code. A rebuilt book
# does not call these. They stay so an unchanged Dicebound campaign keeps the
# runtime that created it.
NATIVE_STILL = (
    "catalog dicebound resolves as a built-in engine",
    "Engine.look still reveals for a catalog campaign",
    "Engine.examine still opens a catalog Slipway barrel",
)


def procedure_pin(ruleset_id: str) -> dict | None:
    """The digest a new campaign must remember.

    The pin is the stored procedure document. Book prose is not compiled
    into a replacement. A book with no stored procedure has no pin.
    """
    from .systems import profile_for

    profile = profile_for(ruleset_id, book=True)
    if profile.get("runtime_status") != "procedures":
        return None
    body = profile.get("procedures")
    if not isinstance(body, dict) or not body.get("procedures"):
        return None
    published = publish(body, ruleset_id=ruleset_id)
    return {
        "kind": "procedures",
        "digest": published["digest"],
        "catalogue": published["plan"]["catalogue_digest"],
        "revision": published.get("revision"),
        "ruleset": ruleset_id,
    }


def open_host(body: dict, *, ruleset_id: str, campaign_id: str) -> tuple[Host, dict]:
    """Publish ``body`` and pin a campaign to that digest."""
    published = publish(body, ruleset_id=ruleset_id)
    directory = tempfile.TemporaryDirectory()
    host = Host(
        Archive(str(Path(directory.name) / "play.sqlite")), published, campaign_id=campaign_id,
        executor=core_bridge.for_new_campaign(),
    )
    host._directory = directory
    pin = {
        "kind": "procedures",
        "digest": published["digest"],
        "catalogue": published["plan"]["catalogue_digest"],
        "revision": published.get("revision"),
        "ruleset": ruleset_id,
    }
    return host, pin


def _band_steps(partial: int = 3) -> list:
    return [
        {"op": "set", "name": "margin", "type": "number", "value": {
            "calc": "sub", "of": [{"ref": "total"}, {"ref": "dc"}],
        }},
        {"op": "set", "name": "full", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}],
        }},
        {"op": "set", "name": "close", "type": "boolean", "value": {
            "calc": "gte", "of": [{"ref": "margin"}, {"lit": -int(partial)}],
        }},
        {"op": "branch", "when": {"ref": "full"}, "then": [
            {"op": "set", "name": "band", "type": "number", "value": {"lit": 2}},
        ], "else": [
            {"op": "branch", "when": {"ref": "close"}, "then": [
                {"op": "set", "name": "band", "type": "number", "value": {"lit": 1}},
            ], "else": [
                {"op": "set", "name": "band", "type": "number", "value": {"lit": 0}},
            ]},
        ]},
    ]


def look_document(dc: int, *, partial: int = 3) -> dict:
    """Look harder. The difficulty is a literal in this procedure, not a family gate."""
    look = construct(
        "look", "Look harder",
        cost=[{"resource": "vision", "amount": 1}],
        inputs=[{"name": "proficiency", "type": "number"}],
        outputs=[
            {"name": "total", "type": "number"},
            {"name": "margin", "type": "number"},
            {"name": "band", "type": "number"},
        ],
        steps=[
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "input.proficiency"},
                ],
            }},
            {"op": "set", "name": "dc", "type": "number", "value": {"lit": int(dc)}},
            *_band_steps(partial),
        ],
    )
    notice = construct(
        "notice", "Notice",
        outputs=[{"name": "dc", "type": "number"}],
        steps=[
            {"op": "set", "name": "dc", "type": "number", "value": {"lit": 12}},
        ],
    )
    return document(
        [look, notice],
        revision="cp-01",
        resources=[{"id": "vision", "label": "Vision", "min": 0, "max": 9, "initial": 1, "owner": "personal"}],
    )


class LookTable:
    """Charles looks, the host spends, and discovery follows the authored band."""

    def __init__(self, dc: int = 12):
        self.features = ["F1", "F2"]
        self.seen: list[str] = []
        self.face_points = 0
        self.applied: set[str] = set()
        self.host, self.pin = open_host(look_document(dc), ruleset_id="look", campaign_id="cp01")
        self.dc = int(dc)

    def vision(self) -> int:
        current = self.host.archive.session("cp01")
        if current is None:
            return 1
        values = (current.get("session") or {}).get("values") or {}
        return int(values.get('["charles", "vision"]', 1))

    def offered(self) -> list[str]:
        actions = ["look"] if self.vision() else []
        if "F2" in self.seen:
            actions.append("inspect")
        return actions

    def look(self, command_id: str = "look") -> dict:
        result = self.host.command({
            "command_id": command_id,
            "kind": "start",
            "procedure": "look",
            "seat": "charles",
            "inputs": {"proficiency": 2},
            "force": {"die": [10]},
        })
        if command_id not in self.applied and result.get("status") == "completed":
            self.applied.add(command_id)
            band = int(result.get("outputs", {}).get("band") or 0)
            if band == 2:
                self.seen = list(self.features)
                self.face_points += 1
            elif band == 1:
                self.seen = ["F1"]
        return result

    def inspect(self, feature: str, command_id: str = "inspect") -> dict:
        if feature not in self.seen:
            raise ProcedureError("not offered")
        return {"feature": feature, "seen": True, "command_id": command_id}

    def notice(self, command_id: str = "notice") -> dict:
        return self.host.command({
            "command_id": command_id,
            "kind": "start",
            "procedure": "notice",
            "seat": "charles",
        })


def search_book() -> dict:
    """The page 109 search as book entries. Prose is not the procedure."""
    body = search_document()
    procedure = body["procedures"][0]
    return {
        "sheet": [
            {
                "id": "light", "kind": "stats", "title": "Light",
                "fields": [{
                    "name": "Light", "type": "number", "owner": "personal",
                    "default": 1, "min": 0, "max": 6, "readers": [],
                }],
            },
            {
                "id": "insight", "kind": "stats", "title": "Insight",
                "fields": [{
                    "name": "Insight", "type": "number", "owner": "personal",
                    "default": 1, "min": 0, "max": 6, "readers": [],
                }],
            },
            {
                "id": "clue", "kind": "stats", "title": "Clue",
                "fields": [{
                    "name": "Clue", "type": "number", "owner": "personal",
                    "default": 0, "min": 0, "max": 99, "readers": [],
                }],
            },
        ],
        "play": [{
            "id": "search", "kind": "rule", "title": "Search",
            "text": "Spend one Light to search a room.",
            "procedure": {
                "steps": procedure["steps"],
                "inputs": procedure.get("inputs"),
                "outputs": procedure.get("outputs"),
                "cost": procedure.get("cost"),
            },
        }],
    }


def restore_book() -> dict:
    """Restore as one book rule. The procedure bytes are the host's Restore."""
    procedure = restore_document()["procedures"][0]
    return {
        "sheet": [
            _stat("actions", "Actions", 2),
            _stat("fragments", "Fragments", 0),
            {
                "id": "supply", "kind": "stats", "title": "Supply",
                "fields": [{
                    "name": "Supply", "type": "number", "owner": "shared",
                    "default": 2, "min": 0, "max": 9, "readers": [],
                }],
            },
            _stat("prism", "Prism", 1),
        ],
        "play": [{
            "id": "restore", "kind": "rule", "title": "Restore",
            "text": "Meet the room's noise.",
            "procedure": {
                "steps": procedure["steps"],
                "inputs": procedure.get("inputs"),
                "outputs": procedure.get("outputs"),
                "cost": procedure.get("cost"),
            },
        }],
    }


def procedure_bytes(body: dict, procedure_id: str) -> str:
    cleaned = executable_document(body)
    rows = [row for row in cleaned.get("procedures") or [] if row.get("id") == procedure_id]
    return json.dumps(rows, sort_keys=True, separators=(",", ":"))


def dicebound_book() -> dict:
    """The seven table procedures, entered as rules. Not a catalog fork."""
    def rule(proc_id: str, title: str, steps: list, **procedure) -> dict:
        return {
            "id": proc_id, "kind": "rule", "title": title, "text": title,
            "procedure": {"steps": steps, **procedure},
        }

    band = _band_steps(3)
    return {
        "sheet": [
            _stat("reaction", "Reaction", 1),
            _stat("sanity", "Sanity", 10),
        ],
        "play": [
            rule("open_pool", "Open the pool", [
                {"op": "adjust", "resource": "reaction", "set": {"ref": "input.allowance"}},
                {"op": "set", "name": "allowance", "type": "number", "value": {"ref": "input.allowance"}},
            ], inputs=[{"name": "allowance", "type": "number"}],
               outputs=[{"name": "allowance", "type": "number"}]),
            rule("check", "Check", [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
                {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "sum"}},
                {"op": "set", "name": "dc", "type": "number", "value": {"lit": 12}},
                *band,
            ], outputs=[
                {"name": "total", "type": "number"},
                {"name": "margin", "type": "number"},
                {"name": "band", "type": "number"},
            ]),
            rule("gate", "Gate", [
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
                {"op": "set", "name": "total", "type": "number", "value": {
                    "calc": "add", "of": [{"read": "die", "reading": "sum"}, {"ref": "input.proficiency"}],
                }},
                {"op": "set", "name": "dc", "type": "number", "value": {"ref": "input.dc"}},
                *band,
            ], inputs=[
                {"name": "proficiency", "type": "number"},
                {"name": "dc", "type": "number"},
            ], outputs=[
                {"name": "total", "type": "number"},
                {"name": "margin", "type": "number"},
                {"name": "band", "type": "number"},
            ]),
            rule("attack", "Attack", [
                {"op": "set", "name": "damage", "type": "number", "value": {"lit": 2}},
            ], outputs=[{"name": "damage", "type": "number"}]),
            rule("boss_attack", "Boss attack", [
                {"op": "set", "name": "damage", "type": "number", "value": {"lit": 3}},
            ], outputs=[{"name": "damage", "type": "number"}]),
            rule("counter", "Counter", [
                {"op": "adjust", "resource": "reaction", "amount": {"lit": -1}},
                {"op": "set", "name": "answered", "type": "number", "value": {"lit": 1}},
            ], outputs=[{"name": "answered", "type": "number"}]),
            rule("sanity_toll", "Sanity toll", [
                {"op": "adjust", "resource": "sanity", "amount": {"lit": -1}},
                {"op": "set", "name": "sanity", "type": "number", "value": {"ref": "resource.sanity"}},
            ], outputs=[{"name": "sanity", "type": "number"}]),
        ],
    }


def _stat(ident: str, name: str, default: int) -> dict:
    return {
        "id": ident, "kind": "stats", "title": name,
        "fields": [{
            "name": name, "type": "number", "owner": "personal",
            "default": default, "min": 0, "max": 20, "readers": [],
        }],
    }


class DockTable:
    """A published Slipway. The host permits only the bundles the book grants."""

    def __init__(self, *, heat: bool = False, wedge: bool = True, lantern: bool = False):
        self.wedge = wedge
        self.lantern = lantern
        self.sealed = True
        self.chart = False
        self.paid: set[str] = set()
        self.host, self.pin = open_host(dock_document(heat=heat), ruleset_id="slipway", campaign_id="dock")

    def pry(self, command_id: str = "pry", face: int = 12) -> dict:
        if not self.wedge:
            raise ProcedureError("not offered")
        return self._route("pry", command_id, seat="alice", face=face)

    def heat(self, dc: int, command_id: str = "heat", face: int = 12) -> dict:
        if not self.lantern:
            raise ProcedureError("not offered")
        if int(dc) < 12 or int(dc) > 14:
            raise ProcedureError("not offered")
        return self._route("heat", command_id, seat="alice", inputs={"dc": int(dc)}, face=face)

    def reveal_chart(self, command_id: str = "chart") -> dict:
        if not self.chart:
            raise ProcedureError("not offered")
        return {"chart": True, "command_id": command_id}

    def _route(self, procedure: str, command_id: str, *, seat: str, inputs: dict | None = None, face: int = 12) -> dict:
        result = self.host.command({
            "command_id": command_id,
            "kind": "start",
            "procedure": procedure,
            "seat": seat,
            "inputs": inputs or {},
            "force": {"die": [int(face)]},
        })
        if command_id not in self.paid and result.get("status") == "completed":
            self.paid.add(command_id)
            if int(result.get("outputs", {}).get("band") or 0) == 2:
                self.sealed = False
        return result


def dock_document(*, heat: bool) -> dict:
    pry = construct(
        "pry", "Pry",
        cost=[{"resource": "brawn", "amount": 1}],
        outputs=[{"name": "band", "type": "number"}, {"name": "lift", "type": "number"}],
        steps=[
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "sum"}},
            {"op": "set", "name": "dc", "type": "number", "value": {"lit": 12}},
            *_band_steps(3),
            {"op": "set", "name": "lift", "type": "number", "value": {"ref": "band"}},
        ],
    )
    procedures = [pry]
    if heat:
        procedures.append(construct(
            "heat", "Heat",
            cost=[{"resource": "finesse", "amount": 1}],
            inputs=[{"name": "dc", "type": "number"}],
            outputs=[{"name": "band", "type": "number"}],
            steps=[
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum"},
                {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "sum"}},
                {"op": "set", "name": "dc", "type": "number", "value": {"ref": "input.dc"}},
                *_band_steps(3),
            ],
        ))
    return document(
        procedures,
        revision="gm-01",
        resources=[
            {"id": "brawn", "label": "Brawn", "min": 0, "max": 9, "initial": 1, "owner": "personal"},
            {"id": "finesse", "label": "Finesse", "min": 0, "max": 9, "initial": 1, "owner": "personal"},
        ],
    )


def deck_book(*, cost: int) -> dict:
    return {
        "sheet": [_stat("coin", "Coin", 2)],
        "play": [{
            "id": "buy", "kind": "rule", "title": "Buy",
            "text": "Pay the market and take the card.",
            "zones": [
                {"id": "deck", "initial": [{"id": "c1"}, {"id": "c2"}]},
                {"id": "discard", "initial": []},
                {"id": "market", "initial": [{"id": "m1"}]},
                {"id": "hand", "initial": []},
            ],
            "procedure": {
                "cost": [{"resource": "coin", "amount": int(cost)}],
                "outputs": [{"name": "bought", "type": "number"}],
                "steps": [
                    {"op": "move", "card": "m1", "from": "market", "to": "hand"},
                    {"op": "draw", "from": "deck", "to": "hand", "count": 1, "reshuffle_from": "discard"},
                    {"op": "set", "name": "bought", "type": "number", "value": {"lit": 1}},
                ],
            },
        }],
    }


def try_sample(body: dict, procedure: str, inputs: dict | None = None, force: dict | None = None) -> dict:
    """One procedure, fixed inputs. The same document a live table would pin."""
    from .procedures import run
    return run(body, procedure, inputs or {}, force=force, actor="author")


def report(name: str) -> str:
    """One proof, in the words the Studio page shows."""
    from . import book_plan
    if name == "search":
        from .procedures import branch_from, run
        paused = run(search_document(), "search", {"insight": 1}, force={"die": [3]})
        tied = branch_from(paused, {"value": 4})
        missed = branch_from(paused, {"value": 5})
        return (
            f"Search. Light spent {paused['spent']}. Total {paused['session']['frames'][0]['locals']['total']}. "
            f"GM 4 awards {tied['outputs']['clues']} clue. GM 5 awards {missed['outputs']['clues']}."
        )
    if name == "restore":
        quiet = ArchiveTable(noise=6)
        loud = ArchiveTable(noise=9)
        same = quiet.digest == loud.digest
        quiet.accept(["N1"], ["C1"], ["H1", "R1"])
        done = quiet.answer("focus")
        return (
            f"Restore. Two rooms share the procedure: {same}. "
            f"Mara actions {quiet.mara['actions']}. Ivo actions {quiet.ivo['actions']}. "
            f"Passed {done['outputs']['passed']}. Fragments {quiet.mara['fragments']}."
        )
    if name == "look-12":
        table = LookTable(12)
        done = table.look()
        return (
            f"Look 12. Total {done['outputs']['total']}. Margin {done['outputs']['margin']}. "
            f"Band {done['outputs']['band']}. Seen {', '.join(table.seen)}. "
            f"Face points {table.face_points}. Vision {table.vision()}."
        )
    if name == "look-15":
        table = LookTable(15)
        done = table.look("partial")
        offered = "inspect" in table.offered()
        return (
            f"Look 15. Total {done['outputs']['total']}. Margin {done['outputs']['margin']}. "
            f"Band {done['outputs']['band']}. Seen {', '.join(table.seen)}. "
            f"Face points {table.face_points}. Inspect offered {offered}."
        )
    if name == "gate":
        plan = book_plan.compile(dicebound_book())
        full = try_sample(plan["document"], "gate", {"proficiency": 2, "dc": 12}, {"die": [10]})
        partial = try_sample(plan["document"], "gate", {"proficiency": 2, "dc": 15}, {"die": [10]})
        return (
            f"Dicebound gate, compiled from a book. "
            f"Difficulty 12 band {full['outputs']['band']}. "
            f"Difficulty 15 band {partial['outputs']['band']}."
        )
    if name == "deck":
        cheap = try_sample(book_plan.compile(deck_book(cost=2))["document"], "buy")
        try:
            dear = try_sample(book_plan.compile(deck_book(cost=3))["document"], "buy")
            dear_status = dear["status"]
        except ProcedureError as error:
            dear_status = str(error)
        return (
            f"Deck. Cost 2 status {cheap['status']}. Cost 3 status {dear_status}."
        )
    if name == "dock":
        dock = DockTable(wedge=True, lantern=True, heat=True)
        opened = dock.pry()
        return (
            f"Slipway. Pry band {opened['outputs']['band']}. Sealed {dock.sealed}. "
            f"Paid {len(dock.paid)}."
        )
    if name == "notice":
        table = LookTable(15)
        noticed = table.notice()
        return f"Notice stays at difficulty {noticed['outputs']['dc']}."
    raise SystemExit(f"unknown blank-book proof {name}")


def report_all() -> str:
    names = ("search", "restore", "look-12", "look-15", "notice", "gate", "deck", "dock")
    return "\n".join(report(name) for name in names)


def main() -> None:
    import sys
    which = sys.argv[1] if len(sys.argv) > 1 else "all"
    print(report_all() if which == "all" else report(which))


if __name__ == "__main__":
    main()
