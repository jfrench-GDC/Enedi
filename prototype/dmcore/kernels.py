"""Versioned, declarative rules. A spec contains data, never executable code."""
from __future__ import annotations

import re
from copy import deepcopy

VERSION = 1
HOST = "pool_spend_roll"
TARGETS = ("self", "actor")
EFFECTS = ("none", "adjust")
_ID = re.compile(r"[a-z][a-z0-9_]{0,31}\Z")


def _object(value, path, required, optional=()):
    if not isinstance(value, dict):
        raise ValueError(f"{path}: expected an object")
    for key in required:
        if key not in value:
            raise ValueError(f"{path}.{key}: required")
    for key in value:
        if key not in required and key not in optional:
            raise ValueError(f"{path}.{key}: unknown field")
    return value


def _integer(value, path, minimum, maximum):
    if type(value) is not int or not minimum <= value <= maximum:
        raise ValueError(f"{path}: expected an integer from {minimum} to {maximum}")


def _choice(value, path, choices):
    if value not in choices:
        raise ValueError(f"{path}: expected one of {', '.join(choices)}")


def _rows(rows, path):
    if not isinstance(rows, list) or not 1 <= len(rows) <= 32:
        raise ValueError(f"{path}: expected 1–32 entries")
    seen = set()
    for i, row in enumerate(rows):
        where = f"{path}[{i}]"
        key = row.get("id") if isinstance(row, dict) else None
        if not isinstance(key, str) or not _ID.fullmatch(key):
            raise ValueError(f"{where}.id: expected a lowercase identifier")
        if key in seen:
            raise ValueError(f"{where}.id: duplicate identifier")
        seen.add(key)
        name = row.get("label")
        if not isinstance(name, str) or not name.strip() or len(name) > 80:
            raise ValueError(f"{where}.label: expected 1–80 characters")
        yield where, row


def validate(value: dict) -> dict:
    """Return a detached spec, or reject it with a field-addressed error."""
    spec = _object(value, "kernels", ("version", "host", "resources", "actions"))
    _integer(spec["version"], "kernels.version", VERSION, VERSION)
    _choice(spec["host"], "kernels.host", (HOST,))
    resources = {}
    for path, row in _rows(spec["resources"], "kernels.resources"):
        _object(row, path, ("id", "label", "initial", "maximum"))
        _integer(row["maximum"], path + ".maximum", 1, 1000)
        _integer(row["initial"], path + ".initial", 0, row["maximum"])
        resources[row["id"]] = row["maximum"]
    for path, row in _rows(spec["actions"], "kernels.actions"):
        _object(row, path, ("id", "label", "target", "cost", "hit"),
                ("roll", "miss"))
        _choice(row["target"], path + ".target", TARGETS)
        cost = row["cost"]
        if not isinstance(cost, dict):
            raise ValueError(f"{path}.cost: expected a resource map")
        for key, amount in cost.items():
            if key not in resources:
                raise ValueError(f"{path}.cost.{key}: unknown resource")
            _integer(amount, f"{path}.cost.{key}", 1, resources[key])
        if "roll" in row:
            roll = _object(row["roll"], path + ".roll", ("sides", "threshold"))
            _integer(roll["sides"], path + ".roll.sides", 2, 100)
            _integer(roll["threshold"], path + ".roll.threshold", 1, roll["sides"])
        elif "miss" in row:
            raise ValueError(f"{path}.miss: requires a roll")
        for branch in ("hit", "miss"):
            if branch not in row:
                continue
            effect_path = f"{path}.{branch}"
            effect = _object(row[branch], effect_path, ("kind",), ("resource", "amount"))
            _choice(effect["kind"], effect_path + ".kind", EFFECTS)
            if effect["kind"] == "adjust":
                _object(effect, effect_path, ("kind", "resource", "amount"))
                _choice(effect["resource"], effect_path + ".resource", tuple(resources))
                _integer(effect["amount"], effect_path + ".amount", -1000, 1000)
            else:
                _object(effect, effect_path, ("kind",))
    return deepcopy(spec)


def vocabulary() -> dict:
    return {"version": VERSION, "hosts": [HOST], "targets": list(TARGETS),
            "effects": list(EFFECTS), "templates": {HOST: starter()}}


def starter() -> dict:
    return {
        "version": VERSION, "host": HOST,
        "resources": [
            {"id": "effort", "label": "Effort", "initial": 2, "maximum": 3},
            {"id": "guard", "label": "Guard", "initial": 5, "maximum": 5},
        ],
        "actions": [
            {"id": "refresh", "label": "Refresh effort", "target": "self",
             "cost": {}, "hit": {"kind": "adjust", "resource": "effort", "amount": 3}},
            {"id": "strike", "label": "Strike", "target": "actor",
             "cost": {"effort": 1}, "roll": {"sides": 20, "threshold": 10},
             "hit": {"kind": "adjust", "resource": "guard", "amount": -2}},
        ],
    }


def initial_resources(spec: dict) -> dict:
    return {row["id"]: row["initial"] for row in spec["resources"]}


def preview(value, action_id, face=1):
    """Run an unsaved draft against fixed sample actors without a state store."""
    spec = validate(value)
    if not isinstance(action_id, str):
        raise ValueError("action: expected an action identifier")
    action = next((row for row in spec["actions"] if row["id"] == action_id), None)
    if action is None:
        raise ValueError("action: unknown action")
    before = {actor: initial_resources(spec) for actor in ("player", "sample_target")}
    target = "player" if action["target"] == "self" else "sample_target"
    return {"before": before, **resolve(spec, action_id, "player", target, before, lambda _: face)}


def resolve(spec, action_id, actor, target, balances, roll_die):
    """Resolve on a copy. The caller supplies authorized actors and owns commit."""
    action = next((row for row in spec["actions"] if row["id"] == action_id), None)
    if action is None:
        raise ValueError("Unknown action")
    if action["target"] == "self":
        if target and target != actor:
            raise ValueError("This action targets yourself")
        target = actor
    elif not target or target == actor:
        raise ValueError("Choose another actor")
    if actor not in balances or target not in balances:
        raise ValueError("Target is not available")
    if any(balances[actor][key] < cost for key, cost in action["cost"].items()):
        raise ValueError("Not enough resources")
    after = deepcopy(balances)
    for key, cost in action["cost"].items():
        after[actor][key] -= cost
    roll = action.get("roll")
    face = roll_die(roll["sides"]) if roll else None
    if roll:
        _integer(face, "roll", 1, roll["sides"])
    hit = roll is None or face >= roll["threshold"]
    effect = action.get("hit" if hit else "miss", {"kind": "none"})
    if effect["kind"] == "adjust":
        key = effect["resource"]
        limit = next(row["maximum"] for row in spec["resources"] if row["id"] == key)
        after[target][key] = min(limit, max(0, after[target][key] + effect["amount"]))
    return {"action": action_id, "target": target, "roll": face, "hit": hit,
            "balances": after}
