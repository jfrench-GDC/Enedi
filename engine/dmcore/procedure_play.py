"""Live actions for a procedure-backed book, using the existing seated action channel."""
from copy import deepcopy

from . import procedures
from .contract import digest_of


def pin(document, revision):
    doc = procedures.normalize(document)
    if not revision:
        raise ValueError("Missing procedure revision")
    return {"kind": "procedures", "revision": revision, "document": doc,
            "digest": digest_of(doc)}


class TableRunner(procedures.Runner):
    def __init__(self, engine):
        super().__init__(engine.procedure_doc)
        self.restore_campaign(engine.campaign.procedure_state)
        self.roller = engine.roller
        self.draws = []

    def _faces_for(self, name, count, sides):
        if not 1 <= count <= 100 or not 2 <= sides <= 1000:
            raise procedures.ProcedureError("Invalid action dice")
        faces = [self.roller.roll(f"1d{sides}").total for _ in range(count)]
        self.draws.append((sides, faces))
        return faces


def _check_path(runner, row, path=()):
    """Only expose public, synchronous actions with consumers on this table."""
    if row["id"] in path or len(path) >= 8:
        raise ValueError("Recursive action")
    if row.get("actor", "self") != "self" or row.get("visibility", "public") != "public":
        raise ValueError("Action needs a different provider")
    if any(i["name"] != "actor" for i in row.get("inputs", [])):
        raise ValueError("Action needs an input provider")

    def check(steps):
        for step in steps:
            op = step["op"]
            if step.get("visibility", "public") != "public":
                raise ValueError("Private action")
            if op == "roll" and (step.get("instrument") or step.get("again") or step.get("explode")):
                raise ValueError("Unsupported roll instrument")
            if op == "branch":
                check(step.get("then") or [])
                check(step.get("else") or [])
            elif op == "call":
                if step.get("inputs") or step.get("procedure") not in runner.procedures:
                    raise ValueError("Call needs input bindings")
                _check_path(runner, runner.procedures[step["procedure"]], path + (row["id"],))
            elif op in ("adjust", "advance"):
                if step.get("target") not in (None, "self"):
                    raise ValueError("Choose a self action")
                if step.get("track") and step["track"] not in runner.tracks_meta:
                    raise ValueError("Missing track")
                if not step.get("track") and step.get("resource") not in runner.resources:
                    raise ValueError("Missing resource")
            elif op == "emit":
                if step.get("for") != "scenario" or step.get("event") != "learn" or not (
                    isinstance(step.get("payload"), dict) and isinstance(step["payload"].get("fact"), str)
                    and step["payload"]["fact"].strip()
                ):
                    raise ValueError("Missing event consumer")
            elif op not in ("roll", "read", "compare", "set", "commit"):
                raise ValueError("This step needs another table adapter")
    check(row["steps"])


def _cost(row):
    result = {}
    for cost in row.get("cost") or []:
        rid = cost["resource"]
        result[rid] = result.get(rid, 0) + cost.get("amount", 1)
    return result


def _blocked(engine, runner, actor, row):
    entity = engine.campaign.entities.get(actor)
    if not entity or entity.kind != "pc" or not entity.alive() or runner.ended:
        return "Actor unavailable"
    try:
        _check_path(runner, row)
        if not any(step["op"] != "commit" for step in row["steps"]) and not row.get("cost"):
            return "Add a step in Studio"
        runner.ensure_actor(actor)
        runner.facts = {f.id for f in engine.campaign.facts if actor in (f.known_by or [])}
        if row.get("available") is not None and not runner._truth(
            {"actor": actor, "inputs": {"actor": actor}, "captures": {}, "locals": {}}, row["available"]
        ):
            return "Requirement not met"
        for rid, need in _cost(row).items():
            if runner.amount(rid, actor) - need < runner.resources[rid].get("min", 0):
                return "Insufficient " + runner.resources[rid].get("label", rid)
    except (ValueError, KeyError, TypeError, ArithmeticError):
        return "Check the action bindings in Studio"
    return ""


def panel(engine, pc):
    runner = TableRunner(engine)
    return {
        "resources": [
            {"id": rid, "label": meta.get("label", rid), "maximum": meta.get("max", 0),
             "current": runner.amount(rid, pc.id)} for rid, meta in runner.resources.items()
        ],
        "tracks": [
            {"id": tid, "label": meta.get("label", tid), "kind": "clock",
             "current": runner.values["track", tid], "maximum": meta.get("max", 0),
             "filled": runner.values["track", tid] == meta.get("max")}
            for tid, meta in runner.tracks_meta.items()
        ],
        "actions": [
            {"id": row["id"], "label": row["label"], "cost": _cost(row), "target": "self",
             "targets": [], "blocked": _blocked(engine, runner, pc.id, row)}
            for row in runner.procedures.values() if row.get("player_action") is True
        ],
    }


def perform(engine, actor, name):
    from .engine import EngineError
    from .state import EventRecord, RollRecord, new_id, now

    runner = TableRunner(engine)
    row = runner.procedures.get(name) if isinstance(name, str) else None
    if not row or row.get("player_action") is not True:
        raise EngineError("Unknown action")
    reason = _blocked(engine, runner, actor, row)
    if reason:
        raise EngineError(reason)
    try:
        result = runner.start(name, {"actor": actor}, actor=actor)
    except (ValueError, TypeError, KeyError, ArithmeticError) as exc:
        raise EngineError("Check the action bindings in Studio") from exc
    if result["status"] != "completed":
        raise EngineError("Action did not resolve")
    campaign = engine.campaign
    grants = {e["payload"]["fact"] for e in result["events"]
              if e.get("for") == "scenario" and e.get("id") == "learn"}
    if grants - {f.id for f in campaign.facts}:
        raise EngineError("Missing scenario fact")
    success = result["outputs"].get("success")
    public = {"kind": "kernel_action", "action": name, "actor": actor, "label": row["label"],
              "roll": sum(runner.draws[0][1]) if runner.draws else None}
    if runner.draws and not isinstance(success, bool):
        public["outcome"] = {"id": "resolved", "label": "Resolved"}
    if isinstance(success, bool):
        public.update(hit=success, outcome={"id": "success" if success else "failure",
                                           "label": "Success" if success else "Failure"})
    # Apply the rule, knowledge edges, objectives and logs in one store write.
    previous = deepcopy(campaign.__dict__)
    persist = engine.persist
    try:
        engine.persist = False
        campaign.procedure_state = {key: result["session"][key] for key in
                                    ("values", "fired", "unlocked", "ended")}
        member = campaign.entities[actor]
        learned = [fid for fid in sorted(grants) if engine._impart_fact_id(member, fid)]
        if learned:
            engine._on_facts_learned(member, learned)
        for sides, faces in runner.draws:
            campaign.roll_log.append(RollRecord(new_id("r"), campaign.id, now(), actor,
                                                f"{len(faces)}d{sides}", sum(faces), faces,
                                                purpose=row["label"], outcome=public.get("outcome", {}).get("id")))
        campaign.event_log.append(EventRecord(new_id("ev"), campaign.id, now(), "kernel_action", dict(public)))
        engine.persist = persist
        engine._save()
    except Exception:
        campaign.__dict__.update(previous)
        raise
    finally:
        engine.persist = persist
    return public
