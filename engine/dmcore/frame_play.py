"""Transport for the versioned Rust Frame program on seated catalogue tables."""
from __future__ import annotations

import json
import re
from pathlib import Path

from . import core_bridge
from .procedures import ProcedureError


def project(**request):
    resolve = getattr(core_bridge._core(), "project_frame", None)
    if not callable(resolve):
        raise ProcedureError("EXECUTOR_UNAVAILABLE: rebuild the core for Frame play")
    return core_bridge._call(resolve, json.dumps(request, allow_nan=False))


def catalogue_program(binding, kernels):
    """Translate the existing Relay protocol config without deciding any move."""
    if not isinstance(binding, str) or not re.fullmatch(r"[a-z][a-z0-9_-]*", binding):
        raise ValueError("Invalid Frame program reference")
    program = json.loads((Path(__file__).with_name("checks") / f"{binding}.json").read_text(
        encoding="utf-8"))
    if kernels is not None:
        protocol = kernels.get("protocol")
        if not isinstance(protocol, dict):
            raise ValueError("Frame program needs a declared protocol")
        by_id = {move["id"]: move for move in program["moves"]}
        by_op = {move["op"]: move for move in program["moves"]}
        bound = []
        for row in protocol["moves"]:
            if "op" in row:
                template = by_op.get(row["op"])
                op = row["op"]
            else:
                template = by_id.get(row["id"])
                op = None if template is None else template["op"]
            if template is None or op is None:
                raise ValueError(f"Frame program has no operation for move {row['id']!r}")
            bound.append({
                **template,
                "id": row["id"],
                "op": op,
                "cost": row["cost"]["Attention"],
                "discounts": row.get("discounts", {}),
            })
        program.update(
            scenario_drift=False, ordered_batch=True, **protocol["win"], **protocol["lose"],
            moves=bound,
        )
    project(type="validate", program=program)
    return program


_LEGACY_OPS = {
    "cite": "add_cites",
    "challenge": "open_challenge",
    "revise": "amend_warrant",
    "propose": "insert_warrant",
    "retrieve": "reveal_fact",
    "seal": "seal_frame",
    "pass": "wait",
}


def move_bindings(engine):
    """Pinned Frame ids and ops, or the shipped ids on an unpinned Python table."""
    if getattr(engine, "_frame_pinned", False) and engine._frame_program:
        return [(row["id"], row["op"]) for row in engine._frame_program["moves"]]
    from .engines.quorum import MOVES

    return [(move, _LEGACY_OPS[move]) for move in MOVES]


def snapshot(engine):
    meta = engine._quorum_meta()
    if meta is None or meta.kind != "meta":
        from .engine import EngineError

        raise EngineError("Quorum state is missing — start a Quorum scenario")
    return {
        "program": engine._frame_program,
        "state": meta.data,
        "party": {
            member.id: {"name": member.name, "sheet": member.data}
            for member in engine.campaign.entities.values() if member.kind == "pc"
        },
    }


def move(engine, entity, verb, inputs):
    """Apply one Rust report; transport dice with the existing Retrieve pause."""
    from .engine import EngineError, RollParked

    before = snapshot(engine)
    apply = getattr(core_bridge._core(), "apply_command", None)
    if not callable(apply):
        raise ProcedureError("EXECUTOR_UNAVAILABLE: rebuild the core for Frame play")
    before["check"] = engine._check_spec
    wire = json.dumps(before, allow_nan=False)
    command = {
        "schema": core_bridge.COMMAND_SCHEMA, "type": "frame_move", "actor": entity.id, "move": verb,
        "inputs": {key: inputs[key] for key in (
            "text", "warrant", "warrant_id", "id", "replace", "cites", "gap", "strike", "drop",
        ) if key in inputs},
    }
    resume = engine._resume_check
    faces = list(resume.get("faces") or []) if isinstance(resume, dict) else []
    if faces:
        command["faces"] = faces
    try:
        for _ in range(101):
            report = core_bridge._call(apply, wire, json.dumps(command, allow_nan=False))
            if report.get("status") != "waiting_roll":
                break
            if engine.hold_roll_pause:
                engine._park_roll({
                    "kind": "waiting_roll", "route": "quorum_retrieve", "actor": entity.id,
                    "name": verb,
                    "session": {"pause": {"kind": "waiting_roll", "prompt": "Waiting for the roll",
                                          "participant": entity.id}},
                    "resume": {"actor": entity.id, "frame_move": verb,
                               "move_inputs": command["inputs"], "faces": faces},
                })
                raise RollParked()
            for count, sides, together in report["draws"]:
                if together:
                    faces.extend(engine.roller.roll(f"{count}d{sides}").dice)
                else:
                    faces.extend(engine.roller.roll(f"1d{sides}").dice[0] for _ in range(count))
            command["faces"] = faces
        else:
            raise EngineError("Frame move exceeded its draw budget")
    except ValueError as exc:
        raise EngineError(str(exc)) from exc

    # Keep the meta map object for graph and direct host consumers. The
    # command transaction already owns the replay and seated identity rows.
    state = before["state"]
    state.clear()
    state.update(report["state"])
    campaign = engine.campaign
    for member, changes in report["sheets"].items():
        campaign.entities[member].data.update(changes)
    if (status := report["campaign_status"]) is not None:
        campaign.status = status
        drift = int(state.get("drift") or 0)
        cap = int(state.get("max_drift") or 0)
        for name, objective in list(campaign.objectives.items()):
            if (objective or {}).get("status", "") not in ("", "open", "in_progress"):
                continue
            if status == "won" and "drift" in name.lower():
                engine.set_objective(name, "complete" if drift < cap else "failed")
            else:
                engine.set_objective(name, "complete" if status == "won" else "failed")
    result = report["result"]
    result.setdefault("actor_name", entity.name)
    result.setdefault("op", dict(move_bindings(engine)).get(verb))
    from .creation.quorum import role_label
    result.setdefault("role_label", role_label(result.get("role") or entity.data.get("role")))
    engine.record_event("quorum_move", result)
    engine._results.append(result)
    engine._save()
    return result
