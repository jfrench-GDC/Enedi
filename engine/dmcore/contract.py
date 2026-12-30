"""The ruleset contract.

A draft may be incomplete. Publishing checks it and freezes a plan whose
digest covers the calculation, not the spelling of a label or the edit
revision. A campaign runs that plan. It does not run whatever document now
uses the ruleset's name.

Version 1 documents stay readable. Version 2 adds definitions, an entry
point, and a presentation block, and lowers onto the same plan. The host
publishes one catalogue entry per operation it can actually run. A proposed
operation stays out of that catalogue until it has an evaluator.
"""

from __future__ import annotations

import copy
import hashlib
import json
from pathlib import Path
from typing import Any

from .procedures import (
    OPS,
    Runner,
    ProcedureError,
    _STEP_COMMON,
    _STEP_KEYS,
    _calc,
    construct,
    publication_errors,
    document,
    runnable,
    run,
)

COMPILER_VERSION = 1

# Operations the design names and this host does not run yet. They stay out of
# the published catalogue, so an editor cannot offer them.
PROPOSED = (
    "query", "aggregate", "create", "retire", "relate", "unlink", "travel",
    "reserve", "pay", "release", "contribute", "collect", "window",
    "resolve_symbol", "checkpoint", "transition",
)

_STRIP_DOC = {"revision", "presents"}
_STRIP_PROC = {"label", "group"}
_STRIP_STEP = {"label", "source"}

# key -> (type, control) for the fields a step actually accepts.
_FIELDS = {
    "count": ("number", "number"),
    "sides": ("number", "number"),
    "mode": ("enum", "choice"),
    "instrument": ("enum", "choice"),
    "difficulty": ("number", "number"),
    "again": ("number", "number"),
    "cancel_ones": ("boolean", "switch"),
    "botch": ("boolean", "switch"),
    "marginal_at": ("number", "number"),
    "complete_at": ("number", "number"),
    "exceptional_at": ("number", "number"),
    "success_at": ("number", "number"),
    "modifiers": ("list", "list"),
    "against": ("number", "number"),
    "extra": ("number", "number"),
    "keep": ("enum", "choice"),
    "keep_n": ("number", "number"),
    "zero": ("number", "number"),
    "explode": ("boolean", "switch"),
    "family": ("text", "text"),
    "call": ("text", "text"),
    "with": ("map", "list"),
    "roll": ("roll", "reference"),
    "reading": ("enum", "choice"),
    "at": ("number", "number"),
    "left": ("value", "reference"),
    "right": ("value", "reference"),
    "lower_wins": ("boolean", "switch"),
    "name": ("text", "text"),
    "value": ("value", "reference"),
    "type": ("enum", "choice"),
    "resource": ("resource", "reference"),
    "track": ("track", "reference"),
    "amount": ("number", "number"),
    "set": ("number", "number"),
    "target": ("entity", "reference"),
    "id": ("text", "text"),
    "duration": ("duration", "choice"),
    "remove": ("boolean", "switch"),
    "options": ("list", "list"),
    "external": ("map", "list"),
    "participant": ("entity", "reference"),
    "participants": ("list", "list"),
    "prompt": ("text", "text"),
    "kind": ("enum", "choice"),
    "procedure": ("procedure", "reference"),
    "optional": ("boolean", "switch"),
    "inputs": ("map", "list"),
    "max_depth": ("number", "number"),
    "max": ("number", "number"),
    "steps": ("steps", "list"),
    "stop_when": ("boolean", "reference"),
    "over": ("collection", "reference"),
    "when": ("boolean", "reference"),
    "then": ("steps", "list"),
    "else": ("steps", "list"),
    "refund": ("list", "list"),
    "stop": ("boolean", "switch"),
    "from": ("zone", "zone"),
    "to": ("zone", "zone"),
    "reshuffle_from": ("zone", "zone"),
    "zone": ("zone", "zone"),
    "into": ("zone", "zone"),
    "card": ("card", "reference"),
    "label": ("text", "text"),
    "text": ("text", "text"),
    "cites": ("list", "list"),
    "gap": ("boolean", "switch"),
    "new": ("boolean", "switch"),
    "picked": ("face", "reference"),
    "clear": ("boolean", "switch"),
    "gives": ("map", "list"),
    "keep_cites": ("boolean", "switch"),
    "write": ("number", "number"),
    "icons": ("map", "list"),
    "die": ("text", "text"),
    "index": ("number", "number"),
    "attribute": ("text", "text"),
    "auto_hit": ("number", "number"),
    "auto_miss": ("number", "number"),
    "penalty": ("resource", "reference"),
    "cost": ("number", "number"),
    "defence": ("number", "number"),
    "blow": ("text", "text"),
    "damage": ("number", "number"),
    "ac": ("number", "number"),
    "reveal": ("boolean", "switch"),
    "token": ("token", "reference"),
    "face": ("text", "text"),
    "priority": ("number", "number"),
    "while": ("boolean", "reference"),
    "listen": ("enum", "choice"),
    "add": ("number", "number"),
    "when_other": ("boolean", "switch"),
    "replace": ("number", "number"),
    "owner": ("entity", "reference"),
    "on_expire": ("text", "text"),
    "event": ("text", "text"),
    "for": ("text", "text"),
    "payload": ("map", "list"),
    "outcome": ("text", "text"),
    "ability": ("text", "text"),
    "who": ("enum", "choice"),
    "of": ("collection", "reference"),
    "indices": ("list", "list"),
    "by": ("entity", "reference"),
    "name_as": ("text", "text"),
}

_ABOUT = {
    "roll": ("Roll dice", "Dice", "roll", ["capture"], [], False, False,
             ["UNKNOWN_FIELD"], "Roll {count}d{sides} and keep the faces as {as}."),
    "read": ("Read a captured roll", "Dice", "reference", [], [], False, True,
             ["UNKNOWN_FIELD", "MISSING_REFERENCE"], "Read {reading} from {roll}."),
    "reroll": ("Reroll captured faces", "Dice", "roll", ["capture"], [], False, False,
               ["UNKNOWN_FIELD", "MISSING_REFERENCE"], "Reroll faces of {roll} and keep the earlier faces."),
    "compare": ("Compare two values", "Values", "reference", [], [], False, True,
                ["UNKNOWN_FIELD", "TYPE_MISMATCH"], "Compare {left} with {right}."),
    "set": ("Set a named value", "Values", "reference", ["binding"], [], False, True,
            ["UNKNOWN_FIELD", "MISSING_REFERENCE"], "Set {name} from {value}."),
    "adjust": ("Change a resource or track", "Values", "number", ["resource"], [], False, True,
               ["UNKNOWN_FIELD", "MISSING_REFERENCE"], "Change {resource} by {amount}."),
    "condition": ("Add or remove a condition", "Effects", "choice", ["condition"], [], False, True,
                  ["UNKNOWN_FIELD"], "Set condition {id} on {target}."),
    "effect": ("Listen for a later change", "Effects", "choice", ["effect"], [], False, True,
               ["UNKNOWN_FIELD"], "While {while}, {listen} changes {resource}."),
    "emit": ("Publish an event", "Effects", "text", [], ["event"], False, True,
             ["UNKNOWN_FIELD"], "Emit {event} for {for}."),
    "choice": ("Ask a seat to choose", "Decisions", "choice", ["binding"], [], True, True,
               ["UNKNOWN_FIELD"], "Ask {participant} to choose {as}."),
    "wait": ("Wait for a seat or a reaction", "Decisions", "choice", [], [], True, True,
             ["UNKNOWN_FIELD"], "Wait for {kind} before continuing."),
    "target": ("Choose a target", "Decisions", "reference", ["binding"], [], False, False,
               ["UNKNOWN_FIELD"], "Choose {who} from {of}."),
    "call": ("Call a procedure", "Composition", "reference", [], [], False, True,
             ["UNKNOWN_FIELD", "MISSING_REFERENCE"], "Call {procedure} and use its outputs."),
    "repeat": ("Repeat a bounded list of steps", "Composition", "list", [], [], False, True,
               ["UNKNOWN_FIELD"], "Repeat the nested steps at most {max} times."),
    "branch": ("Take one of two paths", "Composition", "choice", [], [], False, True,
               ["UNKNOWN_FIELD"], "When {when} holds, take one path."),
    "commit": ("Keep staged changes", "Transactions", "switch", ["mutations"], [], False, True,
               ["UNKNOWN_FIELD"], "Commit the staged changes."),
    "cancel": ("Refund a named group", "Transactions", "switch", ["mutations"], [], False, True,
               ["UNKNOWN_FIELD"], "Refund {refund} and stop when asked."),
    "draw": ("Draw cards", "Cards", "zone", ["membership"], ["empty_supply"], False, False,
             ["UNKNOWN_FIELD"], "Draw {count} from {from} into {to}."),
    "shuffle": ("Shuffle one zone into another", "Cards", "zone", ["membership"], [], False, False,
                ["UNKNOWN_FIELD"], "Shuffle {zone} into {into}."),
    "move": ("Move a card", "Cards", "zone", ["membership"], ["invalid_target"], False, True,
             ["UNKNOWN_FIELD"], "Move {card} from {from} to {to}."),
    "place": ("Place a card", "Cards", "zone", ["membership"], [], False, True,
              ["UNKNOWN_FIELD"], "Place {card} in {zone}."),
    "amend": ("Amend a card", "Cards", "reference", ["card"], [], False, True,
              ["UNKNOWN_FIELD"], "Amend {card}."),
    "face": ("Change a die face", "Dice", "number", ["resource"], [], False, True,
             ["UNKNOWN_FIELD"], "Write one pip of {attribute} on face {index} of {die}. Raise {resource} when the symbol first appears on that face."),
    "pool": ("Open a pool", "Dice", "roll", ["resource"], [], False, False,
             ["UNKNOWN_FIELD"], "Roll the dice and replace this seat's pool."),
    "react": ("React to a blow", "Dice", "roll", ["resource"], [], False, False,
              ["UNKNOWN_FIELD"], "Spend the pool and roll this seat's die against the standing face."),
    "strike": ("Strike", "Dice", "roll", ["resource"], [], False, False,
               ["UNKNOWN_FIELD"], "Spend {cost} {attribute} and roll 1d{sides} against {ac} for {damage} damage."),
    "reveal": ("Reveal a card", "Cards", "reference", [], ["card_revealed"], False, True,
               ["UNKNOWN_FIELD"], "Reveal {card}."),
    "search": ("Find a card in a zone", "Cards", "reference", ["binding"], [], False, True,
               ["UNKNOWN_FIELD"], "Search {zone} for {card}."),
    "exchange": ("Swap two cards", "Cards", "reference", ["membership"], [], False, True,
                 ["UNKNOWN_FIELD"], "Exchange {left} and {right}."),
    "exhaust": ("Exhaust a card", "Cards", "reference", ["card"], [], False, True,
                ["UNKNOWN_FIELD"], "Exhaust {card}."),
    "ready": ("Ready a card", "Cards", "reference", ["card"], [], False, True,
              ["UNKNOWN_FIELD"], "Ready {card}."),
    "token_draw": ("Draw a token", "Tokens", "zone", ["membership"], ["empty_supply"], False, False,
                   ["UNKNOWN_FIELD"], "Draw a token from {from}."),
    "token_transfer": ("Give a token an owner", "Tokens", "reference", ["token"], [], False, True,
                       ["UNKNOWN_FIELD"], "Transfer {token} to {to}."),
    "token_face": ("Change a token's face", "Tokens", "text", ["token"], [], False, True,
                   ["UNKNOWN_FIELD"], "Turn {token} to {face}."),
    "token_return": ("Return a token", "Tokens", "zone", ["membership"], [], False, True,
                     ["UNKNOWN_FIELD"], "Return {token} to {to}."),
    "advance": ("Advance a track", "Progress", "number", ["track"], [], False, True,
                ["UNKNOWN_FIELD"], "Advance {track} by {amount}."),
    "unlock": ("Unlock an ability", "Progress", "text", ["ability"], [], False, True,
               ["UNKNOWN_FIELD"], "Unlock {ability} for {target}."),
    "end": ("End with an outcome", "Progress", "text", [], ["outcome"], False, True,
            ["UNKNOWN_FIELD"], "End with {outcome}."),
}


def canonical(value: Any) -> str:
    """Sorted keys, UTF-8, integers unchanged. The bytes a digest is taken from."""
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def digest_of(value: Any) -> str:
    return hashlib.sha256(canonical(value).encode("utf-8")).hexdigest()


def _diag(path: str, message: str, code: str) -> dict:
    return {"path": path, "message": message, "severity": "error", "code": code}


def code_for(diagnostic: dict) -> str:
    """Map a v1 diagnostic onto a catalogue error code."""
    message = str(diagnostic.get("message") or "")
    if message.startswith("unknown field"):
        return "UNKNOWN_FIELD"
    if message.startswith("ignored argument"):
        return "IGNORED_ARGUMENT"
    if "unknown operation" in message:
        return "UNKNOWN_OPERATION"
    if "missing reference" in message or "does not exist" in message:
        return "MISSING_REFERENCE"
    if "different kinds" in message:
        return "TYPE_MISMATCH"
    if "never be paid" in message:
        return "UNAFFORDABLE"
    if "contradict" in message:
        return "CONTRADICTION"
    return "INVALID"


def catalogue() -> list:
    """One descriptor for every operation the runner evaluates."""
    if set(_ABOUT) != set(OPS):
        missing = sorted(set(OPS) - set(_ABOUT))
        extra = sorted(set(_ABOUT) - set(OPS))
        raise ProcedureError(f"catalogue does not match the runner: missing {missing} extra {extra}")
    rows = []
    for op in OPS:
        label, group, control, writes, emits, suspend, deterministic, errors, explanation = _ABOUT[op]
        evaluator = f"_op_{op}"
        if not hasattr(Runner, evaluator):
            raise ProcedureError(f"{op} has no evaluator")
        inputs = {}
        for key in sorted(_STEP_KEYS[op] - _STEP_COMMON):
            if key not in _FIELDS:
                raise ProcedureError(f"{op}.{key} has no catalogue field")
            kind, field_control = _FIELDS[key]
            inputs[key] = {"type": kind, "control": field_control}
        rows.append({
            "op": op,
            "version": 1,
            "label": label,
            "group": group,
            "control": control,
            "inputs": inputs,
            "outputs": {},
            "writes": list(writes),
            "emits": list(emits),
            "can_suspend": suspend,
            "deterministic": deterministic,
            "errors": list(errors),
            "explanation": explanation,
            "evaluator": evaluator,
        })
    return rows


def catalogue_digest() -> str:
    return digest_of(catalogue())


def operation(op: str) -> dict:
    """The published descriptor. Proposed and unknown operations are refused."""
    if op in PROPOSED:
        raise ProcedureError(f"{op} is not in the published catalogue")
    for row in catalogue():
        if row["op"] == op:
            if not hasattr(Runner, row["evaluator"]):
                raise ProcedureError(f"{op} has no evaluator")
            return row
    raise ProcedureError(f"unknown operation {op}")


def executable_document(document: dict) -> dict:
    """The calculation, without labels, groups, or the edit revision."""
    doc = copy.deepcopy(document)
    for key in _STRIP_DOC:
        doc.pop(key, None)
    for proc in doc.get("procedures") or []:
        if not isinstance(proc, dict):
            continue
        for key in _STRIP_PROC:
            proc.pop(key, None)
        _strip_steps(proc.get("steps"))
    return doc


def _strip_steps(steps) -> None:
    if not isinstance(steps, list):
        return
    for step in steps:
        if not isinstance(step, dict):
            continue
        for key in _STRIP_STEP:
            step.pop(key, None)
        _strip_steps(step.get("steps"))
        _strip_steps(step.get("then"))
        _strip_steps(step.get("else"))


def source_map(document: dict) -> list:
    """Stable procedure, step, and field paths for the steps a plan will run."""
    rows = []
    for proc in document.get("procedures") or []:
        if isinstance(proc, dict):
            _map_steps(proc.get("steps") or [], str(proc.get("id") or ""), f"procedures.{proc.get('id')}.steps", rows)
    return rows


def _map_steps(steps, procedure: str, path: str, rows: list) -> None:
    if not isinstance(steps, list):
        return
    for index, step in enumerate(steps):
        if not isinstance(step, dict):
            continue
        here = f"{path}.{index}"
        op = step.get("op")
        version = 1
        for row in catalogue():
            if row["op"] == op:
                version = row["version"]
                break
        rows.append({
            "procedure": procedure,
            "step": index,
            "op": op,
            "path": here,
            "version": version,
        })
        for key in ("steps", "then", "else"):
            if isinstance(step.get(key), list):
                _map_steps(step[key], procedure, f"{here}.{key}", rows)


def _manifest(document: dict) -> list:
    found = []
    seen = set()
    for row in source_map(document):
        op = row.get("op")
        if op in seen or op not in OPS:
            continue
        seen.add(op)
        found.append({"op": op, "version": 1})
    return sorted(found, key=lambda item: item["op"])


def _plan_from_v1(document: dict, public: list | None = None) -> dict:
    checked = runnable(document)
    ids = [row["id"] for row in checked.get("procedures") or [] if isinstance(row, dict) and row.get("id")]
    shown = list(ids if public is None else public)
    body = {
        "compiler": COMPILER_VERSION,
        "catalogue": catalogue_digest(),
        "operations": _manifest(checked),
        "document": executable_document(checked),
        "public": shown,
    }
    return {
        "record": "plan",
        "compiler": COMPILER_VERSION,
        "catalogue_digest": body["catalogue"],
        "digest": digest_of(body),
        "revision": checked.get("revision"),
        "public": shown,
        "document": checked,
        "source": source_map(checked),
        "operations": body["operations"],
    }


def lost_copies(document: dict) -> list:
    """A literal that names a source must still be able to find it.

    Titles and prose are not sources. ``copied_from`` is ``resource.<id>`` or
    ``track.<id>``. A missing id is reported and the document does not publish.
    """
    if not isinstance(document, dict):
        return []
    resources = {row.get("id") for row in document.get("resources") or [] if isinstance(row, dict)}
    tracks = {row.get("id") for row in document.get("tracks") or [] if isinstance(row, dict)}
    found = []

    def walk(node, path: str) -> None:
        if isinstance(node, dict):
            source = node.get("copied_from")
            if isinstance(source, str) and source.strip():
                kind, _, ident = source.partition(".")
                ok = (kind == "resource" and ident in resources) or (kind == "track" and ident in tracks)
                if not ok:
                    found.append(_diag(path, f"copied literal lost its source {source}", "COPIED_LITERAL"))
            for key, value in node.items():
                if key != "copied_from":
                    walk(value, f"{path}.{key}")
        elif isinstance(node, list):
            for index, value in enumerate(node):
                walk(value, f"{path}.{index}")

    walk(document, "procedures")
    return found


def incompatible_versions(document: dict) -> list:
    """A saved step may pin its operation version. Another version does not publish."""
    if not isinstance(document, dict):
        return []
    live = {row["op"]: row["version"] for row in catalogue()}
    found = []

    def walk(steps, path: str) -> None:
        if not isinstance(steps, list):
            return
        for index, step in enumerate(steps):
            if not isinstance(step, dict):
                continue
            if "version" in step:
                op = step.get("op")
                pinned = step.get("version")
                if type(pinned) is not int or isinstance(pinned, bool) or live.get(op) != pinned:
                    found.append(_diag(
                        f"{path}.{index}",
                        f"{op} is pinned to version {pinned}; this host publishes {live.get(op)}",
                        "PLAN_UNAVAILABLE",
                    ))
            for key in ("steps", "then", "else"):
                if isinstance(step.get(key), list):
                    walk(step[key], f"{path}.{index}.{key}")

    for proc in document.get("procedures") or []:
        if isinstance(proc, dict):
            walk(proc.get("steps"), f"procedures.{proc.get('id')}.steps")
    behaviour = document.get("behaviour") if isinstance(document.get("behaviour"), dict) else None
    if behaviour is not None:
        for proc in behaviour.get("procedures") or []:
            if isinstance(proc, dict):
                walk(proc.get("steps"), f"behaviour.{proc.get('id')}.steps")
    return found


def _refuse_foreign_catalogue(plan: dict) -> None:
    """Opening a campaign uses this host's operation versions."""
    live = {row["op"]: row["version"] for row in catalogue()}
    for item in plan.get("operations") or []:
        if not isinstance(item, dict) or live.get(item.get("op")) != item.get("version"):
            raise ProcedureError("PLAN_UNAVAILABLE")


PRESENTATION = ("name", "art", "credit", "says", "layout", "rail", "wait")


def _builtin_profile(profile: dict) -> bool:
    from .systems import PROFILES
    status = profile.get("runtime_status")
    # A shipped ruleset whose file holds its own procedures plays those.
    return status == "builtin" or (status != "procedures" and str(profile.get("id") or "") in PROFILES)


def _step_ops(steps, found: set) -> None:
    if not isinstance(steps, list):
        return
    for step in steps:
        if not isinstance(step, dict):
            continue
        if step.get("op"):
            found.add(str(step["op"]))
        for key in ("steps", "then", "else"):
            _step_ops(step.get(key), found)


def _whole(value, default: int = 0) -> int:
    if isinstance(value, bool) or not isinstance(value, int):
        return default
    return value


def _owned_numbers(characters, key: str) -> list:
    """Each character's own number. Two owners are not one resource."""
    found = []
    for who in characters or []:
        if not isinstance(who, dict) or key not in who:
            continue
        value = who[key]
        if isinstance(value, bool) or not isinstance(value, int):
            continue
        found.append((str(who.get("id") or "character"), value))
    return found


def _owners_differ(owned: list, initial: int) -> bool:
    """Distinct owners, or an owner who is not the sheet initial, stay separate."""
    distinct = {value for _who, value in owned}
    return len(distinct) > 1 or bool(distinct and initial not in distinct)


def _own_number(resources, sources, owner, field, initial, source, *, low=None, high=None) -> None:
    """Publish `{owner}.{field}`. Never write that number onto the bare field id."""
    ident = f"{owner}.{field}"
    amount = int(initial)
    floor = amount if low is None else min(int(low), amount)
    ceiling = amount if high is None else max(int(high), amount)
    if ceiling < floor:
        ceiling = floor
    sources[ident] = source
    for row in resources:
        if row.get("id") == ident:
            row["initial"] = amount
            row["min"] = floor
            row["max"] = ceiling
            row["owner"] = "shared"
            return
    resources.append({
        "id": ident, "label": ident, "min": floor, "max": ceiling,
        "initial": amount, "owner": "shared",
    })


def _apply_sheet(sheet, characters, add, own, tracks: list, events: list) -> dict:
    """Sheet fields and tracks the runner executes become resources and tracks.

    When every owner matches the sheet, that shared id is the resource.
    When owners differ, each `{owner}.{field}` is its own resource and the
    shared id is left untouched.
    """
    if not isinstance(sheet, dict):
        return {}
    for field in sheet.get("fields") or []:
        if not isinstance(field, dict):
            continue
        field_id = str(field.get("id") or "").strip()
        if not field_id or field.get("type") not in (None, "number"):
            continue
        low = _whole(field.get("min"), 0)
        high = _whole(field.get("max"), low)
        if high < low:
            high = low
        initial = _whole(field.get("initial"), low)
        owned = _owned_numbers(characters, field_id)
        if _owners_differ(owned, initial):
            for who, value in owned:
                own(who, field_id, value, f"characters.{who}.{field_id}", low=low, high=high)
        else:
            owner = field.get("owner") if field.get("owner") in ("personal", "shared") else "personal"
            add(field_id, initial, f"character.fields.{field_id}", low=low, high=high, owner=owner)
    for row in sheet.get("tracks") or []:
        if not isinstance(row, dict):
            continue
        track_id = str(row.get("id") or "").strip()
        if not track_id:
            continue
        low = _whole(row.get("min"), 0)
        high = _whole(row.get("max"), low)
        if high < low:
            high = low
        initial = _whole(row.get("initial"), low)
        owned = _owned_numbers(characters, track_id)
        thresholds = []
        for mark in row.get("thresholds") or []:
            if not isinstance(mark, dict) or isinstance(mark.get("at"), bool) or not isinstance(mark.get("at"), int):
                continue
            event_id = str(mark.get("event") or f"{track_id}-{mark['at']}").strip()
            if not event_id:
                continue
            thresholds.append({"at": mark["at"], "event": event_id})
            events.append({"id": event_id, "for": "character", "when": {"track": track_id, "at": mark["at"]}})
        owner = row.get("owner") if row.get("owner") in ("personal", "shared") else "personal"
        if _owners_differ(owned, initial):
            for who, value in owned:
                track = {
                    "id": f"{who}.{track_id}", "min": low, "max": high, "initial": value,
                    "owner": "shared",
                }
                if thresholds:
                    track["thresholds"] = thresholds
                _put_track(tracks, track)
            continue
        track = {
            "id": track_id, "min": low, "max": high, "initial": initial,
            "owner": owner,
        }
        if thresholds:
            track["thresholds"] = thresholds
        _put_track(tracks, track)
    extra = {}
    if events:
        extra["events"] = list(events)
    return extra


def _versioned_effect(effect):
    """A versioned effect, or a reason it cannot be compiled. Prose is neither."""
    from .procedures import OPS

    if not isinstance(effect, dict):
        return None, None
    if "operation" not in effect:
        if "kind" in effect or any(key in effect for key in ("damage", "status", "status_rounds", "journal", "sanity")):
            return None, None
        return None, "unsupported effect"
    operation = effect.get("operation")
    amount = effect.get("amount")
    parameters = effect.get("parameters", {})
    if (
        operation not in OPS
        or not isinstance(effect.get("target"), str)
        or isinstance(amount, bool)
        or not isinstance(amount, int)
        or not isinstance(parameters, dict)
    ):
        return None, "unsupported effect"
    return {
        "operation": operation,
        "target": effect["target"],
        "amount": amount,
        "parameters": copy.deepcopy(parameters),
    }, None


def _ability_from(play, fallback: str):
    from .page_checks import cost_message

    if not isinstance(play, dict):
        return None, None
    effect, message = _versioned_effect(play.get("effect"))
    if message or effect is None:
        return None, message
    cost = play.get("cost")
    message = cost_message(cost)
    if message or not isinstance(cost, dict):
        return None, message or "a cost is a resource and a positive amount"
    name = str(play.get("name") or fallback).strip() or fallback
    ability = {
        "id": name,
        "name": name,
        "cost": {"resource": str(cost.get("resource") or ""), "amount": int(cost["amount"])},
        "effect": effect,
    }
    for key in ("timing", "target", "zone"):
        text = str(play.get(key) or "").strip()
        if text:
            ability[key] = text
    return ability, None


def _kit_table(kit: dict, kind: str) -> dict:
    table = kit.get(kind)
    if not isinstance(table, dict) and isinstance(kit.get("tables"), dict):
        table = kit["tables"].get(kind)
    return table if isinstance(table, dict) else {}


def _compile_kit(kit: dict, templates: list, diagnostics: list) -> None:
    """Items, cards, tokens, dice and enemies become definitions."""
    if not isinstance(kit, dict):
        return
    for kind in ("items", "cards", "tokens", "dice", "enemies"):
        for key, row in _kit_table(kit, kind).items():
            if not isinstance(row, dict):
                continue
            ident = str(row.get("id") or key)
            abilities = []
            rows = []
            for source in (row.get("abilities"), row.get("plays")):
                if isinstance(source, list):
                    rows.extend(play for play in source if isinstance(play, dict))
            for index, play in enumerate(rows):
                ability, message = _ability_from(play, f"{ident}-{index + 1}")
                if message:
                    diagnostics.append(_diag(f"kit.{kind}.{ident}", message, "INVALID"))
                elif ability:
                    abilities.append(ability)
            extra = {}
            sides = row.get("sides")
            if kind == "dice" and isinstance(sides, int) and not isinstance(sides, bool):
                extra["sides"] = sides
            if not abilities and not extra:
                continue
            found = next((item for item in templates if item.get("id") == ident and item.get("kind") == kind), None)
            if found is None:
                found = {"id": ident, "kind": kind}
                templates.append(found)
            if abilities:
                found["abilities"] = abilities
            found.update(extra)


def _optional_int(value):
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value


def _put_track(tracks: list, row: dict) -> None:
    for existing in tracks:
        if existing.get("id") == row["id"]:
            existing.update({key: value for key, value in row.items() if key != "id"})
            return
    tracks.append(row)


def _place_rows(world: dict) -> list:
    raw = world.get("places")
    if not isinstance(raw, dict):
        return []
    places = []
    for key, row in raw.items():
        if not isinstance(row, dict):
            continue
        ident = str(row.get("id") or key).strip()
        if not ident:
            continue
        place = {"id": ident, "name": str(row.get("name") or ident)}
        climate = str(row.get("climate") or "").strip()
        if climate:
            place["climate"] = climate
        links = []
        for edge in row.get("connections") or []:
            if isinstance(edge, str) and edge.strip():
                links.append({"to": edge.strip()})
                continue
            if not isinstance(edge, dict) or not str(edge.get("to") or "").strip():
                continue
            link = {"to": str(edge["to"]).strip()}
            if edge.get("directed"):
                link["directed"] = True
            links.append(link)
        if links:
            place["connections"] = links
        places.append(place)
    return places


def _compile_world(world, tracks, conditions, diagnostics, coverage_messages, needs_consumer, own, procedure_ids):
    """Clocks become tracks. Climate numbers, places, and covered tables become resources the runner reads."""
    climates = world.get("climates") if isinstance(world.get("climates"), dict) else {}
    authored = _place_rows(world)
    climate_ids = []
    for climate_id, row in climates.items():
        if not isinstance(row, dict):
            continue
        climate_ids.append(str(climate_id))
        for field in ("severity", "vision", "sanity"):
            if field not in row or isinstance(row[field], bool) or not isinstance(row[field], int):
                continue
            own(str(climate_id), field, row[field], f"world.climates.{climate_id}.{field}")
    for place in authored:
        links = place.get("connections") or []
        own(
            str(place.get("id") or "place"), "links", len(links),
            f"definitions.places.{place.get('id') or 'place'}",
            low=0, high=max(1, len(links)),
        )
    raw_conditions = world.get("conditions") if isinstance(world.get("conditions"), dict) else {}
    condition_ids = []
    for key, row in raw_conditions.items():
        if not isinstance(row, dict):
            continue
        ident = str(row.get("id") or key).strip()
        if not ident:
            continue
        condition_ids.append(ident)
        entry = {"id": ident, "label": str(row.get("label") or ident)}
        if "modifier" in row:
            delta = row["modifier"]
            if isinstance(delta, bool) or not isinstance(delta, int):
                diagnostics.append(_diag(
                    f"world.conditions.{ident}.modifier",
                    "a condition modifier is a whole number",
                    "INVALID",
                ))
            else:
                own(ident, "modifier", delta, f"world.conditions.{ident}.modifier")
                entry["modifiers"] = [
                    {"target": pid, "delta": delta} for pid in procedure_ids if pid
                ]
        if any(isinstance(item, dict) and item.get("id") == ident for item in conditions):
            continue
        conditions.append(entry)
    clocks = world.get("clocks") if isinstance(world.get("clocks"), dict) else {}
    for key, row in clocks.items():
        if not isinstance(row, dict):
            continue
        ident = str(row.get("id") or key).strip()
        if not ident:
            continue
        initial = _optional_int(row.get("initial"))
        if initial is None:
            initial = 0
        maximum = _optional_int(row.get("max"))
        if maximum is None:
            maximum = max(99, initial)
        if maximum < initial:
            maximum = initial
        _put_track(tracks, {
            "id": ident,
            "label": str(row.get("label") or ident),
            "min": min(0, initial),
            "max": maximum,
            "initial": initial,
            "owner": "shared",
        })
    raw_tables = world.get("tables") or []
    if isinstance(raw_tables, dict):
        raw_tables = list(raw_tables.values())
    for table in raw_tables:
        if not isinstance(table, dict):
            continue
        low = table.get("min")
        high = table.get("max")
        rows = [row for row in table.get("rows") or [] if isinstance(row, dict)]
        path = f"world.tables.{table.get('id') or 'table'}"
        before = len(diagnostics)
        if isinstance(low, int) and isinstance(high, int) and not isinstance(low, bool):
            for suffix, message in coverage_messages(rows, low, high):
                diagnostics.append(_diag(f"{path}{suffix}", message, "COVERAGE"))
        for row in rows:
            if not str(row.get("consumer") or row.get("output") or "").strip():
                diagnostics.append(_diag(f"{path}.{row.get('name') or 'row'}", needs_consumer, "MISSING_REFERENCE"))
        if (
            len(diagnostics) == before
            and isinstance(low, int) and isinstance(high, int)
            and not isinstance(low, bool)
        ):
            span = high - low
            own(str(table.get("id") or "table"), "span", span, f"definitions.tables.{table.get('id') or 'table'}", low=0, high=max(span, 0))
    return climate_ids, condition_ids, authored


def _world_uses(procedures, places, climate_ids, condition_ids) -> dict:
    """Places sitting in a climate, and procedures that read a climate or a condition."""
    uses = {ident: {"places": [], "rules": []} for ident in list(climate_ids) + list(condition_ids)}

    def bucket(ident):
        return uses.setdefault(str(ident), {"places": [], "rules": []})

    for place in places:
        climate = str(place.get("climate") or "")
        if climate and place.get("id") not in bucket(climate)["places"]:
            bucket(climate)["places"].append(place["id"])
    for proc in procedures:
        if not isinstance(proc, dict) or not proc.get("id"):
            continue
        pid = str(proc["id"])
        for ident in climate_ids:
            needles = (
                f"resource.{ident}", f"resource.{ident}.severity",
                f"resource.{ident}.vision", f"resource.{ident}.sanity",
                f"resource.{ident}-vision", f"resource.{ident}-sanity",
            )
            if any(_mentions(proc, needle) for needle in needles) and pid not in bucket(ident)["rules"]:
                bucket(ident)["rules"].append(pid)
        for ident in condition_ids:
            if (_mentions(proc, f"resource.{ident}") or _mentions(proc, f"resource.{ident}.modifier") or _mentions_condition(proc, ident)) and pid not in bucket(ident)["rules"]:
                bucket(ident)["rules"].append(pid)
    return uses


def _mentions(node, needle: str) -> bool:
    if isinstance(node, dict):
        if node.get("ref") == needle:
            return True
        return any(_mentions(child, needle) for child in node.values())
    if isinstance(node, list):
        return any(_mentions(child, needle) for child in node)
    return False


def _mentions_condition(node, ident: str) -> bool:
    if isinstance(node, dict):
        if node.get("op") == "condition" and str(node.get("id") or "") == ident:
            return True
        return any(_mentions_condition(child, ident) for child in node.values())
    if isinstance(node, list):
        return any(_mentions_condition(child, ident) for child in node)
    return False


def _copy_list(body: dict, key: str) -> list:
    raw = body.get(key)
    if not isinstance(raw, list):
        return []
    return [copy.deepcopy(row) for row in raw]


def _section_id(row, fallback) -> str:
    if isinstance(row, dict) and str(row.get("id") or "").strip():
        return str(row["id"])
    return str(fallback)


def _refuse_stored(diagnostics: list, body: dict, key: str, *, root: str = "definitions") -> None:
    """A stored section the runners do not execute is named and not published."""
    raw = body.get(key)
    if _blank_definition(raw):
        return
    message = f"{key} is not executed by this host"
    if isinstance(raw, list):
        rows = list(enumerate(raw))
    elif isinstance(raw, dict):
        rows = [(name, row) for name, row in raw.items()]
    else:
        diagnostics.append(_diag(f"{root}.{key}", message, "NOT_EXECUTABLE"))
        return
    for index, row in rows:
        diagnostics.append(_diag(
            f"{root}.{key}.{_section_id(row, index)}",
            message,
            "NOT_EXECUTABLE",
        ))


def _overlay_rows(base: list, incoming: list) -> list:
    """Keep stored rows. A later row with the same id replaces that row."""
    rows = [copy.deepcopy(row) for row in base]
    index = {
        row.get("id"): at for at, row in enumerate(rows)
        if isinstance(row, dict) and row.get("id")
    }
    for row in incoming:
        if not isinstance(row, dict) or not row.get("id") or row["id"] not in index:
            if isinstance(row, dict) and row.get("id"):
                index[row["id"]] = len(rows)
            rows.append(copy.deepcopy(row))
            continue
        rows[index[row["id"]]] = copy.deepcopy(row)
    return rows


def _unique_procedure(procedures, base: str) -> str:
    """The editor's play id, with a numeric suffix when that id is already taken."""
    taken = {str(row.get("id")) for row in procedures if isinstance(row, dict) and row.get("id")}
    if base not in taken:
        return base
    number = 2
    while f"{base}-{number}" in taken:
        number += 1
    return f"{base}-{number}"


def _slug(text: str) -> str:
    chars = []
    for ch in str(text).strip().lower():
        if ch.isalnum():
            chars.append(ch)
        elif not chars or chars[-1] != "-":
            chars.append("-")
    slug = "".join(chars).strip("-")
    return slug or "play"


def _ensure_resource(resources, ident, initial, low, high, owner) -> None:
    if any(isinstance(row, dict) and row.get("id") == ident for row in resources):
        return
    resources.append({
        "id": ident, "label": ident, "min": low, "max": high,
        "initial": initial, "owner": owner,
    })


def _lower_plays(procedures, resources, templates) -> None:
    """A versioned play becomes a procedure the runner can pay for and resolve."""
    for row in templates:
        if not isinstance(row, dict):
            continue
        ident = str(row.get("id") or "item")
        for ability in row.get("abilities") or []:
            if not isinstance(ability, dict):
                continue
            cost = ability.get("cost") or {}
            effect = ability.get("effect") or {}
            resource = str(cost.get("resource") or "")
            amount = cost.get("amount")
            delta = effect.get("amount")
            if (
                not resource
                or isinstance(amount, bool) or not isinstance(amount, int) or amount < 1
                or isinstance(delta, bool) or not isinstance(delta, int)
            ):
                continue
            _ensure_resource(resources, resource, 0, 0, max(99, amount), "shared")
            # The same id compile_bundle publishes: the item, then the play name.
            proc_id = _unique_procedure(
                procedures, _slug(f"{ident}-{ability.get('id') or ability.get('name') or 'play'}"),
            )
            pool = f"{proc_id}-mark"
            _ensure_resource(resources, pool, 0, min(0, delta), max(99, delta), "shared")
            procedures.append({
                "id": proc_id,
                "label": str(ability.get("name") or proc_id),
                "player_action": True,
                "automation_level": "automated",
                "cost": [{"resource": resource, "amount": amount}],
                "steps": [{"op": "adjust", "resource": pool, "amount": {"lit": delta}}],
            })


def compile_profile(profile: dict) -> dict:
    """One version-2 plan from the saved ruleset. The book is not an input."""
    from .page_checks import NEEDS_CONSUMER, cost_message, coverage_messages

    if not isinstance(profile, dict):
        return {
            "ok": False, "builtin": False, "plan": None, "document": None,
            "diagnostics": [_diag("profile", "a ruleset is a saved profile", "INVALID")],
            "sources": {},
        }
    if _builtin_profile(profile):
        return {"ok": True, "builtin": True, "plan": None, "document": None, "diagnostics": [], "sources": {}}
    body = profile.get("procedures") if isinstance(profile.get("procedures"), dict) else {"version": 1, "procedures": []}
    if "binding_version" in body:
        from . import core_bridge
        found = core_bridge.input_faults(body)
        if found:
            return {
                "ok": False, "builtin": False, "plan": None, "document": None, "sources": {},
                "diagnostics": [_diag(row["path"], row["message"], "INVALID") for row in found],
            }
        body = core_bridge.lower_inputs(body)
    procedures = [copy.deepcopy(row) for row in body.get("procedures") or [] if isinstance(row, dict)]
    resources = [copy.deepcopy(row) for row in body.get("resources") or [] if isinstance(row, dict)]
    sources: dict[str, str] = {}
    diagnostics = []

    def add(resource_id: str, initial, source: str, *, low: int | None = None,
            high: int | None = None, owner: str | None = None) -> None:
        if not resource_id:
            return
        try:
            amount = int(initial)
        except (TypeError, ValueError):
            amount = 0
        sources[resource_id] = source
        for row in resources:
            if row.get("id") == resource_id:
                row["initial"] = amount
                if low is not None:
                    row["min"] = low
                if high is not None:
                    row["max"] = high
                if owner:
                    row["owner"] = owner
                return
        resources.append({
            "id": resource_id, "label": resource_id,
            "min": 0 if low is None else low,
            "max": max(99, amount) if high is None else high,
            "initial": amount, "owner": owner or "personal",
        })

    def own(owner, field, initial, source, *, low=None, high=None) -> None:
        _own_number(resources, sources, owner, field, initial, source, low=low, high=high)

    fields = []
    # Executable sections stored on the procedure document stay on the plan.
    # Sheet tracks and world clocks update a matching id; they do not drop it.
    tracks = _copy_list(body, "tracks")
    zones = _copy_list(body, "zones")
    cards = _copy_list(body, "cards")
    tokens = _copy_list(body, "tokens")
    conditions = _copy_list(body, "conditions")
    events = _copy_list(body, "events")
    facts = copy.deepcopy(body["facts"]) if isinstance(body.get("facts"), list) and body["facts"] else None
    time = copy.deepcopy(body["time"]) if not _blank_definition(body.get("time")) else None
    ends = copy.deepcopy(body["ends"]) if not _blank_definition(body.get("ends")) else None
    stored_sheet = copy.deepcopy(body["sheet"]) if not _blank_definition(body.get("sheet")) else None
    sheet = profile.get("character") if isinstance(profile.get("character"), dict) else {}
    sheet_ids = set()
    for key in ("fields", "tracks"):
        for row in sheet.get(key) or []:
            if isinstance(row, dict) and str(row.get("id") or "").strip():
                sheet_ids.add(str(row["id"]))
    for character in profile.get("characters") or []:
        if not isinstance(character, dict):
            continue
        who = str(character.get("id") or "character")
        # A trait list is the character's. Its count is not a resource named after them.
        for field in character.get("fields") or []:
            if not isinstance(field, dict) or field.get("type") not in (None, "number"):
                continue
            field_id = str(field.get("id") or "").strip()
            if not field_id:
                continue
            own(who, field_id, _whole(field.get("initial"), 0), f"characters.{who}.fields.{field_id}")
        for key, value in character.items():
            if key in sheet_ids or key in ("id", "name", "traits", "gear", "fields"):
                continue
            if isinstance(value, bool) or not isinstance(value, int):
                continue
            own(who, key, value, f"characters.{who}.{key}")
    limits = _apply_sheet(
        profile.get("character"), profile.get("characters"), add, own, tracks, events,
    )
    templates = []
    kit = profile.get("kit") if isinstance(profile.get("kit"), dict) else {}
    for item_id, item in (kit.get("items") or {}).items():
        if not isinstance(item, dict):
            continue
        item_key = str(item.get("id") or item_id)
        if "light" in item and isinstance(item.get("light"), int) and not isinstance(item.get("light"), bool):
            own(item_key, "light", item["light"], f"kit.items.{item_key}.light")
        for play in item.get("plays") or []:
            if not isinstance(play, dict):
                continue
            message = cost_message(play.get("cost"))
            if message:
                diagnostics.append(_diag(f"kit.items.{item_key}.plays", message, "INVALID"))
    places = []
    tables = []
    world = profile.get("world") if isinstance(profile.get("world"), dict) else {}
    procedure_ids = [str(proc.get("id")) for proc in procedures if isinstance(proc, dict) and proc.get("id")]
    climate_ids, condition_ids, authored_places = _compile_world(
        world, tracks, conditions, diagnostics, coverage_messages, NEEDS_CONSUMER, own, procedure_ids,
    )
    _compile_kit(kit, templates, diagnostics)
    for row in templates:
        if isinstance(row, dict) and isinstance(row.get("sides"), int) and not isinstance(row.get("sides"), bool):
            own(str(row.get("id") or "die"), "sides", row["sides"], f"kit.{row.get('kind')}.{row.get('id')}.sides", low=1, high=max(2, int(row["sides"])))
    _lower_plays(procedures, resources, templates)
    templates = []
    for key in ("fields", "templates", "places", "tables"):
        _refuse_stored(diagnostics, body, key)
    _refuse_stored(diagnostics, body, "abilities", root="behaviour")
    for row in conditions:
        if isinstance(row, dict) and "modifier" in row:
            diagnostics.append(_diag(
                f"definitions.conditions.{row.get('id') or 'condition'}.modifier",
                "a condition modifier is not executed by this host",
                "NOT_EXECUTABLE",
            ))
    if diagnostics:
        return {
            "ok": False, "builtin": False, "plan": None, "document": None,
            "diagnostics": diagnostics, "sources": sources,
        }
    ops: set[str] = set()
    for proc in procedures:
        proc.setdefault("automation_level", "automated")
        _step_ops(proc.get("steps"), ops)
    rules = profile.get("rules") if isinstance(profile.get("rules"), dict) else {}
    values = _overlay_rows(_copy_list(body, "values"), _typed_values(rules))
    stored = {}
    if conditions:
        stored["conditions"] = conditions
    if cards:
        stored["cards"] = cards
    if tokens:
        stored["tokens"] = tokens
    instruments = _copy_list(body, "instruments")
    if instruments:
        stored["instruments"] = instruments
    if facts:
        stored["facts"] = facts
    if time is not None:
        stored["time"] = time
    if ends is not None:
        stored["ends"] = ends
    if stored_sheet is not None:
        stored["sheet"] = stored_sheet
    document = {
        "version": 2,
        "id": str(profile.get("id") or "ruleset"),
        "revision": str(body.get("revision") or profile.get("revision") or "1"),
        "catalogue": catalogue_digest(),
        "capabilities": sorted(ops) or ["set"],
        "runtime": "procedure",
        "definitions": {
            "resources": resources,
            "fields": fields,
            "templates": templates,
            "places": places,
            "tables": tables,
            "zones": zones,
            "tracks": tracks,
            **stored,
            **limits,
        },
        "values": values,
        "behaviour": {"procedures": procedures, "abilities": [], "bindings": []},
        "seats": copy.deepcopy(profile.get("layout") or {}),
        "entry": {
            "start": procedures[0]["id"] if procedures else "",
            "actions": [
                row["id"] for row in procedures
                if row.get("id") and not (
                    isinstance(row.get("available"), dict) and row["available"].get("after")
                )
            ],
            "resume": "continue",
        },
        "presentation": {},
    }
    compiled = compile_document(document)
    if body.get("journeys"):
        _judge_journeys(body, compiled, any_written=bool(procedures))
    compiled["builtin"] = False
    compiled["document"] = document
    compiled["sources"] = sources
    compiled["readers"] = _value_readers(procedures, [row["id"] for row in values])
    compiled["uses"] = _world_uses(procedures, authored_places, climate_ids, condition_ids)
    if compiled.get("ok"):
        compiled["binding"] = project_seats(compiled)
        from .book_plan import keep_advice, reading
        book = profile.get("book") if isinstance(profile.get("book"), dict) else {}
        notes = book.get("advice") if isinstance(book.get("advice"), list) else []
        compiled["reading"] = keep_advice(reading(compiled), notes)
    return compiled


def _judge_journeys(body: dict, compiled: dict, *, any_written: bool) -> None:
    """Rust checks the Play tab's rules and turns them into the table's actions.

    A book may hold only those, so having no written procedure is not a fault then.
    """
    from . import core_bridge

    kept = compiled.get("diagnostics") or []
    if not any_written:
        kept = [row for row in kept if row.get("path") not in ("behaviour.procedures", "entry.start")]
    if body["journeys"].get("fight"):
        # The compiled document leaves the fight out, so it cannot know this name.
        kept = [row for row in kept if row.get("message") != "missing reference fight.foes"]
    for row in core_bridge.journeys("diagnose", body):
        kept.append({**_diag(f"procedures.{row['path']}", row["message"], "INVALID"), "repair": row["repair"]})
    compiled["diagnostics"] = kept
    compiled["ok"] = not any(row.get("severity") == "error" for row in kept)


def project_seats(compiled: dict) -> dict:
    """Bind each on-screen component to a plan entry.

    The action list is the plan's public procedures. A required prompt whose
    component is off screen still has a standard answer.
    """
    if not isinstance(compiled, dict):
        return {}
    document = compiled.get("document") if isinstance(compiled.get("document"), dict) else {}
    layout = document.get("seats") if isinstance(document.get("seats"), dict) else {}
    behaviour = document.get("behaviour") if isinstance(document.get("behaviour"), dict) else {}
    procedures = [row for row in behaviour.get("procedures") or [] if isinstance(row, dict)]
    public = offered_actions(compiled)
    prompts = _required_prompts(procedures)
    faces = {}
    for face, zones in layout.items():
        if not isinstance(zones, dict):
            continue
        components = []
        for zone, items in zones.items():
            if not isinstance(items, list):
                continue
            for item in items:
                ident = str(item)
                components.append({
                    "id": ident,
                    "zone": str(zone),
                    "binds": _component_binds(ident, public, procedures),
                })
        # The editor report does not give player procedures to the GM face.
        offered = [] if str(face) == "gm" else list(public)
        if str(face) == "gm":
            for component in components:
                if component["id"] in ("actions", "authored_actions"):
                    component["binds"] = []
        faces[str(face)] = {
            "actions": offered,
            "components": components,
            "fallback": _fallback(components, prompts),
        }
    return faces


def _component_binds(ident: str, public: list, procedures: list) -> list:
    if ident in ("actions", "authored_actions"):
        return list(public)
    if ident == "reactions":
        return [
            str(row["id"]) for row in procedures
            if row.get("id") and str(row["id"]) not in public
        ]
    return []


def _required_prompts(procedures: list) -> list:
    found = []

    def walk(steps, procedure_id):
        for step in steps or []:
            if not isinstance(step, dict):
                continue
            op = step.get("op")
            if op == "choice":
                found.append({
                    "procedure": procedure_id,
                    "kind": "choice",
                    "component": "actions",
                    "prompt": str(step.get("prompt") or ""),
                })
            elif op == "wait" and step.get("optional") is not True:
                kind = str(step.get("kind") or "participant")
                found.append({
                    "procedure": procedure_id,
                    "kind": kind,
                    "component": "reactions" if kind == "reaction" else "actions",
                    "prompt": str(step.get("prompt") or ""),
                })
            for key in ("steps", "then", "else"):
                nested = step.get(key)
                if isinstance(nested, list):
                    walk(nested, procedure_id)

    for proc in procedures:
        walk(proc.get("steps"), str(proc.get("id") or ""))
    return found


def _fallback(components: list, prompts: list) -> list:
    answers = []
    for prompt in prompts:
        covers = {prompt["component"]}
        if prompt["component"] == "actions":
            covers.add("authored_actions")
        visible = any(
            row["id"] in covers and row["zone"] != "off" for row in components
        )
        if visible:
            continue
        answers.append({
            "id": "answer",
            "procedure": prompt["procedure"],
            "kind": prompt["kind"],
            "prompt": prompt["prompt"],
            "binds": [prompt["procedure"]],
        })
    return answers


def offered_actions(compiled: dict) -> list:
    """Procedures a seat can start. A follow-up is called, not offered."""
    if not isinstance(compiled, dict):
        return []
    plan = compiled.get("plan") if isinstance(compiled.get("plan"), dict) else {}
    public = plan.get("public")
    if isinstance(public, list):
        return [str(action) for action in public]
    document = plan.get("document") if isinstance(plan.get("document"), dict) else {}
    return [
        str(row.get("id"))
        for row in document.get("procedures") or []
        if isinstance(row, dict) and row.get("id") and not (
            isinstance(row.get("available"), dict) and row["available"].get("after")
        )
    ]


def compile_document(document: dict) -> dict:
    """A plan, or every diagnostic. An invalid document does not publish."""
    if not isinstance(document, dict):
        return {"ok": False, "diagnostics": [_diag("procedures", "a ruleset is a procedure document", "INVALID")]}
    version = document.get("version")
    if version == 2:
        compiled = _compile_v2(document)
        if compiled.get("ok"):
            blocked = lost_copies(document) + incompatible_versions(document)
            if blocked:
                return {"ok": False, "diagnostics": blocked}
        return compiled
    if version != 1:
        return {"ok": False, "diagnostics": [_diag("procedures.version", "version 1 or 2 is required", "INVALID")]}
    found = publication_errors(document)
    if found:
        diagnostics = []
        for row in found:
            item = dict(row)
            item["code"] = code_for(row)
            diagnostics.append(item)
        return {"ok": False, "diagnostics": diagnostics}
    copies = lost_copies(document)
    foreign = incompatible_versions(document)
    blocked = copies + foreign
    if blocked:
        return {"ok": False, "diagnostics": blocked}
    plan = _plan_from_v1(document)
    return {"ok": True, "digest": plan["digest"], "plan": plan}


def open_draft(document: dict, *, draft_id: str, base_revision: str = "") -> dict:
    """A mutable document. Diagnostics stay on the draft. It is not a plan."""
    compiled = compile_document(document) if isinstance(document, dict) else {"diagnostics": []}
    diagnostics = list(compiled.get("diagnostics") or [])
    return {
        "record": "draft",
        "id": draft_id,
        "base_revision": base_revision,
        "sequence": 0,
        "document": copy.deepcopy(document) if isinstance(document, dict) else document,
        "diagnostics": diagnostics,
        "unresolved": [row["path"] for row in diagnostics],
    }


def edit_draft(draft: dict, document: dict) -> dict:
    """Keep an incomplete document. The edit sequence moves. Nothing is published."""
    if not isinstance(draft, dict) or draft.get("record") != "draft":
        raise ProcedureError("a draft edit starts from a draft")
    compiled = compile_document(document) if isinstance(document, dict) else {"ok": False, "diagnostics": []}
    diagnostics = list(compiled.get("diagnostics") or [])
    return {
        **draft,
        "sequence": int(draft.get("sequence") or 0) + 1,
        "document": copy.deepcopy(document) if isinstance(document, dict) else document,
        "diagnostics": diagnostics,
        "unresolved": [row["path"] for row in diagnostics],
    }


def save_recovery(draft: dict, directory) -> str:
    """Autosave the draft beside the published ruleset, never in its place."""
    if not isinstance(draft, dict) or draft.get("record") != "draft":
        raise ProcedureError("a recovery file is a draft")
    draft_id = str(draft.get("id") or "").strip()
    if not draft_id:
        raise ProcedureError("a recovery file names its draft")
    folder = Path(directory)
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / f"{draft_id}.recovery.json"
    path.write_text(json.dumps(draft, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return str(path)


def load_recovery(directory, draft_id: str) -> dict:
    """The last autosave of this draft. A missing file is not a published ruleset."""
    path = Path(directory) / f"{draft_id}.recovery.json"
    if not path.is_file():
        raise ProcedureError("no recovery file")
    loaded = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(loaded, dict) or loaded.get("record") != "draft" or loaded.get("id") != draft_id:
        raise ProcedureError("the recovery file is not this draft")
    return loaded


def migrate(document: dict, answers: dict | None = None) -> dict:
    """A new draft. Ownership, visibility, and cost timing stay questions until answered.

    A cost is paid when the procedure opens. Any other timing stays unresolved,
    because the host does not pay at another moment.
    """
    chosen = dict(answers or {})
    draft = copy.deepcopy(document)
    draft["revision"] = f"{document.get('revision') or '1'}-draft"
    questions = []
    for resource in draft.get("resources") or []:
        path = f"resources.{resource.get('id')}"
        if path in chosen:
            resource["owner"] = chosen[path]
        if resource.get("owner") not in ("personal", "shared", "party", "opponent", "location", "global"):
            questions.append({"code": "AMBIGUOUS_OWNER", "path": path})
    for proc in draft.get("procedures") or []:
        if proc.get("cost"):
            path = f"procedures.{proc.get('id')}.cost"
            if chosen.get(path) != "open":
                questions.append({"code": "AMBIGUOUS_COST", "path": path})
        for index, step in enumerate(proc.get("steps") or []):
            if step.get("op") != "choice" or step.get("visibility"):
                continue
            path = f"procedures.{proc.get('id')}.steps.{index}.visibility"
            if path in chosen:
                step["visibility"] = chosen[path]
            else:
                questions.append({"code": "AMBIGUOUS_VISIBILITY", "path": path})
    return {"draft": draft, "questions": questions, "publish": not questions}


def publish(document: dict, *, ruleset_id: str) -> dict:
    """An immutable ruleset revision. The digest names the calculation."""
    compiled = compile_document(document)
    if not compiled.get("ok"):
        found = compiled.get("diagnostics") or []
        message = found[0]["message"] if found else "this ruleset cannot be published"
        raise ProcedureError(message, found)
    plan = compiled["plan"]
    return {
        "record": "ruleset",
        "id": ruleset_id,
        "revision": document.get("revision"),
        "digest": plan["digest"],
        "plan": copy.deepcopy(plan),
    }


def scenario_record(scenario_id: str, *, ruleset_digest: str, bindings: dict | None = None) -> dict:
    """Pins a ruleset calculation. Bindings are the scenario's, not the procedure's."""
    bound = copy.deepcopy(bindings or {})
    return {
        "record": "scenario",
        "id": scenario_id,
        "ruleset": ruleset_digest,
        "bindings": bound,
        "digest": digest_of({"ruleset": ruleset_digest, "bindings": bound}),
    }


class PlanStore:
    """Plans are immutable and addressed by digest."""

    def __init__(self):
        self.plans: dict[str, dict] = {}

    def add(self, published: dict) -> None:
        digest = published["digest"]
        if digest not in self.plans:
            self.plans[digest] = copy.deepcopy(published["plan"])

    def pin(self, published: dict, *, campaign_id: str) -> dict:
        """A campaign remembers the digest, not the ruleset's name."""
        _refuse_foreign_catalogue(published["plan"])
        self.add(published)
        return {
            "record": "campaign",
            "id": campaign_id,
            "digest": published["digest"],
            "catalogue": published["plan"]["catalogue_digest"],
            "ruleset": published["id"],
            "revision": published["revision"],
        }

    def resolve(self, pin: dict, procedure_id: str, inputs: dict | None = None, **kwargs):
        plan = self.plans.get(pin.get("digest"))
        if plan is None:
            raise ProcedureError("PLAN_UNAVAILABLE")
        if pin.get("catalogue") and pin["catalogue"] != plan["catalogue_digest"]:
            raise ProcedureError("PLAN_UNAVAILABLE")
        _refuse_foreign_catalogue(plan)
        _require_public(plan, procedure_id)
        return run(
            plan["document"], procedure_id, inputs or {},
            revision=plan["document"].get("revision"), **kwargs,
        )


def _compile_v2(document: dict) -> dict:
    found = diagnose_v2(document)
    if found:
        return {"ok": False, "diagnostics": found}
    lowered = lower_v2(document)
    entry = document.get("entry") if isinstance(document.get("entry"), dict) else {}
    public = None
    if "actions" in entry:
        public = [str(action) for action in (entry.get("actions") or [])]
    # A smaller public list marks those procedures as player actions. An author
    # flag already on the procedure stays when every procedure is public.
    rows = [row for row in (lowered.get("procedures") or []) if isinstance(row, dict)]
    named = {str(entry.get("start") or "")} | set(public or [])
    if public is not None and named and len(named) < len(rows):
        for row in rows:
            row["player_action"] = row.get("id") in named
    plan = _plan_from_v1(lowered, public=public)
    return {"ok": True, "digest": plan["digest"], "plan": plan}


def _require_public(plan: dict, procedure_id: str) -> None:
    """An external start may only name a procedure the entry publishes."""
    public = plan.get("public")
    if public is None or procedure_id in public:
        return
    known = {row.get("id") for row in plan.get("document", {}).get("procedures") or [] if isinstance(row, dict)}
    if procedure_id in known:
        raise ProcedureError("not a public entry")


# Keys both the version-1 runner and the Rust executor read while playing.
# Anything else in definitions is refused, so a plan cannot publish without it.
_EXECUTED_DEFINITIONS = {
    "resources", "tracks", "zones", "cards", "tokens", "conditions",
    "time", "ends", "events", "sheet", "facts", "values", "instruments",
}


def _blank_definition(value) -> bool:
    if value is None:
        return True
    if isinstance(value, str) and not value.strip():
        return True
    if isinstance(value, (list, dict)) and not value:
        return True
    return False


def _unexecutable_definitions(document: dict) -> list:
    """A section the runners do not execute names its path and is not published."""
    diags = []
    definitions = document.get("definitions") if isinstance(document.get("definitions"), dict) else {}
    for key, value in definitions.items():
        if key in _EXECUTED_DEFINITIONS or _blank_definition(value):
            continue
        if isinstance(value, list):
            for index, row in enumerate(value):
                ident = row.get("id") if isinstance(row, dict) and row.get("id") else index
                diags.append(_diag(
                    f"definitions.{key}.{ident}",
                    f"{key} is not executed by this host",
                    "NOT_EXECUTABLE",
                ))
        else:
            diags.append(_diag(
                f"definitions.{key}",
                f"{key} is not executed by this host",
                "NOT_EXECUTABLE",
            ))
    for row in definitions.get("conditions") or []:
        if isinstance(row, dict) and "modifier" in row:
            diags.append(_diag(
                f"definitions.conditions.{row.get('id') or 'condition'}.modifier",
                "a condition modifier is not executed by this host",
                "NOT_EXECUTABLE",
            ))
    behaviour = document.get("behaviour") if isinstance(document.get("behaviour"), dict) else {}
    for index, row in enumerate(behaviour.get("abilities") or []):
        ident = row.get("id") if isinstance(row, dict) and row.get("id") else index
        diags.append(_diag(
            f"behaviour.abilities.{ident}",
            "abilities are not executed by this host",
            "NOT_EXECUTABLE",
        ))
    return diags


def diagnose_v2(document: dict) -> list:
    diags = []
    if not isinstance(document, dict):
        return [_diag("procedures", "a ruleset is a procedure document", "INVALID")]
    allowed = {
        "version", "id", "revision", "catalogue", "capabilities", "runtime",
        "definitions", "values", "behaviour", "seats", "entry", "presentation",
    }
    for key in document:
        if key not in allowed:
            diags.append(_diag(f"procedures.{key}", f"unknown field {key}", "UNKNOWN_FIELD"))
    if document.get("version") != 2:
        diags.append(_diag("procedures.version", "version 2 is required", "INVALID"))
    if not str(document.get("id") or "").strip():
        diags.append(_diag("procedures.id", "a document id is required", "INVALID"))
    if not str(document.get("revision") or "").strip():
        diags.append(_diag("procedures.revision", "a ruleset revision is required", "INVALID"))
    if document.get("runtime") != "procedure":
        diags.append(_diag("procedures.runtime", "runtime must be procedure", "INVALID"))
    if document.get("catalogue") != catalogue_digest():
        diags.append(_diag("procedures.catalogue", "the catalogue digest does not match this host", "PLAN_UNAVAILABLE"))
    capabilities = document.get("capabilities")
    if not isinstance(capabilities, list) or not capabilities:
        diags.append(_diag("procedures.capabilities", "name the operations this document requires", "INVALID"))
        capabilities = []
    known = set(OPS)
    for op in capabilities:
        if op not in known:
            diags.append(_diag(f"procedures.capabilities.{op}", f"{op} is not in the published catalogue", "UNKNOWN_OPERATION"))
    behaviour = document.get("behaviour") if isinstance(document.get("behaviour"), dict) else {}
    procedures = behaviour.get("procedures")
    if not isinstance(procedures, list) or not procedures:
        diags.append(_diag("behaviour.procedures", "a ruleset needs a procedure", "INVALID"))
        procedures = []
    entry = document.get("entry") if isinstance(document.get("entry"), dict) else {}
    start = str(entry.get("start") or "")
    ids = [row.get("id") for row in procedures if isinstance(row, dict)]
    if not start or start not in ids:
        diags.append(_diag("entry.start", "the entry names a procedure in this document", "MISSING_REFERENCE"))
    for action in entry.get("actions") or []:
        if action not in ids:
            diags.append(_diag(f"entry.actions.{action}", "missing reference " + str(action), "MISSING_REFERENCE"))
    if entry.get("resume") not in (None, "continue", "restart"):
        diags.append(_diag("entry.resume", "resume is continue or restart", "INVALID"))
    for proc in procedures:
        if not isinstance(proc, dict):
            continue
        for step in proc.get("steps") or []:
            if isinstance(step, dict) and step.get("op") not in capabilities:
                diags.append(_diag(
                    f"procedures.{proc.get('id')}.steps",
                    f"{step.get('op')} is not a capability of this document",
                    "UNKNOWN_OPERATION",
                ))
    diags.extend(_unexecutable_definitions(document))
    if not diags:
        lowered = lower_v2(document)
        for row in publication_errors(lowered):
            item = dict(row)
            item["code"] = code_for(row)
            diags.append(item)
    return diags


def lower_v2(document: dict) -> dict:
    """The version 1 plan keeps each procedure's automation level."""
    definitions = document.get("definitions") if isinstance(document.get("definitions"), dict) else {}
    behaviour = document.get("behaviour") if isinstance(document.get("behaviour"), dict) else {}
    procedures = []
    for proc in behaviour.get("procedures") or []:
        procedures.append(dict(proc) if isinstance(proc, dict) else proc)
    lowered = document_from_parts(
        procedures,
        revision=str(document.get("revision") or "1"),
        definitions=definitions,
    )
    values = document.get("values")
    if isinstance(values, list) and values:
        lowered["values"] = copy.deepcopy(values)
    if any(isinstance(slot, dict) and "source" in slot
           for proc in procedures if isinstance(proc, dict) for slot in proc.get("inputs") or []):
        lowered["binding_version"] = 2
    return lowered


def _typed_values(rules: dict) -> list:
    rows = []
    for key, value in rules.items():
        if key == "procedures" or not isinstance(key, str):
            continue
        row = _one_value(key, value)
        if row:
            rows.append(row)
    return rows


def _one_value(key: str, value):
    if isinstance(value, bool):
        return {"id": key, "type": "switch", "initial": value}
    if isinstance(value, int):
        return {"id": key, "type": "number", "initial": value}
    if isinstance(value, list) and all(isinstance(item, str) for item in value):
        return {"id": key, "type": "list", "initial": list(value)}
    if isinstance(value, str):
        count, _, sides = value.partition("d")
        if count.isdigit() and sides.isdigit() and int(count) >= 1 and int(sides) >= 2:
            return {"id": key, "type": "dice", "initial": value}
    if (
        isinstance(value, dict) and value
        and all(isinstance(item, int) and not isinstance(item, bool) for item in value.values())
    ):
        return {"id": key, "type": "table", "initial": {str(name): item for name, item in value.items()}}
    return None


def _value_readers(procedures: list, ids: list) -> dict:
    """Only executable value references establish a dependency."""
    found = {item: [] for item in ids}

    def walk(node, procedure_id):
        if isinstance(node, dict):
            ref = node.get("ref")
            if isinstance(ref, str) and ref.startswith("value."):
                readers = found.get(ref[6:])
                if readers is not None and procedure_id not in readers:
                    readers.append(procedure_id)
            for key, child in node.items():
                if key != "lit":
                    walk(child, procedure_id)
        elif isinstance(node, list):
            for child in node:
                walk(child, procedure_id)

    for proc in procedures:
        if isinstance(proc, dict) and proc.get("id"):
            walk(proc, str(proc["id"]))
    return found


def document_from_parts(procedures: list, *, revision: str, definitions: dict) -> dict:
    """Copy every definition the runners execute. Callers refuse the rest first."""
    return document(
        procedures,
        revision=revision,
        resources=definitions.get("resources"),
        tracks=definitions.get("tracks"),
        zones=definitions.get("zones"),
        cards=definitions.get("cards"),
        tokens=definitions.get("tokens"),
        conditions=definitions.get("conditions"),
        time=definitions.get("time"),
        ends=definitions.get("ends"),
        events=definitions.get("events"),
        sheet=definitions.get("sheet"),
        facts=definitions.get("facts"),
        values=definitions.get("values"),
        instruments=definitions.get("instruments"),
    )


def halve_then_add(total: int, bonus: int, rounding: str = "floor") -> int:
    """Floor the half, then add. 7 and 2 make 5, not 4."""
    halved = _calc("half", [total], rounding)
    return _calc("add", [halved, bonus], rounding)


def halve_of_sum(total: int, bonus: int, rounding: str = "floor") -> int:
    """Add first, then floor the half. 7 and 2 make 4."""
    return _calc("half", [_calc("add", [total, bonus], rounding)], rounding)


def select_values(rows: list, *, owner=None, zone=None, place=None, tag=None,
                  key: str = "id", take: str = "all", empty: str = "none", chooser=None) -> dict:
    """Filter, then sort by the declared key and the instance id."""
    chosen = []
    for row in rows:
        if owner is not None and row.get("owner") != owner:
            continue
        if zone is not None and row.get("zone") != zone:
            continue
        if place is not None and (row.get("location") or {}).get("place") != place:
            continue
        if tag is not None and tag not in (row.get("tags") or []):
            continue
        chosen.append(row)
    chosen.sort(key=lambda row: (row.get(key), row.get("id")))
    if not chosen:
        return {"taken": [], "empty": empty}
    if take == "first":
        taken = chosen[:1]
    elif take == "all":
        taken = list(chosen)
    elif take == "ask":
        return {"taken": [], "empty": empty, "ask": [row["id"] for row in chosen]}
    elif take == "random":
        if chooser is None:
            raise ProcedureError("random needs a chooser")
        taken = [chosen[chooser(len(chosen))]]
    else:
        raise ProcedureError(f"unknown selection {take}")
    return {"taken": taken, "empty": None}


def aggregate(rows: list, how: str, *, field: str | None = None, fallback=None,
              symbol: str | None = None, group: str | None = None) -> dict:
    """Empty count and sum are zero. Empty minimum and maximum need a fallback."""
    if how == "count":
        return {"value": len(rows)}
    if how == "sum":
        total = 0
        for row in rows:
            amount = row.get(field) if field else 0
            if isinstance(amount, bool) or not isinstance(amount, int):
                raise ProcedureError("a boolean is not a number")
            total += amount
        return {"value": total}
    if how == "distinct":
        return {"value": len({row.get(field) for row in rows})}
    if how in ("min", "max"):
        values = [row[field] for row in rows if field in row and row[field] is not None]
        if not values:
            if fallback is None:
                raise ProcedureError("empty aggregate needs a fallback")
            return {"value": fallback}
        return {"value": min(values) if how == "min" else max(values)}
    if how == "symbols":
        count = 0
        for row in rows:
            count += sum(1 for icon in row.get("icons") or [] if icon == symbol)
        return {"value": count}
    if how == "group":
        groups: dict = {}
        for row in rows:
            groups.setdefault(row.get(group), []).append(row["id"])
        return {"value": groups}
    raise ProcedureError(f"unknown aggregate {how}")


def make_type(type_id: str, fields: list) -> dict:
    return {"record": "type", "id": type_id, "fields": copy.deepcopy(fields)}


def make_definition(definition_id: str, type_id: str, *, label: str, fields=None, abilities=None) -> dict:
    return {
        "record": "definition",
        "id": definition_id,
        "type": type_id,
        "label": label,
        "fields": copy.deepcopy(fields or {}),
        "abilities": copy.deepcopy(abilities or []),
    }


def make_instance(instance_id: str, definition_id: str, *, owner: str, controller: str | None = None,
                  fields=None, uses=None, location=None, effects=None) -> dict:
    return {
        "record": "instance",
        "id": instance_id,
        "definition": definition_id,
        "owner": owner,
        "controller": controller if controller is not None else owner,
        "fields": copy.deepcopy(fields or {}),
        "uses": uses,
        "location": copy.deepcopy(location),
        "effects": copy.deepcopy(effects or []),
        "zone": None,
    }


def seat_bindings(*, actor, source, owner, controller, target, seat) -> dict:
    """The six seats of a check. Writing one does not write the others."""
    return {
        "actor": actor,
        "source": source,
        "owner": owner,
        "controller": controller,
        "target": target,
        "seat": seat,
    }


def make_zone(zone_id: str, *, owner: str, kinds: list, capacity: int | None = None, audience: str = "public") -> dict:
    return {
        "record": "zone",
        "id": zone_id,
        "owner": owner,
        "kinds": list(kinds),
        "capacity": capacity,
        "audience": audience,
        "members": [],
    }


def make_relation(relation_id: str, source: str, dest: str, role: str) -> dict:
    return {"record": "relation", "id": relation_id, "source": source, "dest": dest, "role": role}


def rename_definition(definition: dict, label: str) -> dict:
    """A new label. The id, and every reference to it, stay."""
    renamed = copy.deepcopy(definition)
    renamed["label"] = label
    return renamed


def duplicate_definition(definition: dict) -> dict:
    """New ids for the definition and its abilities. External names stay."""
    copy_of = copy.deepcopy(definition)
    owned = {copy_of["id"]}
    for ability in copy_of.get("abilities") or []:
        if isinstance(ability, dict) and ability.get("id"):
            owned.add(ability["id"])
    mapping = {old: _fresh(old) for old in owned}
    _rewrite(copy_of, mapping, owned)
    return copy_of


def _fresh(old: str) -> str:
    if old.endswith("-copy"):
        return old + "-2"
    return old + "-copy"


def _rewrite(node, mapping: dict, owned: set) -> None:
    if isinstance(node, dict):
        for key, value in list(node.items()):
            if isinstance(value, str) and value in owned:
                node[key] = mapping[value]
            else:
                _rewrite(value, mapping, owned)
    elif isinstance(node, list):
        for index, value in enumerate(node):
            if isinstance(value, str) and value in owned:
                node[index] = mapping[value]
            else:
                _rewrite(value, mapping, owned)


class World:
    """Definitions, instances, and one primary zone each."""

    def __init__(self):
        self.types: dict[str, dict] = {}
        self.definitions: dict[str, dict] = {}
        self.instances: dict[str, dict] = {}
        self.zones: dict[str, dict] = {}
        self.relations: list[dict] = []
        self.places: dict[str, str] = {}
        self.pinned: set[str] = set()

    def save(self) -> dict:
        """Owner, uses, place, and effects are part of the instance, not the definition."""
        return {
            "types": copy.deepcopy(self.types),
            "definitions": copy.deepcopy(self.definitions),
            "instances": copy.deepcopy(self.instances),
            "zones": copy.deepcopy(self.zones),
            "relations": copy.deepcopy(self.relations),
            "places": copy.deepcopy(self.places),
            "pinned": sorted(self.pinned),
        }

    @classmethod
    def load(cls, data: dict) -> "World":
        world = cls()
        world.types = copy.deepcopy(data.get("types") or {})
        world.definitions = copy.deepcopy(data.get("definitions") or {})
        world.instances = copy.deepcopy(data.get("instances") or {})
        world.zones = copy.deepcopy(data.get("zones") or {})
        world.relations = copy.deepcopy(data.get("relations") or [])
        world.places = copy.deepcopy(data.get("places") or {})
        world.pinned = set(data.get("pinned") or [])
        return world

    def add_type(self, row: dict) -> None:
        self.types[row["id"]] = row

    def add_definition(self, row: dict) -> None:
        self.definitions[row["id"]] = row

    def add_instance(self, row: dict) -> None:
        self.instances[row["id"]] = copy.deepcopy(row)

    def add_zone(self, row: dict) -> None:
        self.zones[row["id"]] = copy.deepcopy(row)

    def place(self, instance_id: str, zone_id: str) -> None:
        inst = self.instances[instance_id]
        zone = self.zones[zone_id]
        definition = self.definitions.get(inst["definition"])
        kind = definition["type"] if definition else inst.get("kind")
        if zone["kinds"] and kind not in zone["kinds"]:
            raise ProcedureError("WRONG_KIND")
        if zone["capacity"] is not None and instance_id not in zone["members"] and len(zone["members"]) >= zone["capacity"]:
            raise ProcedureError("ZONE_FULL")
        for other in self.zones.values():
            if instance_id in other["members"]:
                other["members"].remove(instance_id)
        zone["members"].append(instance_id)
        inst["zone"] = zone_id

    def retire_definition(self, definition_id: str) -> None:
        """A later edition may drop a definition. Pinned instances keep their id."""
        self.definitions.pop(definition_id, None)

    def name_place(self, place_id: str, name: str) -> None:
        """A map label. LocationRef keeps the place id."""
        self.places[place_id] = name

    def pin_definition(self, definition_id: str) -> None:
        if definition_id not in self.definitions:
            raise ProcedureError("MISSING_REFERENCE")
        self.pinned.add(definition_id)

    def write_fields(self, definition_id: str, fields: dict) -> None:
        if definition_id in self.pinned:
            raise ProcedureError("PINNED_DEFINITION")
        self.definitions[definition_id]["fields"] = copy.deepcopy(fields)

    def rename(self, definition_id: str, label: str) -> None:
        self.definitions[definition_id]["label"] = label

    def set_controller(self, instance_id: str, controller: str) -> None:
        """Decisions follow the controller. Ownership, and the inventory, stay."""
        self.instances[instance_id]["controller"] = controller

    def inventory(self, owner: str) -> list:
        return [row["id"] for row in self.instances.values() if row["owner"] == owner]

    def incoming(self, definition_id: str) -> list:
        return [row["id"] for row in self.instances.values() if row["definition"] == definition_id]

    def author_delete(self, definition_id: str, replacement: str | None = None) -> list:
        """Incoming links stay until a replacement is named."""
        links = self.incoming(definition_id)
        if links and not replacement:
            raise ProcedureError("UNRESOLVED_REFERENCE")
        if replacement:
            if replacement not in self.definitions:
                raise ProcedureError("MISSING_REFERENCE")
            for instance_id in links:
                self.instances[instance_id]["definition"] = replacement
        self.definitions.pop(definition_id, None)
        return links

    def publish_check(self) -> None:
        if any(row["definition"] not in self.definitions for row in self.instances.values()):
            raise ProcedureError("UNRESOLVED_REFERENCE")

    def leave_play(self, instance_id: str) -> None:
        """Drop the primary zone and the slots, then follow each marker, or change nothing."""
        if instance_id not in self.instances:
            raise ProcedureError("MISSING_REFERENCE")
        attachments = [
            row for row in self.relations
            if row["role"] == "attached" and row["source"] == instance_id
        ]
        for row in attachments:
            self._marker_destination(row)
        snapshot = self.save()
        try:
            self._clear_zone(instance_id)
            self.relations = [
                row for row in self.relations
                if not (row["role"] == "occupies" and row["source"] == instance_id)
            ]
            pending = [row for row in self.relations if row["role"] == "attached" and row["source"] == instance_id]
            self.relations = [row for row in self.relations if row not in pending]
            for row in pending:
                if row["policy"] == "expire":
                    self._clear_zone(row["dest"])
                else:
                    self.place(row["dest"], self._marker_destination(row))
        except Exception:
            self._restore(snapshot)
            raise

    def _marker_destination(self, row: dict) -> str:
        policy = row.get("policy")
        if policy not in ("return", "move", "expire"):
            raise ProcedureError("MARKER_POLICY")
        if policy == "expire":
            return ""
        if row.get("to"):
            if row["to"] not in self.zones:
                raise ProcedureError("MARKER_POLICY")
            return row["to"]
        if policy == "return":
            owner = self.instances[row["dest"]]["owner"]
            for zone in self.zones.values():
                if zone["owner"] == owner:
                    return zone["id"]
        raise ProcedureError("MARKER_POLICY")

    def _clear_zone(self, instance_id: str) -> None:
        for zone in self.zones.values():
            if instance_id in zone["members"]:
                zone["members"].remove(instance_id)
        self.instances[instance_id]["zone"] = None

    def _restore(self, data: dict) -> None:
        loaded = World.load(data)
        self.__dict__ = loaded.__dict__

    def relate(self, source: str, dest: str, role: str, **extra) -> dict:
        if role == "contains" and self._reaches(dest, source):
            raise ProcedureError("CONTAINMENT_CYCLE")
        row = make_relation(f"{source}:{role}:{dest}", source, dest, role)
        row.update(extra)
        self.relations.append(row)
        return row

    def _reaches(self, start: str, goal: str) -> bool:
        seen = set()
        pile = [start]
        while pile:
            current = pile.pop()
            if current == goal:
                return True
            if current in seen:
                continue
            seen.add(current)
            for row in self.relations:
                if row["role"] == "contains" and row["source"] == current:
                    pile.append(row["dest"])
        return False


def sample_v1() -> dict:
    """The pair and the gap. Two procedures, one captured roll, one pure difference."""
    pair = construct(
        "pair", "Read a pair",
        [
            {"op": "roll", "as": "dice", "count": {"lit": 2}, "sides": 20},
            {"op": "set", "name": "high", "type": "number", "value": {"read": "dice", "reading": "highest"}},
            {"op": "set", "name": "sum", "type": "number", "value": {"read": "dice", "reading": "sum"}},
        ],
        outputs=[{"name": "high", "type": "number"}, {"name": "sum", "type": "number"}],
    )
    gap = construct(
        "gap", "Read the gap",
        [{"op": "set", "name": "difference", "type": "number",
          "value": {"calc": "sub", "of": [{"ref": "input.left"}, {"ref": "input.right"}]}}],
        inputs=[{"name": "left", "type": "number"}, {"name": "right", "type": "number"}],
        outputs=[{"name": "difference", "type": "number"}],
    )
    return document([pair, gap], revision="sample-1")
