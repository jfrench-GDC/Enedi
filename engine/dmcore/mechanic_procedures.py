"""Turn each ruleset's own mechanics into procedures the runner executes.

A procedure reads the ruleset's numbers as ``value`` references and calls the
same function the table uses. Editing a number changes the next run. A blank
ruleset is the same document: values, resources, and steps, with no catalogue
of notes standing in for them.
"""

from __future__ import annotations

import copy
import inspect
import json
import re
from pathlib import Path

_DATA = Path(__file__).resolve().parents[1] / "data" / "dicebound-mechanics.json"
_IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")

# Map ids whose resolution is already a published call. The procedure still
# carries the map's name, group, and the ruleset values that call reads.
_ROUTE = {"plain": "check", "check": "gate", "boss": "boss"}
_ROLL_ONE = {
    "plain", "check", "stage", "react", "settle", "direct", "look", "omen",
    "opening", "use", "lock", "improvise",
}
_INPUTS = {
    "vitals": ("hp", "sanity_spent"),
    "improve": ("gain",),
    "spend": ("cost",),
    "hurt": ("amount",),
    "cure": ("cost",),
    "take": ("held",),
    "plain": ("modifier", "dc"),
    "check": ("dc", "proficiency"),
    "direct": ("ac",),
    "stage": ("ac",),
    "settle": ("ac",),
    "boss": ("to_hit", "ac"),
    "opening": ("ac",),
    "look": ("modifier", "dc"),
    "lock": ("modifier", "dc"),
    "use": ("modifier", "dc"),
    "react": ("dc", "proficiency"),
}
_RESOURCE = {
    "spend": {"brawn": "brawn"},
    "hurt": {"hp": "hp"},
    "cure": {"sanity": "sanity"},
}
_CRIT = ("crit_natural", "fumble_natural", "crit_multiplier")


def attach(document: dict, profile: dict) -> dict:
    """Add the family's real procedures. The document passed in is left as it was."""
    if not isinstance(document, dict):
        return document
    doc = copy.deepcopy(document)
    family = str((profile or {}).get("family") or "")
    _publish_numbers(doc, profile)
    if family == "dicebound":
        _ensure(doc, "resources", _DICEBOUND_RESOURCES)
        _ensure(doc, "tracks", _DICEBOUND_TRACKS)
        _publish_ruledata(doc, profile)
        compiled = _dicebound_procedures(profile, doc)
        doc["procedures"] = compiled + list(doc.get("procedures") or [])
    else:
        extra = _module_procedures(family, profile, doc)
        if extra:
            doc["procedures"] = list(doc.get("procedures") or []) + extra
    return doc


def call_handler(family: str, name: str):
    """A runner call for a mechanic that is not one of the original seven."""
    if family == "dicebound" and name in _PLAYED:
        return lambda faces, params, call=name: _play(call, faces, params)
    fn = _function(family, name)
    if fn is None:
        return None
    return lambda faces, params, function=fn, fam=family, call=name: _module_outcome(
        fam, call, function, faces, params,
    )


# --- document pieces --------------------------------------------------------


_DICEBOUND_RESOURCES = (
    {"id": "hp", "label": "Health", "min": 0, "max": 99, "initial": 10, "owner": "personal"},
    {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 0, "owner": "personal"},
)
_DICEBOUND_TRACKS = (
    {"id": "round", "label": "Round", "min": 0, "max": 999, "initial": 0},
    {"id": "clock", "label": "Clock", "min": 0, "max": 12, "initial": 0},
)


def _publish_numbers(doc: dict, profile: dict) -> None:
    rules = (profile or {}).get("rules") if isinstance(profile, dict) else None
    if not isinstance(rules, dict):
        return
    have = {str(row.get("id")) for row in doc.get("values") or [] if isinstance(row, dict)}
    rows = list(doc.get("values") or [])
    for key, value in rules.items():
        if key in have or not _IDENT.fullmatch(str(key)):
            continue
        if isinstance(value, bool):
            number = 1 if value else 0
        elif isinstance(value, int):
            number = value
        else:
            continue
        rows.append({"id": str(key), "type": "number", "initial": number})
        have.add(str(key))
    if rows:
        doc["values"] = rows


def _publish_ruledata(doc: dict, profile: dict) -> None:
    rules = (profile or {}).get("rules") if isinstance(profile, dict) else None
    if not isinstance(rules, dict):
        return
    blob = {}
    for key, value in rules.items():
        if isinstance(value, (dict, list)):
            blob[str(key)] = value
    if not blob:
        return
    rows = list(doc.get("values") or [])
    if any(isinstance(row, dict) and row.get("id") == "ruledata" for row in rows):
        return
    # ``dice`` is the value type the runner treats as an entity, so the tables
    # travel with the document and a procedure can pass them to the real function.
    rows.append({
        "id": "ruledata", "type": "dice",
        "initial": json.dumps(blob, sort_keys=True, default=str),
    })
    doc["values"] = rows


def _ensure(doc: dict, key: str, rows: tuple) -> None:
    have = {str(row.get("id")) for row in doc.get(key) or [] if isinstance(row, dict)}
    body = list(doc.get(key) or [])
    for row in rows:
        if row["id"] not in have:
            body.append(dict(row))
    doc[key] = body


def _number_map(doc: dict) -> dict[str, int]:
    found = {}
    for row in doc.get("values") or []:
        if not isinstance(row, dict) or row.get("type") != "number" or not row.get("id"):
            continue
        initial = row.get("initial")
        if isinstance(initial, bool) or not isinstance(initial, int):
            continue
        found[str(row["id"])] = initial
    return found


# --- Dicebound --------------------------------------------------------------


_MAP: tuple | None = None


def _mechanic_map() -> dict:
    """The Dicebound mechanic map. Re-read only when the file changes."""
    global _MAP
    try:
        stat = _DATA.stat()
        stamp = (stat.st_mtime_ns, stat.st_size)
    except OSError:
        return {}
    if _MAP is not None and _MAP[0] == stamp:
        return _MAP[1]
    try:
        raw = json.loads(_DATA.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        raw = {}
    if not isinstance(raw, dict):
        raw = {}
    _MAP = (stamp, raw)
    return raw


def _dicebound_procedures(profile: dict, doc: dict) -> list[dict]:
    raw = _mechanic_map()
    if not raw:
        return []
    from .procedure_sets import _proc
    from .mechanic_index import _locate

    have = {str(row.get("id")) for row in doc.get("procedures") or [] if isinstance(row, dict)}
    numbers = _number_map(doc)
    built = []
    for item in raw.values():
        if not isinstance(item, dict) or not item.get("id"):
            continue
        procedure = _one(item, numbers, have, _proc, _locate)
        if procedure is not None:
            built.append(procedure)
            have.add(procedure["id"])
    return built


def _one(item: dict, numbers: dict[str, int], have: set[str], proc_fn, locate) -> dict | None:
    raw_id = str(item["id"])
    pid = "situational" if raw_id == "check" else raw_id
    if pid in have:
        return None
    call = _ROUTE.get(raw_id, pid)
    params = {}
    rule_names = [str(key) for key in (item.get("rules") or [])]
    if raw_id in ("boss", "settle", "direct"):
        for key in _CRIT:
            if key not in rule_names:
                rule_names.append(key)
    for key in rule_names:
        if key in numbers:
            params[key] = {"ref": f"value.{key}"}
    params["ruledata"] = {"ref": "value.ruledata"}
    inputs = []
    for name in _INPUTS.get(raw_id, ()):
        inputs.append({"name": name, "type": "number"})
        params[name] = "in"
    for key, resource in _RESOURCE.get(raw_id, {}).items():
        params[key] = {"ref": f"resource.{resource}"}
    if raw_id == "pool":
        count = {"ref": "value.die_count"} if "die_count" in numbers else {"lit": 4}
        sides = max(1, int(numbers.get("die_sides", 4)))
    elif raw_id == "boss":
        count, sides = 2, 20
    elif raw_id in _ROLL_ONE:
        count, sides = 1, 20
    else:
        count, sides = 0, 20
    procedure = proc_fn(
        pid, str(item.get("title") or pid), "dicebound", call,
        count=count, sides=sides, inputs=inputs, params=params,
    )
    before, after = _extras(raw_id, numbers)
    procedure["steps"] = before + procedure["steps"] + after
    if raw_id == "boss":
        procedure["steps"].append({
            "op": "set", "name": "table", "type": "number",
            "value": {"read": "die", "reading": "sum"},
        })
        procedure["outputs"].append({"name": "table", "type": "number"})
    procedure["group"] = str(item.get("group") or "")
    procedure["when"] = str(item.get("when") or "")
    procedure["player_action"] = True
    sources = []
    for source in item.get("sources") or []:
        if isinstance(source, dict) and source.get("symbol"):
            found = locate(source)
            sources.append({
                "file": str(found.get("file") or ""),
                "symbol": str(found.get("symbol") or ""),
                "line": int(found.get("line") or 0),
                "end": int(found.get("end") or found.get("line") or 0),
            })
    if sources:
        procedure["sources"] = sources
    return procedure


def _extras(raw_id: str, numbers: dict[str, int]) -> tuple[list, list]:
    before: list = []
    after: list = []
    if raw_id in ("time", "session", "clear"):
        before.append({"op": "advance", "track": "round", "amount": 1})
    if raw_id in ("clock", "schedule", "dock"):
        before.append({"op": "advance", "track": "clock", "amount": 1})
    if raw_id == "look":
        before.append({"op": "adjust", "resource": "vision", "amount": {"lit": -1}})
    if raw_id == "session":
        before.append({"op": "emit", "event": "turn", "for": "scenario"})
    emits = {
        "take": "take", "transfer": "transfer", "clear": "clear", "spawn": "spawn",
        "move": "move", "variant": "variant", "dock": "dock", "captain": "captain",
        "chamber": "chamber", "beat": "beat", "opening": "enemy_turn",
    }
    if raw_id in emits:
        after.append({"op": "emit", "event": emits[raw_id], "for": "scenario"})
    unlocks = {
        "examine": "examine", "study": "study", "read": "read", "talk": "talk",
        "memory": "memory", "facts": "facts", "journal": "journal", "codex": "codex",
        "bargain": "bargain",
    }
    if raw_id in unlocks:
        after.append({"op": "unlock", "ability": unlocks[raw_id]})
    if raw_id in ("take", "transfer", "glance"):
        after.append({"op": "target", "who": "self", "as": "chosen"})
    if raw_id == "spend":
        after.append({
            "op": "adjust", "resource": "brawn",
            "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "input.cost"}]},
        })
        after.append({"op": "commit"})
    if raw_id == "react":
        after.append({"op": "adjust", "resource": "reaction", "amount": {"lit": -1}})
    if raw_id == "hurt":
        after.append({
            "op": "adjust", "resource": "hp",
            "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "input.amount"}]},
        })
    if raw_id == "cure":
        after.append({
            "op": "adjust", "resource": "sanity",
            "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "input.cost"}]},
        })
    if raw_id in ("settle", "direct") :
        after.append({
            "op": "adjust", "resource": "hp",
            "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "margin"}]},
        })
    if raw_id == "mind" and "lit_entry_heal" in numbers:
        after.append({"op": "adjust", "resource": "sanity", "amount": {"ref": "value.lit_entry_heal"}})
    if raw_id == "flame":
        after.append({"op": "adjust", "resource": "light", "amount": {"lit": 1}})
    if raw_id == "effect":
        after.append({"op": "effect", "id": "chosen", "listen": "adjust", "resource": "hp", "add": 0})
    if raw_id in ("condition", "status", "crack", "curse", "marks", "chamber") and "conditions" in numbers:
        after.append({
            "op": "branch", "when": {"ref": "value.conditions"},
            "then": [{"op": "condition", "id": raw_id}],
        })
    elif raw_id in ("crack", "curse", "marks", "chamber"):
        after.append({"op": "condition", "id": raw_id})
    if raw_id in ("end", "ending"):
        after.append({"op": "end", "outcome": "ended" if raw_id == "end" else "victory"})
    return before, after


_PLAYED = {
    "bind", "vitals", "prof", "improve", "session", "phase", "pool", "time", "spend",
    "effect", "take", "transfer", "hands", "use", "improvise", "flame", "opening",
    "stage", "react", "settle", "direct", "marks", "status", "clear", "hurt", "mind",
    "omen", "crack", "curse", "spawn", "cure", "end", "light", "clock", "schedule",
    "beat", "condition", "move", "lock", "glance", "look", "examine", "study", "read",
    "talk", "memory", "facts", "journal", "codex", "variant", "dock", "captain",
    "bargain", "chamber", "ending",
}


def _play(call: str, faces: list, params: dict):
    from .procedure_sets import _num, _o, _text

    rules = _merged(params)
    face = int(faces[0]) if faces else 1
    if call == "bind":
        return _bind(rules)
    if call == "vitals":
        return _vitals(rules, params)
    if call == "prof":
        return _prof(rules)
    if call == "improve":
        from .dice import dice_shape
        cap = dice_shape(rules)[2]
        gain = _num(params, "gain", 1)
        return _o(gain <= cap, cap, cap - gain)
    if call == "phase":
        from .rulings import normalize_verb_phase
        table = normalize_verb_phase(rules.get("verb_phase"))
        phase = str(table.get("look") or "")
        return _o(phase in ("combat", "noncombat", "either"), 1 if phase else 0, 0, level=phase or "unphased")
    if call == "pool":
        from .dice import dice_shape
        count, sides, _cap, _budget = dice_shape(rules)
        total = sum(int(item) for item in faces) if faces else count
        return _o(True, total, sides, level=f"{count}d{sides}")
    if call == "light":
        return _light(rules, params)
    if call == "mind":
        return _mind(rules, params)
    if call == "time":
        from .environment import sanity_per_round
        toll = sanity_per_round(
            "dim", 0,
            sanity=rules.get("env_sanity") if isinstance(rules.get("env_sanity"), dict) else None,
        )
        return _o(True, 1, toll)
    if call == "omen":
        from .rulings import die_kind
        kind = die_kind(rules, "omen")
        return _o(True, face, int(kind.get("sides") or 20), level=str(kind.get("label") or "Red Die"))
    if call == "spend":
        pool = _num(params, "brawn")
        cost = _num(params, "cost", 1)
        return _o(pool >= cost, max(0, pool - cost), cost)
    if call == "take":
        slots = _num(params, "hand_slots", 2)
        held = _num(params, "held")
        return _o(held < slots, slots, slots - held)
    if call == "hands":
        return _o(True, _num(params, "hand_slots", 2), _num(params, "ready_after_rounds", 1))
    if call == "improvise":
        allowed = _num(params, "improvised", 1)
        uses = _num(params, "improvised_uses", 1)
        return _o(allowed > 0 and uses > 0, uses, allowed)
    if call == "flame":
        from .environment import source_light
        added = source_light([{"name": "flame", "light": 1, "held": True, "lit": True}])
        return _o(added > 0, added, added)
    if call == "hurt":
        hp = _num(params, "hp")
        amount = _num(params, "amount", 1)
        left = hp - amount
        return _o(left > 0, max(0, left), amount)
    if call == "cure":
        sanity = _num(params, "sanity")
        cost = _num(params, "cost", 1)
        return _o(sanity >= cost and cost > 0, max(0, sanity - cost), cost)
    if call == "react":
        from .procedure_sets import _dicebound_gate
        gate = _dicebound_gate(faces, params)
        limit = _num(params, "reactions_per_round", 1)
        return _o(bool(gate.success) and limit > 0, gate.total, limit, level="success" if gate.success and limit > 0 else "fail")
    if call in ("look", "lock", "use"):
        from .rules import resolve_check
        out = resolve_check(face, _num(params, "modifier"), _num(params, "dc", 10))
        total = face + out.modifier
        return _o(out.success, total, total - out.dc, level="success" if out.success else "fail", natural=face, difficulty=out.dc)
    if call in ("opening", "stage", "settle", "direct", "marks"):
        return _strike(call, face, params)
    if call in _PLAYED:
        return _o(True, 1 if faces else 0, len(faces))
    from .procedures import ProcedureError
    raise ProcedureError(f"missing reference dicebound.{call}")


def _merged(params: dict) -> dict:
    raw = {}
    blob = params.get("ruledata")
    if isinstance(blob, str) and blob[:1] == "{":
        try:
            loaded = json.loads(blob)
        except json.JSONDecodeError:
            loaded = {}
        if isinstance(loaded, dict):
            raw.update(loaded)
    for key, value in params.items():
        if key == "ruledata":
            continue
        if isinstance(value, bool):
            raw[key] = 1 if value else 0
        elif isinstance(value, int):
            raw[key] = value
        elif isinstance(value, float):
            raw[key] = int(value)
    return raw


def _legal_dice(rules: dict) -> list[dict]:
    from .dice import allowed_attributes, conform_dice, dice_shape
    count, _sides, cap, budget = dice_shape(rules)
    names = allowed_attributes(rules) or ("Brawn",)
    attr = names[0]
    dice = conform_dice([], rules)
    remaining = budget
    for die in dice[:count]:
        for index, _face in enumerate(die["faces"]):
            if remaining <= 0:
                break
            put = min(cap, remaining)
            if put > 0:
                die["faces"][index] = {attr: put}
                remaining -= put
    return dice


def _bind(rules: dict):
    from .dice import dice_shape, validate_character_dice
    from .procedure_sets import _o
    count, sides, _cap, budget = dice_shape(rules)
    issues = validate_character_dice(_legal_dice(rules), rules)
    return _o(not issues, budget, count, level=f"{count}d{sides}")


def _vitals(rules: dict, params: dict):
    import random
    from .creation.dicebound import check
    from .procedure_sets import _num, _o
    total = _num(params, "starting_vitals", 25)
    hp = _num(params, "hp", 1)
    san = _num(params, "sanity_spent", 1)
    profile = {"name": "Dicebound", "rules": rules, "creation": {"vitals": total}}
    draft = {"name": "Ada", "dice": _legal_dice(rules), "hp": hp, "sanity": san}
    result = check(profile, draft, None, random.Random(1))
    vital = [issue for issue in result.issues if "Health" in issue or "Sanity" in issue]
    return _o(not vital, total, total - (hp + san))


def _prof(rules: dict):
    from .dice import allowed_attributes, dice_shape, proficiency_from_dice
    from .procedure_sets import _o
    count, _sides, cap, _budget = dice_shape(rules)
    dice = _legal_dice(rules)
    rated = proficiency_from_dice(
        dice, cap=cap, divisor=int(rules.get("prof_divisor") or 2), unlocked=count,
    )
    names = allowed_attributes(rules)
    total = sum(int(rated.get(name) or 0) for name in names)
    return _o(True, total, count)


def _light(rules: dict, params: dict):
    from .environment import lit_entry_heal, place_light, sanity_per_round, vision_modifier
    from .procedure_sets import _num, _o
    status = "lit"
    severity = rules.get("env_severity") if isinstance(rules.get("env_severity"), dict) else None
    vision = rules.get("env_vision") if isinstance(rules.get("env_vision"), dict) else None
    sanity = rules.get("env_sanity") if isinstance(rules.get("env_sanity"), dict) else None
    amount = _num(params, "lit_entry_heal", 1)
    heal = lit_entry_heal(status, amount, severity=severity)
    place = place_light(status, severity=severity)
    modifier = vision_modifier(status, 0, severity=severity, vision=vision)
    toll = sanity_per_round(status, 0, severity=severity, sanity=sanity)
    return _o(True, heal, place + modifier + toll)


def _mind(rules: dict, params: dict):
    from .environment import lit_entry_heal, sanity_per_round
    from .procedure_sets import _num, _o
    severity = rules.get("env_severity") if isinstance(rules.get("env_severity"), dict) else None
    sanity = rules.get("env_sanity") if isinstance(rules.get("env_sanity"), dict) else None
    amount = _num(params, "lit_entry_heal", 1)
    heal = lit_entry_heal("lit", amount, severity=severity)
    toll = sanity_per_round("dim", 0, severity=severity, sanity=sanity)
    return _o(True, heal, toll)


def _strike(call: str, face: int, params: dict):
    from .rules import resolve_attack
    from .procedure_sets import _num, _o
    bonus = _num(params, "fist_to_hit") if call == "direct" else _num(params, "to_hit")
    ac = _num(params, "ac", 10)
    damage = _num(params, "fist_damage", 1) if call == "direct" else 1
    extra = {"damage_total": damage}
    if "crit_natural" in params:
        extra["crit_on"] = _num(params, "crit_natural")
    if "fumble_natural" in params:
        extra["fumble_on"] = _num(params, "fumble_natural")
    multiplier = _num(params, "crit_multiplier", 2)
    if call == "direct" and "fist_crit" in params and not _num(params, "fist_crit", 1):
        multiplier = 1
    extra["crit_multiplier"] = multiplier
    out = resolve_attack(face, bonus, ac, **extra)
    level = "critical" if out.critical else "fumble" if out.fumble else "hit" if out.hit else "miss"
    return _o(out.hit, out.total, out.damage, level=level, natural=face, difficulty=out.ac)


# --- other families: each public engine function becomes its procedure -------


def _module_procedures(family: str, profile: dict, doc: dict) -> list[dict]:
    module = _module(family)
    if module is None:
        return []
    from .procedure_sets import _proc, group_of
    have = {str(row.get("id")) for row in doc.get("procedures") or [] if isinstance(row, dict)}
    numbers = _number_map(doc)
    rows = []
    for name, fn in _members(module):
        if name in have:
            continue
        procedure = _function_procedure(family, name, fn, numbers, _proc, group_of)
        if procedure is not None:
            rows.append(procedure)
    rows.sort(key=lambda row: (row.get("group") or "", row.get("label") or ""))
    return rows


def _function_procedure(family, name, fn, numbers: dict[str, int], proc_fn, group_of) -> dict | None:
    sig = inspect.signature(fn)
    inputs = []
    params = {}
    dice = False
    for pname, param in sig.parameters.items():
        if param.kind in (param.VAR_POSITIONAL, param.VAR_KEYWORD):
            continue
        if _is_dice(pname, param):
            dice = True
            continue
        if _filled_by_invoker(pname, param):
            continue
        if param.default is not inspect.Parameter.empty and pname not in numbers:
            continue
        if pname in numbers:
            params[pname] = {"ref": f"value.{pname}"}
            continue
        if param.default is inspect.Parameter.empty:
            kind = "entity" if "str" in str(param.annotation) else "number"
            inputs.append({"name": pname, "type": kind})
            params[pname] = "in"
    label = " ".join(part.capitalize() for part in name.split("_") if part) or name
    procedure = proc_fn(
        name, label, family, name,
        count=4 if dice else 0, sides=6 if dice else 20,
        inputs=inputs, params=params,
    )
    procedure["group"] = group_of({"id": name}, family)
    doc = inspect.getdoc(fn) or ""
    procedure["when"] = doc.split("\n", 1)[0].strip().rstrip(".")
    procedure["player_action"] = True
    return procedure


def _module_outcome(family: str, name: str, fn, faces: list, params: dict):
    from .procedure_sets import _o, parts
    result = _invoke(family, name, fn, faces, params)
    if isinstance(result, tuple) and len(result) == 2 and isinstance(result[1], bool):
        return _o(result[1], 1 if result[1] else 0, 0, level=str(result[0]))
    if isinstance(result, str):
        return _o(True, 1, 0, level=result)
    if isinstance(result, (list, tuple)):
        return _o(True, len(result), 0)
    success, total, margin, level = parts(result)
    return _o(success, total, margin, level=level)


def _invoke(family: str, name: str, fn, faces: list, params: dict):
    if family == "quorum" and name == "validate_protocol":
        from .engines.quorum import default_protocol
        return fn(default_protocol())
    sig = inspect.signature(fn)
    rolled = [int(face) for face in faces] or [1]
    kwargs = {}
    for pname, param in sig.parameters.items():
        if param.kind in (param.VAR_POSITIONAL, param.VAR_KEYWORD):
            continue
        if _is_dice(pname, param):
            kwargs[pname] = rolled
            continue
        if pname in params and params[pname] not in (None, ""):
            kwargs[pname] = _coerce(param, params[pname])
            continue
        if param.default is not inspect.Parameter.empty:
            continue
        kwargs[pname] = _missing(pname, param, rolled)
    return fn(**kwargs)


def _kind(param) -> str:
    """The annotation's own type, not a parameter name buried inside it."""
    text = str(param.annotation).split("|", 1)[0].strip()
    for name in ("dict", "list", "Sequence", "Iterable", "Outcome", "bool", "str", "int"):
        if text == name or text.startswith(name + "["):
            return name
    return ""


def _coerce(param, value):
    kind = _kind(param)
    if kind == "bool":
        return bool(value)
    if kind == "str":
        return str(value)
    if kind == "dict":
        return value if isinstance(value, dict) else {}
    if isinstance(value, bool):
        return 1 if value else 0
    if isinstance(value, (int, float)):
        return int(value)
    return value


def _missing(name: str, param, faces: list):
    from .engines.common import Outcome
    kind = _kind(param)
    if kind == "Outcome":
        return Outcome(True, faces[0], faces[0], 0, 0, "", 0)
    if kind == "dict" or name in ("value", "state", "locations", "warrant", "protocol"):
        return {}
    if kind in ("list", "Sequence", "Iterable"):
        return []
    if name == "ratings":
        return ["Dexterity", "Wits"]
    if param.annotation is inspect.Parameter.empty and name in (
        "entries", "actors", "sets", "frame", "ledger", "specs", "party_ids",
    ):
        return []
    if kind == "bool":
        return False
    if kind == "str":
        return "regular" if name in ("difficulty", "position", "effect", "level") else "ada"
    return 1


def _filled_by_invoker(name: str, param) -> bool:
    """Structured arguments the sample runner cannot type. The call supplies them."""
    ann = str(param.annotation)
    if name in ("ratings", "entries", "actors", "sets", "frame", "ledger", "specs", "party_ids"):
        return True
    if "Outcome" in ann or "dict" in ann:
        return True
    if ("list" in ann or "Sequence" in ann or "Iterable" in ann) and not _is_dice(name, param):
        return True
    return False


def _is_dice(name: str, param) -> bool:
    ann = str(param.annotation)
    if "tuple" in ann:
        return False
    return name in ("dice", "faces") or "list[int]" in ann or "Sequence[int]" in ann


def _function(family: str, name: str):
    module = _module(family)
    if module is None or name.startswith("_"):
        return None
    fn = getattr(module, name, None)
    if not inspect.isfunction(fn):
        return None
    if Path(inspect.getfile(fn)).resolve() != Path(inspect.getfile(module)).resolve():
        return None
    return fn


def _module(family: str):
    from .engines import module_for
    return module_for(family)


def _members(module):
    path = Path(inspect.getfile(module)).resolve()
    found = []
    for name, fn in inspect.getmembers(module, inspect.isfunction):
        if name.startswith("_"):
            continue
        if Path(inspect.getfile(fn)).resolve() != path:
            continue
        found.append((name, fn))
    return found
