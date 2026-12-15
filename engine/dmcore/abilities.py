"""An ability binds one procedure to a source object and a point in play.

The same record serves a card, an item, a token face, and a place. A local
variation is a new definition. Two records are never merged because a label
matches.
"""

from __future__ import annotations

KINDS = ("activated", "compulsory", "optional", "replacement", "continuous")
WINDOWS = ("before", "after", "replace")
POLICIES = ("update", "copy", "cancel")
REQUIRED = (
    "id", "source_type", "active_in", "kind", "event", "window",
    "controller", "priority", "limit", "invoke",
)


class AbilityError(ValueError):
    pass


def ability(raw: dict) -> dict:
    if not isinstance(raw, dict):
        raise AbilityError("An ability is a record.")
    missing = [key for key in REQUIRED if key not in raw]
    if missing:
        raise AbilityError("An ability needs " + ", ".join(missing) + ".")
    if raw["kind"] not in KINDS:
        raise AbilityError("An ability kind is activated, compulsory, optional, replacement, or continuous.")
    if raw["window"] not in WINDOWS:
        raise AbilityError("A window is before, after, or replace.")
    zones = raw["active_in"]
    if not isinstance(zones, list) or not zones or any(type(zone) is not str or not zone for zone in zones):
        raise AbilityError("An ability names the zones where it can fire.")
    invoke = raw["invoke"]
    if not isinstance(invoke, dict) or not str(invoke.get("procedure") or "").strip():
        raise AbilityError("An ability invokes a procedure.")
    limit = raw["limit"]
    if not isinstance(limit, dict) or type(limit.get("count")) is not int or isinstance(limit.get("count"), bool):
        raise AbilityError("A usage limit is a count, a scope, and a key.")
    if type(raw["priority"]) is not int or isinstance(raw["priority"], bool):
        raise AbilityError("Priority is a whole number.")
    return {
        "id": str(raw["id"]),
        "source_type": str(raw["source_type"]),
        "active_in": list(zones),
        "kind": raw["kind"],
        "event": str(raw["event"]),
        "window": raw["window"],
        "controller": str(raw["controller"]),
        "priority": raw["priority"],
        "limit": {
            "count": limit["count"],
            "scope": str(limit.get("scope") or ""),
            "key": str(limit.get("key") or ""),
        },
        "requires": dict(raw["requires"]) if isinstance(raw.get("requires"), dict) else None,
        "invoke": {
            "procedure": str(invoke["procedure"]),
            "inputs": dict(invoke.get("inputs") or {}),
        },
        "label": str(raw.get("label") or ""),
    }


def eligible(row: dict, zone: str) -> bool:
    """Leaving the named zone removes future eligibility. The procedure is unchanged."""
    return zone in ability(row)["active_in"]


def attach(objects: dict, row: dict) -> dict:
    """Bind the ability to its source type. The procedure stays one definition."""
    bound = ability(row)
    source = objects.setdefault(bound["source_type"], {"abilities": []})
    abilities = source.setdefault("abilities", [])
    source["abilities"] = [item for item in abilities if item["id"] != bound["id"]]
    source["abilities"].append(bound)
    return bound


def detach(objects: dict, ability_id: str, new_id: str) -> dict:
    """A local variation is a new id. Instances of the original stay where they are."""
    owner = None
    found = None
    for source, record in objects.items():
        for item in record.get("abilities") or []:
            if item["id"] == ability_id:
                owner = source
                found = item
                break
    if found is None:
        raise AbilityError(f"No ability {ability_id}.")
    if any(item["id"] == new_id for record in objects.values() for item in record.get("abilities") or []):
        raise AbilityError(f"{new_id} is already an ability.")
    copy = ability({**found, "id": new_id})
    objects[owner]["abilities"].append(copy)
    remaining = sum(1 for item in objects[owner]["abilities"] if item["id"] == ability_id)
    return {"definition": copy, "original": ability_id, "remaining": remaining}


def resolve_import(existing: dict, incoming: dict, policy: str | None = None) -> dict:
    """Update, copy, or cancel. A shared label is not permission to merge."""
    left = ability(existing)
    right = ability(incoming)
    if left["id"] == right["id"]:
        if policy in (None, "update"):
            return right if policy == "update" else left
        if policy == "cancel":
            return left
        if policy == "copy":
            return ability({**right, "id": right["id"] + "-copy"})
        raise AbilityError("A conflict is update, copy, or cancel.")
    if policy is None:
        raise AbilityError("Different abilities are not merged by label.")
    if policy == "cancel":
        return left
    if policy == "update":
        return right
    if policy == "copy":
        return ability({**right, "id": right["id"] + "-copy"})
    raise AbilityError("A conflict is update, copy, or cancel.")
