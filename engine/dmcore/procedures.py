"""Procedures: what a ruleset does.

A ruleset is procedures, the resources and state they share, and how a turn is
structured. A procedure says when it is available, who can start it, what it
costs, what it reads, who decides, how it resolves, and what changes. Dice,
cards, and tokens are instruments a step may use. A step may use none.

The document is checked before it runs. Values carry a type, a scope, a
lifetime, and a visibility. A reference that does not match is rejected, and
the diagnostic names the control that owns it. The runner suspends for a
choice, another participant, or a reaction, then resumes. What was committed
stays committed. A captured roll keeps its original faces, and a later reading
uses the faces it has now.
"""

from __future__ import annotations

import copy
import hashlib
import json
from typing import Any

from .resolution import can_afford, checked_add, margin as shared_margin


VERSION = 1

TYPES = ("number", "boolean", "entity", "collection", "roll", "card", "token", "condition", "text", "face")
SCOPES = ("procedure", "parent", "turn", "encounter", "session", "campaign")
LIFETIMES = ("temporary", "retained", "persistent")
VISIBILITY = ("public", "owner", "selected", "gm")
OWNERS = ("personal", "shared", "party", "opponent", "location", "global")
TARGETS = ("self", "ally", "opponent", "object", "everyone", "random")
STATUSES = (
    "running", "waiting_choice", "waiting_participant", "waiting_reaction",
    "waiting_step", "waiting_roll", "completed", "cancelled", "refused",
)
OPS = (
    "roll", "read", "compare", "set", "adjust", "condition", "choice", "wait",
    "call", "repeat", "branch", "commit", "cancel", "draw", "shuffle", "move",
    "place", "amend",
    "face", "pool", "react", "strike", "reveal", "search", "exchange", "exhaust", "ready", "token_draw",
    "token_transfer", "token_face", "token_return", "effect", "emit", "end",
    "advance", "unlock", "target", "reroll",
)
MODES = ("sum", "highest", "lowest", "successes", "pool")
ROUNDS = ("floor", "ceil", "nearest", "even", "zero")
CALCS = ("add", "sub", "mul", "div", "half", "cap", "min", "max", "eq", "gt", "lt", "gte", "lte")
READINGS = (
    "highest", "lowest", "sum", "difference", "count", "successes", "margin",
    "faces", "hit", "width", "height", "symbols",
)
PILE_READINGS = ("count", "digest", "icons", "ungrounded")
MATCH_READINGS = ("matching",)

_DOC_KEYS = {
    "version", "binding_version", "revision", "resources", "tracks", "conditions", "zones", "dice", "pools", "pool", "blows", "cards",
    "tokens", "procedures", "time", "ends", "events", "sheet",     "presents", "facts", "values",
    # Named dice. A seated roll draws these faces instead of a plain dN.
    "instruments",
    # Travel, growth, talk, world, kit, fights and card play. The Rust core
    # checks this section and turns it into procedures when a table opens.
    "journeys",
}
_PROC_KEYS = {
    "id", "label", "player_action", "automation_level", "inputs", "outputs", "actor", "available", "cost", "reads",
    "steps", "visibility", "group", "when", "sources", "target",
}
_STEP_COMMON = {"op", "as", "scope", "lifetime", "visibility", "label", "source", "version"}
_STEP_KEYS = {
    "roll": _STEP_COMMON | {
        "count", "sides", "mode", "instrument", "difficulty", "again", "cancel_ones",
        "botch", "marginal_at", "complete_at", "exceptional_at", "success_at",
        "modifiers", "against", "extra", "keep", "keep_n", "explode", "zero",
        "family", "call", "with",
    },
    "read": _STEP_COMMON | {"roll", "reading", "at"},
    "compare": _STEP_COMMON | {"left", "right", "lower_wins"},
    "set": _STEP_COMMON | {"name", "value", "type"},
    "adjust": _STEP_COMMON | {"resource", "by", "track", "amount", "set", "target"},
    "condition": _STEP_COMMON | {"id", "target", "duration", "remove"},
    "choice": _STEP_COMMON | {"options", "type", "participant", "participants", "prompt", "external", "name_as", "write"},
    "wait": _STEP_COMMON | {"kind", "procedure", "optional", "prompt"},
    "call": _STEP_COMMON | {"procedure", "inputs", "max_depth"},
    "repeat": _STEP_COMMON | {"max", "steps", "stop_when", "over"},
    "branch": _STEP_COMMON | {"when", "then", "else"},
    "commit": _STEP_COMMON,
    "cancel": _STEP_COMMON | {"refund", "stop"},
    "draw": _STEP_COMMON | {"from", "to", "count", "reshuffle_from"},
    "shuffle": _STEP_COMMON | {"zone", "into"},
    "move": _STEP_COMMON | {"card", "from", "to"},
    "place": _STEP_COMMON | {"card", "new", "zone", "label", "text", "cites", "keep_cites", "gap", "icons"},
    "amend": _STEP_COMMON | {"card", "label", "text", "cites", "keep_cites", "gap", "icons"},
    "face": _STEP_COMMON | {"die", "index", "attribute", "resource", "picked", "clear", "new", "sides"},
    "pool": _STEP_COMMON | {"gives"},
    "react": _STEP_COMMON | {"die", "blow", "attribute", "cost", "defence"},
    "strike": _STEP_COMMON | {"attribute", "damage", "ac", "sides", "cost", "auto_hit", "auto_miss", "penalty"},
    "reveal": _STEP_COMMON | {"card", "zone"},
    "search": _STEP_COMMON | {"zone", "card"},
    "exchange": _STEP_COMMON | {"left", "right"},
    "exhaust": _STEP_COMMON | {"card"},
    "ready": _STEP_COMMON | {"card"},
    "token_draw": _STEP_COMMON | {"from", "reveal"},
    "token_transfer": _STEP_COMMON | {"token", "to"},
    "token_face": _STEP_COMMON | {"token", "face"},
    "token_return": _STEP_COMMON | {"token", "to"},
    "effect": _STEP_COMMON | {
        "id", "priority", "while", "listen", "resource", "add", "duration",
        "when_other", "owner", "on_expire", "replace",
    },
    "emit": _STEP_COMMON | {"event", "for", "payload"},
    "end": _STEP_COMMON | {"outcome"},
    "advance": _STEP_COMMON | {"track", "amount", "target"},
    "unlock": _STEP_COMMON | {"ability", "target"},
    "target": _STEP_COMMON | {"who", "of"},
    "reroll": _STEP_COMMON | {"roll", "count", "indices", "success_at", "sides"},
}

# A family roll reads these. Anything else on the step is an argument the
# call would ignore, so the document is refused instead of run.
_FAMILY_IGNORED = (
    "difficulty", "again", "cancel_ones", "botch", "marginal_at", "complete_at",
    "exceptional_at", "success_at", "modifiers", "extra", "keep", "keep_n", "explode",
)
_DIFFICULTY_KEYS = ("dc", "difficulty", "ac", "target")


class ProcedureError(ValueError):
    def __init__(self, message: str, diagnostics: list | None = None):
        super().__init__(message)
        self.diagnostics = diagnostics or []


def vocabulary() -> dict:
    """The bound operations a designer can pick. No free-text expressions."""
    return {
        "version": VERSION,
        "types": list(TYPES),
        "scopes": list(SCOPES),
        "lifetimes": list(LIFETIMES),
        "visibility": list(VISIBILITY),
        "owners": list(OWNERS),
        "targets": list(TARGETS),
        "ops": list(OPS),
        "modes": list(MODES),
        "rounds": list(ROUNDS),
        "calcs": list(CALCS),
        "readings": list(READINGS),
        "templates": ["fear", "storyteller", "dicebound", "diceless", "lantern"],
    }


def _diag(path: str, message: str) -> dict:
    return {"path": path, "message": message, "severity": "error"}


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


_EXTERNAL_KEYS = {"domain", "allowed", "audience", "timeout", "continuation"}


def _declared_domain(domain) -> bool:
    """A named set of answers. A single hidden difficulty is not a domain."""
    if domain == "integer":
        return True
    if not isinstance(domain, dict) or domain.get("type") != "integer":
        return False
    for key in domain:
        if key not in ("type", "min", "max"):
            return False
    if "min" in domain and not _is_int(domain["min"]):
        return False
    if "max" in domain and not _is_int(domain["max"]):
        return False
    return True


def _answer_space(step: dict) -> bool:
    """Allowed results, or a declared domain the answer must fall in."""
    if isinstance(step.get("options"), list) and step["options"]:
        return True
    external = step.get("external")
    if not isinstance(external, dict):
        return False
    allowed = external.get("allowed")
    if isinstance(allowed, list) and allowed:
        return True
    return _declared_domain(external.get("domain"))


def _id(value: Any, path: str, diags: list) -> str:
    text = str(value or "").strip()
    if not text or len(text) > 64 or any(ch.isspace() for ch in text):
        diags.append(_diag(path, "needs a short name with no spaces"))
    return text


def _unknown(row: dict, path: str, allowed: set, diags: list) -> None:
    for key in row:
        if key not in allowed:
            diags.append(_diag(f"{path}.{key}", f"unknown field {key}"))


_SHEET_NAMED = frozenset({
    "field", "track", "skill", "action", "investigative", "modifier", "stat", "attribute",
    "entry",
})
_SHEET_FLAGS = frozenset({
    "fate_points", "stress", "retrieve_bonus", "hp", "max_hp", "surges", "hit_dice",
})


def _fact_ids(rows) -> set:
    found = set()
    for row in rows or []:
        if isinstance(row, str) and row:
            found.add(row)
        elif isinstance(row, dict) and row.get("id"):
            found.add(str(row["id"]))
    return found


def _sheet_binding(sheet, path: str, diags: list) -> None:
    """Reject unknown or empty resource.sheet shapes."""
    if sheet is None:
        return
    if not isinstance(sheet, dict) or len(sheet) != 1:
        diags.append(_diag(path, "sheet needs one binding"))
        return
    kind, value = next(iter(sheet.items()))
    if kind in _SHEET_NAMED:
        if not isinstance(value, str) or not str(value).strip():
            diags.append(_diag(path, "sheet needs a named field"))
        return
    if kind in _SHEET_FLAGS:
        if value is not True:
            diags.append(_diag(path, "sheet flag must be true"))
        return
    diags.append(_diag(path, "unknown sheet binding"))


def _symbol_name(at) -> str:
    """The authored symbol a reading counts. Blank faces are counted as ``blank``."""
    name = at.get("lit") if isinstance(at, dict) else at
    return name if isinstance(name, str) else ""


def _value_type(node: Any, env: dict, path: str, diags: list) -> str:
    """The type of a bound value. A designer picks a reference, a literal, or an arithmetic op."""
    if not isinstance(node, dict):
        diags.append(_diag(path, "a value is a literal, a reference, a reading, or arithmetic"))
        return "number"
    if "lit" in node:
        lit = node["lit"]
        declared = node.get("type")
        if declared is not None and declared not in TYPES:
            diags.append(_diag(path + ".type", "unknown value type"))
        if declared:
            return declared
        if isinstance(lit, bool):
            return "boolean"
        if _is_int(lit) or isinstance(lit, float):
            return "number"
        if isinstance(lit, str):
            return "entity"
        if isinstance(lit, list):
            return "collection"
        diags.append(_diag(path, "this literal needs a type"))
        return "number"
    if "ref" in node:
        name = str(node["ref"])
        if name not in env:
            diags.append(_diag(path, f"missing reference {name}"))
            return "number"
        if node.get("reading") is not None:
            reading = node.get("reading")
            if reading in MATCH_READINGS:
                if not name.startswith("resource."):
                    diags.append(_diag(path, "a matching reading needs a resource"))
                if not node.get("at"):
                    diags.append(_diag(path + ".at", "a matching reading needs the digest"))
            else:
                if reading not in PILE_READINGS:
                    diags.append(_diag(path + ".reading", "unknown reading"))
                if name.startswith("aim.zone."):
                    if reading != "icons":
                        diags.append(_diag(path, "an opposed pile reading is icons"))
                    at = node.get("at")
                    if not isinstance(at, dict) or not isinstance(at.get("lit"), str) or not at.get("lit"):
                        diags.append(_diag(path + ".at", "name the opposed icon"))
                elif not (name.startswith("zone.") or name.startswith("card.")):
                    diags.append(_diag(path, "a pile reading needs a zone or a card"))
                if reading == "icons" and not node.get("at"):
                    diags.append(_diag(path + ".at", "an icon reading needs the icon name"))
            return "number"
        return env[name]
    if "read" in node:
        roll = str(node["read"])
        have = env.get(roll)
        if have != "roll" and not (isinstance(have, str) and have.startswith("roll")):
            if roll not in env:
                diags.append(_diag(path, f"missing reference {roll}"))
            elif env.get(roll) not in ("roll", "card", "token"):
                diags.append(_diag(path, f"{roll} is not a captured result"))
        reading = node.get("reading", "sum")
        if reading not in READINGS:
            diags.append(_diag(path + ".reading", "unknown reading"))
        if reading == "symbols" and not _symbol_name(node.get("at")):
            diags.append(_diag(path + ".at", "name the symbol to count, or blank"))
        return "collection" if reading == "faces" else "number"
    if "all" in node or "any" in node:
        key = "all" if "all" in node else "any"
        parts = node.get(key)
        if not isinstance(parts, list) or not parts:
            diags.append(_diag(f"{path}.{key}", "a requirement needs a condition"))
        else:
            for index, part in enumerate(parts):
                kind = _value_type(part, env, f"{path}.{key}.{index}", diags)
                if kind != "boolean":
                    diags.append(_diag(f"{path}.{key}.{index}", "a requirement must be boolean"))
        return "boolean"
    if "calc" in node:
        op = node.get("calc")
        if op not in CALCS:
            diags.append(_diag(path + ".calc", "unknown arithmetic"))
        args = node.get("of") or []
        if not isinstance(args, list) or not args:
            diags.append(_diag(path + ".of", "arithmetic needs a value"))
        else:
            for index, arg in enumerate(args):
                kind = _value_type(arg, env, f"{path}.of.{index}", diags)
                if op in ("eq", "gt", "lt", "gte", "lte"):
                    continue
                if kind not in ("number",):
                    diags.append(_diag(f"{path}.of.{index}", "arithmetic takes numbers"))
        rounding = node.get("round")
        if rounding is not None and rounding not in ROUNDS:
            diags.append(_diag(path + ".round", "rounding is floor, ceil, nearest, even, or zero"))
        if op in ("eq", "gt", "lt", "gte", "lte"):
            return "boolean"
        return "number"
    if "not" in node or "fact" in node or "below" in node:
        return "boolean"
    diags.append(_diag(path, "a value is a literal, a reference, a reading, or arithmetic"))
    return "number"


def _facts(node: Any, sign: bool, found: list) -> None:
    if not isinstance(node, dict):
        return
    if "all" in node and isinstance(node["all"], list):
        for part in node["all"]:
            _facts(part, sign, found)
    elif "any" in node and isinstance(node["any"], list):
        for part in node["any"]:
            _facts(part, sign, found)
    elif "not" in node:
        _facts(node["not"], not sign, found)
    elif "fact" in node:
        found.append((str(node["fact"]), sign))


def _contradicts(node: Any) -> bool:
    found: list = []
    _facts(node, True, found)
    yes = {name for name, sign in found if sign}
    no = {name for name, sign in found if not sign}
    return bool(yes & no)


def diagnose(document: dict) -> list:
    """Every static problem, each one pointing at the control that owns it."""
    diags: list = []
    if not isinstance(document, dict):
        return [_diag("procedures", "a ruleset is a procedure document")]
    _unknown(document, "procedures", _DOC_KEYS, diags)
    if document.get("version") != VERSION:
        diags.append(_diag("procedures.version", f"version {VERSION} is required"))
    if not str(document.get("revision") or "").strip():
        diags.append(_diag("procedures.revision", "a ruleset revision is required"))
    if _names_sources(document):
        from . import core_bridge
        diags.extend(_diag(row["path"], row["message"]) for row in core_bridge.input_faults(document))

    resources: dict[str, dict] = {}
    for index, row in enumerate(document.get("resources") or []):
        path = f"resources.{index}"
        if not isinstance(row, dict):
            diags.append(_diag(path, "a resource needs an id"))
            continue
        _unknown(row, path, {
            "id", "label", "min", "max", "initial", "owner", "sheet", "other_write",
            "type", "visibility", "missing", "read", "aside", "each", "out_at",
        }, diags)
        rid = _id(row.get("id"), path + ".id", diags)
        if rid in resources:
            diags.append(_diag(path, "duplicate resource"))
        resources[rid] = row
        owner = row.get("owner", "personal")
        if owner not in OWNERS:
            diags.append(_diag(path + ".owner", "unknown ownership"))
        if "type" in row and row.get("type") != "number":
            diags.append(_diag(path + ".type", "expected a number"))
        if "visibility" in row and row.get("visibility") not in ("public", "owner", "gm"):
            diags.append(_diag(path + ".visibility", "choose everyone, this character, or the GM"))
        initial = row.get("initial", 0)
        maximum = row.get("max", initial)
        if not all(_is_int(n) for n in (initial, maximum, row.get("min", 0))):
            diags.append(_diag(path, "amounts are whole numbers"))
        elif initial > maximum or initial < int(row.get("min", 0) or 0):
            diags.append(_diag(path + ".initial", "the starting amount does not fit"))
        if "other_write" in row and type(row["other_write"]) is not bool:
            diags.append(_diag(path + ".other_write", "choose a personal resource and a boolean permission"))
        elif row.get("other_write") is True and owner != "personal":
            diags.append(_diag(path + ".other_write", "choose a personal resource and a boolean permission"))
        _sheet_binding(row.get("sheet"), path + ".sheet", diags)
        if row.get("sheet") is not None and owner != "personal":
            diags.append(_diag(path + ".sheet", "a sheet binding requires a personal resource"))
        if "missing" in row and row.get("missing") not in ("optional", "required"):
            diags.append(_diag(path + ".missing", "keep the starting value or require the sheet"))
        if "read" in row and row.get("read") not in ("seed", "execution", "linked"):
            diags.append(_diag(
                path + ".read", "seed once, read the sheet at execution, or keep the number on the sheet"))
        elif row.get("read") == "linked" and isinstance(row.get("sheet"), dict) and (
                {"modifier", "retrieve_bonus"} & set(row["sheet"])):
            diags.append(_diag(
                path + ".read", "this sheet number is worked out from others, so an action cannot change it"))
        if ("missing" in row or "read" in row) and row.get("sheet") is None:
            diags.append(_diag(path, "missing and read need a sheet binding"))

    for index, row in enumerate(document.get("facts") or []):
        path = f"facts.{index}"
        if isinstance(row, str):
            _id(row, path, diags)
        elif isinstance(row, dict):
            _unknown(row, path, {"id", "label", "type"}, diags)
            _id(row.get("id"), path + ".id", diags)
            if "type" in row and row.get("type") != "fact":
                diags.append(_diag(path + ".type", "expected a fact"))
        else:
            diags.append(_diag(path, "a fact needs a name"))

    tracks = {}
    for index, row in enumerate(document.get("tracks") or []):
        path = f"tracks.{index}"
        if isinstance(row, dict) and row.get("id"):
            tid = _id(row["id"], path + ".id", diags)
            if tid in tracks:
                diags.append(_diag(path, "duplicate track"))
            tracks[tid] = row
            lo, start, hi = row.get("min", 0), row.get("initial", 0), row.get("max")
            if not _is_int(lo) or not _is_int(start) or start < lo or (
                hi is not None and (not _is_int(hi) or start > hi)
            ):
                diags.append(_diag(path, "check the starting value and track bounds"))
            if "owner" in row and row.get("owner") not in ("personal", "shared"):
                diags.append(_diag(path + ".owner", "a track is shared unless it belongs to each character"))
            if "other_write" in row and type(row["other_write"]) is not bool:
                diags.append(_diag(path + ".other_write", "choose a personal track and a boolean permission"))
            elif row.get("other_write") is True and row.get("owner") != "personal":
                diags.append(_diag(path + ".other_write", "choose a personal track and a boolean permission"))
        else:
            diags.append(_diag(path, "a track needs an id"))

    for index, row in enumerate(document.get("zones") or []):
        path = f"zones.{index}"
        if not isinstance(row, dict):
            diags.append(_diag(path, "a zone needs an id"))
            continue
        _unknown(row, path, {"id", "initial", "owner", "visibility", "opposed_icons", "starts"}, diags)
        _id(row.get("id"), path + ".id", diags)
        if "owner" in row and not str(row.get("owner") or "").strip():
            diags.append(_diag(path + ".owner", "unknown ownership"))
        visibility = row.get("visibility")
        if visibility is not None and visibility not in VISIBILITY:
            diags.append(_diag(path + ".visibility", "unknown visibility"))
        if "opposed_icons" in row:
            icons = row.get("opposed_icons")
            if (row.get("owner") != "personal" or (visibility or "owner") != "owner"
                    or not isinstance(icons, list) or not icons):
                diags.append(_diag(path + ".opposed_icons", "choose icons on an owner-visible personal pile"))
            else:
                seen = set()
                for icon in icons:
                    name = _id(icon, path + ".opposed_icons", diags)
                    if name in seen:
                        diags.append(_diag(path + ".opposed_icons", "duplicate icon"))
                    seen.add(name)
        if "starts" in row:
            starts = row.get("starts")
            if row.get("owner") != "personal" or not isinstance(starts, dict):
                diags.append(_diag(path + ".starts", "choose starting cards for each actor on a personal pile"))
            else:
                for actor, cards in starts.items():
                    _id(actor, path + ".starts", diags)
                    if not isinstance(cards, list):
                        diags.append(_diag(path + ".starts", "starting cards are a list"))
                        continue
                    # A starting deck may hold copies of one card, as a shared pile may.
                    for card in cards:
                        name = card.get("id") if isinstance(card, dict) else card
                        _id(name, path + ".starts", diags)
    for index, row in enumerate(document.get("cards") or []):
        path = f"cards.{index}"
        if isinstance(row, str):
            _id(row, path, diags)
            continue
        if not isinstance(row, dict):
            diags.append(_diag(path, "a card needs an id"))
            continue
        _unknown(row, path, {"id", "label", "icons", "cites", "gap", "text", "plays"}, diags)
        _id(row.get("id"), path + ".id", diags)

    dice_ids = set()
    for index, row in enumerate(document.get("dice") or []):
        path = f"dice.{index}"
        if not isinstance(row, dict):
            diags.append(_diag(path, "a die needs an id, a cap, and faces"))
            continue
        _unknown(row, path, {"id", "cap", "faces", "sheet"}, diags)
        did = _id(row.get("id"), path + ".id", diags)
        if did in dice_ids:
            diags.append(_diag(path, "duplicate die"))
        dice_ids.add(did)
        cap = row.get("cap")
        if not _is_int(cap) or int(cap) < 1:
            diags.append(_diag(path + ".cap", "a die needs a positive cap"))
            cap = 0
        if row.get("sheet"):
            continue
        faces = row.get("faces")
        if not isinstance(faces, list) or not faces:
            diags.append(_diag(path + ".faces", "a die needs at least one face"))
            continue
        for face_index, face in enumerate(faces):
            face_path = f"{path}.faces.{face_index}"
            if not isinstance(face, dict):
                diags.append(_diag(face_path, "a face is blank or a map of attributes"))
                continue
            total = 0
            for name, count in face.items():
                if not str(name).strip() or any(ch.isspace() for ch in str(name)):
                    diags.append(_diag(face_path, "a face attribute needs a short name"))
                if not _is_int(count) or int(count) < 1:
                    diags.append(_diag(f"{face_path}.{name}", "a face shows a positive pip count"))
                else:
                    total += int(count)
            if cap and total > int(cap):
                diags.append(_diag(face_path, f"a face may hold at most {int(cap)} points"))

    procedures = document.get("procedures")
    if document.get("journeys") is not None:
        from . import core_bridge
        try:
            diags.extend(
                {**_diag(row["path"], row["message"]), "repair": row["repair"]}
                for row in core_bridge.journeys("diagnose", document)
            )
        except ProcedureError as exc:
            diags.append(_diag("journeys", str(exc)))
    if procedures == [] and document.get("journeys"):
        return diags
    if not isinstance(procedures, list) or not procedures:
        diags.append(_diag("procedures", "a ruleset needs a procedure"))
        return diags

    by_id: dict[str, dict] = {}
    known = {
        str(row.get("id")): row
        for row in procedures
        if isinstance(row, dict) and row.get("id")
    }
    calls: dict[str, list] = {}
    for index, proc in enumerate(procedures):
        path = f"procedures.{index}"
        if not isinstance(proc, dict):
            diags.append(_diag(path, "a procedure is a document"))
            continue
        _unknown(proc, path, _PROC_KEYS, diags)
        if "player_action" in proc and not isinstance(proc["player_action"], bool):
            diags.append(_diag(path + ".player_action", "choose player action or internal call"))
        if "target" in proc and (proc.get("target") != "other_actor" or proc.get("player_action") is not True):
            diags.append(_diag(path + ".target", "select another scene actor on a player action"))
        pid = _id(proc.get("id"), path + ".id", diags)
        path = f"procedures.{pid or index}"
        if pid in by_id:
            diags.append(_diag(path + ".id", "a procedure name is used twice"))
        by_id[pid] = proc
        if not str(proc.get("label") or "").strip():
            diags.append(_diag(path + ".label", "a procedure needs a label"))
        level = proc.get("automation_level")
        if level is not None and level not in ("automated", "assisted", "adjudicated", "manual"):
            diags.append(_diag(
                path + ".automation_level",
                "automation is automated, assisted, adjudicated or manual",
            ))
        for field in ("group", "when"):
            if field in proc and not isinstance(proc[field], str):
                diags.append(_diag(path + "." + field, f"a procedure {field} is text"))
        if proc.get("available") and _contradicts(proc.get("available")):
            diags.append(_diag(path + ".available", "these conditions contradict each other"))
        env: dict[str, str] = {}
        for inp in proc.get("inputs") or []:
            if not isinstance(inp, dict):
                diags.append(_diag(path + ".inputs", "an input needs a name and a type"))
                continue
            name = str(inp.get("name") or "")
            kind = inp.get("type")
            if kind not in TYPES:
                diags.append(_diag(f"{path}.inputs.{name or '?'}", "unknown input type"))
                kind = "number"
            if inp.get("scope") is not None and inp.get("scope") not in SCOPES:
                diags.append(_diag(f"{path}.inputs.{name}.scope", "unknown scope"))
            if inp.get("lifetime") is not None and inp.get("lifetime") not in LIFETIMES:
                diags.append(_diag(f"{path}.inputs.{name}.lifetime", "unknown lifetime"))
            if inp.get("visibility") is not None and inp.get("visibility") not in VISIBILITY:
                diags.append(_diag(f"{path}.inputs.{name}.visibility", "unknown visibility"))
            env[f"input.{name}"] = kind or "number"
            env[name] = kind or "number"
        for read in proc.get("reads") or []:
            if isinstance(read, dict) and read.get("name"):
                env[f"parent.{read['name']}"] = read.get("type") or "number"
                env[str(read["name"])] = read.get("type") or "number"
        for rid in resources:
            env[f"resource.{rid}"] = "number"
            # The aimed seat's own number. The acting seat's resource is separate.
            env[f"aim.resource.{rid}"] = "number"
        for row in document.get("values") or []:
            if isinstance(row, dict) and row.get("id"):
                env[f"value.{row['id']}"] = {
                    "number": "number", "switch": "boolean", "list": "collection",
                    "dice": "entity", "table": "collection",
                }.get(row.get("type"), "number")
        for tid in tracks:
            env[f"track.{tid}"] = "number"
        if (document.get("journeys") or {}).get("fight"):
            env["fight.foes"] = "number"
        for zone in document.get("zones") or []:
            if isinstance(zone, dict) and zone.get("id"):
                env[f"zone.{zone['id']}"] = "collection"
                env[f"aim.zone.{zone['id']}"] = "collection"
        for card in document.get("cards") or []:
            if isinstance(card, dict) and card.get("id"):
                env[f"card.{card['id']}"] = "card"
            elif isinstance(card, str):
                env[f"card.{card}"] = "card"
        if proc.get("player_action") and proc.get("available") is not None:
            guard = proc["available"]
            if isinstance(guard, dict) and any(key in guard for key in ("calc", "all", "any")):
                if _value_type(guard, env, path + ".available", diags) != "boolean":
                    diags.append(_diag(path + ".available", "a requirement must be boolean"))
            for kind, message in (
                ("aim.zone.", "an opposed pile is read when the action resolves"),
                ("aim.resource.", "another seat's number is read when the action resolves"),
            ):
                if _mentions_opposed(guard, kind):
                    diags.append(_diag(path + ".available", message))
        for cost in proc.get("cost") or []:
            cpath = path + ".cost"
            if not isinstance(cost, dict) or cost.get("resource") not in resources:
                diags.append(_diag(cpath, "the cost names a resource that does not exist"))
                continue
            amount = cost.get("amount", 1)
            if not _is_int(amount) or amount < 1:
                diags.append(_diag(cpath + ".amount", "a cost is a positive amount"))
            else:
                maximum = int(resources[cost["resource"]].get("max", amount) or amount)
                if amount > maximum:
                    diags.append(_diag(cpath, "this cost can never be paid"))
        steps = proc.get("steps")
        if not isinstance(steps, list) or not steps:
            diags.append(_diag(path + ".steps", "a procedure has no steps"))
            steps = []
        assigned: set[str] = set()
        calls[pid] = []
        _walk_steps(steps, env, assigned, calls[pid], f"{path}.steps", diags, resources, known, tracks)
        for out in proc.get("outputs") or []:
            if not isinstance(out, dict) or out.get("type") not in TYPES:
                diags.append(_diag(path + ".outputs", "an output needs a name and a type"))
                continue
            name = str(out.get("name") or "")
            if name not in assigned and name not in env:
                diags.append(_diag(f"{path}.outputs.{name}", "this output is never produced"))
            elif name in env and env[name] != out["type"] and not (
                out["type"] == "number" and env[name] == "boolean"
            ):
                # A boolean stored from a comparison is not a number output.
                if env.get(name) != out["type"]:
                    diags.append(_diag(
                        f"{path}.outputs.{name}",
                        f"this output is {env.get(name)}, and the procedure says {out['type']}",
                    ))

    _cycles(calls, diags)
    return diags


def _mentions_opposed(node, kind) -> bool:
    if isinstance(node, dict):
        if "lit" in node:
            return False
        ref = node.get("ref")
        if isinstance(ref, str) and ref.startswith(kind):
            return True
        return any(_mentions_opposed(value, kind) for value in node.values())
    if isinstance(node, list):
        return any(_mentions_opposed(item, kind) for item in node)
    return False


_NESTED_STEPS = ("steps", "then", "else", "body")


def publication_errors(document: dict) -> list:
    """What stops a book being published: :func:`diagnose`, a summed total nobody uses, and
    a player action no player could ever use.

    A single run stays free to roll and look, as a rehearsal of one step does.
    """
    diags = diagnose(document)
    rows = document.get("procedures") if isinstance(document, dict) else None
    for proc in rows if isinstance(rows, list) else []:
        steps = proc.get("steps") if isinstance(proc, dict) else None
        if isinstance(steps, list):
            _refuse_sum_without_difficulty(proc, steps, f"procedures.{proc.get('id')}.steps", diags)
    if any(isinstance(proc, dict) and proc.get("player_action") is True for proc in rows or []):
        from . import core_bridge
        diags.extend(_diag(row["path"], row["message"]) for row in core_bridge.unplayable(document))
    return diags


def _refuse_sum_without_difficulty(proc: dict, steps: list, path: str, diags: list) -> None:
    """The Rust compiler's rule: a summed total has to reach something.

    Storing it under a name does not use it. A procedure that only rolls shows
    its total to the table.
    """
    rolls: list[tuple[str, str]] = []
    stored: list[tuple[str, set]] = []
    used = {str(out["name"]) for out in proc.get("outputs") or []
            if isinstance(out, dict) and out.get("name")}

    def refs(node) -> set:
        if isinstance(node, dict):
            named = {node[key] for key in ("ref", "read") if isinstance(node.get(key), str)}
            return named.union(*(refs(value) for value in node.values()))
        if isinstance(node, list):
            return set().union(*(refs(value) for value in node))
        return set()

    def walk(rows: list, at: str) -> int:
        count = 0
        for index, step in enumerate(rows):
            count += 1
            if not isinstance(step, dict):
                continue
            here, read = f"{at}.{index}", set()
            for key, value in step.items():
                if key in _NESTED_STEPS and isinstance(value, list):
                    count += walk(value, f"{here}.{key}")
                else:
                    read |= refs(value)
            if (step.get("op") == "roll" and step.get("mode") in (None, "sum")
                    and "against" not in step and step.get("instrument") != "family"
                    and step.get("lifetime") in (None, "temporary")):
                rolls.append((here, str(step.get("as") or "")))
            if step.get("op") in ("read", "reroll") and isinstance(step.get("roll"), str):
                used.add(step["roll"])
            if step.get("op") == "set" and isinstance(step.get("name"), str):
                stored.append((step["name"], read))
            else:
                used.update(read)
        return count

    if walk(steps, path) < 2:
        return
    grew = True
    while grew:
        before = len(used)
        for name, read in stored:
            if name in used:
                used.update(read)
        grew = len(used) > before
    for here, name in rolls:
        if not any(item == name or item.startswith(name + ".") for item in used):
            diags.append(_diag(
                here, "a sum roll without a difficulty needs a comparison or another use for its total"))


def _walk_steps(steps, env, assigned, calls, path, diags, resources, procedures=None, tracks=None) -> None:
    tracks = tracks or {}
    if not isinstance(steps, list):
        diags.append(_diag(path, "steps are a list"))
        return
    for index, step in enumerate(steps):
        at = f"{path}.{index}"
        if not isinstance(step, dict) or step.get("op") not in OPS:
            diags.append(_diag(at + ".op", "unknown operation"))
            continue
        allowed = _STEP_KEYS[step["op"]]
        _unknown(step, at, allowed, diags)
        op = step["op"]
        if op == "roll":
            _value_type(step.get("count") or {"lit": 1}, env, at + ".count", diags)
            if step.get("mode") is not None and step["mode"] not in MODES and step.get("instrument") not in ("storyteller", "family"):
                diags.append(_diag(at + ".mode", "unknown die reading"))
            if step.get("instrument") == "family":
                if not str(step.get("family") or "").strip() or not str(step.get("call") or "").strip():
                    diags.append(_diag(at, "a family roll names its ruleset and its call"))
                passed = step.get("with") or {}
                if not isinstance(passed, dict):
                    diags.append(_diag(at + ".with", "a family roll passes named values"))
                else:
                    for key, node in passed.items():
                        _value_type(node, env, f"{at}.with.{key}", diags)
                for key in _FAMILY_IGNORED:
                    if key in step:
                        diags.append(_diag(at + "." + key, "ignored argument " + key))
                named = passed if isinstance(passed, dict) else {}
                if "against" in step and not any(key in named for key in _DIFFICULTY_KEYS):
                    diags.append(_diag(at + ".against", "ignored argument against"))
            name = str(step.get("as") or "")
            if not name:
                diags.append(_diag(at + ".as", "a roll needs a name"))
            else:
                env[name] = "roll"
                assigned.add(name)
            for mod_index, mod in enumerate(step.get("modifiers") or []):
                if isinstance(mod, dict):
                    _value_type(mod.get("value"), env, f"{at}.modifiers.{mod_index}", diags)
            if "against" in step:
                _value_type(step["against"], env, at + ".against", diags)
        elif op == "set":
            kind = step.get("type") or _value_type(step.get("value"), env, at + ".value", diags)
            if step.get("type") and step["type"] not in TYPES:
                diags.append(_diag(at + ".type", "unknown value type"))
            else:
                _value_type(step.get("value"), env, at + ".value", diags)
            name = str(step.get("name") or step.get("as") or "")
            if name:
                env[name] = kind if kind in TYPES else "number"
                assigned.add(name)
        elif op == "read":
            _value_type({"read": step.get("roll"), "reading": step.get("reading", "sum"),
                         "at": step.get("at")}, env, at, diags)
            if step.get("as"):
                env[str(step["as"])] = "number"
                assigned.add(str(step["as"]))
        elif op == "compare":
            left = _value_type(step.get("left"), env, at + ".left", diags)
            right = _value_type(step.get("right"), env, at + ".right", diags)
            if left != right:
                diags.append(_diag(at, "the two sides are different kinds of value"))
            if step.get("as"):
                env[str(step["as"])] = "number"
                assigned.add(str(step["as"]))
        elif op == "choice":
            external = step.get("external")
            if external is not None:
                if not isinstance(external, dict):
                    diags.append(_diag(at + ".external", "an external decision is typed"))
                else:
                    _unknown(external, at + ".external", _EXTERNAL_KEYS, diags)
                    if "domain" in external and not _declared_domain(external.get("domain")):
                        diags.append(_diag(
                            at + ".external.domain",
                            "a domain is a declared set of answers",
                        ))
                    if not _answer_space(step):
                        diags.append(_diag(
                            at + ".external",
                            "an external decision names allowed results or a declared domain",
                        ))
            elif "write" not in step and (not isinstance(step.get("options"), list) or not step["options"]):
                diags.append(_diag(at + ".options", "a choice needs options"))
            kind = step.get("type") or "boolean"
            if kind not in TYPES:
                diags.append(_diag(at + ".type", "unknown value type"))
            if step.get("as"):
                env[str(step["as"])] = kind
                assigned.add(str(step["as"]))
            if step.get("name_as"):
                env[str(step["name_as"])] = "entity"
                assigned.add(str(step["name_as"]))
            seats = step.get("participants")
            if seats is not None and (
                not isinstance(seats, list) or len(seats) < 2
                or any(not isinstance(seat, str) or not seat.strip() for seat in seats)
            ):
                diags.append(_diag(at + ".participants", "a simultaneous choice names at least two seats"))
        elif op == "place" and step.get("new") is True:
            if step.get("as"):
                env[str(step["as"])] = "card"
                assigned.add(str(step["as"]))
        elif op == "call":
            callee = str(step.get("procedure") or "")
            calls.append((callee, bool(step.get("max_depth"))))
            if not callee:
                diags.append(_diag(at + ".procedure", "name the procedure to run"))
            inputs = step.get("inputs") or {}
            if not isinstance(inputs, dict):
                diags.append(_diag(at + ".inputs", "inputs are named values"))
            else:
                for key, value in inputs.items():
                    _value_type(value, env, f"{at}.inputs.{key}", diags)
            callee_proc = (procedures or {}).get(callee) if callee else None
            if isinstance(callee_proc, dict):
                mapped = inputs if isinstance(inputs, dict) else {}
                for spec in callee_proc.get("inputs") or []:
                    if isinstance(spec, dict) and "source" in spec:
                        continue
                    if isinstance(spec, dict) and spec.get("name") and spec["name"] not in mapped:
                        diags.append(_diag(
                            at + ".inputs." + str(spec["name"]),
                            "map the input " + str(spec["name"]),
                        ))
                for out in callee_proc.get("outputs") or []:
                    if isinstance(out, dict) and out.get("name"):
                        # Two calls to one procedure are told apart by the call's own name.
                        own = [f"{step['as']}.{out['name']}"] if step.get("as") else []
                        for produced in (*own, str(out["name"])):
                            env[produced] = out.get("type") or "number"
                            assigned.add(produced)
                if step.get("as"):
                    env[str(step["as"])] = "number"
                    assigned.add(str(step["as"]))
            if step.get("max_depth") is not None and (
                not _is_int(step["max_depth"]) or not 1 <= step["max_depth"] <= 32
            ):
                diags.append(_diag(at + ".max_depth", "depth is from 1 to 32"))
        elif op == "repeat":
            if not _is_int(step.get("max")) or not 1 <= int(step.get("max") or 0) <= 32:
                diags.append(_diag(at + ".max", "repetition needs a bound from 1 to 32"))
            if "stop_when" in step:
                _value_type(step["stop_when"], env, at + ".stop_when", diags)
            if "over" in step:
                kind = _value_type(step["over"], env, at + ".over", diags)
                if kind != "collection":
                    diags.append(_diag(at + ".over", "repeat over a collection"))
                if step.get("as"):
                    env[str(step["as"])] = "entity"
                    assigned.add(str(step["as"]))
            _walk_steps(step.get("steps") or [], env, assigned, calls, at + ".steps", diags, resources, procedures, tracks)
        elif op == "branch":
            when = step.get("when")
            _value_type(when, env, at + ".when", diags) if not isinstance(when, dict) or "fact" not in when else None
            if isinstance(when, dict) and when.get("lit") is False and step.get("then"):
                diags.append(_diag(at + ".then", "this branch can never run"))
            if isinstance(when, dict) and when.get("lit") is True and step.get("else"):
                diags.append(_diag(at + ".else", "this branch can never run"))
            _walk_steps(step.get("then") or [], env, assigned, calls, at + ".then", diags, resources, procedures, tracks)
            _walk_steps(step.get("else") or [], env, assigned, calls, at + ".else", diags, resources, procedures, tracks)
        elif op in ("adjust", "advance"):
            if step.get("target") == "party":
                pass
            elif step.get("target") == "other":
                if op == "advance":
                    target = tracks.get(step.get("track")) or {}
                    if target.get("owner") != "personal" or target.get("other_write") is not True:
                        diags.append(_diag(at + ".target", "allow another seat to write this personal track"))
                else:
                    target = resources.get(step.get("resource")) or {}
                    if ("track" in step or target.get("owner") != "personal"
                            or target.get("other_write") is not True):
                        diags.append(_diag(at + ".target", "allow another seat to write this personal resource"))
            if op == "advance" and not step.get("track"):
                diags.append(_diag(at + ".track", "choose a track"))
            if step.get("track") and "track." + str(step["track"]) not in env:
                diags.append(_diag(at + ".track", "missing reference " + str(step["track"])))
            if step.get("resource") and step["resource"] not in resources:
                diags.append(_diag(at + ".resource", "missing reference " + str(step.get("resource"))))
            if "amount" in step and not (op == "advance" and _is_int(step["amount"])):
                _value_type(step["amount"], env, at + ".amount", diags)
        elif op == "face":
            if step.get("resource") and step["resource"] not in resources:
                diags.append(_diag(at + ".resource", "missing reference " + str(step["resource"])))
        elif op == "reroll":
            _value_type({"read": step.get("roll"), "reading": "sum"}, env, at, diags)
        elif op == "target":
            if step.get("who") not in TARGETS:
                diags.append(_diag(at + ".who", "unknown target"))
            if step.get("as"):
                env[str(step["as"])] = "collection" if step.get("who") == "everyone" else "entity"
                assigned.add(str(step["as"]))
        elif op == "wait":
            if step.get("kind") not in ("reaction", "participant", "choice", "before", "after"):
                diags.append(_diag(
                    at + ".kind",
                    "a wait is a choice, a participant, a reaction, or a before or after window",
                ))
            if step.get("procedure"):
                calls.append((str(step["procedure"]), True))


def _cycles(calls: dict, diags: list) -> None:
    visiting: set[str] = set()
    done: set[str] = set()

    def walk(pid: str) -> None:
        if pid in done or pid not in calls:
            return
        if pid in visiting:
            return
        visiting.add(pid)
        for callee, bounded in calls.get(pid, []):
            if not callee:
                continue
            if callee not in calls:
                diags.append(_diag(f"procedures.{pid}", f"missing reference {callee}"))
                continue
            if callee in visiting and not bounded:
                diags.append(_diag(
                    f"procedures.{pid}",
                    f"{pid} calls {callee} with no depth bound",
                ))
            elif callee not in done:
                walk(callee)
        visiting.discard(pid)
        done.add(pid)

    for pid in list(calls):
        walk(pid)


def normalize(document: dict) -> dict:
    """A detached copy, or the first diagnostic if the document cannot run."""
    found = diagnose(document)
    if found:
        raise ProcedureError(found[0]["message"], found)
    return copy.deepcopy(document)


def _names_sources(document: dict) -> bool:
    """True when the document says where an action's numbers come from. Rust checks it."""
    return "binding_version" in document or any(
        isinstance(slot, dict) and "source" in slot
        for proc in document.get("procedures") or [] if isinstance(proc, dict)
        for slot in proc.get("inputs") or []
    )


def runnable(document: dict) -> dict:
    """The document a table plays: checked, with each chosen number source resolved."""
    checked = normalize(document)
    if "binding_version" not in checked:
        return checked
    from . import core_bridge
    return normalize(core_bridge.lower_inputs(checked))


# --- authoring: configure, compose, and construct write the same document ---


def construct(proc_id: str, label: str, steps: list, *, inputs=None, outputs=None,
              cost=None, available=None, reads=None, actor="self") -> dict:
    proc = {
        "id": proc_id, "label": label, "actor": actor, "steps": steps,
        "inputs": inputs or [], "outputs": outputs or [],
    }
    if cost:
        proc["cost"] = cost
    if available:
        proc["available"] = available
    if reads:
        proc["reads"] = reads
    return proc


def duplicate(procedure: dict, new_id: str, label: str | None = None) -> dict:
    copy_of = copy.deepcopy(procedure)
    copy_of["id"] = new_id
    if label:
        copy_of["label"] = label
    return copy_of


def compose(proc_id: str, label: str, calls: list) -> dict:
    """A procedure whose steps are published procedures."""
    steps = []
    for index, call in enumerate(calls):
        step = {"op": "call", "procedure": call["procedure"], "as": call.get("as") or f"part{index}"}
        if call.get("inputs"):
            step["inputs"] = call["inputs"]
        if call.get("max_depth"):
            step["max_depth"] = call["max_depth"]
        steps.append(step)
    return construct(proc_id, label, steps)


NO_INCOMING_ATTACK = "You have no incoming attack"


def unaffordable_pool(attribute: str, need: int, have: int) -> str:
    """The catalog sentence for a reaction the seat's pool cannot pay."""
    short = int(need) - int(have)
    return (
        f"Your dice this round don't cover the {attribute} x{short} that needs. "
        "Roll the next round to try again."
    )


def document(procedures: list, *, revision="1", resources=None, tracks=None,
             zones=None, dice=None, pools=None, pool=None, blows=None, cards=None, tokens=None,
             conditions=None, time=None, ends=None, events=None, sheet=None,
             presents=None, facts=None, values=None, instruments=None) -> dict:
    doc = {"version": VERSION, "revision": revision, "procedures": procedures}
    for key, value in (
        ("resources", resources), ("tracks", tracks), ("zones", zones),
        ("dice", dice), ("pools", pools), ("pool", pool), ("blows", blows),
        ("cards", cards), ("tokens", tokens), ("conditions", conditions),
        ("time", time), ("ends", ends), ("events", events), ("sheet", sheet),
        ("presents", presents), ("facts", facts), ("values", values),
        ("instruments", instruments),
    ):
        if value is not None:
            doc[key] = value
    return doc


def _num(name: str, value: int, kind: str = "number") -> dict:
    return {"name": name, "type": kind} if value is None else {"lit": value, "type": kind}


def configure(template: str, **params) -> dict:
    """Tune a published mechanic. The result is the same document construct() writes."""
    if template == "fear":
        return fear_document(**params)
    if template == "diceless":
        return diceless_document(**params)
    if template == "dicebound":
        return dicebound_document(**params)
    if template == "lantern":
        return lantern_document(**params)
    if template == "storyteller":
        return storyteller_document(params)
    raise ProcedureError(f"unknown template {template}")


def fear_document(*, intensity: int = 3, will: int = 2) -> dict:
    """Resolve Fear: a character, an intensity, and a source.

    Returns whether it was resisted, how much sanity was lost, and which
    condition was applied. A card, an encounter, or another procedure calls
    it by those names.
    """
    resolve = construct(
        "resolve_fear", "Resolve Fear",
        inputs=[
            {"name": "character", "type": "entity"},
            {"name": "intensity", "type": "number"},
            {"name": "source", "type": "entity"},
            {"name": "will", "type": "number"},
        ],
        outputs=[
            {"name": "resisted", "type": "boolean"},
            {"name": "sanity_lost", "type": "number"},
            {"name": "condition_applied", "type": "condition"},
        ],
        steps=[
            {"op": "compare", "as": "margin", "left": {"ref": "input.will"},
             "right": {"ref": "input.intensity"}},
            {"op": "branch", "when": {"calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]},
             "then": [
                 {"op": "set", "name": "resisted", "type": "boolean", "value": {"lit": True, "type": "boolean"}},
                 {"op": "set", "name": "sanity_lost", "type": "number", "value": {"lit": 0}},
                 {"op": "set", "name": "condition_applied", "type": "condition",
                  "value": {"lit": "", "type": "condition"}},
             ],
             "else": [
                 {"op": "set", "name": "resisted", "type": "boolean", "value": {"lit": False, "type": "boolean"}},
                 {"op": "set", "name": "sanity_lost", "type": "number", "value": {"ref": "input.intensity"}},
                 {"op": "condition", "id": "frightened", "target": "self", "duration": {"until": "removed"}},
                 {"op": "set", "name": "condition_applied", "type": "condition",
                  "value": {"lit": "frightened", "type": "condition"}},
                 {"op": "adjust", "resource": "sanity", "amount": {"calc": "sub", "of": [
                     {"lit": 0}, {"ref": "input.intensity"}]}},
             ]},
        ],
    )
    # compare stores a number; gte reads margin. The branch above reads the
    # capture. Silence the unused defaults by keeping will and intensity real.
    _ = (intensity, will)
    return document(
        [resolve],
        revision="fear-1",
        resources=[{"id": "sanity", "label": "Sanity", "min": 0, "max": 20, "initial": 10, "owner": "personal"}],
        conditions=[{"id": "frightened", "label": "Frightened"}],
    )


def diceless_document() -> dict:
    contest = construct(
        "contest", "Rank contest",
        inputs=[{"name": "left", "type": "number"}, {"name": "right", "type": "number"}],
        outputs=[{"name": "margin", "type": "number"}, {"name": "left_wins", "type": "boolean"}],
        steps=[
            {"op": "compare", "as": "margin", "left": {"ref": "input.left"}, "right": {"ref": "input.right"}},
            {"op": "set", "name": "left_wins", "type": "boolean",
             "value": {"calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}]}},
        ],
    )
    return document([contest], revision="diceless-1")


def lantern_document() -> dict:
    """A mechanic that is not a family: spend Hope, then roll."""
    look = construct(
        "look", "Raise the lantern",
        cost=[{"resource": "hope", "amount": 1}],
        outputs=[{"name": "success", "type": "boolean"}, {"name": "margin", "type": "number"}],
        steps=[
            {"op": "roll", "as": "glance", "count": {"lit": 1}, "sides": 6,
             "mode": "sum", "against": {"lit": 4},
             "modifiers": [{"label": "Lantern", "value": {"lit": 0}, "source": "lantern"}]},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "glance", "reading": "sum"}, {"lit": 4}]}},
            {"op": "set", "name": "margin", "type": "number",
             "value": {"calc": "sub", "of": [{"read": "glance", "reading": "sum"}, {"lit": 4}]}},
            {"op": "emit", "event": "lantern_raised", "for": "narrative"},
        ],
    )
    return document(
        [look],
        revision="lantern-1",
        resources=[{"id": "hope", "label": "Hope", "min": 0, "max": 5, "initial": 3, "owner": "personal"}],
        presents={"kit_action": ["look"], "resource": ["hope"]},
    )


def dicebound_document() -> dict:
    """Pool, spend, a staged blow, and a reaction. The same beats, as procedures."""
    opening = construct(
        "opening", "Roll the pool",
        outputs=[{"name": "pool", "type": "number"}],
        steps=[
            {"op": "roll", "as": "dice", "count": {"lit": 4}, "sides": 4, "mode": "pool"},
            {"op": "adjust", "resource": "pool", "set": {"read": "dice", "reading": "sum"}},
            {"op": "set", "name": "pool", "type": "number", "value": {"read": "dice", "reading": "sum"}},
        ],
    )
    strike = construct(
        "strike", "Strike",
        cost=[{"resource": "pool", "amount": 1}],
        inputs=[{"name": "proficiency", "type": "number"}, {"name": "target", "type": "number"}],
        reads=[{"name": "blow", "type": "roll", "scope": "procedure"}],
        outputs=[{"name": "hit", "type": "boolean"}, {"name": "margin", "type": "number"}],
        steps=[
            {"op": "roll", "as": "blow", "count": {"lit": 1}, "sides": 20, "mode": "sum",
             "modifiers": [
                 {"label": "Proficiency", "value": {"ref": "input.proficiency"}, "source": "proficiency"},
             ],
             "against": {"ref": "input.target"}},
            {"op": "wait", "kind": "reaction", "procedure": "riposte", "optional": True,
             "prompt": "A reaction may change the blow."},
            {"op": "set", "name": "margin", "type": "number", "value": {"read": "blow", "reading": "margin"}},
            {"op": "set", "name": "hit", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "blow", "reading": "margin"}, {"lit": 0}]}},
        ],
    )
    riposte = construct(
        "riposte", "Riposte",
        reads=[{"name": "blow", "type": "roll", "scope": "parent"}],
        cost=[{"resource": "token", "amount": 1}],
        steps=[
            {"op": "reroll", "roll": "blow", "count": 1},
        ],
    )
    return document(
        [opening, strike, riposte],
        revision="dicebound-procedures-1",
        resources=[
            {"id": "pool", "label": "Pool", "min": 0, "max": 40, "initial": 0, "owner": "personal"},
            {"id": "token", "label": "Token", "min": 0, "max": 5, "initial": 1, "owner": "personal"},
        ],
    )


def storyteller_document(spec: dict | None = None) -> dict:
    """World of Darkness / Vampire as procedures over the Storyteller roll.

    Difficulty, again, ones, botch, and the bands are the document. Counting
    still uses the Storyteller roll, so a pool that used to botch still botches.
    """
    spec = spec or {}
    again = spec.get("again")
    again_lit = 0 if again in (None, "", False, 0) else int(again)
    difficulty = int(spec.get("difficulty", 6) or 6)
    ones = spec.get("ones_cancel")
    botch = spec.get("botch")
    if ones is None:
        ones = again_lit == 0
    if botch is None:
        botch = bool(ones) and again_lit == 0
    marginal = int(spec.get("marginal_at", 1) or 1)
    complete = int(spec.get("complete_at", 3) or 3)
    exceptional = int(spec.get("exceptional_at", 5) or 5)
    roll_step = {
        "op": "roll", "as": "check", "count": {"ref": "input.pool"}, "sides": 10,
        "instrument": "storyteller", "mode": "successes",
        "difficulty": {"ref": "input.difficulty"}, "again": again_lit,
        "cancel_ones": bool(ones), "botch": bool(botch),
        "marginal_at": marginal, "complete_at": complete, "exceptional_at": exceptional,
        "extra": {"ref": "input.willpower"},
    }
    check = construct(
        "check", "Attribute + Ability",
        inputs=[
            {"name": "pool", "type": "number"},
            {"name": "difficulty", "type": "number"},
            {"name": "willpower", "type": "number"},
        ],
        outputs=[
            {"name": "successes", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "botch", "type": "boolean"},
        ],
        steps=[
            roll_step,
            {"op": "set", "name": "successes", "type": "number",
             "value": {"read": "check", "reading": "successes"}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gt", "of": [{"read": "check", "reading": "successes"}, {"lit": 0}]}},
            {"op": "set", "name": "botch", "type": "boolean",
             "value": {"calc": "eq", "of": [{"read": "check", "reading": "margin"}, {"lit": -1}]}},
        ],
    )
    attack_roll = dict(roll_step)
    attack_roll["as"] = "attack"
    attack_roll["count"] = {"ref": "input.attack_pool"}
    attack_roll.pop("extra", None)
    soak_roll = dict(roll_step)
    soak_roll["as"] = "soak"
    soak_roll["count"] = {"ref": "input.soak_pool"}
    soak_roll["marginal_at"] = 1
    soak_roll.pop("extra", None)
    attack = construct(
        "attack", "Blow",
        inputs=[
            {"name": "attack_pool", "type": "number"},
            {"name": "soak_pool", "type": "number"},
            {"name": "difficulty", "type": "number"},
        ],
        outputs=[{"name": "damage", "type": "number"}, {"name": "hit", "type": "boolean"}],
        steps=[
            attack_roll,
            soak_roll,
            {"op": "set", "name": "damage", "type": "number", "value": {"calc": "cap", "of": [
                {"calc": "sub", "of": [
                    {"read": "attack", "reading": "successes"},
                    {"read": "soak", "reading": "successes"},
                ]},
                {"calc": "max", "of": [
                    {"calc": "sub", "of": [
                        {"read": "attack", "reading": "successes"},
                        {"read": "soak", "reading": "successes"},
                    ]},
                    {"lit": 0},
                ]},
            ]}},
            {"op": "set", "name": "hit", "type": "boolean",
             "value": {"calc": "gt", "of": [{"ref": "damage"}, {"lit": 0}]}},
        ],
    )
    # The cap/max nest above is a clumsy way to say max(0, a-b). A direct max
    # of the difference and zero is the value. Rebuild that step plainly.
    attack["steps"][2] = {
        "op": "set", "name": "damage", "type": "number",
        "value": {"calc": "max", "of": [
            {"calc": "sub", "of": [
                {"read": "attack", "reading": "successes"},
                {"read": "soak", "reading": "successes"},
            ]},
            {"lit": 0},
        ]},
    }
    humanity = construct(
        "humanity", "Humanity",
        inputs=[{"name": "conscience", "type": "number"}, {"name": "self_control", "type": "number"}],
        outputs=[{"name": "humanity", "type": "number"}],
        steps=[{"op": "set", "name": "humanity", "type": "number", "value": {"calc": "add", "of": [
            {"ref": "input.conscience"}, {"ref": "input.self_control"}]}}],
    )
    willpower = construct(
        "willpower", "Willpower",
        inputs=[{"name": "courage", "type": "number"}],
        outputs=[{"name": "willpower", "type": "number"}],
        steps=[{"op": "set", "name": "willpower", "type": "number", "value": {"ref": "input.courage"}}],
    )
    sheet = {}
    for key in ("attributes", "abilities", "backgrounds", "disciplines", "humanity_from", "willpower_from"):
        if isinstance(spec.get(key), list):
            sheet[key] = list(spec[key])
    initiative = construct(
        "initiative", "Initiative",
        inputs=[{"name": "bonus", "type": "number"}],
        outputs=[{"name": "success", "type": "boolean"}, {"name": "total", "type": "number"},
                 {"name": "margin", "type": "number"}],
        steps=[
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 10, "mode": "sum",
             "instrument": "family", "family": "storyteller", "call": "initiative",
             "with": {"bonus": {"ref": "input.bonus"}}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}},
            {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}},
            {"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}},
        ],
    )
    health = construct(
        "health", "Health levels",
        inputs=[{"name": "marked", "type": "number"}],
        outputs=[{"name": "success", "type": "boolean"}, {"name": "total", "type": "number"},
                 {"name": "margin", "type": "number"}],
        steps=[
            {"op": "roll", "as": "die", "count": {"lit": 0}, "sides": 10, "mode": "sum",
             "instrument": "family", "family": "storyteller", "call": "health",
             "with": {"marked": {"ref": "input.marked"}}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}},
            {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}},
            {"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}},
        ],
    )
    pool = construct(
        "pool", "Dice pool",
        inputs=[{"name": "attribute", "type": "number"}, {"name": "ability", "type": "number"}],
        outputs=[{"name": "success", "type": "boolean"}, {"name": "total", "type": "number"},
                 {"name": "margin", "type": "number"}],
        steps=[
            {"op": "roll", "as": "die", "count": {"lit": 0}, "sides": 10, "mode": "sum",
             "instrument": "family", "family": "storyteller", "call": "pool",
             "with": {"attribute": {"ref": "input.attribute"}, "ability": {"ref": "input.ability"}}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}},
            {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}},
            {"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}},
        ],
    )
    willpower_spend = construct(
        "willpower_spend", "Spend Willpower",
        inputs=[{"name": "successes", "type": "number"}],
        outputs=[{"name": "success", "type": "boolean"}, {"name": "total", "type": "number"},
                 {"name": "margin", "type": "number"}],
        cost=[{"resource": "willpower", "amount": 1}],
        steps=[
            {"op": "roll", "as": "die", "count": {"lit": 0}, "sides": 10, "mode": "sum",
             "instrument": "family", "family": "storyteller", "call": "willpower_spend",
             "with": {"successes": {"ref": "input.successes"}, "spent": {"lit": 1}}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}},
            {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}},
            {"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}},
        ],
    )
    soak = construct(
        "soak", "Soak",
        inputs=[{"name": "pool", "type": "number"}],
        outputs=[{"name": "success", "type": "boolean"}, {"name": "total", "type": "number"},
                 {"name": "margin", "type": "number"}],
        steps=[
            {"op": "roll", "as": "die", "count": {"ref": "input.pool"}, "sides": 10, "mode": "sum",
             "instrument": "family", "family": "storyteller", "call": "soak",
             "with": {"difficulty": {"lit": difficulty}}},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}},
            {"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}},
            {"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}},
        ],
    )
    return document(
        [check, attack, humanity, willpower, initiative, health, soak, pool, willpower_spend],
        revision="storyteller-procedures-1",
        resources=[
            {"id": "willpower", "label": "Willpower", "min": 0, "max": 10, "initial": 1, "owner": "personal"},
        ],
        tracks=[{"id": "humanity", "label": "Humanity", "min": 0, "max": 10, "initial": 7}],
        sheet=sheet or None,
        presents={"enemy": ["hp", "pool", "soak"], "check": ["attribute", "ability"], "situation": ["health"]},
        events=[{"id": "humanity_low", "for": "dialogue", "when": {"track": "humanity", "below": 3}}],
    )


# --- values and readings ---


_INT64_MIN = -2**63
_INT64_MAX = 2**63 - 1


def _round(value: float, mode: str) -> int:
    """Nearest sends a tie away from zero. Zero drops the fraction toward zero."""
    import math
    if mode == "ceil":
        return int(math.ceil(value))
    if mode == "zero":
        return int(value)
    if mode == "even":
        return round(value)
    if mode == "nearest":
        if value >= 0:
            return int(math.floor(value + 0.5))
        return int(math.ceil(value - 0.5))
    return int(math.floor(value))


def _fit(value: int) -> int:
    """Signed 64-bit results. Overflow fails before a commit."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise ProcedureError("arithmetic overflow")
    if value < _INT64_MIN or value > _INT64_MAX:
        raise ProcedureError("arithmetic overflow")
    return value


def _number_faces(faces: list) -> list:
    return [int(face) for face in faces if isinstance(face, int) and not isinstance(face, bool)]


def _zero_faces(faces: list, zero) -> list:
    """A named face reads as zero before keep. A d10's 10 is the percentile zero."""
    if isinstance(zero, bool) or not isinstance(zero, int):
        return faces
    return [0 if int(face) == zero else int(face) for face in faces]


def _readings_of(faces: list, *, successes: int | None = None, margin: int | None = None,
                 level: str | None = None) -> dict:
    if not faces:
        base = {"highest": 0, "lowest": 0, "sum": 0, "difference": 0, "count": 0, "faces": []}
    else:
        ordered = _number_faces(faces)
        if not ordered:
            base = {"highest": 0, "lowest": 0, "sum": 0, "difference": 0, "count": len(faces), "faces": []}
        else:
            base = {
                "highest": max(ordered),
                "lowest": min(ordered),
                "sum": sum(ordered),
                "difference": max(ordered) - min(ordered),
                "count": len(faces),
                "faces": list(ordered),
            }
    if successes is not None:
        base["successes"] = int(successes)
    if margin is not None:
        base["margin"] = int(margin)
    if level is not None:
        base["level"] = level
    return base


def count_at(faces: list, at: int) -> int:
    return sum(
        1 for face in faces
        if isinstance(face, int) and not isinstance(face, bool) and int(face) >= int(at)
    )


def symbols_shown(faces: list, name: str) -> int:
    """How many dice show ``name``. ``blank`` counts the empty faces."""
    want = None if name == "blank" else name
    return sum(1 for face in faces if face == want and not isinstance(face, (bool, int)))


def matching_set(faces: list, min_height: int = 0) -> tuple[int, int] | None:
    """Best matching set whose face meets ``min_height``.

    Width is how many dice share that face (at least 2). Height is the face.
    Widest wins, then tallest. No set returns ``None``.
    """
    from collections import Counter

    counts = Counter(
        int(face) for face in faces
        if isinstance(face, int) and not isinstance(face, bool)
    )
    found = [
        (width, height) for height, width in counts.items()
        if width >= 2 and height >= int(min_height)
    ]
    found.sort(key=lambda pair: (pair[0], pair[1]), reverse=True)
    return found[0] if found else None


def _die_face_value(face: dict):
    """One authored face: a number, a symbol, or blank."""
    value = face.get("value") if isinstance(face, dict) else None
    if value == "blank":
        return None
    if isinstance(value, dict) and set(value) == {"number"}:
        number = value["number"]
        if isinstance(number, bool) or not isinstance(number, int):
            raise ProcedureError("Invalid action dice")
        return number
    if isinstance(value, dict) and set(value) == {"symbol"}:
        text = value["symbol"]
        if not isinstance(text, str) or not text:
            raise ProcedureError("Invalid action dice")
        return text
    raise ProcedureError("Invalid action dice")


def _supply_weights(faces: list) -> list:
    weights = []
    for face in faces:
        if not isinstance(face, dict):
            raise ProcedureError("Invalid action dice")
        weight = face.get("weight", 1)
        if isinstance(weight, bool) or not isinstance(weight, int) or weight < 1:
            raise ProcedureError("Invalid action dice")
        weights.append(weight)
    if not weights:
        raise ProcedureError("Invalid action dice")
    return weights


def face_at(faces: list, ticket: int):
    """Pick the face whose weight covers a 1-based ticket."""
    weights = _supply_weights(faces)
    cursor = int(ticket)
    for face, weight in zip(faces, weights):
        if cursor <= weight:
            return _die_face_value(face)
        cursor -= weight
    return _die_face_value(faces[-1])


def supply_total(faces: list) -> int:
    return sum(_supply_weights(faces))


def roll_supply(roller, faces: list, count: int) -> list:
    """Draw `count` authored faces with the campaign roller."""
    total = supply_total(faces)
    drawn = []
    for _ in range(max(0, int(count))):
        drawn.append(face_at(faces, roller.roll(f"1d{total}").total))
    return drawn


def _duration_span(duration) -> str | None:
    """The countdown a tick spends. A condition held until removal has none."""
    if not isinstance(duration, dict):
        return None
    for key in ("turns", "rounds"):
        value = duration.get(key)
        if isinstance(value, int) and not isinstance(value, bool):
            return key
    return None


def _delta(value) -> int:
    if isinstance(value, bool) or value is None:
        return 0
    if isinstance(value, int):
        return value
    if isinstance(value, dict):
        if "literal" in value and isinstance(value["literal"], int) and not isinstance(value["literal"], bool):
            return value["literal"]
        if "lit" in value and isinstance(value["lit"], int) and not isinstance(value["lit"], bool):
            return value["lit"]
    return 0


def _bind_difficulty(params: dict, bound: int) -> bool:
    """A bound difficulty replaces the number the call actually resolves against."""
    for key in _DIFFICULTY_KEYS:
        if key in params:
            params[key] = bound
            return True
    return False


# --- runner ---


class _Rng:
    def __init__(self, seed: int):
        self.state = int(seed) & 0x7FFFFFFF or 1

    def face(self, sides: int) -> int:
        self.state = (1103515245 * self.state + 12345) & 0x7FFFFFFF
        return (self.state % int(sides)) + 1

    def index(self, count: int) -> int:
        if count <= 1:
            return 0
        return self.face(count) - 1

    def to_dict(self) -> dict:
        return {"state": self.state}

    @classmethod
    def from_dict(cls, data: dict) -> "_Rng":
        rng = cls(1)
        rng.state = int(data.get("state") or 1)
        return rng


class Runner:
    def __init__(self, doc: dict, seed: int = 1, force: dict | None = None,
                 choices: list | None = None, stepping: bool = False,
                 listeners: list | None = None):
        self.doc = doc
        self.rng = _Rng(seed)
        self.force = {key: list(value) for key, value in (force or {}).items()}
        self.queue = list(choices or [])
        self.stepping = stepping
        self.listeners = list(listeners or [])
        self.break_after_pay = False
        self.settled = None
        self.originals: dict = {}
        self.stack: list = []
        self.values: dict = {}
        self.facts = _fact_ids(doc.get("facts"))
        self.zones = {}
        self.cards = [copy.deepcopy(card) for card in (doc.get("cards") or [])]
        self.dice = {}
        self.pool = {}
        self.blows = {}
        self.wounds = {}
        self.aim = ""
        self.seats = []
        self.tokens = []
        self.effects = []
        self.conditions = []
        self.mutations = []
        self.events = []
        self.fired = set()
        self.trace = []
        self.explanation = []
        self.done_procs = []
        self.unlocked = {}
        self.ended = None
        self.spent = 0
        self.applied = {}
        self.snapshots = []
        self.projection = []
        self.tape = []
        self.prompt_epoch = 0
        self.pause = None
        self.external_roller = False
        self.revealed = False
        self.resources = {row["id"]: row for row in doc.get("resources") or []}
        self.profile = {
            str(row["id"]): row.get("initial")
            for row in doc.get("values") or []
            if isinstance(row, dict) and row.get("id")
        }
        self.tracks_meta = {row["id"]: row for row in doc.get("tracks") or [] if isinstance(row, dict)}
        self.procedures = {row["id"]: row for row in doc.get("procedures") or []}
        for zone in doc.get("zones") or []:
            if _personal_zone(zone):
                continue
            self.zones[zone["id"]] = [copy.deepcopy(item) for item in zone.get("initial") or []]
        for token in doc.get("token_supply") or []:
            self.tokens.append(dict(token))
        self._seed_shared()

    def _seed_shared(self) -> None:
        for rid, meta in self.resources.items():
            if meta.get("owner", "personal") != "personal":
                self.values[(meta.get("owner", "shared"), rid)] = int(meta.get("initial", 0))
        for tid, meta in self.tracks_meta.items():
            if meta.get("owner") == "personal":
                continue
            self.values[("track", tid)] = int(meta.get("initial", 0))

    def ensure_actor(self, actor: str) -> None:
        self._seed_dice(actor)
        self._seed_pool(actor)
        self._seed_blows(actor)
        for rid, meta in self.resources.items():
            if meta.get("owner", "personal") == "personal":
                self.values.setdefault((actor, rid), int(meta.get("initial", 0)))
        for tid, meta in self.tracks_meta.items():
            if meta.get("owner") == "personal":
                self.values.setdefault(("track", actor, tid), int(meta.get("initial", 0)))
        _seed_personal_zones(self.doc, self.zones, actor)

    def slot(self, resource_id: str, actor: str):
        meta = self.resources.get(resource_id) or {}
        owner = meta.get("owner", "personal")
        if owner == "personal":
            return (actor, resource_id)
        return (owner, resource_id)

    def amount(self, resource_id: str, actor: str) -> int:
        self.ensure_actor(actor)
        return int(self.values.get(self.slot(resource_id, actor), 0))

    def restore_campaign(self, state: dict) -> None:
        """Restore durable data without replaying the last command or its outputs."""
        if "values" in state:
            self.values = {tuple(json.loads(k)): v for k, v in state["values"].items()}
        for name in ("zones", "cards", "dice", "pool", "blows", "wounds", "conditions", "effects", "unlocked", "ended", "revealed"):
            if name in state:
                setattr(self, name, copy.deepcopy(state[name]))
        if "aim" in state:
            self.aim = str(state["aim"] or "")
        if "seats" in state:
            self.seats = [
                str(row.get("id") if isinstance(row, dict) else row)
                for row in (state.get("seats") or [])
                if (row.get("id") if isinstance(row, dict) else row)
            ]
        for name in ("facts", "fired"):
            if name in state:
                setattr(self, name, set(state[name]))

    def start(self, procedure_id: str, inputs: dict | None = None, *, actor: str = "table") -> dict:
        from .core_bridge import require_python_gameplay
        require_python_gameplay("procedure")
        self.snapshots.append(self._snapshot_state())
        frame = self._open(procedure_id, inputs or {}, actor=actor, parent=None)
        if frame["status"] == "refused":
            return self._result(frame)
        self.stack.append(frame)
        return self._drive()

    def _open(self, procedure_id: str, inputs: dict, *, actor: str, parent) -> dict:
        proc = self.procedures.get(procedure_id)
        if proc is None:
            raise ProcedureError(f"missing reference {procedure_id}")
        who = str(inputs.get("actor") or proc.get("actor") or actor or "table")
        if who in ("self", "table") and actor not in ("self",):
            who = actor if who == "self" else who
        if who == "self":
            who = actor
        self.ensure_actor(who)
        frame = {
            "procedure": proc, "id": procedure_id, "inputs": dict(inputs),
            "actor": who, "parent": parent, "locals": {}, "locals_meta": {},
            "captures": {}, "outputs": {}, "status": "running", "reason": "",
            "seq": [{"steps": proc.get("steps") or [], "ip": 0, "kind": "proc"}],
            "mem": {}, "waiting_key": None, "waiting_call": None,
        }
        if proc.get("automation_level", "automated") != "automated":
            frame["hold_for"] = proc["automation_level"]
            return frame
        self._admit(frame)
        return frame

    def _admit(self, frame: dict) -> None:
        """Check availability and pay costs once a person has released the procedure."""
        proc = frame["procedure"]
        who = frame["actor"]
        available = proc.get("available")
        if available is not None and not self._truth(frame, available):
            frame["status"] = "refused"
            frame["reason"] = "unavailable"
            self._line(frame, "refused", "unavailable")
            return
        try:
            for step in proc.get("steps") or []:
                if step.get("op") == "face":
                    self.face_room(who, step)
                elif step.get("op") == "strike":
                    self.strike_room(who, step)
        except ValueError as exc:
            frame["status"] = "refused"
            frame["reason"] = str(exc)
            self._line(frame, "refused", "face")
            return
        totals = {}
        for cost in proc.get("cost") or []:
            rid = cost["resource"]
            totals[rid] = totals.get(rid, 0) + int(cost.get("amount", 1))
        for rid, need in totals.items():
            have = self.amount(rid, who)
            if not can_afford(have, need, self.resources[rid].get("min", 0)):
                frame["status"] = "refused"
                frame["reason"] = "illegal"
                self._line(frame, "refused", f"cannot pay {need} {rid}")
                return
        paid = 0
        for cost in proc.get("cost") or []:
            need = int(cost.get("amount", 1))
            self._adjust(frame, cost["resource"], who, -need, group="cost", committed=True)
            self.spent += need
            paid += need
        frame["paid"] = paid

    def _release(self, frame: dict) -> str | None:
        """Assisted, manual and adjudicated procedures wait for a person, then run."""
        if not frame.get("hold_for") or frame.get("released"):
            return None
        key = "automation"
        state = frame["mem"].setdefault(key, {"phase": "ready"})
        if "value" not in state:
            queued = self.queue[0] if self.queue else None
            if isinstance(queued, dict) and queued.get("automation") == "proceed":
                state["value"] = self.queue.pop(0)
            else:
                self._pause_automation(frame)
                return "wait"
        choice = state["value"]
        option = choice.get("option") if isinstance(choice, dict) else choice
        if option not in ("proceed", "continue"):
            frame["status"] = "cancelled"
            frame["reason"] = "declined"
            self._line(frame, "cancelled", "declined")
            return "stop"
        frame["released"] = True
        state["phase"] = "done"
        self._admit(frame)
        if frame["status"] == "refused":
            return "stop"
        return None

    def _pause_automation(self, frame: dict) -> None:
        level = str(frame.get("hold_for") or "")
        participant = "gm" if level == "adjudicated" else None
        prompts = {
            "assisted": "Confirm this action before it runs.",
            "manual": "This action waits for you before it runs.",
            "adjudicated": "Approve this action before it runs.",
        }
        key = "automation"
        options = [{"id": "proceed", "label": "Continue"}]
        pause = {
            "kind": "waiting_participant" if participant else "waiting_choice",
            "options": options,
            "prompt": prompts.get(level, "Wait for a person."),
            "procedure": frame["id"],
            "participant": participant,
            "key": key,
            "automation": level,
        }
        self.pause = self._offer(frame, {"participant": participant, "options": options}, pause)
        frame["waiting_key"] = key

    def _drive(self) -> dict:
        guard = 0
        last = None
        while self.stack and guard < 10000:
            guard += 1
            frame = self.stack[-1]
            if frame["status"] in ("completed", "refused", "cancelled"):
                last = frame
                self._close(frame)
                continue
            signal = self._advance(frame)
            if signal == "wait":
                self.snapshots.append(self._snapshot_state())
                return self._result(frame)
            if signal == "paid":
                self.snapshots.append(self._snapshot_state())
                parent = self.stack[-2] if len(self.stack) > 1 else self.stack[-1]
                return self._result(parent)
            if signal == "stop":
                last = frame
                self._close(frame)
                continue
        if guard >= 10000:
            self._line(self.stack[-1] if self.stack else {"id": "?"}, "halt", "bounded repetition")
            if self.stack:
                self.stack[-1]["status"] = "cancelled"
                self.stack[-1]["reason"] = "bounded"
                last = self.stack[-1]
        while self.stack:
            last = self.stack[-1]
            if last["status"] == "running":
                last["status"] = "cancelled"
            self._close(self.stack[-1])
        return self._result(last or {"status": "completed", "outputs": {}, "id": ""})

    def _advance(self, frame: dict) -> str:
        held = self._release(frame)
        if held:
            return held
        while frame["seq"]:
            seq = frame["seq"][-1]
            steps = seq["steps"]
            if seq["ip"] >= len(steps):
                kind = seq["kind"]
                frame["seq"].pop()
                if kind == "repeat-body":
                    continue
                if frame["seq"]:
                    frame["seq"][-1]["ip"] += 1
                continue
            step = steps[seq["ip"]]
            signal = self._exec(frame, step)
            if signal == "wait":
                return "wait"
            if signal == "call":
                child = self.stack[-1]
                if (
                    self.break_after_pay
                    and child.get("status") == "running"
                    and int(child.get("paid") or 0) > 0
                    and not child.get("past_pay_boundary")
                ):
                    child["past_pay_boundary"] = True
                    self.pause = {
                        "kind": "waiting_return",
                        "procedure": child["id"],
                        "key": f"after-pay:{child['id']}:{len(self.stack)}",
                    }
                    return "paid"
                return "call"
            if signal == "stop":
                return "stop"
            if signal == "push":
                continue
            seq["ip"] += 1
            if self.stepping:
                self.pause = {"kind": "waiting_step", "procedure": frame["id"], "key": self._key(frame)}
                frame["waiting_key"] = self._key(frame)
                return "wait"
        frame["status"] = "completed"
        self._bind_outputs(frame)
        self.done_procs.append(frame["id"])
        self._check_events()
        return "stop"

    def _exec(self, frame, step) -> str:
        op = step.get("op")
        self._line(frame, op, str(step.get("as") or step.get("name") or op))
        handler = {
            "roll": self._op_roll, "read": self._op_read, "compare": self._op_compare,
            "set": self._op_set, "adjust": self._op_adjust, "condition": self._op_condition,
            "choice": self._op_choice, "wait": self._op_wait, "call": self._op_call,
            "repeat": self._op_repeat, "branch": self._op_branch, "commit": self._op_commit,
            "cancel": self._op_cancel, "draw": self._op_draw, "shuffle": self._op_shuffle,
            "move": self._op_move, "place": self._op_place, "amend": self._op_amend,
            "face": self._op_face, "pool": self._op_pool,
            "react": self._op_react, "strike": self._op_strike,
            "reveal": self._op_reveal, "search": self._op_search,
            "exchange": self._op_exchange, "exhaust": self._op_exhaust, "ready": self._op_ready,
            "token_draw": self._op_token_draw, "token_transfer": self._op_token_transfer,
            "token_face": self._op_token_face, "token_return": self._op_token_return,
            "effect": self._op_effect, "emit": self._op_emit, "end": self._op_end,
            "advance": self._op_advance, "unlock": self._op_unlock, "target": self._op_target,
            "reroll": self._op_reroll,
        }.get(op)
        if handler is None:
            raise ProcedureError(f"unknown operation {op}")
        return handler(frame, step)

    def _key(self, frame) -> str:
        bits = []
        for seq in frame["seq"]:
            bits.append(str(seq["ip"]))
            if seq.get("kind") == "repeat-body":
                bits.append("i" + str(seq.get("iter", 0)))
        return ".".join(bits)

    def _eval(self, frame, node):
        if node is None:
            return None
        if not isinstance(node, dict):
            return node
        if "lit" in node and "calc" not in node and "ref" not in node and "read" not in node:
            return node["lit"]
        if "ref" in node:
            if node.get("reading") is not None:
                at = node.get("at")
                if isinstance(at, dict):
                    at = self._eval(frame, at)
                reading = str(node.get("reading"))
                refer = str(node["ref"])
                actor = frame.get("actor") or "table"
                if reading == "matching":
                    if not refer.startswith("resource."):
                        raise ProcedureError("a matching reading needs a resource")
                    want = int(at or 0)
                    return self._matching_count(refer[9:], want)
                return _read_pile(
                    self._live_doc(), self.zones, actor, refer, reading, at,
                )
            return self._resolve(frame, str(node["ref"]))
        if "read" in node:
            cap = self._capture(frame, str(node["read"]))
            at = node.get("at")
            if isinstance(at, dict):
                at = self._eval(frame, at)
            return self._reading(cap, node.get("reading", "sum"), at)
        if "calc" in node:
            args = [self._eval(frame, arg) for arg in node.get("of") or []]
            return _calc(node["calc"], args, node.get("round", "floor"))
        if "not" in node:
            return not self._truth(frame, node["not"])
        if "all" in node:
            return all(self._truth(frame, part) for part in node["all"])
        if "any" in node:
            return any(self._truth(frame, part) for part in node["any"])
        if "fact" in node:
            return str(node["fact"]) in self.facts
        return node

    def _truth(self, frame, node) -> bool:
        from .core_bridge import require_python_gameplay
        require_python_gameplay("expression")
        if isinstance(node, dict) and "below" in node:
            track = node["below"]["track"]
            than = self._eval(frame, node["below"].get("than") or {"lit": node["below"].get("than", 0)})
            actor = frame.get("actor") or "table"
            return int(self._track_value(track, actor)) < int(than)
        if isinstance(node, dict) and "fact" in node and "lit" not in node and "ref" not in node:
            return str(node["fact"]) in self.facts
        if isinstance(node, dict) and "not" in node and "lit" not in node:
            return not self._truth(frame, node["not"])
        if isinstance(node, dict) and "all" in node:
            return all(self._truth(frame, part) for part in node["all"])
        if isinstance(node, dict) and "any" in node:
            return any(self._truth(frame, part) for part in node["any"])
        if isinstance(node, dict) and "after" in node:
            return str(node["after"]) in self.done_procs
        value = self._eval(frame, node)
        if isinstance(value, bool):
            return value
        if _is_int(value) or isinstance(value, float):
            return value != 0
        return bool(value)

    def _resolve(self, frame, ref: str):
        if ref.startswith("input."):
            return frame["inputs"].get(ref[6:])
        if ref.startswith("parent."):
            parent = frame.get("parent")
            name = ref[7:]
            if parent is None:
                raise ProcedureError(f"missing reference {ref}")
            if name in parent["captures"]:
                return parent["captures"][name]
            return parent["locals"].get(name)
        if ref.startswith("aim.resource."):
            if not self.aim:
                raise ProcedureError(f"missing reference {ref}")
            return self.amount(ref[len("aim.resource."):], self.aim)
        if ref.startswith("resource."):
            return self.amount(ref[9:], frame["actor"])
        if ref.startswith("value."):
            key = ref[6:]
            if key not in self.profile:
                raise ProcedureError(f"missing reference {ref}")
            return self.profile[key]
        if ref.startswith("track."):
            actor = frame.get("actor") or "table"
            return int(self._track_value(ref[6:], actor))
        if ref in frame["locals"]:
            return frame["locals"][ref]
        if ref in frame["captures"]:
            cap = frame["captures"][ref]
            return cap.get("readings", {}).get("sum", cap.get("value"))
        parent = frame.get("parent")
        if parent is not None and self._declares_parent(frame, ref):
            if ref in parent["captures"]:
                return parent["captures"][ref]
            if ref in parent["locals"]:
                return parent["locals"][ref]
        raise ProcedureError(f"missing reference {ref}")

    def _capture(self, frame, name: str) -> dict:
        if name in frame["captures"]:
            return frame["captures"][name]
        parent = frame.get("parent")
        if parent is not None and self._declares_parent(frame, name) and name in parent["captures"]:
            return parent["captures"][name]
        raise ProcedureError(f"missing reference {name}")

    def _reading(self, cap: dict, reading: str, at=None):
        readings = cap.get("readings") or {}
        if reading == "count" and at is not None:
            return count_at(cap.get("faces") or [], int(at))
        if reading == "symbols":
            return symbols_shown(cap.get("faces") or [], _symbol_name(at))
        if reading in ("width", "height"):
            need = 0 if at is None else int(at)
            pair = matching_set(cap.get("faces") or [], need)
            if pair is None:
                return 0
            return pair[0] if reading == "width" else pair[1]
        if reading == "faces":
            return list(cap.get("faces") or [])
        if reading not in readings:
            fresh = _readings_of(cap.get("faces") or [])
            return fresh.get(reading, 0)
        return readings[reading]

    def _bind(self, frame, name: str, value, kind: str, *, scope="procedure",
              lifetime="temporary", visibility="public") -> None:
        frame["locals"][name] = value
        frame["locals_meta"][name] = {
            "type": kind, "scope": scope, "lifetime": lifetime,
            "visibility": visibility, "owner": frame["actor"], "value": value,
        }

    def _store_roll(self, frame, step, faces, *, successes=None, margin=None, level=None,
                    extra=None) -> dict:
        name = step.get("as") or "roll"
        readings = _readings_of(faces, successes=successes, margin=margin, level=level)
        if extra:
            readings.update(extra)
        cap = {
            "type": "roll",
            "faces": list(faces),
            "original": list(faces),
            "revisions": [],
            "readings": readings,
            "scope": step.get("scope", "procedure"),
            "lifetime": step.get("lifetime", "retained"),
            "visibility": step.get("visibility", "public"),
            "owner": frame["actor"],
            "source": f"{frame['id']}:{self._key(frame)}",
            "level": level,
            "value": readings.get("sum", 0),
        }
        frame["captures"][name] = cap
        frame["locals"][name] = readings.get("successes", readings.get("sum", 0))
        return cap

    def _declares_parent(self, frame, name: str) -> bool:
        for read in (frame.get("procedure") or {}).get("reads") or []:
            if isinstance(read, dict) and read.get("name") == name and read.get("scope", "parent") == "parent":
                return True
        return False

    def _instrument(self, step):
        name = step.get("instrument")
        if not isinstance(name, str) or name in ("", "family", "storyteller"):
            return None
        for row in self.doc.get("instruments") or []:
            if isinstance(row, dict) and row.get("id") == name and row.get("faces"):
                return row
        return None

    def _roll_die(self, die) -> object:
        faces = list(die.get("faces") or [])
        return face_at(faces, self.rng.face(supply_total(faces)))

    def _condition_bonus(self, frame) -> list:
        """Modifiers from conditions that name this procedure. Other actions are left alone."""
        actor = str(frame.get("actor") or "")
        proc = str(frame.get("id") or "")
        catalog = {
            str(row.get("id")): row
            for row in self.doc.get("conditions") or []
            if isinstance(row, dict) and row.get("id")
        }
        parts = []
        for active in self.conditions:
            if str(active.get("owner") or "") != actor:
                continue
            spec = catalog.get(str(active.get("id") or ""))
            if not isinstance(spec, dict):
                continue
            label = str(spec.get("label") or spec.get("id") or "condition")
            for mod in spec.get("modifiers") or []:
                if not isinstance(mod, dict) or str(mod.get("target") or "") != proc:
                    continue
                delta = _delta(mod.get("delta"))
                if delta:
                    parts.append((label, delta, str(spec.get("id") or label)))
        return parts

    def _faces_for(self, name: str, count: int, sides: int, die=None) -> list:
        count = max(0, int(count))
        forced = list(self.force.get(name) or [])
        if forced:
            if die is None:
                taken = [int(face) for face in forced[:count]]
            else:
                taken = list(forced[:count])
            self.force[name] = forced[count:]
            while len(taken) < count:
                taken.append(self.rng.face(sides) if die is None else self._roll_die(die))
            self.tape.append({"name": name, "faces": list(taken), "forced": True})
            return taken
        if die is not None:
            drawn = [self._roll_die(die) for _ in range(count)]
        else:
            drawn = [self.rng.face(sides) for _ in range(count)]
        self.tape.append({"name": name, "faces": list(drawn), "forced": False})
        return drawn

    def _op_roll(self, frame, step) -> str:
        name = str(step.get("as") or "roll")
        count = int(self._eval(frame, step.get("count") or {"lit": 1}) or 0)
        sides = int(step.get("sides") or 10)
        die = self._instrument(step)
        if die is not None:
            return self._custom_roll(frame, step, name, self._faces_for(name, count, sides, die))
        faces = self._faces_for(name, count, sides)
        faces = _zero_faces(faces, step.get("zero"))
        again = step.get("again")
        if step.get("explode") or (again not in (None, 0, False) and step.get("instrument") != "storyteller"):
            threshold = int(again or sides)
            guard = 0
            index = 0
            grown = list(faces)
            while index < len(grown) and guard < 80:
                if grown[index] >= threshold:
                    extra_name = name + ".explode"
                    if self.force.get(extra_name):
                        grown.append(self.force[extra_name].pop(0))
                    else:
                        grown.append(self._faces_for(extra_name, 1, sides)[0])
                index += 1
                guard += 1
            faces = grown
        keep = step.get("keep")
        if keep in ("highest", "lowest"):
            keep_n = int(step.get("keep_n") or 1)
            ordered = sorted(faces, reverse=keep == "highest")
            faces = ordered[:keep_n]
        if step.get("instrument") == "family":
            return self._family_roll(frame, step, faces)
        if step.get("instrument") == "storyteller":
            return self._storyteller_roll(frame, step, faces)
        bonus = 0
        base = {
            "sum": sum(faces) if faces else 0,
            "highest": max(faces) if faces else 0,
            "lowest": min(faces) if faces else 0,
            "pool": sum(faces) if faces else 0,
        }[step.get("mode") or "sum"] if (step.get("mode") or "sum") in ("sum", "highest", "lowest", "pool") else sum(faces)
        if (step.get("mode") or "sum") == "successes":
            threshold = int(self._eval(frame, step["success_at"]) if isinstance(step.get("success_at"), dict) else step.get("success_at") or 0)
            ones = sum(1 for face in faces if int(face) == 1) if step.get("cancel_ones") else 0
            raw = sum(1 for face in faces if int(face) >= threshold)
            base = max(0, raw - ones) if step.get("cancel_ones") else raw
            successes = base
        else:
            successes = None
        parts = [("base", base, step.get("source") or name)]
        for mod in step.get("modifiers") or []:
            value = int(self._eval(frame, mod.get("value")) or 0)
            bonus += value
            parts.append((mod.get("label") or "modifier", value, mod.get("source") or ""))
        for label, value, source in self._condition_bonus(frame):
            bonus += value
            parts.append((label, value, source))
        final = checked_add(base, bonus)
        against = None
        if "against" in step:
            against = int(self._eval(frame, step["against"]) or 0)
            parts.append(("required", against, "difficulty"))
        margin = None if against is None else shared_margin(final, against)
        cap = self._store_roll(
            frame, step, faces,
            successes=int(successes if successes is not None else final),
            margin=0 if margin is None else int(margin),
        )
        cap["readings"]["sum"] = sum(int(face) for face in faces)
        cap["bonus"] = bonus
        cap["against"] = against
        cap["mode"] = step.get("mode") or "sum"
        if cap["mode"] == "successes":
            cap["readings"]["successes"] = int(successes or 0)
            cap["readings"]["margin"] = int(successes or 0)
        else:
            cap["readings"]["successes"] = final
            cap["readings"]["margin"] = 0 if margin is None else int(margin)
        cap["value"] = cap["readings"].get("successes", final)
        self._explain(frame, step, parts, final, against, margin)
        return "next"

    def _custom_roll(self, frame, step, name, faces) -> str:
        """A named instrument. Arithmetic uses numeric faces; symbols and blanks stay on the capture."""
        numbers = _number_faces(faces)
        mode = step.get("mode") or "sum"
        bonus = 0
        if mode == "successes":
            threshold = int(self._eval(frame, step["success_at"]) if isinstance(step.get("success_at"), dict) else step.get("success_at") or 0)
            ones = sum(1 for face in numbers if face == 1) if step.get("cancel_ones") else 0
            raw = sum(1 for face in numbers if face >= threshold)
            base = max(0, raw - ones) if step.get("cancel_ones") else raw
            successes = base
        else:
            if mode == "highest":
                base = max(numbers) if numbers else 0
            elif mode == "lowest":
                base = min(numbers) if numbers else 0
            else:
                base = sum(numbers) if numbers else 0
            successes = None
        parts = [("base", base, step.get("source") or name)]
        for mod in step.get("modifiers") or []:
            value = int(self._eval(frame, mod.get("value")) or 0)
            bonus += value
            parts.append((mod.get("label") or "modifier", value, mod.get("source") or ""))
        for label, value, source in self._condition_bonus(frame):
            bonus += value
            parts.append((label, value, source))
        final = checked_add(base, bonus)
        against = None
        if "against" in step:
            against = int(self._eval(frame, step["against"]) or 0)
            parts.append(("required", against, "difficulty"))
        margin = None if against is None else shared_margin(final, against)
        cap = self._store_roll(
            frame, step, list(faces),
            successes=int(successes if successes is not None else final),
            margin=0 if margin is None else int(margin),
        )
        cap["readings"]["sum"] = sum(numbers)
        cap["bonus"] = bonus
        cap["against"] = against
        cap["mode"] = mode
        if mode == "successes":
            cap["readings"]["successes"] = int(successes or 0)
            cap["readings"]["margin"] = int(successes or 0)
        else:
            cap["readings"]["successes"] = final
            cap["readings"]["margin"] = 0 if margin is None else int(margin)
        cap["value"] = cap["readings"].get("successes", final)
        self._explain(frame, step, parts, final, against, margin)
        return "next"

    def _family_roll(self, frame, step, faces) -> str:
        from .procedure_sets import parts, resolve

        params = {}
        for key, node in (step.get("with") or {}).items():
            params[key] = self._eval(frame, node)
        if "against" in step:
            bound = self._eval(frame, step["against"])
            if not _is_int(bound) or not _bind_difficulty(params, int(bound)):
                raise ProcedureError("ignored argument against")
        outcome = resolve(str(step.get("family") or ""), str(step.get("call") or ""), faces, params)
        success, total, margin, level = parts(outcome)
        # A near miss is its own band. It must not read as a full success.
        if level == "partial":
            success = False
        cap = self._store_roll(
            frame, step, list(faces),
            successes=total, margin=margin, level=level or None,
            extra={"hit": 1 if success else 0},
        )
        cap["level"] = level
        cap["bonus"] = 0
        cap["mode"] = "family"
        self._explain(frame, step, [("base", total, step.get("call") or "family")], total, None, margin)
        return "next"

    def _storyteller_roll(self, frame, step, faces) -> str:
        from .engines.storyteller import roll as storyteller_roll

        difficulty = step.get("difficulty", 6)
        if isinstance(difficulty, dict):
            difficulty = self._eval(frame, difficulty)
        extra = step.get("extra", 0)
        if isinstance(extra, dict):
            extra = int(self._eval(frame, extra) or 0)
        again = step.get("again")
        again = None if again in (None, 0, False, "") else int(again)
        rules = {
            "difficulty": int(difficulty or 6),
            "again": again,
            "ones_cancel": step.get("cancel_ones"),
            "botch_on_ones": step.get("botch"),
            "marginal_at": int(step.get("marginal_at", 1) or 1),
            "complete_at": int(step.get("complete_at", 3) or 3),
            "exceptional_at": int(step.get("exceptional_at", 5) or 5),
            "instrument": "storyteller",
        }
        outcome = storyteller_roll(
            [int(face) for face in faces],
            difficulty=rules["difficulty"],
            again=again,
            ones_cancel=rules["ones_cancel"],
            botch_on_ones=rules["botch_on_ones"],
            marginal_at=rules["marginal_at"],
            complete_at=rules["complete_at"],
            exceptional_at=rules["exceptional_at"],
        )
        gained = int(extra or 0)
        if gained > 0:
            from .engines.storyteller import apply_willpower
            outcome = apply_willpower(
                outcome, spent=gained, marginal_at=rules["marginal_at"],
                complete_at=rules["complete_at"], exceptional_at=rules["exceptional_at"],
            )
        # margin -1 marks a botch so a boolean output can read it without a string type.
        botch_mark = -1 if outcome.level == "botch" else int(outcome.total)
        cap = self._store_roll(
            frame, step, list((outcome.detail or {}).get("dice") or faces),
            successes=int(outcome.total), margin=botch_mark, level=outcome.level,
            extra={"success": bool(outcome.success)},
        )
        cap["level"] = outcome.level
        cap["rules"] = rules
        cap["detail"] = dict(outcome.detail or {})
        cap["bonus"] = 0
        cap["mode"] = "successes"
        return "next"

    def _explain(self, frame, step, parts, final, against, margin) -> None:
        path = []
        for label, value, source in parts:
            shown = f"{label} {value}" if label == "base" else f"{label} {value:+d}" if _is_int(value) else f"{label} {value}"
            if label == "required":
                shown = f"required {value}"
            self.explanation.append({
                "text": shown, "value": value, "source": source or label,
                "procedure": frame["id"], "step": self._key(frame),
            })
            if source:
                path.append(str(source))
        if against is not None and margin is not None:
            if margin >= 0:
                text = f"succeeded by {margin}"
            else:
                text = f"failed by {abs(margin)}"
            self.explanation.append({
                "text": f"final {final}, {text}", "value": final, "source": " > ".join(path),
                "procedure": frame["id"], "step": self._key(frame),
            })

    def _op_read(self, frame, step) -> str:
        cap = self._capture(frame, str(step.get("roll")))
        value = self._reading(cap, step.get("reading", "sum"), step.get("at"))
        if step.get("as"):
            self._bind(frame, step["as"], value, "number")
        return "next"

    def _op_compare(self, frame, step) -> str:
        left = self._eval(frame, step.get("left"))
        right = self._eval(frame, step.get("right"))
        if step.get("lower_wins"):
            margin = int(right) - int(left)
        else:
            margin = int(left) - int(right)
        name = str(step.get("as") or "compare")
        cap = {
            "type": "number", "value": margin, "faces": [], "original": [left, right],
            "revisions": [], "readings": {"margin": margin, "sum": margin, "highest": margin,
                                          "successes": margin, "left": left, "right": right},
            "scope": step.get("scope", "procedure"), "lifetime": "retained",
            "visibility": step.get("visibility", "public"), "owner": frame["actor"],
            "source": f"{frame['id']}:{self._key(frame)}", "level": "compare",
        }
        frame["captures"][name] = cap
        self._bind(frame, name, margin, "number", lifetime="retained")
        self._line(frame, "compare", f"margin {margin}")
        return "next"

    def _op_set(self, frame, step) -> str:
        value = self._eval(frame, step.get("value"))
        name = str(step.get("name") or step.get("as"))
        if self.listeners and _is_int(value) and self.settled is None:
            from .runtime import settle
            proposed = int(value)
            self.settled = settle(proposed, self.listeners, lineage=name)
            self.originals[name] = proposed
            value = self.settled["value"]
        kind = step.get("type") or ("boolean" if isinstance(value, bool) else "number")
        self._bind(frame, name, value, kind,
                   scope=step.get("scope", "procedure"),
                   lifetime=step.get("lifetime", "temporary"),
                   visibility=step.get("visibility", "public"))
        if name in self.originals:
            frame["locals_meta"][name]["original"] = self.originals[name]
        return "next"

    def _keepers(self, frame, step) -> list:
        """One seat for each balance a step on the whole party changes.

        Seats that share a balance change it once between them.
        """
        kept: dict = {}
        for actor in self._party_actors(frame):
            slot = (self._track_slot(step["track"], actor) if step.get("track")
                    else self.slot(step.get("resource"), actor))
            kept.setdefault(slot, actor)
        return list(kept.values())

    def _op_adjust(self, frame, step) -> str:
        if step.get("target") == "party":
            for actor in self._keepers(frame, step):
                copy_step = dict(step)
                copy_step["target"] = actor
                self._op_adjust(frame, copy_step)
            return "next"
        if step.get("target") == "other":
            resource = step.get("resource")
            meta = self.resources.get(resource) or {}
            if (
                not self.aim
                or self.aim == frame["actor"]
                or step.get("track")
                or meta.get("owner", "personal") != "personal"
                or meta.get("other_write") is not True
            ):
                raise ProcedureError("This resource cannot be changed by another seat")
            actor = self.aim
        else:
            actor = self._target_actor(frame, step.get("target"))
        if step.get("track"):
            tid = step["track"]
            slot = self._track_slot(tid, actor)
            before = int(self._track_value(tid, actor))
            if "set" in step:
                after = int(self._eval(frame, step["set"]) if isinstance(step["set"], dict) else step["set"])
            else:
                after = before + int(self._eval(frame, step.get("amount")) or 0)
            meta = self.tracks_meta.get(tid) or {}
            after = max(int(meta.get("min", 0)), min(int(meta.get("max", after)), after))
            self.values[slot] = after
            self._record(frame, "track", "staged", False, slot, before, after)
            self._check_events()
            return "next"
        resource = step.get("resource")
        if "set" in step:
            raw = step["set"]
            value = int(self._eval(frame, raw) if isinstance(raw, dict) else raw)
            current = self.amount(resource, actor)
            self._adjust(frame, resource, actor, value - current, group="staged", committed=False)
        else:
            value = int(self._eval(frame, step.get("amount")) or 0)
            self._adjust(frame, resource, actor, value, group="staged", committed=False)
        return "next"

    def _target_actor(self, frame, target) -> str:
        if target in (None, "self"):
            return frame["actor"]
        if isinstance(target, dict):
            return str(self._eval(frame, target))
        return str(target)

    def _adjust(self, frame, resource, actor, delta, *, group, committed, source=None) -> None:
        if resource not in self.resources:
            raise ProcedureError(f"missing reference {resource}")
        self.ensure_actor(actor)
        listeners = sorted(self.effects, key=lambda item: (item.get("priority", 0), item.get("id", "")))
        if not getattr(self, "_in_listen", False):
            for effect in listeners:
                if effect.get("listen") != "adjust":
                    continue
                if effect.get("resource") not in (None, resource):
                    continue
                if self._another_seats_balance(effect, resource, actor):
                    continue
                if not self._effect_live(effect):
                    continue
                # Priority decides the order, so a replacement drops only what came before it.
                if effect.get("replace") is not None:
                    delta = int(effect["replace"])
                delta += int(effect.get("add") or 0)
        key = self.slot(resource, actor)
        before = int(self.values.get(key, 0))
        meta = self.resources[resource]
        after = max(int(meta.get("min", 0)), min(int(meta.get("max", before + delta)), before + delta))
        self.values[key] = after
        self._record(frame, source or f"{frame['id']}:adjust", group, committed, key, before, after)
        self._listen_gain(frame, resource, actor, after - before)
        self._check_events()

    def _record(self, frame, source, group, committed, key, before, after) -> None:
        if before == after:
            return
        self.mutations.append({
            "source": source, "group": group, "committed": committed,
            "key": list(key), "before": before, "after": after, "refunded": False,
        })

    def _listen_gain(self, frame, resource, actor, delta) -> None:
        if delta <= 0 or getattr(self, "_in_listen", False):
            return
        self._in_listen = True
        try:
            for effect in self.effects:
                if effect.get("listen") != "gain" or not effect.get("when_other"):
                    continue
                if effect.get("resource") not in (None, resource):
                    continue
                owner = effect.get("owner") or frame["actor"]
                if owner == actor:
                    continue
                if not self._effect_live(effect):
                    continue
                self._adjust(frame, resource, owner, int(effect.get("add") or 1),
                             group="effect", committed=True, source=effect.get("id", "effect"))
        finally:
            self._in_listen = False

    def _another_seats_balance(self, effect, resource, actor) -> bool:
        """A lasting effect reaches a personal balance only on the seat it belongs to."""
        meta = self.resources[resource]
        return (
            meta.get("owner", "personal") == "personal"
            and meta.get("other_write") is not True
            and effect.get("owner") not in (None, "", actor)
        )

    def _effect_live(self, effect) -> bool:
        guard = effect.get("while")
        if isinstance(guard, dict) and guard.get("zone"):
            zone = self.zones.get(guard["zone"]) or []
            need = guard.get("has")
            if need and not any(_card_id(item) == need for item in zone):
                return False
        rounds = effect.get("rounds")
        if rounds is not None and int(rounds) <= 0:
            return False
        return not effect.get("expired")

    def _op_condition(self, frame, step) -> str:
        actor = self._target_actor(frame, step.get("target"))
        cid = str(step.get("id") or step.get("as") or "")
        if step.get("remove"):
            self.conditions = [row for row in self.conditions if not (row["id"] == cid and row["owner"] == actor)]
            return "next"
        duration = copy.deepcopy(step.get("duration") or {"until": "removed"})
        self.conditions.append({
            "id": cid, "owner": actor, "duration": duration,
            "source": frame["id"], "type": "condition",
        })
        self._line(frame, "condition", cid)
        return "next"

    def _op_choice(self, frame, step) -> str:
        key = self._key(frame)
        state = frame["mem"].setdefault(key, {"phase": "ready"})
        if state.get("phase") == "done":
            return "next"
        if "value" not in state:
            if self.queue:
                state["value"] = self.queue.pop(0)
            else:
                self._pause_choice(frame, step, key)
                return "wait"
        seats = [str(seat) for seat in (step.get("participants") or []) if str(seat).strip()]
        if len(seats) >= 2:
            raw = state["value"]
            answers = raw.get("answers") if isinstance(raw, dict) and "answers" in raw else raw
            if step.get("as"):
                self._bind(frame, step["as"], answers, "text", visibility="public")
            state["phase"] = "done"
            return "next"
        if step.get("external"):
            value = _external_value(step, state["value"])
            if value is None:
                state.pop("value", None)
                self._pause_choice(frame, step, key)
                return "wait"
        else:
            value = _choice_value(step, state["value"])
        if step.get("as"):
            self._bind(
                frame, step["as"], value, step.get("type") or "boolean",
                visibility=step.get("visibility", "owner" if step.get("participant") else "public"),
            )
            if step.get("participant"):
                frame["locals_meta"][step["as"]]["owner"] = step["participant"]
        state["phase"] = "done"
        return "next"

    def _pause_choice(self, frame, step, key) -> None:
        seats = [str(seat) for seat in (step.get("participants") or []) if str(seat).strip()]
        kind = "waiting_participant" if step.get("participant") and len(seats) < 2 else "waiting_choice"
        pause = {
            "kind": kind, "options": step.get("options") or [],
            "prompt": step.get("prompt") or "", "procedure": frame["id"],
            "participant": step.get("participant"), "key": key,
        }
        if len(seats) >= 2:
            pause["participants"] = seats
            pause["answers"] = {}
            pause["prompt"] = step.get("prompt") or "Choose at the same time."
        if isinstance(step.get("external"), dict):
            pause["external"] = copy.deepcopy(step["external"])
            pause["type"] = step.get("type")
        self.pause = self._offer(frame, step, pause)
        frame["waiting_key"] = key

    def _resume_simultaneous(self, choice: dict) -> dict:
        pause = dict(self.pause or {})
        seats = [str(seat) for seat in (pause.get("participants") or []) if str(seat).strip()]
        seat = str(choice.get("actor") or choice.get("seat") or "").strip()
        if not seat or seat not in seats:
            raise ProcedureError("Wrong seat")
        answers = dict(pause.get("answers") or {})
        if seat in answers:
            raise ProcedureError("That seat already answered")
        picked = _choice_value({"options": pause.get("options") or []}, choice)
        if picked in (None, ""):
            raise ProcedureError("Unknown option")
        answers[seat] = picked
        frame = self.stack[-1]
        key = frame.get("waiting_key")
        if len(answers) < len(seats):
            pause["answers"] = answers
            self.pause = pause
            return self._result(frame)
        if key:
            frame["mem"].setdefault(key, {"phase": "ready"})["value"] = {"answers": answers}
        self.pause = None
        return self._drive()

    def _offer(self, frame, step, pause: dict) -> dict:
        """Name this prompt. The answer has to match the seat, the epoch, and a handle."""
        self.prompt_epoch = int(self.prompt_epoch) + 1
        handles = []
        for option in step.get("options") or []:
            if isinstance(option, dict) and option.get("id"):
                handles.append(str(option["id"]))
            elif option not in (None, ""):
                handles.append(str(option))
        if step.get("procedure"):
            handles.append(str(step["procedure"]))
        if step.get("optional"):
            handles.append("pass")
        pause["decision_id"] = "d-" + str(pause.get("key") or "")
        pause["prompt_epoch"] = self.prompt_epoch
        pause["recipient"] = str(step.get("participant") or frame.get("actor") or "")
        pause["handles"] = handles
        return pause

    def _op_wait(self, frame, step) -> str:
        key = self._key(frame)
        state = frame["mem"].setdefault(key, {"phase": "ready"})
        if state.get("phase") == "done":
            return "next"
        if state.get("phase") == "called":
            state["phase"] = "done"
            return "next"
        if "value" not in state:
            if self.queue:
                state["value"] = self.queue.pop(0)
            else:
                kind = "waiting_reaction" if step.get("kind") == "reaction" else "waiting_participant"
                self.pause = self._offer(frame, step, {
                    "kind": kind, "procedure": step.get("procedure"),
                    "prompt": step.get("prompt") or "", "key": key,
                    "optional": bool(step.get("optional")),
                })
                frame["waiting_key"] = key
                return "wait"
        name = _reaction_name(state["value"])
        if name in (None, "", "pass", "refuse"):
            state["phase"] = "done"
            return "next"
        limit = int(step.get("max_depth") or 8)
        if len(self.stack) >= limit:
            state["phase"] = "done"
            self._line(frame, "halt", "bounded repetition")
            return "next"
        child = self._open(name, {}, actor=frame["actor"], parent=frame)
        if child["status"] == "refused":
            state["phase"] = "done"
            self._line(frame, "reaction", child["reason"] or "refused")
            return "next"
        state["phase"] = "called"
        frame["waiting_call"] = key
        self.stack.append(child)
        return "call"

    def _op_call(self, frame, step) -> str:
        key = self._key(frame)
        state = frame["mem"].setdefault(key, {"phase": "ready"})
        if state.get("phase") == "called":
            state["phase"] = "done"
            self._take_outputs(frame, step, state.get("outputs") or {})
            return "next"
        if state.get("phase") == "done":
            return "next"
        inputs = {}
        for name, value in (step.get("inputs") or {}).items():
            inputs[name] = self._eval(frame, value)
        limit = int(step.get("max_depth") or 8)
        if len(self.stack) >= limit:
            state["phase"] = "done"
            self._line(frame, "halt", "bounded repetition")
            if step.get("as"):
                self._bind(frame, step["as"], False, "boolean")
            return "next"
        child = self._open(str(step.get("procedure")), inputs, actor=frame["actor"], parent=frame)
        if child["status"] == "refused":
            state["phase"] = "done"
            if step.get("as"):
                self._bind(frame, step["as"], False, "boolean")
            return "next"
        state["phase"] = "called"
        frame["waiting_call"] = key
        self.stack.append(child)
        return "call"

    def _take_outputs(self, frame, step, outputs) -> None:
        """The caller reads the helper's outputs. A same-named local does not hide the return."""
        prefix = step.get("as")
        if prefix:
            for key, value in outputs.items():
                self._bind(frame, f"{prefix}.{key}", value, "number")
            if len(outputs) == 1:
                only = next(iter(outputs.values()))
                self._bind(frame, prefix, only, "number")
        for key, value in outputs.items():
            kind = "boolean" if isinstance(value, bool) else "number"
            self._bind(frame, key, value, kind)

    def _op_repeat(self, frame, step) -> str:
        key = self._key(frame)
        state = frame["mem"].setdefault(key, {"iter": 0, "phase": "ready"})
        if state.get("phase") == "running":
            state["phase"] = "ready"
        maximum = int(step.get("max") or 1)
        if state["iter"] >= maximum:
            return "next"
        if "stop_when" in step and self._truth(frame, step["stop_when"]):
            return "next"
        if "over" in step:
            items = self._eval(frame, step["over"]) or []
            if state["iter"] >= len(items):
                return "next"
            if step.get("as"):
                self._bind(frame, step["as"], items[state["iter"]], "entity")
        state["iter"] += 1
        state["phase"] = "running"
        frame["seq"].append({
            "steps": step.get("steps") or [], "ip": 0, "kind": "repeat-body",
            "iter": state["iter"],
        })
        return "push"

    def _op_branch(self, frame, step) -> str:
        taken = step.get("then") if self._truth(frame, step.get("when")) else step.get("else") or []
        if not taken:
            return "next"
        frame["seq"].append({"steps": taken, "ip": 0, "kind": "nested"})
        return "push"

    def _op_commit(self, frame, step) -> str:
        for mut in self.mutations:
            if not mut["committed"] and not mut["refunded"]:
                mut["committed"] = True
        self._line(frame, "commit", "committed")
        return "next"

    def _op_cancel(self, frame, step) -> str:
        groups = set(step.get("refund") or [])
        for mut in reversed(self.mutations):
            if mut["refunded"] or mut["group"] not in groups:
                continue
            self._restore(mut)
            mut["refunded"] = True
        self._line(frame, "cancel", "refund " + ",".join(groups))
        if step.get("stop", True):
            frame["status"] = "cancelled"
            frame["reason"] = "cancelled"
            return "stop"
        return "next"

    def _restore(self, mut) -> None:
        key = tuple(mut["key"])
        self.values[key] = mut["before"]

    def _op_draw(self, frame, step) -> str:
        source = str(step.get("from") or "draw")
        dest = str(step.get("to") or "hand")
        actor = str(frame.get("actor") or "table")
        self.ensure_actor(actor)
        source_key = _stored_key(self.doc, self.zones, source, actor)
        dest_key = _stored_key(self.doc, self.zones, dest, actor)
        count = int(step.get("count") or 1)
        count = self._draw_bonus(count)
        drawn = []
        for _ in range(max(0, count)):
            if not self.zones.get(source_key):
                reshuffle = step.get("reshuffle_from")
                if reshuffle:
                    reshuffle_key = _stored_key(self.doc, self.zones, str(reshuffle), actor)
                    if self.zones.get(reshuffle_key):
                        self._shuffle_into(reshuffle_key, source_key)
                if not self.zones.get(source_key):
                    self.events.append({"id": "empty_supply", "for": "table", "payload": {"zone": source}})
                    break
            card = self.zones[source_key].pop(0)
            self.zones.setdefault(dest_key, []).append(card)
            drawn.append(card)
            self._record_zone(frame, source, dest, card)
        name = step.get("as")
        if name:
            frame["captures"][name] = {
                "type": "card", "value": drawn[0] if len(drawn) == 1 else drawn,
                "faces": [], "original": drawn, "revisions": [],
                "readings": {"count": len(drawn)}, "visibility": "owner",
                "owner": frame["actor"], "empty": not drawn,
                "source": f"{frame['id']}:draw",
            }
            self._bind(frame, name, drawn[0] if len(drawn) == 1 else drawn, "card" if len(drawn) == 1 else "collection",
                       visibility="owner")
        self._line(frame, "draw", f"{len(drawn)} from {source}")
        return "next"

    def _draw_bonus(self, count: int) -> int:
        extra = 0
        for effect in self.effects:
            if effect.get("listen") == "draw" and self._effect_live(effect):
                extra += int(effect.get("add") or 0)
        return max(0, count + extra)

    def _shuffle_into(self, source: str, dest: str) -> None:
        pile = list(self.zones.get(source) or [])
        self.zones[source] = []
        for index in range(len(pile) - 1, 0, -1):
            swap = self.rng.index(index + 1)
            pile[index], pile[swap] = pile[swap], pile[index]
        self.zones.setdefault(dest, []).extend(pile)

    def _record_zone(self, frame, source, dest, card) -> None:
        self.mutations.append({
            "source": f"{frame['id']}:move", "group": "staged", "committed": False,
            "key": ["zone", source, dest], "before": _card_id(card), "after": dest,
            "refunded": False, "card": card, "zone_from": source,
        })

    def _op_shuffle(self, frame, step) -> str:
        actor = str(frame.get("actor") or "table")
        self.ensure_actor(actor)
        source = _stored_key(self.doc, self.zones, str(step.get("zone") or "discard"), actor)
        dest = _stored_key(self.doc, self.zones, str(step.get("into") or "draw"), actor)
        self._shuffle_into(source, dest)
        self._line(frame, "shuffle", step.get("into") or "draw")
        return "next"

    def _seed_dice(self, actor: str) -> None:
        if actor in self.dice:
            return
        rows = self.doc.get("dice") or []
        if rows:
            self.dice[actor] = copy.deepcopy(rows)

    def _seed_pool(self, actor: str) -> None:
        if actor in self.pool:
            return
        staged = self.doc.get("pools")
        if not isinstance(staged, dict) or not staged:
            staged = self.doc.get("pool")
        if isinstance(staged, dict) and staged:
            self.pool[actor] = copy.deepcopy(staged)

    def _seed_blows(self, actor: str) -> None:
        if actor in self.blows:
            return
        rows = self.doc.get("blows") or []
        if not rows:
            return
        seeded = {}
        for row in rows:
            if not isinstance(row, dict) or not row.get("id"):
                continue
            face = int(row.get("face") or 0)
            ac = int(row.get("ac") or 0)
            to_hit = int(row.get("to_hit") or 0)
            defence = int(row.get("defence") or 0)
            seeded[str(row["id"])] = {
                "face": face,
                "ac": ac,
                "to_hit": to_hit,
                "defence": defence,
                "would_hit": face + to_hit >= ac + defence,
            }
        if seeded:
            self.blows[actor] = seeded

    def react_room(self, actor: str, step: dict) -> None:
        """Refuse before the roll when there is no blow or the pool cannot pay."""
        if "die" in step:
            raise ValueError("A selected reaction die requires the Rust executor")
        self.ensure_actor(actor)
        blow_id = str(step.get("blow") or "")
        if blow_id not in (self.blows.get(actor) or {}):
            raise ValueError(NO_INCOMING_ATTACK)
        attribute = str(step.get("attribute") or "")
        try:
            cost = int(step.get("cost"))
        except (TypeError, ValueError):
            cost = 0
        have = int((self.pool.get(actor) or {}).get(attribute) or 0)
        if have < cost:
            raise ValueError(unaffordable_pool(attribute, cost, have))
        dice = list(self.dice.get(actor) or [])
        if not dice:
            raise ValueError("no such die")
        width = len(dice[0].get("faces") or [])
        if width < 2 or any(len(die.get("faces") or []) != width for die in dice):
            raise ValueError("dice must share a face count")

    def face_room(self, actor: str, step: dict) -> None:
        """Refuse before the cost when the face cannot take another pip."""
        self._seed_dice(actor)
        die_id = str(step.get("die") or "")
        try:
            index = int(step.get("index"))
        except (TypeError, ValueError):
            index = -1
        dice = self.dice.get(actor) or []
        die = next((row for row in dice if row.get("id") == die_id), None)
        if die is None:
            raise ValueError(f"no such die {die_id}")
        faces = die.get("faces") or []
        if index < 0 or index >= len(faces):
            raise ValueError("no such face")
        face = faces[index] if isinstance(faces[index], dict) else {}
        total = sum(int(value) for value in face.values())
        cap = int(die.get("cap") or 1)
        if total + 1 > cap:
            raise ValueError(f"a face may hold at most {cap} points")

    def _op_pool(self, frame, _step) -> str:
        actor = str(frame.get("actor") or "table")
        self.ensure_actor(actor)
        dice = list(self.dice.get(actor) or [])
        if not dice:
            raise ValueError("no such die")
        width = len(dice[0].get("faces") or [])
        if width < 2 or any(len(die.get("faces") or []) != width for die in dice):
            raise ValueError("dice must share a face count")
        drawn = self._faces_for("pool", len(dice), width)
        gathered = {}
        for die, face_no in zip(dice, drawn):
            faces = die.get("faces") or []
            index = int(face_no) - 1
            face = faces[index] if 0 <= index < len(faces) and isinstance(faces[index], dict) else {}
            for attr, pips in face.items():
                count = int(pips or 0)
                if count:
                    gathered[attr] = gathered.get(attr, 0) + count
        self.pool[actor] = gathered
        return "next"

    def _op_react(self, frame, step) -> str:
        actor = str(frame.get("actor") or "table")
        self.react_room(actor, step)
        dice = list(self.dice.get(actor) or [])
        width = len(dice[0].get("faces") or [])
        rolled = int(self._faces_for("react", 1, width)[0])
        attribute = str(step.get("attribute") or "")
        cost = int(step.get("cost") or 0)
        pool = dict(self.pool.get(actor) or {})
        left = int(pool.get(attribute) or 0) - cost
        if left <= 0:
            pool.pop(attribute, None)
        else:
            pool[attribute] = left
        self.pool[actor] = pool
        blow = self.blows[actor][str(step.get("blow") or "")]
        face = int(blow["face"])
        if rolled >= face:
            defence = int(blow.get("defence") or 0) + int(step.get("defence") or 0)
            blow["defence"] = defence
            blow["would_hit"] = face + int(blow.get("to_hit") or 0) >= int(blow["ac"]) + defence
        return "next"

    def strike_room(self, actor: str, step: dict) -> None:
        """Refuse before the roll when this pool cannot pay the named point."""
        if any(key in step for key in ("sides", "cost", "auto_hit", "auto_miss", "penalty")):
            raise ValueError("This authored check requires the Rust executor")
        self._seed_pool(actor)
        attribute = str(step.get("attribute") or "")
        if not attribute or not all(c.isascii() and (c.isalnum() or c in "_-") for c in attribute):
            raise ValueError(f"unknown attribute {attribute}")
        try:
            damage = int(step.get("damage"))
            ac = int(step.get("ac"))
        except (TypeError, ValueError):
            damage = 0
            ac = 0
        if damage < 1 or ac < 1:
            raise ValueError("This step needs another table adapter")
        have = int((self.pool.get(actor) or {}).get(attribute) or 0)
        if have < 1:
            raise ValueError(unaffordable_pool(attribute, 1, have))

    def _op_strike(self, frame, step) -> str:
        actor = str(frame.get("actor") or "table")
        self.ensure_actor(actor)
        self.strike_room(actor, step)
        aim = str(self.aim or "other")
        if aim == actor:
            raise ValueError("Choose another actor")
        attribute = str(step.get("attribute") or "")
        damage = int(step.get("damage") or 0)
        ac = int(step.get("ac") or 0)
        drawn = self._faces_for("strike", 1, 20)
        natural = int(drawn[0])
        pool = dict(self.pool.get(actor) or {})
        left = int(pool.get(attribute) or 0) - 1
        if left <= 0:
            pool.pop(attribute, None)
        else:
            pool[attribute] = left
        self.pool[actor] = pool
        if natural != 1 and (natural == 20 or natural >= ac):
            self.wounds[aim] = int(self.wounds.get(aim) or 0) + damage
        return "next"

    def _op_face(self, frame, step) -> str:
        actor = str(frame.get("actor") or "table")
        self.face_room(actor, step)
        die_id = str(step.get("die") or "")
        attribute = str(step.get("attribute") or "")
        index = int(step.get("index"))
        die = next(row for row in self.dice[actor] if row.get("id") == die_id)
        face = die["faces"][index]
        if not isinstance(face, dict):
            face = {}
            die["faces"][index] = face
        shown = int(face.get(attribute) or 0) > 0
        face[attribute] = int(face.get(attribute) or 0) + 1
        if not shown:
            self._adjust(frame, step["resource"], actor, 1, group="effect", committed=True)
        return "next"

    def _live_doc(self):
        live = dict(self.doc)
        live["cards"] = self.cards
        return live

    def _party_actors(self, frame) -> list:
        actors = set()
        actor = str(frame.get("actor") or "")
        if actor:
            actors.add(actor)
        for seat in self.seats:
            if seat:
                actors.add(str(seat))
        for key in self.values:
            if isinstance(key, tuple) and key and key[0] not in ("shared", "track"):
                actors.add(str(key[0]))
        return sorted(actors)

    def _held(self, resource: str, actor: str) -> int:
        meta = self.resources.get(resource) or {}
        slot = self.slot(resource, actor)
        if slot in self.values:
            return int(self.values[slot])
        return int(meta.get("initial", 0))

    def _matching_count(self, resource: str, want: int) -> int:
        frame = self.stack[-1] if self.stack else {"actor": "table"}
        return sum(1 for actor in self._party_actors(frame) if self._held(resource, actor) == want)

    def _upsert_card(self, row: dict) -> None:
        card_id = str(row.get("id") or "")
        if not card_id:
            return
        for index, card in enumerate(self.cards):
            current = card.get("id") if isinstance(card, dict) else card
            if str(current) == card_id:
                if isinstance(card, dict):
                    merged = dict(card)
                    merged.update(row)
                    self.cards[index] = merged
                else:
                    self.cards[index] = dict(row)
                return
        self.cards.append(dict(row))

    def _op_place(self, frame, step) -> str:
        card = str(step.get("card") or "")
        zone = str(step.get("zone") or "")
        if not card or not zone:
            raise ProcedureError("place needs a card and a zone")
        actor = str(frame.get("actor") or "table")
        self.ensure_actor(actor)
        key = _stored_key(self.doc, self.zones, zone, actor)
        pile = self.zones.setdefault(key, [])
        if card not in [_card_id(item) for item in pile]:
            pile.append(card)
        row = {"id": card}
        for field in ("label", "text", "cites", "gap", "icons"):
            if field in step:
                row[field] = step[field]
        self._upsert_card(row)
        return "next"

    def _op_amend(self, frame, step) -> str:
        card = str(step.get("card") or "")
        if not card:
            raise ProcedureError("amend needs a card")
        row = {"id": card}
        for field in ("label", "text", "cites", "gap", "icons"):
            if field in step:
                row[field] = step[field]
        self._upsert_card(row)
        return "next"

    def _op_move(self, frame, step) -> str:
        card = self._eval(frame, step.get("card")) if isinstance(step.get("card"), dict) else step.get("card")
        dest = str(step.get("to"))
        source = step.get("from")
        actor = str(frame.get("actor") or "table")
        self.ensure_actor(actor)
        source_key = _stored_key(self.doc, self.zones, source, actor) if source else None
        dest_key = _stored_key(self.doc, self.zones, dest, actor)
        moved = _take_card(self.zones, card, source_key)
        if moved is None:
            self.events.append({"id": "invalid_target", "for": "table", "payload": {"card": card}})
            return "next"
        self.zones.setdefault(dest_key, []).append(moved)
        self._record_zone(frame, source or "", dest, moved)
        return "next"

    def _op_reveal(self, frame, step) -> str:
        self.revealed = True
        card = step.get("card")
        if isinstance(card, dict):
            card = self._eval(frame, card)
        self.events.append({"id": "card_revealed", "for": "audio", "payload": {"card": _card_id(card)}})
        self._check_events()
        return "next"

    def _op_search(self, frame, step) -> str:
        actor = str(frame.get("actor") or "table")
        self.ensure_actor(actor)
        key = _stored_key(self.doc, self.zones, str(step.get("zone") or ""), actor)
        zone = self.zones.get(key) or []
        want = step.get("card")
        found = next((item for item in zone if _card_id(item) == want), None)
        if step.get("as"):
            self._bind(frame, step["as"], found, "card")
        return "next"

    def _op_exchange(self, frame, step) -> str:
        left = self._eval(frame, step.get("left")) if isinstance(step.get("left"), dict) else step.get("left")
        right = self._eval(frame, step.get("right")) if isinstance(step.get("right"), dict) else step.get("right")
        _swap_cards(self.zones, left, right)
        return "next"

    def _op_exhaust(self, frame, step) -> str:
        _mark_card(self.zones, self._eval(frame, step.get("card")) if isinstance(step.get("card"), dict) else step.get("card"), True)
        return "next"

    def _op_ready(self, frame, step) -> str:
        _mark_card(self.zones, self._eval(frame, step.get("card")) if isinstance(step.get("card"), dict) else step.get("card"), False)
        return "next"

    def _op_token_draw(self, frame, step) -> str:
        source = str(step.get("from") or "bag")
        pile = self.zones.get(source) or []
        if not pile:
            self.events.append({"id": "empty_supply", "for": "table", "payload": {"zone": source}})
            return "next"
        index = self.rng.index(len(pile))
        token = pile.pop(index)
        if isinstance(token, dict):
            token = dict(token)
            token["hidden"] = not bool(step.get("reveal", True))
        dest = "revealed" if step.get("reveal", True) else "held"
        self.zones.setdefault(dest, []).append(token)
        if step.get("as"):
            frame["captures"][step["as"]] = {
                "type": "token", "value": token, "original": copy.deepcopy(token),
                "revisions": [], "faces": [token.get("face")] if isinstance(token, dict) else [],
                "readings": {}, "visibility": "public" if step.get("reveal", True) else "owner",
                "owner": frame["actor"], "source": f"{frame['id']}:token_draw",
            }
            self._bind(frame, step["as"], token, "token",
                       visibility="public" if step.get("reveal", True) else "owner")
        return "next"

    def _op_token_transfer(self, frame, step) -> str:
        token = self._eval(frame, step["token"]) if isinstance(step.get("token"), dict) else step.get("token")
        if isinstance(token, dict):
            token["owner"] = str(step.get("to") or frame["actor"])
        return "next"

    def _op_token_face(self, frame, step) -> str:
        token = self._eval(frame, step["token"]) if isinstance(step.get("token"), dict) else step.get("token")
        if isinstance(token, dict):
            before = token.get("face")
            token["face"] = step.get("face")
            token.setdefault("revisions", []).append(before)
        return "next"

    def _op_token_return(self, frame, step) -> str:
        token = self._eval(frame, step["token"]) if isinstance(step.get("token"), dict) else step.get("token")
        dest = str(step.get("to") or "bag")
        _take_token(self.zones, token)
        self.zones.setdefault(dest, []).append(token)
        return "next"

    def _op_effect(self, frame, step) -> str:
        duration = step.get("duration") or {}
        rounds = duration.get("rounds") if isinstance(duration, dict) else None
        self.effects.append({
            "id": step.get("id") or step.get("as") or "effect",
            "priority": int(step.get("priority") or 0),
            "while": step.get("while"),
            "listen": step.get("listen"),
            "resource": step.get("resource"),
            "add": int(step.get("add") or 0),
            "rounds": None if rounds is None else int(rounds),
            "when_other": bool(step.get("when_other")),
            "owner": step.get("owner") or frame["actor"],
            "on_expire": step.get("on_expire"),
            "expired": False,
            "source": frame["id"],
            **({"replace": int(step["replace"])} if step.get("replace") is not None else {}),
        })
        self.effects.sort(key=lambda item: (item["priority"], item["id"]))
        return "next"

    def _op_emit(self, frame, step) -> str:
        self.events.append({
            "id": step.get("event"), "for": step.get("for") or "narrative",
            "payload": step.get("payload") or {}, "source": frame["id"],
        })
        return "next"

    def _op_end(self, frame, step) -> str:
        self.ended = step.get("outcome") or "ended"
        self.events.append({"id": self.ended, "for": "scenario", "payload": {}})
        return "next"

    def _track_slot(self, track: str, actor: str):
        meta = self.tracks_meta.get(track) or {}
        if meta.get("owner") == "personal":
            return ("track", actor, track)
        return ("track", track)

    def _event_track(self, track: str) -> int:
        actor = "table"
        if self.stack:
            actor = self.stack[-1].get("actor") or "table"
        return self._track_value(track, actor)

    def _track_value(self, track: str, actor: str) -> int:
        slot = self._track_slot(track, actor)
        if slot in self.values:
            return int(self.values[slot])
        meta = self.tracks_meta.get(track) or {}
        if meta.get("owner") == "personal":
            return int(meta.get("initial", 0))
        return 0

    def _op_advance(self, frame, step) -> str:
        if step.get("target") == "other":
            raise ProcedureError("Other-seat track changes require the Rust executor")
        everyone = step.get("target") == "party"
        for actor in self._keepers(frame, step) if everyone else [frame.get("actor") or "table"]:
            self._advance_for(frame, step, actor)
        return "next"

    def _advance_for(self, frame, step, actor) -> None:
        tid = step.get("track")
        slot = self._track_slot(tid, actor)
        before = int(self._track_value(tid, actor))
        amount = int(self._eval(frame, step.get("amount")) if isinstance(step.get("amount"), dict) else step.get("amount") or 1)
        meta = self.tracks_meta.get(tid) or {}
        after = max(int(meta.get("min", 0)), min(int(meta.get("max", before + amount)), before + amount))
        self.values[slot] = after
        self._record(frame, f"{frame['id']}:advance", "staged", True, slot, before, after)
        self._check_events()

    def _op_unlock(self, frame, step) -> str:
        actor = self._target_actor(frame, step.get("target"))
        self.unlocked.setdefault(actor, [])
        ability = str(step.get("ability") or "")
        if ability not in self.unlocked[actor]:
            self.unlocked[actor].append(ability)
        self._line(frame, "unlock", ability)
        return "next"

    def _op_target(self, frame, step) -> str:
        items = list(self._eval(frame, step.get("of")) or [])
        who = step.get("who")
        if who == "everyone":
            chosen = items
            kind = "collection"
        elif who == "random":
            chosen = items[self.rng.index(len(items))] if items else None
            kind = "entity"
        elif who == "self":
            chosen = frame["actor"]
            kind = "entity"
        else:
            chosen = items[0] if items else None
            kind = "entity"
        if step.get("as"):
            self._bind(frame, step["as"], chosen, kind)
        return "next"

    def _op_reroll(self, frame, step) -> str:
        cap = self._capture(frame, str(step.get("roll")))
        count = int(step.get("count") or 1)
        indices = list(step.get("indices") or range(min(count, len(cap.get("faces") or []))))
        name = str(step.get("as") or (str(step.get("roll")) + ".reroll"))
        replacement = self._faces_for(name, len(indices), int(step.get("sides") or 10))
        faces = list(cap.get("faces") or [])
        for offset, index in enumerate(indices):
            if index < len(faces) and offset < len(replacement):
                faces[index] = int(replacement[offset])
        cap["revisions"].append(list(faces))
        cap["faces"] = faces
        # Readings follow the new faces. The original list is untouched.
        cap["readings"] = _readings_of(faces)
        self._recount(cap, step)
        self._line(frame, "reroll", f"{step.get('roll')} {faces}")
        return "next"

    def _recount(self, cap, step) -> None:
        """Re-read a captured roll after a reroll. The original faces stay on the capture."""
        rules = cap.get("rules")
        if rules and rules.get("instrument") == "storyteller":
            from .engines.storyteller import roll as storyteller_roll
            outcome = storyteller_roll(
                list(cap["faces"]),
                difficulty=int(rules["difficulty"]),
                again=rules.get("again"),
                ones_cancel=rules.get("ones_cancel"),
                botch_on_ones=rules.get("botch_on_ones"),
                marginal_at=int(rules["marginal_at"]),
                complete_at=int(rules["complete_at"]),
                exceptional_at=int(rules["exceptional_at"]),
            )
            cap["readings"]["successes"] = int(outcome.total)
            cap["readings"]["margin"] = -1 if outcome.level == "botch" else int(outcome.total)
            cap["level"] = outcome.level
            cap["detail"] = dict(outcome.detail or {})
            return
        mode = cap.get("mode") or "sum"
        bonus = int(cap.get("bonus") or 0)
        faces = [int(face) for face in cap.get("faces") or []]
        if mode == "highest":
            base = max(faces) if faces else 0
        elif mode == "lowest":
            base = min(faces) if faces else 0
        elif mode == "successes" and step.get("success_at"):
            base = count_at(faces, int(step["success_at"]))
        else:
            base = sum(faces)
        final = checked_add(base, bonus)
        against = cap.get("against")
        cap["readings"]["successes"] = final
        cap["readings"]["margin"] = final if against is None else shared_margin(final, int(against))
        cap["value"] = final

    def _bind_outputs(self, frame) -> None:
        outputs = {}
        for out in frame["procedure"].get("outputs") or []:
            name = out.get("name")
            if name in self.originals:
                outputs[name] = self.originals[name]
            elif name in frame["locals"]:
                outputs[name] = frame["locals"][name]
        frame["outputs"] = outputs

    def _close(self, frame) -> None:
        # The frame leaves the stack when it finishes. Its visibility stays,
        # so a later seat still sees only what it was granted. A helper keeps
        # its own captures; the caller can still read a copy that it does not overwrite.
        entry = {
            "locals_meta": copy.deepcopy(frame.get("locals_meta") or {}),
            "outputs": dict(frame.get("outputs") or {}),
        }
        if frame.get("parent") is not None and frame.get("captures"):
            entry["captures"] = copy.deepcopy(frame["captures"])
        self.projection.append(entry)
        if frame in self.stack:
            self.stack.remove(frame)
        if not self.stack:
            return
        parent = self.stack[-1]
        for name, cap in frame.get("captures", {}).items():
            parent["captures"].setdefault(name, cap)
            parent["captures"][f"{frame['id']}.{name}.{len(self.projection)}"] = copy.deepcopy(cap)
        key = parent.get("waiting_call")
        if key and key in parent["mem"]:
            parent["mem"][key]["outputs"] = dict(frame["outputs"])
            parent["waiting_call"] = None

    def _check_events(self) -> None:
        for event in self.doc.get("events") or []:
            if event.get("id") in self.fired:
                continue
            if self._event_on(event.get("when") or {}):
                self.fired.add(event["id"])
                self.events.append({
                    "id": event["id"], "for": event.get("for") or "narrative",
                    "payload": {}, "source": "event",
                })
        for ending in self.doc.get("ends") or []:
            if self.ended:
                break
            if self._event_on(ending.get("when") or {}):
                self.ended = ending.get("outcome") or ending.get("id")
                self.events.append({"id": self.ended, "for": "scenario", "payload": {}})

    def _event_on(self, when: dict) -> bool:
        if not when:
            return False
        if "track" in when and "at" in when and not isinstance(when.get("at"), bool):
            try:
                mark = int(when["at"])
            except (TypeError, ValueError):
                mark = None
            if mark is not None:
                return int(self._event_track(when["track"])) >= mark
        if "track" in when and "below" in when:
            return int(self._event_track(when["track"])) < int(when["below"])
        if when.get("at_max") and when.get("track"):
            meta = self.tracks_meta.get(when["track"]) or {}
            return int(self._event_track(when["track"])) >= int(meta.get("max", 0))
        if when.get("reveal"):
            return self.revealed
        if "resource" in when and when.get("at_min"):
            # Any owner at the minimum counts. Personal resources use each actor seen.
            minimum = 0
            meta = self.resources.get(when["resource"]) or {}
            minimum = int(meta.get("min", 0))
            for key, value in self.values.items():
                if isinstance(key, tuple) and len(key) == 2 and key[1] == when["resource"]:
                    if int(value) <= minimum:
                        return True
        return False

    def tick(self) -> None:
        """End one turn. Timed effects and conditions count down together."""
        from .core_bridge import require_python_gameplay
        require_python_gameplay("turn")
        surviving = []
        for effect in self.effects:
            if effect.get("rounds") is None:
                surviving.append(effect)
                continue
            effect["rounds"] = int(effect["rounds"]) - 1
            if effect["rounds"] <= 0:
                effect["expired"] = True
                expire = effect.get("on_expire") or {}
                if expire.get("clock"):
                    self.events.append({
                        "id": "clock", "for": "world",
                        "payload": {"clock": expire["clock"], "advance": int(expire.get("advance") or 1)},
                        "source": effect.get("id"),
                    })
            else:
                surviving.append(effect)
        self.effects = surviving
        kept = []
        for row in self.conditions:
            if not isinstance(row, dict):
                continue
            span = _duration_span(row.get("duration"))
            if span is None:
                kept.append(row)
                continue
            duration = dict(row["duration"])
            left = int(duration[span]) - 1
            duration[span] = left
            if left <= 0:
                cid = row.get("id")
                self.events.append({
                    "id": "condition_expired",
                    "for": "world",
                    "payload": {"id": cid, "owner": row.get("owner")},
                    "source": cid,
                    "expired": cid,
                })
                continue
            kept.append({**row, "duration": duration})
        self.conditions = kept

    def _line(self, frame, kind, text) -> None:
        self.trace.append({
            "procedure": frame.get("id"), "kind": kind, "text": text,
            "step": self._key(frame) if frame.get("seq") is not None else "",
        })

    def _snapshot_state(self) -> dict:
        return {
            "values": {json.dumps(list(key), ensure_ascii=False) if isinstance(key, tuple) else str(key): value
                       for key, value in self.values.items()},
            "rng": self.rng.to_dict(),
        }

    def _result(self, frame) -> dict:
        status = self.pause["kind"] if self.pause else frame.get("status", "completed")
        if status == "running":
            status = "completed"
        result = {
            "status": status,
            "reason": frame.get("reason") or "",
            "outputs": dict(frame.get("outputs") or {}),
            "trace": list(self.trace),
            "explanation": list(self.explanation),
            "events": list(self.events),
            "mutations": list(self.mutations),
            "captures": _public_captures(frame),
            "spent": self.spent,
            "ended": self.ended,
            "unlocked": copy.deepcopy(self.unlocked),
            "conditions": copy.deepcopy(self.conditions),
            "zones": self._result_zones(frame),
            "waiting": dict(self.pause) if self.pause else None,
            "session": self.to_dict(),
            "values": {json.dumps(list(key), ensure_ascii=False) if isinstance(key, tuple) else str(key): value
                       for key, value in self.values.items()},
        }
        if self.settled is not None:
            result["settled"] = self.settled
        if self.originals:
            result["originals"] = dict(self.originals)
        return result

    def _result_zones(self, frame) -> dict:
        """Acting-seat view of personal piles, keeping the stored keys."""
        zones = copy.deepcopy(self.zones)
        actor = str((frame or {}).get("actor") or "table")
        for zone in self.doc.get("zones") or []:
            if not isinstance(zone, dict) or not zone.get("id"):
                continue
            zone_id = zone["id"]
            key = _stored_key(self.doc, zones, zone_id, actor)
            if key != zone_id and key in zones:
                zones[zone_id] = copy.deepcopy(zones[key])
        return zones

    def to_dict(self) -> dict:
        frames = []
        for frame in self.stack:
            item = {key: value for key, value in frame.items() if key != "parent"}
            item["procedure"] = frame["procedure"]["id"]
            item["parent"] = bool(frame.get("parent"))
            frames.append(item)
        return {
            "revision": self.doc.get("revision"),
            "document": self.doc,
            "seed_state": self.rng.to_dict(),
            "force": self.force,
            "queue": self.queue,
            "stepping": self.stepping,
            "values": {json.dumps(list(key), ensure_ascii=False): value for key, value in self.values.items()},
            "facts": list(self.facts),
            "zones": self.zones,
            **({"cards": copy.deepcopy(self.cards)} if self.cards != list(self.doc.get("cards") or []) else {}),
            **({"dice": copy.deepcopy(self.dice)} if self.dice else {}),
            **({"pool": copy.deepcopy(self.pool)} if self.pool else {}),
            **({"blows": copy.deepcopy(self.blows)} if self.blows else {}),
            **({"wounds": copy.deepcopy(self.wounds)} if self.wounds else {}),
            **({"aim": self.aim} if self.aim else {}),
            **({"seats": list(self.seats)} if self.seats else {}),
            "effects": self.effects,
            "conditions": self.conditions,
            "mutations": self.mutations,
            "events": self.events,
            "fired": list(self.fired),
            "trace": self.trace,
            "explanation": self.explanation,
            "done_procs": self.done_procs,
            "unlocked": self.unlocked,
            "ended": self.ended,
            "spent": self.spent,
            "applied": self.applied,
            "pause": self.pause,
            "revealed": self.revealed,
            "frames": frames,
            "projection": self.projection,
            "tape": self.tape,
            "prompt_epoch": self.prompt_epoch,
            "snapshots": self.snapshots,
            **({"external_roller": True} if self.external_roller else {}),
        }

    @classmethod
    def from_dict(cls, data: dict) -> "Runner":
        doc = data["document"]
        runner = cls(doc, seed=1)
        runner.rng = _Rng.from_dict(data.get("seed_state") or {"state": 1})
        runner.force = data.get("force") or {}
        runner.queue = list(data.get("queue") or [])
        runner.stepping = bool(data.get("stepping"))
        runner.external_roller = bool(data.get("external_roller"))
        runner.values = {tuple(json.loads(key)): value for key, value in (data.get("values") or {}).items()}
        runner.facts = set(data.get("facts") or [])
        runner.zones = data.get("zones") or {}
        if "cards" in data:
            runner.cards = copy.deepcopy(data.get("cards") or [])
        runner.dice = copy.deepcopy(data.get("dice") or {})
        runner.pool = copy.deepcopy(data.get("pool") or {})
        runner.blows = copy.deepcopy(data.get("blows") or {})
        runner.wounds = copy.deepcopy(data.get("wounds") or {})
        runner.aim = str(data.get("aim") or "")
        runner.seats = [
            str(row.get("id") if isinstance(row, dict) else row)
            for row in (data.get("seats") or [])
            if (row.get("id") if isinstance(row, dict) else row)
        ]
        runner.effects = data.get("effects") or []
        runner.conditions = data.get("conditions") or []
        runner.mutations = data.get("mutations") or []
        runner.events = data.get("events") or []
        runner.fired = set(data.get("fired") or [])
        runner.trace = data.get("trace") or []
        runner.explanation = data.get("explanation") or []
        runner.done_procs = data.get("done_procs") or []
        runner.unlocked = data.get("unlocked") or {}
        runner.ended = data.get("ended")
        runner.spent = int(data.get("spent") or 0)
        runner.applied = data.get("applied") or {}
        runner.pause = data.get("pause")
        runner.revealed = bool(data.get("revealed"))
        runner.snapshots = data.get("snapshots") or []
        runner.projection = list(data.get("projection") or [])
        runner.tape = [
            {"name": item.get("name"), "faces": list(item.get("faces") or []), "forced": bool(item.get("forced"))}
            for item in (data.get("tape") or [])
            if isinstance(item, dict)
        ]
        runner.prompt_epoch = int(data.get("prompt_epoch") or 0)
        frames = []
        for item in data.get("frames") or []:
            proc = runner.procedures[item["procedure"]]
            frame = dict(item)
            frame["procedure"] = proc
            frame["id"] = proc["id"]
            frame["parent"] = None
            frames.append(frame)
        for index, frame in enumerate(frames):
            if index > 0 and item_parent(data["frames"][index]):
                frame["parent"] = frames[index - 1]
        runner.stack = frames
        return runner


def item_parent(frame_dict) -> bool:
    return bool(frame_dict.get("parent"))


def _calc(op: str, args: list, rounding: str):
    numbers = []
    for arg in args:
        if isinstance(arg, bool):
            numbers.append(arg)
        elif isinstance(arg, dict):
            numbers.append(arg.get("readings", {}).get("margin", arg.get("value", 0)))
        else:
            numbers.append(arg)
    if op in ("eq", "gt", "lt", "gte", "lte"):
        left, right = numbers[0], numbers[1] if len(numbers) > 1 else None
        if op == "eq":
            return left == right
        if op == "gt":
            return left > right
        if op == "lt":
            return left < right
        if op == "gte":
            return left >= right
        return left <= right
    for arg in numbers:
        if isinstance(arg, bool):
            raise ProcedureError("a boolean is not a number")
    vals = [int(arg) for arg in numbers]
    if op == "add":
        return _fit(sum(vals))
    if op == "sub":
        return _fit(vals[0] - sum(vals[1:]))
    if op == "mul":
        total = 1
        for val in vals:
            total *= val
        return _fit(total)
    if op == "div":
        if len(vals) < 2 or vals[1] == 0:
            raise ProcedureError("division by zero")
        return _fit(_round(vals[0] / vals[1], rounding))
    if op == "half":
        return _fit(_round(vals[0] / 2, rounding))
    if op == "cap":
        return _fit(min(vals[0], vals[1]))
    if op == "min":
        return _fit(min(vals))
    if op == "max":
        return _fit(max(vals))
    raise ProcedureError(f"unknown arithmetic {op}")


def _choice_value(step, raw):
    if isinstance(raw, dict):
        raw = raw.get("option", raw.get("value", raw.get("reaction")))
    options = step.get("options") or []
    for option in options:
        if isinstance(option, dict) and option.get("id") == raw:
            return option.get("value", raw)
        if option == raw:
            return raw
    return raw


def _external_value(step, raw):
    """The typed answer, or None when it is outside the declared domain.

    A missing or untyped answer stays unanswered. It is not read as zero.
    """
    if isinstance(raw, dict):
        if "value" in raw:
            raw = raw["value"]
        elif "option" in raw:
            raw = raw["option"]
        else:
            raw = raw.get("reaction")
    spec = step.get("external") if isinstance(step.get("external"), dict) else {}
    allowed = spec.get("allowed")
    if isinstance(allowed, list) and allowed:
        matched = _match_allowed(allowed, raw)
        if matched is None:
            return None
        raw = matched
    domain = spec.get("domain")
    kind = step.get("type") or "number"
    if kind == "number" or domain == "integer" or (
        isinstance(domain, dict) and domain.get("type") == "integer"
    ):
        if not _is_int(raw):
            return None
        if isinstance(domain, dict):
            if "min" in domain and raw < int(domain["min"]):
                return None
            if "max" in domain and raw > int(domain["max"]):
                return None
        return int(raw)
    if kind == "boolean":
        return raw if isinstance(raw, bool) else None
    return raw


def _match_allowed(allowed, raw):
    for item in allowed:
        if isinstance(item, dict) and item.get("id") == raw:
            return item.get("value", raw)
        if item == raw:
            return raw
    return None


def _reaction_name(raw):
    if isinstance(raw, dict):
        return raw.get("reaction", raw.get("option", raw.get("procedure")))
    return raw


def _card_id(card) -> str:
    if isinstance(card, dict):
        return str(card.get("id") or "")
    return str(card)


def _personal_zone(zone) -> bool:
    return isinstance(zone, dict) and zone.get("owner") == "personal"


def _zone_meta(doc, zone_id):
    for zone in doc.get("zones") or []:
        if isinstance(zone, dict) and zone.get("id") == zone_id:
            return zone
    return None


def _card_meta(doc, card_id):
    for card in doc.get("cards") or []:
        if isinstance(card, dict) and card.get("id") == card_id:
            return card
        if card == card_id:
            return {"id": card_id}
    return None


def _pile_key(doc, zone, actor) -> str:
    meta = _zone_meta(doc, zone)
    if meta and _personal_zone(meta) and actor:
        return f"{actor}/{zone}"
    return str(zone)


def _stored_key(doc, zones, zone, actor) -> str:
    key = _pile_key(doc, zone, actor)
    if key in zones:
        return key
    if key != zone and zone in zones:
        return str(zone)
    return key


def _seed_personal_zones(doc, zones, actor) -> None:
    if not actor:
        return
    for zone in doc.get("zones") or []:
        if not _personal_zone(zone) or not zone.get("id"):
            continue
        zone_id = zone["id"]
        if zone_id in zones:
            continue
        key = f"{actor}/{zone_id}"
        starts = zone.get("starts") if isinstance(zone.get("starts"), dict) else None
        opening = starts.get(actor) if starts and actor in starts else (zone.get("initial") or [])
        zones.setdefault(key, [copy.deepcopy(item) for item in opening])


def _zone_visible(zone, actor, gm=False) -> bool:
    if gm:
        return True
    visibility = (zone or {}).get("visibility") or "public"
    if visibility == "gm":
        return False
    if visibility == "owner":
        owner = (zone or {}).get("owner") or ""
        return owner in ("", "personal", actor)
    return True


def project_zones(doc, zones, actor, gm=False) -> dict:
    """Seat view of card piles. Hidden and other seats' personal piles stay off."""
    out = {}
    stored = zones or {}
    for zone in doc.get("zones") or []:
        if not isinstance(zone, dict) or not zone.get("id"):
            continue
        zone_id = zone["id"]
        if not _zone_visible(zone, actor, gm):
            continue
        key = _stored_key(doc, stored, zone_id, actor)
        pile = stored.get(key, stored.get(zone_id, []))
        out[zone_id] = [_card_id(card) for card in pile]
    if gm:
        for key, pile in stored.items():
            out.setdefault(key, [_card_id(card) for card in pile])
    else:
        for key, pile in stored.items():
            if "/" in str(key) or key in out:
                continue
            meta = _zone_meta(doc, key)
            if meta is None or _zone_visible(meta, actor, gm):
                out[key] = [_card_id(card) for card in pile]
    return out


def _cites_of(card) -> list:
    cites = []
    for item in (card or {}).get("cites") or []:
        text = str(item).strip()
        if text:
            cites.append(text)
    cites.sort()
    return cites


def _grounded(card) -> bool:
    return bool((card or {}).get("gap")) or bool(_cites_of(card))


def _icon_count(doc, card_id, icon) -> int:
    meta = _card_meta(doc, card_id) or {}
    icons = meta.get("icons") or {}
    try:
        return int(icons.get(icon) or 0)
    except (TypeError, ValueError):
        return 0


def _pile_cards(doc, zones, zone, actor) -> list:
    key = _stored_key(doc, zones, zone, actor)
    pile = zones.get(key, zones.get(zone, []))
    return [_card_id(card) for card in pile if _card_id(card)]


def _digest_of(doc, cards) -> int:
    if not cards:
        return 0
    rows = []
    for card_id in cards:
        meta = _card_meta(doc, card_id) or {}
        rows.append({
            "id": str(card_id).strip(),
            "text": str(meta.get("text") or "").strip(),
            "cites": _cites_of(meta),
            "gap": bool(meta.get("gap")),
        })
    payload = json.dumps(rows, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    digest = int(hashlib.sha256(payload.encode("utf-8")).hexdigest()[:12], 16)
    return digest or 1


def _read_pile(doc, zones, actor, refer, reading, at=None):
    if refer.startswith("zone."):
        cards = _pile_cards(doc, zones, refer[5:], actor)
        if reading == "count":
            return len(cards)
        if reading == "icons":
            icon = str(at or "")
            if not icon:
                raise ProcedureError("an icon reading needs the icon name")
            return sum(_icon_count(doc, card, icon) for card in cards)
        if reading == "ungrounded":
            return sum(1 for card in cards if not _grounded(_card_meta(doc, card)))
        if reading == "digest":
            return _digest_of(doc, cards)
        raise ProcedureError(f"unknown reading {reading}")
    if refer.startswith("card."):
        if reading == "icons":
            icon = str(at or "")
            if not icon:
                raise ProcedureError("an icon reading needs the icon name")
            return _icon_count(doc, refer[5:], icon)
        raise ProcedureError(f"unknown reading {reading}")
    raise ProcedureError(f"missing reference {refer}")


def _take_card(zones, card, source=None):
    want = _card_id(card)
    names = [source] if source else list(zones)
    for name in names:
        pile = zones.get(name) or []
        for index, item in enumerate(pile):
            if _card_id(item) == want:
                return pile.pop(index)
    return None


def _swap_cards(zones, left, right) -> None:
    found = []
    for name, pile in zones.items():
        for index, item in enumerate(pile):
            if _card_id(item) in (_card_id(left), _card_id(right)):
                found.append((name, index))
    if len(found) == 2:
        (n1, i1), (n2, i2) = found
        zones[n1][i1], zones[n2][i2] = zones[n2][i2], zones[n1][i1]


def _mark_card(zones, card, exhausted: bool) -> None:
    want = _card_id(card)
    for pile in zones.values():
        for item in pile:
            if isinstance(item, dict) and _card_id(item) == want:
                item["exhausted"] = exhausted


def _take_token(zones, token) -> None:
    want = _card_id(token)
    for pile in zones.values():
        for index, item in enumerate(list(pile)):
            if item is token or _card_id(item) == want:
                pile.pop(index)
                return


def _public_captures(frame) -> dict:
    captures = {}
    current = frame
    while current is not None:
        for name, cap in (current.get("captures") or {}).items():
            captures.setdefault(name, {
                "type": cap.get("type"),
                "faces": list(cap.get("faces") or []),
                "original": cap.get("original"),
                "revisions": cap.get("revisions") or [],
                "readings": cap.get("readings") or {},
                "level": cap.get("level"),
                "scope": cap.get("scope"),
                "lifetime": cap.get("lifetime"),
                "visibility": cap.get("visibility"),
                "owner": cap.get("owner"),
                "source": cap.get("source"),
                "detail": cap.get("detail"),
                "rules": cap.get("rules"),
            })
        current = current.get("parent")
    return captures


def _checked(doc: dict, revision: str | None) -> dict:
    if not isinstance(doc, dict):
        raise ProcedureError("a ruleset is a procedure document")
    if revision is not None and str(revision) != str(doc.get("revision")):
        raise ProcedureError("This resolution is pinned to a different ruleset revision.")
    return runnable(doc)


def run(doc: dict, procedure_id: str, inputs: dict | None = None, *, seed: int = 1,
        choices: list | None = None, force: dict | None = None, revision: str | None = None,
        actor: str = "table", debug: bool = False, listeners: list | None = None) -> dict:
    checked = _checked(doc, revision)
    runner = Runner(
        checked, seed=seed, force=force, choices=choices, stepping=debug, listeners=listeners,
    )
    return runner.start(procedure_id, inputs or {}, actor=actor)


def resume(session: dict, choice: dict | None = None, *, break_after_pay: bool = False) -> dict:
    """Continue a suspended procedure. The same choice token does not apply twice."""
    data = session
    if isinstance(session, dict) and "document" not in session and "session" in session:
        data = session["session"]
    pause = data.get("pause") or {}
    token = f"{data.get('revision')}:{pause.get('key')}:{len(data.get('mutations') or [])}"
    seats = [str(seat) for seat in (pause.get("participants") or []) if str(seat).strip()]
    if len(seats) >= 2 and isinstance(choice, dict):
        answered = pause.get("answers") if isinstance(pause.get("answers"), dict) else {}
        token = f"{token}:{len(answered)}:{choice.get('actor') or choice.get('seat') or ''}"
    applied = data.setdefault("applied", {})
    if token in applied:
        return applied[token]
    runner = Runner.from_dict(copy.deepcopy(data))
    runner.break_after_pay = break_after_pay
    if runner.stack and choice is not None and len(seats) >= 2:
        result = runner._resume_simultaneous(choice)
        stored = {key: value for key, value in result.items() if key != "session"}
        stored["session"] = runner.to_dict()
        applied[token] = stored
        return result
    if runner.stack and choice is not None:
        frame = runner.stack[-1]
        key = frame.get("waiting_key")
        if key:
            frame["mem"].setdefault(key, {"phase": "ready"})["value"] = choice
        if choice.get("step") == "finish":
            runner.stepping = False
        runner.pause = None
    result = runner._drive()
    stored = {key: value for key, value in result.items() if key != "session"}
    stored["session"] = runner.to_dict()
    applied[token] = stored
    return result


def rewind(session: dict, steps: int = 1) -> dict:
    """The state before the last suspension, still on the same ruleset revision."""
    data = session.get("session") or session
    snaps = data.get("snapshots") or []
    if not snaps:
        return data
    index = max(0, len(snaps) - 1 - max(0, steps))
    restored = dict(data)
    restored["values"] = snaps[index]["values"]
    restored["seed_state"] = snaps[index]["rng"]
    return restored


def branch_from(session: dict, choice: dict) -> dict:
    """Resume a copy, so the original suspension can take the other option."""
    data = copy.deepcopy(session.get("session") or session)
    data["applied"] = {}
    return resume(data, choice)


def simulate(doc: dict, procedure_id: str, inputs: dict | None = None, *, n: int = 20,
             seed: int = 1) -> dict:
    """Many resolutions. Success and what they spent, from the same document."""
    successes = 0
    spent = 0
    for offset in range(max(0, int(n))):
        result = run(doc, procedure_id, inputs or {}, seed=seed + offset)
        outputs = result["outputs"]
        if outputs.get("success") or outputs.get("hit") or outputs.get("resisted"):
            successes += 1
        spent += int(result["spent"])
    return {"n": int(n), "successes": successes, "spent": spent, "revision": doc.get("revision")}


def cannot_act(doc: dict, *, actor: str = "table", resources: dict | None = None) -> bool:
    """True when every published procedure would refuse this actor."""
    checked = normalize(doc)
    for proc in checked["procedures"]:
        runner = Runner(checked, seed=1)
        if resources:
            for key, value in resources.items():
                if isinstance(key, str) and key in runner.resources:
                    runner.values[(actor if runner.resources[key].get("owner", "personal") == "personal"
                                   else runner.resources[key].get("owner", "shared"), key)] = int(value)
        frame = runner._open(proc["id"], {"actor": actor}, actor=actor, parent=None)
        if frame["status"] != "refused":
            return False
    return True


def save_case(doc: dict, procedure_id: str, inputs: dict, result: dict, *, seed: int = 1,
              choices: list | None = None) -> dict:
    """A resolution pinned to the ruleset revision, so a later edit can be asked to reproduce it."""
    return {
        "revision": doc.get("revision"),
        "document": doc,
        "procedure": procedure_id,
        "inputs": inputs,
        "seed": seed,
        "choices": list(choices or []),
        "expect": {"status": result["status"], "outputs": result["outputs"]},
    }


def replay(case: dict) -> dict:
    result = run(
        case["document"], case["procedure"], case.get("inputs") or {},
        seed=int(case.get("seed") or 1), choices=case.get("choices") or [],
        revision=case.get("revision"),
    )
    post = (case.get("expect") or {}).get("post")
    actual = {"status": result["status"], "outputs": result["outputs"]}
    if post is not None and post != actual:
        raise ProcedureError("divergent")
    return result


def view(result: dict, who: str) -> dict:
    """The seat's result, built from what that seat may know.

    A hidden value is omitted. It is not included and then covered up. Two
    seats that differ only by a secret they cannot see get the same view.
    """
    session = result.get("session") or {}
    # Closed frames keep their visibility after they leave the stack.
    # A name still on an open frame uses that later binding.
    current = {}
    for frame in list(session.get("projection") or []) + list(session.get("frames") or []):
        for name, meta in (frame.get("locals_meta") or {}).items():
            current[name] = meta
    hidden = []
    visible = {}
    for name, meta in current.items():
        if _can_see(meta, who):
            visible[name] = meta.get("value")
        else:
            hidden.append(name)
    events = []
    for event in result.get("events") or []:
        meta = {
            "visibility": event.get("visibility", "public"),
            "owner": event.get("owner"),
            "selected": event.get("selected") or [],
        }
        if _can_see(meta, who):
            events.append({key: value for key, value in event.items() if key != "session"})
    outputs = {
        key: value for key, value in (result.get("outputs") or {}).items() if key not in hidden
    }
    return {
        "status": result.get("status"),
        "events": events,
        "outputs": outputs,
        "values": visible,
        "hidden": hidden,
        "who": who,
    }


def _can_see(meta: dict, who: str) -> bool:
    if who == "gm":
        return True
    vis = meta.get("visibility", "public")
    if vis == "public":
        return True
    if vis == "gm":
        return False
    if vis == "owner":
        return who == meta.get("owner")
    if vis == "selected":
        return who in (meta.get("selected") or [])
    return False


def publish(events: list, sink) -> list:
    """Hand events to the scenario, the table, and the GM. They do not write procedure state."""
    delivered = []
    for event in events:
        sink(dict(event))
        delivered.append(dict(event))
    return delivered


def invoke(doc: dict, procedure_id: str, inputs: dict | None = None, **kwargs) -> dict:
    """The scenario graph starts a published procedure. The engine remains the writer."""
    return run(doc, procedure_id, inputs or {}, **kwargs)


def run_round(doc: dict, *, seed: int = 1, choices: list | None = None, actor: str = "table") -> dict:
    """A round is a procedure list: each phase, then ongoing effects, then victory."""
    checked = normalize(doc)
    phases = list((checked.get("time") or {}).get("round") or [])
    runner = Runner(checked, seed=seed, choices=choices)
    result = {"status": "completed", "outputs": {}, "trace": [], "events": []}
    for phase in phases:
        if runner.ended:
            break
        frame = runner._open(phase, {}, actor=actor, parent=None)
        if frame["status"] == "refused":
            result = runner._result(frame)
            continue
        runner.stack.append(frame)
        result = runner._drive()
        if str(result["status"]).startswith("waiting"):
            return result
    runner.tick()
    result = runner._result(runner.stack[-1] if runner.stack else {"status": "completed", "outputs": {}, "id": ""})
    result["events"] = list(runner.events)
    result["ended"] = runner.ended
    return result


def sheet_lists(profile: dict) -> dict:
    """Names the procedure document publishes, else the rules the profile already carries."""
    doc = profile.get("procedures") if isinstance(profile, dict) else None
    sheet = doc.get("sheet") if isinstance(doc, dict) else None
    if isinstance(sheet, dict) and any(isinstance(sheet.get(key), list) and sheet.get(key) for key in sheet):
        return sheet
    rules = profile.get("rules") if isinstance(profile, dict) else None
    return rules if isinstance(rules, dict) else {}


def storyteller_outcome(spec: dict, faces: list, *, difficulty: int, willpower: int = 0):
    """Run the Storyteller check procedure on faces the engine already rolled."""
    from .engines.common import Outcome

    doc = storyteller_document(spec)
    result = run(
        doc, "check",
        {"pool": len(faces), "difficulty": int(difficulty), "willpower": int(willpower)},
        force={"check": list(faces)},
    )
    cap = (result.get("captures") or {}).get("check") or {}
    total = int(result["outputs"].get("successes") or 0)
    detail = dict(cap.get("detail") or {})
    detail.setdefault("dice", list(cap.get("faces") or faces))
    detail["successes"] = int((cap.get("readings") or {}).get("successes", total))
    return Outcome(
        success=bool(result["outputs"].get("success")),
        natural=max(faces) if faces else 0,
        total=total,
        modifier=len(faces),
        difficulty=int(difficulty),
        level=cap.get("level") or "fail",
        margin=total,
        detail=detail,
    )


def run_chain(doc: dict, calls: list, *, seed: int = 1, force: dict | None = None,
              choices: list | None = None, actor: str = "table") -> dict:
    """Run several procedures on one table, so a later one sees what the earlier one changed."""
    runner = Runner(_checked(doc, None), seed=seed, force=force, choices=choices)
    result = {"status": "completed", "outputs": {}}
    for procedure_id, inputs in calls:
        result = runner.start(procedure_id, inputs or {}, actor=actor)
        if str(result.get("status", "")).startswith("waiting"):
            return result
    return result


def storyteller_attack_numbers(spec: dict, attack_faces: list, soak_faces: list, *, difficulty: int) -> dict:
    """Attack pool, soak pool, and the damage that remains. Faces are already rolled."""
    from . import core_bridge

    doc = storyteller_document(spec)
    inputs = {
        "attack_pool": len(attack_faces),
        "soak_pool": len(soak_faces),
        "difficulty": int(difficulty),
    }
    force = {"attack": list(attack_faces), "soak": list(soak_faces)}
    if core_bridge.rust_available():
        result = core_bridge.run(core_bridge.RUST, doc, "attack", inputs, force=force)
    else:
        result = run(doc, "attack", inputs, force=force)
    attack = (result.get("captures") or {}).get("attack") or {}
    soak = (result.get("captures") or {}).get("soak") or {}
    return {
        "damage": int(result["outputs"].get("damage") or 0),
        "hit": bool(result["outputs"].get("hit")),
        "attack_total": int((attack.get("readings") or {}).get("successes") or 0),
        "soak_total": int((soak.get("readings") or {}).get("successes") or 0),
        "attack_level": attack.get("level"),
        "soak_level": soak.get("level"),
        "dice": list(attack.get("faces") or attack_faces),
        "soak_dice": list(soak.get("faces") or soak_faces),
    }


def shown_faces() -> dict:
    """The recorded pool fixture: the shown-face counts the opening test already runs."""
    return {"brawn": 3, "finesse": 0, "vision": 2, "insight": 1}


def _resource_name(key) -> str:
    if not isinstance(key, str) or not key.startswith("["):
        return ""
    try:
        parts = json.loads(key)
    except json.JSONDecodeError:
        return ""
    if isinstance(parts, list) and len(parts) == 2 and isinstance(parts[1], str):
        return parts[1]
    return ""


def pool_counts(values: dict | None) -> dict:
    """Brawn, Finesse, Vision and Insight as the runner left them."""
    names = ("brawn", "finesse", "vision", "insight")
    found = {}
    for key, value in (values or {}).items():
        name = _resource_name(key)
        if name in names and isinstance(value, int) and not isinstance(value, bool):
            found[name] = value
    return found


def _sample_inputs(doc: dict, procedure: str) -> dict:
    """Values Try It can feed a procedure that the caller did not fill in."""
    bag = {
        "pool": 5, "difficulty": 6, "willpower": 0,
        "character": "ada", "intensity": 2, "source": "door", "will": 3,
        "proficiency": 2, "target": 12, "left": 3, "right": 2,
        "dice": 2, "dc": 12, "modifier": 2, "bonus": 2, "value": 50,
        "skill": 12, "opposition": 2, "rating": 2, "spend": 1,
        "ac": 12, "to_hit": 2, "marked": 0, "current": 8, "amount": 1,
        "role": "composer", "opacity": 4, "ticks": 4, "drift": 0,
        "position": "risky", "effect": "standard", "attribute": "Warfare",
        "tactic": "attribute", "severity": "mild", "wound": "cr", "kind": "dodge",
        "ability": "Vision", "tag": "cut", "brawn": 1, "finesse": 1,
        "vision": 1, "insight": 1, "kept": 0, "need": 1, "success_on": 6,
        "level": 1, "score": 10, "damage": 4, "partial": 3, "environment": 0,
        "choice": 0, "per_point": 0, "spent": 0, "excess": 0, "omen": 0,
        "natural": 10, "other": 8, "confirm": 15, "threat": 20,
        "a_skill": 12, "b_skill": 10, "stat": 2, "hard": False, "easy": False,
        "advantage": False, "disadvantage": False, "focus": False,
        "footing_changed": False, "leaving": False, "casting": False,
        "used_free_propose": False, "used_free_challenge": False,
        "critical": False, "zero": False, "peeked": False,
    }
    words = {
        "difficulty": "regular", "position": "risky", "effect": "standard",
        "attribute": "Warfare", "tactic": "attribute", "severity": "mild",
        "wound": "cr", "kind": "dodge", "ability": "Vision", "tag": "cut",
        "role": "composer",         "mode": "dodge", "a_level": "regular", "b_level": "regular",
        "style": "4e", "band": "near", "location": "Torso",
    }
    rows = doc.get("procedures") or []
    proc = next((row for row in rows if row.get("id") == procedure), {})
    for inp in proc.get("inputs") or []:
        name = str(inp.get("name") or "")
        if not name:
            continue
        kind = inp.get("type")
        have = bag.get(name)
        if kind == "boolean":
            bag[name] = have if isinstance(have, bool) else False
        elif kind == "entity":
            bag[name] = have if isinstance(have, str) else words.get(name, "ada")
        elif kind == "number" and not isinstance(have, (int, float)):
            bag[name] = 1
        elif name not in bag:
            bag[name] = 1
    return bag


def dispatch(payload: dict) -> dict:
    """One JSON command. An authored document is tried through the table host."""
    command = payload.get("command")
    if command == "validate":
        return {"diagnostics": publication_errors(payload.get("document") or {})}
    if command == "vocabulary":
        return vocabulary()
    if command == "template":
        return configure(payload.get("template") or "fear")
    if command == "source":
        from .sources import resolve_source
        mechanics = payload.get("mechanics") if isinstance(payload.get("mechanics"), dict) else {}
        return resolve_source(
            payload.get("document") or {},
            str(payload.get("procedure") or ""),
            mechanics=mechanics,
            step=payload.get("step") if isinstance(payload.get("step"), str) else None,
            recorded_file=payload.get("recorded_file") if isinstance(payload.get("recorded_file"), str) else None,
        )
    if command in ("sample", "try"):
        if isinstance(payload.get("document"), dict) and payload["document"].get("procedures"):
            return _try_authored(payload)
        if command == "try":
            return {"error": "a try needs a procedure document"}
        from .systems import profile_for
        profile = profile_for(payload.get("ruleset") or "")
        doc = profile.get("procedures") or {}
        return _sample_profile(payload, doc)
    return {"error": "unknown command"}


def _sample_profile(payload: dict, doc: dict) -> dict:
    found = publication_errors(doc) if isinstance(doc, dict) else [{"path": "procedures", "message": "no procedures", "severity": "error"}]
    procedure = payload.get("procedure")
    if not procedure and isinstance(doc, dict):
        rows = doc.get("procedures") or []
        procedure = rows[0]["id"] if rows else ""
    ran = None
    if procedure and not found:
        try:
            supplied = payload.get("inputs") if isinstance(payload.get("inputs"), dict) else None
            fixture = None
            if payload.get("fixture") == "shown-faces" and procedure == "open_pool":
                supplied = shown_faces()
                fixture = {"id": "shown-faces", "label": "Recorded", "inputs": dict(supplied)}
            ran = run(
                doc, procedure,
                supplied if supplied is not None else _sample_inputs(doc, procedure),
                seed=int(payload.get("seed") or 1),
            )
        except ProcedureError as exc:
            found = exc.diagnostics or [{"path": "procedures", "message": str(exc), "severity": "error"}]
            fixture = None
        else:
            ran = _public_run(ran)
    else:
        fixture = None
    body = {"diagnostics": found, "result": ran, "procedure": procedure}
    if fixture:
        body["fixture"] = fixture
    return body


def _try_authored(payload: dict) -> dict:
    """Try the selected procedure. An unfinished sibling stays out of the plan."""
    import sqlite3
    import tempfile
    from pathlib import Path

    from .runtime import Archive
    from .workbench import Workbench

    doc = payload["document"]
    procedure = payload.get("procedure") or doc["procedures"][0]["id"]
    inputs = dict(payload["inputs"]) if isinstance(payload.get("inputs"), dict) else {}
    if "binding_version" in doc:
        from . import core_bridge
        tried = Workbench(doc["procedures"]).closure(procedure)["procedures"]
        wanted = {row["id"] for row in tried}
        doc = dict(doc, procedures=[row for row in doc["procedures"] if row.get("id") in wanted])
        found = core_bridge.input_faults(doc)
        if found:
            return {"diagnostics": [_diag(row["path"], row["message"]) for row in found],
                    "result": None, "procedure": procedure}
        doc = core_bridge.lower_inputs(doc)
    action = next((p for p in doc["procedures"] if p.get("id") == procedure), {})
    resources = {r["id"]: r.get("initial", 0) for r in doc.get("resources") or []}
    numbers = {v["id"]: v["initial"] for v in doc.get("values") or [] if type(v.get("initial")) is int}
    numbers.update(resources)
    for slot in action.get("inputs") or []:
        source = str((slot.get("source") or {}).get("ref") or slot.get("name")).split(".")[-1]
        if slot.get("type") == "number" and source in numbers:
            inputs.setdefault(slot["name"], numbers[source])
    fixture = None
    if payload.get("fixture") == "shown-faces" and procedure == "open_pool":
        inputs = shown_faces()
        fixture = {"id": "shown-faces", "label": "Recorded", "inputs": dict(inputs)}
    bench = Workbench(
        doc.get("procedures") or [],
        revision=str(doc.get("revision") or "1"),
        ruleset_id=str(payload.get("ruleset") or "try"),
        resources=doc.get("resources"),
        tracks=doc.get("tracks"),
        zones=doc.get("zones"),
        values=doc.get("values"),
        cards=doc.get("cards"),
    )
    if not bench.can_try(procedure):
        from .contract import compile_document
        compiled = compile_document(bench.closure(procedure))
        return {
            "diagnostics": compiled.get("diagnostics") or [],
            "result": None,
            "procedure": procedure,
        }
    with tempfile.TemporaryDirectory() as directory:
        archive = Archive(str(Path(directory) / "try.sqlite"))
        try:
            actor = payload.get("actor") or payload.get("seat") or "table"
            start = {
                "command_id": "sample-1",
                "kind": "start",
                "procedure": procedure,
                "seat": actor,
                "actor": actor,
                "inputs": inputs,
                "seed": int(payload.get("seed") or 1),
                "force": payload.get("force"),
            }
            if payload.get("target"):
                start["target"] = payload["target"]
            tried = bench.try_it(archive, start, campaign_id="sample")
            if not tried.get("ok"):
                return {"diagnostics": tried.get("diagnostics", []), "result": None, "procedure": procedure}
            stored = archive.command("sample", "sample-1")
            pause = (((stored or {}).get("result") or {}).get("full") or {}).get("session", {}).get("pause") or {}
            if pause and not pause.get("participant") and payload.get("player_option") in (pause.get("handles") or []):
                tried["result"] = tried["host"].command({
                    "command_id": "sample-player", "kind": "answer", "seat": payload.get("seat") or "table",
                    "choice": {"option": payload["player_option"]},
                })
                stored = archive.command("sample", "sample-player")
                pause = stored["result"]["full"]["session"].get("pause") or {}
            if pause.get("participant") == "gm" and pause.get("external") and "gm_value" in payload:
                number = payload["gm_value"]
                if type(number) is not int or _external_value(pause, number) is None:
                    return {"diagnostics": [_diag(procedure, "Choose a valid GM value")],
                            "result": None, "procedure": procedure}
                tried["result"] = tried["host"].command({
                    "command_id": "sample-gm", "kind": "answer", "seat": "gm", "choice": {"value": number},
                })
                stored = archive.command("sample", "sample-gm")
        finally:
            try:
                archive.conn.close()
            except sqlite3.Error:
                pass
    full = ((stored or {}).get("result") or {}).get("full") or {}
    session = full.get("session") or {}
    changes = []
    for mutation in session.get("mutations") or []:
        key = mutation.get("key") or []
        if len(key) == 2 and not mutation.get("refunded"):
            source = "tracks" if key[0] == "track" else "resources"
            label = next((row.get("label") or row["id"] for row in doc.get(source, [])
                          if row["id"] == key[1]), key[1])
            changes.append(f"{label} · {mutation['before']} → {mutation['after']}")
    for zone, cards in (session.get("zones") or {}).items():
        zone_id = str(zone).rsplit("/", 1)[-1].rsplit(".zone.", 1)[-1]
        before = next((len(z.get("initial") or []) for z in doc.get("zones") or [] if z["id"] == zone_id), 0)
        starts = next((z.get("starts") or {} for z in doc.get("zones") or [] if z["id"] == zone_id), {})
        owner = str(zone).split("/", 1)[0].split(".zone.", 1)[0]
        if isinstance(starts, dict) and owner in starts:
            before = len(starts.get(owner) or [])
        if before != len(cards):
            changes.append(f"{zone} · {before} → {len(cards)} cards")
    for event in full.get("events") or []:
        if event.get("id") == "learn" and event.get("for") == "scenario":
            changes.append(f"Teach the actor · {event.get('payload', {}).get('fact', '')}")
    result = tried["result"]
    body = {
        "diagnostics": [],
        "procedure": procedure,
        "digest": tried["digest"],
        "result": {
            "status": result.get("status"),
            "outputs": result.get("outputs") or {},
            "explanation": session.get("explanation") or [],
            "changes": changes,
            "events": (result.get("events") or [])[:8],
            "trace": (session.get("trace") or [])[-12:],
            "pool": pool_counts(full.get("values")),
            "zones": session.get("zones") or {},
        },
    }
    if fixture:
        body["fixture"] = fixture
    return body


def _public_run(ran: dict) -> dict:
    return {
        "status": ran["status"], "outputs": ran["outputs"],
        "explanation": ran["explanation"], "events": ran["events"][:8],
        "trace": ran["trace"][-12:],
        "pool": pool_counts(ran.get("values")),
    }


def main(argv: list | None = None) -> None:
    """`python -m dmcore.procedures` reads a JSON command on stdin and writes JSON."""
    import sys
    json.dump(dispatch(json.load(sys.stdin)), sys.stdout)


if __name__ == "__main__":
    main()
