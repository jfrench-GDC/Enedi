"""The procedure workbench.

Edits are ordinary steps from the published catalogue. A draft may contain an
unfinished procedure. Try It runs one procedure and the procedures it calls,
through the same host as a live table. A repair is offered and applied only
when the author asks.
"""

from __future__ import annotations

import copy

from . import core_bridge
from .contract import code_for, compile_document, publish
from .procedures import OPS, ProcedureError, _STEP_COMMON, _STEP_KEYS, construct, diagnose, document
from .runtime import Archive, Host

_COMMON = set(_STEP_COMMON)


def _blank(op: str, name: str) -> dict:
    if op not in OPS:
        raise ProcedureError(f"unknown operation {op}")
    step = {"op": op}
    if op == "roll":
        step.update({"as": name, "count": {"lit": 1}, "sides": 20})
    elif op == "set":
        step.update({"name": name, "type": "number", "value": {"lit": 0}})
    elif op == "read":
        step.update({"roll": "roll", "reading": "sum", "as": name})
    elif op == "compare":
        step.update({"as": name, "left": {"lit": 0}, "right": {"lit": 0}})
    elif op == "choice":
        step.update({"as": name, "type": "number", "options": [{"id": "yes", "value": 1}]})
    elif op == "wait":
        step.update({"kind": "reaction", "optional": True})
    elif op == "call":
        step.update({"procedure": "", "max_depth": 4, "inputs": {}})
    elif op == "repeat":
        step.update({"max": 1, "steps": []})
    elif op == "branch":
        step.update({"when": {"lit": True, "type": "boolean"}, "then": [], "else": []})
    elif op == "adjust":
        step.update({"resource": "hope", "amount": {"lit": 1}})
    elif op == "target":
        step.update({"who": "self", "as": name})
    elif op == "end":
        step.update({"outcome": "done"})
    elif "as" in _STEP_KEYS[op]:
        step["as"] = name
    return step


class Workbench:
    def __init__(self, procedures: list, *, revision: str = "draft", ruleset_id: str = "draft",
                 resources=None, tracks=None, zones=None, values=None, cards=None):
        self.ruleset_id = ruleset_id
        self.revision = revision
        self.procedures = copy.deepcopy(procedures)
        self.resources = copy.deepcopy(resources) if resources is not None else None
        self.tracks = copy.deepcopy(tracks) if tracks is not None else None
        self.zones = copy.deepcopy(zones) if zones is not None else None
        self.values = copy.deepcopy(values) if values is not None else None
        self.cards = copy.deepcopy(cards) if cards is not None else None
        self.focus = {"procedure": procedures[0]["id"] if procedures else "", "step": 0}
        self._undo: list[dict] = []

    def document(self) -> dict:
        return document(
            copy.deepcopy(self.procedures), revision=self.revision,
            resources=self.resources, tracks=self.tracks, zones=self.zones,
            values=self.values, cards=self.cards,
        )

    def outline(self, procedure_id: str | None = None) -> list:
        proc = self._procedure(procedure_id or self.focus["procedure"])
        return [_row(step, index) for index, step in enumerate(proc.get("steps") or [])]

    def select(self, procedure_id: str, step: int) -> None:
        self._procedure(procedure_id)
        self.focus = {"procedure": procedure_id, "step": step}

    def set_field(self, key: str, value, *, procedure_id: str | None = None, step: int | None = None) -> None:
        proc_id = procedure_id or self.focus["procedure"]
        index = self.focus["step"] if step is None else step
        current = self._step(proc_id, index)
        allowed = set(_STEP_KEYS[current["op"]])
        if key not in allowed:
            raise ProcedureError(f"unknown field {key}")
        self._remember()
        current[key] = copy.deepcopy(value)
        self.focus = {"procedure": proc_id, "step": index}

    def insert(self, op: str, *, index: int | None = None, procedure_id: str | None = None) -> dict:
        proc = self._procedure(procedure_id or self.focus["procedure"])
        self._remember()
        step = _blank(op, f"{op}-{len(proc['steps']) + 1}")
        at = len(proc["steps"]) if index is None else index
        proc["steps"].insert(at, step)
        self.focus = {"procedure": proc["id"], "step": at}
        return step

    def duplicate(self, index: int | None = None) -> dict:
        proc = self._procedure(self.focus["procedure"])
        at = self.focus["step"] if index is None else index
        self._remember()
        step = copy.deepcopy(proc["steps"][at])
        proc["steps"].insert(at + 1, step)
        self.focus = {"procedure": proc["id"], "step": at + 1}
        return step

    def move(self, fro: int, to: int, *, procedure_id: str | None = None) -> None:
        proc = self._procedure(procedure_id or self.focus["procedure"])
        self._remember()
        step = proc["steps"].pop(fro)
        proc["steps"].insert(to, step)
        self.focus = {"procedure": proc["id"], "step": to}

    def wrap_branch(self, index: int | None = None) -> None:
        proc = self._procedure(self.focus["procedure"])
        at = self.focus["step"] if index is None else index
        self._remember()
        step = proc["steps"].pop(at)
        proc["steps"].insert(at, {
            "op": "branch",
            "when": {"lit": True, "type": "boolean"},
            "then": [step],
            "else": [],
        })
        self.focus = {"procedure": proc["id"], "step": at}

    def extract(self, start: int, end: int, new_id: str, label: str) -> None:
        """Lift steps into a new procedure and leave a call in their place."""
        proc = self._procedure(self.focus["procedure"])
        if any(row["id"] == new_id for row in self.procedures):
            raise ProcedureError("a procedure name is used twice")
        self._remember()
        taken = proc["steps"][start:end]
        del proc["steps"][start:end]
        self.procedures.append(construct(new_id, label, copy.deepcopy(taken)))
        proc["steps"].insert(start, {"op": "call", "procedure": new_id, "max_depth": 4})
        self.focus = {"procedure": proc["id"], "step": start}

    def rename(self, procedure_id: str, label: str) -> None:
        """A new label. Calls keep the id."""
        self._remember()
        self._procedure(procedure_id)["label"] = label

    def undo(self) -> None:
        if not self._undo:
            return
        saved = self._undo.pop()
        self.procedures = saved["procedures"]
        self.focus = saved["focus"]

    def issues(self) -> list:
        """Diagnostics for the whole draft. Nothing here changes the document."""
        before = copy.deepcopy(self.procedures)
        found = []
        for row in diagnose(self.document()):
            item = dict(row)
            item["code"] = code_for(row)
            item["repair"] = _repair(row)
            found.append(item)
        if self.procedures != before:
            raise ProcedureError("a diagnostic must not change the draft")
        return found

    def apply_repair(self, issue: dict) -> None:
        repair = issue.get("repair")
        if not repair:
            return
        self.set_field(repair["key"], repair["value"], procedure_id=repair["procedure"], step=repair["step"])

    def closure(self, procedure_id: str) -> dict:
        """The procedure and the ones it calls, without the rest of the draft."""
        wanted = []
        seen = set()

        def walk(pid: str) -> None:
            if pid in seen:
                return
            seen.add(pid)
            proc = self._procedure(pid)
            wanted.append(copy.deepcopy(proc))
            for step in proc.get("steps") or []:
                _calls(step, walk)

        walk(procedure_id)
        return document(
            wanted, revision=self.revision,
            resources=self.resources, tracks=self.tracks, zones=self.zones,
            values=self.values, cards=self.cards,
        )

    def can_try(self, procedure_id: str) -> bool:
        return compile_document(self.closure(procedure_id)).get("ok", False)

    def try_it(self, archive: Archive, command: dict, *, campaign_id: str | None = None) -> dict:
        """Run the selected procedure on the table host. The case is the command."""
        procedure_id = command.get("procedure") or self.focus["procedure"]
        closed = self.closure(procedure_id)
        # Try It exposes only the selected root in its isolated closure.
        if any("player_action" in row for row in closed["procedures"]):
            for row in closed["procedures"]:
                row["player_action"] = row["id"] == procedure_id
        compiled = compile_document(closed)
        if not compiled.get("ok"):
            return {"ok": False, "diagnostics": compiled["diagnostics"]}
        published = publish(closed, ruleset_id=self.ruleset_id)
        host = Host(
            archive, published, campaign_id=campaign_id or self.ruleset_id,
            executor=core_bridge.for_new_campaign(),
        )
        command = dict(command)
        command.setdefault("kind", "start")
        command.setdefault("procedure", procedure_id)
        command.setdefault("command_id", "try-1")
        return {"ok": True, "digest": published["digest"], "result": host.command(command), "host": host}

    def to_dict(self) -> dict:
        saved = {
            "ruleset_id": self.ruleset_id,
            "revision": self.revision,
            "procedures": copy.deepcopy(self.procedures),
            "focus": dict(self.focus),
        }
        if self.resources is not None:
            saved["resources"] = copy.deepcopy(self.resources)
        if self.tracks is not None:
            saved["tracks"] = copy.deepcopy(self.tracks)
        if self.zones is not None:
            saved["zones"] = copy.deepcopy(self.zones)
        return saved

    @classmethod
    def from_dict(cls, data: dict) -> "Workbench":
        bench = cls(
            data["procedures"], revision=data.get("revision", "draft"),
            ruleset_id=data.get("ruleset_id", "draft"),
            resources=data.get("resources"), tracks=data.get("tracks"), zones=data.get("zones"),
        )
        bench.focus = dict(data.get("focus") or bench.focus)
        return bench

    def _remember(self) -> None:
        self._undo.append({
            "procedures": copy.deepcopy(self.procedures),
            "focus": dict(self.focus),
        })

    def _procedure(self, procedure_id: str) -> dict:
        for proc in self.procedures:
            if proc["id"] == procedure_id:
                return proc
        raise ProcedureError(f"missing reference {procedure_id}")

    def _step(self, procedure_id: str, index: int) -> dict:
        steps = self._procedure(procedure_id).get("steps") or []
        if index < 0 or index >= len(steps):
            raise ProcedureError("missing reference step")
        return steps[index]


def _row(step: dict, index: int) -> dict:
    return {"step": index, "op": step.get("op"), "label": step.get("label") or step.get("as") or step.get("name") or step.get("op")}


def _calls(step: dict, walk) -> None:
    if not isinstance(step, dict):
        return
    if step.get("op") == "call" and step.get("procedure"):
        walk(step["procedure"])
    for key in ("steps", "then", "else"):
        for child in step.get(key) or []:
            _calls(child, walk)


def _repair(diagnostic: dict) -> dict | None:
    message = str(diagnostic.get("message") or "")
    if "missing reference" not in message:
        return None
    parts = str(diagnostic.get("path") or "").split(".")
    if "steps" not in parts:
        return None
    try:
        step = int(parts[parts.index("steps") + 1])
    except (ValueError, IndexError):
        return None
    procedure = parts[1] if len(parts) > 1 else ""
    if procedure == "steps":
        return None
    return {"procedure": procedure, "step": step, "key": "value", "value": {"lit": 0}}
